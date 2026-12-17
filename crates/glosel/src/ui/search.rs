//! 生词本只在显示层标记检索结果。索引始终指向未修改的 UTF-8 原文。
use crate::theme::Palette;
use gpui::{HighlightStyle, StyledText};
use std::ops::Range;

pub(crate) fn literal(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    text.to_ascii_lowercase()
        .match_indices(&query.to_ascii_lowercase())
        .map(|(start, value)| start..start + value.len())
        .collect()
}

// 原文检索折叠连续空白，详情展示和复制仍保留原空白。
pub(crate) fn original(text: &str, query: &str) -> Vec<Range<usize>> {
    if !query.contains(char::is_whitespace) {
        return literal(text, query);
    }
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut normalized = String::new();
    let mut offsets = Vec::new();
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() && normalized.ends_with(' ') {
            continue;
        }
        let start = normalized.len();
        normalized.push(if ch.is_whitespace() { ' ' } else { ch });
        offsets.extend((start..normalized.len()).map(|j| i + j - start));
    }
    offsets.push(text.len());
    literal(&normalized, &query)
        .into_iter()
        .map(|r| offsets[r.start]..offsets[r.end])
        .collect()
}

pub(crate) fn hit(p: Palette) -> HighlightStyle {
    HighlightStyle {
        background_color: Some(p.highlight.into()),
        color: Some(p.accent.into()),
        ..Default::default()
    }
}

pub(crate) fn marked(text: &str, ranges: Vec<Range<usize>>, p: Palette) -> StyledText {
    StyledText::new(text.to_owned())
        .with_highlights(ranges.into_iter().map(|range| (range, hit(p))))
}

#[cfg(test)]
mod tests {
    use super::{literal, original};

    #[test]
    fn matches_keep_original_bytes_and_literal_punctuation() {
        let text = "双语📚 Take\u{2003}  INTO account  双语";
        let hits = original(text, "take\tinto");
        assert_eq!(&text[hits[0].clone()], "Take\u{2003}  INTO");
        assert_eq!(literal(text, "双语").len(), 2);
        assert!(literal(text, "take into").is_empty());
        assert_eq!(literal("100%_a%_A", "%_a"), [3..6, 6..9]);
        assert!(literal(text, "").is_empty());
    }
}
