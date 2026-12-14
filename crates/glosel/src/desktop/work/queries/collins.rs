//! 词典与普通翻译分别监听本机端口，确保不会提前请求或混用凭据。
use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    net::{TcpListener, TcpStream},
};

const RAW: &str = "unknown  phrase";
const LIMIT: Duration = Duration::from_secs(5);

fn configured(listener: &TcpListener, provider: &str) -> Config {
    Config::parse(&format!(
        "version=1\n[translation]\nprovider='{provider}'\ncollins_loopback_port={}",
        listener.local_addr().unwrap().port()
    ))
    .unwrap()
}

async fn receive(listener: &TcpListener) -> TcpStream {
    timeout(LIMIT, async {
        let mut reader = BufReader::new(listener.accept().await.unwrap().0);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(line, "POST /dictionary HTTP/1.1\r\n");
        let mut size = None;
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            let lower = line.to_ascii_lowercase();
            assert!(
                !["authorization", "cookie", "api-key", "fixture"]
                    .iter()
                    .any(|s| lower.contains(s))
            );
            if let Some(n) = lower.strip_prefix("content-length:") {
                size = Some(n.trim().parse::<usize>().unwrap());
            }
        }
        let expected = br#"{"query":"unknown phrase"}"#;
        assert_eq!(size, Some(expected.len()));
        let mut body = vec![0; expected.len()];
        reader.read_exact(&mut body).await.unwrap();
        assert_eq!(body, expected);
        reader.into_inner()
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn collins_hit_keeps_original_and_never_starts_translation_or_caches() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let servers = Endpoints::bind().await;
    let plan = RunMode::Resident
        .plan(Some(configured(&listener, "google-cloud")))
        .unwrap();
    let resolve = query::resolver(&plan, || Ok(None));
    let mut q = Queries::new(&plan, &servers, &resolve);
    for _ in 0..2 {
        q.click(RAW);
        assert!(
            timeout(Duration::from_millis(10), listener.accept())
                .await
                .is_err()
        );
        let (_, submitted, mut events) = q.submit();
        assert!(submitted);
        let socket = receive(&listener).await;
        servers.assert_idle().await;
        Endpoints::respond(socket, "200 OK", r#"{"headword":"unknown phrase","uk":"uk","us":"us","senses":[{"meaning":"释义一","pos":"n."},{"meaning":"释义二"}]}"#).await;
        let event = timeout(LIMIT, events.recv()).await.unwrap().unwrap();
        let update = q.flow.session.take_update(event).unwrap();
        assert!(
            matches!(&update, Update::Dictionary(entry) if entry.original == RAW
            && entry.phonetics.british.as_deref() == Some("uk") && entry.phonetics.american.as_deref() == Some("us"))
        );
        q.popup.apply(update);
        q.consume(
            timeout(LIMIT, events.recv()).await.unwrap().unwrap(),
            Some(Update::End(Ok(()))),
        );
        q.popup
            .assert_result(Source::CollinsLoopback, "n. 释义一\n释义二");
        servers.assert_idle().await;
    }
}

#[tokio::test]
async fn collins_miss_error_or_timeout_translates_the_original_once() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let servers = Endpoints::bind().await;
    let plan = RunMode::Resident
        .plan(Some(configured(&listener, "google-web")))
        .unwrap();
    let dir = Sandbox::new();
    install(&dir);
    let resolve = query::resolver(&plan, || query::open_in(dir.path()));
    for response in [
        Some(("200 OK", r#"{"headword":"unknown phrase","senses":[]}"#)),
        Some(("403 Forbidden", "")),
        Some((
            "200 OK",
            r#"{"headword":"other","senses":[{"meaning":"错配"}]}"#,
        )),
        Some(("200 OK", "bad json")),
        None,
    ] {
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.read_hotkey(RAW);
        let (_, _, mut events) = q.submit();
        let socket = receive(&listener).await;
        servers.assert_idle().await;
        if let Some((status, body)) = response {
            Endpoints::respond(socket, status, body).await;
        }
        timeout(LIMIT, async {
            servers.reply(Sample::UnknownPhrase).await;
            for update in translated("未知短语") {
                q.consume(events.recv().await.unwrap(), Some(update));
            }
        })
        .await
        .unwrap();
        q.popup.assert_result(Source::from(&q.service), "未知短语");
        servers.assert_idle().await;
    }
}

#[tokio::test]
async fn collins_cancel_drops_pending_socket_and_forbids_fallback() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let servers = Endpoints::bind().await;
    let plan = RunMode::Resident
        .plan(Some(configured(&listener, "google-web")))
        .unwrap();
    let dir = Sandbox::new();
    install(&dir);
    let resolve = query::resolver(&plan, || query::open_in(dir.path()));
    let mut q = Queries::new(&plan, &servers, &resolve);
    for close in [true, false] {
        q.read_hotkey(RAW);
        let (old, _, mut events) = q.submit();
        let mut socket = receive(&listener).await;
        if close {
            assert_eq!(q.flow.apply(Input::Close), Action::Clear);
        } else {
            q.hotkey("running", Expected::Entry("跑步")).await;
        }
        assert_eq!(
            timeout(LIMIT, socket.read(&mut [0; 1]))
                .await
                .unwrap()
                .unwrap_or(0),
            0
        );
        assert!(timeout(LIMIT, events.recv()).await.unwrap().is_none());
        q.consume(
            Event::local(old, Update::Dictionary(crate::popup::sample_entry("迟到"))),
            None,
        );
        servers.assert_idle().await;
    }
}

#[tokio::test]
async fn collins_requires_enabled_resident_online_mode_and_a_permitted_miss() {
    use glosel_core::config::Provider;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let servers = Endpoints::bind().await;
    assert!(Config::parse("version=1\ntranslation.collins_loopback_port=0").is_err());
    for p in [
        plan("google-web"),
        RunMode::Service(Provider::GoogleWeb)
            .plan(Some(configured(&listener, "google-web")))
            .unwrap(),
    ] {
        assert!(matches!(
            servers.assemble(&p, || unreachable!()).unwrap(),
            Service::Google(_, None)
        ));
    }
    let dir = Sandbox::new();
    install(&dir);
    for provider in ["offline", "google-web"] {
        let p = RunMode::Resident
            .plan(Some(configured(&listener, provider)))
            .unwrap();
        let resolve = query::resolver(&p, || query::open_in(dir.path()));
        let mut q = Queries::new(&p, &servers, &resolve);
        q.hotkey("running", Expected::Entry("跑步")).await;
        if provider == "offline" {
            q.hotkey(RAW, Expected::Failed(Failure::DictionaryMiss))
                .await;
        } else {
            q.hotkey(
                "これはペンです。",
                Expected::Request(Sample::Japanese, "这是一支笔。"),
            )
            .await;
            let local = |text, _| resolve(text, true);
            let mut restricted = Queries::new(&p, &servers, &local);
            restricted
                .hotkey(RAW, Expected::Failed(Failure::DictionaryMiss))
                .await;
        }
    }
    assert!(
        timeout(Duration::from_millis(10), listener.accept())
            .await
            .is_err()
    );
    servers.assert_idle().await;
}
