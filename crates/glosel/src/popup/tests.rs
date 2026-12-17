use super::{BodyKind, DisplayMode, Measurement, Popup, Source, Update};
use glosel_core::speech::{Access, Action, Language};
use glosel_core::{Event, Failure, Session};
use gpui::px;

const WEB: Source = Source::Google("Google 网页翻译");
const CLOUD: Source = Source::Google("Google Cloud · BYOK");

// 由常驻查询联测复用，仅在测试构建中检查私有显示状态与复制输出。
impl Popup {
    // 流式计时只读当前版本的正文，不触发复制反馈或额外重绘。
    pub(crate) fn matches_stream(&self, source: Source, text: &str, ended: bool) -> bool {
        self.visible_source() == Some(source) && self.body() == text && self.can_copy() == ended
    }

    pub(crate) fn assert_layout(&self, original: &str, kind: Option<super::EntryKind>) {
        if let Some(kind) = kind {
            assert_eq!(self.mode, DisplayMode::Ready(BodyKind::Entry(kind)));
            let entry = self.entry.as_ref().unwrap();
            assert_eq!(entry.original, original);
            if kind == super::EntryKind::Phrase {
                assert!(super::word_details(entry, false).is_empty());
            }
        } else {
            assert_eq!(self.mode, DisplayMode::Ready(BodyKind::Text));
            assert!(self.entry.is_none());
            self.assert_reading_offer(original);
        }
    }

    pub(crate) fn copied_selection(&self) -> Option<bool> {
        self.copied.then_some(!self.selection.is_empty())
    }

    pub(crate) fn assert_no_write(&mut self) {
        assert!(self.speech.is_none());
        assert!(!self.can_copy());
        assert!(!self.copy_to(|_| panic!("等待或失败时写入了剪贴板")));
    }

    pub(crate) fn assert_streaming(&mut self, source: Source, body: &str) {
        assert!(self.streaming());
        assert_eq!(self.visible_source(), Some(source));
        assert_eq!(self.body(), body);
        self.assert_no_write();
    }

    pub(crate) fn assert_reading_offer(&self, original: &str) {
        let offer = self
            .speech
            .as_ref()
            .unwrap()
            .request(self.id, Action::Read)
            .unwrap();
        assert_eq!(&*offer.original, original);
        assert_eq!(offer.access, Access::AllowConfigured);
    }

    pub(crate) fn assert_failure(&mut self, error: Failure) {
        self.assert_no_write();
        assert!(matches!(self.mode, DisplayMode::Failure(_)));
        assert!(self.body().contains(&error.to_string()));
        assert!(self.text.is_empty() && self.selection.is_empty());
        assert!(!self.google_badge() && !self.copied);
    }

    pub(crate) fn assert_cleared(&mut self) {
        self.assert_blank(None);
    }

    pub(crate) fn assert_blank(&mut self, original: Option<&str>) {
        assert!(!self.streaming());
        self.assert_no_write();
        assert!(self.text.is_empty() && self.selection.is_empty());
        assert!(self.anchor.is_none() && !self.copied);
        assert!(self.entry.is_none() && self.original.as_deref() == original);
        assert!(self.language.is_none());
        assert_eq!(self.scroll.offset(), gpui::Point::default());
        assert_eq!(self.visible_source(), None);
        assert!(!self.google_badge());
    }

    pub(crate) fn assert_result(&mut self, source: Source, body: &str) {
        assert!(!self.streaming());
        assert!(self.original.is_none());
        assert_eq!(self.visible_source(), Some(source));
        assert_eq!(self.google_badge(), matches!(source, Source::Google(_)));
        assert_eq!(self.body(), body);
        assert!(self.selection.is_empty());
        let mut value = String::new();
        assert!(self.copy_to(|s| value.push_str(s)));
        assert_eq!(value, body);
    }

    pub(crate) fn check_partial_copy(&mut self, from: usize, to: usize, expected: &str) {
        self.select_from(from);
        assert!(!self.copied);
        self.finish_selection(to);
        let mut value = String::new();
        assert!(self.copy_to(|s| value.push_str(s)));
        assert_eq!(value, expected);
        assert!(self.copied);
    }
}

#[test]
fn c12_body_layout_excludes_prompts_errors_and_cleared_chunks() {
    let mut view = Popup::default();
    view.reset(Some(Session::default().begin()), WEB);
    assert!(!view.has_result_body());
    view.apply(Update::Reset);
    view.apply(Update::Chunk("  ".into()));
    assert!(!view.has_result_body());
    view.apply(Update::Chunk("译文".into()));
    assert!(view.has_result_body());
    view.apply(Update::Reset);
    assert!(!view.has_result_body());
    view.apply(Update::End(Err(Failure::Interrupted)));
    assert!(!view.has_result_body());
    view.apply(Update::Dictionary(super::sample_entry("双语的")));
    view.apply(Update::End(Ok(())));
    assert!(view.has_result_body());
    view.apply(Update::EmptySelection);
    assert!(!view.has_result_body());
}

#[test]
fn layout_replaces_only_the_viewport_and_does_not_accumulate_height() {
    let id = Session::default().begin();
    for (window, viewport) in [(112., 31.), (157., 76.), (420., 339.)] {
        let measure =
            |text| Measurement::new(id, 1, px(window), px(viewport), px(text), px(25.)).height;
        assert_eq!(measure(25.), 107);
        assert_eq!(measure(75.), 157);
        assert_eq!(measure(1500.), 1582);
    }
    // 窄屏换行导致标题增高，正文高度仍按排版后的完整行数计算。
    assert_eq!(
        Measurement::new(id, 1, px(140.), px(27.5), px(75.), px(25.)).height,
        189
    );
}

#[test]
fn c06_minimum_height_tracks_wrapped_header_and_large_text() {
    let id = Session::default().begin();
    let measure = |body| Measurement::new(id, 1, px(220.), px(67.5), px(body), px(31.25));
    let long = measure(800.);
    assert_eq!((long.minimum, long.height), (185, 954));
    let short = measure(20.);
    assert_eq!((short.minimum, short.height), (174, 174));
}

#[test]
fn late_layout_cannot_resize_reused_hidden_or_updated_windows() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, _rx) = async_channel::bounded(1);
    let mut view = Popup::new(tx);
    view.begin(WEB);
    view.id = Some(id);
    let measure =
        |view: &Popup| Measurement::new(id, view.revision, px(112.), px(31.), px(25.), px(25.));
    let pending = measure(&view);
    view.apply(Update::Reset);
    view.apply(Update::Chunk("短文".into()));
    assert!(!view.accepts(pending));
    let partial = measure(&view);
    view.apply(Update::End(Ok(())));
    assert!(!view.accepts(partial));
    session.close();
    let ready = measure(&view);
    assert!(view.accepts(ready));
    view.begin(Source::Echo);
    view.id = None;
    assert!(!view.accepts(ready));
    view.id = Some(session.begin());
    assert!(!view.accepts(ready));
    assert!(view.measurements.is_some());
}

fn assert_blocked(popup: &Popup) {
    assert!(!popup.can_copy());
    assert_eq!(popup.copy_text(), None);
}

#[tokio::test]
async fn online_selection_to_popup_keeps_badge_out_of_copy_and_rejects_stale_results() {
    let mut session = Session::default();
    let mut popup = Popup::default();
    let old = session.begin();
    let current = session.begin();
    popup.begin(WEB);
    assert_eq!(popup.mode, DisplayMode::Reading);
    assert_eq!(popup.body(), "正在取词…");
    assert_eq!(popup.visible_source(), None);
    assert_blocked(&popup);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let engine = glosel_engine::Mock {
        delay: std::time::Duration::ZERO,
        chunks: vec!["这是一支笔。".into()],
        interrupt: false,
    };
    assert!(session.submit(
        current,
        "これはペンです。",
        vec![engine],
        std::time::Duration::from_secs(2),
        &tokio::runtime::Handle::current(),
        tx
    ));
    for (body, badge) in [("正在查询…", false), ("这是一支笔。", true)] {
        popup.apply(session.take_update(rx.recv().await.unwrap()).unwrap());
        assert_eq!(popup.mode, DisplayMode::Querying(BodyKind::Text));
        assert_eq!(popup.body(), body);
        assert_eq!(popup.google_badge(), badge);
        assert_eq!(popup.visible_source(), badge.then_some(WEB));
        assert_blocked(&popup);
    }
    popup.apply(session.take_update(rx.recv().await.unwrap()).unwrap());
    assert_eq!(popup.mode, DisplayMode::Ready(BodyKind::Text));
    assert!(popup.google_badge());
    assert!(
        session
            .take_update(Event::local(old, Update::Chunk("迟到".into())))
            .is_none()
    );
    assert_eq!(popup.copy_text(), Some("这是一支笔。"));
}

#[test]
fn dictionary_result_does_not_inherit_google_badge() {
    let mut popup = Popup::default();
    for source in [WEB, CLOUD, Source::Dictionary] {
        popup.begin(source);
        popup.apply(Update::Reset);
        assert_eq!(popup.visible_source(), None);
        popup.apply(Update::Dictionary(super::sample_entry("跑")));
        assert_blocked(&popup);
        popup.apply(Update::End(Ok(())));
        assert_eq!(
            popup.mode,
            DisplayMode::Ready(BodyKind::Entry(super::EntryKind::Word))
        );
        assert_eq!(popup.copy_text(), Some("跑"));
        assert_eq!(
            popup.visible_source().map(Source::label).as_deref(),
            Some("ECDICT · 本地词典")
        );
        assert!(!popup.google_badge());
    }
}

#[test]
fn dictionary_tag_styles_preserve_multiline_selection_and_clear_on_reuse() {
    use super::definitions::{local_selection, rows};
    use glosel_core::dictionary::Sense;
    let mut popup = Popup::default();
    let mut entry = super::sample_entry("奔跑");
    entry.senses[0].part_of_speech = Some("vi.".into());
    for (pos, meaning) in [
        (Some("v."), "  "),
        (None, "运转\n运行"),
        (Some("n."), "跑步"),
    ] {
        entry.senses.push(Sense {
            part_of_speech: pos.map(str::to_owned),
            meaning: meaning.into(),
        });
    }
    let text = "vi. 奔跑\n运转\n运行\nn. 跑步";
    assert_eq!(entry.definitions(), text);
    popup.apply(Update::Dictionary(entry));
    popup.apply(Update::End(Ok(())));
    assert!(popup.is_word());
    let end = text.find("n.").unwrap();
    assert_eq!(popup.tags, [0..3, end..end + 2]);
    popup.select_from(end + 1);
    popup.finish_selection(1);
    let parts = rows(text.len(), &popup.tags);
    assert_eq!(
        parts,
        [
            (Some(0..3), 4..end - 1),
            (Some(end..end + 2), end + 3..text.len())
        ]
    );
    assert_eq!(local_selection(&(0..3), &popup.selection), Some(1..3));
    assert_eq!(
        local_selection(&parts[0].1, &popup.selection),
        Some(0.."奔跑\n运转\n运行".len())
    );
    assert_eq!(
        local_selection(&(end..end + 2), &popup.selection),
        Some(0..1)
    );
    assert_eq!(local_selection(&parts[1].1, &popup.selection), None);
    assert_eq!(popup.copy_text(), Some("i. 奔跑\n运转\n运行\nn"));
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("新的译文".into()));
    assert!(!popup.is_word());
    assert!(popup.tags.is_empty());
    assert_eq!(
        rows(popup.body().len(), &popup.tags),
        [(None, 0.."新的译文".len())]
    );
}

#[test]
fn untagged_first_sense_and_multibyte_tags_keep_their_original_offsets() {
    use super::definitions::{local_selection, rows};
    use glosel_core::dictionary::Sense;
    let mut entry = super::sample_entry("推进");
    entry.senses.push(Sense {
        part_of_speech: Some("名词".into()),
        meaning: "进展，进步".into(),
    });
    let mut popup = Popup::default();
    popup.apply(Update::Dictionary(entry));
    popup.apply(Update::End(Ok(())));
    let parts = rows(popup.text.len(), &popup.tags);
    assert_eq!(parts[0], (None, 0.."推进".len()));
    let tag = parts[1].0.as_ref().unwrap();
    assert_eq!(&popup.text[tag.clone()], "名词");
    assert_eq!(&popup.text[parts[1].1.clone()], "进展，进步");
    popup.select_from("推".len());
    popup.finish_selection(parts[1].1.start + "进展".len());
    assert_eq!(
        local_selection(tag, &popup.selection),
        Some(0.."名词".len())
    );
    assert_eq!(popup.copy_text(), Some("进\n名词 进展"));
}

#[test]
fn b06_dictionary_headings_are_separate_from_the_selectable_body() {
    use glosel_core::dictionary::{EntryKind, Sense};
    let mut session = Session::default();
    let mut popup = Popup::default();
    let id = session.begin();
    popup.reset(Some(id), WEB);
    let mut entry = super::sample_entry("跑");
    entry.original = "ran".into();
    entry.lemmatized = true;
    entry.senses[0].part_of_speech = Some("vi.".into());
    entry.phonetics.general = Some("rʌn".into());
    use super::WordDetail::{Sound, Text};
    for grouped in [false, true] {
        assert_eq!(
            super::word_details(&entry, grouped),
            [Text("原形  run".into()), Sound("", "rʌn")]
        );
    }
    entry.phonetics.british = Some("rʌn".into());
    assert_eq!(
        super::word_details(&entry, true),
        [Text("原形  run".into())]
    );
    entry.phonetics.american = Some("rʌn".into());
    assert_eq!(
        super::word_details(&entry, false),
        [
            Text("原形  run".into()),
            Sound("英 ", "rʌn"),
            Sound("美 ", "rʌn")
        ]
    );
    popup.apply(Update::Dictionary(entry));
    popup.assert_no_write();
    popup.apply(Update::End(Ok(())));
    assert_eq!(popup.copy_label(), "复制释义");
    popup.assert_result(Source::Dictionary, "vi. 跑");
    assert_eq!(popup.copy_label(), "已复制");
    popup.check_partial_copy("vi. 跑".len(), "vi. ".len(), "跑");

    popup.reset(Some(session.begin()), WEB);
    popup.assert_cleared();
    let mut phrase = super::sample_entry("考虑");
    phrase.original = "take into account".into();
    phrase.headword.clone_from(&phrase.original);
    phrase.phonetics.general = Some("不应出现在短语标题".into());
    phrase.senses.push(Sense {
        part_of_speech: None,
        meaning: "顾及".into(),
    });
    assert!(super::word_details(&phrase, false).is_empty());
    popup.apply(Update::Dictionary(phrase));
    popup.apply(Update::End(Ok(())));
    assert_eq!(
        popup.mode,
        DisplayMode::Ready(BodyKind::Entry(EntryKind::Phrase))
    );
    popup.assert_result(Source::Dictionary, "考虑\n顾及");
    popup.check_partial_copy(0, "考虑\n顾".len(), "考虑\n顾");

    let next = session.begin();
    popup.reset(Some(next), WEB);
    popup.assert_cleared();
    popup.remember_query(next, Access::LocalOnly, Some("It works."));
    popup.remember_query(id, Access::AllowConfigured, Some("过期文本"));
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("它有效。".into()));
    popup.apply(Update::Language(Language::parse("en").unwrap()));
    popup.apply(Update::End(Ok(())));
    popup.assert_result(WEB, "它有效。");
    let read = popup
        .speech
        .as_ref()
        .unwrap()
        .request(Some(next), Action::Read)
        .unwrap();
    assert_eq!(&*read.original, "It works.");
    assert_eq!(read.access, Access::LocalOnly);
    popup.reset(None, WEB);
    popup.assert_cleared();
}

#[test]
fn b07_only_explicit_actions_on_the_visible_complete_result_can_request_speech() {
    let mut session = Session::default();
    let mut popup = Popup::default();
    let first = session.begin();
    popup.reset(Some(first), WEB);
    popup.remember_query(first, Access::LocalOnly, None);
    popup.apply(Update::Reset);
    let mut word = super::sample_entry("双语的");
    word.original = "bilingual".into();
    word.headword.clone_from(&word.original);
    popup.apply(Update::Dictionary(word));
    assert!(popup.speech.is_none());
    popup.apply(Update::End(Ok(())));
    let offer = popup.speech.as_ref().unwrap();
    assert_eq!(offer.actions(), &[Action::British, Action::American]);
    for accent in offer.actions() {
        let request = offer.request(popup.id, *accent).unwrap();
        assert_eq!(request.action, *accent);
        assert_eq!(request.access, Access::LocalOnly);
        assert_eq!(&*request.original, "bilingual");
        assert_eq!(request.language.tag(), "en");
        assert_eq!(request.id, first);
    }
    assert!(offer.request(popup.id, Action::Read).is_none());
    assert!(offer.request(None, Action::American).is_none());
    let second = session.begin();
    assert!(offer.request(Some(second), Action::British).is_none());
    popup.reset(Some(second), WEB);
    popup.remember_query(second, Access::AllowConfigured, None);
    let mut phrase = super::sample_entry("考虑");
    phrase.original = "take into account".into();
    phrase.headword.clone_from(&phrase.original);
    popup.apply(Update::Dictionary(phrase));
    popup.apply(Update::End(Ok(())));
    let offer = popup.speech.as_ref().unwrap();
    assert_eq!(offer.actions(), &[Action::Read]);
    let request = offer.request(popup.id, Action::Read).unwrap();
    assert_eq!(&*request.original, "take into account");
    assert_eq!(request.access, Access::AllowConfigured);
    assert!(offer.request(popup.id, Action::British).is_none());
    popup.reset(None, WEB);
    popup.assert_cleared();
}

#[test]
fn failed_or_retried_attempts_cannot_supply_a_language_to_the_next_result() {
    let mut popup = Popup::default();
    let id = Session::default().begin();
    popup.reset(Some(id), WEB);
    popup.remember_query(id, Access::AllowConfigured, Some("これはペンです。"));
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("部分".into()));
    popup.apply(Update::Language(Language::parse("en").unwrap()));
    assert!(popup.speech.is_none());
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("这是一支笔。".into()));
    popup.apply(Update::End(Ok(())));
    assert!(popup.speech.is_none());
    assert!(popup.can_copy());
}

#[test]
fn local_errors_replace_the_body_and_show_the_relevant_source() {
    for source in [Source::Echo, WEB, CLOUD, Source::Dictionary] {
        for (error, label) in [
            (Failure::CopyLocalOnly, "仅本地查询"),
            (Failure::ClipboardRestore, "剪贴板"),
            (Failure::DictionaryMiss, "ECDICT · 本地词典"),
            (Failure::DictionaryMissing, "ECDICT · 本地词典"),
            (Failure::DictionaryUnavailable, "ECDICT · 本地词典"),
        ] {
            let mut popup = Popup::default();
            popup.begin(source);
            popup.apply(Update::Reset);
            popup.apply(Update::Chunk("旧选区".into()));
            popup.apply(Update::End(Err(error)));
            assert_eq!(popup.body(), error.to_string());
            assert!(popup.text.is_empty());
            assert_eq!(popup.source.label(), label);
            assert_eq!(
                popup.missing_dictionary,
                error == Failure::DictionaryMissing
            );
            assert!(!popup.google_badge());
            assert_blocked(&popup);
            popup.reset(None, Source::Echo);
            assert!(!popup.missing_dictionary);
        }
    }
}

#[test]
fn c05_pdf_copy_button_requires_the_visible_offer() {
    let mut session = Session::default();
    let mut popup = Popup::default();
    let id = Some(session.begin());
    popup.reset(id, WEB);
    popup.apply(Update::OfferPdfCopy);
    let revision = popup.revision;
    assert_blocked(&popup);
    assert!(matches!(popup.pdf_copy_command(id, revision),
        Some(glosel_platform::Command::CopyPdfOnce(current, _)) if Some(current) == id));
    assert!(popup.pdf_copy_command(id, revision - 1).is_none());
    popup.reset(Some(session.begin()), WEB);
    popup.apply(Update::OfferPdfCopy);
    assert!(popup.pdf_copy_command(id, popup.revision).is_none());
    popup.apply(Update::SelectionFailed("普通失败".into()));
    assert!(popup.pdf_copy_command(popup.id, popup.revision).is_none());
}

#[test]
fn c02_editor_action_is_local_and_bound_to_the_current_failure() {
    let mut session = Session::default();
    let mut popup = Popup::default();
    let id = Some(session.begin());
    popup.reset(id, WEB);
    popup.apply(Update::OfferEditorWindow("重载窗口".into()));
    let revision = popup.revision;
    assert_blocked(&popup);
    assert!(matches!(
        popup.editor_window_command(id, revision),
        Some(glosel_platform::Command::LaunchVsCode(Some(current))) if Some(current) == id
    ));
    assert!(popup.editor_window_command(None, revision).is_none());
    assert!(popup.editor_window_command(id, revision - 1).is_none());
    popup.reset(Some(session.begin()), WEB);
    assert!(popup.editor_window_command(id, revision).is_none());
    popup.apply(Update::SelectionFailed("重载窗口".into()));
    assert!(
        popup
            .editor_window_command(popup.id, popup.revision)
            .is_none()
    );
    popup.reset(None, WEB);
    assert!(!popup.offer_editor_window);
}

#[test]
fn selection_outcomes_are_independent_of_provider_and_message_text() {
    let mut popup = Popup::default();
    for source in [Source::Echo, WEB, CLOUD, Source::Dictionary] {
        popup.begin(source);
        popup.apply(Update::EmptySelection);
        assert_eq!(popup.mode, DisplayMode::Empty);
        assert_eq!(popup.sample_status(), "empty");
        assert_eq!(popup.body(), "未选中文字");
        assert_eq!(popup.source, Source::Selection);
        assert_blocked(&popup);

        for update in [
            Update::SelectionFailed("焦点或选区已改变".into()),
            Update::End(Err(Failure::Timeout)),
        ] {
            popup.begin(source);
            popup.apply(update);
            assert!(matches!(popup.mode, DisplayMode::Failure(_)));
            assert_eq!(popup.source, Source::Selection);
            assert!(!popup.google_badge());
            assert_blocked(&popup);
        }
    }
    popup.begin(Source::Echo);
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("未选中文字".into()));
    popup.apply(Update::End(Ok(())));
    assert_eq!(popup.sample_status(), "other");
    assert_eq!(popup.copy_text(), Some("未选中文字"));
    assert!(!popup.google_badge());
}

#[test]
fn service_errors_keep_the_service_label_without_a_result_badge() {
    let mut popup = Popup::default();
    popup.begin(WEB);
    popup.apply(Update::Reset);
    popup.apply(Update::End(Err(Failure::Paused {
        reason: glosel_core::PauseReason::WebLimit,
        seconds: 45,
    })));
    assert!(popup.body().contains("429") && popup.body().contains("45 秒"));
    assert_eq!(popup.source, WEB);
    assert!(!popup.google_badge());
    assert_blocked(&popup);
    popup.begin(CLOUD);
    popup.apply(Update::Reset);
    popup.apply(Update::End(Err(Failure::Quota)));
    assert_eq!(popup.visible_source(), Some(CLOUD));
    assert_eq!(popup.body(), Failure::Quota.to_string());
    assert!(!popup.google_badge());
    assert_blocked(&popup);
}

#[test]
fn a_blank_body_never_enables_copy() {
    for update in [
        Update::Chunk("　\r\n".into()),
        Update::Dictionary(super::sample_entry("")),
    ] {
        let mut popup = Popup::default();
        popup.begin(WEB);
        popup.apply(Update::Reset);
        popup.apply(update);
        popup.apply(Update::End(Ok(())));
        assert_eq!(popup.body(), Failure::InvalidResponse.to_string());
        assert_blocked(&popup);
    }
}

#[test]
fn failed_stream_is_replaced_and_late_events_cannot_repaint() {
    let mut session = Session::default();
    let mut popup = Popup::default();
    let a = session.begin();
    let b = session.begin();
    for event in [
        Event::local(b, Update::Reset),
        Event::local(b, Update::Chunk("残片".into())),
        Event::local(b, Update::End(Err(Failure::Timeout))),
        Event::local(a, Update::Reset),
        Event::local(a, Update::Chunk("旧结果".into())),
        Event::local(b, Update::Chunk("迟到片段".into())),
    ] {
        if let Some(update) = session.take_update(event) {
            popup.apply(update);
        }
    }
    assert_eq!(popup.body(), "请求超时");
    assert!(popup.text.is_empty());
    assert_blocked(&popup);
    let c = session.begin();
    for update in [
        Update::Reset,
        Update::Chunk("部分".into()),
        Update::Reset,
        Update::Chunk("新".into()),
        Update::Chunk("结果".into()),
        Update::End(Ok(())),
    ] {
        popup.apply(session.take_update(Event::local(c, update)).unwrap());
    }
    assert_eq!(popup.copy_text(), Some("新结果"));
}

#[test]
fn copy_selection_respects_utf8_and_both_drag_directions() {
    let mut popup = Popup::default();
    assert_eq!(popup.copy_text(), None);
    let text = "A中文。📖\nB";
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk(text.into()));
    popup.apply(Update::End(Ok(())));
    assert_eq!(popup.copy_text(), Some(text));
    assert_eq!(popup.copy_label(), "复制全文");
    let end = "A中文。📖".len();
    for (anchor, to) in [(1, end), (end, 1)] {
        popup.anchor = Some(anchor);
        popup.select_to(to);
        assert_eq!(popup.copy_text(), Some("中文。📖"));
        assert_eq!(popup.copy_label(), "复制选区");
    }
    popup.anchor = Some(1);
    popup.select_to(end - 1);
    assert_eq!(popup.copy_text(), Some("中文。"));
    popup.select_to(usize::MAX);
    assert_eq!(popup.copy_text(), Some("中文。📖\nB"));
    popup.select_to(1);
    assert_eq!(popup.copy_text(), Some(text));
    assert!(popup.copy_to(|value| assert_eq!(value, text)));
    assert_eq!(popup.copy_label(), "已复制");
    popup.select_from(0);
    assert_eq!(popup.copy_label(), "复制全文");
}

#[test]
fn release_uses_final_line_boundary_even_without_a_move_event() {
    let mut popup = Popup::default();
    let text = "前文\n按自己的节奏阅读。📖\n下文";
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk(text.into()));
    popup.apply(Update::End(Ok(())));
    let start = "前文\n".len();
    let end = start + "按自己的节奏阅读。📖".len();
    popup.select_from(end);
    popup.finish_selection(start);
    assert_eq!(popup.copy_text(), Some("按自己的节奏阅读。📖"));
    assert!(popup.anchor.is_none());
    popup.finish_selection(0);
    assert_eq!(popup.copy_text(), Some("按自己的节奏阅读。📖"));
    popup.select_from(start);
    popup.select_to(end - '📖'.len_utf8());
    popup.finish_selection(end);
    assert_eq!(popup.copy_text(), Some("按自己的节奏阅读。📖"));
    popup.select_from(start);
    popup.finish_selection(start);
    assert_eq!(popup.copy_text(), Some(text));
}

#[test]
fn clipboard_receives_only_complete_bodies_or_selected_characters() {
    let mut popup = Popup::default();
    let mut writes = Vec::new();
    let mut write = |text: &str| writes.push(text.to_owned());
    for terminal in [
        Update::EmptySelection,
        Update::SelectionFailed("取词失败".into()),
        Update::End(Err(Failure::Timeout)),
    ] {
        popup.begin(WEB);
        assert!(!popup.copy_to(&mut write));
        if matches!(terminal, Update::End(_)) {
            popup.apply(Update::Reset);
            assert!(!popup.copy_to(&mut write));
            popup.apply(Update::Chunk("片段".into()));
            assert!(!popup.copy_to(&mut write));
        }
        popup.apply(terminal);
        assert!(!popup.copy_to(&mut write));
        assert!(!popup.copied);
    }
    popup.begin(CLOUD);
    popup.apply(Update::Reset);
    popup.apply(Update::Chunk("A中文📖\nB".into()));
    popup.apply(Update::End(Ok(())));
    assert!(popup.copy_to(&mut write));
    assert!(popup.copied);
    popup.anchor = Some("A中文📖".len());
    popup.select_to(1);
    assert!(popup.copy_to(&mut write));
    assert_eq!(writes, ["A中文📖\nB", "中文📖"]);
}

#[test]
fn reopening_and_retry_clear_body_drag_feedback_and_scroll_before_the_next_event() {
    let mut popup = Popup::default();
    for reopen in [true, false] {
        popup.begin(WEB);
        popup.apply(Update::Reset);
        popup.apply(Update::Chunk("窗口测试".into()));
        popup.apply(Update::End(Ok(())));
        popup.anchor = Some(0);
        popup.select_to(3);
        assert_eq!(popup.copy_text(), Some("窗"));
        assert!(popup.copy_to(|text| assert_eq!(text, "窗")));
        popup
            .scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-75.)));
        assert_ne!(popup.scroll.offset(), gpui::Point::default());
        if reopen {
            popup.begin(Source::Echo);
            assert_eq!(popup.source, Source::Echo);
            assert_eq!(popup.mode, DisplayMode::Reading);
        } else {
            popup.apply(Update::Reset);
            assert_eq!(popup.source, WEB);
            assert_eq!(popup.mode, DisplayMode::Querying(BodyKind::Text));
        }
        assert!(popup.text.is_empty());
        assert!(!popup.copied);
        assert!(popup.anchor.is_none());
        assert_eq!(popup.selection, 0..0);
        assert_eq!(popup.scroll.offset(), gpui::Point::default());
        assert_blocked(&popup);
    }
}
