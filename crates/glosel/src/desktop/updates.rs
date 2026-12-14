//! 合并已排队的相邻片段，避免逐字更新窗口。控制事件保序，首段不等待下一段。
use glosel_core::{Event, Update};
use tokio::sync::mpsc::UnboundedReceiver;

const MAX_PARTS: usize = 64;
const MAX_BYTES: usize = 16 * 1024;

pub(super) struct Updates {
    rx: UnboundedReceiver<Event>,
    pending: Option<Event>,
}

impl Updates {
    pub(super) fn new(rx: UnboundedReceiver<Event>) -> Self {
        Self { rx, pending: None }
    }

    pub(super) async fn recv(&mut self) -> Option<Event> {
        let mut event = match self.pending.take() {
            Some(event) => event,
            None => self.rx.recv().await?,
        };
        let attempt = event.attempt();
        if let Update::Chunk(text) = &mut event.1 {
            // 限制单次处理量，下一轮优先消费关闭、改选等命令。
            for _ in 1..MAX_PARTS {
                if text.len() >= MAX_BYTES {
                    break;
                }
                let Ok(next) = self.rx.try_recv() else { break };
                if next.0 == event.0
                    && next.attempt() == attempt
                    && let Update::Chunk(part) = &next.1
                    && text.len() + part.len() <= MAX_BYTES
                {
                    text.push_str(part);
                } else {
                    self.pending = Some(next);
                    break;
                }
            }
        }
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::Session;
    use tokio::sync::mpsc::unbounded_channel;

    #[tokio::test]
    async fn b11_bursts_preserve_text_and_never_merge_across_boundaries() {
        let mut session = Session::default();
        let a = session.begin();
        let b = session.begin();
        let (tx, rx) = unbounded_channel();
        let mut updates = Updates::new(rx);
        let send = |id, update| tx.send(Event::local(id, update)).unwrap();
        for text in ["中", " ", "👋", "\n文"] {
            send(a, Update::Chunk(text.into()));
        }
        send(a, Update::Reset);
        send(a, Update::Chunk("第二项".into()));
        for _ in 0..=MAX_PARTS {
            send(b, Update::Chunk("新".into()));
        }
        send(b, Update::Chunk("a".repeat(MAX_BYTES)));
        send(b, Update::End(Ok(())));
        drop(tx);
        for (id, update) in [
            (a, Update::Chunk("中 👋\n文".into())),
            (a, Update::Reset),
            (a, Update::Chunk("第二项".into())),
            (b, Update::Chunk("新".repeat(MAX_PARTS))),
            (b, Update::Chunk("新".into())),
            (b, Update::Chunk("a".repeat(MAX_BYTES))),
            (b, Update::End(Ok(()))),
        ] {
            let actual = updates.recv().await.unwrap();
            assert_eq!((actual.0, actual.1), (id, update));
        }
        assert!(updates.recv().await.is_none());
    }
}
