//! 用独立进程验证按 EXE 位置固定的两种数据目录，不修改测试进程的环境或真实配置。
use super::*;
use crate::{
    desktop::{dictionary_update as dictionary, loopback::Endpoints, query},
    sandbox::Sandbox,
    settings::Settings,
    startup::RunMode,
};
use glosel_core::release::{PRODUCT, VERSION};
use glosel_platform::DataProfile;
use std::{env, fs, process::Command, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::{TcpListener, TcpSocket, TcpStream},
    time::timeout,
};

const LIMIT: Duration = Duration::from_secs(5);

async fn begin(
    check: &mut Check,
    server: &TcpListener,
    deadline: Duration,
) -> (JoinHandle<Outcome>, TcpStream) {
    let task = check
        .start(
            &Handle::current(),
            update::check_loopback(server.local_addr().unwrap().port(), deadline),
        )
        .unwrap();
    let mut stream = BufReader::new(server.accept().await.unwrap().0);
    let mut request = String::new();
    while !request.ends_with("\r\n\r\n") {
        assert_ne!(stream.read_line(&mut request).await.unwrap(), 0);
    }
    assert!(request.starts_with("GET /repos/white9ash/Glosel/releases/latest HTTP/1.1\r\n"));
    assert!(!request.to_lowercase().contains("authorization:"));
    (task, stream.into_inner())
}

async fn verify(portable: bool) {
    let profile = DataProfile::current().unwrap();
    assert_eq!(profile.is_portable(), portable);
    let home = profile.executable_dir().unwrap();
    let expected = if portable {
        home.join("GloselData")
    } else {
        home.join("profile/Glosel")
    };
    assert_eq!(profile.root(), expected);
    assert!(!expected.exists());
    let log = home.join("trace.log");
    let subscriber = crate::subscriber_with_writer(true, fs::File::create(&log).unwrap());
    let _guard = tracing::subscriber::set_default(subscriber);
    let requests = || {
        fs::read_to_string(&log)
            .unwrap()
            .matches("update_request")
            .count()
    };
    let settings = Settings::standard().unwrap();
    settings.initialize().unwrap();
    let plan = RunMode::Resident.plan(settings.load().unwrap()).unwrap();
    let _service = plan.assemble(|| panic!("离线启动不能读取凭据")).unwrap();
    let config = settings.source().unwrap();
    assert_eq!(PRODUCT, format!("Glosel {VERSION}"));
    let source = Sandbox::new();
    let location = source.path().to_str().unwrap();
    dictionary::tests::package(source.path(), 1);
    dictionary::run(location, false).await.unwrap();
    let resolve =
        query::resolver_with_updates(&plan, query::local_dictionary, dictionary::installed);
    let lookup = |meaning| {
        let query::Lookup::Local(entry) = resolve("bilingual".into(), true) else {
            panic!("查询未命中")
        };
        assert_eq!(entry.senses[0].meaning, meaning);
    };
    lookup("双语的1");
    assert_eq!(requests(), 0);

    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut check = Check::default();
    let (task, socket) = begin(&mut check, &server, LIMIT).await;
    // 更新服务器悬挂时仍能查词、检查和切换词库，且不得多发应用检查。
    lookup("双语的1");
    let v2 = dictionary::tests::package(source.path(), 2);
    dictionary::run(location, true).await.unwrap();
    lookup("双语的1");
    dictionary::run(location, false).await.unwrap();
    lookup("双语的2");
    assert!(!task.is_finished());
    assert_eq!(requests(), 1);
    check = Check::Cancelled;
    assert!(task.await.unwrap_err().is_cancelled());
    drop(socket);

    let (task, _silent) = begin(&mut check, &server, Duration::from_millis(500)).await;
    check.finish(task.id(), task.await.unwrap());
    assert!(matches!(check, Check::Finished(Err(CheckError::Timeout))));
    lookup("双语的2");
    let (task, socket) = begin(&mut check, &server, LIMIT).await;
    drop(socket);
    check.finish(task.id(), task.await.unwrap());
    assert!(matches!(check, Check::Finished(Err(CheckError::Network))));
    // 占住回环端口但不监听，复现建连失败，无需断开用户的网络。
    let offline = TcpSocket::new_v4().unwrap();
    offline.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let task = check
        .start(
            &Handle::current(),
            update::check_loopback(offline.local_addr().unwrap().port(), LIMIT),
        )
        .unwrap();
    check.finish(task.id(), task.await.unwrap());
    assert!(matches!(check, Check::Finished(Err(CheckError::Network))));
    assert!(check.status().contains("检查网络"));
    assert!(check.page().is_none());
    lookup("双语的2");

    const NEW: &str = "https://github.com/white9ash/Glosel/releases/tag/v65535.0.0";
    let mut opened = Vec::new();
    for (version, page) in [
        ("65535.0.0", "https://example.invalid/bad".to_owned()),
        (
            VERSION,
            format!("https://github.com/white9ash/Glosel/releases/tag/v{VERSION}"),
        ),
        ("65535.0.0", NEW.to_owned()),
    ] {
        let (task, socket) = begin(&mut check, &server, LIMIT).await;
        let body = format!(
            r#"{{"tag_name":"v{version}","draft":false,"prerelease":false,"html_url":"{page}"}}"#
        );
        Endpoints::respond(socket, "200 OK", &body).await;
        check.finish(task.id(), task.await.unwrap());
        if page == NEW {
            assert!(check.status().contains(version));
        } else if version == VERSION {
            assert!(matches!(check, Check::Finished(Ok(Update::Current))));
        } else {
            assert!(matches!(
                check,
                Check::Finished(Err(CheckError::Metadata(_)))
            ));
        }
        assert!(opened.is_empty());
        check.open_page(|url| opened.push(url.to_owned()));
        lookup("双语的2");
    }
    assert_eq!(opened, [NEW]);
    assert_eq!(requests(), 7);
    assert!(
        timeout(Duration::from_millis(25), server.accept())
            .await
            .is_err()
    );
    assert_eq!(settings.source().unwrap(), config);
    assert_eq!(
        fs::read_to_string(expected.join("dictionaries/active.json")).unwrap(),
        v2.encode()
    );
    assert!(!fs::read_to_string(log).unwrap().contains("bilingual"));
}

#[tokio::test]
async fn c22_updates_and_dictionary_are_independent_in_both_profiles() {
    let exe = env::current_exe().unwrap();
    if exe.file_name().unwrap() == "c22-test.exe" {
        let portable = exe.with_file_name("glosel.portable").exists();
        timeout(Duration::from_secs(20), verify(portable))
            .await
            .unwrap();
        return;
    }
    for portable in [false, true] {
        let dir = Sandbox::new();
        let child = dir.path().join("c22-test.exe");
        fs::copy(&exe, &child).unwrap();
        if portable {
            fs::write(dir.path().join("glosel.portable"), []).unwrap();
        }
        let result = Command::new(child)
            .env("APPDATA", dir.path().join("profile"))
            .args(["--exact", std::thread::current().name().unwrap()])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        // 避免过滤器未选中任何测试时将零项通过误判为成功。
        assert!(dir.path().join("trace.log").is_file());
    }
}
