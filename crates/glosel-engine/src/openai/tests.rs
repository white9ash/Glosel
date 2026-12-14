use super::*;
use glosel_core::config::{Config, TranslationService};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const LIMIT: Duration = Duration::from_secs(4);
const SUCCESS: &str = r#"{"choices":[{"message":{"content":"按自己的节奏阅读。"}}]}"#;

async fn fixture() -> (TcpListener, Config) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = Config::parse(&format!(
        r#"version=1
translation.order=['test']
[[translation.openai]]
id="test"
base_url="http://{}/PRIVATE/v1/"
model="example"
system_prompt="PRIVATE"
stream=true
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
async fn receive(listener: &TcpListener) -> TcpStream {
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
    assert!(
        payload
            == json!({"model":"example","stream":false,"messages":[
                {"role":"system","content":"请将用户提供的原文翻译为简体中文，只输出译文。"},
                {"role":"user","content":"Read at your own pace."}
            ]})
    );
    reader.into_inner()
}

#[tokio::test]
async fn b10_probe_uses_public_input_once_and_redacts_errors() {
    let (listener, config) = fixture().await;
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
            let mut socket = receive(&listener).await;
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
    let (listener, config) = fixture().await;
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/other\r\nContent-Length: 0\r\n\r\n",
        second.local_addr().unwrap()
    );
    for (reply, expected) in [
        (redirect.as_str(), Failure::Unavailable),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{",
            Failure::Timeout,
        ),
    ] {
        let server = async {
            let mut socket = receive(&listener).await;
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
