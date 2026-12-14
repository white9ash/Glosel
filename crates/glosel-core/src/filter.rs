//! 只用于自动图标的整段判定。原始选区仍用于点击复核。
use regex::Regex;
use std::sync::LazyLock;

// 只接受汉字以外的字母。单独的组合标记、圈号、罗马数字、emoji 等不视为外文。
static LETTER: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(r"[\p{L}--\p{Han}]"));

// 只匹配整个选区，保留含有链接的句子。域名、邮箱和 URL 不跨空白。
static ADDRESS: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)\A(?:
        [a-z][a-z0-9+.-]*://\S+
        | (?:mailto:)?[^\s@]+@(?:[\p{L}\d-]+\.)+[\p{L}\d-]+
        | (?:[\p{L}\d-]+\.)+[a-z]{2,63}(?::[0-9]+)?(?:[/?\#]\S*)?
    )\z",
    )
});

fn path(text: &str) -> bool {
    if text.contains(['\r', '\n']) {
        return false;
    }
    let bytes = text.as_bytes();
    if matches!(bytes, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
        || text.starts_with('\\')
        || text.starts_with('/') && !text.starts_with("/*") && !text.starts_with("// ")
        || ["./", "../", "~/", ".\\", "..\\", "~\\"]
            .iter()
            .any(|p| text.starts_with(p))
    {
        return true;
    }
    // 让 a/b、and/or 和含运算符的表达式通过。只排除特征明确的相对路径。
    if text.contains(char::is_whitespace) || text.contains(['(', ')', '=', ';']) {
        return false;
    }
    let mut parts = text.split(['/', '\\']);
    let Some(first) = parts.next() else {
        return false;
    };
    let Some(next) = parts.next() else {
        return false;
    };
    !first.is_empty()
        && (next.is_empty() || next.contains('.') || text.contains('\\') || parts.next().is_some())
}

/// 判断选区能否成为图标候选。只借用文本，不截断、不改变大小写，不影响快捷键。
pub fn icon_allowed(original: &str) -> bool {
    let text = original.trim();
    let token = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    !token.is_empty()
        && !path(token)
        && ADDRESS.as_ref().is_ok_and(|re| !re.is_match(token))
        && LETTER.as_ref().is_ok_and(|re| re.is_match(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_selection_only() {
        for text in [
            "",
            "  \r\n\t",
            "中文。",
            "你好，世界！123",
            "𠀋國語",
            "漢字",
            "123.45%",
            "１２３",
            "Ⅳ",
            "📖 👩‍💻 💯",
            "!@#$%^&*()",
            "——……",
            "©™",
            "\u{301}",
            " https://example.com/a?q=rust#part ",
            "ftp://host/file",
            "WWW.example.org",
            "example.org/docs",
            "first.last+test@example.org",
            "用户@示例.中国",
            r"C:\Program Files\Glosel\a.txt",
            r#""D:\A B\folder""#,
            r"\\server\docs\file",
            "/usr/local/share",
            "src/main.rs",
            "docs/",
            "../foo",
            r".\A",
            "release.zip",
        ] {
            assert!(!icon_allowed(text), "{text:?}");
        }
        for text in [
            "A",
            "x",
            "résumé",
            "Ελληνικά",
            "こんにちは",
            "読む",
            "한글",
            "Привет",
            "中文 Rust！",
            "foo_bar()",
            "let y = x / 2;",
            "// Read this comment",
            "/* comment */",
            "a/b",
            "foo.bar()",
            "std::string",
            "UTF-8",
            "Read https://example.org",
            "See file.txt for details",
            "contact a@b.com today",
            "Hello，世界 📚",
            "https://site.test\nline two",
            "🙂e\u{301}",
        ] {
            assert!(icon_allowed(text), "{text:?}");
        }
    }

    #[test]
    fn long_utf8_text_is_not_truncated() {
        let mut sample = "你好📖\n".repeat(20_000);
        assert!(!icon_allowed(&sample));
        sample.push('あ');
        assert!(icon_allowed(&sample));
        assert!(sample.ends_with("📖\nあ"));
    }
}
