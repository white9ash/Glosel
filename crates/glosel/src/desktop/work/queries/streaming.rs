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
