use super::*;
mod cache;
use glosel_core::config::{Config, TranslationService};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const LIMIT: Duration = Duration::from_secs(4);
const SUCCESS: &str = r#"{"choices":[{"message":{"content":"按自己的节奏阅读。"}}]}"#;

async fn fixture(stream: bool) -> (TcpListener, Config) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = Config::parse(&format!(
        r#"version=1
translation.order=['test']
[[translation.openai]]
id="test"
base_url="http://{}/PRIVATE/v1/"
model="example"
system_prompt="PRIVATE"
stream={stream}
"#,
        listener.local_addr().unwrap()
    ))
    .unwrap();
    (listener, config)
}

fn service(config: &Config) -> &OpenAiService {
    let Some(TranslationService::OpenAi(ai)) = config.services().next() else {
        panic!()
    };
    ai
}

// 仅核对布尔条件，断言失败也不打印请求头和正文。
async fn receive(listener: &TcpListener, expected: Value) -> TcpStream {
    let mut reader = BufReader::new(listener.accept().await.unwrap().0);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    assert!(line == "POST /PRIVATE/v1/chat/completions HTTP/1.1\r\n");
    let mut size = None;
    let mut auth = 0;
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
            assert!(line.trim_end().ends_with(": Bearer fixture"));
            auth += 1;
        } else {
            assert!(
                !lower.contains("fixture")
                    && !lower.contains("cookie")
                    && !lower.contains("api-key")
            );
        }
    }
    assert_eq!(auth, 1);
    let mut body = vec![0; size.unwrap()];
    reader.read_exact(&mut body).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert!(payload == expected);
    reader.into_inner()
}

async fn receive_probe(listener: &TcpListener) -> TcpStream {
    receive(
        listener,
        json!({"model":"example","stream":false,"messages":[
            {"role":"system","content":"请将用户提供的原文翻译为简体中文，只输出译文。"},
            {"role":"user","content":"Read at your own pace."}
        ]}),
    )
    .await
}

#[tokio::test]
async fn b10_probe_uses_public_input_once_and_redacts_errors() {
    let (listener, config) = fixture(true).await;
    let service = service(&config);
    for key in ["", "fixture\nPRIVATE", "two words"] {
        assert_eq!(
            check_openai_connection(service, key).await,
            Err(Failure::Denied)
        );
    }
    let oversized = format!("{SUCCESS}{}", " ".repeat(64 * 1024));
    for (status, body, expected) in [
        ("200 OK", SUCCESS, Ok(())),
        ("401 Unauthorized", "PRIVATE fixture", Err(Failure::Denied)),
        ("403 Forbidden", "PRIVATE", Err(Failure::Denied)),
        ("429 Too Many Requests", "PRIVATE", Err(Failure::Quota)),
        (
            "500 Internal Server Error",
            "PRIVATE",
            Err(Failure::Unavailable),
        ),
        ("200 OK", "PRIVATE", Err(Failure::InvalidResponse)),
        (
            "200 OK",
            r#"{"choices":[{"message":{"content":" "}}]}"#,
            Err(Failure::InvalidResponse),
        ),
        (
            "200 OK",
            r#"{"error":{"message":"PRIVATE"},"choices":[{"message":{"content":"unexpected"}}]}"#,
            Err(Failure::InvalidResponse),
        ),
        ("200 OK", oversized.as_str(), Err(Failure::InvalidResponse)),
    ] {
        let server = async {
            let mut socket = receive_probe(&listener).await;
            let message = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(message.as_bytes()).await.unwrap();
        };
        let (result, ()) = timeout(LIMIT, async {
            tokio::join!(check_openai_connection(service, "fixture"), server)
        })
        .await
        .unwrap();
        assert_eq!(result, expected);
        if let Err(error) = result {
            let text = format!("{error:?} {error}");
            assert!(
                !["PRIVATE", "fixture", "127.0.0.1", SAMPLE]
                    .iter()
                    .any(|item| text.contains(item))
            );
        }
    }
    assert!(
        timeout(Duration::from_millis(20), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn b10_redirect_and_stalled_body_never_replay_a_key() {
    let (listener, config) = fixture(true).await;
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/other\r\nContent-Length: 0\r\n\r\n",
        second.local_addr().unwrap()
    );
    for (reply, expected) in [
        (redirect.as_str(), Failure::InvalidResponse),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{",
            Failure::Timeout,
        ),
    ] {
        let server = async {
            let mut socket = receive_probe(&listener).await;
            socket.write_all(reply.as_bytes()).await.unwrap();
            socket
        };
        let (result, _socket) = timeout(LIMIT, async {
            tokio::join!(
                check(service(&config), "fixture", Duration::from_millis(500)),
                server
            )
        })
        .await
        .unwrap();
        assert_eq!(result, Err(expected));
    }
    for socket in [&listener, &second] {
        assert!(
            timeout(Duration::from_millis(20), socket.accept())
                .await
                .is_err()
        );
    }
}

const INPUT: &str = "Hello!\nKeep going.";
const ANSWER: &str = "你好 👋\n继续。";
const PART: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n";
const DONE: &str = "data: [DONE]\n\n";
const HEAD: &[u8] =
    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";

async fn receive_translation(listener: &TcpListener, stream: bool) -> TcpStream {
    receive(
        listener,
        json!({"model":"example","stream":stream,"messages":[
            {"role":"system","content":"PRIVATE"},{"role":"user","content":INPUT}
        ]}),
    )
    .await
}

fn events() -> String {
    format!(
        concat!(
            "\u{feff}: ping\r\n\r\nid: 1\r\n",
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\"}},\"finish_reason\":null}}]}}\r\n\r\n",
            "{}",
            "data:{{\"choices\":[{{\"delta\":{{\"content\":\" \"}}}}]}}\r\r",
            "data: {{\"choices\":\r\ndata: [{{\"delta\":{{\"content\":\"👋\\n继续。\"}}}}]}}\r\n\r\n",
            "data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n",
            "data: {{\"choices\":[],\"usage\":{{}}}}\n\n{}"
        ),
        PART, DONE
    )
}

async fn translate_reply(
    stream: bool,
    body: &str,
) -> (Result<Option<Language>, Failure>, Vec<String>) {
    let (listener, config) = fixture(stream).await;
    let engine = OpenAi::new(service(&config), "fixture").unwrap();
    let server = async {
        let mut socket = receive_translation(&listener, stream).await;
        let kind = if stream {
            "text/event-stream"
        } else {
            "application/json"
        };
        let mut wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        ).into_bytes();
        // 每个 HTTP 块只携带一个字节，不依赖 TCP 包边界。
        for byte in body.bytes() {
            wire.extend_from_slice(&[b'1', b'\r', b'\n', byte, b'\r', b'\n']);
        }
        wire.extend_from_slice(b"0\r\n\r\n");
        socket.write_all(&wire).await.unwrap();
    };
    let mut pieces = vec![];
    let (result, ()) = timeout(LIMIT, async {
        tokio::join!(
            engine.translate(INPUT, |s| pieces.push(s.to_owned())),
            server
        )
    })
    .await
    .unwrap();
    (result, pieces)
}

#[tokio::test]
async fn b11_json_and_bytewise_sse_preserve_identical_text() {
    let json = json!({"choices":[{"message":{"role":"assistant","content":ANSWER},"finish_reason":"stop"}]});
    let (result, full) = translate_reply(false, &json.to_string()).await;
    assert_eq!(result, Ok(None));
    assert_eq!(full, [ANSWER]);
    let (result, parts) = translate_reply(true, &events()).await;
    assert_eq!(result, Ok(None));
    assert_eq!(parts, ["你好", " ", "👋\n继续。"]);
    assert_eq!(parts.concat(), full.concat());
}

#[test]
fn b11_decoder_handles_every_boundary_and_rejects_invalid_bytes() {
    let body = events();
    let mut decoder = stream::Decoder::default();
    let mut output = String::new();
    for (index, byte) in body.as_bytes().chunks(1).enumerate() {
        let done = decoder.push(byte, &mut |s| output.push_str(s)).unwrap();
        assert_eq!(done, index + 1 == body.len());
    }
    assert_eq!(output, ANSWER);
    for bytes in [
        b"data: \xff\n\n".to_vec(),
        vec![b'x'; MAX_REPLY + 1],
        format!(
            "data:{}\ndata:{}\n",
            "a".repeat(MAX_REPLY / 2),
            "a".repeat(MAX_REPLY / 2)
        )
        .into_bytes(),
    ] {
        assert_eq!(
            stream::Decoder::default().push(&bytes, &mut |_| panic!()),
            Err(Failure::InvalidResponse)
        );
    }
}

#[tokio::test]
async fn b11_invalid_or_unfinished_replies_never_succeed() {
    use Failure::*;
    for (body, expected) in [
        ("", InvalidResponse),
        ("{", InvalidResponse),
        (r#"{"choices":[]}"#, InvalidResponse),
        (
            r#"{"choices":[{"message":{"content":" "}}]}"#,
            InvalidResponse,
        ),
        (
            r#"{"choices":[{"message":{"content":42}}]}"#,
            InvalidResponse,
        ),
        (
            r#"{"choices":[{"message":{"content":"半句"},"finish_reason":"length"}]}"#,
            Interrupted,
        ),
        (
            r#"{"choices":[{"message":{"content":"半句","refusal":"PRIVATE"}}]}"#,
            InvalidRequest,
        ),
        (
            r#"{"choices":[{"message":{"content":"半句"},"finish_reason":null}]}"#,
            InvalidResponse,
        ),
    ] {
        let (result, parts) = translate_reply(false, body).await;
        assert_eq!(result, Err(expected));
        assert!(parts.is_empty());
    }
    let stop = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";
    for (tail, expected) in [
        ("", Interrupted),
        (stop, Interrupted),
        ("data: [DONE]\n", Interrupted),
        (
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":null}]}\n\ndata: [DONE]\n\n",
            Interrupted,
        ),
        ("data: {bad}\n\n", InvalidResponse),
        ("event: error\ndata: PRIVATE\n\n", InvalidResponse),
        (
            "data: {\"error\":{\"code\":\"insufficient_quota\"}}\n\n",
            Quota,
        ),
        (
            "data: {\"choices\":[{\"index\":1,\"delta\":{}}]}\n\n",
            InvalidResponse,
        ),
        (
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            Interrupted,
        ),
        (
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"content_filter\"}]}\n\n",
            InvalidRequest,
        ),
        (
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{}]}}]}\n\n",
            InvalidResponse,
        ),
        (format!("{stop}{PART}{DONE}").as_str(), InvalidResponse),
    ] {
        let (result, parts) = translate_reply(true, &format!("{PART}{tail}")).await;
        assert_eq!(result, Err(expected));
        assert_eq!(parts, ["你好"]);
    }
    for body in [DONE, &format!("{}{DONE}", PART.replace("你好", "  "))] {
        assert_eq!(translate_reply(true, body).await.0, Err(InvalidResponse));
    }
}

#[tokio::test]
async fn b11_truncated_http_body_preserves_only_provisional_output() {
    let (listener, config) = fixture(true).await;
    let engine = OpenAi::new(service(&config), "fixture").unwrap();
    let server = async {
        let mut socket = receive_translation(&listener, true).await;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 1024\r\n\r\n{PART}data: {{"
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
        socket.shutdown().await.unwrap();
    };
    let mut provisional = String::new();
    let (result, ()) = timeout(LIMIT, async {
        tokio::join!(engine.translate(INPUT, |s| provisional.push_str(s)), server)
    })
    .await
    .unwrap();
    assert_eq!(provisional, "你好");
    assert_eq!(result, Err(Failure::Interrupted));
    assert!(engine.cache.lock().await.get(INPUT).is_none());
}

#[tokio::test]
async fn b11_slow_stream_does_not_extend_request_deadline() {
    let (listener, config) = fixture(true).await;
    let engine = OpenAi::build(
        service(&config),
        "fixture",
        "PRIVATE",
        true,
        Duration::from_millis(500),
    )
    .unwrap();
    let server = async {
        let mut socket = receive_translation(&listener, true).await;
        socket.write_all(HEAD).await.unwrap();
        loop {
            if socket.write_all(PART.as_bytes()).await.is_err() {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    let mut parts = 0;
    let result = timeout(LIMIT, async {
        tokio::select! {
            result = engine.translate(INPUT, |_| parts += 1) => result,
            _ = server => unreachable!(),
        }
    })
    .await
    .unwrap();
    assert!(parts > 1);
    assert_eq!(result, Err(Failure::Timeout));
    assert!(engine.cache.lock().await.get(INPUT).is_none());
}

#[tokio::test]
async fn b11_session_delivers_before_eof_and_cancels_pending_read() {
    use glosel_core::{Session, Update};
    use tokio::{runtime::Handle, sync::mpsc::unbounded_channel};
    timeout(LIMIT, async {
        let (listener, config) = fixture(true).await;
        let engine = OpenAi::new(service(&config), "fixture").unwrap();
        assert_eq!(
            engine.translate(" \n", |_| panic!()).await,
            Err(Failure::InvalidRequest)
        );
        let mut session = Session::default();
        // 取消后同文必须重新请求，不能命中未完成的片段。
        for cancel in [true, false] {
            let (tx, mut rx) = unbounded_channel();
            let id = session.begin();
            assert!(session.submit(
                id,
                INPUT,
                vec![engine.clone()],
                LIMIT,
                &Handle::current(),
                tx
            ));
            let mut socket = receive_translation(&listener, true).await;
            socket.write_all(HEAD).await.unwrap();
            socket.write_all(PART.as_bytes()).await.unwrap();
            assert_eq!(
                session.take_update(rx.recv().await.unwrap()),
                Some(Update::Reset)
            );
            assert_eq!(
                session.take_update(rx.recv().await.unwrap()),
                Some(Update::Chunk("你好".into()))
            );
            if cancel {
                session.close();
            } else {
                socket.write_all(DONE.as_bytes()).await.unwrap();
                assert_eq!(
                    session.take_update(rx.recv().await.unwrap()),
                    Some(Update::End(Ok(())))
                );
            }
            assert!(!session.accepts(id));
            assert!(rx.recv().await.is_none());
            // 客户端应主动释放未读完的响应，不依赖服务端先关闭。
            assert!(!matches!(socket.read(&mut [0]).await, Ok(1)));
        }
    })
    .await
    .unwrap();
}
