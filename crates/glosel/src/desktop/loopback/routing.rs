//! 从常驻配置、凭据绑定到弹窗状态的离线联测。只创建本机回环监听器。
use super::{Endpoints, Sample};
use crate::{
    desktop::{Lookup, finish_lookup},
    popup::{Popup, Source},
    startup::{RunMode, Service, routing::ordered},
};
use glosel_core::{
    Failure, Session, Update,
    config::{Config, Provider},
};
use glosel_engine::Google;
use glosel_platform::{CredentialError, CredentialTarget};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    runtime::Handle,
    sync::mpsc::unbounded_channel,
    time::timeout,
};

const LIMIT: Duration = Duration::from_secs(5);
const INPUT: &str = "Read at your own pace.";
const PART: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"残片\"}}]}\n\n";
const SUCCESS: &str = r#"{"choices":[{"message":{"content":"按自己的节奏阅读。"}}]}"#;

pub(in crate::desktop) fn config(listener: &TcpListener, order: &str, enabled: bool) -> Config {
    settings(
        listener,
        &format!("order=[{order}]\nallow_fallback={enabled}"),
    )
}

pub(in crate::desktop) fn settings(listener: &TcpListener, selection: &str) -> Config {
    Config::parse(&format!(
        r#"version=1
[translation]
{selection}
[[translation.openai]]
id="a"
base_url="http://{addr}/a"
model="first"
stream=true
[[translation.openai]]
id="b"
base_url="http://{addr}/b"
model="second"
"#,
        addr = listener.local_addr().unwrap()
    ))
    .unwrap()
}

pub(super) fn fixture_key(config: &Config, target: &CredentialTarget) -> String {
    let index = config
        .services()
        .filter_map(CredentialTarget::for_service)
        .position(|item| &item == target)
        .unwrap();
    if target.name() == "Glosel/GoogleTranslation/v2" {
        "fixture".into()
    } else {
        format!("fixture-{index}")
    }
}

fn assemble(config: &Config, google: &Endpoints) -> Service {
    ordered(
        config,
        |target| Ok(fixture_key(config, target)),
        || Google::loopback(google.web.local_addr().unwrap().port(), true),
        |_| Google::loopback(google.cloud.local_addr().unwrap().port(), false),
    )
    .unwrap()
}

async fn receive(listener: &TcpListener, path: &str, key: usize) -> TcpStream {
    receive_text(listener, path, key, INPUT).await
}

pub(in crate::desktop) async fn receive_text(
    listener: &TcpListener,
    path: &str,
    key: usize,
    expected: &str,
) -> TcpStream {
    let mut reader = BufReader::new(listener.accept().await.unwrap().0);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    assert!(line == format!("POST /{path}/chat/completions HTTP/1.1\r\n"));
    let mut size = None;
    let mut auth = false;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(n) = lower.strip_prefix("content-length:") {
            size = Some(n.trim().parse::<usize>().unwrap());
        }
        if lower.starts_with("authorization:") {
            assert!(!auth && lower.trim() == format!("authorization: bearer fixture-{key}"));
            auth = true;
        }
    }
    assert!(auth);
    let mut body = vec![0; size.unwrap()];
    reader.read_exact(&mut body).await.unwrap();
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains(expected) && !body.contains("残片"));
    reader.into_inner()
}

pub(in crate::desktop) async fn idle(listener: &TcpListener) {
    assert!(
        timeout(Duration::from_millis(20), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn b12_ordered_stream_switch_clears_partial_source_and_ends_once() {
    timeout(LIMIT, async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        let plan = RunMode::Resident.plan(Some(config(&server, "'a','b','google-web'", true))).unwrap();
        for success in [true, false] {
            let service = assemble(plan.ordered_config().unwrap(), &google);
            let mut session = Session::default();
            let id = session.begin();
            let (tx, mut rx) = unbounded_channel();
            let mut popup = Popup::default();
            popup.reset(Some(id), Source::from(&service));
            assert!(finish_lookup(&mut session, id, Ok(Lookup::Text(INPUT.into())), &service, &Handle::current(), &tx));
            drop(tx);
            let mut first = receive(&server, "a", 0).await;
            first.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{PART}").as_bytes()).await.unwrap();
            for step in 0..2 {
                let event = rx.recv().await.unwrap();
                let attempt = event.attempt();
                popup.apply_service(&service, attempt, session.take_update(event).unwrap());
                popup.assert_no_write();
                if step == 1 {
                    assert_eq!(popup.visible_source(), Some(Source::OpenAi(1)));
                }
            }
            idle(&server).await;
            drop(first);
            let second = receive(&server, "b", 1).await;
            let reset = rx.recv().await.unwrap();
            let attempt = reset.attempt();
            let update = session.take_update(reset).unwrap();
            assert_eq!(update, Update::Reset);
            popup.apply_service(&service, attempt, update);
            popup.assert_cleared();
            if success {
                Endpoints::respond(second, "200 OK", SUCCESS).await;
            } else {
                Endpoints::respond(second, "429 Too Many Requests", "").await;
            }
            let mut ends = vec![];
            while let Some(event) = rx.recv().await {
                let attempt = event.attempt();
                let update = session.take_update(event).unwrap();
                if let Update::End(result) = update {
                    ends.push(result);
                }
                popup.apply_service(&service, attempt, update);
                if ends.is_empty() { popup.assert_no_write(); }
            }
            if success {
                assert_eq!(ends, [Ok(())]);
                popup.assert_result(Source::OpenAi(2), "按自己的节奏阅读。");
            } else {
                assert_eq!(ends, [Err(Failure::Quota)]);
                popup.assert_failure(Failure::Quota);
            }
            assert!(!session.accepts(id));
            idle(&server).await;
            google.assert_idle().await;
        }
    }).await.unwrap();
}

#[tokio::test]
async fn b12_missing_credentials_skip_only_authorized_candidates() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let disabled = config(&server, "'a','b'", false);
    assert!(ordered(&disabled, |_| panic!(), || panic!(), |_| panic!()).is_err());
    let plan = RunMode::Resident.plan(Some(disabled)).unwrap();
    assert!(matches!(
        plan.assemble(|| panic!()).unwrap(),
        Service::Dictionary
    ));
    let explicit = RunMode::Service(Provider::Offline)
        .plan(Some(config(&server, "'a','b'", true)))
        .unwrap();
    assert!(explicit.ordered_config().is_none());
    assert!(matches!(
        explicit.assemble(|| panic!()).unwrap(),
        Service::Dictionary
    ));

    let enabled = config(&server, "'a','b'", true);
    let mut reads = 0;
    let service = ordered(
        &enabled,
        |_| {
            reads += 1;
            if reads == 1 {
                Err(CredentialError::Missing)
            } else {
                Ok("fixture-1".into())
            }
        },
        || panic!(),
        |_| panic!(),
    )
    .unwrap();
    assert_eq!(reads, 2);
    assert_eq!(Source::from(&service), Source::OpenAi(2));
    assert!(
        ordered(
            &enabled,
            |_| Err(CredentialError::Missing),
            || panic!(),
            |_| panic!()
        )
        .is_err()
    );
    idle(&server).await;
}

#[tokio::test]
async fn b12_restrictions_stop_and_google_modes_cannot_bridge_through_ai() {
    timeout(LIMIT, async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        for (status, expected) in [
            ("401 Unauthorized", Failure::Denied),
            ("403 Forbidden", Failure::Denied),
            ("429 Too Many Requests", Failure::Quota),
            ("400 Bad Request", Failure::InvalidRequest),
        ] {
            let service = assemble(&config(&server, "'a','b'", true), &google);
            let mut session = Session::default();
            let id = session.begin();
            let (tx, mut rx) = unbounded_channel();
            assert!(finish_lookup(
                &mut session,
                id,
                Ok(Lookup::Text(INPUT.into())),
                &service,
                &Handle::current(),
                &tx
            ));
            drop(tx);
            Endpoints::respond(receive(&server, "a", 0).await, status, "").await;
            assert_eq!(
                session.take_update(rx.recv().await.unwrap()),
                Some(Update::Reset)
            );
            assert_eq!(
                session.take_update(rx.recv().await.unwrap()),
                Some(Update::End(Err(expected)))
            );
            assert!(rx.recv().await.is_none());
            idle(&server).await;
        }
        // 部分兼容端点在请求流式输出时仍以 HTTP 200 和 JSON 报告配额限制。
        let service = assemble(&config(&server, "'a','b'", true), &google);
        let mut session = Session::default();
        let id = session.begin();
        let (tx, mut rx) = unbounded_channel();
        assert!(finish_lookup(&mut session, id, Ok(Lookup::Text(INPUT.into())), &service, &Handle::current(), &tx));
        drop(tx);
        let mut socket = receive(&server, "a", 0).await;
        let body = r#"{"error":{"code":"insufficient_quota"}}"#;
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        assert_eq!(session.take_update(rx.recv().await.unwrap()), Some(Update::Reset));
        assert_eq!(session.take_update(rx.recv().await.unwrap()), Some(Update::End(Err(Failure::Quota))));
        assert!(rx.recv().await.is_none());
        idle(&server).await;
        for (order, provider, key) in [
            ("'google-web','a','google-cloud'", Provider::GoogleWeb, 0),
            ("'google-cloud','a','google-web'", Provider::GoogleCloud, 1),
        ] {
            let service = assemble(&config(&server, order, true), &google);
            let mut session = Session::default();
            let id = session.begin();
            let (tx, mut rx) = unbounded_channel();
            assert!(finish_lookup(
                &mut session,
                id,
                Ok(Lookup::Text(INPUT.into())),
                &service,
                &Handle::current(),
                &tx
            ));
            drop(tx);
            let (socket, actual, _) = google.pending(Sample::English).await;
            assert_eq!(actual, provider);
            Endpoints::respond(socket, "502 Bad Gateway", "").await;
            Endpoints::respond(
                receive(&server, "a", key).await,
                "503 Service Unavailable",
                "",
            )
            .await;
            for expected in [
                Update::Reset,
                Update::Reset,
                Update::End(Err(Failure::Unavailable)),
            ] {
                assert_eq!(
                    session.take_update(rx.recv().await.unwrap()),
                    Some(expected)
                );
            }
            assert!(rx.recv().await.is_none());
            idle(&server).await;
            google.assert_idle().await;
        }
    })
    .await
    .unwrap();
}
