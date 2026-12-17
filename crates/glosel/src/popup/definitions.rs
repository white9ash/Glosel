//! 词性和释义可分别换行。布局使用局部索引，选字和复制始终使用原正文的 UTF-8 字节索引。
use super::{Palette, Popup};
use gpui::{prelude::*, *};
use std::{ops::Range, rc::Rc};

struct Row {
    tag: Option<(usize, TextLayout)>,
    meaning: (usize, TextLayout),
}

// 每个已标注的词性都在义项开头。保留其间的换行和未标注义项，不分析正文中的标点。
pub(super) fn rows(len: usize, tags: &[Range<usize>]) -> Vec<(Option<Range<usize>>, Range<usize>)> {
    let mut rows = Vec::with_capacity(tags.len() + 1);
    let mut start = 0;
    let mut previous = None;
    for tag in tags {
        if tag.start > 0 {
            rows.push((previous, start..tag.start - 1));
        }
        previous = Some(tag.clone());
        start = tag.end + 1;
    }
    rows.push((previous, start..len));
    rows
}

pub(super) struct Definitions(Vec<Row>);

impl Definitions {
    pub(super) fn index(&self, pos: Point<Pixels>) -> usize {
        for row in &self.0 {
            let (start, meaning) = &row.meaning;
            let bounds = meaning.bounds();
            if let Some((offset, tag)) = &row.tag {
                let label = tag.bounds();
                if pos.y < label.top() {
                    return *offset;
                }
                if pos.x < bounds.left() && pos.y < label.bottom() {
                    return offset + tag.index_for_position(pos).unwrap_or_else(|n| n);
                }
                if pos.y >= bounds.bottom() && pos.y < label.bottom() {
                    return start + meaning.len();
                }
            }
            if pos.y < bounds.bottom() {
                return start + meaning.index_for_position(pos).unwrap_or_else(|n| n);
            }
        }
        self.0
            .last()
            .map_or(0, |row| row.meaning.0 + row.meaning.1.len())
    }
}

pub(super) fn local_selection(
    range: &Range<usize>,
    selection: &Range<usize>,
) -> Option<Range<usize>> {
    let start = selection.start.max(range.start);
    let end = selection.end.min(range.end);
    (start < end).then(|| start - range.start..end - range.start)
}

impl Popup {
    pub(super) fn definitions(&self, p: Palette) -> (Div, Rc<Definitions>) {
        let text = self.body();
        let mut layouts = Vec::new();
        let mut body = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .when(self.saved.is_some(), |body| {
                body.gap(px(14.)).line_height(rems(1.625))
            });
        let hits = self
            .saved
            .as_ref()
            .map_or(&[][..], |s| s.matches.as_slice());
        let cell = |range: Range<usize>| {
            // 词性和义项各自从零开始排版。选区优先，交给 GPUI 的范围有序且不重叠。
            let mut highlights = Vec::new();
            let start = hits.partition_point(|hit| hit.end <= range.start);
            for hit in hits[start..].iter().take_while(|hit| hit.start < range.end) {
                if local_selection(hit, &self.selection).is_none()
                    && let Some(local) = local_selection(&range, hit)
                {
                    highlights.push((local, crate::ui::search::hit(p)));
                }
            }
            if let Some(selected) = local_selection(&range, &self.selection) {
                let style = HighlightStyle {
                    background_color: Some(
                        if hits.is_empty() {
                            p.highlight
                        } else {
                            p.accent
                        }
                        .into(),
                    ),
                    color: (!hits.is_empty()).then(|| p.on_accent.into()),
                    ..Default::default()
                };
                let i = highlights.partition_point(|(r, _)| r.start < selected.start);
                highlights.insert(i, (selected, style));
            }
            StyledText::new(text[range].to_owned()).with_highlights(highlights)
        };
        for (tag, meaning) in rows(text.len(), &self.tags) {
            let mut line = div().flex().w_full().flex_none().items_start();
            let mut label = None;
            if !self.tags.is_empty() {
                let mut column = div().flex_none().w(rems(2.875)).pr_2().italic().text_color(
                    if self.saved.is_some() {
                        p.accent
                    } else {
                        p.muted
                    },
                );
                if let Some(range) = tag {
                    let start = range.start;
                    let styled = cell(range);
                    label = Some((start, styled.layout().clone()));
                    column = column.child(styled);
                }
                line = line.child(column);
            }
            let start = meaning.start;
            let styled = cell(meaning);
            layouts.push(Row {
                tag: label,
                meaning: (start, styled.layout().clone()),
            });
            body = body.child(line.child(div().flex_1().min_w_0().child(styled)));
        }
        (body, Rc::new(Definitions(layouts)))
    }
}
