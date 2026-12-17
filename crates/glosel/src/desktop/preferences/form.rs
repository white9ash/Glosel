//! 只有草稿可编辑。切换到更严格的取词方式时清掉不再适用的授权。
use super::{Field, Preferences, button, row, section, setting, subtitle, title};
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
                                .h(px(48.))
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
                                        .m_2()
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
                        crate::theme::preview(cx, this.window, a);
                    })
                }))
            });
        section(p)
            .child(title(p, "主题与字体"))
            .child(setting(
                p,
                "主题",
                "切换后可在本窗口查看效果。",
                row().children(themes),
            ))
            .child(setting(
                p,
                "字体名称",
                "留空或缺少字体时使用系统字体。输入完成后在此窗口预览。",
                div().flex().w(relative(0.46)).child(self.font.clone()),
            ))
            .child(setting(
                p,
                "基础字号",
                "可在 12 至 20 px 之间调整。",
                row()
                    .child(
                        div()
                            .w(px(54.))
                            .text_color(p.accent)
                            .child(format!("{} px", a.font_size)),
                    )
                    .children(sizes.by_ref().take(1))
                    .child(self.slider(p, cx))
                    .children(sizes),
            ))
            .child(subtitle(p, "词条预览"))
            .child(
                div()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.divider)
                    .rounded(px(8.))
                    .p_4()
                    .child(ui::entry_title(p, true, "bilingual"))
                    .child(
                        row()
                            .mt_2()
                            .text_base()
                            .line_height(rems(1.5625))
                            .child(div().italic().child("adj."))
                            .child(div().text_color(p.text).child("双语的，使用两种语言的")),
                    ),
            )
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
