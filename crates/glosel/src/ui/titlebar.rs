//! 共享标题栏。Windows 由 GPUI 标记非客户区，其他平台保留系统标题栏。
use crate::{theme::Palette, ui};
use gpui::{prelude::*, *};

const HEIGHT: f32 = 46.;

fn caption_button(p: Palette, area: WindowControlArea, maximized: bool) -> Stateful<Div> {
    let (id, label, glyph) = match area {
        WindowControlArea::Min => ("minimize", "最小化", "\u{e921}"),
        WindowControlArea::Max if maximized => ("maximize", "还原", "\u{e923}"),
        WindowControlArea::Max => ("maximize", "最大化", "\u{e922}"),
        WindowControlArea::Close => ("close", "关闭", "\u{e8bb}"),
        WindowControlArea::Drag => unreachable!(),
    };
    // 缩放、贴靠和关闭由窗口系统处理，关闭仍经过 on_window_should_close。
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .window_control_area(area)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h(px(HEIGHT))
        .text_color(p.text)
        .hover(move |s| {
            if matches!(area, WindowControlArea::Close) {
                s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
            } else {
                s.bg(p.hover)
            }
        })
        .child(ui::symbol(glyph).text_size(px(11.)).line_height(px(12.)))
        .tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, label.into())).into())
}

pub(crate) fn bar(
    window: &Window,
    p: Palette,
    label: &'static str,
    count: Option<String>,
    actions: Div,
) -> Div {
    // 窄窗先让出字标位置，保留标题、匹配数和完整的窗口按钮。
    let title = div()
        .flex()
        .flex_1()
        .min_w_0()
        .h(px(HEIGHT))
        .pl(px(16.))
        .pr(px(10.))
        .items_center()
        .gap(px(10.))
        .window_control_area(WindowControlArea::Drag)
        .when(window.viewport_size().width >= px(720.), |title| {
            ui::brand(title, p, None).child(div().w(px(1.)).h(px(16.)).bg(p.border))
        })
        .child(
            div()
                .flex_none()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .when_some(count, |title, count| {
            title.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(p.secondary)
                    .child(count),
            )
        });
    div()
        .flex()
        .flex_none()
        .items_center()
        .bg(p.toolbar)
        .border_b_1()
        .border_color(p.divider)
        .child(title)
        .child(actions.flex_none().mr(px(10.)))
        .when(cfg!(windows), |bar| {
            let maximized = window.is_maximized();
            bar.child(div().w(px(1.)).h(px(18.)).bg(p.divider))
                .children(
                    [
                        WindowControlArea::Min,
                        WindowControlArea::Max,
                        WindowControlArea::Close,
                    ]
                    .map(|area| caption_button(p, area, maximized)),
                )
        })
}
