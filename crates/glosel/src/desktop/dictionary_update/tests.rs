use super::*;
use crate::{desktop::query::Lookup, sandbox::Sandbox, startup::RunMode};
use glosel_core::{Failure, config::Provider};
use rusqlite::Connection;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

pub(in crate::desktop) fn package(dir: &Path, version: u64) -> Release {
    let path = dir.join("ecdict-p03.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE IF NOT EXISTS entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT);
        CREATE TABLE IF NOT EXISTS forms(form TEXT PRIMARY KEY, lemma TEXT);
        INSERT OR REPLACE INTO entries VALUES ('action','行动');
        INSERT OR REPLACE INTO forms VALUES ('actioned','action');").unwrap();
    db.execute(
        "INSERT OR REPLACE INTO entries VALUES ('bilingual',?)",
        [format!("双语的{version}")],
    )
    .unwrap();
    drop(db);
    let release = Release::for_database(version, &path).unwrap();
    fs::write(dir.join("manifest.json"), release.encode()).unwrap();
    release
}

fn local(dir: &Sandbox) -> PackageSource {
    PackageSource::new(dir.path().to_str().unwrap()).unwrap()
}

#[test]
fn invalid_ipa_import_preserves_both_databases_and_manifest() -> Result<()> {
    let target = Sandbox::new();
    let source = Sandbox::new();
    let dir = target.path();
    let mode = RunMode::parse(&["--install-ipa".into(), "音标库".into()])?;
    assert!(matches!(mode, RunMode::InstallIpa(_)));
    assert!(RunMode::parse(&["--install-ipa".into()]).is_err());
    assert!(RunMode::parse(&["--install-ipa".into(), "--google".into()]).is_err());
    for file in [IPA_FILE, ACTIVE, "ecdict-p03.sqlite"] {
        fs::write(dir.join(file), b"original")?;
    }
    fs::write(source.path().join("en_UK.txt"), b"modified")?;
    assert!(
        Format::Ipa
            .install_in(source.path(), dir.to_owned())
            .is_err()
    );
    for file in [IPA_FILE, ACTIVE, "ecdict-p03.sqlite"] {
        assert_eq!(fs::read(dir.join(file))?, b"original");
    }
    assert!(
        !fs::read_dir(dir)?
            .flatten()
            .any(|e| e.path().extension().is_some_and(|ext| ext == "tmp"))
    );
    Ok(())
}

#[tokio::test]
async fn c12_preopen_rechecks_manifest_before_first_lookup() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let store = local(&source);
    let config =
        glosel_core::config::Config::parse("version=1\ntranslation.provider='google-web'").unwrap();
    let plan = RunMode::Resident.plan(Some(config)).unwrap();
    let start = || {
        query::resolver_with_updates(
            &plan,
            || panic!("不能降级到手动库"),
            || active_database(dir),
        )
    };
    let v1 = package(source.path(), 1);
    install(dir, &store, &v1).await.unwrap();
    let resolve = start();

    // 在首次选词前切换清单，预开的旧连接必须被丢弃。
    let v2 = package(source.path(), 2);
    install(dir, &store, &v2).await.unwrap();
    let Lookup::Local(entry) = resolve("bilingual".into(), false) else {
        panic!("首查应命中新版本")
    };
    assert_eq!(entry.senses[0].meaning, "双语的2");

    // 已观察到清单或其损坏时，清单消失也不能把未命中变成在线请求。
    let pending = start();
    fs::write(dir.join(ACTIVE), b"invalid").unwrap();
    let broken = start();
    fs::remove_file(dir.join(ACTIVE)).unwrap();
    let blocked = Lookup::Failed(Failure::DictionaryUnavailable);
    assert_eq!(pending("missing".into(), false), blocked);
    assert_eq!(broken("missing".into(), false), blocked);
    fs::write(dir.join(ACTIVE), v2.encode()).unwrap();
    assert!(matches!(broken("actioned".into(), false), Lookup::Local(_)));
}

#[tokio::test]
async fn b04_activate_only_complete_versions_and_refresh_the_reader() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let store = local(&source);
    let plan = RunMode::Service(Provider::GoogleWeb).plan(None).unwrap();
    let resolve = query::resolver_with_updates(&plan, || Ok(None), || active_database(dir));
    let check = |expected| {
        let Lookup::Local(entry) = resolve("bilingual".into(), false) else {
            panic!()
        };
        assert_eq!(entry.senses[0].meaning, format!("双语的{expected}"));
    };
    assert!(matches!(
        resolve("bilingual".into(), false),
        Lookup::Text(_)
    ));
    let v1 = package(source.path(), 1);
    let offered = store.check().await.unwrap();
    assert!(offered == v1 && current(dir).unwrap().is_none());
    assert!(install(dir, &store, &v1).await.unwrap());
    let held = Dictionary::open(&dir.join(v1.filename())).unwrap();
    check(1);
    let v2 = package(source.path(), 2);
    let lock = File::open(dir.join("install.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(install(dir, &store, &v2).await.is_err());
    drop(lock);
    check(1);
    assert!(install(dir, &store, &v2).await.unwrap());
    check(2);
    assert_eq!(
        held.lookup("bilingual").unwrap().unwrap().senses[0].meaning,
        "双语的1"
    );
    assert!(!install(dir, &store, &v2).await.unwrap());
    assert!(!install(dir, &store, &v1).await.unwrap());
    check(2);
    fs::write(dir.join(ACTIVE), b"invalid").unwrap();
    assert_eq!(
        resolve("running".into(), false),
        Lookup::Failed(Failure::DictionaryUnavailable)
    );
}

#[tokio::test]
async fn c09_same_size_damage_stops_routing_until_a_valid_update() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let store = local(&source);
    let v1 = package(source.path(), 1);
    install(dir, &store, &v1).await.unwrap();
    let file = dir.join(v1.filename());
    let size = fs::metadata(&file).unwrap().len();
    Connection::open(&file)
        .unwrap()
        .execute("DELETE FROM entries WHERE word='bilingual'", [])
        .unwrap();
    assert_eq!(fs::metadata(&file).unwrap().len(), size);
    assert!(
        Dictionary::open(&file)
            .unwrap()
            .lookup("bilingual")
            .unwrap()
            .is_none()
    );

    let plan = RunMode::Service(Provider::GoogleWeb).plan(None).unwrap();
    let resolve = query::resolver_with_updates(&plan, || panic!(), || active_database(dir));
    let blocked = Lookup::Failed(Failure::DictionaryUnavailable);
    assert_eq!(resolve("bilingual".into(), false), blocked);
    fs::remove_file(dir.join(ACTIVE)).unwrap();
    assert_eq!(resolve("bilingual".into(), false), blocked);
    let v2 = package(source.path(), 2);
    install(dir, &store, &v2).await.unwrap();
    let Lookup::Local(entry) = resolve("bilingual".into(), false) else {
        panic!("合法更新后应恢复本地命中")
    };
    assert_eq!(entry.senses[0].meaning, "双语的2");
}

#[tokio::test]
async fn b04_queries_keep_old_version_during_partial_download() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let v1 = package(source.path(), 1);
    install(dir, &local(&source), &v1).await.unwrap();
    let plan = RunMode::Service(Provider::Offline).plan(None).unwrap();
    let resolve = query::resolver_with_updates(&plan, || Ok(None), || active_database(dir));
    let check = |version| {
        let Lookup::Local(entry) = resolve("bilingual".into(), true) else {
            panic!("更新期间丢失了可用词库")
        };
        assert_eq!(entry.senses[0].meaning, format!("双语的{version}"));
    };
    check(1);
    let v2 = package(source.path(), 2);
    let data = fs::read(source.path().join("ecdict-p03.sqlite")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let remote = PackageSource::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    // 服务端只发送一半文件，查询返回后才允许下载完成，不依赖睡眠或网速。
    let serve = async {
        let (mut socket, _) = listener.accept().await?;
        let mut request = BufReader::new(&mut socket);
        let mut line = String::new();
        loop {
            line.clear();
            assert_ne!(request.read_line(&mut line).await?, 0);
            if line == "\r\n" {
                break;
            }
        }
        let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", data.len());
        socket.write_all(header.as_bytes()).await?;
        let (first, last) = data.split_at(data.len() / 2);
        socket.write_all(first).await?;
        assert!(current(dir)? == Some(v1));
        check(1);
        socket.write_all(last).await?;
        Ok(())
    };
    let (updated, ()) = tokio::try_join!(install(dir, &remote, &v2), serve).unwrap();
    assert!(updated);
    check(2);
}

#[tokio::test]
async fn b04_cancel_download_and_retry_after_a_locked_manifest() {
    use std::os::windows::fs::OpenOptionsExt;
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let store = local(&source);
    let old = package(source.path(), 1);
    install(dir, &store, &old).await.unwrap();
    let next = package(source.path(), 2);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let blocked =
        PackageSource::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    tokio::select! {
        result = install(dir, &blocked, &next) => panic!("下载未等待响应 {result:?}"),
        peer = listener.accept() => { drop(peer.unwrap()); }
    }
    assert!(current(dir).unwrap() == Some(old.clone()));
    assert!(!dir.join(next.filename()).exists());
    // 禁止替换当前清单，模拟校验通过后在最后一步失败。
    let guard = File::options()
        .read(true)
        .share_mode(1)
        .open(dir.join(ACTIVE))
        .unwrap();
    assert!(install(dir, &store, &next).await.is_err());
    drop(guard);
    assert!(current(dir).unwrap() == Some(old));
    assert!(install(dir, &store, &next).await.unwrap());
    assert!(current(dir).unwrap() == Some(next));
}

#[tokio::test]
async fn b04_bad_digest_schema_and_sample_never_replace_the_previous_release() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let store = local(&source);
    let v1 = package(source.path(), 1);
    let file = source.path().join("ecdict-p03.sqlite");
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, b"incomplete").unwrap();
    assert!(install(dir, &store, &v1).await.is_err());
    assert!(current(dir).unwrap().is_none());
    fs::write(&file, &bytes).unwrap();
    install(dir, &store, &v1).await.unwrap();
    let v2 = package(source.path(), 2);
    fs::write(&file, &bytes).unwrap();
    assert!(install(dir, &store, &v2).await.is_err());
    for sql in ["DELETE FROM forms", "DROP TABLE forms"] {
        Connection::open(&file).unwrap().execute_batch(sql).unwrap();
        let bad = Release::for_database(2, &file).unwrap();
        assert!(install(dir, &store, &bad).await.is_err());
        assert!(current(dir).unwrap() == Some(v1.clone()));
    }
    assert!(fs::read_dir(dir).unwrap().all(|e| {
        !e.unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "tmp")
    }));
}

#[tokio::test]
async fn b04_loopback_check_download_and_interruption() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let v1 = package(source.path(), 1);
    let db = fs::read(source.path().join("ecdict-p03.sqlite")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!("http://{}", listener.local_addr().unwrap());
    let source = PackageSource::new(&location).unwrap();
    let server = tokio::spawn(async move {
        for (path, data) in [
            ("manifest.json", v1.encode().into_bytes()),
            ("ecdict-p03.sqlite", db),
            ("ecdict-p03.sqlite", vec![0]),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 2048];
            let len = socket.read(&mut request).await.unwrap();
            assert!(request[..len].starts_with(format!("GET /{path} HTTP/1.1").as_bytes()));
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                        data.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            socket.write_all(&data).await.unwrap();
        }
    });
    let release = source.check().await.unwrap();
    assert!(install(dir, &source, &release).await.unwrap());
    let v2 = package(target.path(), 2);
    assert!(install(dir, &source, &v2).await.is_err());
    server.await.unwrap();
    assert!(current(dir).unwrap() == Some(release));
    for bad in [
        "https://example.org",
        "http://localhost:1234",
        "http://127.0.0.1:80/path",
        r"\\host\share",
    ] {
        assert!(PackageSource::new(bad).is_err());
    }
    for flag in ["--update-dictionary", "--check-dictionary-update"] {
        assert!(
            !RunMode::parse(&[flag.into(), location.clone()])
                .unwrap()
                .uses_tray()
        );
        assert!(RunMode::parse(&[flag.into(), "--google".into()]).is_err());
    }
}

#[test]
fn status_reads_actual_database_and_rejects_tampered_file() {
    let source = Sandbox::new();
    let target = Sandbox::new();
    let dir = target.path();
    let release = package(source.path(), 7);
    let path = dir.join(release.filename());
    let bytes = fs::copy(source.path().join("ecdict-p03.sqlite"), &path).unwrap();
    fs::write(dir.join(ACTIVE), release.encode()).unwrap();
    let ipa = Connection::open(dir.join(IPA_FILE)).unwrap();
    ipa.execute_batch("CREATE TABLE ipa(word TEXT PRIMARY KEY,uk TEXT,us TEXT);INSERT INTO ipa VALUES('word','sample','sample')").unwrap();
    drop(ipa);
    let [words, sounds] = inspect_in(dir);
    assert_eq!(
        words,
        Resource::Ready {
            version: Some(7),
            entries: 2,
            bytes
        }
    );
    assert!(matches!(
        sounds,
        Resource::Ready {
            version: None,
            entries: 1,
            ..
        }
    ));
    fs::write(path, "invalid").unwrap();
    assert_eq!(inspect_in(dir)[0], Resource::Invalid);
}
