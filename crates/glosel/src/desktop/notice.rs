//! 关于和托盘操作反馈共用一个窗口，避免连续点击反复弹出。
use gpui::{prelude::*, *};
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
                    .child(concat!("Glosel  ", env!("CARGO_PKG_VERSION"))),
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
