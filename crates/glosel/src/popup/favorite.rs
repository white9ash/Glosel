//! 完整词条只读核对收藏状态。只有用户点击才写入，窗口复用时丢弃旧回复。
use super::{BodyKind, DisplayMode, Flyout, Popup, toolbar_button};
use async_channel::{Receiver, Sender, TrySendError};
use glosel_core::{
    RequestId,
    dictionary::{DictionarySource, EntryKind},
    vocabulary::{Record, Vocabulary, VocabularyError as Error},
};
use gpui::{Context, Div, Global, div, prelude::*};
use std::{io, path::PathBuf, time::SystemTime};
use tokio::sync::oneshot;

#[cfg(test)]
mod tests;

enum Change {
    Check(EntryKind, String),
    Save(Record),
    Remove(i64),
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Checked(Option<i64>),
    Saved(i64, bool),
    Removed,
}

type Reply = Result<Outcome, Error>;
pub(crate) struct Job(Change, oneshot::Sender<Reply>);

#[derive(Clone)]
pub(crate) struct Queue(Sender<Job>);
impl Global for Queue {}

pub(crate) fn queue() -> (Queue, Receiver<Job>) {
    let (tx, rx) = async_channel::bounded(16);
    (Queue(tx), rx)
}

impl Queue {
    pub(crate) fn close(&self) {
        self.0.close();
    }

    fn submit(&self, change: Change) -> Result<oneshot::Receiver<Reply>, Error> {
        let (tx, rx) = oneshot::channel();
        self.0.try_send(Job(change, tx)).map_err(|err| match err {
            TrySendError::Full(_) => Error::Busy,
            TrySendError::Closed(_) => Error::Stopped,
        })?;
        Ok(rx)
    }
}

async fn writable<'a>(
    connection: &'a mut Option<Vocabulary>,
    directory: &impl Fn() -> io::Result<PathBuf>,
) -> Result<&'a Vocabulary, Error> {
    Ok(match connection {
        Some(book) => book,
        None => {
            connection.insert(Vocabulary::open(directory().map_err(|_| Error::Storage)?).await?)
        }
    })
}

pub(crate) async fn serve(rx: Receiver<Job>, directory: impl Fn() -> io::Result<PathBuf>) {
    let mut connection = None;
    while let Ok(Job(change, reply)) = rx.recv().await {
        // 与增删共用队列，快速改选回来时，先前提交的收藏已完成。
        let result = async {
            match change {
                Change::Check(kind, original) => {
                    let path = directory().map_err(|_| Error::Storage)?;
                    Vocabulary::existing_id(path, kind, original)
                        .await
                        .map(Outcome::Checked)
                }
                Change::Save(record) => writable(&mut connection, &directory)
                    .await?
                    .save(record)
                    .await
                    .map(|(id, added)| Outcome::Saved(id, added)),
                Change::Remove(id) => writable(&mut connection, &directory)
                    .await?
                    .remove(id)
                    .await
                    .map(|_| Outcome::Removed),
            }
        }
        .await;
        // 下次操作重新打开，允许用户修复只读权限或替换异常文件。
        if result.is_err()
            && let Some(book) = connection.take()
        {
            let _ = book.close().await;
        }
        let _ = reply.send(result);
    }
    if let Some(book) = connection {
        let _ = book.close().await;
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Membership {
    #[default]
    Unknown,
    Absent,
    Saved(i64),
}

#[derive(Default)]
pub(super) struct State {
    membership: Membership,
    pending: Option<RequestId>,
    message: Option<String>,
    failed: bool,
}

impl State {
    fn label(&self) -> &'static str {
        match (self.membership, self.pending.is_some()) {
            (Membership::Unknown, true) => "核对中…",
            (Membership::Unknown, false) => "重试核对",
            (Membership::Absent, false) => "收藏",
            (Membership::Absent, true) => "收藏中…",
            (Membership::Saved(_), false) => "取消收藏",
            (Membership::Saved(_), true) => "移除中…",
        }
    }

    pub(super) fn feedback(&self, p: Flyout) -> Option<Div> {
        let text = self.message.clone()?;
        Some(
            div()
                .flex_none()
                .px_4()
                .pt_1()
                .text_xs()
                .text_color(if self.failed { p.warn } else { p.accent })
                .child(text),
        )
    }

    fn finish(&mut self, id: RequestId, result: Reply) -> bool {
        if self.pending != Some(id) {
            return false;
        }
        self.pending = None;
        self.failed = result.is_err();
        self.message = match result {
            Ok(Outcome::Checked(number)) => {
                self.membership = number.map_or(Membership::Absent, Membership::Saved);
                None
            }
            Ok(Outcome::Saved(number, added)) => {
                self.membership = Membership::Saved(number);
                Some(
                    if added {
                        "已加入生词本"
                    } else {
                        "已收藏，保留原有释义和时间"
                    }
                    .into(),
                )
            }
            Ok(Outcome::Removed) => {
                self.membership = Membership::Absent;
                Some("已从生词本移除".into())
            }
            Err(error) => Some(error.to_string()),
        };
        true
    }
}

impl Popup {
    fn favorite_target(&self) -> Option<RequestId> {
        if matches!(self.mode, DisplayMode::Ready(BodyKind::Entry(_)))
            && self.entry.as_ref()?.source == DictionarySource::Ecdict
        {
            self.id
        } else {
            None
        }
    }

    fn submit_favorite(
        &mut self,
        id: RequestId,
        revision: u64,
        queue: &Queue,
    ) -> Option<oneshot::Receiver<Reply>> {
        if self.favorite_target() != Some(id)
            || self.revision != revision
            || self.favorite.pending.is_some()
        {
            return None;
        }
        let entry = self.entry.as_deref()?;
        let change = match self.favorite.membership {
            Membership::Unknown => Ok(Change::Check(entry.kind(), entry.original.clone())),
            Membership::Saved(number) => Ok(Change::Remove(number)),
            Membership::Absent => Record::from_entry(entry, SystemTime::now()).map(Change::Save),
        };
        self.revision += 1;
        self.favorite.pending = Some(id);
        self.favorite.message = None;
        match change.and_then(|change| queue.submit(change)) {
            Ok(rx) => Some(rx),
            Err(error) => {
                self.favorite.finish(id, Err(error));
                None
            }
        }
    }

    pub(crate) fn check_favorite(&mut self, cx: &mut Context<Self>) {
        if self.favorite.membership == Membership::Unknown
            && let Some(id) = self.favorite_target()
            && let Some(queue) = cx.try_global::<Queue>().cloned()
        {
            self.run_favorite(id, self.revision, &queue, cx);
        }
    }

    fn run_favorite(
        &mut self,
        id: RequestId,
        revision: u64,
        queue: &Queue,
        cx: &mut Context<Self>,
    ) {
        let reply = self.submit_favorite(id, revision, queue);
        cx.notify();
        if let Some(reply) = reply {
            cx.spawn(async move |this, cx| {
                let result = reply.await.unwrap_or(Err(Error::Stopped));
                let _ = this.update(cx, |popup, cx| {
                    if popup.favorite.finish(id, result) {
                        popup.revision += 1;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn favorite_button(
        &self,
        p: Flyout,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let id = self.favorite_target()?;
        let queue = cx.try_global::<Queue>()?.clone();
        let revision = self.revision;
        let pending = self.favorite.pending.is_some();
        let label = self.favorite.label();
        let (key, glyph) = match self.favorite.membership {
            Membership::Unknown => ("check-favorite", "\u{e72c}"),
            Membership::Absent => ("save-favorite", "\u{e734}"),
            Membership::Saved(_) => ("remove-favorite", "\u{e735}"),
        };
        Some(
            toolbar_button(p, key, glyph, label)
                .when(
                    matches!(self.favorite.membership, Membership::Saved(_)),
                    |button| button.text_color(p.accent),
                )
                .when(pending, |button| {
                    button.cursor(gpui::CursorStyle::Arrow).text_color(p.muted)
                })
                .when(!pending, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        this.run_favorite(id, revision, &queue, cx);
                    }))
                }),
        )
    }
}
