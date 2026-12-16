//! 划词弹窗、设置和生词本共享的标题、工具栏和词条排版。
mod logo;

use crate::theme::Palette;
use gpui::{prelude::*, *};

pub(crate) fn header(p: Palette) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .flex_none()
        .pl_4()
        .pr_2()
        .py(px(4.))
        .border_b_1()
        .border_color(p.divider)
}

pub(crate) fn brand(title: Div, p: Palette, label: Option<String>) -> Div {
    title
        .child(logo::wordmark(p.mark))
        .when_some(label, |title, label| {
            title.child(
                div()
                    .border_l_1()
                    .border_color(p.divider)
                    .pl_2()
                    .child(label),
            )
        })
}

pub(crate) fn window_header(p: Palette, label: &'static str) -> Div {
    let title = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .min_h(px(30.))
        .text_sm()
        .line_height(rems(1.25))
        .text_color(p.muted);
    header(p)
        .justify_between()
        .child(brand(title, p, Some(label.into())))
}

pub(crate) fn footer(p: Palette) -> Div {
    div()
        .px_2()
        .py_1()
        .bg(p.toolbar)
        .border_t_1()
        .border_color(p.divider)
}

pub(crate) fn window_footer(p: Palette) -> Div {
    footer(p)
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .pl_4()
        .gap_2()
        .text_size(rems(0.8125))
        .line_height(rems(1.25))
        .text_color(p.muted)
}

pub(crate) fn entry_title(p: Palette, word: bool, original: &str) -> Div {
    div()
        .w_full()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .text_size(rems(if word { 1.5 } else { 1.25 }))
        .line_height(rems(if word { 2. } else { 1.75 }))
        .child(original.trim().to_owned())
}

pub(crate) struct ActionHint(pub(crate) Palette, pub(crate) SharedString);

impl Render for ActionHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Self(p, label) = self;
        div()
            .max_w(px(320.))
            .rounded_md()
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_color(p.text)
            .text_sm()
            .px_2()
            .py_1()
            .child(label.clone())
    }
}

pub(crate) fn symbol(glyph: &'static str) -> Div {
    div()
        .font_family("Segoe MDL2 Assets")
        .flex_none()
        .text_size(px(14.))
        .line_height(px(16.))
        .child(glyph)
}

pub(crate) fn action_icon(
    p: Palette,
    id: &'static str,
    icon: impl IntoElement,
    label: &'static str,
) -> Stateful<Div> {
    action(p, id, label).child(icon)
}

pub(crate) fn action(p: Palette, id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(4.))
        .text_size(rems(0.8125))
        .line_height(rems(1.25))
        .text_color(p.text)
        .cursor_pointer()
        .active(move |s| s.bg(p.pressed))
}

pub(crate) fn button(p: Palette, id: &'static str, label: &'static str) -> Stateful<Div> {
    action(p, id, label)
        .hover(move |s| s.bg(p.hover))
        .child(label)
}

pub(crate) fn primary(p: Palette, id: &'static str, label: &'static str) -> Stateful<Div> {
    action(p, id, label)
        .px_3()
        .bg(p.accent)
        .text_color(p.on_accent)
        .hover(|s| s.opacity(0.9))
        .active(move |s| s.bg(p.accent).opacity(0.8))
        .child(label)
}

pub(crate) const TOOLBAR_BUTTON_SIZE: f32 = 30.;

pub(crate) fn toolbar_button(
    p: Palette,
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
) -> Stateful<Div> {
    action_icon(p, id, symbol(glyph), label)
        .hover(move |s| s.bg(p.hover))
        .size(px(TOOLBAR_BUTTON_SIZE))
        .p_0()
        .justify_center()
        .text_color(p.muted)
        .tooltip(move |_, cx| cx.new(|_| ActionHint(p, label.into())).into())
}

pub(crate) fn action_button(
    p: Palette,
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
) -> Stateful<Div> {
    action_icon(p, id, symbol(glyph), label)
        .hover(move |s| s.bg(p.hover))
        .child(label)
}
