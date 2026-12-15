//! 单独运行的交互回归，只用公开样例和本地数据，不启动托盘或取词监听。
use super::{
    Anchor, AsyncApp, Duration, Instant, PopupTrigger, QuitMode, Result, SAMPLE, Source, Update,
    WindowCheck, bail, px, show_popup,
};
use anyhow::ensure;

#[test]
#[ignore = "联网及有声专项。仅点击 apple 英式、美式，再分别朗读短语和整句。需 Release 和 Piper"]
fn b07_to_b09_public_playback() -> Result<()> {
    use crate::speech_worker::{Settings, Source as Audio};
    use glosel_core::{
        Session,
        config::Speech,
        speech::{Access, Language},
    };
    run_window(async move |cx| {
        cx.update(|cx| {
            cx.set_global(Settings(Speech {
                free_dictionary: true,
                piper: true,
            }))
        });
        let mut session = Session::default();
        let id = session.begin();
        let (tx, close) = async_channel::bounded(1);
        let (measure, sizes) = async_channel::bounded(1);
        let mut popup = show_popup(
            cx,
            None,
            tx,
            id,
            PopupTrigger::Query(Source::Fixture, Some(Anchor { x: 400, y: 320 })),
            WindowCheck::Interactive,
            measure,
        )
        .await?;
        for (step, word, meaning) in [
            (0, "apple", "苹果"),
            (1, "apple", "苹果"),
            (2, "take into account", "考虑"),
            (3, "It works.", "它有效。"),
        ] {
            if step != 1 {
                let id = if step == 0 { id } else { session.begin() };
                popup.window.update(cx, |view, _, cx| {
                    view.reset(Some(id), Source::Fixture);
                    view.remember_query(
                        id,
                        if step == 0 {
                            Access::AllowConfigured
                        } else {
                            Access::LocalOnly
                        },
                        Some(word),
                    );
                    view.apply(Update::Reset);
                    if step == 3 {
                        view.apply(Update::Chunk(meaning.into()));
                        view.apply(Update::Language(Language::parse("en").unwrap()));
                    } else {
                        let mut entry = crate::popup::sample_entry(meaning);
                        entry.original = word.into();
                        entry.headword = word.into();
                        view.apply(Update::Dictionary(entry));
                    }
                    view.apply(Update::End(Ok(())));
                    cx.notify();
                })?;
            }
            let start = Instant::now();
            loop {
                let timer = cx.background_executor().timer(Duration::from_millis(100));
                tokio::select! {
                    _=close.recv()=>bail!("已关闭语音验收窗口"),
                    size=sizes.recv()=>popup.resize(cx,size?)?,
                    _=timer=>{}
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(150),
                    "等待语音步骤 {step} 超时"
                );
                if popup
                    .window
                    .read_with(cx, |view, _| match view.completed_speech() {
                        Some(Audio::Recording(credit)) if step < 2 => credit
                            .source
                            .ends_with(if step == 0 { "=9014262" } else { "=718877" }),
                        Some(Audio::Piper) => step >= 2,
                        _ => false,
                    })?
                {
                    break;
                }
            }
            println!("speech_step={step} completed");
        }
        popup.window.update(cx, |_, w, _| w.remove_window())?;
        Ok(())
    })
}

#[test]
#[ignore = "需要 Windows 桌面。请在 90 秒内将短句弹窗标题向右拖动一小段，等待长文和短句依次出现"]
fn drag_before_async_resize() -> Result<()> {
    run_window(check)
}

fn run_window(check: impl AsyncFnOnce(&mut AsyncApp) -> Result<()> + 'static) -> Result<()> {
    let _ = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .try_init();
    let (tx, rx) = std::sync::mpsc::channel();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                let _ = tx.send(check(cx).await);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    rx.recv()?
}

#[test]
#[ignore = "需允许替换系统剪贴板。仅本机回环，先复制选区，再单击正文取消选区并复制全文"]
fn copy_loopback_result_on_desktop() -> Result<()> {
    use super::{
        Lookup, RunMode, finish_lookup,
        loopback::{Endpoints, Sample},
    };
    use anyhow::Context;
    use glosel_core::{
        Session,
        config::{Config, Provider},
    };
    use tokio::{
        runtime::{Builder, Handle},
        sync::mpsc::unbounded_channel,
    };

    // 先通过本机 HTTP 适配器取得正文，再将已核验编号的事件交给真实窗口。
    let (id, source, events) = Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let servers = Endpoints::bind().await;
            let config = Config::parse("version=1\ntranslation.provider='google-web'")?;
            let plan = RunMode::Resident.plan(Some(config))?;
            let service = servers.assemble(&plan, || panic!("网页样例不读凭据"))?;
            let mut session = Session::default();
            let id = session.begin();
            let (tx, mut rx) = unbounded_channel();
            let sample = include_str!("../../../../fixtures/Glosel-P032.txt")
                .lines()
                .collect::<Vec<_>>()
                .join("\n");
            ensure!(finish_lookup(
                &mut session,
                id,
                Ok(Lookup::Text(sample)),
                &service,
                &Handle::current(),
                &tx
            ));
            tokio::time::timeout(Duration::from_secs(3), async {
                ensure!(servers.reply(Sample::Bilingual).await == Provider::GoogleWeb);
                let mut events = Vec::new();
                while session.accepts(id) {
                    let event = rx.recv().await.context("回环结果中断")?;
                    events.push(session.take_update(event).context("回环结果编号不符")?);
                }
                ensure!(matches!(events.last(), Some(Update::End(Ok(())))));
                Ok::<_, anyhow::Error>((id, Source::from(&service), events))
            })
            .await?
        })?;
    run_window(async move |cx| {
        let (tx, close) = async_channel::bounded(1);
        let (measure, sizes) = async_channel::bounded(1);
        let mut popup = show_popup(
            cx,
            None,
            tx,
            id,
            PopupTrigger::Query(source, Some(Anchor { x: 640, y: 360 })),
            WindowCheck::Interactive,
            measure,
        )
        .await?;
        popup.window.update(cx, |view, _, cx| {
            for update in events {
                view.apply(update);
            }
            cx.notify();
        })?;
        let start = Instant::now();
        let mut partial = false;
        loop {
            let timer = cx.background_executor().timer(Duration::from_millis(100));
            tokio::select! {
                _ = close.recv() => bail!("提前关闭复制验收窗口"),
                size = sizes.recv() => popup.resize(cx, size?)?,
                _ = timer => {}
            }
            ensure!(start.elapsed() < Duration::from_secs(240), "等待复制超时");
            match popup
                .window
                .read_with(cx, |view, _| view.copied_selection())?
            {
                Some(true) => partial = true,
                Some(false) if partial => break,
                _ => {}
            }
        }
        // 保留一会儿按钮反馈。粘贴核对由操作者完成，不主动读取系统剪贴板。
        cx.background_executor().timer(Duration::from_secs(2)).await;
        popup.window.update(cx, |_, w, _| w.remove_window())?;
        Ok(())
    })
}

async fn check(cx: &mut AsyncApp) -> Result<()> {
    let id = glosel_core::Session::default().begin();
    let (tx, close) = async_channel::bounded(1);
    let (measure, sizes) = async_channel::bounded(1);
    let original = glosel_platform::Foreground::capture();
    let mut popup = show_popup(
        cx,
        None,
        tx,
        id,
        PopupTrigger::Query(Source::Echo, Some(Anchor { x: 180, y: 160 })),
        WindowCheck::Interactive,
        measure,
    )
    .await?;
    let window = popup.window;
    let initial = window.update(cx, |view, w, cx| {
        view.apply(Update::Reset);
        view.apply(Update::Chunk("请将标题向右拖动一小段，等待长文。".into()));
        cx.notify();
        w.bounds().origin
    })?;
    let start = Instant::now();
    let mut moved = None;
    let mut stage = 0;
    let mut last_position = initial;
    let mut since = start;
    loop {
        let timer = cx.background_executor().timer(Duration::from_millis(100));
        tokio::select! {
            _ = close.recv() => bail!("已关闭验收窗口"),
            size = sizes.recv() => popup.resize(cx, size?)?,
            _ = timer => {}
        }
        ensure!(start.elapsed() < Duration::from_secs(90), "等待拖动超时");
        if since.elapsed() < Duration::from_secs(1) {
            continue;
        }
        let (origin, height, scroll) = window.update(cx, |view, w, _| {
            (
                w.bounds().origin,
                w.viewport_size().height,
                view.scroll_extent(),
            )
        })?;
        if stage != 1 {
            ensure!(scroll == px(0.), "短文仍有 {scroll:?} 的滚动范围");
        }
        if stage == 0 {
            // 等待鼠标停止移动，避免把拖动还未完成时的坐标当成期望位置。
            if origin != last_position {
                last_position = origin;
                since = Instant::now();
                continue;
            }
            if origin == initial {
                continue;
            }
            let active = window.update(cx, |_, w, _| w.is_window_active())?;
            eprintln!(
                "拖动后 popup_active={active} focus_unchanged={}",
                original.is_current()
            );
            ensure!(height < px(160.), "首段未收紧");
            moved = Some(origin);
            window.update(cx, |view, _, cx| {
                view.apply(Update::Chunk(format!("\n\n{SAMPLE}")));
                view.apply(Update::End(Ok(())));
                cx.notify();
            })?;
        } else {
            ensure!(Some(origin) == moved, "内容更新后窗口移动");
            if stage == 3 {
                ensure!(height < px(140.), "短句高度未恢复");
                eprintln!("通过，短句高度 {height:?}");
                window.update(cx, |_, w, _| w.remove_window())?;
                return Ok(());
            }
            let text = if stage == 1 {
                ensure!(
                    height > px(400.) && height <= px(421.) && scroll > px(0.),
                    "长文高度 {height:?}，滚动范围 {scroll:?}"
                );
                "首行。\n第二行。\n第三行。\n末行。"
            } else {
                ensure!(
                    height > px(175.) && height < px(225.),
                    "四行高度异常 {height:?}"
                );
                "一行短句。"
            };
            window.update(cx, |view, _, cx| {
                view.apply(Update::Reset);
                view.apply(Update::Chunk(text.into()));
                view.apply(Update::End(Ok(())));
                cx.notify();
            })?;
        }
        eprintln!("阶段 {stage}，视区高度 {height:?}，滚动范围 {scroll:?}");
        since = Instant::now();
        stage += 1;
    }
}
