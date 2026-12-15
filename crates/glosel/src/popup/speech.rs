//! 仅在一次点击后才创建播放线程。队列最多保留一次待播放请求。
use super::Popup;
use async_channel::{Receiver, Sender, bounded};
use glosel_core::speech::{Action, Request};
use glosel_platform::speech::SpeechError;
use gpui::{Context, Div, div, prelude::*};

type Outcome = Result<(), SpeechError>;
struct Job(Request, Sender<Outcome>);
pub(super) struct Player(Sender<Option<Job>>);
pub(super) struct Pending(Receiver<Outcome>);

impl Drop for Pending {
    fn drop(&mut self) {
        // 收起、复用或销毁窗口时立即通知工作线程，不能依赖界面下一次轮询。
        self.0.close();
    }
}

impl Player {
    fn start() -> Result<Self, SpeechError> {
        let (tx, rx) = bounded(1);
        std::thread::Builder::new()
            .name("glosel-speech".into())
            .spawn(move || {
                let mut playback = crate::speech_worker::Playback::default();
                serve(rx, |request, cancelled| {
                    playback.process(request, cancelled)
                });
            })
            .map_err(|_| SpeechError::Unavailable)?;
        Ok(Self(tx))
    }

    fn submit(&self, request: Request) -> Result<Pending, SpeechError> {
        let (tx, rx) = bounded(1);
        self.0
            .force_send(Some(Job(request, tx)))
            .map_err(|_| SpeechError::Unavailable)?;
        Ok(Pending(rx))
    }

    pub(super) fn release(&self) {
        let _ = self.0.force_send(None);
    }
}

fn serve(
    rx: Receiver<Option<Job>>,
    mut speak: impl FnMut(Option<&Request>, &dyn Fn() -> bool) -> Outcome,
) {
    while let Ok(job) = rx.recv_blocking() {
        let Some(Job(request, response)) = job else {
            let _ = speak(None, &|| true);
            continue;
        };
        if !response.is_closed() {
            let started = std::time::Instant::now();
            tracing::debug!(target:"glosel_perf",stage="speech");
            let outcome = speak(Some(&request), &|| response.is_closed());
            tracing::debug!(target:"glosel_perf",stage="speech_end",ok=outcome.is_ok(),cancelled=outcome==Err(SpeechError::Cancelled),elapsed_us=started.elapsed().as_micros());
            let _ = response.try_send(outcome);
        }
    }
}

impl Popup {
    fn speak(&mut self, request: Request, cx: &mut Context<Self>) {
        self.pending = None;
        self.speech_error = None;
        let pending = (|| {
            if self.player.is_none() {
                self.player = Some(Player::start()?);
            }
            self.player
                .as_ref()
                .ok_or(SpeechError::Unavailable)?
                .submit(request)
        })();
        match pending {
            Err(reason) => self.speech_error = Some(reason),
            Ok(pending) => {
                let result = pending.0.clone();
                self.pending = Some(pending);
                cx.spawn(async move |this, cx| {
                    let outcome = result.recv().await.unwrap_or(Err(SpeechError::Unavailable));
                    let _ = this.update(cx, |popup, cx| {
                        // 同一结果上切换口音也会创建独立的回复通道。
                        if popup
                            .pending
                            .as_ref()
                            .is_some_and(|p| p.0.same_channel(&result))
                        {
                            popup.pending = None;
                            popup.speech_error = outcome.err();
                            popup.revision += 1;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        self.revision += 1;
        cx.notify();
    }

    pub(super) fn speech_bar(
        &self,
        p: crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let offer = self.speech.as_ref()?;
        let id = self.id;
        let mut bar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .flex_none()
            .pt_2()
            .gap_2()
            .text_sm();
        for &action in offer.actions() {
            let (key, label) = match action {
                Action::American => ("speak-us", "美式"),
                Action::British => ("speak-gb", "英式"),
                Action::Read => ("speak-original", "朗读原文"),
            };
            bar = bar.child(
                div()
                    .id(key)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(p.tint)
                    .text_color(p.accent)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.id == id
                            && let Some(request) = this
                                .speech
                                .as_ref()
                                .and_then(|s| s.request(this.id, action))
                        {
                            this.speak(request, cx);
                        }
                    }))
                    .child(label),
            );
        }
        if self.pending.is_some() {
            bar = bar.child(
                div()
                    .id("stop-speech")
                    .cursor_pointer()
                    .text_color(p.accent)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.id == id {
                            this.pending = None;
                            this.revision += 1;
                            cx.notify();
                        }
                    }))
                    .child("停止"),
            );
        }
        Some(
            bar.child(div().text_xs().text_color(p.muted).child("系统合成"))
                .when_some(self.speech_error, |bar, reason| {
                    bar.child(div().text_xs().text_color(p.warn).child(reason.to_string()))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::{
        Session,
        speech::{Access, Language, Offer},
    };
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn hiding_replaces_queued_speech_with_release() {
        let (tx, rx) = bounded(1);
        let player = Player(tx);
        let id = Session::default().begin();
        let request = Offer::translation(
            id,
            "test",
            Language::parse("en").unwrap(),
            Access::LocalOnly,
        )
        .unwrap()
        .request(Some(id), Action::Read)
        .unwrap();
        let pending = player.submit(request).unwrap();
        player.release();
        assert!(pending.0.is_closed());
        drop(player);
        let mut released = false;
        serve(rx, |request, _| {
            assert!(request.is_none());
            released = true;
            Ok(())
        });
        assert!(released);
    }

    #[test]
    fn cancellation_stops_current_and_only_the_latest_queued_request_is_played() {
        let id = Session::default().begin();
        let request = |text: &str| {
            Offer::translation(id, text, Language::parse("en").unwrap(), Access::LocalOnly)
                .unwrap()
                .request(Some(id), Action::Read)
                .unwrap()
        };
        let (tx, rx) = bounded(1);
        let player = Player(tx);
        let (started, ready) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let limit = Duration::from_secs(3);
        let worker = std::thread::spawn(move || {
            let mut count = 0;
            serve(rx, |req, cancelled| {
                count += 1;
                if count == 1 {
                    started.send(()).unwrap();
                    wait.recv_timeout(limit).unwrap();
                    assert!(cancelled());
                    Err(SpeechError::Cancelled)
                } else {
                    assert_eq!(&*req.unwrap().original, "third");
                    assert!(!cancelled());
                    started.send(()).unwrap();
                    Ok(())
                }
            });
            count
        });
        let first = player.submit(request("first")).unwrap();
        ready.recv_timeout(limit).unwrap();
        drop(first);
        drop(player.submit(request("second")).unwrap());
        let third = player.submit(request("third")).unwrap();
        go.send(()).unwrap();
        ready.recv_timeout(limit).unwrap();
        drop(player);
        assert_eq!(worker.join().unwrap(), 2);
        assert_eq!(third.0.try_recv().unwrap(), Ok(()));
    }
}
