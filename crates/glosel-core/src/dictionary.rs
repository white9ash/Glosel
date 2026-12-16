//! 词典确认后的结果与候选分类分开。词条不携带客户端、凭据或显示格式。
use std::fmt;

/// 以实际命中的词头确定弹窗类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    /// 单词或缩写。
    Word,
    /// 多词短语。
    Phrase,
}

/// 词条数据的来源。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictionarySource {
    /// 本机精简词库。
    Ecdict,
    /// 开发用本机回环服务，不代表真实 Collins 数据。
    CollinsLoopback,
}

/// 各音标独立可缺省，不根据通用音标推断口音。
#[derive(Default, PartialEq, Eq)]
pub struct Phonetics {
    /// 没有口音标记的音标。
    pub general: Option<String>,
    /// 英式音标。
    pub british: Option<String>,
    /// 美式音标。
    pub american: Option<String>,
}

/// 仅识别行首独立的词性缩写，保留正文中的句点与领域标签。
pub fn leading_tag(line: &str) -> Option<&str> {
    let (prefix, _) = line.split_once(char::is_whitespace)?;
    matches!(
        prefix,
        "n." | "v."
            | "vt."
            | "vi."
            | "a."
            | "adj."
            | "adv."
            | "prep."
            | "pron."
            | "conj."
            | "int."
            | "num."
            | "art."
    )
    .then_some(prefix)
}

/// 一条义项。保留义项内的标点和领域标签。
#[derive(PartialEq, Eq)]
pub struct Sense {
    /// 可核实的词性标记。
    pub part_of_speech: Option<String>,
    /// 中文释义正文。
    pub meaning: String,
}

/// 已命中的本地或在线词条。
#[derive(PartialEq, Eq)]
pub struct DictionaryEntry {
    /// 经过权限和一致性复核的原选区。
    pub original: String,
    /// 实际命中的词头，可能为原形。
    pub headword: String,
    /// 是否通过词形还原命中。
    pub lemmatized: bool,
    /// 音标及口音。
    pub phonetics: Phonetics,
    /// 来自词头独立列的词性信息，不强行分配给各义项。
    pub part_of_speech: Option<String>,
    /// 按词典顺序排列的非空义项。
    pub senses: Vec<Sense>,
    /// 词条提供方。
    pub source: DictionarySource,
}

impl DictionaryEntry {
    /// 按词典顺序拼接非空释义，弹窗与生词本快照共用这一份正文。
    pub fn definitions(&self) -> String {
        self.definitions_with_tags(|_| {})
    }

    /// 拼接同一份释义，并依次报告各义项词性在结果中的 UTF-8 字节范围。
    pub fn definitions_with_tags(&self, mut tag: impl FnMut(std::ops::Range<usize>)) -> String {
        let mut text = String::new();
        for sense in &self.senses {
            if sense.meaning.trim().is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            if let Some(pos) = &sense.part_of_speech {
                let start = text.len();
                text.push_str(pos);
                tag(start..text.len());
                text.push(' ');
            }
            text.push_str(&sense.meaning);
        }
        text
    }

    /// 按实际词头分型，避免把精确命中的驼峰专名误作短语。
    pub fn kind(&self) -> EntryKind {
        if self.headword.contains(char::is_whitespace) {
            EntryKind::Phrase
        } else {
            EntryKind::Word
        }
    }
}

// Update 和排队任务允许调试打印，但不应由此泄露原文或释义。
impl fmt::Debug for DictionaryEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DictionaryEntry")
            .field("kind", &self.kind())
            .field("source", &self.source)
            .field("lemmatized", &self.lemmatized)
            .finish_non_exhaustive()
    }
}
