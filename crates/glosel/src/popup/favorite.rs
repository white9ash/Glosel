//! 完整词条只读核对收藏状态。只有用户点击才写入，窗口复用时丢弃旧回复。
use super::{BodyKind, DisplayMode, Palette, Popup};
use crate::ui::{TOOLBAR_BUTTON_SIZE, symbol, toolbar_icon};
use async_channel::{Receiver, Sender, TrySendError};
use glosel_core::{
    RequestId,
    dictionary::{DictionarySource, EntryKind},
    vocabulary::{Record, Vocabulary, VocabularyError as Error},
};
use gpui::{Animation, AnimationExt, Context, Div, Global, div, prelude::*, px};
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
    added: bool,
}

impl State {
    fn icon(&self) -> Option<(&'static str, &'static str)> {
        match self.membership {
            Membership::Unknown if !self.failed => None,
            Membership::Unknown => Some(("check-favorite", "\u{e72c}")),
            Membership::Absent => Some(("save-favorite", "\u{e734}")),
            Membership::Saved(_) => Some(("remove-favorite", "\u{e735}")),
        }
    }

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

    pub(super) fn feedback(&self, p: Palette) -> Option<Div> {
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
        self.added = matches!(result, Ok(Outcome::Saved(_, true)));
        self.message = match result {
            Ok(Outcome::Checked(number)) => {
                self.membership = number.map_or(Membership::Absent, Membership::Saved);
                None
            }
            Ok(Outcome::Saved(number, added)) => {
                self.membership = Membership::Saved(number);
                // 常规增删只切换星标。插入提示行会挤压正文并触发原生窗口缩放。
                (!added).then(|| "已收藏，保留原有释义和时间".into())
            }
            Ok(Outcome::Removed) => {
                self.membership = Membership::Absent;
                None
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
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let id = self.favorite_target()?;
        let queue = cx.try_global::<Queue>()?.clone();
        // 首次核对只占位，避免先闪出重试图标，也不让相邻按钮移位。
        let Some((key, glyph)) = self.favorite.icon() else {
            return Some(
                div()
                    .id("favorite-placeholder")
                    .flex_none()
                    .size(px(TOOLBAR_BUTTON_SIZE)),
            );
        };
        let revision = self.revision;
        let pending = self.favorite.pending.is_some();
        let label = self.favorite.label();
        let icon = if self.favorite.added {
            symbol(glyph)
                .with_animation(
                    "favorite-added",
                    Animation::new(std::time::Duration::from_millis(150)),
                    |star, t| star.text_size(px(16. + 3. * (t * std::f32::consts::PI).sin())),
                )
                .into_any_element()
        } else {
            symbol(glyph).into_any_element()
        };
        Some(
            toolbar_icon(p, key, icon, label)
                .when(
                    matches!(self.favorite.membership, Membership::Saved(_)),
                    |button| button.text_color(p.accent),
                )
                .when(!pending, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        this.run_favorite(id, revision, &queue, cx);
                    }))
                }),
        )
    }
}
