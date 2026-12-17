use crate::popup::{Measurement, Popup, Source, native};
use crate::{
    settings::Settings,
    startup::{RunMode, Service},
};
use anyhow::{Context as _, Result, bail};
mod dictionary_update;
mod exchange;
mod field;
mod icon;
#[cfg(test)]
mod loopback;
mod notebook;
mod notice;
mod perf;
#[cfg(test)]
mod popup_check;
mod preferences;
mod query;
mod services;
mod updates;
mod welcome;
mod work;
use glosel_core::interaction::{Action, Anchor, Input, READ_LIMIT};
use glosel_core::{Event, Failure, RequestId, Update};
use glosel_engine::{Google, Mock};
use glosel_platform::{
    Command, Foreground, Instance, PopupPlacement, Tray, WindowCheck, hide_popup,
};
use gpui::{prelude::*, *};
use query::{Lookup, finish_lookup};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tokio::{runtime::Builder, sync::mpsc::unbounded_channel};

const SAMPLE: &str = "Read at your own pace.\n按自己的节奏阅读。📖\n\n拖动顶部标题可以移动窗口。用鼠标选中部分文字，点击右上角复制。\n\n这是本地示例。--dictionary 仅查本地单词和短语。以 --google-web 或 --google 启动时，未命中的选区可能发送给 Google 翻译。\n\nThe quick brown fox jumps over the lazy dog.\n敏捷的棕色狐狸越过了懒狗。\n\n按 Esc 收起弹窗，右击托盘图标退出。";

const SAMPLES: [(&str, &str); 2] = [("en", "Read at your own pace."), ("ja", "これはペンです。")];

fn public_sample(text: &str) -> Option<&'static str> {
    SAMPLES
        .iter()
        .find(|(_, sample)| text.trim() == *sample)
        .map(|(lang, _)| *lang)
}

// 使用实际托盘命令和界面更新路径，长测在同一进程中区分首次绘制与重复开关。
fn measure(tx: async_channel::Sender<Command>, long: bool) {
    let idle = |phase: &str, seconds| {
        tracing::info!(bench = %phase);
        thread::sleep(Duration::from_secs(seconds));
    };
    idle("cold", 10);
    if long {
        tracing::info!(bench = "opening");
        if tx.try_send(Command::Demo).is_err() {
            return;
        }
        thread::sleep(Duration::from_secs(1));
        let _ = tx.try_send(Command::Close);
        idle("once", 30);
    }
    let pauses: &[u64] = if long { &[30, 30, 60] } else { &[10] };
    for (index, &seconds) in pauses.iter().enumerate() {
        let round = index + 1;
        tracing::info!(bench = %format_args!("load{round}"));
        for _ in 0..40 {
            if tx.try_send(Command::Demo).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(250));
        }
        let _ = tx.try_send(Command::Close);
        idle(&format!("idle{round}"), seconds);
    }
    let _ = tx.try_send(Command::Quit);
}

// 与常驻模式共用同一个适配器，固定公开样例不经过取词和剪贴板。
async fn check_google(engine: &Google, samples: &[(&str, &str)]) -> Result<()> {
    for &(lang, text) in samples {
        let start = Instant::now();
        let (translated, detected) =
            engine
                .translate_detected(text)
                .await
                .inspect_err(|reason| {
                    tracing::warn!(
                        source = lang,
                        elapsed_ms = start.elapsed().as_millis(),
                        %reason,
                        "Google 固定样例失败，停止后续检查"
                    );
                })?;
        if detected != lang || !translated.chars().any(|c| ('一'..='鿿').contains(&c)) {
            bail!("公开样例未通过语言或中文正文检查");
        }
        tracing::info!(
            source = lang,
            elapsed_ms = start.elapsed().as_millis(),
            "Google 样例通过"
        );
    }
    Ok(())
}

// 固定样例入口不接受选区、前台窗口或应用配置，任何装配错误都直接返回。
async fn run_fixed(mode: &RunMode, service: &Service) -> Result<()> {
    let Service::Google(engine, _) = service else {
        bail!("固定在线样例缺少翻译服务");
    };
    let provider = service.status();
    match mode {
        RunMode::CheckGoogle(_) => {
            tracing::info!(provider, "开始固定样例检查");
            check_google(engine, &SAMPLES).await
        }
        RunMode::CheckEnglish => {
            let start = Instant::now();
            let result = engine.check_web_english().await;
            let elapsed_ms = start.elapsed().as_millis();
            let report = result.inspect_err(|reason| {
                tracing::warn!(elapsed_ms, %reason, "固定英文样例未收到 HTTP 响应");
            })?;
            tracing::info!(
                provider, source = "en-US", target_language = "zh-CN",
                http = report.status, media = report.media, retry_header = report.retry_header,
                retry_after_ms = ?report.retry_after.map(|wait| wait.as_millis()),
                category = report.category, elapsed_ms, "固定英文样例诊断"
            );
            report.outcome.map_err(Into::into)
        }
        _ => bail!("该模式不支持固定在线样例"),
    }
}

pub fn run() -> Result<()> {
    let startup = Instant::now();
    let profiling = tracing::enabled!(target: "glosel_perf", tracing::Level::DEBUG);
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| anyhow::anyhow!("启动参数编码无效"))
        })
        .collect::<Result<Vec<_>>>()?;
    if args == ["--version"] || args == ["-V"] {
        println!("{}", glosel_core::release::PRODUCT);
        return Ok(());
    }
    if args == ["--licenses"] {
        use std::io::Write;
        // 仅输出编译期文本，在读取配置、加载凭据、创建窗口和注册热键前返回。
        let mut out = std::io::stdout().lock();
        out.write_all(include_bytes!("../../../LICENSE"))?;
        out.write_all(b"\n")?;
        out.write_all(include_bytes!(env!("GLOSEL_NOTICES_FILE")))?;
        return Ok(());
    }
    if args == ["--about"] {
        return notice::run();
    }
    if args == ["--vscode"] {
        return Ok(glosel_platform::launch_vscode(None)?);
    }
    if let [flag, option, dir, file] = args.as_slice()
        && flag == "--vscode"
        && option == "--isolated"
    {
        let file = std::path::Path::new(file);
        let dir = std::path::Path::new(dir);
        anyhow::ensure!(
            dir.is_absolute() && file.is_absolute() && file.is_file(),
            "请提供独立目录和样例文件的绝对路径"
        );
        std::fs::create_dir(dir).context("隔离目录必须是尚不存在的新目录")?;
        return Ok(glosel_platform::launch_vscode(Some((dir, file)))?);
    }
    if args == ["--measure-dictionary"] {
        anyhow::ensure!(profiling, "词库计时需要 GLOSEL_PERF=1");
        return perf::measure_dictionary();
    }
    let latency = args == ["--measure-latency"];
    let phase2 = latency || args == ["--measure-phase2"];
    let mode = if phase2 {
        anyhow::ensure!(profiling, "请在隔离目录设置 GLOSEL_PERF=1 后再运行验收");
        RunMode::Resident
    } else {
        RunMode::parse(&args)?
    };
    match mode {
        RunMode::InitConfig => return Settings::standard()?.initialize(),
        RunMode::CheckConfig => return Settings::standard()?.check(),
        RunMode::Preferences => return preferences::run(),
        RunMode::CredentialTarget(_) | RunMode::CheckCredentials | RunMode::CheckService(_) => {
            return services::run(&mode);
        }
        RunMode::CheckDictionary => return query::check_dictionary(),
        RunMode::InstallIpa(path) => {
            dictionary_update::Format::Ipa.install(&path)?;
            println!("英美音标库已安装。请退出并重新启动 Glosel。");
            return Ok(());
        }
        RunMode::OpenVocabulary => return notebook::run(),
        RunMode::Exchange { path, import } => return exchange::run(&path, import),
        RunMode::CheckVocabulary => {
            let directory = glosel_platform::config_dir().context("无法定位生词本目录")?;
            return Builder::new_current_thread().build()?.block_on(async move {
                let book = glosel_core::vocabulary::Vocabulary::open(directory).await?;
                let status = book.status().await;
                book.close().await?;
                let status = status?;
                tracing::info!(
                    version = status.version,
                    count = status.count,
                    read_only = status.read_only,
                    "生词本检查通过"
                );
                Ok(())
            });
        }
        RunMode::DictionaryUpdate {
            ref location,
            check,
        } => {
            return Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(dictionary_update::run(location, check));
        }
        _ => {}
    }
    // 固定在线检查在创建托盘、监听器及取词线程之前独立结束。
    if !mode.uses_tray() {
        let service = mode.plan(None)?.assemble(glosel_platform::google_api_key)?;
        return Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_fixed(&mode, &service));
    }
    // 在读配置、访问凭据或注册热键之前排除重复实例，工作线程回收后再释放。
    let _instance = Instance::acquire()
        .context("无法检查 Glosel 实例")?
        .context("Glosel 已在当前会话运行，请先从托盘退出再切换版本")?;
    let settings = Settings::standard()?;
    let config = settings.load()?;
    if phase2 {
        perf::validate(config.as_ref())?;
    }
    let first = welcome::needed(&mode, config.as_ref());
    let (started, result) = std::sync::mpsc::channel();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            let start = move |cx: &mut App, config| {
                let session = start_session(cx, mode, config, startup, profiling, phase2, latency);
                if session.is_err() {
                    cx.quit();
                }
                let _ = started.send(session);
            };
            if first {
                welcome::show(cx, settings, start);
            } else {
                start(cx, config);
            }
        });
    // 用户关闭首次引导时尚未创建托盘、工作线程或监听器。
    if let Ok(session) = result.try_recv() {
        session?();
    }
    Ok(())
}

fn start_session(
    cx: &mut App,
    mode: RunMode,
    config: Option<glosel_core::config::Config>,
    startup: Instant,
    profiling: bool,
    phase2: bool,
    latency: bool,
) -> Result<impl FnOnce() + use<>> {
    if matches!(mode, RunMode::Resident)
        && let Some(config) = &config
    {
        match config.services().next() {
            _ if config.allows_fallback() => {}
            Some(glosel_core::config::TranslationService::OpenAi(_)) => {
                tracing::warn!(
                    "首选 AI 服务未授权按顺序运行，本次仅查本地词典。可用 --check-config 核对服务配置"
                );
            }
            Some(_) if config.services().nth(1).is_some() => {
                tracing::warn!("当前只使用首选翻译服务，未启用自动回退");
            }
            _ => {}
        }
        let copy_upload_rules = config.upload_rule_count();
        if copy_upload_rules > 0 {
            tracing::info!(
                copy_upload_rules,
                "已启用部分应用的复制结果联网，翻译快捷键 在词典未命中或未安装时可能发送选区"
            );
        } else {
            tracing::info!("受限复制结果仅可本地查询");
        }
    }
    if let Some(config) = &config {
        crate::theme::install(cx, config.appearance());
        if matches!(mode, RunMode::Resident) {
            cx.set_global(crate::speech_worker::Settings(config.speech()));
        }
    }
    let keys = config
        .as_ref()
        .filter(|_| matches!(mode, RunMode::Resident))
        .map(|config| config.hotkeys())
        .unwrap_or_default();
    let plan = mode.plan(config)?;
    let service = plan.assemble(glosel_platform::google_api_key)?;
    let status = service.status();
    let source = Source::from(&service);
    let check = matches!(mode, RunMode::CheckUia | RunMode::Copy(_, true));
    let web_window = matches!(mode, RunMode::WebWindow);
    let entry = if plan.listening == glosel_platform::Listening::Preview {
        format!("左击「T」或按 {}", keys.translate)
    } else {
        format!("按 {}", keys.translate)
    };
    let runtime = Builder::new_current_thread().enable_all().build()?;
    match &service {
        Service::Echo { .. } => {}
        Service::Dictionary => tracing::info!("仅查本地英文单词和短语，未命中不联网"),
        Service::Ordered(candidates, _) => tracing::info!(
            ready = candidates.len(),
            "{entry} 优先查本地词典。允许外发的原文可能依次提交到多个服务，网页请求 URL 含原文，个人密钥服务可能计费"
        ),
        Service::Google(..) if web_window => {
            if profiling {
                tracing::info!(
                    "Alt + Q 仅允许两条公开样例进入 Google 请求 URL，Esc 收起后停止查询，启动 180 秒后退出"
                );
            } else {
                tracing::info!("Alt + Q 仅允许两条公开样例进入 Google 请求 URL，Esc 或 180 秒退出");
            }
        }
        Service::Google(engine, _) if engine.is_web() => tracing::info!(
            provider = status,
            "{entry} 优先查本地单词，未命中或未安装时允许外发的原文将进入 Google 请求 URL"
        ),
        Service::Google(..) => tracing::info!(
            provider = status,
            "{entry} 优先查本地单词，未命中或未安装时可能将允许外发的原文发送给 Google Cloud 并计费"
        ),
    }
    let (tx, commands) = async_channel::unbounded();
    let switch = plan.icon.clone();
    let tray = Arc::new(
        Tray::configured(tx.clone(), status, plan.listening, keys, switch.is_some())
            .context("无法启动托盘")?,
    );
    // 工作线程不延长托盘和全局监听的寿命。退出后仍完成条件恢复并记录无正文警告。
    let notifier = Arc::downgrade(&tray);
    let handle = runtime.handle().clone();
    let (favorites, writes) = crate::popup::favorite::queue();
    let stop = favorites.clone();
    let (jobs, incoming) = async_channel::bounded(1);
    let (results, selections) = async_channel::unbounded();
    let plan = Arc::new(plan);
    let (previews, preview_worker) = if switch.is_some() {
        let prepare = tx.clone();
        let (tx, rx) = async_channel::bounded(1);
        let plan = plan.clone();
        let results = results.clone();
        match thread::Builder::new()
            .name("uia-preview".into())
            .spawn(move || {
                work::preview_worker(rx, results, &plan, move |id| {
                    let _ = prepare.try_send(Command::PrepareIcon(id));
                })
            }) {
            Ok(handle) => (tx, Some(handle)),
            Err(error) => {
                tracing::warn!(%error, "无法启动独立预览线程，沿用串行取词");
                (jobs.clone(), None)
            }
        }
    } else {
        (jobs.clone(), None)
    };
    let worker = thread::Builder::new().name("uia".into()).spawn(move || {
        work::worker(incoming, results, &plan, check, || {
            if let Some(tray) = notifier.upgrade() {
                tray.warn_clipboard();
            }
        })
    })?;
    let network = match thread::Builder::new()
        .name("translations".into())
        .spawn(move || {
            // 即使关闭弹窗或退出应用，也要完成已点击的收藏，不再接收新操作。
            runtime.block_on(crate::popup::favorite::serve(
                writes,
                glosel_platform::config_dir,
            ));
        }) {
        Ok(worker) => worker,
        Err(err) => {
            previews.close();
            jobs.close();
            let _ = worker.join();
            if let Some(preview) = preview_worker {
                let _ = preview.join();
            }
            return Err(err.into());
        }
    };
    // 静默启动时尚无窗口触发下一次 GPUI 更新，不能把消息循环挂在 defer 上。
    // 直接排入前台执行器。首次引导完成时也使用相同的启动路径。
    {
        cx.set_global(favorites);
        if matches!(mode, RunMode::Resident) {
            cx.set_global(crate::popup::SettingsLink(tx.clone()));
        }
        if phase2 {
            cx.set_global(perf::Controls(tx.clone()));
        }
        let close_tx = tx.clone();
        let interactive = matches!(mode, RunMode::CheckWindow);
        let demo = interactive || matches!(mode, RunMode::Demo);
        let once = demo || check || web_window;
        let inspect = if interactive || web_window || phase2 {
            WindowCheck::Interactive
        } else if once || profiling {
            WindowCheck::Geometry
        } else {
            WindowCheck::Off
        };
        if demo {
            let _ = tx.try_send(Command::Demo);
        }
        if check || interactive || web_window || latency {
            let quit = tx.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(if interactive || latency {
                    300
                } else if web_window {
                    180
                } else {
                    90
                }));
                let _ = quit.try_send(Command::Quit);
            });
        }
        let measuring = matches!(mode, RunMode::Measure(_));
        if measuring {
            let long = matches!(mode, RunMode::Measure(true));
            thread::spawn(move || measure(tx, long));
        }
        cx.spawn(async move |cx| {
            let mut flow = work::Coordinator::with_queues(jobs.clone(), previews.clone());
            let (events, rx) = unbounded_channel::<Event>();
            let mut updates = updates::Updates::new(rx);
            let (measure_tx, measurements) = async_channel::bounded::<Measurement>(1);
            let mut popup: Option<PopupWindow> = None;
            let mut icon = icon::IconWindow::default();
            let mut notebook = None;
            let mut preferences = None;
            let mut notice = None;
            let mut count = 0;
            let mut created = 0;
            let mut sample_start = None;
            let mut check_focus = None;
            let mut web_stopped = false;
            let mut web_idle = false;
            let mut timeline = perf::Timeline::default();
            tracing::debug!(target: "glosel_perf", stage = "ready", elapsed_us = startup.elapsed().as_micros());
            loop {
                let icon_due = flow.icon_deadline();
                let mut sample = perf::ORIGINAL;
                let deadline = icon_due.or_else(|| flow.reading().map(|(id, start)| (id, start + READ_LIMIT)));
                // Word 慢预览返回时常已过显示时间，避免再排一次零时长定时器。
                let timer = deadline.and_then(|(_, due)| due.checked_duration_since(Instant::now()))
                    .map(|delay| cx.background_executor().timer(delay));
                let (id, trigger) = tokio::select! {
                    biased;
                    command = commands.recv() => {
                        let mut anchor = None;
                        let mut pdf_confirmation = None;
                        let input = match command {
                            Ok(Command::CopyPdfOnce(id, at)) => {
                                pdf_confirmation = Some(id);
                                Input::Hotkey(Foreground::capture(), at)
                            }
                            Ok(Command::Hotkey(target, at, point)) => {
                                if web_idle { continue; }
                                anchor = Some(point);
                                Input::Hotkey(target, at)
                            }
                            Ok(Command::Preferences | Command::DictionarySettings(_))=>{
                                let dictionary = matches!(command, Ok(Command::DictionarySettings(_)));
                                if let Ok(Command::DictionarySettings(id)) = command && flow.popup_id() != Some(id) {
                                    continue;
                                }
                                tracing::debug!(target:"glosel_perf",stage="settings");
                                if preferences::show(&mut preferences,close_tx.clone(),dictionary,cx).await.is_err(){
                                    notice::show(&mut notice,"无法打开设置，请检查配置文件和读取权限。",cx).await;
                                }
                                Input::Close
                            }
                            Ok(Command::LaunchVsCode(id))=>{
                                if id.is_some() && flow.popup_id() != id {
                                    continue;
                                }
                                if cx.background_executor().spawn(async { glosel_platform::launch_vscode(None) }).await.is_err() {
                                    notice::show(&mut notice,"无法启动 VS Code。请检查稳定版是否装在默认位置，或在编辑器中将 editor.accessibilitySupport 设为 on。",cx).await;
                                }
                                Input::Close
                            }
                            Ok(Command::About)=>{
                                notice::show(&mut notice,notice::Content::About(handle.clone()),cx).await;
                                Input::Close
                            }
                            Ok(Command::ToggleIcon(enabled)) | Ok(Command::IconSaved(enabled)) => {
                                let Some(switch) = &switch else { continue };
                                if matches!(command, Ok(Command::ToggleIcon(_)))
                                    && preferences::toggle(preferences,enabled,cx).await.is_err() {
                                    notice::show(&mut notice,"图标开关未更改，请检查配置文件和写入权限。",cx).await;
                                    continue;
                                }
                                switch.store(enabled,std::sync::atomic::Ordering::Release);
                                tray.set_icon(enabled);
                                Input::Close
                            }
                            Ok(Command::Vocabulary)=>{
                                tracing::debug!(target:"glosel_perf",stage="notebook");
                                if notebook::show(&mut notebook,cx).await.is_err(){notice::show(&mut notice,"无法打开生词本，请检查数据库和目录权限。",cx).await;}
                                Input::Close
                            }
                            Ok(Command::OpenConfig) => {
                                cx.background_executor().spawn(async {
                                    if glosel_platform::open_config_dir().is_err() {
                                        tracing::warn!("无法打开当前数据目录，请检查目录权限");
                                    }
                                }).detach();
                                continue;
                            }
                            Ok(Command::Quit) if preferences.is_some_and(|w| w.update(cx, |view, _, _| view.busy).unwrap_or(false))
                                || notebook.is_some_and(|w| w.update(cx, |view, _, _| view.busy()).unwrap_or(false)) => {
                                notice::show(&mut notice,"设置或生词本正在处理操作，请完成后再退出。",cx).await;
                                continue;
                            }
                            Err(_) | Ok(Command::Quit) => break,
                            Ok(Command::Close) => Input::Close,
                            Ok(Command::Demo) => Input::Demo,
                            Ok(Command::LongDemo) if phase2 => {
                                sample = perf::LONG;
                                Input::Demo
                            }
                            Ok(Command::EnglishDemo) if phase2 => {
                                sample = perf::ENGLISH;
                                Input::Demo
                            }
                            Ok(Command::LongDemo | Command::EnglishDemo) => continue,
                            Ok(Command::IconForeground(window)) => {
                                if flow.resume_verify(|target| target.matches_window(window)) {
                                    tracing::debug!(target:"glosel_perf",stage="verify_resume");
                                    continue;
                                }
                                tracing::debug!(target:"glosel_perf",stage="verify_switch");
                                Input::Switch
                            }
                            Ok(Command::PrepareIcon(id)) => {
                                if commands.is_empty() && flow.can_prepare_icon(id, Instant::now()) {
                                    let start = Instant::now();
                                    if let Err(error) = icon.prepare(cx, close_tx.clone()).await {
                                        tracing::debug!(%error, "预建图标窗口失败，显示前重试");
                                    } else {
                                        tracing::debug!(target:"glosel_perf",stage="icon_prepare",?id,elapsed_us=start.elapsed().as_micros());
                                    }
                                }
                                continue;
                            }
                            Ok(Command::Input(input)) => input,
                        };
                        let visible = flow.popup_id().is_some();
                        let icon_visible = icon.visible();
                        let action = flow.apply_command(input, pdf_confirmation, || icon.hide(cx));
                        if matches!(action, Action::Ignore) { continue; }
                        if profiling {
                            timeline.start(&action);
                            if visible && matches!(action, Action::Clear | Action::Preview(..)) {
                                tracing::debug!(target: "glosel_perf", stage = "dismissed");
                            }
                        }
                        if phase2 && icon_visible {
                            let reason = match input {
                                Input::Click(..) => "click",
                                Input::CancelIcon(_) => "cancel",
                                Input::Key => "key",
                                Input::Switch => "switch",
                                Input::Away => "away",
                                Input::Press => "press",
                                Input::Wheel => "wheel",
                                _ => "other",
                            };
                            tracing::debug!(target:"glosel_perf",stage="icon_hide",reason);
                        }
                        icon.hide(cx);
                        sample_start = None;
                        match action {
                            Action::Verify(..) => continue,
                            Action::Clear if once && !(web_window && profiling) => {
                                if let Some(original) = check_focus.take() {
                                    let reason = match input {
                                        Input::Dismiss(_) => "dismiss",
                                        Input::Press => "press",
                                        Input::Wheel => "wheel",
                                        Input::Switch => "switch",
                                        _ => "other",
                                    };
                                    tracing::info!(stage = "close", reason, focus_unchanged = Foreground::is_current(original));
                                }
                                break;
                            }
                            Action::Clear | Action::Preview(..) => {
                                if visible {
                                    // 网页采样组保留已初始化的服务和隐藏窗口，直至原定的 180 秒退出。
                                    web_idle = web_window && profiling;
                                    tray.set_visible(None);
                                    if let Some(window) = popup.as_ref().map(|p| p.window)
                                        && let Err(error) = reset_popup(window, cx, None, Source::Echo)
                                            .and_then(|hwnd| hide_popup(hwnd).map_err(Into::into))
                                    {
                                        tracing::warn!(%error, "收起失败，销毁弹窗");
                                        let _ = window.update(cx, |_, w, _| w.remove_window());
                                        popup = None;
                                    }
                                    if web_idle && popup.is_some() {
                                        tracing::debug!(target: "glosel_perf", stage = "web_idle");
                                    }
                                }
                                continue;
                            }
                            Action::Query(id, ..) => (id, PopupTrigger::Query(source, anchor)),
                            Action::Demo(id) if phase2=>{
                                flow.session.submit(id,sample,vec![perf::Fixture],Duration::from_secs(5),&handle,events.clone());
                                (id,PopupTrigger::Query(Source::Fixture,None))
                            }
                            Action::Demo(id) => {
                                flow.session.submit(id, SAMPLE, vec![Mock::echo()], Duration::from_secs(2), &handle, events.clone());
                                (id, PopupTrigger::Demo)
                            }
                            Action::Ignore => continue,
                        }
                    }
                    _ = async {
                        if let Some(timer) = timer { timer.await; }
                    }, if deadline.is_some() => {
                        if let Some((id, due)) = icon_due {
                            if let Err(error) = icon.prepare(cx, close_tx.clone()).await {
                                tracing::warn!(%error, "无法创建划词图标");
                                flow.apply(Input::Close);
                                continue;
                            }
                            if !commands.is_empty() { continue; }
                            let Some((target, point)) = flow.icon_target(id, Instant::now()) else { continue };
                            if !target.is_current() {
                                flow.apply(Input::Close);
                            } else if let Err(error) = icon.show(cx, id, point,inspect) {
                                tracing::warn!(%error, "无法显示划词图标");
                                icon.destroy(cx);
                                flow.apply(Input::Close);
                            } else if !target.is_current() {
                                icon.hide(cx);
                                flow.apply(Input::Close);
                            } else {
                                tracing::debug!(target: "glosel_perf", stage = "icon", ?id, elapsed_us = (due.elapsed() + glosel_core::interaction::ICON_DELAY).as_micros());
                            }
                        } else if let Some(id) = flow.expire(Instant::now()) {
                            flow.session.submit_local(id, Update::End(Err(Failure::Timeout)), &events);
                        }
                        continue;
                    }
                    selected = selections.recv() => {
                        let Ok(reply) = selected else { break };
                        match flow.deliver(reply, Foreground::is_current) {
                            None => continue,
                            Some(work::Delivery::Querying(id, anchor)) => {
                                // 先于查库结果入队，与后续引擎事件共用编号检查。
                                let _ = events.send(Event::local(id, Update::Reset));
                                let Some(point) = anchor else { continue };
                                (id, PopupTrigger::Query(source, Some(point)))
                            }
                            Some(work::Delivery::Finished(id, triggered, access, result)) => {
                                if latency {
                                    let matched = result.as_ref().is_ok_and(|r| perf::sample_matches(r, "bilingual") || perf::sample_matches(r, "actioned"));
                                    tracing::debug!(target:"glosel_perf",stage="latency_sample", ?id, matched);
                                }
                                if web_window && let Ok(Lookup::Text(text)) = &result {
                                    let Some(lang) = public_sample(text).filter(|_| !web_stopped) else {
                                        flow.session.submit_local(id, Update::SelectionFailed("验收已停止或选区不匹配，未发送。".into()), &events);
                                        continue;
                                    };
                                    sample_start = Some((lang, triggered));
                                }
                                if let Some(window) = popup.as_ref().map(|p| p.window)
                                {
                                    let original = result.as_ref().ok().and_then(Lookup::original);
                                    let _ = window.update(cx, |view, _, _| view.remember_query(id, access, original));
                                }
                                finish_lookup(&mut flow.session, id, result, &service, &handle, &events);
                                continue;
                            }
                        }
                    }
                    event = updates.recv() => {
                        let Some(event) = event else { break };
                        let id = event.0;
                        let attempt = event.attempt();
                        let Some(update) = flow.session.take_update(event) else { continue };
                        let Some(window) = popup.as_ref().map(|p| p.window) else { continue };
                        let end = match &update {
                            Update::End(result) => Some(*result),
                            _ => None,
                        };
                        if matches!(update,Update::Chunk(_)) {timeline.chunk(id);}
                        if let Some(result) = end { timeline.end(id, result.is_ok()); }
                        if let Some(result) = end
                            && let Some((lang, start)) = sample_start.take()
                        {
                            web_stopped = result.is_err();
                            tracing::info!(stage = "web_window", source = lang, elapsed_ms = start.elapsed().as_millis(), ?result, "样例从触发到收到结束事件");
                        }
                        if window.update(cx, |view, _, cx| {
                            if view.id != Some(id) { return; }
                            view.apply_service(&service, attempt, update);
                            if end == Some(Ok(())) {
                                view.check_favorite(cx);
                            }
                            if let Some(result) = end && matches!(mode, RunMode::Resident) {
                                // 来源只含固定标签，结果只含成功或错误类别，不记录选区和译文。
                                tracing::info!(stage = "result", source = ?view.visible_source(), ?result);
                            }
                            if check {
                                tracing::info!(stage = "popup", sample = view.sample_status(), "样例比对");
                            }
                            cx.notify();
                        }).is_err() {
                            flow.apply(Input::Close);
                            popup = None;
                            tray.set_visible(None);
                        } else if end == Some(Ok(())) {
                            count += 1;
                        }
                        continue;
                    }
                    measured = measurements.recv() => {
                        let Ok(size) = measured else { break };
                        // 成功结束后会话已经封存，但窗口仍可见。以可见编号和正文版本为准。
                        if flow.popup_id() != Some(size.id) { continue; }
                        if profiling && let Some(shown) = &popup
                            && let Ok(Some(body)) = shown.window.read_with(cx, |view, _| {
                                view.accepts(size).then(|| view.has_result_body())
                            })
                        {
                            timeline.layout(size.id, body);
                        }
                        if let Some(shown) = &mut popup
                            && let Err(error) = shown.resize(cx, size)
                        {
                            flow.apply(Input::Close);
                            tray.set_visible(None);
                            let _ = shown.window.update(cx, |_, w, _| w.remove_window());
                            popup = None;
                            tracing::error!(%error, "无法调整弹窗");
                        }
                        // 四次完成后正常退出，下一组使用独立的进程和词库连接。
                        if latency && count >= 4 && timeline.finished() {
                            break;
                        }
                        continue;
                    }
                };
                let original = Foreground::capture();
                let fixture=matches!(trigger,PopupTrigger::Query(Source::Fixture,_));
                let cached = popup.take().map(|p| p.window);
                match show_popup(cx, cached, close_tx.clone(), id, trigger, inspect, measure_tx.clone()).await {
                    Ok(window) => {
                        if fixture {
                            let _=window.window.update(cx,|view,_,_|view.remember_query(id,glosel_core::speech::Access::LocalOnly,Some(sample)));
                        }
                        if cached.is_none() { created += 1; }
                        let focus_unchanged = original.is_current();
                        if once || matches!(mode, RunMode::Resident) { tracing::info!(stage = "window", focus_unchanged); }
                        if interactive { check_focus = Some(original); }
                        if !focus_unchanged { tracing::warn!("弹窗出现期间前台窗口或焦点发生变化"); }
                        popup = Some(window);
                        tray.set_visible(Some(id));
                    }
                    Err(error) => {
                        flow.apply(Input::Close);
                        tray.set_visible(None);
                        tracing::error!(%error, "无法显示弹窗");
                    }
                }
            }
            flow.apply(Input::Close);
            // GPUI 在消息循环结束后统一销毁窗口。提前移除会让 Windows 的
            // 移动、缩放回调找不到原窗口。退出前只收起界面、清空正文并停声。
            icon.hide(cx);
            if let Some(PopupWindow { window, .. }) = popup {
                tray.set_visible(None);
                if let Err(error) = reset_popup(window, cx, None, Source::Echo)
                    .and_then(|hwnd| hide_popup(hwnd).map_err(Into::into))
                {
                    tracing::warn!(%error, "退出时未能收起弹窗");
                }
            }
            if measuring { tracing::info!(created, "弹窗创建次数"); }
            tracing::info!(completed = count, "退出原型");
            previews.close();
            jobs.close();
            drop(tray);
            cx.update(|cx| cx.quit());
        }).detach();
    }
    Ok(move || {
        stop.close();
        let _ = network.join();
        // 复制发出后即使退出也应给工作线程机会完成条件恢复。
        let _ = worker.join();
        if let Some(preview) = preview_worker {
            let _ = preview.join();
        }
    })
}

// 收起或改选时清空上次的文本、鼠标选区、复制提示和滚动位置。
// 新请求的第一帧不能等到后台取词或翻译响应后才重置。
fn reset_popup(
    window: WindowHandle<Popup>,
    cx: &mut AsyncApp,
    id: Option<RequestId>,
    source: Source,
) -> Result<isize> {
    window.update(cx, |view, w, cx| {
        view.reset(id, source);
        cx.notify();
        w.refresh();
        native(w)
    })?
}

struct PopupWindow {
    window: WindowHandle<Popup>,
    placement: PopupPlacement,
}

impl PopupWindow {
    fn resize(&mut self, cx: &mut AsyncApp, size: Measurement) -> Result<()> {
        let hwnd = self.window.update(cx, |view, w, _| {
            view.accepts(size).then(|| native(w)).transpose()
        })??;
        if let Some(hwnd) = hwnd {
            self.placement
                .resize_with_minimum(hwnd, size.height, size.minimum)?;
        }
        Ok(())
    }
}

enum PopupTrigger {
    Query(Source, Option<Anchor>),
    Demo,
}

async fn show_popup(
    cx: &mut AsyncApp,
    cached: Option<WindowHandle<Popup>>,
    tx: async_channel::Sender<Command>,
    id: RequestId,
    trigger: PopupTrigger,
    inspect: WindowCheck,
    measurements: async_channel::Sender<Measurement>,
) -> Result<PopupWindow> {
    let window = match cached {
        Some(window) => window,
        None => create_popup(cx, tx, measurements).await?,
    };
    // SetWindowPos 同步触发移动和缩放回调，须先释放 GPUI 的可变借用。
    let (source, anchor) = match trigger {
        PopupTrigger::Demo => (Source::Echo, None),
        PopupTrigger::Query(source, anchor) => (source, anchor),
    };
    let result = reset_popup(window, cx, Some(id), source)
        .and_then(|hwnd| PopupPlacement::show(hwnd, inspect, anchor).map_err(Into::into));
    match result {
        Ok(placement) => Ok(PopupWindow { window, placement }),
        Err(error) => {
            let _ = window.update(cx, |_, w, _| w.remove_window());
            Err(error)
        }
    }
}

async fn create_popup(
    cx: &mut AsyncApp,
    tx: async_channel::Sender<Command>,
    measurements: async_channel::Sender<Measurement>,
) -> Result<WindowHandle<Popup>> {
    let options = WindowOptions {
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        titlebar: None,
        show: false,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let window = cx
        .open_window(options, move |window, cx| {
            window.set_window_title("Glosel");
            window.on_window_should_close(cx, move |window, cx| {
                if let Some(view) = window.root::<Popup>().flatten()
                    && let Some(id) = view.read(cx).id
                {
                    let _ = tx.try_send(Command::Input(Input::Dismiss(id)));
                }
                false
            });
            cx.new(|_| Popup::new(measurements))
        })
        .await?;
    Ok(window)
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_window_accepts_only_individual_public_fixture_lines() {
        let fixture = include_str!("../../../fixtures/Glosel-P032.txt");
        assert_eq!(
            fixture
                .lines()
                .map(super::public_sample)
                .collect::<Vec<_>>(),
            [Some("en"), Some("ja")]
        );
        for bad in [
            "",
            " ",
            "Read at your own pace",
            "これはペンです。x",
            fixture,
        ] {
            assert_eq!(super::public_sample(bad), None);
        }
        assert_eq!(super::public_sample(" これはペンです。\r\n"), Some("ja"));
    }
}
