//! 文件交换只使用公开样例和隔离的数据库。
#![cfg(windows)]
#[path = "../src/sandbox.rs"]
mod sandbox;
use glosel_core::{
    dictionary::EntryKind,
    vocabulary::{Format, ImportSummary, Record, Source, Vocabulary, VocabularyError},
};
use sandbox::Sandbox;
use std::{fs, path::Path, process::Command};

const HEADER: &str = "version,kind,original,definition,source,created_at_ms";
fn sample() -> Record {
    Record {
        kind: EntryKind::Phrase,
        original: " Take  into account ".into(),
        definition: "考虑到, \"双语\"\r\n第二行\n第三行".into(),
        created_at_ms: 1_700_000_000_123,
        source: Source::Ecdict,
    }
}

#[tokio::test]
async fn b16_csv_and_json_preserve_snapshots_and_only_export_public_fields() {
    for first in [Format::Csv, Format::Json] {
        let dir = Sandbox::new();
        let original = Vocabulary::open(dir.path().join("first")).await.unwrap();
        let empty = original.export_to(first, Vec::new()).await.unwrap().0;
        assert_eq!(
            original.import_data(first, empty).await.unwrap(),
            ImportSummary::default()
        );
        assert!(original.add(sample()).await.unwrap());
        let (bytes, count) = original.export_to(first, Vec::new()).await.unwrap();
        assert_eq!(count, 1);
        let text = std::str::from_utf8(&bytes).unwrap();
        match first {
            Format::Csv => assert!(text.starts_with(HEADER)),
            Format::Json => {
                assert!(text.contains("\"version\":1"));
                assert!(!text.contains("\"id\"") && !text.contains("normalized"));
            }
        }
        original.close().await.unwrap();
        let second = Vocabulary::open(dir.path().join("second")).await.unwrap();
        let summary = second.import_data(first, bytes.clone()).await.unwrap();
        assert_eq!(
            summary,
            ImportSummary {
                inserted: 1,
                ..Default::default()
            }
        );
        assert_eq!(
            second.import_data(first, bytes).await.unwrap().duplicates,
            1
        );
        let other = match first {
            Format::Csv => Format::Json,
            Format::Json => Format::Csv,
        };
        let (converted, _) = second.export_to(other, Vec::new()).await.unwrap();
        second.close().await.unwrap();
        let third = Vocabulary::open(dir.path().join("third")).await.unwrap();
        assert_eq!(
            third.import_data(other, converted).await.unwrap().inserted,
            1
        );
        let actual = third
            .get(EntryKind::Phrase, "take into account".into())
            .await
            .unwrap()
            .unwrap();
        assert!(actual.record == sample());
        third.close().await.unwrap();
    }
}

#[tokio::test]
async fn b16_invalid_records_are_counted_and_unreadable_files_are_atomic() {
    let dir = Sandbox::new();
    let book = Vocabulary::open(dir.path().to_owned()).await.unwrap();
    let csv = format!(
        "\u{feff}{HEADER}\r\n1,word,run,跑,user,1\r\n1,word, RUN ,复写,user,2\n1,word,bad,wrong,other,0\n1,word,short\n1,word,a,空,user,-1\n1,word,good,好,user,1"
    );
    assert_eq!(
        book.import_data(Format::Csv, csv.into_bytes())
            .await
            .unwrap(),
        ImportSummary {
            inserted: 2,
            duplicates: 1,
            invalid: 3
        }
    );
    let json = r#"{"version":1,"items":[null,{"kind":"word","original":"run","definition":"跑","source":"user","created_at_ms":5},{"kind":"word","original":"bad","definition":"坏","source":"user","created_at_ms":1,"extra":true},{"kind":"word","original":"word","definition":"词","source":"user","created_at_ms":0}]}"#;
    assert_eq!(
        book.import_data(Format::Json, json.as_bytes().to_vec())
            .await
            .unwrap(),
        ImportSummary {
            inserted: 1,
            duplicates: 1,
            invalid: 2
        }
    );
    for (format, bad, error) in [
        (Format::Csv, "wrong\n".into(), VocabularyError::InvalidFile),
        (
            Format::Csv,
            format!("{HEADER}\n1,word,first,先,user,1\n1,word,bad,\"未闭合"),
            VocabularyError::InvalidFile,
        ),
        (
            Format::Csv,
            format!("{HEADER}\n1,word,first,先,user,1\n2,word,last,后,user,2"),
            VocabularyError::UnsupportedVersion,
        ),
        (
            Format::Json,
            r#"{"version":2,"items":[]}"#.into(),
            VocabularyError::UnsupportedVersion,
        ),
        (
            Format::Json,
            r#"{"version":1,"items":["#.into(),
            VocabularyError::InvalidFile,
        ),
    ] {
        assert_eq!(book.import_data(format, bad.into_bytes()).await, Err(error));
        assert_eq!(book.status().await.unwrap().count, 3);
    }
    book.close().await.unwrap();
}

fn command(dir: &Path, flag: &str, path: &Path, ok: bool) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_glosel"))
        .env("APPDATA", dir)
        .arg(flag)
        .arg(path)
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!log.contains("private") && !log.contains("bilingual") && !log.contains("双语的"));
    assert_eq!(output.status.success(), ok, "{log}");
    log
}

#[test]
fn b16_commands_keep_existing_files_and_roll_back_failed_import() {
    let profile = Sandbox::new();
    let files = Sandbox::new();
    let source = files.path().join("private.csv");
    let target = files.path().join("private.json");
    fs::write(
        &source,
        format!("{HEADER}\n1,word,bilingual,双语的,user,1\n1,word,last,末尾,user,2\nbad"),
    )
    .unwrap();
    let run = |flag, path: &Path, ok| command(profile.path(), flag, path, ok);
    assert!(run("--export-vocabulary", &target, true).contains("共 0 条"));
    let original = fs::read(&target).unwrap();
    let db = rusqlite::Connection::open(profile.path().join("Glosel/vocabulary.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON favorites WHEN NEW.original='last' BEGIN SELECT RAISE(ABORT,'private'); END;").unwrap();
    run("--import-vocabulary", &source, false);
    assert_eq!(
        db.query_row("SELECT count(*) FROM favorites", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail").unwrap();
    let summary = run("--import-vocabulary", &source, true);
    assert!(summary.contains("新增 2 条") && summary.contains("无效 1 条"));
    run("--export-vocabulary", &target, false);
    assert_eq!(fs::read(&target).unwrap(), original);
    assert_eq!(fs::read_dir(files.path()).unwrap().count(), 2);
    run(
        "--export-vocabulary",
        &files.path().join("private.txt"),
        false,
    );
    assert!(
        run(
            "--export-vocabulary",
            &files.path().join("output.JSON"),
            true
        )
        .contains("共 2 条")
    );
}

#[tokio::test]
async fn b14_to_b16_collect_reopen_export_clear_restore_and_search() {
    use glosel_core::vocabulary::Order;
    let profile = Sandbox::new();
    let dir = profile.path().join("Glosel");
    let open = || Vocabulary::open(dir.clone());
    let word = Record {
        kind: EntryKind::Word,
        original: "bilingual".into(),
        definition: "双语的".into(),
        ..sample()
    };
    let book = open().await.unwrap();
    assert!(book.save(word.clone()).await.unwrap().1);
    assert!(book.save(sample()).await.unwrap().1);
    book.close().await.unwrap();
    let csv = profile.path().join("favorites.csv");
    let json = profile.path().join("favorites.json");
    let export = |path: &Path| command(profile.path(), "--export-vocabulary", path, true);
    assert!(export(&csv).contains("共 2 条"));
    assert!(export(&json).contains("共 2 条"));
    for path in [&csv, &json] {
        let book = open().await.unwrap();
        let before = book.search(String::new(), Order::Oldest, 0).await.unwrap();
        assert_eq!(before.count, 2);
        for item in before.items {
            assert!(book.remove(item.saved.id).await.unwrap());
        }
        book.close().await.unwrap();
        let empty = open().await.unwrap();
        assert_eq!(empty.status().await.unwrap().count, 0);
        empty.close().await.unwrap();
        let log = command(profile.path(), "--import-vocabulary", path, true);
        assert!(log.contains("新增 2 条，重复 0 条，无效 0 条"));
        let restored = open().await.unwrap();
        for (query, expected) in [("LIN", word.clone()), ("考虑", sample())] {
            let page = restored
                .search(query.into(), Order::Newest, 0)
                .await
                .unwrap();
            assert_eq!(page.count, 1);
            assert!(page.items[0].saved.record == expected);
        }
        let old = restored
            .export_to(Format::Json, Vec::new())
            .await
            .unwrap()
            .0;
        assert_eq!(old, fs::read(&json).unwrap());
        assert_eq!(
            restored
                .import_data(
                    Format::Csv,
                    format!("{HEADER}\n1,word,new,新,user,1\n2,word,other,其他,user,2")
                        .into_bytes()
                )
                .await,
            Err(VocabularyError::UnsupportedVersion)
        );
        assert_eq!(
            restored
                .export_to(Format::Json, Vec::new())
                .await
                .unwrap()
                .0,
            old
        );
        restored.close().await.unwrap();
    }
}
