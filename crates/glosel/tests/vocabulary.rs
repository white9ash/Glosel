//! B14 只使用临时目录、公开样例和子进程独立的 APPDATA。
#![cfg(windows)]
#[path = "../src/sandbox.rs"]
mod sandbox;

use glosel_core::{
    dictionary::{DictionarySource, EntryKind},
    vocabulary::{Order, Record, Source, Status, Vocabulary, VocabularyError},
};
use glosel_engine::Dictionary;
use rusqlite::Connection;
use sandbox::Sandbox;
use std::{
    fs,
    process::Command,
    time::{Duration, SystemTime},
};

fn sample() -> Record {
    Record {
        kind: EntryKind::Word,
        original: "bilingual".into(),
        definition: "双语的".into(),
        source: Source::User,
        created_at_ms: 42,
    }
}

#[tokio::test]
async fn b14_snapshots_survive_dictionary_replacement_and_restart() {
    let dir = Sandbox::new();
    let path = dir.path().join("ecdict-p03.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT);
         CREATE TABLE forms(form TEXT PRIMARY KEY, lemma TEXT);
         INSERT INTO entries VALUES ('bilingual','adj. 双语的
n. 双语使用者'), ('take into account','考虑到');",
        )
        .unwrap();
    let dictionary = Dictionary::open(&path).unwrap();
    let mut entry = dictionary.lookup(" Bilingual ").unwrap().unwrap();
    let phrase = dictionary.lookup("take  into account").unwrap().unwrap();
    assert!(dictionary.lookup("This is a sentence.").unwrap().is_none());
    assert!(!dir.path().join("vocabulary.sqlite").exists());

    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_700_000_000_123);
    let first = Record::from_entry(&entry, at).unwrap();
    let second = Record::from_entry(&phrase, at).unwrap();
    assert_eq!(first.original, " Bilingual ");
    assert_eq!(first.definition, "adj. 双语的\nn. 双语使用者");
    assert_eq!(first.created_at_ms, 1_700_000_000_123);
    assert_eq!(first.source, Source::Ecdict);
    assert_eq!(second.kind, EntryKind::Phrase);
    assert_eq!(second.original, "take  into account");
    entry.source = DictionarySource::CollinsLoopback;
    assert!(matches!(
        Record::from_entry(&entry, at),
        Err(VocabularyError::SourceNotAllowed)
    ));
    drop(dictionary);

    let open = || Vocabulary::open(dir.path().to_owned());
    let book = open().await.unwrap();
    let (one, two) = tokio::join!(book.add(first.clone()), book.add(second.clone()));
    assert!(one.unwrap() && two.unwrap());
    assert!(!book.add(sample()).await.unwrap());
    assert!(
        !book
            .add(Record {
                original: "\tTAKE\u{a0}INTO   Account ".into(),
                kind: EntryKind::Phrase,
                ..sample()
            })
            .await
            .unwrap()
    );
    fs::remove_file(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE entries(word TEXT);")
        .unwrap();
    book.close().await.unwrap();

    let book = open().await.unwrap();
    let words = book
        .search_filtered("考虑".into(), Some(EntryKind::Word), Order::Newest, 0)
        .await
        .unwrap();
    assert_eq!(words.count, 0);
    let phrases = book
        .search_filtered(
            "TAKE into".into(),
            Some(EntryKind::Phrase),
            Order::Oldest,
            0,
        )
        .await
        .unwrap();
    assert_eq!(phrases.count, 1);
    assert!(phrases.items[0].saved.record == second);
    assert_eq!(
        book.status().await.unwrap(),
        Status {
            version: 1,
            count: 2,
            read_only: false
        }
    );
    let saved = book
        .get(EntryKind::Word, "bilingual".into())
        .await
        .unwrap()
        .unwrap();
    assert!(saved.record == first);
    assert!(
        book.get(EntryKind::Phrase, "Take\tinto account".into())
            .await
            .unwrap()
            .unwrap()
            .record
            == second
    );
    assert!(book.remove(saved.id).await.unwrap());
    book.close().await.unwrap();

    fs::remove_file(path).unwrap();
    let book = open().await.unwrap();
    assert_eq!(book.status().await.unwrap().count, 1);
    assert!(
        book.get(EntryKind::Word, "bilingual".into())
            .await
            .unwrap()
            .is_none()
    );
    assert!(book.add(first).await.unwrap());
    assert!(!book.remove(saved.id).await.unwrap());
    book.close().await.unwrap();
}

#[tokio::test]
async fn b14_read_only_allows_lookup_but_rejects_writes_and_migration() {
    let dir = Sandbox::new();
    let path = dir.path().join("vocabulary.sqlite");
    let open = || Vocabulary::open(dir.path().to_owned());
    fs::write(&path, []).unwrap();
    let permissions = fs::metadata(&path).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only.clone()).unwrap();
    let result = open().await;
    fs::set_permissions(&path, permissions.clone()).unwrap();
    assert!(matches!(result, Err(VocabularyError::ReadOnly)));
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);

    let book = open().await.unwrap();
    assert!(book.add(sample()).await.unwrap());
    book.close().await.unwrap();
    let original = fs::read(&path).unwrap();
    fs::set_permissions(&path, read_only).unwrap();
    let book = open().await.unwrap();
    let status = book.status().await;
    let found = book.get(EntryKind::Word, "bilingual".into()).await;
    let added = book.add(sample()).await;
    let removed = book.remove(1).await;
    let imported = book.import(vec![sample()]).await;
    book.close().await.unwrap();
    fs::set_permissions(&path, permissions).unwrap();
    assert!(status.unwrap().read_only);
    assert!(found.unwrap().unwrap().record == sample());
    assert_eq!(added, Err(VocabularyError::ReadOnly));
    assert_eq!(removed, Err(VocabularyError::ReadOnly));
    assert_eq!(imported, Err(VocabularyError::ReadOnly));
    assert_eq!(fs::read(path).unwrap(), original);
}

#[tokio::test]
async fn c16_interrupted_migration_recovers_on_restart_and_rejects_newer_files() {
    const CHILD: &str = "GLOSEL_C16_NEW_TEST_DIRECTORY";
    const TEST: &str = "c16_interrupted_migration_recovers_on_restart_and_rejects_newer_files";
    if let Some(dir) = std::env::var_os(CHILD) {
        // 只在独占新建的子目录中造库。退出前刷出未提交的页，跳过连接析构与回滚。
        let dir = std::path::PathBuf::from(dir);
        fs::create_dir(&dir).unwrap();
        let book = Vocabulary::open(dir.clone()).await.unwrap();
        assert!(book.add(sample()).await.unwrap());
        book.close().await.unwrap();
        let db = Connection::open(dir.join("vocabulary.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=DELETE;
             BEGIN IMMEDIATE;
             ALTER TABLE favorites ADD COLUMN note TEXT;
             DELETE FROM favorites;
             PRAGMA user_version=2;",
        )
        .unwrap();
        db.cache_flush().unwrap();
        std::process::exit(86);
    }

    let profile = Sandbox::new();
    let dir = profile.path().join("Glosel");
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST])
        .env(CHILD, &dir)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(86));
    let path = dir.join("vocabulary.sqlite");
    let journal = dir.join("vocabulary.sqlite-journal");
    assert!(fs::metadata(&journal).unwrap().len() > 512);
    let interrupted = fs::read(&path).unwrap();
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_glosel"))
            .env("APPDATA", profile.path())
            .arg("--check-vocabulary")
            .output()
            .unwrap()
    };
    let result = check();
    assert!(result.status.success());
    let log = String::from_utf8(result.stdout).unwrap();
    assert!(log.contains("version=1") && log.contains("count=1"));
    assert!(!journal.exists());
    let original = fs::read(&path).unwrap();
    assert!(interrupted != original);
    let db = Connection::open(&path).unwrap();
    assert!(db.prepare("SELECT note FROM favorites").is_err());
    db.pragma_update(None, "user_version", 99).unwrap();
    drop(db);
    let future = fs::read(&path).unwrap();
    for rejected in [future.as_slice(), &original[..100]] {
        fs::write(&path, rejected).unwrap();
        assert!(!check().status.success());
        assert_eq!(fs::read(&path).unwrap(), rejected);
        fs::write(&path, &original).unwrap();
        let book = Vocabulary::open(dir.clone()).await.unwrap();
        let saved = book
            .get(EntryKind::Word, "bilingual".into())
            .await
            .unwrap()
            .unwrap();
        assert!(saved.record == sample());
        book.close().await.unwrap();
    }
}

#[tokio::test]
async fn b14_lock_conflict_can_be_retried() {
    let dir = Sandbox::new();
    let book = Vocabulary::open(dir.path().to_owned()).await.unwrap();
    let other = Connection::open(dir.path().join("vocabulary.sqlite")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(book.add(sample()).await, Err(VocabularyError::Busy));
    other.execute_batch("ROLLBACK").unwrap();
    assert!(book.add(sample()).await.unwrap());
    book.close().await.unwrap();
}

#[tokio::test]
async fn b14_check_command_reports_counts_without_reading_settings_or_printing_content() {
    let profile = Sandbox::new();
    let dir = profile.path().join("Glosel");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("config.toml"), "invalid").unwrap();
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_glosel"))
            .env("APPDATA", profile.path())
            .arg("--check-vocabulary")
            .output()
            .unwrap()
    };
    let output = check();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("count=0"));
    let book = Vocabulary::open(dir.clone()).await.unwrap();
    assert!(book.add(sample()).await.unwrap());
    book.close().await.unwrap();

    let output = check();
    assert!(output.status.success());
    let log = String::from_utf8(output.stdout).unwrap();
    assert!(log.contains("version=1") && log.contains("count=1"));
    assert!(!log.contains("bilingual") && !log.contains("双语的"));
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read_to_string(dir.join("config.toml")).unwrap(),
        "invalid"
    );
    let path = dir.join("vocabulary.sqlite");
    fs::write(&path, "unrelated file contents").unwrap();
    let rejected = check();
    assert!(!rejected.status.success());
    assert!(!String::from_utf8_lossy(&rejected.stderr).contains("unrelated"));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "unrelated file contents"
    );
}
