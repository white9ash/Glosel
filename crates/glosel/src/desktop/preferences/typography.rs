//! 本机字体选择器与弹窗预览。样例不创建查询任务，也不接入生词本或发音队列。
use super::*;
use crate::{
    popup::{Popup, Source},
    theme::Palette,
};
use glosel_core::{
    Update,
    dictionary::{DictionaryEntry, DictionarySource, Sense},
};

pub(super) struct Fonts {
    pub(super) query: Entity<Field>,
    names: Vec<String>,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sample {
    Word,
    Phrase,
    Paragraph,
}

impl Sample {
    pub(super) fn popup(self) -> Popup {
        let mut popup = Popup::default();
        if self == Self::Paragraph {
            popup.reset(None, Source::OpenAi(1));
            popup.apply(Update::Reset);
            popup.apply(Update::Chunk("清晨，第一班渡轮缓缓驶离码头。河对岸的城市还笼罩在雾里，只有钟楼顶端被阳光照亮。\n\n靠窗的旅客摊开一本地图，用铅笔沿着河岸画出今天的路线。他打算在旧书店停留片刻，再穿过市场，赶在午前抵达山上的天文台。\n\n渡轮靠岸时，雾已经散了。远处传来街头乐手的琴声，地图上没有标注的小路，也变得值得一试。".into()));
        } else {
            let word = self == Self::Word;
            let head = if word { "bilingual" } else { "keep an eye on" };
            let mut entry = DictionaryEntry {
                original: head.into(),
                headword: head.into(),
                lemmatized: false,
                source: DictionarySource::Ecdict,
                phonetics: Default::default(),
                part_of_speech: None,
                senses: vec![],
            };
            let mut add = |tag: Option<&str>, meaning: &str| {
                entry.senses.push(Sense {
                    part_of_speech: tag.map(str::to_owned),
                    meaning: meaning.into(),
                })
            };
            if word {
                entry.phonetics.british = Some("baɪˈlɪŋɡwəl".into());
                entry.phonetics.american = Some("baɪˈlɪŋɡwəl".into());
                add(Some("adj."), "双语的，用两种语言写成的");
                add(Some("n."), "能使用两种语言的人");
            } else {
                add(None, "留意，照看，密切关注");
            }
            popup.apply(Update::Dictionary(Box::new(entry)));
        }
        popup.apply(Update::End(Ok(())));
        popup
    }
}

fn parse_size(text: &str) -> Option<u8> {
    text.parse::<u8>()
        .ok()
        .filter(|size| (12..=20).contains(size))
}

impl Preferences {
    pub(super) fn size_input(size: u8, cx: &mut Context<Self>) -> Entity<Field> {
        let field = Self::input(size.to_string(), "字号", cx);
        cx.observe(&field, |this, field, cx| {
            if this.size_input == field
                && !this.busy
                && this.preview.is_none()
                && let Some(size) = field.read(cx).value().and_then(parse_size)
                && size != this.draft.appearance.font_size
            {
                this.draft.appearance.font_size = size;
                crate::theme::preview(cx, this.window, &this.draft.appearance);
                cx.notify();
            }
        })
        .detach();
        field
    }

    pub(super) fn size_value(&self, cx: &App) -> Option<u8> {
        self.size_input.read(cx).value().and_then(parse_size)
    }

    pub(super) fn show_fonts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let query = Self::input(String::new(), "搜索已安装的字体", cx);
        let focus = query.read(cx).focus.clone();
        let mut names = cx.text_system().all_font_names();
        names.retain(|name| !name.starts_with('@') && !name.trim().is_empty());
        names.sort_by_cached_key(|name| name.to_lowercase());
        names.dedup();
        self.fonts = Some(Fonts {
            query,
            names,
            scroll: ScrollHandle::new(),
        });
        self.message = None;
        w.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_fonts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.fonts = None;
        w.focus(&self.recorder, cx);
        cx.notify();
    }

    fn choose_font(&mut self, name: String, w: &mut Window, cx: &mut Context<Self>) {
        self.draft.appearance.font_family = name;
        self.font = Self::font_input(&self.draft, cx);
        crate::theme::preview(cx, self.window, &self.draft.appearance);
        self.close_fonts(w, cx);
    }

    pub(super) fn font_dialog(
        &self,
        fonts: &Fonts,
        p: Palette,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let query = fonts
            .query
            .read(cx)
            .value()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let mut body = section(p);
        let mut list = div().flex().flex_col().gap_1();
        let mut count = 0;
        for (i, name) in fonts
            .names
            .iter()
            .enumerate()
            .filter(|(_, n)| n.to_lowercase().contains(&query))
        {
            let selected = name == &self.draft.appearance.font_family;
            count += 1;
            let value = name.clone();
            list = list.child(
                ui::action(p, ("family", i), "选择字体")
                    .aria_label(name.clone())
                    .aria_toggled(selected.into())
                    .min_h(px(36.))
                    .text_sm()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |b| b.bg(p.highlight))
                    .hover(move |b| b.bg(p.hover))
                    .when(selected, |b| b.bg(p.tint).text_color(p.accent))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .when(selected, |b| b.child("当前字体"))
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.choose_font(value.clone(), w, cx)),
                    ),
            );
        }
        body = body
            .child(if count == 0 {
                "未找到匹配的字体".to_owned()
            } else {
                format!("本机字体 · {count}")
            })
            .child(list);
        self.dialog(
            "选择字体",
            body,
            row()
                .justify_between()
                .child(
                    button(p, "system-font", "使用系统字体", false).on_click(
                        cx.listener(|this, _, w, cx| this.choose_font(String::new(), w, cx)),
                    ),
                )
                .child(
                    button(p, "cancel-fonts", "取消", false)
                        .on_click(cx.listener(|this, _, w, cx| this.close_fonts(w, cx))),
                ),
            &fonts.scroll,
            w,
            cx,
        )
    }

    pub(super) fn popup_preview(&self, p: Palette, cx: &Context<Self>) -> Div {
        let scenes = [
            (Sample::Word, "单词"),
            (Sample::Phrase, "短语"),
            (Sample::Paragraph, "长文本"),
        ];
        section(p)
            .child(
                row()
                    .justify_between()
                    .child(title(p, "翻译弹窗预览"))
                    .child(row().children(scenes.into_iter().enumerate().map(
                        |(i, (sample, label))| {
                            button(p, ("sample", i), label, self.sample == sample).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.sample = sample;
                                    this.popup = cx.new(|_| sample.popup());
                                    cx.notify();
                                }),
                            )
                        },
                    ))),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .py_2()
                    .bg(p.pressed)
                    .rounded_md()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(480.))
                            .h(rems(match self.sample {
                                Sample::Phrase => 10.,
                                Sample::Word => 12.75,
                                Sample::Paragraph => 13.,
                            }))
                            .child(self.popup.clone()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Sample, parse_size};
    #[test]
    fn real_popup_samples_are_offline_and_ready() {
        for sample in [Sample::Word, Sample::Phrase, Sample::Paragraph] {
            let popup = sample.popup();
            assert!(popup.id.is_none());
            assert!(popup.has_result_body());
        }
        for bad in ["", "11", "21", "16px"] {
            assert_eq!(parse_size(bad), None);
        }
        assert_eq!(parse_size("20"), Some(20));
    }
}
