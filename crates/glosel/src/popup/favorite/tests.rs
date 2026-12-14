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
    view.reset(Some(id), Source::Dictionary);
    view.apply(Update::Dictionary(entry));
    assert!(view.favorite_target().is_none());
    view.apply(Update::End(Ok(())));
    assert_eq!(view.favorite_target(), Some(id));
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
    let old = view.submit_favorite(first, view.revision, &queue).unwrap();
    assert!(view.submit_favorite(first, view.revision, &queue).is_none());
    let second = session.begin();
    ready(&mut view, second, "take into account", "考虑到");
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
    let original = Record::from_entry(&sample_entry("跑"), SystemTime::UNIX_EPOCH).unwrap();
    let (number, added) = book.save(original.clone()).await.unwrap();
    assert!(added);
    let (queue, jobs) = queue();
    let mut view = Popup::default();
    let id = Session::default().begin();
    ready(&mut view, id, "RUN", "运转");
    let job = view.submit_favorite(id, view.revision, &queue).unwrap();
    let path = dir.path().to_owned();
    let worker = tokio::spawn(serve(jobs, move || Ok(path.clone())));
    let response = job.await.unwrap();
    assert_eq!(response, Ok(Outcome::Saved(number, false)));
    assert!(view.favorite.finish(id, response));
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
    assert_eq!(view.favorite.saved, Some(number));
    let reply = view.submit_favorite(id, view.revision, &queue).unwrap();
    assert!(view.favorite.finish(id, reply.await.unwrap()));
    assert_eq!(view.favorite.saved, None);
    assert!(!view.favorite.failed);
    assert_eq!(book.status().await.unwrap().count, 0);
    queue.close();
    worker.await.unwrap();
    book.close().await.unwrap();
}
