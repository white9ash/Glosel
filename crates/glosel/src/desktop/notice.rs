//! 关于和托盘操作反馈共用一个窗口，避免连续点击反复弹出。
use crate::ui;
use glosel_engine::update::{self, CheckError, Update};
use gpui::{prelude::*, *};
use tokio::{
    runtime::{Builder, Handle},
    task::{AbortHandle, Id, JoinHandle},
};

const ABOUT: &str =
    "选中文字后点击「T」或按翻译快捷键，按 Esc 收起。左击托盘打开生词本，右击调整设置。";

// 单独查看版本时复用托盘窗口，无需读取配置、注册热键或启动监听。
pub(super) fn run() -> anyhow::Result<()> {
    // 常驻入口复用已有的 Tokio 线程。独立窗口没有常驻会话，单独驱动一个运行时。
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let handle = runtime.handle().clone();
    let (stop, done) = tokio::sync::oneshot::channel::<()>();
    let worker = std::thread::Builder::new()
        .name("about".into())
        .spawn(move || {
            let _ = runtime.block_on(done);
            runtime.shutdown_background();
        })?;
    let (tx, rx) = std::sync::mpsc::channel();
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                let mut current = None;
                show(&mut current, Content::About(handle), cx).await;
                let _ = tx.send(current.is_some());
                if current.is_none() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    drop(stop);
    let _ = worker.join();
    anyhow::ensure!(rx.try_recv().unwrap_or(false), "无法打开关于窗口");
    Ok(())
}

#[derive(Clone)]
pub(super) enum Content {
    About(Handle),
    Feedback(&'static str),
}

impl From<&'static str> for Content {
    fn from(message: &'static str) -> Self {
        Self::Feedback(message)
    }
}

type Outcome = Result<Update, CheckError>;

struct Pending(AbortHandle);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Default)]
enum Check {
    #[default]
    Idle,
    Running(Pending),
    Cancelled,
    Finished(Outcome),
}

impl Check {
    fn start(
        &mut self,
        runtime: &Handle,
        request: impl Future<Output = Outcome> + Send + 'static,
    ) -> Option<JoinHandle<Outcome>> {
        if matches!(self, Self::Running(_)) {
            return None;
        }
        let task = runtime.spawn(request);
        *self = Self::Running(Pending(task.abort_handle()));
        Some(task)
    }

    fn finish(&mut self, id: Id, outcome: Outcome) {
        if matches!(self, Self::Running(pending) if pending.0.id() == id) {
            *self = Self::Finished(outcome);
        }
    }

    fn page(&self) -> Option<&str> {
        match self {
            Self::Finished(Ok(Update::Available(release))) => Some(release.page()),
            _ => None,
        }
    }

    // 点击时重新判断当前状态，不让旧按钮持有前一次检查的链接。
    fn open_page(&self, open: impl FnOnce(&str)) {
        if let Some(page) = self.page() {
            open(page);
        }
    }

    fn status(&self) -> String {
        match self {
            Self::Idle => "点击后连接 GitHub，不会自动下载或安装。".into(),
            Self::Running(_) => "正在查询 GitHub 上的最新正式版…".into(),
            Self::Cancelled => "已取消检查。".into(),
            Self::Finished(Err(error)) => error.to_string(),
            Self::Finished(Ok(Update::Current)) => "已是最新正式版。".into(),
            Self::Finished(Ok(Update::Ahead)) => "当前版本高于已发布的正式版。".into(),
            Self::Finished(Ok(Update::Available(release))) => {
                format!("发现新版本 {}，可前往 GitHub 下载。", release.version())
            }
        }
    }
}

pub(super) struct Notice {
    content: Content,
    check: Check,
}

impl Notice {
    fn check(&mut self, cx: &mut Context<Self>) {
        let Content::About(runtime) = &self.content else {
            return;
        };
        let Some(task) = self.check.start(runtime, update::check()) else {
            return;
        };
        let id = task.id();
        cx.spawn(async move |this, cx| {
            let outcome = task.await.unwrap_or(Err(CheckError::Unavailable));
            let _ = this.update(cx, |view, cx| {
                view.check.finish(id, outcome);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn controls(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let running = matches!(self.check, Check::Running(_));
        let failed = matches!(self.check, Check::Finished(Err(_)));
        let available = self.check.page().is_some();
        let actions =
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .mt_3()
                .when(available, |row| {
                    row.child(ui::primary(p, "release-page", "打开发布页").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.check.open_page(|page| cx.open_url(page))
                        }),
                    ))
                });
        let action = if running {
            ui::button(p, "cancel-update", "取消检查").on_click(cx.listener(|this, _, _, cx| {
                if matches!(this.check, Check::Running(_)) {
                    this.check = Check::Cancelled;
                    cx.notify();
                }
            }))
        } else {
            let label = if failed { "重试" } else { "检查更新" };
            if available {
                ui::button(p, "check-update", label)
            } else {
                ui::primary(p, "check-update", label)
            }
            .on_click(cx.listener(|this, _, _, cx| this.check(cx)))
        };
        div()
            .mt_4()
            .rounded_lg()
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .p_3()
            .text_sm()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("应用更新"))
            .child(
                div()
                    .mt_1()
                    .text_color(if failed { p.warn } else { p.muted })
                    .child(self.check.status()),
            )
            .child(actions.child(action))
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        div()
            .id("notice")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .font_family(font)
            .bg(p.toolbar)
            .text_color(p.text)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_xl()
                    .text_color(p.accent)
                    .child(glosel_core::release::PRODUCT),
            )
            .child(div().mt_2().text_sm().child(match self.content {
                Content::About(_) => ABOUT,
                Content::Feedback(message) => message,
            }))
            .when(matches!(self.content, Content::About(_)), |body| {
                body.child(self.controls(p, cx))
            })
    }
}

pub(super) async fn show(
    current: &mut Option<WindowHandle<Notice>>,
    content: impl Into<Content>,
    cx: &mut AsyncApp,
) {
    let content = content.into();
    if let Some(window) = current
        && window
            .update(cx, |view, w, cx| {
                if !matches!(
                    (&view.content, &content),
                    (Content::About(_), Content::About(_))
                ) {
                    view.check = Check::Idle;
                }
                view.content = content.clone();
                w.activate_window();
                cx.notify();
            })
            .is_ok()
    {
        return;
    }
    let bounds = cx.update(|cx| Bounds::centered(None, size(px(460.), px(285.)), cx));
    match cx
        .open_window(
            WindowOptions {
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("关于 Glosel");
                w.activate_window();
                cx.new(|_| Notice {
                    content,
                    check: Check::Idle,
                })
            },
        )
        .await
    {
        Ok(window) => {
            *current = Some(window);
            cx.update(|cx| cx.activate(true));
        }
        Err(_) => tracing::warn!("无法显示托盘提示"),
    }
}

#[cfg(test)]
mod tests;
