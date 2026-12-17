//! 划词弹窗、设置和生词本共享的标题、工具栏和词条排版。
pub(crate) mod icons;
mod logo;
mod scrollbar;
pub(crate) mod search;
pub(crate) use scrollbar::Scrollbar;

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
    title_style(p, word).child(original.trim().to_owned())
}

pub(crate) fn title_style(p: Palette, word: bool) -> Div {
    div()
        .w_full()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .text_size(rems(if word { 1.5 } else { 1.25 }))
        .line_height(rems(if word { 2. } else { 1.75 }))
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
        .text_size(px(16.))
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

/// 设置和引导共用的双态控件。轨道立即显示新状态，滑块只在目标变化时移动。
pub(crate) fn switch(
    p: Palette,
    id: impl Into<ElementId>,
    label: &'static str,
    on: bool,
) -> Stateful<Div> {
    let motion = SpringAnimation::new(SpringConfig::new(2025., 90., 1.))
        .to(px(if on { 23. } else { 3. }))
        .with_epsilon(0.1);
    let thumb = div()
        .absolute()
        .top(px(3.))
        .size(px(14.))
        .rounded_full()
        .bg(if on { p.on_accent } else { p.muted })
        .with_spring("thumb", motion, |thumb, x| thumb.left(x));
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(on.into())
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex_none()
        .flex()
        .items_center()
        .h(px(32.))
        .px_1()
        .rounded(px(5.))
        .hover(move |s| s.bg(p.hover))
        .active(move |s| s.bg(p.pressed))
        .focus_visible(move |s| s.bg(p.highlight))
        .child(
            div()
                .relative()
                .w(px(40.))
                .h(px(20.))
                .rounded_full()
                .bg(if on { p.accent } else { p.pressed })
                .child(thumb),
        )
}

pub(crate) fn choice(
    p: Palette,
    id: impl Into<ElementId>,
    label: &'static str,
    selected: bool,
) -> Stateful<Div> {
    action(p, id, label)
        .focusable()
        .tab_stop(true)
        .min_h(px(30.))
        .px_3()
        .bg(if selected { p.highlight } else { p.tint })
        .text_color(p.accent)
        .hover(move |s| s.bg(p.hover))
        .focus_visible(move |s| s.bg(p.highlight))
        .when(selected, |b| b.child(symbol("\u{e73e}")))
        .child(label)
}

pub(crate) fn button(p: Palette, id: &'static str, label: &'static str) -> Stateful<Div> {
    action(p, id, label)
        .hover(move |s| s.bg(p.hover))
        .child(label)
}

pub(crate) fn primary(p: Palette, id: &'static str, label: &'static str) -> Stateful<Div> {
    action(p, id, label)
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.bg(p.mark).text_color(p.surface))
        .min_h(px(30.))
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
    toolbar_icon(p, id, symbol(glyph), label)
}

pub(crate) fn toolbar_icon(
    p: Palette,
    id: &'static str,
    icon: impl IntoElement,
    label: &'static str,
) -> Stateful<Div> {
    action_icon(p, id, icon, label)
        .hover(move |s| s.bg(p.tint).text_color(p.accent))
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
