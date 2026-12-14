//! 保留监听端口，逐次核对请求。即使发生额外重试，也不能靠关闭端口伪装成零请求。
use super::*;

const INPUT: &str = "sample-selection";
const DETAIL: &str = "server-private-message";
type Outcome = Result<(String, String), Failure>;

struct Endpoint {
    engine: Google,
    listener: TcpListener,
}

impl Endpoint {
    async fn new(web: bool) -> Self {
        let (engine, listener) = fixture(web).await;
        Self { engine, listener }
    }

    async fn accept(&self, text: &str) -> TcpStream {
        if self.engine.is_web() {
            let path = web::url("/translate_a/single", text, "auto");
            let (socket, data) = receive_request(&self.listener, "GET", &path, false).await;
            assert!(data.is_empty());
            socket
        } else {
            receive(&self.listener, text).await
        }
    }

    async fn respond(&self, text: &str, status: &str, body: &str) -> Outcome {
        timeout(LIMIT, async {
            let (result, ()) = tokio::join!(self.engine.translate_detected(text), async {
                reply(&mut self.accept(text).await, status, body).await;
            });
            result
        })
        .await
        .unwrap()
    }

    async fn idle(&self) {
        assert!(
            timeout(Duration::from_millis(10), self.listener.accept())
                .await
                .is_err()
        );
    }

    async fn local(&self, text: &str) -> Outcome {
        let engine = self.engine.clone();
        tokio::select! {
            result = timeout(LIMIT, engine.translate_detected(text)) => result.unwrap(),
            _ = self.listener.accept() => panic!("本次查询不应发出 HTTP 请求"),
        }
    }

    async fn success(&self, text: &str, translated: &str) {
        let body = if self.engine.is_web() {
            json!([[[translated]], null, "en"])
        } else {
            json!({"data":{"translations":[{"translatedText": translated, "detectedSourceLanguage":"en"}]}})
        };
        let result = self.respond(text, "200 OK", &body.to_string()).await;
        assert!(result == Ok((translated.into(), "en".into())));
    }

    async fn cached(&self, text: &str, translated: &str) {
        assert!(self.local(text).await == Ok((translated.into(), "en".into())));
    }

    // 仅在已收到请求后断开、挂起或取消，确保故障来自本轮 HTTP。
    async fn pending(&self) -> (tokio::task::JoinHandle<Outcome>, TcpStream) {
        let engine = self.engine.clone();
        let task = tokio::spawn(async move { engine.translate_detected(INPUT).await });
        let socket = timeout(LIMIT, self.accept(INPUT)).await.unwrap();
        (task, socket)
    }

    fn empty_translation(&self) -> &'static str {
        if self.engine.is_web() {
            r#"[[["  ","server-private-message"]],null,"en"]"#
        } else {
            r#"{"data":{"translations":[{"translatedText":"  ","detectedSourceLanguage":"en"}]},"detail":"server-private-message"}"#
        }
    }
}

fn check_error<T>(result: Result<T, Failure>, expected: Failure) {
    let Err(error) = result else {
        panic!("异常响应不应产出译文")
    };
    let diagnostic = format!("{error} {error:?}");
    for marker in [
        INPUT,
        DETAIL,
        "http://",
        "https://",
        "fixture",
        "127.0.0.1",
        "q=",
    ] {
        assert!(!diagnostic.contains(marker), "错误中包含请求或响应数据");
    }
    assert!(std::error::Error::source(&error).is_none());
    assert_eq!(error, expected);
}

#[tokio::test]
async fn invalid_input_never_triggers_a_service_pause() {
    for web in [true, false] {
        let endpoint = Endpoint::new(web).await;
        // 网页按 Unicode 标量值限制，Cloud 还要检查转义后的实际 JSON 字节数。
        let long = if web {
            "📖".repeat(5_001)
        } else {
            "a\n".repeat(40_000)
        };
        for _ in 0..3 {
            check_error(endpoint.local(&long).await, Failure::TooLong);
            check_error(endpoint.local("　\n").await, Failure::InvalidRequest);
            check_error(
                endpoint.respond(INPUT, "400 Bad Request", DETAIL).await,
                Failure::InvalidRequest,
            );
        }
        endpoint.idle().await;
    }
}

#[tokio::test]
async fn invalid_retry_after_uses_the_default_instead_of_a_signed_delay() {
    let endpoint = Endpoint::new(true).await;
    check_error(
        endpoint
            .respond(INPUT, "429 Too Many Requests\r\nRetry-After: +7", DETAIL)
            .await,
        Failure::Paused {
            reason: PauseReason::WebLimit,
            seconds: 60,
        },
    );
}

#[tokio::test]
async fn only_clones_share_cached_translations_and_pause_state() {
    let web = Endpoint::new(true).await;
    let cloud = Endpoint::new(false).await;
    let other = Endpoint::new(true).await;
    // 相同原文必须各自命中当前实例，同一服务的新实例也不能复用之前的结果。
    web.success(INPUT, "网页").await;
    cloud.success(INPUT, "云端").await;
    other.success(INPUT, "另一实例").await;
    let paused = Failure::Paused {
        reason: PauseReason::WebLimit,
        seconds: 60,
    };
    check_error(
        web.respond("next", "429 Too Many Requests", DETAIL).await,
        paused,
    );
    check_error(web.local("next").await, paused);
    cloud.success("next", "云端仍可用").await;
    other.success("next", "独立状态").await;
    for (endpoint, saved) in [(&web, "网页"), (&cloud, "云端"), (&other, "另一实例")] {
        endpoint.cached(INPUT, saved).await;
        endpoint.idle().await;
    }
}

#[tokio::test]
async fn both_modes_stop_during_cooldown_and_only_resume_on_a_new_request() {
    use PauseReason::*;
    for (web, status, detail, reason, seconds) in [
        (
            true,
            "429 Too Many Requests\r\nRetry-After: 17",
            DETAIL,
            WebLimit,
            17,
        ),
        (true, "403 Forbidden", DETAIL, WebDenied, 60),
        (
            false,
            "429 Too Many Requests\r\nRetry-After: 0",
            DETAIL,
            Quota,
            60,
        ),
        (false, "403 Forbidden", DETAIL, Denied, 60),
        (
            false,
            "403 Forbidden\r\nRetry-After: 12",
            "quotaExceeded",
            Quota,
            12,
        ),
    ] {
        let endpoint = Endpoint::new(web).await;
        endpoint.success("saved", "可用").await;
        check_error(
            endpoint.respond(INPUT, status, detail).await,
            Failure::Paused { reason, seconds },
        );
        elapse(seconds / 2).await;
        endpoint.cached("saved", "可用").await;
        let blocked = endpoint.local("different").await;
        assert!(
            matches!(blocked, Err(Failure::Paused { reason: actual, seconds: left })
            if actual == reason && left > 0 && left <= seconds - seconds / 2)
        );
        endpoint.idle().await;
        elapse(seconds - seconds / 2).await;
        endpoint.idle().await;
        endpoint.success(INPUT, "已恢复").await;
        endpoint.cached(INPUT, "已恢复").await;
        endpoint.idle().await;
    }
}

#[tokio::test]
async fn disconnect_timeout_and_empty_result_count_but_cancellation_and_hits_do_not() {
    for web in [true, false] {
        let endpoint = Endpoint::new(web).await;
        endpoint.success("saved", "缓存").await;

        let (task, socket) = endpoint.pending().await;
        drop(socket);
        check_error(
            timeout(LIMIT, task).await.unwrap().unwrap(),
            Failure::Network,
        );

        // 跨过客户端的 9 秒总时限。服务端保持连接，不能把对端断开误判成超时。
        let (task, stalled) = endpoint.pending().await;
        elapse(10).await;
        check_error(
            timeout(LIMIT, task).await.unwrap().unwrap(),
            Failure::Timeout,
        );
        drop(stalled);

        let (task, mut socket) = endpoint.pending().await;
        task.abort();
        assert!(matches!(task.await, Err(error) if error.is_cancelled()));
        assert_eq!(
            timeout(LIMIT, socket.read(&mut [0; 1]))
                .await
                .unwrap()
                .unwrap_or(0),
            0
        );
        endpoint.cached("saved", "缓存").await;
        // 取消不应提前暂停，缓存命中也不能清零前两次故障。
        let paused = Failure::Paused {
            reason: PauseReason::Repeated,
            seconds: 30,
        };
        check_error(
            endpoint
                .respond(INPUT, "200 OK", endpoint.empty_translation())
                .await,
            paused,
        );
        check_error(endpoint.local(INPUT).await, paused);
        endpoint.cached("saved", "缓存").await;
        endpoint.idle().await;
        elapse(30).await;
        endpoint.idle().await;
        endpoint.success(INPUT, "重新查询").await;
        endpoint.cached(INPUT, "重新查询").await;
    }
}

#[tokio::test]
async fn invalid_responses_emit_nothing_and_success_resets_the_failure_count() {
    for web in [true, false] {
        let endpoint = Endpoint::new(web).await;
        for text in [INPUT, "after-success"] {
            for body in [
                endpoint.empty_translation(),
                "<html>server-private-message</html>",
            ] {
                timeout(LIMIT, async {
                    let (result, ()) = tokio::join!(
                        endpoint
                            .engine
                            .translate(text, |_| panic!("无效译文不能发出片段")),
                        async {
                            reply(&mut endpoint.accept(text).await, "200 OK", body).await;
                        }
                    );
                    check_error(result, Failure::InvalidResponse);
                })
                .await
                .unwrap();
            }
            endpoint.success(text, "完整译文").await;
        }
        endpoint.idle().await;
    }
}

#[tokio::test]
async fn exact_input_limits_allow_one_complete_request_without_splitting() {
    let web = Endpoint::new(true).await;
    let cloud = Endpoint::new(false).await;
    let overhead = json!({"q":"", "target":"zh-CN", "format":"text"})
        .to_string()
        .len();
    for (endpoint, mut text) in [
        (web, "📖".repeat(5_000)),
        (cloud, "a".repeat(100_000 - overhead)),
    ] {
        endpoint.success(&text, "完整").await;
        text.push('x');
        check_error(endpoint.local(&text).await, Failure::TooLong);
        endpoint.idle().await;
    }
}

#[tokio::test]
async fn cache_size_limit_includes_language_and_counts_utf8_bytes() {
    // 10,922 个三字节字符和两个语种字节恰为 32 KiB。
    let exact = "词".repeat(10_922);
    let larger = format!("{exact}x");
    for web in [true, false] {
        let endpoint = Endpoint::new(web).await;
        endpoint.success("exact", &exact).await;
        endpoint.cached("exact", &exact).await;
        endpoint.success("larger", &larger).await;
        endpoint.success("larger", "重新获取").await;
        endpoint.cached("larger", "重新获取").await;
        endpoint.idle().await;
    }
}
