//! 单独运行的交互回归，只用公开样例和本地数据，不启动托盘或取词监听。
mod stream;
use super::{
    Anchor, AsyncApp, Duration, Instant, PopupTrigger, QuitMode, Result, SAMPLE, Source, Update,
    WindowCheck, bail, px, show_popup,
};
use anyhow::ensure;

#[test]
#[ignore = "联网及有声专项。仅点击 apple 英式、美式，再分别朗读短语和整句。需 Release 和 Piper"]
fn b07_to_b09_public_playback() -> Result<()> {
    public_playback(false)
}

#[test]
#[ignore = "C11 联网及有声专项。自动播放 apple 英美录音和两条本地原文。需 Release 和 Piper"]
fn c11_public_playback_from_popup() -> Result<()> {
    public_playback(true)
}

fn public_playback(scripted: bool) -> Result<()> {
    use crate::speech_worker::{Settings, Source as Audio};
    use glosel_core::{
        Session,
        config::Speech,
        speech::{Access, Action, Language},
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
        let mut failures = 0;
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
            if scripted {
                let action = match step {
                    0 => Action::British,
                    1 => Action::American,
                    _ => Action::Read,
                };
                popup
                    .window
                    .update(cx, |view, _, cx| view.play_sample(action, word, cx))?;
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
                let completed = popup.window.read_with(cx, |view, _| {
                    if view.sample_failed() {
                        return Some(false);
                    }
                    Some(match view.completed_speech()? {
                        Audio::Recording(credit) if step == 0 => {
                            credit.source.ends_with("=9014262")
                                && credit.author.contains("Judith Franck")
                                && credit.license == "CC BY 3.0 US"
                        }
                        Audio::Recording(credit) if step == 1 => {
                            credit.source.ends_with("=718877")
                                && credit.author.contains("Dvortygirl")
                                && credit.license == "CC BY-SA 3.0"
                        }
                        Audio::Piper => step >= 2,
                        _ => false,
                    })
                })?;
                if let Some(matched) = completed
                    && (scripted || matched)
                {
                    failures += usize::from(!matched);
                    println!(
                        "speech_step={step} matched={matched} elapsed_ms={}",
                        start.elapsed().as_millis()
                    );
                    break;
                }
            }
        }
        popup.window.update(cx, |_, w, _| w.remove_window())?;
        ensure!(failures == 0, "{failures} 项播放失败或来源不符");
        Ok(())
    })
}

#[test]
#[ignore = "需要 Windows 桌面。仅显示本地样例，不监听输入、不操作剪贴板"]
fn c06_corners_reuse_one_popup_for_each_layout_and_font() -> Result<()> {
    use glosel_core::{
        Session,
        config::{Appearance, Theme},
        speech::Access,
    };
    use gpui::{AppContext as _, Bounds, Empty, WindowBounds, WindowOptions, size};
    run_window(async move |cx| {
        let (work, bounds) = cx.update(|cx| {
            (
                cx.primary_display().unwrap().visible_bounds(),
                Bounds::centered(None, size(px(380.), px(160.)), cx),
            )
        });
        // 从固定的普通窗口开始，不把启动测试的临时控制台当成原应用。
        let reference = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |w, cx| {
                    w.set_window_title("Glosel · 四角测试焦点参照");
                    w.activate_window();
                    cx.new(|_| Empty)
                },
            )
            .await?;
        let source = reference.update(cx, |_, w, _| super::native(w))??;
        let (tx, _close) = async_channel::bounded(1);
        let (measure, sizes) = async_channel::bounded(1);
        let window = super::create_popup(cx, tx.clone(), measure.clone()).await?;
        let scale = window.update(cx, |_, w, _| w.scale_factor())?;
        let hwnd = window.update(cx, |_, w, _| super::native(w))??;
        let original = glosel_platform::Foreground::capture();
        ensure!(
            original.is_current() && original.matches_window(source),
            "缺少稳定的前台应用"
        );
        let coord = |v: gpui::Pixels| (f32::from(v) * scale).round() as i32;
        let mut session = Session::default();
        let mut count = 0;
        for (theme, font_size) in [(Theme::Light, 16), (Theme::Dark, 20)] {
            cx.update(|cx| {
                crate::theme::install(
                    cx,
                    &Appearance {
                        theme,
                        font_size,
                        ..Default::default()
                    },
                )
            });
            for x in [coord(work.left()), coord(work.right()) - 1] {
                for y in [coord(work.top()), coord(work.bottom()) - 1] {
                    for (text, meaning, source) in [
                        ("running", Some("奔跑；运转"), Source::Fixture),
                        ("take into account", Some("重视，考虑"), Source::Fixture),
                        ("It works.", None, Source::Fixture),
                        ("It works.", None, Source::Google("Google 网页翻译")),
                    ] {
                        let id = session.begin();
                        ensure!(original.is_current(), "第 {} 次打开前焦点改变", count + 1);
                        let mut popup = show_popup(
                            cx,
                            Some(window),
                            tx.clone(),
                            id,
                            PopupTrigger::Query(source, Some(Anchor { x, y })),
                            WindowCheck::Geometry,
                            measure.clone(),
                        )
                        .await?;
                        window.update(cx, |view, _, cx| {
                            view.remember_query(id, Access::LocalOnly, Some(text));
                            view.apply(Update::Reset);
                            if let Some(meaning) = meaning {
                                let mut entry = crate::popup::sample_entry(meaning);
                                entry.original = text.into();
                                entry.headword = text.into();
                                if text == "running" {
                                    entry.phonetics.british = Some("ˈrʌnɪŋ".into());
                                    entry.phonetics.american = Some("ˈrʌnɪŋ".into());
                                    entry.senses[0].part_of_speech = Some("n.".into());
                                    entry.senses.push(glosel_core::dictionary::Sense {
                                        part_of_speech: Some("adj.".into()),
                                        meaning: "连续的，流动的".into(),
                                    });
                                }
                                view.apply(Update::Dictionary(entry));
                            } else {
                                view.apply(Update::Chunk(SAMPLE.repeat(4)));
                            }
                            view.apply(Update::End(Ok(())));
                            cx.notify();
                        })?;
                        // 只在本次测量已生效且布局不再变化后检查实际窗口。
                        let start = Instant::now();
                        let mut measured = false;
                        loop {
                            let timer = cx.background_executor().timer(Duration::from_millis(160));
                            tokio::select! {
                                size = sizes.recv() => {
                                    let size = size?;
                                    if window.read_with(cx, |view, _| view.accepts(size))? {
                                        popup.resize(cx, size)?;
                                        measured = true;
                                    }
                                }
                                _ = timer => if measured { break }
                            }
                            ensure!(start.elapsed() < Duration::from_secs(4), "布局未稳定");
                        }
                        let (bounds, scroll, body) = window.update(cx, |view, w, _| {
                            (w.bounds(), view.scroll_extent(), view.body_height())
                        })?;
                        ensure!(
                            body >= px(f32::from(font_size) * 1.5625),
                            "不足一行 {body:?}"
                        );
                        let tolerance = px(1.);
                        ensure!(
                            bounds.left() >= work.left() - tolerance
                                && bounds.right() <= work.right() + tolerance
                                && bounds.top() >= work.top() - tolerance
                                && bounds.bottom() <= work.bottom() + tolerance,
                            "超出工作区 {bounds:?} {work:?}"
                        );
                        ensure!(
                            (scroll > px(0.)) == meaning.is_none(),
                            "滚动范围异常 {scroll:?} {text}"
                        );
                        ensure!(
                            original.is_current(),
                            "第 {} 次显示后焦点改变，弹窗成为前台={}",
                            count + 1,
                            glosel_platform::Foreground::capture().matches_window(hwnd)
                        );
                        glosel_platform::hide_popup(super::reset_popup(
                            window,
                            cx,
                            None,
                            Source::Echo,
                        )?)?;
                        count += 1;
                    }
                }
            }
        }
        window.update(cx, |_, w, _| w.remove_window())?;
        ensure!(original.is_current(), "关闭弹窗后焦点改变");
        reference.update(cx, |_, w, _| w.remove_window())?;
        eprintln!(
            "c06 cases={count} scale={scale} focus_unchanged={}",
            original.is_current()
        );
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
