//! 生词本嵌入同一份词条视图，只用当前词库补原形和音标。收藏正文始终取自快照。
use super::{BodyKind, DisplayMode, Popup, WordDetail};
use glosel_core::{
    RequestId,
    dictionary::{DictionaryEntry, EntryKind, Phonetics, leading_tag},
    speech::Offer,
    vocabulary::{Item, Source},
};
use std::ops::Range;

pub(super) struct Heading {
    pub(super) matches: Vec<Range<usize>>,
    pub(super) caption: String,
    pub(super) sounds: Phonetics,
    lemma: Option<String>,
}

impl Heading {
    pub(super) fn labels(&self) -> Vec<WordDetail<'_>> {
        let mut labels = Vec::new();
        if let Some(lemma) = &self.lemma {
            labels.push(WordDetail::Text(format!("原形  {lemma}")));
        }
        if self.sounds.british.is_none()
            && self.sounds.american.is_none()
            && let Some(sound) = &self.sounds.general
        {
            labels.push(WordDetail::Sound("", sound));
        }
        labels
    }
}

// 分栏只拆单字节空格，避免截断导入记录中的全角空格。复制仍使用原始字节范围。
fn tags(text: &str) -> Vec<Range<usize>> {
    let mut offset = 0;
    let mut tags = Vec::new();
    for line in text.split_inclusive('\n') {
        if let Some(pos) = leading_tag(line)
            && let Some(meaning) = line[pos.len()..].strip_prefix(' ')
            && !meaning.trim().is_empty()
        {
            tags.push(offset..offset + pos.len());
        }
        offset += line.len();
    }
    tags
}

fn saved_time(item: &Item) -> String {
    match &item.local {
        Some((date, days)) => match (days, date.get(11..16)) {
            (0, Some(clock)) => format!("今天 {clock}"),
            (1, Some(clock)) => format!("昨天 {clock}"),
            _ => date.get(..16).unwrap_or(date).to_owned(),
        },
        None => format!("{} UTC", item.utc),
    }
}

impl Popup {
    pub(crate) fn show_saved(&mut self, id: RequestId, item: &Item, query: &str) {
        let record = &item.saved.record;
        let source = match record.source {
            Source::Ecdict => "ECDICT",
            Source::User => "用户导入",
        };
        self.reset(Some(id), super::Source::Dictionary);
        self.mode = DisplayMode::Ready(BodyKind::Entry(record.kind));
        self.text = record.definition.clone();
        self.tags = tags(&self.text);
        self.speech = Offer::saved(id, record);
        self.saved = Some(Heading {
            matches: crate::ui::search::literal(&self.text, query),
            caption: format!("{source}  ·  {}", saved_time(item)),
            sounds: Phonetics::default(),
            lemma: None,
        });
    }

    // 快速刷新时保留上一帧的排版，立即让旧播放、复制和异步补充失效。
    pub(crate) fn suspend_saved(&mut self) {
        self.id = None;
        self.anchor = None;
        self.pending = None;
        if let Some(player) = &mut self.player {
            player.release();
        }
    }

    pub(crate) fn supplement_saved(&mut self, id: RequestId, entry: DictionaryEntry) -> bool {
        if self.id != Some(id) || !self.is_word() || entry.kind() != EntryKind::Word {
            return false;
        }
        let Some(saved) = &mut self.saved else {
            return false;
        };
        saved.lemma = entry.lemmatized.then_some(entry.headword);
        saved.sounds = entry.phonetics;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::{
        Session,
        speech::{Access, Action},
        vocabulary::{Record, SavedRecord},
    };

    fn item(kind: EntryKind, original: &str, definition: &str) -> Item {
        Item {
            day_count: 1,
            saved: SavedRecord {
                id: 1,
                record: Record {
                    kind,
                    original: original.into(),
                    definition: definition.into(),
                    source: Source::User,
                    created_at_ms: 0,
                },
            },
            local: None,
            utc: "1970-01-01 00:00:00".into(),
        }
    }

    #[test]
    fn local_calendar_labels_and_utc_fallback() {
        let mut row = item(EntryKind::Word, "clock", "时钟");
        assert_eq!(saved_time(&row), "1970-01-01 00:00:00 UTC");
        for (days, label) in [
            (0, "今天 23:58"),
            (1, "昨天 23:58"),
            (2, "2026-12-01 23:58"),
            (-1, "2026-12-01 23:58"),
        ] {
            row.local = Some(("2026-12-01 23:58:01".into(), days));
            assert_eq!(saved_time(&row), label);
        }
    }

    #[test]
    fn snapshot_preserves_whitespace_and_unicode_when_selecting_across_tags() {
        let mut view = Popup::default();
        let id = Session::default().begin();
        let text = "示例📖\r\nadj. 双语的\nn. 使用两种语言的人\nn.　全角空格\n[医] 其他\nv. ";
        view.show_saved(id, &item(EntryKind::Word, "bilingual", text), "双语");
        assert_eq!(view.saved.as_ref().unwrap().matches.len(), 1);
        assert_eq!(
            view.tags
                .iter()
                .map(|r| &view.text[r.clone()])
                .collect::<Vec<_>>(),
            ["adj.", "n."]
        );
        assert_eq!(view.copy_label(), "复制释义");
        let mut copied = String::new();
        assert!(view.copy_to(|value| copied.push_str(value)));
        assert_eq!(copied, text);
        view.select_from(view.tags[0].start);
        view.finish_selection(view.tags[1].end);
        assert_eq!(view.copy_label(), "复制选区");
        assert_eq!(view.copy_text(), Some("adj. 双语的\nn."));
        view.suspend_saved();
        assert!(view.copy_text().is_none());
    }

    #[test]
    fn saved_audio_uses_local_original_and_late_metadata_cannot_replace_a_snapshot() {
        let mut session = Session::default();
        let mut view = Popup::default();
        let id = session.begin();
        view.show_saved(id, &item(EntryKind::Word, "actioned", "v. 旧释义"), "");
        let mut entry = crate::popup::sample_entry("新释义");
        entry.headword = "action".into();
        entry.lemmatized = true;
        entry.phonetics.british = Some("test".into());
        assert!(view.supplement_saved(id, *entry));
        let heading = view.saved.as_ref().unwrap();
        assert_eq!(heading.lemma.as_deref(), Some("action"));
        assert_eq!(heading.sounds.british.as_deref(), Some("test"));
        assert_eq!(view.copy_text(), Some("v. 旧释义"));
        for action in [Action::British, Action::American] {
            let request = view
                .speech
                .as_ref()
                .unwrap()
                .request(Some(id), action)
                .unwrap();
            assert_eq!(request.access, Access::LocalOnly);
            assert_eq!(request.original.as_ref(), "actioned");
            assert!(!glosel_engine::pronunciation::eligible(&request, true));
        }
        let next = session.begin();
        view.show_saved(next, &item(EntryKind::Word, "run", "跑"), "");
        assert!(!view.supplement_saved(id, *crate::popup::sample_entry("其他")));
        assert!(view.saved.as_ref().unwrap().lemma.is_none());
        assert_eq!(view.copy_text(), Some("跑"));
        let phrase = session.begin();
        view.show_saved(
            phrase,
            &item(EntryKind::Phrase, "take into account", "考虑"),
            "",
        );
        let offer = view.speech.as_ref().unwrap();
        assert_eq!(offer.actions(), &[Action::Read]);
        assert!(offer.request(Some(next), Action::Read).is_none());
        let request = offer.request(Some(phrase), Action::Read).unwrap();
        assert_eq!(request.access, Access::LocalOnly);
        assert_eq!(request.original.as_ref(), "take into account");
        view.reset(None, super::super::Source::Dictionary);
        assert!(!view.can_copy() && view.speech.is_none() && view.saved.is_none());
    }
}
