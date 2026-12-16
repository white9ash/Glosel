//! 只描述可见结果允许的手动播放操作。构造时不加载音频，外发还需单独启用语音服务。
use crate::{
    RequestId,
    dictionary::{DictionaryEntry, EntryKind},
};
use std::sync::Arc;

/// 取词时确定的外发上限，不能根据结果来源放宽。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Access {
    /// 只可使用本机系统音色，禁止查询在线缓存。
    #[default]
    LocalOnly,
    /// 还须另外确认启用对应语音服务才可发送。
    AllowConfigured,
}

/// 可用于匹配系统音色的语言标签。拒绝任意服务响应正文。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language(String);

impl Language {
    /// 接受两或三字母语言代码及可选脚本、地区。未知语种不猜测。
    pub fn parse(tag: &str) -> Option<Self> {
        let mut parts = tag.split('-').peekable();
        let primary = parts.next()?;
        if !matches!(primary.len(), 2 | 3)
            || !primary.bytes().all(|c| c.is_ascii_alphabetic())
            || primary.eq_ignore_ascii_case("und")
        {
            return None;
        }
        parts.next_if(|p| p.len() == 4 && p.bytes().all(|c| c.is_ascii_alphabetic()));
        parts.next_if(|p| {
            (p.len() == 2 && p.bytes().all(|c| c.is_ascii_alphabetic()))
                || (p.len() == 3 && p.bytes().all(|c| c.is_ascii_digit()))
        });
        parts
            .next()
            .is_none()
            .then(|| Self(tag.to_ascii_lowercase()))
    }

    /// 返回便于大小写无关匹配的标签。
    pub fn tag(&self) -> &str {
        &self.0
    }
}

/// 按钮的含义，英美口音仅用于单词。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 英式发音。
    British,
    /// 美式发音。
    American,
    /// 使用原文语言朗读短语或普通翻译的原文。
    Read,
}

/// 已完整展示的结果。原文不参与调试输出。
pub struct Offer {
    id: RequestId,
    original: Arc<str>,
    language: Language,
    word: bool,
    access: Access,
}

/// 用户在当前结果上点击后才生成的播放请求。不得记录或持久化原文。
pub struct Request {
    /// 可见结果编号，播放前和回传后均须核对。
    pub id: RequestId,
    /// 原选区，不使用译文、释义或还原后的词头。
    pub original: Arc<str>,
    /// 词条使用英语，普通翻译沿用服务识别的原文语言。
    pub language: Language,
    /// 发音口音或原文朗读。
    pub action: Action,
    /// 取词时确定的权限上限。
    pub access: Access,
}

impl Offer {
    /// 从英语词条保留原始拼写和词条类型。
    pub fn dictionary(id: RequestId, entry: &DictionaryEntry, access: Access) -> Option<Self> {
        let mut offer = Self::translation(id, &entry.original, Language("en".into()), access)?;
        offer.word = entry.kind() == EntryKind::Word;
        Some(offer)
    }

    /// 收藏快照不保留取词授权。只朗读原文，不向在线录音服务发送收藏。
    pub fn saved(id: RequestId, record: &crate::vocabulary::Record) -> Option<Self> {
        let mut offer = Self::translation(
            id,
            &record.original,
            Language("en".into()),
            Access::LocalOnly,
        )?;
        offer.word = record.kind == EntryKind::Word;
        Some(offer)
    }

    /// 从成功翻译的隐藏原文构造，不能用译文代替空原文。
    pub fn translation(
        id: RequestId,
        original: &str,
        language: Language,
        access: Access,
    ) -> Option<Self> {
        (!original.trim().is_empty()).then(|| Self {
            id,
            original: Arc::from(original),
            language,
            word: false,
            access,
        })
    }

    /// 当前布局允许的操作，不预取任何音频。
    pub fn actions(&self) -> &'static [Action] {
        if self.word {
            &[Action::British, Action::American]
        } else {
            &[Action::Read]
        }
    }

    /// 处理手动点击。旧窗口的点击和不属于本布局的操作均失效。
    pub fn request(&self, visible: Option<RequestId>, action: Action) -> Option<Request> {
        (visible == Some(self.id) && self.actions().contains(&action)).then(|| Request {
            id: self.id,
            original: Arc::clone(&self.original),
            language: self.language.clone(),
            action,
            access: self.access,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_language_must_be_a_supported_tag_shape() {
        for raw in ["en", "JA", "zh-Hant-TW", "es-419", "fil-PH"] {
            assert_eq!(
                Language::parse(raw).unwrap().tag(),
                raw.to_ascii_lowercase()
            );
        }
        for raw in ["", "und", "auto", "中文", "en-GB-US", "en-", "en-US\n"] {
            assert!(Language::parse(raw).is_none());
        }
    }
}
