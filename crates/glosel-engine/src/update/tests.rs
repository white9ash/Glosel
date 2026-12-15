use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

async fn server() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

fn probe(
    listener: &TcpListener,
    deadline: Duration,
) -> tokio::task::JoinHandle<Result<Update, CheckError>> {
    let url = format!(
        "http://{}/repos/white9ash/Glosel/releases/latest",
        listener.local_addr().unwrap()
    );
    tokio::spawn(fetch(Client::builder().no_proxy(), url, deadline))
}

async fn receive(listener: &TcpListener) -> TcpStream {
    timeout(Duration::from_secs(3), async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
            assert!(request.len() < 4096);
        }
        let text = String::from_utf8(request).unwrap();
        let mut headers = text.lines();
        assert_eq!(
            headers.next(),
            Some("GET /repos/white9ash/Glosel/releases/latest HTTP/1.1")
        );
        let mut headers: Vec<_> = headers
            .filter(|line| !line.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        headers.sort();
        assert_eq!(
            headers,
            [
                "accept: application/vnd.github+json".to_string(),
                format!("host: {}", listener.local_addr().unwrap()),
                "user-agent: glosel".to_string()
            ]
        );
        socket
    })
    .await
    .unwrap()
}

fn metadata(version: &str) -> String {
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "html_url": format!("https://github.com/white9ash/Glosel/releases/tag/v{version}"),
        "draft": false, "prerelease": false
    })
    .to_string()
}

async fn respond(status: u16, body: &str) -> Result<Update, CheckError> {
    let listener = server().await;
    let job = probe(&listener, TIMEOUT);
    let mut socket = receive(&listener).await;
    // 若客户端错误跟随重定向，目标仍为本机回环，绝不访问外部服务。
    let reply = format!(
        "HTTP/1.1 {status} Test\r\nLocation: http://{}/other\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        listener.local_addr().unwrap(),
        body.len()
    );
    socket.write_all(reply.as_bytes()).await.unwrap();
    let result = timeout(Duration::from_secs(3), job).await.unwrap().unwrap();
    assert!(
        timeout(Duration::from_millis(20), listener.accept())
            .await
            .is_err()
    );
    result
}

#[tokio::test]
async fn c22_anonymous_check_only_offers_a_newer_official_page() {
    assert_eq!(respond(200, &metadata(VERSION)).await, Ok(Update::Current));
    assert_eq!(respond(200, &metadata("0.0.0")).await, Ok(Update::Ahead));
    let Ok(Update::Available(release)) = respond(200, &metadata("65535.0.0")).await else {
        panic!("未返回新版");
    };
    assert_eq!(
        release.page(),
        "https://github.com/white9ash/Glosel/releases/tag/v65535.0.0"
    );
}

#[tokio::test]
async fn c22_rejects_redirects_errors_and_untrusted_metadata() {
    for (code, expected) in [
        (302, CheckError::Unavailable),
        (404, CheckError::NotFound),
        (403, CheckError::Restricted),
        (429, CheckError::Restricted),
        (503, CheckError::Unavailable),
    ] {
        assert_eq!(respond(code, "private response").await, Err(expected));
    }
    let wrong = metadata("65535.0.0").replace("github.com/", "github.com.invalid/");
    assert_eq!(
        respond(200, &wrong).await,
        Err(CheckError::Metadata(ReleaseError::UntrustedPage))
    );
    assert_eq!(
        respond(200, "private response").await,
        Err(CheckError::Metadata(ReleaseError::InvalidMetadata))
    );
    assert_eq!(
        respond(200, &" ".repeat(MAX_BYTES + 1)).await,
        Err(CheckError::TooLarge)
    );
}

#[tokio::test]
async fn c22_body_timeout_connection_failure_cancel_and_retry() {
    let listener = server().await;
    let job = probe(&listener, Duration::from_millis(500));
    let mut socket = receive(&listener).await;
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\n{")
        .await
        .unwrap();
    assert_eq!(job.await.unwrap(), Err(CheckError::Timeout));

    let job = probe(&listener, TIMEOUT);
    drop(receive(&listener).await);
    assert_eq!(job.await.unwrap(), Err(CheckError::Network));

    let job = probe(&listener, TIMEOUT);
    let mut socket = receive(&listener).await;
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    let closed = timeout(Duration::from_secs(2), socket.read_u8())
        .await
        .unwrap();
    assert!(closed.is_err());
    assert_eq!(respond(200, &metadata(VERSION)).await, Ok(Update::Current));
}
