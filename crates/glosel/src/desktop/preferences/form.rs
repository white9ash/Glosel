//! 只有草稿可编辑。切换到更严格的取词方式时清掉不再适用的授权。
use super::{Field, Preferences, button, row, section, setting, title};
use super::{card, setting_row};
use crate::ui;

use gpui::{prelude::*, *};

pub(super) fn line(name: &'static str, input: &Entity<Field>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(rems(6.5)).flex_none().child(name))
        .child(input.clone())
}

fn font_at(fraction: f32) -> u8 {
    12 + (fraction.clamp(0., 1.) * 8.).round() as u8
}

impl Preferences {
    pub(super) fn slide(&mut self, track: Bounds<Pixels>, x: Pixels, cx: &mut Context<Self>) {
        let size = font_at((x - track.left()) / track.size.width);
        if size != self.draft.appearance.font_size {
            self.edit(cx, |this, cx| {
                this.draft.appearance.font_size = size;
                this.size_input = Self::size_input(size, cx);
                crate::theme::preview(cx, this.window, &this.draft.appearance);
            });
        }
    }

    fn slider(&self, p: crate::theme::Palette, cx: &Context<Self>) -> impl IntoElement {
        let size = self.draft.appearance.font_size;
        let fill = relative(f32::from(size - 12) / 8.);
        let bounds = std::rc::Rc::new(std::cell::Cell::new(None));
        let measured = bounds.clone();
        div()
            .on_children_prepainted(move |tracks, _, _| measured.set(tracks.first().copied()))
            .id("font-size")
            .aria_label(format!("基础字号 {size} px"))
            .cursor(CursorStyle::ResizeLeftRight)
            .w(px(156.))
            .h(px(32.))
            .flex()
            .items_center()
            .mx_2()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(p.border)
                    .child(div().w(fill).h_full().rounded_full().bg(p.accent))
                    .child(
                        div()
                            .absolute()
                            .left(fill)
                            .ml(px(-8.))
                            .top(px(-6.))
                            .size(px(16.))
                            .rounded_full()
                            .bg(p.accent)
                            .border_2()
                            .border_color(p.surface)
                            .shadow_sm(),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(track) = bounds.get() {
                        this.sliding = Some(track);
                        this.slide(track, event.position.x, cx);
                    }
                }),
            )
    }

    pub(super) fn appearance(
        &self,
        p: crate::theme::Palette,
        system: WindowAppearance,
        cx: &mut Context<Self>,
    ) -> Div {
        use glosel_core::config::Theme;
        let a = &self.draft.appearance;
        let themes =
            [Theme::System, Theme::Light, Theme::Dark]
                .into_iter()
                .enumerate()
                .map(|(i, mode)| {
                    let sample = crate::theme::Palette::new(mode, system);
                    let selected = a.theme == mode;
                    let label = super::theme_name(mode);
                    ui::action(p, ("theme", i), label)
                        .focusable()
                        .tab_stop(true)
                        .flex_col()
                        .py_2()
                        .aria_toggled(selected.into())
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if selected { p.accent } else { p.divider })
                        .when(selected, |b| b.bg(p.tint).text_color(p.accent))
                        .hover(move |b| b.border_color(p.accent))
                        .focus_visible(move |b| b.bg(p.highlight))
                        .child(
                            div()
                                .w(px(90.))
                                .h(px(36.))
                                .rounded(px(4.))
                                .overflow_hidden()
                                .border_1()
                                .border_color(sample.border)
                                .bg(sample.surface)
                                .child(div().bg(sample.toolbar).p_1().child(
                                    div().w(px(20.)).h(px(4.)).bg(sample.accent).rounded_full(),
                                ))
                                .child(
                                    div()
                                        .mx_2()
                                        .my_1()
                                        .w(px(44.))
                                        .h(px(4.))
                                        .bg(sample.text)
                                        .rounded_full(),
                                )
                                .child(
                                    div()
                                        .mx_2()
                                        .w(px(66.))
                                        .h(px(3.))
                                        .bg(sample.muted)
                                        .rounded_full(),
                                ),
                        )
                        .child(
                            row()
                                .gap_1()
                                .when(selected, |r| r.child(ui::symbol("\u{e73e}")))
                                .child(label),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(cx, |this, cx| {
                                this.draft.appearance.theme = mode;
                                crate::theme::preview(cx, this.window, &this.draft.appearance);
                            })
                        }))
                });
        let mut sizes = [("smaller", "减小", -1i8), ("larger", "增大", 1)]
            .into_iter()
            .map(|(id, label, delta)| {
                button(p, id, label, false).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |this, cx| {
                        let a = &mut this.draft.appearance;
                        a.font_size = a.font_size.saturating_add_signed(delta).clamp(12, 20);
                        this.size_input = Self::size_input(a.font_size, cx);
                        crate::theme::preview(cx, this.window, a);
                    })
                }))
            });
        section(p)
            .child(row().justify_between().child(title(p, "主题与字体")).child(
                button(p, "reset-appearance", "恢复默认", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit(cx, |this, cx| {
                            this.draft.appearance = Default::default();
                            this.font = Self::font_input(&this.draft, cx);
                            this.size_input = Self::size_input(this.draft.appearance.font_size, cx);
                            crate::theme::preview(cx, this.window, &this.draft.appearance);
                        })
                    },
                )),
            ))
            .child(
                card(p)
                    .child(setting_row(p, "主题", "", row().children(themes)).py_2())
                    .child(
                        setting_row(
                            p,
                            "字体",
                            "",
                            div()
                                .flex()
                                .gap_2()
                                .items_center()
                                .w(relative(0.64))
                                .child(self.font.clone())
                                .child(button(p, "fonts", "选择字体", false).on_click(
                                    cx.listener(|this, _, w, cx| this.show_fonts(w, cx)),
                                )),
                        )
                        .py_2()
                        .border_t_1()
                        .border_color(p.divider),
                    )
                    .child(
                        setting_row(
                            p,
                            "基础字号 (px)",
                            "",
                            row()
                                .child(div().flex().w(px(59.)).child(self.size_input.clone()))
                                .children(sizes.by_ref().take(1))
                                .child(self.slider(p, cx))
                                .children(sizes),
                        )
                        .py_2()
                        .border_t_1()
                        .border_color(p.divider),
                    )
                    .when(self.size_value(cx).is_none(), |b| {
                        b.child(
                            div()
                                .text_color(p.danger)
                                .px_4()
                                .pb_2()
                                .child("请输入 12 至 20 之间的整数字号"),
                        )
                    }),
            )
            .child(self.popup_preview(p, cx))
    }

    pub(super) fn edit(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        if !self.busy && self.preview.is_none() {
            change(self, cx);
            self.message = None;
            cx.notify();
        }
    }

    pub(super) fn speech(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let d = &self.draft;
        section(p).child(title(p, "语音来源"))
            .child(setting(p, "词典录音", "联网模式下，点击弹窗的单词口音才向 dictionaryapi.dev 查询并从 Wikimedia Commons 获取录音。受限选区和生词本仅用本机。",
                ui::switch(p, "free-dictionary", "词典录音", d.speech.free_dictionary)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, |this, _| this.draft.speech.free_dictionary = !this.draft.speech.free_dictionary)))))
            .child(setting(p, "Piper 本地朗读", "仅朗读英语原文，需设置 GLOSEL_PIPER_DIR。录音或模型不可用时回退到 Windows 语音。",
                ui::switch(p, "piper", "Piper 本地朗读", d.speech.piper)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, |this, _| this.draft.speech.piper = !this.draft.speech.piper)))))
            .child("录音或模型不可用时使用 Windows 系统语音。")
    }
}
#[cfg(test)]
mod tests {
    use super::font_at;
    #[test]
    fn slider_snaps_to_whole_pixels_and_clamps() {
        assert_eq!(
            [-1., 0., 0.49, 0.57, 1., 2.].map(font_at),
            [12, 12, 16, 17, 20, 20]
        );
    }
}
