//! 生词本与设置共用的输入框。输入法坐标用 UTF-16，内部选区用 UTF-8 字节。
use crate::ui::icons;
use gpui::{prelude::*, *};
use std::ops::Range;

#[derive(Default)]
struct Search {
    pub(super) text: String,
    pub(super) marked: Option<Range<usize>>,
    selection: Range<usize>,
    layout: Option<TextLayout>,
    offset: Pixels,
}

// 为光标留出两像素，缩短查询或放宽窗口时避免在末尾留下空白。
fn visible_offset(previous: Pixels, cursor: Pixels, end: Pixels, width: Pixels) -> Pixels {
    let available = (width - px(2.)).max(px(0.));
    previous
        .min(cursor)
        .min(end - available)
        .max(cursor - available)
        .max(px(0.))
}

fn byte(text: &str, units: usize) -> usize {
    let mut offset = 0;
    for (index, ch) in text.char_indices() {
        offset += ch.len_utf16();
        if offset > units {
            return index;
        }
    }
    text.len()
}

impl Search {
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        byte(&self.text, r.start)..byte(&self.text, r.end.max(r.start))
    }

    fn units(&self, range: Range<usize>) -> Range<usize> {
        let offset = |end| self.text[..end].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        composing: bool,
        selected: Option<Range<usize>>,
    ) {
        let target = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        let value = zeroize::Zeroizing::new(value.replace(['\r', '\n', '\t'], " "));
        let start = target.start;
        let end = start + value.len();
        self.text.replace_range(target, &value);
        self.marked = (composing && start < end).then_some(start..end);
        self.selection = selected.map_or(end..end, |r| {
            start + byte(&value, r.start)..start + byte(&value, r.end.max(r.start))
        });
    }

    fn navigate(&mut self, key: &str) -> bool {
        let Range { start, end } = self.selection.clone();
        let prev = self.text[..start]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.text[end..]
            .chars()
            .next()
            .map_or(end, |ch| end + ch.len_utf8());
        let cursor = match key {
            "home" => 0,
            "end" => self.text.len(),
            "left" => {
                if start == end {
                    prev
                } else {
                    start
                }
            }
            "right" => {
                if start == end {
                    next
                } else {
                    end
                }
            }
            "backspace" | "delete" => {
                if start == end {
                    self.selection = if key == "backspace" {
                        prev..end
                    } else {
                        start..next
                    };
                }
                self.replace(None, "", false, None);
                return true;
            }
            _ => return false,
        };
        self.selection = cursor..cursor;
        true
    }
}

pub(super) struct Field {
    pub(super) focus: FocusHandle,
    search: Search,
    placeholder: &'static str,
    is_search: bool,
    secret: bool,
}

pub(super) struct Submitted;

impl EventEmitter<Submitted> for Field {}

impl Field {
    pub(super) fn new(value: String, placeholder: &'static str, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            focus: cx.focus_handle().tab_stop(true),
            search: Search {
                text: value,
                ..Default::default()
            },
            placeholder,
            is_search: false,
            secret: false,
        })
    }

    // 凭据输入框只接收用户新输入的内容，从不回填系统密码。
    pub(super) fn password(cx: &mut App) -> Entity<Self> {
        let field = Self::new(String::new(), "留空保留现有密钥", cx);
        field.update(cx, |this, _| this.secret = true);
        field
    }

    pub(super) fn search(cx: &mut App) -> Entity<Self> {
        let input = Self::new(String::new(), "搜索原文或释义", cx);
        input.update(cx, |this, _| this.is_search = true);
        input
    }

    pub(super) fn value(&self) -> Option<&str> {
        self.search.marked.is_none().then_some(&self.search.text)
    }

    fn changed(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = Search::default();
        self.changed(window, cx);
        cx.emit(Submitted);
    }

    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.search.selection = 0..self.search.text.len();
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.marked.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.control {
            match key {
                "a" => self.search.selection = 0..self.search.text.len(),
                "v" => {
                    if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let value = zeroize::Zeroizing::new(value);
                        self.search.replace(None, &value, false, None);
                    }
                }
                _ => return,
            }
        } else {
            match key {
                "enter" if self.is_search => cx.emit(Submitted),
                "escape" if self.is_search => self.clear(window, cx),
                _ => {
                    if !self.search.navigate(key) {
                        return;
                    }
                }
            }
        }
        cx.stop_propagation();
        window.prevent_default();
        self.changed(window, cx);
    }
}
impl Drop for Field {
    fn drop(&mut self) {
        if self.secret {
            use zeroize::Zeroize;
            self.search.text.zeroize();
        }
    }
}

// 掩码与原文保持相同的 UTF-8 字节数，布局、光标和选区仍使用原有的字节索引。
fn displayed(text: &str, secret: bool) -> String {
    if secret {
        "*".repeat(text.len())
    } else {
        text.to_owned()
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, _) = crate::theme::resolve(window, cx);
        let focus = self.focus.clone();
        let entity = cx.entity();
        let field = &mut self.search;
        let empty = field.text.is_empty();
        let content = if empty {
            self.placeholder.to_owned()
        } else {
            displayed(&field.text, self.secret)
        };
        let range = field
            .marked
            .clone()
            .unwrap_or_else(|| field.selection.clone());
        let styled = StyledText::new(content).with_highlights((!range.is_empty()).then_some((
            range,
            HighlightStyle {
                background_color: Some(p.highlight.into()),
                ..Default::default()
            },
        )));
        let layout = styled.layout().clone();
        field.layout = Some(layout.clone());
        let cursor = field.selection.end;
        let offset = if empty { px(0.) } else { field.offset };
        let scroll = (self.is_search || self.secret) && !empty;
        let text = if scroll {
            div()
                .relative()
                .left(-offset)
                .child(styled)
                .into_any_element()
        } else {
            styled.into_any_element()
        };
        div()
            .id(ElementId::View(entity.entity_id()))
            .role(if self.is_search {
                Role::SearchInput
            } else {
                Role::TextInput
            })
            .aria_label(self.placeholder)
            .aria_placeholder(self.placeholder)
            .flex_1()
            .min_w_0()
            .pb(px(2.))
            .rounded(px(4.))
            .bg(p.border)
            .cursor_text()
            .track_focus(&focus)
            .focus(move |s| s.bg(p.accent))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    if let Some(layout) = &this.search.layout
                        && this.search.marked.is_none()
                    {
                        let i = layout
                            .index_for_position(event.position)
                            .unwrap_or_else(|i| i)
                            .min(this.search.text.len());
                        if this.search.text.is_char_boundary(i) {
                            this.search.selection = i..i;
                            window.notify_text_selection_changed(&this.focus);
                            cx.notify();
                        }
                    }
                }),
            )
            .child(
                div()
                    .bg(p.input)
                    .rounded(px(4.))
                    .px_2()
                    .py_1()
                    .text_sm()
                    .line_height(rems(1.375))
                    .min_h(px(28.))
                    .when(self.is_search, |input| {
                        input
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icons::SEARCH.draw(p.muted).size(px(16.)))
                    })
                    .child(
                        div()
                            .when(self.is_search, |field| field.flex_1().min_w_0())
                            .relative()
                            .overflow_hidden()
                            .when(self.is_search || self.secret, |field| {
                                field.whitespace_nowrap()
                            })
                            .text_color(if empty { p.muted } else { p.text })
                            .child(text)
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, window, cx| {
                                        if scroll
                                            && let Some(pos) = layout.position_for_index(cursor)
                                            && let Some(end) =
                                                layout.position_for_index(layout.len())
                                        {
                                            // 移动整个排版元素，鼠标定位和输入法候选框共用偏移后的坐标。
                                            let left = layout.bounds().left();
                                            let next = visible_offset(
                                                offset,
                                                pos.x - left,
                                                end.x - left,
                                                bounds.size.width,
                                            );
                                            if (next - offset).abs() > px(0.25) {
                                                let field = entity.clone();
                                                window.on_next_frame(move |_, cx| {
                                                    field.update(cx, |field, cx| {
                                                        field.search.offset = next;
                                                        cx.notify();
                                                    });
                                                });
                                            }
                                        }
                                        window.handle_input(
                                            &focus,
                                            ElementInputHandler::new(bounds, entity),
                                            cx,
                                        );
                                        if focus.is_focused(window)
                                            && let Some(pos) = layout.position_for_index(cursor)
                                        {
                                            window.paint_quad(fill(
                                                Bounds::new(
                                                    pos,
                                                    size(px(1.5), window.line_height()),
                                                ),
                                                p.accent,
                                            ));
                                        }
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            ),
                    )
                    .when(
                        self.is_search && !empty && field.marked.is_none(),
                        |input| {
                            input.child(
                                icons::CLEAR
                                    .toolbar(p, "clear", "清空搜索")
                                    .size(px(20.))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear(window, cx);
                                        window.focus(&this.focus, cx);
                                    })),
                            )
                        },
                    ),
            )
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.search.bytes(range);
        *adjusted = Some(self.search.units(r.clone()));
        // 不向输入法和辅助技术提供凭据明文。
        if self.secret {
            Some("*".repeat(self.search.text[r].encode_utf16().count()))
        } else {
            Some(self.search.text[r].to_owned())
        }
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.search.units(self.search.selection.clone()),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.search.marked.clone().map(|r| self.search.units(r))
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.marked = None;
        self.changed(window, cx);
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.replace(range, text, false, None);
        self.changed(window, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.replace(range, text, true, selection);
        self.changed(window, cx);
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.search.bytes(r);
        let layout = self.search.layout.as_ref()?;
        let start = layout
            .position_for_index(range.start)
            .unwrap_or(bounds.origin);
        let end = layout.position_for_index(range.end).unwrap_or(start);
        Some(Bounds::new(
            start,
            size((end.x - start.x).max(px(1.)), bounds.size.height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self
            .search
            .layout
            .as_ref()?
            .index_for_position(point)
            .ok()?
            .min(self.search.text.len());
        Some(self.search.text.get(..index)?.encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::{Search, visible_offset};
    use gpui::px;

    #[test]
    fn credential_mask_never_contains_input_and_preserves_layout_offsets() {
        let text = "sample🔑";
        assert_eq!(super::displayed(text, true), "*".repeat(text.len()));
        assert_eq!(super::displayed(text, false), text);
    }

    #[test]
    fn narrow_search_follows_caret_and_resets_when_text_fits() {
        let end = visible_offset(px(0.), px(150.), px(150.), px(100.));
        assert_eq!(end, px(52.));
        assert_eq!(visible_offset(end, px(70.), px(150.), px(100.)), end);
        assert_eq!(visible_offset(end, px(0.), px(150.), px(100.)), px(0.));
        assert_eq!(visible_offset(end, px(50.), px(50.), px(100.)), px(0.));
        assert_eq!(visible_offset(end, px(150.), px(150.), px(200.)), px(0.));
    }

    #[test]
    fn b15_composition_and_editing_respect_utf16_and_utf8_boundaries() {
        let mut field = Search::default();
        field.replace(None, "A📚", false, None);
        field.replace(None, "shuang", true, Some(6..6));
        field.replace(None, "双语", false, None);
        assert_eq!(field.text, "A📚双语");
        assert_eq!(field.units(field.selection.clone()), 5..5);
        assert_eq!(field.bytes(2..3), 1..5);
        field.navigate("left");
        field.navigate("backspace");
        assert_eq!(field.text, "A📚语");
        field.replace(Some(1..3), "中文\n", false, None);
        assert_eq!(field.text, "A中文 语");
    }
}
