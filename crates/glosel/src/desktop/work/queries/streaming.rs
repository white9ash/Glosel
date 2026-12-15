//! 使用常驻取词队列、真实 HTTP 流和弹窗状态，只替换外部选区、凭据与剪贴板。
use super::*;
use crate::desktop::updates::Updates;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const FIRST: &str = "Read at your own pace.";
const SECOND: &str = "Keep going.";
const DEADLINE: Duration = Duration::from_secs(8);

fn plan_for(server: &TcpListener) -> LaunchPlan {
    RunMode::Resident
        .plan(Some(routing::config(server, "'a','b'", true)))
        .unwrap()
}

async fn part(socket: &mut TcpStream, text: &str) {
    let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n");
    socket.write_all(event.as_bytes()).await.unwrap();
}

async fn start(q: &mut Queries<'_>, server: &TcpListener, input: &str) -> (Updates, TcpStream) {
    let (_, submitted, rx) = q.submit();
    assert!(submitted);
    let mut updates = Updates::new(rx);
    q.consume(updates.recv().await.unwrap(), Some(Update::Reset));
    let mut socket = routing::receive_text(server, "a", 0, input).await;
    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
    (updates, socket)
}

async fn finish(q: &mut Queries<'_>, mut updates: Updates, source: Source, body: &str) {
    q.consume(updates.recv().await.unwrap(), Some(Update::End(Ok(()))));
    assert!(updates.recv().await.is_none());
    q.popup.assert_result(source, body);
}

// 在单线程运行时捕获常驻程序的真实日志过滤器。只替换日志目的地和外部输入。
#[tokio::test(flavor = "current_thread")]
async fn c15_stream_failover_and_restricted_copy_leave_no_private_markers() {
    timeout(Duration::from_secs(30), async {
        for perf in [false, true] {
            let dir = Sandbox::new();
            let log = dir.path().join("trace.log");
            let subscriber = crate::subscriber_with_writer(perf, fs::File::create(&log).unwrap());
            let guard = tracing::subscriber::set_default(subscriber);
            let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let google = Endpoints::bind().await;
            let config = routing::settings(
                &server,
                "order=['a','b']\nallow_fallback=true\n[selection]\ncopy_enabled=true\n\
                 [[apps]]\npath='C:/Code.exe'\ncopy='vscode'\nallow_copy_upload=false",
            );
            let plan = RunMode::Resident.plan(Some(config)).unwrap();
            super::super::upload::check_restricted_copy(&google, &plan).await;
            routing::idle(&server).await;
            let resolve = query::resolver(&plan, || Ok(None));
            let mut q = Queries::new(&plan, &google, &resolve);
            let input = "C15Original sample.";
            q.read_hotkey(input);
            let (mut updates, mut first) = start(&mut q, &server, input).await;
            part(&mut first, "残片C15Partial").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("残片C15Partial".into())),
            );
            q.popup
                .assert_streaming(Source::OpenAi(1), "残片C15Partial");
            routing::idle(&server).await;
            if perf {
                // 保持连接直到客户端实际超时。另一轮在半句后主动断流。
                assert_eq!(first.read(&mut [0]).await.unwrap_or(0), 0);
            }
            drop(first);
            q.consume(updates.recv().await.unwrap(), Some(Update::Reset));
            q.popup.assert_blank(Some(input));
            let second = routing::receive_text(&server, "b", 1, input).await;
            Endpoints::respond(
                second,
                "200 OK",
                r#"{"choices":[{"message":{"content":"C15Translated"}}]}"#,
            )
            .await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("C15Translated".into())),
            );
            finish(&mut q, updates, Source::OpenAi(2), "C15Translated").await;

            // 同文仍须请求 A。429 即使已有 B 缓存也不能转交或显示备用结果。
            q.read_hotkey(input);
            let (_, submitted, mut events) = q.submit();
            assert!(submitted);
            let retry = routing::receive_text(&server, "a", 0, input).await;
            Endpoints::respond(retry, "429 Too Many Requests", "C15ErrorBody").await;
            q.consume(events.recv().await.unwrap(), Some(Update::Reset));
            q.consume(
                events.recv().await.unwrap(),
                Some(Update::End(Err(Failure::Quota))),
            );
            assert!(events.recv().await.is_none());
            routing::idle(&server).await;
            google.assert_idle().await;
            drop(guard);

            let trace = fs::read_to_string(log).unwrap();
            assert!(trace.contains("本地 ECDICT"));
            assert_eq!(trace.contains("lookup_return"), perf);
            let saved = plan.ordered_config().unwrap().encode().unwrap();
            // 配置按设计保留端点。日志中连端点、请求路径和正文结构也不能有。
            assert!(saved.contains("127.0.0.1"));
            for marker in ["127.0.0.1", "chat/completions", "messages", "Bearer"] {
                assert!(!trace.contains(marker));
            }
            for marker in [
                "C15Original",
                "C15Partial",
                "C15Translated",
                "C15ErrorBody",
                "GloselAlpha",
                "GloselBravo",
                "fixture-0",
                "fixture-1",
            ] {
                assert!(!trace.contains(marker) && !saved.contains(marker));
            }
        }
    })
    .await
    .unwrap();
}

// B22 只计模拟触发到事件消费的时间。先消费首片段才允许服务发送结束帧。
// 不以机器性能作为通过条件，也不把此处的事件耗时作为可见首帧。
#[tokio::test]
async fn b22_loopback_first_chunk_precedes_completion() {
    timeout(Duration::from_secs(30), async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        let plan = plan_for(&server);
        let resolve = query::resolver(&plan, || Ok(None));
        let mut q = Queries::new(&plan, &google, &resolve);
        let mut first = Vec::new();
        let mut complete = Vec::new();
        for index in 0..=40 {
            // 每次使用不同的公开样例，避免应用层译文缓存命中。首轮仅用于预热。
            let input = format!("Read sample number {index}.");
            let started = Instant::now();
            q.read_hotkey(&input);
            let (mut updates, mut socket) = start(&mut q, &server, &input).await;
            part(&mut socket, "阅读").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("阅读".into())),
            );
            let first_ns = started.elapsed().as_nanos();
            q.popup.assert_streaming(Source::OpenAi(1), "阅读");
            part(&mut socket, "样例。").await;
            socket.write_all(b"data: [DONE]\n\n").await.unwrap();
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("样例。".into())),
            );
            q.consume(updates.recv().await.unwrap(), Some(Update::End(Ok(()))));
            let end_ns = started.elapsed().as_nanos();
            assert!(updates.recv().await.is_none());
            q.popup.assert_result(Source::OpenAi(1), "阅读样例。");
            if index > 0 {
                first.push(first_ns);
                complete.push(end_ns);
            }
        }
        google.assert_idle().await;
        for (stage, mut samples) in [("first_chunk", first), ("complete", complete)] {
            samples.sort_unstable();
            let n = samples.len();
            let median = (samples[n / 2 - 1] + samples[n / 2]) as f64 / 2e6;
            let p95 = samples[(n * 95).div_ceil(100) - 1] as f64 / 1e6;
            println!("B22 {stage} n={n} median_ms={median:.6} p95_ms={p95:.6}");
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn b12_ai_to_google_switch_preserves_only_current_reading_offer() {
    timeout(DEADLINE, async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        for (order, provider, label) in [
            ("'a','google-web'", Provider::GoogleWeb, "Google 网页翻译"),
            (
                "'a','google-cloud'",
                Provider::GoogleCloud,
                "Google Cloud · BYOK",
            ),
        ] {
            let plan = RunMode::Resident
                .plan(Some(routing::config(&server, order, true)))
                .unwrap();
            let resolve = query::resolver(&plan, || Ok(None));
            let mut q = Queries::new(&plan, &google, &resolve);
            q.read_hotkey(FIRST);
            let (mut updates, mut first) = start(&mut q, &server, FIRST).await;
            part(&mut first, "残片").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("残片".into())),
            );
            q.popup.assert_streaming(Source::OpenAi(1), "残片");
            drop(first);
            q.consume(updates.recv().await.unwrap(), Some(Update::Reset));
            q.popup.assert_blank(Some(FIRST));
            assert_eq!(google.reply(Sample::English).await, provider);
            let body = "按自己的节奏阅读。";
            for expected in translated(body).into_iter().skip(1) {
                q.consume(updates.recv().await.unwrap(), Some(expected));
            }
            assert!(updates.recv().await.is_none());
            q.popup.assert_result(Source::Google(label), body);
            q.popup.assert_reading_offer(FIRST);
            q.read_hotkey(SECOND);
            q.popup.assert_cleared();
            google.assert_idle().await;
            routing::idle(&server).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn b13_stream_cancel_releases_connection_and_rejects_queued_parts() {
    timeout(DEADLINE, async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        let plan = plan_for(&server);
        let resolve = query::resolver(&plan, || Ok(None));
        enum Stop {
            Switch,
            Close,
            Esc,
            Replace,
        }
        for action in [Stop::Switch, Stop::Close, Stop::Esc, Stop::Replace] {
            let mut q = Queries::new(&plan, &google, &resolve);
            q.click(FIRST);
            let old = q.flow.popup_id().unwrap();
            let (mut updates, mut socket) = start(&mut q, &server, FIRST).await;
            part(&mut socket, "残片").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("残片".into())),
            );
            q.popup.assert_streaming(Source::OpenAi(1), "残片");
            part(&mut socket, "迟到").await;
            let stale = updates.recv().await.unwrap();
            assert_eq!(stale.0, old);
            assert!(stale.attempt().is_some());

            let stop = match action {
                Stop::Switch => Some(Input::Switch),
                Stop::Close => Some(Input::Close),
                Stop::Esc => Some(Input::Dismiss(old)),
                Stop::Replace => None,
            };
            if let Some(close) = stop {
                assert_eq!(q.flow.apply(close), Action::Clear);
                q.popup.reset(None, Source::Echo);
                q.consume(Event::local(old, Update::End(Ok(()))), None);
                q.popup.assert_cleared();
                assert!(q.flow.popup_id().is_none());
                assert_eq!(socket.read(&mut [0]).await.unwrap_or(0), 0);
            }
            q.read_hotkey(SECOND);
            assert!(updates.recv().await.is_none());
            if stop.is_none() {
                assert_eq!(socket.read(&mut [0]).await.unwrap_or(0), 0);
            }
            let current = q.flow.popup_id().unwrap();
            assert_ne!(old, current);
            let (mut updates, mut socket) = start(&mut q, &server, SECOND).await;
            part(&mut socket, "继续").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk("继续".into())),
            );
            q.consume(stale, None);
            q.consume(
                Event::local(old, Update::End(Err(Failure::Interrupted))),
                None,
            );
            assert_eq!(q.flow.apply(Input::Dismiss(old)), Action::Ignore);
            q.popup.assert_streaming(Source::OpenAi(1), "继续");
            part(&mut socket, " 👋").await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk(" 👋".into())),
            );
            q.popup.assert_streaming(Source::OpenAi(1), "继续 👋");
            socket.write_all(b"data: [DONE]\n\n").await.unwrap();
            finish(&mut q, updates, Source::OpenAi(1), "继续 👋").await;
            q.consume(Event::local(old, Update::End(Ok(()))), None);
            q.popup.assert_result(Source::OpenAi(1), "继续 👋");

            // 从另一入口命中同一配置的完整结果，应只有一个正文事件。
            q.click(SECOND);
            let (_, _, rx) = q.submit();
            let mut cached = Updates::new(rx);
            q.consume(cached.recv().await.unwrap(), Some(Update::Reset));
            q.consume(
                cached.recv().await.unwrap(),
                Some(Update::Chunk("继续 👋".into())),
            );
            finish(&mut q, cached, Source::OpenAi(1), "继续 👋").await;
            routing::idle(&server).await;
            // 取消的首句必须重新走 A，等待期间不能回退到 B。
            q.read_hotkey(FIRST);
            let (mut retry, mut socket) = start(&mut q, &server, FIRST).await;
            assert_eq!(q.flow.apply(Input::Close), Action::Clear);
            assert!(retry.recv().await.is_none());
            assert_eq!(socket.read(&mut [0]).await.unwrap_or(0), 0);
            routing::idle(&server).await;
            google.assert_idle().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn b13_fallback_cache_does_not_replace_primary_or_leak_partial_text() {
    timeout(DEADLINE, async {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        let plan = plan_for(&server);
        let resolve = query::resolver(&plan, || Ok(None));
        let mut q = Queries::new(&plan, &google, &resolve);
        for round in 0..3 {
            q.read_hotkey(FIRST);
            let (mut updates, mut first) = start(&mut q, &server, FIRST).await;
            let text = if round == 2 { "首选恢复" } else { "残片" };
            part(&mut first, text).await;
            q.consume(
                updates.recv().await.unwrap(),
                Some(Update::Chunk(text.into())),
            );
            q.popup.assert_streaming(Source::OpenAi(1), text);
            if round == 2 {
                first.write_all(b"data: [DONE]\n\n").await.unwrap();
                finish(&mut q, updates, Source::OpenAi(1), text).await;
            } else {
                drop(first);
                q.consume(updates.recv().await.unwrap(), Some(Update::Reset));
                q.popup.assert_blank(Some(FIRST));
                if round == 0 {
                    let second = routing::receive_text(&server, "b", 1, FIRST).await;
                    Endpoints::respond(
                        second,
                        "200 OK",
                        r#"{"choices":[{"message":{"content":"备用结果"}}]}"#,
                    )
                    .await;
                }
                q.consume(
                    updates.recv().await.unwrap(),
                    Some(Update::Chunk("备用结果".into())),
                );
                finish(&mut q, updates, Source::OpenAi(2), "备用结果").await;
            }
            routing::idle(&server).await;
        }
        google.assert_idle().await;
    })
    .await
    .unwrap();
}
