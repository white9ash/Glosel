//! 只有用户点击才提交快照。窗口复用时丢弃旧反馈，不取消用户已经确认的写入。
use super::{BodyKind, DisplayMode, Popup};
use async_channel::{Receiver, Sender, TrySendError};
use glosel_core::{
    RequestId,
    dictionary::DictionarySource,
    vocabulary::{Record, Vocabulary, VocabularyError as Error},
};
use gpui::{Context, Div, Global, div, prelude::*};
use std::{io, path::PathBuf, time::SystemTime};
use tokio::sync::oneshot;

#[cfg(test)]
mod tests;

enum Change {
    Save(Record),
    Remove(i64),
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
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

pub(crate) async fn serve(rx: Receiver<Job>, directory: impl Fn() -> io::Result<PathBuf>) {
    let mut connection = None;
    while let Ok(Job(change, reply)) = rx.recv().await {
        let result = async {
            let book = match &connection {
                Some(book) => book,
                None => connection
                    .insert(Vocabulary::open(directory().map_err(|_| Error::Storage)?).await?),
            };
            match change {
                Change::Save(record) => book
                    .save(record)
                    .await
                    .map(|(id, added)| Outcome::Saved(id, added)),
                Change::Remove(id) => book.remove(id).await.map(|_| Outcome::Removed),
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

#[derive(Default)]
pub(super) struct State {
    saved: Option<i64>,
    pending: Option<RequestId>,
    message: Option<String>,
    failed: bool,
}

impl State {
    pub(super) fn feedback(&self, p: crate::theme::Palette) -> Option<Div> {
        let text = self.message.clone()?;
        Some(
            div()
                .flex_none()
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
        self.message = Some(match result {
            Ok(Outcome::Saved(number, added)) => {
                self.saved = Some(number);
                if added {
                    "已加入生词本"
                } else {
                    "已收藏，保留原有释义和时间"
                }
                .into()
            }
            Ok(Outcome::Removed) => {
                self.saved = None;
                "已从生词本移除".into()
            }
            Err(error) => error.to_string(),
        });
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
        let change = match self.favorite.saved {
            Some(number) => Ok(Change::Remove(number)),
            None => Record::from_entry(self.entry.as_deref()?, SystemTime::now()).map(Change::Save),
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

    pub(super) fn favorite_button(
        &self,
        p: crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let id = self.favorite_target()?;
        let queue = cx.try_global::<Queue>()?.clone();
        let revision = self.revision;
        let pending = self.favorite.pending.is_some();
        let saved = self.favorite.saved.is_some();
        let label = match (saved, pending) {
            (false, false) => "收藏",
            (false, true) => "收藏中…",
            (true, false) => "取消收藏",
            (true, true) => "移除中…",
        };
        Some(
            div()
                .id(if saved {
                    "remove-favorite"
                } else {
                    "save-favorite"
                })
                .mr_1()
                .px_2()
                .py_1()
                .rounded_md()
                .text_sm()
                .bg(p.favorite)
                .text_color(p.warn)
                .when(!pending, |button| {
                    button
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.favorite_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let reply = this.submit_favorite(id, revision, &queue);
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
                        }))
                })
                .child(label),
        )
    }
}
