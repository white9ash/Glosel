//! 只为显式查询选择路径。词典命中前，单词与短语均为候选。
use super::PreparedText;
use std::borrow::Cow;

const MAX_WORDS: usize = 5;

/// 分类结果携带预处理后的查词键，普通翻译仍使用原选区。
#[derive(PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum TextClass<'a> {
    /// 英语单词候选，允许词内连字符、撇号和带点缩写。
    Word(Cow<'a, str>),
    /// 二至五词的英语短语候选，词间统一为一个空格。
    Phrase(Cow<'a, str>),
    /// 句子、段落或不符合英语词条形式的文本。
    Translation,
}

impl PreparedText<'_> {
    /// 在修复断行和拆分标识符后计词，不读取词库或调用语言识别服务。
    pub fn classify(&self) -> TextClass<'_> {
        let mut query = self.query();
        // 剩余换行是预处理特意保留的边界，不能再由 split_whitespace 抹去。
        if query.contains([
            '\r', '\n', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
        ]) {
            return TextClass::Translation;
        }
        let mut words = [""; MAX_WORDS];
        let mut count = 0;
        for word in query.split_whitespace() {
            if count == MAX_WORDS || !english_word(word) {
                return TextClass::Translation;
            }
            words[count] = word;
            count += 1;
        }
        if count == 1 {
            return TextClass::Word(query);
        }
        // 拆分标识符产生的空格不代表自然语言语序，例如 userIsActive。
        if count == 0
            || (self.literal().contains(char::is_whitespace) && sentence_start(words[0], words[1]))
        {
            return TextClass::Translation;
        }
        if query.contains("  ") || query.contains(|c: char| c != ' ' && c.is_whitespace()) {
            query = Cow::Owned(words[..count].join(" "));
        }
        TextClass::Phrase(query)
    }
}

fn english_word(word: &str) -> bool {
    if word.contains('.') {
        // U.S.、e.g.、Ph.D. 可作词条。普通句末句点、域名和省略号不匹配。
        let stem = word.strip_suffix('.').unwrap_or(word);
        return stem.contains('.')
            && stem.split('.').any(|part| part.len() == 1)
            && stem.split('.').all(|part| {
                (part.len() == 1 || (part.len() == 2 && word.ends_with('.')))
                    && part.bytes().all(|c| c.is_ascii_alphabetic())
            });
    }
    word.split(['-', '\'', '’'])
        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphabetic()))
}

// 未带句末标点时，仅据常见主语或助动词倒装排除明显短句。其余交由词典确认。
fn sentence_start(first: &str, second: &str) -> bool {
    let subject = |word: &str| {
        let base = word.split_once(['\'', '’']).map_or(word, |(base, _)| base);
        ["I", "you", "he", "she", "it", "we", "they"]
            .iter()
            .any(|pronoun| base.eq_ignore_ascii_case(pronoun))
    };
    subject(first)
        || ["am", "is", "are", "was", "were"]
            .iter()
            .any(|verb| second.eq_ignore_ascii_case(verb))
        || (subject(second)
            && [
                "am", "is", "are", "was", "were", "do", "does", "did", "can", "will", "would",
                "could", "should", "have", "has", "had",
            ]
            .iter()
            .any(|verb| first.eq_ignore_ascii_case(verb)))
}

#[cfg(test)]
mod tests {
    use super::{PreparedText, TextClass::*};

    #[test]
    fn single_words_keep_internal_punctuation_and_abbreviations() {
        for (input, key) in [
            ("“running”", "running"),
            ("state-of-the-art", "state-of-the-art"),
            ("don't", "don't"),
            ("don’t", "don’t"),
            ("U.S.", "U.S."),
            ("(Ph.D.)", "Ph.D."),
            ("e.g.", "e.g."),
            ("A", "A"),
            ("trans-\r\nlation", "translation"),
        ] {
            let text = PreparedText::new(input).unwrap();
            assert_eq!(text.classify(), Word(key.into()), "{input:?}");
        }
    }

    #[test]
    fn phrase_limit_applies_after_preprocessing() {
        for (input, key) in [
            ("user_name", "user name"),
            ("getUserName", "get User Name"),
            ("userIsActive", "user Is Active"),
            ("is_it_ready", "is it ready"),
            ("take\tinto  account", "take into account"),
            ("take into\r\naccount", "take into account"),
            ("U.S. Army", "U.S. Army"),
            ("state-of-the-art design", "state-of-the-art design"),
            ("in the middle of nowhere", "in the middle of nowhere"),
            ("inTheMiddleOfNowhere", "in The Middle Of Nowhere"),
            ("in_the_middle_of_nowhere", "in the middle of nowhere"),
        ] {
            let text = PreparedText::new(input).unwrap();
            assert_eq!(text.classify(), Phrase(key.into()), "{input:?}");
            assert_eq!(text.original(), input);
        }
    }

    #[test]
    fn sentences_paragraphs_and_non_candidates_take_the_translation_path() {
        for input in [
            "right in the middle of nowhere",
            "rightInTheMiddleOfNowhere",
            "right_in_the_middle_of_nowhere",
            "It works.",
            "It works",
            "I'm ready",
            "Are you ready",
            "This is fine",
            "Go now!",
            "Take a seat.",
            "Why not?",
            "Read, please",
            "two\n\nparagraphs",
            "first\r\nSecond",
            "two\u{2029}paragraphs",
            "これはペンです。",
            "中文",
            "English 中文",
            "привет",
            "naïve",
            "123",
            "a_b_2",
            "two--words",
            "a/b",
            "example.org",
            "test@host.org",
            "getUserName()",
            "🦀",
            "…",
        ] {
            let text = PreparedText::new(input).unwrap();
            assert_eq!(text.classify(), Translation, "{input:?}");
        }
    }
}
