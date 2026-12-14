//! 显式查询的文本预处理。图标过滤、选区复核和普通翻译仍使用原文。
use std::borrow::Cow;

mod classify;
pub use classify::TextClass;

/// 借用完整选区。无须修复断行时，普通单词和段落都不复制。
pub struct PreparedText<'a> {
    original: &'a str,
    literal: Cow<'a, str>,
}

impl<'a> PreparedText<'a> {
    /// 空选区或纯空白没有查询文本。此处不判断语言、词数或取词权限。
    pub fn new(original: &'a str) -> Option<Self> {
        let text = original.trim();
        if text.is_empty() {
            return None;
        }
        Some(Self {
            original,
            literal: repair_breaks(text, true),
        })
    }

    /// 未修改的选区，包括前后空白和换行编码。
    pub fn original(&self) -> &'a str {
        self.original
    }

    /// 保留原拼写供词典优先精确匹配，避免拆错专名或真实的复合词。
    pub fn literal(&self) -> &str {
        unwrap_word(&self.literal)
    }

    /// 用于查词和后续分类的候选文本。只有整段为标识符时才拆分命名。
    pub fn query(&self) -> Cow<'_, str> {
        let literal = self.literal();
        // 显式连字符可能属于词本身。只在断行处尝试无连字符的拼写。
        if matches!(self.literal, Cow::Owned(_)) && literal.contains('-') {
            let joined = repair_breaks(self.original.trim(), false);
            let word = unwrap_word(&joined);
            if word != literal {
                return Cow::Owned(split_identifier(word).unwrap_or_else(|| word.to_owned()));
            }
        }
        split_identifier(literal).map_or(Cow::Borrowed(literal), Cow::Owned)
    }
}

// 只清理单个英文词外侧的符号。整句、其他语言和纯标点保留给后续分流。
fn unwrap_word(text: &str) -> &str {
    fn trim_wrappers(s: &str) -> &str {
        s.trim_start_matches(|c: char| {
            c.is_whitespace() || "\"“([{<「『【（,!?;:，！？；：。…".contains(c)
        })
        .trim_end_matches(|c: char| {
            c.is_whitespace() || "\"”)]}>」』】）,!?;:，！？；：。…".contains(c)
        })
    }
    // 单引号也可能是缩合或所有格的撇号，只有配对时才移除。
    let outer = trim_wrappers(text);
    let quoted = outer
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .or_else(|| outer.strip_prefix('‘')?.strip_suffix('’'));
    let word = quoted.map_or(outer, trim_wrappers).trim_start_matches('.');
    let stem = word.trim_end_matches('.');
    if !stem.starts_with(|c: char| c.is_ascii_alphabetic())
        || !stem.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-'’._".contains(c))
    {
        return text;
    }
    // 保留 U.S.、e.g. 等缩写的最后一个点，剥掉额外的句末点。
    if stem.len() < word.len()
        && stem.contains('.')
        && stem
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphabetic()))
    {
        &word[..stem.len() + 1]
    } else {
        stem
    }
}

fn split_identifier(text: &str) -> Option<String> {
    if !text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !text.starts_with(|c: char| c.is_ascii_alphabetic())
        || text.ends_with('_')
    {
        return None;
    }
    // 已确认是 ASCII。小写到大写、连续大写到首字母大写单词均可分词。
    let bytes = text.as_bytes();
    let mut output = String::new();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let underscore = b == b'_';
        let capital = b.is_ascii_uppercase()
            && i > start
            && (bytes[i - 1].is_ascii_lowercase()
                || bytes[i - 1].is_ascii_digit()
                || bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase));
        if underscore || capital {
            if start < i {
                output.push_str(&text[start..i]);
                output.push(' ');
            }
            start = i + usize::from(underscore);
        }
    }
    if start == 0 {
        return None;
    }
    output.push_str(&text[start..]);
    Some(output)
}

// 只合并英文行内的续行。空行、缩进、句末、非英语边界均保留原始分隔符。
fn repair_breaks(text: &str, keep_hyphens: bool) -> Cow<'_, str> {
    const SOFT: char = '\u{ad}';
    let mut output = String::new();
    let mut start = 0;
    for (at, separator) in text.match_indices(['\r', '\n', '\u{2028}', SOFT]) {
        let mut end = at + separator.len();
        if separator == "\r" && text[end..].starts_with('\n') {
            end += 1;
        }
        let left = &text[..at];
        let right = &text[end..];
        let soft = separator.starts_with(SOFT) || left.ends_with(SOFT);
        let hard = left.ends_with('-') && !separator.starts_with(SOFT);
        let prefix = left.strip_suffix([SOFT, '-']).unwrap_or(left);
        if !prefix.ends_with(|c: char| c.is_ascii_alphabetic())
            || !right.starts_with(|c: char| c.is_ascii_lowercase())
        {
            continue;
        }
        // state-of- 换行 the-art 等已有其他连字符的复合词，保留连接处的连字符。
        let remove_dash = hard
            && !keep_hyphens
            && !prefix
                .split_whitespace()
                .next_back()
                .is_some_and(|s| s.contains('-'))
            && !right
                .split_whitespace()
                .next()
                .is_some_and(|s| s.contains('-'));
        let cut = if left.ends_with(SOFT) || remove_dash {
            prefix.len()
        } else {
            at
        };
        output.push_str(&text[start..cut]);
        if !soft && !hard {
            output.push(' ');
        }
        start = end;
    }
    if start == 0 {
        return Cow::Borrowed(text);
    }
    output.push_str(&text[start..]);
    Cow::Owned(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(input: &str, expected: &str) {
        let prepared = PreparedText::new(input).unwrap();
        assert_eq!(prepared.query(), expected, "{input:?}");
        assert_eq!(prepared.original(), input);
    }

    #[test]
    fn blank_selections_have_no_query() {
        for input in ["", "\n\r\t", " \u{a0}　"] {
            assert!(PreparedText::new(input).is_none());
        }
        for input in ["!", "👩‍💻", "　中文。 ", " “running” "] {
            let text = PreparedText::new(input).unwrap();
            assert!(matches!(text.query(), Cow::Borrowed(_)));
            assert_eq!(text.original(), input);
        }
    }

    #[test]
    fn only_word_wrappers_are_removed() {
        for (input, expected) in [
            ("　“running”\t", "running"),
            ("【（ Running！）】", "Running"),
            ("'don't'", "don't"),
            ("「don’t」", "don’t"),
            ("‘running!’", "running"),
            ("’tis", "’tis"),
            ("readers'", "readers'"),
            ("...state-of-the-art...", "state-of-the-art"),
            ("(U.S.)", "U.S."),
            ("e.g.,", "e.g."),
            ("Ph.D.", "Ph.D."),
            ("It works.", "It works."),
            ("“Read this!”", "“Read this!”"),
            ("これはペンです。", "これはペンです。"),
            ("…", "…"),
        ] {
            check(input, expected);
        }
    }

    #[test]
    fn split_standalone_identifiers_without_losing_acronyms() {
        for (input, expected) in [
            ("getUserName", "get User Name"),
            ("user_name", "user name"),
            ("“getHTTPResponse__code”", "get HTTP Response code"),
            ("XMLHttpRequest", "XML Http Request"),
            ("HTTP2Server", "HTTP2 Server"),
            ("URL", "URL"),
            ("read getUserName now", "read getUserName now"),
            ("getUserName()", "getUserName()"),
            (
                "https://example.org/user_name",
                "https://example.org/user_name",
            ),
            ("testUser@host.org", "testUser@host.org"),
            ("变量_名", "变量_名"),
            ("a_b📖", "a_b📖"),
            ("___", "___"),
        ] {
            check(input, expected);
        }
        assert_eq!(
            PreparedText::new("getUserName").unwrap().literal(),
            "getUserName"
        );
    }

    #[test]
    fn repair_soft_wraps_and_keep_the_hyphenated_spelling_available() {
        for newline in ["\n", "\r", "\r\n", "\u{2028}"] {
            check(&format!("take into{newline}account"), "take into account");
            check(&format!("“run\u{ad}{newline}ning”"), "running");
            let input = format!("trans-{newline}lation");
            let text = PreparedText::new(&input).unwrap();
            assert_eq!(text.literal(), "trans-lation");
            assert_eq!(text.query(), "translation");
            assert_eq!(text.original(), input);
        }
        check("con\u{ad}tin\u{ad}ue", "continue");
        check("state-of-\nthe-art", "state-of-the-art");
        check(
            "A long\nline with trans-\nlation.",
            "A long line with translation.",
        );
    }

    #[test]
    fn preserve_paragraphs_indentation_and_utf8_boundaries() {
        for input in [
            "first\r\n\r\nsecond",
            "first\n \nsecond",
            "first\n  second",
            "first\nSecond",
            "One.\ntwo.",
            "trans-\n\nlation",
            "中文📖\n日本語。\r\ne\u{301}\nnext",
            "日本語\u{ad}です",
            "a\u{2029}b",
        ] {
            check(input, input);
        }
        let paragraph = "中文📖\r\nread this\nline.\n\n".repeat(10_000);
        check(
            &paragraph,
            paragraph.replace("this\nline", "this line").trim_end(),
        );
    }
}
