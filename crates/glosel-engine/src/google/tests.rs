use super::*;
mod recovery;
use glosel_core::{Event, PauseReason, Session, Update};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    runtime::Handle,
    sync::mpsc::unbounded_channel,
    time::timeout,
};

const SUCCESS: &str = r#"{"data":{"translations":[{"translatedText":"按自己的节奏阅读。\n📖","detectedSourceLanguage":"en"}]}}"#;
const LIMIT: Duration = Duration::from_secs(3);

// 真实回环连接先收齐请求，再推进超时。恢复时钟后才继续等待套接字。
async fn elapse(seconds: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(seconds)).await;
    tokio::time::resume();
}

async fn fixture(web: bool) -> (Google, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let engine = Google::loopback(listener.local_addr().unwrap().port(), web).unwrap();
    (engine, listener)
}

// 只绑定临时回环端口。读完一条 HTTP/1.1 消息后由测试决定何时回复。
async fn receive_request(
    listener: &TcpListener,
    method: &str,
    path: &str,
    byok: bool,
) -> (TcpStream, Vec<u8>) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    // 断言失败时也不输出带原文的查询串和凭据。
    assert!(line == format!("{method} {path} HTTP/1.1\r\n"));
    let mut len = None;
    let mut key = false;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.trim().split_once(": ").unwrap();
        match name.to_ascii_lowercase().as_str() {
            "x-goog-api-key" => {
                assert!(value == "fixture");
                key = true;
            }
            "content-length" => len = Some(value.parse::<usize>().unwrap()),
            "cookie" | "authorization" => panic!("禁止发送额外身份信息"),
            _ => {}
        }
    }
    assert_eq!(key, byok);
    let mut body = vec![0; len.unwrap_or(0)];
    reader.read_exact(&mut body).await.unwrap();
    (reader.into_inner(), body)
}

async fn receive(listener: &TcpListener, expected: &str) -> TcpStream {
    let (socket, body) = receive_request(listener, "POST", "/language/translate/v2", true).await;
    assert!(
        serde_json::from_slice::<Value>(&body).unwrap()
            == json!({"q":expected, "format":"text", "target":"zh-CN"})
    );
    socket
}

async fn web_call(status: &str, body: &str) -> Result<(String, String), Failure> {
    let (engine, listener) = fixture(true).await;
    let shared = engine.clone();
    let result = tokio::spawn(async move { engine.translate_detected("A & B\n文").await });
    timeout(LIMIT, async {
        let target = "/translate_a/single?client=gtx&sl=auto&tl=zh-CN&hl=en&dt=at&dt=bd&dt=ex&dt=ld&dt=md&dt=qca&dt=rw&dt=rm&dt=ss&dt=t&source=bh&ssel=0&tsel=0&kc=1&tk=672840.815164&q=A%20%26%20B%0A%E6%96%87";
        let (mut socket, data) = receive_request(&listener, "GET", target, false).await;
        assert!(data.is_empty());
        reply(&mut socket, status, body).await;
        let outcome = result.await.unwrap();
        drop(listener);
        if outcome.is_ok() {
            assert_eq!(shared.translate_detected("A & B\n文").await, outcome);
        } else if matches!(outcome, Err(Failure::Paused { .. })) {
            assert_eq!(shared.translate_detected("another").await, outcome);
        }
        outcome
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn fixed_english_probe_distinguishes_server_response_from_local_cooldown() {
    let (cloud, _) = fixture(false).await;
    assert!(matches!(
        cloud.check_web_english().await,
        Err(Failure::Unavailable)
    ));
    let (engine, listener) = fixture(true).await;
    let text = "Read at your own pace.";
    let path = web::url("/translate_a/single", text, "auto").replace("sl=auto", "sl=en-US");
    assert!(path.ends_with("&tk=406381.1817&q=Read%20at%20your%20own%20pace."));
    let run = engine.clone();
    let task = tokio::spawn(async move { run.check_web_english().await });
    timeout(LIMIT, async {
        let (mut socket, body) = receive_request(&listener, "GET", &path, false).await;
        assert!(body.is_empty());
        reply(
            &mut socket,
            "429 Too Many Requests\r\nContent-Type: text/html; charset=utf-8\r\nRetry-After: 123",
            "Unusual traffic. private-detail",
        )
        .await;
        let report = task.await.unwrap().unwrap();
        assert_eq!(report.status, 429);
        assert_eq!(report.media, "html");
        assert!(report.retry_header);
        assert_eq!(report.retry_after, Some(Duration::from_secs(123)));
        assert_eq!(report.outcome, Err(Failure::WebRateLimited));
        assert_eq!(report.category, "unusual_traffic");
        assert!(!format!("{report:?}").contains("private-detail"));
        assert!(matches!(
            engine.check_web_english().await,
            Err(Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 123
            })
        ));
        assert_eq!(
            engine.translate_detected("different").await,
            Err(Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 123
            })
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn no_retry_after_does_not_report_local_default_as_server_advice() {
    let (engine, listener) = fixture(true).await;
    let run = engine.clone();
    let task = tokio::spawn(async move { run.check_web_english().await });
    timeout(LIMIT, async {
        let path = web::url("/translate_a/single", "Read at your own pace.", "en-US");
        let (mut socket, _) = receive_request(&listener, "GET", &path, false).await;
        reply(
            &mut socket,
            "429 Too Many Requests\r\nContent-Type: text/html",
            "<html>server-details</html>",
        )
        .await;
        let report = task.await.unwrap().unwrap();
        assert_eq!(report.status, 429);
        assert_eq!(report.media, "html");
        assert_eq!(report.category, "unspecified");
        assert!(!report.retry_header);
        assert_eq!(report.retry_after, None);
        assert!(!format!("{report:?}").contains("server-details"));
        drop(listener);
        assert!(matches!(
            engine.check_web_english().await,
            Err(Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 60
            })
        ));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn fixed_english_probe_reports_success_and_never_caches_diagnostic_data() {
    let (engine, listener) = fixture(true).await;
    let text = "Read at your own pace.";
    let path = web::url("/translate_a/single", text, "en-US");
    let run = engine.clone();
    let task = tokio::spawn(async move { run.check_web_english().await });
    timeout(LIMIT, async {
        let (mut socket, _) = receive_request(&listener, "GET", &path, false).await;
        reply(
            &mut socket,
            "200 OK\r\nContent-Type: application/json",
            r#"[[["公开译文"]],null,"en"]"#,
        )
        .await;
        let report = task.await.unwrap().unwrap();
        assert_eq!(report.outcome, Ok(()));
        assert_eq!(report.category, "translated");
        assert!(!report.retry_header);
        assert_eq!(report.retry_after, None);
        assert!(!format!("{report:?}").contains("公开译文"));
        assert!(engine.state.lock().await.lookup(text).unwrap().is_none());
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn web_get_without_key_combines_only_translated_segments_and_caches_success() {
    let body = r#"[[["第一段。\n","A"],null,["第二段。","B"],[null,null,"读音"]],[["词典"]],"en"]"#;
    assert_eq!(
        web_call("200 OK", body).await,
        Ok(("第一段。\n第二段。".into(), "en".into()))
    );
}

#[tokio::test]
async fn web_rejection_never_retries_or_requests_a_key() {
    for (status, reason) in [
        (
            "429 Too Many Requests",
            Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 60,
            },
        ),
        (
            "429 Too Many Requests\r\nRetry-After: 120",
            Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 120,
            },
        ),
        ("414 URI Too Long", Failure::TooLong),
        (
            "403 Forbidden",
            Failure::Paused {
                reason: PauseReason::WebDenied,
                seconds: 60,
            },
        ),
        (
            "503 Service Unavailable\r\nRetry-After: 17",
            Failure::Paused {
                reason: PauseReason::Busy,
                seconds: 17,
            },
        ),
        ("200 OK", Failure::InvalidResponse),
    ] {
        assert_eq!(
            web_call(status, "<html>unavailable</html>").await,
            Err(reason)
        );
    }
}

#[test]
fn web_rejects_missing_language_or_incomplete_segments() {
    for body in [
        r#"[[["正文"]]]"#,
        r#"[[],null,"en"]"#,
        r#"[[[" "]],null,"en"]"#,
        r#"[[["部分"],[null,"B"]],null,"en"]"#,
        r#"[[[null,null,"音译"]],null,"en"]"#,
        r#"[[["部分"],{}],null,"en"]"#,
    ] {
        assert_eq!(web::parse(body.as_bytes()), Err(Failure::InvalidResponse));
    }
}

async fn reply(socket: &mut TcpStream, status: &str, body: &str) {
    let frame = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(frame.as_bytes()).await.unwrap();
}

#[tokio::test]
async fn cloud_keeps_cached_results_during_quota_pause_and_recovers_only_on_demand() {
    let (engine, listener) = fixture(false).await;
    let request = |text: &'static str| {
        let clone = engine.clone();
        tokio::spawn(async move { clone.translate_detected(text).await })
    };
    timeout(LIMIT + Duration::from_secs(5), async {
        let saved = request("saved");
        reply(&mut receive(&listener, "saved").await, "200 OK", SUCCESS).await;
        let translation = saved.await.unwrap().unwrap();
        let blocked = request("blocked");
        reply(
            &mut receive(&listener, "blocked").await,
            "403 Forbidden\r\nRetry-After: 5",
            "quotaExceeded",
        )
        .await;
        let paused = Err(Failure::Paused {
            reason: PauseReason::Quota,
            seconds: 5,
        });
        assert_eq!(blocked.await.unwrap(), paused);
        assert_eq!(
            engine.translate_detected("saved").await,
            Ok(translation.clone())
        );
        assert_eq!(engine.translate_detected("other").await, paused);
        assert!(
            timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
        elapse(5).await;
        assert!(
            timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
        let recovered = request("new");
        reply(&mut receive(&listener, "new").await, "200 OK", SUCCESS).await;
        assert_eq!(recovered.await.unwrap(), Ok(translation));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cloud_denial_and_quota_pause_only_the_failing_instance() {
    for (status, reason) in [
        ("401 Unauthorized", PauseReason::Denied),
        ("403 Forbidden", PauseReason::Denied),
        (
            "429 Too Many Requests\r\nRetry-After: invalid",
            PauseReason::Quota,
        ),
    ] {
        let (engine, listener) = fixture(false).await;
        let (other, _) = fixture(false).await;
        let clone = engine.clone();
        let call = tokio::spawn(async move { clone.translate_detected("public").await });
        timeout(LIMIT, async {
            reply(&mut receive(&listener, "public").await, status, "private").await;
            let expected = Err(Failure::Paused {
                reason,
                seconds: 60,
            });
            assert_eq!(call.await.unwrap(), expected);
            assert_eq!(engine.translate_detected("next").await, expected);
            assert_eq!(other.state.lock().await.lookup("public"), Ok(None));
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn mixed_google_modes_never_receive_each_others_text_even_on_transient_failure() {
    for web_first in [true, false] {
        let (first, listener) = fixture(web_first).await;
        let (second, unused) = fixture(!web_first).await;
        assert!(!first.allows_fallback(&first.clone()));
        let mut session = Session::default();
        let id = session.begin();
        let (tx, mut rx) = unbounded_channel();
        assert!(session.submit(
            id,
            "public",
            vec![first, second],
            LIMIT,
            &Handle::current(),
            tx
        ));
        timeout(LIMIT, async {
            let mut socket = if web_first {
                let path = web::url("/translate_a/single", "public", "auto");
                receive_request(&listener, "GET", &path, false).await.0
            } else {
                receive(&listener, "public").await
            };
            reply(&mut socket, "502 Bad Gateway", "").await;
            assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
            let error = if web_first {
                Failure::WebUnavailable
            } else {
                Failure::Unavailable
            };
            assert_eq!(rx.recv().await.unwrap().1, Update::End(Err(error)));
            assert!(
                timeout(Duration::from_millis(50), unused.accept())
                    .await
                    .is_err()
            );
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn paused_and_oversized_queries_stop_even_with_another_configured_candidate() {
    let (first, primary) = fixture(false).await;
    let (second, secondary) = fixture(false).await;
    first
        .state
        .lock()
        .await
        .failed(Failure::Quota, Some(429), None);
    let mut session = Session::default();
    for (text, expected) in [
        (
            "public".to_owned(),
            Failure::Paused {
                reason: PauseReason::Quota,
                seconds: 60,
            },
        ),
        ("x".repeat(100_001), Failure::TooLong),
    ] {
        let (tx, mut rx) = unbounded_channel();
        let id = session.begin();
        assert!(session.submit(
            id,
            &text,
            vec![first.clone(), second.clone()],
            LIMIT,
            &Handle::current(),
            tx
        ));
        assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
        assert_eq!(rx.recv().await.unwrap().1, Update::End(Err(expected)));
    }
    for listener in [primary, secondary] {
        assert!(
            timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn session_fallback_sends_only_selection_and_emits_one_complete_result() {
    let (first, unavailable) = fixture(false).await;
    let (second, success) = fixture(false).await;
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    let text = "Read at your own pace.\n<&> 📖";
    assert!(session.submit(
        id,
        &format!("  {text}  "),
        vec![first, second],
        LIMIT,
        &Handle::current(),
        tx
    ));
    timeout(LIMIT, async {
        let mut socket = receive(&unavailable, text).await;
        reply(&mut socket, "502 Bad Gateway", "sensitive detail").await;
        let mut socket = receive(&success, text).await;
        reply(&mut socket, "200 OK", SUCCESS).await;
        for expected in [
            Update::Reset,
            Update::Reset,
            Update::Chunk("按自己的节奏阅读。\n📖".into()),
            Update::Language(glosel_core::speech::Language::parse("en").unwrap()),
            Update::End(Ok(())),
        ] {
            assert_eq!(
                session.take_update(rx.recv().await.unwrap()),
                Some(expected)
            );
        }
        assert!(!session.accepts(id));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn web_session_releases_pending_request_on_replace_close_and_timeout() {
    let (engine, listener) = fixture(true).await;
    let mut session = Session::default();
    let (tx, mut rx) = unbounded_channel();
    let start = |session: &mut Session, text: &str, limit| {
        let id = session.begin();
        assert!(session.submit(
            id,
            text,
            vec![engine.clone()],
            limit,
            &Handle::current(),
            tx.clone()
        ));
        id
    };
    let en = "Read at your own pace.";
    let ja = "これはペンです。";
    let en_path = web::url("/translate_a/single", en, "auto");
    let ja_path = web::url("/translate_a/single", ja, "auto");
    timeout(LIMIT * 2, async {
        // 保持首个 GET 悬挂，第二次请求必须释放共享锁，并丢弃排队的旧事件。
        let old = start(&mut session, en, LIMIT);
        let (mut first, _) = receive_request(&listener, "GET", &en_path, false).await;
        let current = start(&mut session, ja, LIMIT);
        assert_eq!(first.read(&mut [0; 1]).await.unwrap_or(0), 0);
        let (mut second, _) = receive_request(&listener, "GET", &ja_path, false).await;
        reply(&mut second, "200 OK", r#"[[["测试译文"]],null,"ja"]"#).await;
        let stale = rx.recv().await.unwrap();
        assert_eq!(stale.0, old);
        assert!(session.take_update(stale).is_none());
        for update in [
            Update::Reset,
            Update::Chunk("测试译文".into()),
            Update::Language(glosel_core::speech::Language::parse("ja").unwrap()),
            Update::End(Ok(())),
        ] {
            let event = rx.recv().await.unwrap();
            assert_eq!(event.0, current);
            assert_eq!(session.take_update(event), Some(update));
        }
        start(&mut session, en, LIMIT);
        let (mut closing, _) = receive_request(&listener, "GET", &en_path, false).await;
        session.close();
        assert_eq!(closing.read(&mut [0; 1]).await.unwrap_or(0), 0);
        assert!(session.take_update(rx.recv().await.unwrap()).is_none());
        start(&mut session, en, LIMIT);
        let (_stalled, _) = receive_request(&listener, "GET", &en_path, false).await;
        elapse(LIMIT.as_secs()).await;
        assert_eq!(
            session.take_update(rx.recv().await.unwrap()),
            Some(Update::Reset)
        );
        assert_eq!(
            session.take_update(rx.recv().await.unwrap()),
            Some(Update::End(Err(Failure::Timeout)))
        );
        let mut state = engine.state.lock().await;
        assert!(state.lookup(en).unwrap().is_none());
        assert_eq!(
            state.lookup(ja).unwrap(),
            Some(("测试译文".into(), "ja".into()))
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn closing_an_inflight_request_drops_http_and_prevents_fallback() {
    let (engine, listener) = fixture(false).await;
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    session.submit(
        id,
        "cancel",
        vec![engine.clone(), engine],
        LIMIT,
        &Handle::current(),
        tx,
    );
    timeout(LIMIT, async {
        let mut socket = receive(&listener, "cancel").await;
        session.close();
        assert_eq!(socket.read(&mut [0; 1]).await.unwrap_or(0), 0);
        assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
        assert!(rx.recv().await.is_none());
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn stalled_response_hits_session_deadline() {
    let (engine, listener) = fixture(false).await;
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    session.submit(id, "wait", vec![engine], LIMIT, &Handle::current(), tx);
    timeout(LIMIT * 2, async {
        let _socket = receive(&listener, "wait").await;
        elapse(LIMIT.as_secs()).await;
        assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
        let Event(current, update) = rx.recv().await.unwrap();
        assert_eq!(current, id);
        assert_eq!(update, Update::End(Err(Failure::Timeout)));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn oversized_response_cannot_emit_partial_translation() {
    let (engine, listener) = fixture(false).await;
    let client = tokio::spawn(async move {
        engine
            .translate("bounded", |_| panic!("无效响应不能发出片段"))
            .await
    });
    timeout(LIMIT, async {
        let mut socket = receive(&listener, "bounded").await;
        // 补空格后依旧是可解析的 JSON，必须在解码前拒绝。
        reply(
            &mut socket,
            "200 OK",
            &format!("{SUCCESS}{}", " ".repeat(MAX_RESPONSE)),
        )
        .await;
        assert_eq!(client.await.unwrap(), Err(Failure::InvalidResponse));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn redirects_are_never_followed() {
    let (engine, listener) = fixture(false).await;
    let location = engine.test_url.clone().unwrap();
    let client = tokio::spawn(async move { engine.translate_detected("test").await });
    timeout(LIMIT, async {
        let mut socket = receive(&listener, "test").await;
        reply(
            &mut socket,
            &format!("307 Redirect\r\nLocation: {location}"),
            "",
        )
        .await;
        assert_eq!(client.await.unwrap(), Err(Failure::Unavailable));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn empty_oversize_and_invalid_keys_are_rejected_before_io() {
    for key in ["", " ", "fixture\n"] {
        assert!(matches!(Google::new(key), Err(Failure::Denied)));
    }
    let (engine, _) = fixture(false).await;
    assert!(matches!(engine.access, Access::Cloud(ref key) if key.is_sensitive()));
    assert_eq!(
        engine.translate_detected(" \n ").await,
        Err(Failure::InvalidRequest)
    );
    for text in ["📖".repeat(25_001), "\nA".repeat(40_000)] {
        assert_eq!(
            engine.translate_detected(&text).await,
            Err(Failure::TooLong)
        );
    }
}

#[test]
fn rejects_partial_blank_or_malformed_success() {
    for body in [
        "<html>",
        "{}",
        r#"{"data":{"translations":[]}}"#,
        r#"{"data":{"translations":[{},{}]}}"#,
        r#"{"data":{"translations":[{"translatedText":"  ","detectedSourceLanguage":"en"}]}}"#,
        r#"{"data":{"translations":[{"translatedText":"中文"}]}}"#,
    ] {
        assert_eq!(
            parse_cloud(StatusCode::OK, body.as_bytes()),
            Err(Failure::InvalidResponse)
        );
    }
}

#[test]
fn failure_categories_never_expose_response_text() {
    for (code, failure) in [
        (400, Failure::InvalidRequest),
        (401, Failure::Denied),
        (403, Failure::Denied),
        (429, Failure::Quota),
        (503, Failure::Unavailable),
        (504, Failure::Timeout),
    ] {
        assert_eq!(
            parse_cloud(StatusCode::from_u16(code).unwrap(), b"detail"),
            Err(failure)
        );
    }
    assert_eq!(
        parse_cloud(StatusCode::FORBIDDEN, b"Daily Limit Exceeded"),
        Err(Failure::Quota)
    );
}
