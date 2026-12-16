use super::*;
use crate::{
    popup::{Source, sample_entry},
    sandbox::Sandbox,
};
use glosel_core::{Session, Update, dictionary::EntryKind};

fn ready(view: &mut Popup, id: RequestId, original: &str, definition: &str) {
    let mut entry = sample_entry(definition);
    entry.original = original.into();
    entry.headword = original.into();
    if original.trim().eq_ignore_ascii_case("actioned") {
        entry.headword = "action".into();
        entry.lemmatized = true;
    }
    view.reset(Some(id), Source::Dictionary);
    view.apply(Update::Dictionary(entry));
    assert!(view.favorite_target().is_none());
    view.apply(Update::End(Ok(())));
    assert_eq!(view.favorite_target(), Some(id));
}

async fn operate(view: &mut Popup, queue: &Queue) {
    let id = view.favorite_target().unwrap();
    let reply = view.submit_favorite(id, view.revision, queue).unwrap();
    assert!(view.submit_favorite(id, view.revision, queue).is_none());
    assert!(view.favorite.finish(id, reply.await.unwrap()));
}

#[test]
fn initial_check_shows_only_the_confirmed_star_even_when_reusing_the_popup() {
    let mut view = Popup::default();
    let mut session = Session::default();
    let (queue, _jobs) = queue();
    for (number, expected) in [
        (Some(7), ("remove-favorite", "\u{e735}")),
        (None, ("save-favorite", "\u{e734}")),
    ] {
        let id = session.begin();
        ready(&mut view, id, "run", "跑");
        assert!(view.favorite.icon().is_none());
        assert!(view.submit_favorite(id, view.revision, &queue).is_some());
        assert!(view.favorite.icon().is_none());
        assert!(view.submit_favorite(id, view.revision, &queue).is_none());
        assert!(view.favorite.finish(id, Ok(Outcome::Checked(number))));
        assert_eq!(view.favorite.icon(), Some(expected));
        assert!(!view.favorite.added);
    }
}

#[test]
fn favorite_toggles_wait_for_confirmation_without_adding_a_feedback_row() {
    let mut view = Popup::default();
    let id = Session::default().begin();
    ready(&mut view, id, "run", "跑");
    view.favorite.membership = Membership::Absent;
    let (queue, _jobs) = queue();
    for (before, result, after) in [
        (
            Membership::Absent,
            Outcome::Saved(7, true),
            Membership::Saved(7),
        ),
        (Membership::Saved(7), Outcome::Removed, Membership::Absent),
    ] {
        assert!(view.submit_favorite(id, view.revision, &queue).is_some());
        assert!(view.favorite.membership == before);
        assert!(view.favorite.message.is_none());
        assert!(view.submit_favorite(id, view.revision, &queue).is_none());
        assert!(view.favorite.finish(id, Ok(result)));
        assert!(view.favorite.membership == after);
        assert_eq!(view.favorite.added, matches!(after, Membership::Saved(_)));
        assert!(view.favorite.message.is_none());
    }
}

#[tokio::test]
async fn b14_actioned_reselection_reads_saved_id_before_offering_removal() {
    let dir = Sandbox::new();
    let root = dir.path().join("book");
    let mut session = Session::default();
    let mut view = Popup::default();
    let (tx, jobs) = queue();
    let path = root.clone();
    let worker = tokio::spawn(serve(jobs, move || Ok(path.clone())));
    let first = session.begin();
    ready(&mut view, first, "actioned", "行动");
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "收藏");
    assert!(!root.exists());
    // 不等写入反馈就重查同一词，必须先完成已确认的写入。
    let save = view.submit_favorite(first, view.revision, &tx).unwrap();
    ready(&mut view, session.begin(), "actioned", "行动");
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "取消收藏");
    assert!(!view.favorite.finish(first, save.await.unwrap()));
    assert!(view.favorite.message.is_none());
    tx.close();
    worker.await.unwrap();

    let (tx, jobs) = queue();
    let worker = tokio::spawn(serve(jobs, move || Ok(root.clone())));
    let old = session.begin();
    ready(&mut view, old, "actioned", "行动");
    let late = view.submit_favorite(old, view.revision, &tx).unwrap();
    ready(&mut view, session.begin(), "action", "行动");
    let check = view
        .submit_favorite(view.id.unwrap(), view.revision, &tx)
        .unwrap();
    assert!(!view.favorite.finish(old, late.await.unwrap()));
    assert_eq!(view.favorite.label(), "核对中…");
    assert!(view.favorite.finish(view.id.unwrap(), check.await.unwrap()));
    assert_eq!(view.favorite.label(), "收藏");
    ready(&mut view, session.begin(), " ACTIONED ", "新的释义");
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "取消收藏");
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "收藏");
    ready(&mut view, session.begin(), "actioned", "行动");
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "收藏");
    tx.close();
    worker.await.unwrap();
}

#[tokio::test]
async fn failed_favorite_check_is_read_only_and_can_retry() {
    let dir = Sandbox::new();
    let path = dir.path().to_owned();
    let db = path.join("vocabulary.sqlite");
    std::fs::write(&db, b"invalid").unwrap();
    let (tx, jobs) = queue();
    let worker = tokio::spawn(serve(jobs, move || Ok(path.clone())));
    let mut view = Popup::default();
    ready(
        &mut view,
        Session::default().begin(),
        "take into account",
        "考虑到",
    );
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "重试核对");
    assert_eq!(view.favorite.icon(), Some(("check-favorite", "\u{e72c}")));
    assert_eq!(std::fs::read(&db).unwrap(), b"invalid");
    std::fs::write(&db, b"").unwrap();
    operate(&mut view, &tx).await;
    assert_eq!(view.favorite.label(), "收藏");
    assert_eq!(view.favorite.icon(), Some(("save-favorite", "\u{e734}")));
    assert!(view.favorite.message.is_none());
    assert_eq!(std::fs::metadata(&db).unwrap().len(), 0);
    tx.close();
    worker.await.unwrap();
}

#[test]
fn b14_only_complete_local_entries_can_be_saved() {
    let mut view = Popup::default();
    let id = Session::default().begin();
    let (queue, jobs) = queue();
    view.reset(Some(id), Source::Echo);
    view.apply(Update::Reset);
    view.apply(Update::Chunk("译文".into()));
    view.apply(Update::End(Ok(())));
    assert!(view.submit_favorite(id, view.revision, &queue).is_none());
    let mut other = sample_entry("回环");
    other.source = DictionarySource::CollinsLoopback;
    view.apply(Update::Dictionary(other));
    view.apply(Update::End(Ok(())));
    assert!(view.submit_favorite(id, view.revision, &queue).is_none());
    assert!(jobs.is_empty());
}

#[tokio::test]
async fn b14_reselection_keeps_writes_but_discards_old_feedback() {
    let dir = Sandbox::new();
    let (queue, jobs) = queue();
    let mut session = Session::default();
    let mut view = Popup::default();
    let first = session.begin();
    ready(&mut view, first, "bilingual", "双语的");
    view.favorite.membership = Membership::Absent;
    let old = view.submit_favorite(first, view.revision, &queue).unwrap();
    assert!(view.submit_favorite(first, view.revision, &queue).is_none());
    let second = session.begin();
    ready(&mut view, second, "take into account", "考虑到");
    view.favorite.membership = Membership::Absent;
    assert!(view.submit_favorite(first, view.revision, &queue).is_none());
    let new = view.submit_favorite(second, view.revision, &queue).unwrap();
    queue.close();
    serve(jobs, || Ok(dir.path().to_owned())).await;
    assert!(!view.favorite.finish(first, old.await.unwrap()));
    assert!(view.favorite.message.is_none());
    assert_eq!(view.favorite.pending, Some(second));
    view.reset(None, Source::Echo);
    assert!(!view.favorite.finish(second, new.await.unwrap()));
    assert!(view.favorite.message.is_none());

    let book = Vocabulary::open(dir.path().to_owned()).await.unwrap();
    assert_eq!(book.status().await.unwrap().count, 2);
    for (kind, original, definition) in [
        (EntryKind::Word, "bilingual", "双语的"),
        (EntryKind::Phrase, "take into account", "考虑到"),
    ] {
        let saved = book.get(kind, original.into()).await.unwrap().unwrap();
        assert_eq!(saved.record.definition, definition);
    }
    book.close().await.unwrap();
}

#[tokio::test]
async fn duplicate_keeps_original_and_failed_removal_can_retry() {
    let dir = Sandbox::new();
    let book = Vocabulary::open(dir.path().to_owned()).await.unwrap();
    let (queue, jobs) = queue();
    let mut view = Popup::default();
    let id = Session::default().begin();
    ready(&mut view, id, "RUN", "运转");
    let path = dir.path().to_owned();
    let worker = tokio::spawn(serve(jobs, move || Ok(path.clone())));
    operate(&mut view, &queue).await;
    assert_eq!(view.favorite.label(), "收藏");
    // 核对后另一窗口恰好保存同一条记录，仍应保留首次快照。
    let original = Record::from_entry(&sample_entry("跑"), SystemTime::UNIX_EPOCH).unwrap();
    let (number, added) = book.save(original.clone()).await.unwrap();
    assert!(added);
    let job = view.submit_favorite(id, view.revision, &queue).unwrap();
    let response = job.await.unwrap();
    assert_eq!(response, Ok(Outcome::Saved(number, false)));
    assert!(view.favorite.finish(id, response));
    assert_eq!(
        view.favorite.message.as_deref(),
        Some("已收藏，保留原有释义和时间")
    );
    assert!(
        book.get(EntryKind::Word, "run".into())
            .await
            .unwrap()
            .unwrap()
            .record
            == original
    );
    let (stopped, _) = super::queue();
    assert!(view.submit_favorite(id, view.revision, &stopped).is_none());
    assert!(view.favorite.failed);
    assert_eq!(view.favorite.label(), "取消收藏");
    let reply = view.submit_favorite(id, view.revision, &queue).unwrap();
    assert!(view.favorite.message.is_some());
    assert!(view.favorite.finish(id, reply.await.unwrap()));
    assert!(view.favorite.message.is_none());
    assert_eq!(view.favorite.label(), "收藏");
    assert!(!view.favorite.failed);
    assert_eq!(book.status().await.unwrap().count, 0);
    queue.close();
    worker.await.unwrap();
    book.close().await.unwrap();
}
