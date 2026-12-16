//! 共用真实查询队列和两个回环服务，仅替换系统选区与凭据。
use super::*;
use glosel_core::PauseReason;
use tokio::{
    io::AsyncReadExt,
    net::TcpStream,
    time::{advance, pause, resume},
};

const LIMIT: Duration = Duration::from_secs(3);
const WORD: &str = "GloselUnknown";

#[derive(Clone, Default)]
struct TestLog(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for TestLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn first_log_on_another_thread_does_not_disable_privacy_capture() {
    fn emit() {
        tracing::info!("privacy_capture_probe");
    }
    let logs = TestLog::default();
    let writer = logs.clone();
    let subscriber = crate::subscriber_with_writer(false, move || writer.clone());
    let _guard = crate::capture_test_logs(subscriber);
    std::thread::spawn(emit).join().unwrap();
    emit();
    let bytes = logs.0.lock().unwrap();
    let output = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(output.matches("privacy_capture_probe").count(), 1);
}

impl Queries<'_> {
    pub(super) async fn pending(
        &mut self,
        sample: Sample,
    ) -> (RequestId, TcpStream, UnboundedReceiver<Event>) {
        let (id, submitted, events) = self.submit();
        assert!(submitted);
        let (socket, provider, _) = timeout(LIMIT, self.servers.pending(sample)).await.unwrap();
        assert_eq!(Some(provider), self.plan.service);
        (id, socket, events)
    }

    pub(super) async fn failed(&mut self, mut events: UnboundedReceiver<Event>, failure: Failure) {
        timeout(LIMIT, async {
            for expected in [Update::Reset, Update::End(Err(failure))] {
                let event = events.recv().await.unwrap();
                self.consume(event, Some(expected));
            }
            assert!(events.recv().await.is_none());
        })
        .await
        .unwrap();
        self.servers.assert_idle().await;
    }
}

async fn elapse(seconds: u64) {
    pause();
    advance(Duration::from_secs(seconds)).await;
    resume();
}

#[tokio::test]
async fn c22_translation_and_update_requests_do_not_trigger_each_other() {
    use Expected::*;
    let logs = TestLog::default();
    let writer = logs.clone();
    let subscriber = crate::subscriber_with_writer(true, move || writer.clone());
    let _guard = crate::capture_test_logs(subscriber);
    let requests = || {
        String::from_utf8(logs.0.lock().unwrap().clone())
            .unwrap()
            .matches("update_request")
            .count()
    };
    let servers = Endpoints::bind().await;
    let plan = plan("google-web");
    let resolve = query::resolver(&plan, || Ok(None));
    let mut q = Queries::new(&plan, &servers, &resolve);
    q.click(PARAGRAPH);
    q.finish(Request(Sample::Paragraph, "段落")).await;
    q.hotkey(PARAGRAPH, Cached("段落")).await;
    assert_eq!(requests(), 0);

    // 在同一 Tokio 线程悬挂应用检查，使用未缓存的新选区独立提交普通翻译。
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let check = tokio::spawn(glosel_engine::update::check_loopback(
        server.local_addr().unwrap().port(),
        Duration::from_secs(10),
    ));
    let (socket, _) = timeout(LIMIT, server.accept()).await.unwrap().unwrap();
    servers.assert_idle().await;
    q.hotkey("It works.", Request(Sample::ShortSentence, "它有效。"))
        .await;
    assert!(!check.is_finished());
    drop(socket);
    assert_eq!(
        check.await.unwrap(),
        Err(glosel_engine::update::CheckError::Network)
    );
    q.hotkey("It works.", Cached("它有效。")).await;
    assert_eq!(requests(), 1);
}

#[tokio::test]
async fn both_entries_share_success_and_cooldown_without_cross_service_retries() {
    use Expected::*;
    // 只捕获本测试所在的单线程运行时，不修改进程全局日志设置。
    let logs = TestLog::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = crate::capture_test_logs(subscriber);
    let servers = Endpoints::bind().await;
    for (provider, status, reason, seconds) in [
        (
            "google-web",
            "429 Too Many Requests\r\nRetry-After: 17",
            PauseReason::WebLimit,
            17,
        ),
        ("google-cloud", "403 Forbidden", PauseReason::Denied, 60),
    ] {
        let dir = Sandbox::new();
        install(&dir);
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || query::open_in(dir.path()));
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.click(PARAGRAPH);
        q.finish(Request(Sample::Paragraph, "段落")).await;
        q.read_hotkey(WORD);
        let (_, socket, events) = q.pending(Sample::Word).await;
        Endpoints::respond(socket, status, "private-service-detail").await;
        let paused = Failure::Paused { reason, seconds };
        q.failed(events, paused).await;
        q.click(WRAPPED);
        q.finish(Paused(paused)).await;
        q.click("ran");
        q.finish(Entry("跑")).await;
        q.hotkey(PARAGRAPH, Cached("段落")).await;
        elapse(seconds).await;
        servers.assert_idle().await;
        q.click(WORD);
        q.finish(Request(Sample::Word, "词")).await;
        q.hotkey(WORD, Cached("词")).await;
    }
    let bytes = logs.0.lock().unwrap();
    let output = std::str::from_utf8(&bytes).unwrap();
    assert!(output.contains("本地 ECDICT"));
    for marker in [
        WORD,
        "Read,",
        "第二行",
        "段落",
        "private-service-detail",
        "http://",
        "https://",
        "fixture",
        "x-goog-api-key",
        "Editor.exe",
    ] {
        assert!(!output.contains(marker), "查询日志包含敏感内容");
    }
}

#[tokio::test]
async fn switching_closing_or_replacing_aborts_http_and_rejects_late_updates() {
    enum Stop {
        Switch,
        Close,
        Esc,
        Replace,
    }
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        for icon_first in [true, false] {
            for stop in [Stop::Switch, Stop::Close, Stop::Esc, Stop::Replace] {
                let plan = plan(provider);
                let resolve = query::resolver(&plan, || Ok(None));
                let mut q = Queries::new(&plan, &servers, &resolve);
                if icon_first {
                    q.click(WORD);
                } else {
                    q.read_hotkey(WORD);
                }
                let (old, mut socket, mut events) = q.pending(Sample::Word).await;
                let stop = match stop {
                    Stop::Switch => Some(Input::Switch),
                    Stop::Close => Some(Input::Close),
                    Stop::Esc => Some(Input::Dismiss(old)),
                    Stop::Replace => None,
                };
                if let Some(input) = stop {
                    assert_eq!(q.flow.apply(input), Action::Clear);
                    q.popup.reset(None, Source::Echo);
                    // B 尚未发起时也要拒绝旧片段和结束事件，防止关闭后重开。
                    for update in [
                        Update::Chunk("迟到片段".into()),
                        Update::End(Ok(())),
                        Update::End(Err(Failure::Timeout)),
                    ] {
                        q.consume(Event::local(old, update), None);
                    }
                    q.popup.assert_cleared();
                    assert_eq!(q.flow.popup_id(), None);
                    // 必须由关闭动作本身取消，不能等下次查询才中止。
                    assert_eq!(
                        timeout(LIMIT, socket.read(&mut [0; 1]))
                            .await
                            .unwrap()
                            .unwrap_or(0),
                        0
                    );
                }
                if icon_first {
                    q.read_hotkey(PARAGRAPH);
                } else {
                    q.click(PARAGRAPH);
                }
                if stop.is_none() {
                    assert_eq!(
                        timeout(LIMIT, socket.read(&mut [0; 1]))
                            .await
                            .unwrap()
                            .unwrap_or(0),
                        0
                    );
                }
                let current = q.flow.popup_id().unwrap();
                assert_ne!(current, old);
                assert_eq!(q.flow.apply(Input::Dismiss(old)), Action::Ignore);
                q.finish(Expected::Request(Sample::Paragraph, "段落")).await;
                // A 的 Reset 先入队，B 已经完成后才消费 A，随后重放各种迟到事件。
                let stale = events.try_recv().unwrap();
                assert!(stale.0 == old && stale.1 == Update::Reset);
                q.consume(stale, None);
                assert!(timeout(LIMIT, events.recv()).await.unwrap().is_none());
                for update in [
                    Update::Chunk("旧片段".into()),
                    Update::Dictionary(crate::popup::sample_entry("旧词条")),
                    Update::EmptySelection,
                    Update::SelectionFailed("旧提示".into()),
                    Update::End(Ok(())),
                    Update::End(Err(Failure::Network)),
                ] {
                    q.consume(Event::local(old, update), None);
                }
                assert_eq!(q.flow.popup_id(), Some(current));
                q.popup.assert_result(Source::from(&q.service), "段落");
                servers.assert_idle().await;
            }
        }
    }
}

#[tokio::test]
async fn transport_failures_across_entries_stop_until_manual_recovery() {
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || Ok(None));
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.click(WORD);
        let (_, socket, events) = q.pending(Sample::Word).await;
        drop(socket);
        q.failed(events, Failure::Network).await;
        q.read_hotkey(WORD);
        let (_, stalled, events) = q.pending(Sample::Word).await;
        elapse(9).await;
        q.failed(events, Failure::Timeout).await;
        drop(stalled);
        q.click(WORD);
        let (_, socket, events) = q.pending(Sample::Word).await;
        Endpoints::respond(socket, "200 OK", "<html>private-service-detail</html>").await;
        let paused = Failure::Paused {
            reason: PauseReason::Repeated,
            seconds: 30,
        };
        q.failed(events, paused).await;
        q.hotkey(WORD, Expected::Paused(paused)).await;
        elapse(30).await;
        servers.assert_idle().await;
        q.hotkey(WORD, Expected::Request(Sample::Word, "词")).await;
    }
}
