//! 关于和托盘操作反馈共用一个窗口，避免连续点击反复弹出。
use gpui::{prelude::*, *};
pub(super) const ABOUT: &str = "Windows 划词翻译工具。选中文字后点击「译」或使用翻译快捷键，按 Esc 收起。左击托盘打开生词本，右击调整设置。";

// 单独查看版本时复用托盘窗口，无需读取配置、注册热键或启动监听。
pub(super) fn run() -> anyhow::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                let mut current = None;
                show(&mut current, ABOUT, cx).await;
                let _ = tx.send(current.is_some());
                if current.is_none() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    anyhow::ensure!(rx.try_recv().unwrap_or(false), "无法打开关于窗口");
    Ok(())
}

pub(super) struct Notice(&'static str);

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        div()
            .id("notice")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .font_family(font)
            .bg(p.bg)
            .text_color(p.text)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_xl()
                    .text_color(p.accent)
                    .child(glosel_core::release::PRODUCT),
            )
            .child(div().mt_3().text_sm().child(self.0))
    }
}

pub(super) async fn show(
    current: &mut Option<WindowHandle<Notice>>,
    message: &'static str,
    cx: &mut AsyncApp,
) {
    if let Some(window) = current
        && window
            .update(cx, |view, w, cx| {
                view.0 = message;
                w.activate_window();
                cx.notify();
            })
            .is_ok()
    {
        return;
    }
    let bounds = cx.update(|cx| Bounds::centered(None, size(px(430.), px(210.)), cx));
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
                cx.new(|_| Notice(message))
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
