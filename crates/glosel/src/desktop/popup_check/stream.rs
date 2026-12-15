//! C12 两组共用会话、事件合并、窗口和排版计时。仅编入测试程序。
use super::{Anchor, Duration, PopupTrigger, Source, Update, WindowCheck, run_window, show_popup};
use crate::desktop::{
    loopback::routing,
    perf::{Fixture, ORIGINAL, Timeline},
    updates::Updates,
};
use anyhow::{Context, Result, bail, ensure};
use glosel_core::{
    Failure, Session, Translator, config::TranslationService, interaction::Action, speech::Access,
    speech::Language,
};
use glosel_engine::OpenAi;
use std::sync::Arc;
use tokio::{io::AsyncWriteExt, net::TcpListener, runtime::Builder, sync::mpsc::unbounded_channel};

const PARTS: [&str; 3] = ["Read ", "at your ", "own pace."];

struct Loopback {
    socket: Arc<TcpListener>,
    client: OpenAi,
}

impl Loopback {
    // 每次计时前创建空缓存客户端。测试服务只绑定本机，使用固定占位凭据。
    fn new(socket: Arc<TcpListener>) -> Result<Self> {
        ensure!(socket.local_addr()?.ip().is_loopback());
        let config = routing::config(&socket, "'a'", false);
        let Some(TranslationService::OpenAi(service)) = config.services().next() else {
            bail!("缺少回环服务")
        };
        ensure!(service.stream());
        Ok(Self {
            socket,
            client: OpenAi::new(service, "fixture-0")?,
        })
    }

    async fn respond(&self) -> std::io::Result<()> {
        let mut stream = routing::receive_text(&self.socket, "a", 0, ORIGINAL).await;
        stream.set_nodelay(true)?;
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .await?;
        for part in PARTS {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let event =
                format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{part}\"}}}}]}}\n\n");
            stream.write_all(event.as_bytes()).await?;
        }
        stream.write_all(b"data: [DONE]\n\n").await
    }
}

impl Translator for Loopback {
    async fn translate(
        &self,
        text: &str,
        emit: impl FnMut(&str) + Send,
    ) -> Result<Option<Language>, Failure> {
        if text != ORIGINAL {
            return Err(Failure::Denied);
        }
        // 服务端和客户端共享一次会话的超时和取消，不遗留监听任务。
        let (_, language) = tokio::try_join!(
            async { self.respond().await.map_err(|_| Failure::Network) },
            self.client.translate(text, emit)
        )?;
        Ok(language)
    }
}

#[tokio::test]
async fn c12_loopback_matches_fixture_without_cache() -> Result<()> {
    let socket = Arc::new(TcpListener::bind("127.0.0.1:0").await?);
    for _ in 0..2 {
        let engine = Loopback::new(socket.clone())?;
        assert_eq!(
            engine.translate("other", |_| panic!()).await,
            Err(Failure::Denied)
        );
        let mut parts = Vec::new();
        tokio::time::timeout(
            Duration::from_secs(5),
            engine.translate(ORIGINAL, |s| parts.push(s.to_owned())),
        )
        .await??;
        assert_eq!(parts, PARTS);
    }
    Ok(())
}

#[test]
#[ignore = "C12 内置流式计时，单独运行 Release 桌面测试"]
fn c12_builtin_stream() -> Result<()> {
    measure(false)
}

#[test]
#[ignore = "C12 本机 HTTP 流式计时，单独运行 Release 桌面测试"]
fn c12_http_stream() -> Result<()> {
    measure(true)
}

fn measure(http: bool) -> Result<()> {
    ensure!(
        std::env::var_os("GLOSEL_PERF").as_deref() == Some("1".as_ref()),
        "需设置 GLOSEL_PERF=1"
    );
    tracing::subscriber::set_global_default(crate::subscriber(true))?;
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let socket = if http {
        Some(Arc::new(
            runtime.block_on(TcpListener::bind("127.0.0.1:0"))?,
        ))
    } else {
        None
    };
    let handle = runtime.handle().clone();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = std::thread::spawn(move || runtime.block_on(stopped));
    let result = run_window(async move |cx| {
        let mut session = Session::default();
        let mut timeline = Timeline::default();
        let (events, rx) = unbounded_channel();
        let mut updates = Updates::new(rx);
        let (commands, close) = async_channel::bounded(1);
        let (measurements, sizes) = async_channel::bounded(1);
        let source = if http {
            Source::OpenAi(1)
        } else {
            Source::Fixture
        };
        let mut cached = None;
        for _ in 0..20 {
            let engine = socket.clone().map(Loopback::new).transpose()?;
            let id = session.begin();
            let timeout = Duration::from_secs(5);
            let deadline = cx
                .background_executor()
                .timer(timeout + Duration::from_secs(1));
            tokio::pin!(deadline);
            timeline.start(&Action::<()>::Demo(id));
            let submitted = if let Some(engine) = engine {
                session.submit(id, ORIGINAL, vec![engine], timeout, &handle, events.clone())
            } else {
                session.submit(
                    id,
                    ORIGINAL,
                    vec![Fixture],
                    timeout,
                    &handle,
                    events.clone(),
                )
            };
            ensure!(submitted);
            let mut popup = show_popup(
                cx,
                cached,
                commands.clone(),
                id,
                PopupTrigger::Query(source, Some(Anchor { x: 400, y: 320 })),
                WindowCheck::Interactive,
                measurements.clone(),
            )
            .await?;
            cached = Some(popup.window);
            popup.window.update(cx, |view, _, _| {
                view.remember_query(id, Access::LocalOnly, Some(ORIGINAL))
            })?;
            let mut chunks = 0;
            let mut ended = false;
            let mut partial = false;
            while !timeline.finished() {
                tokio::select! {
                    biased;
                    _ = close.recv() => bail!("流式测量窗口已关闭"),
                    _ = &mut deadline => bail!("流式响应或排版超时"),
                    event = updates.recv() => {
                        let event = event.context("事件通道中断")?;
                        ensure!(event.0 == id);
                        let update = session.take_update(event).context("过期事件")?;
                        match &update {
                            Update::Chunk(text) => {
                                timeline.chunk(id);
                                ensure!(PARTS.get(chunks).copied() == Some(text.as_str()), "片段不符或发生合并");
                                chunks += 1;
                            }
                            Update::End(result) => {
                                timeline.end(id, result.is_ok());
                                ensure!(result.is_ok() && chunks == PARTS.len(), "未完整收到三段译文");
                                ended = true;
                            }
                            _ => {}
                        }
                        popup.window.update(cx, |view, _, cx| {
                            view.apply(update);
                            cx.notify();
                        })?;
                    }
                    size = sizes.recv() => {
                        let size = size?;
                        let Some(body) = popup.window.read_with(cx, |view, _| {
                            view.accepts(size).then(|| view.has_result_body())
                        })? else { continue };
                        timeline.layout(id, body);
                        ensure!(!ended || body, "终态排版缺少正文");
                        if body {
                            let text = PARTS[..chunks].concat();
                            ensure!(popup.window.read_with(cx, |view, _| view.matches_stream(source, &text, ended))?, "正文与片段不一致");
                            partial |= !ended;
                        }
                        popup.resize(cx, size)?;
                    }
                }
            }
            ensure!(ended && partial, "缺少完成前的正文排版");
            tracing::debug!(target:"glosel_perf", stage="stream_sample", ?id, http, chunks, partial);
        }
        Ok(())
    });
    let _ = stop.send(());
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("流式工作线程异常"))??;
    result
}
