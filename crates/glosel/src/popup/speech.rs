//! 仅在一次点击后才创建播放线程。队列最多保留一次待播放请求。
use super::Popup;
use crate::speech_worker::{Settings, Source};
use async_channel::{Receiver, Sender, bounded};
use glosel_core::config::Speech;
use glosel_core::speech::{Action, Language, Request};
use glosel_platform::speech::SpeechError;
use gpui::{Context, Div, div, prelude::*};

type Outcome = Result<(), SpeechError>;
#[derive(Debug, PartialEq, Eq)]
enum Event {
    Source(Source),
    Done(Outcome),
}
struct Job(Request, Sender<Event>, u64);
pub(super) struct Player {
    queue: Sender<Option<Job>>,
    generation: u64,
}
pub(super) struct Pending(Receiver<Event>);

impl Drop for Pending {
    fn drop(&mut self) {
        // 收起、复用或销毁窗口时立即通知工作线程，不能依赖界面下一次轮询。
        self.0.close();
    }
}

impl Player {
    fn start(settings: Speech) -> Result<Self, SpeechError> {
        let (tx, rx) = bounded(1);
        std::thread::Builder::new()
            .name("glosel-speech".into())
            .spawn(move || {
                let mut playback = crate::speech_worker::Playback::default();
                serve(rx, |request, cancelled, report| {
                    playback.process(request, cancelled, settings, report)
                });
            })
            .map_err(|_| SpeechError::Unavailable)?;
        Ok(Self {
            queue: tx,
            generation: 0,
        })
    }

    fn submit(&self, request: Request) -> Result<Pending, SpeechError> {
        // 查找、所选来源、可选回退和终态各至多一次。
        let (tx, rx) = bounded(4);
        self.queue
            .force_send(Some(Job(request, tx, self.generation)))
            .map_err(|_| SpeechError::Unavailable)?;
        Ok(Pending(rx))
    }

    pub(super) fn release(&mut self) {
        // 若快速重开使新请求覆盖了队列中的释放指令，新请求仍携带新的会话编号。
        self.generation = self.generation.wrapping_add(1);
        let _ = self.queue.force_send(None);
    }
}

fn serve(
    rx: Receiver<Option<Job>>,
    mut speak: impl FnMut(Option<&Request>, &dyn Fn() -> bool, &dyn Fn(Source)) -> Outcome,
) {
    let mut generation = None;
    while let Ok(job) = rx.recv_blocking() {
        let Some(Job(request, response, next)) = job else {
            let _ = speak(None, &|| true, &|_| {});
            generation = None;
            continue;
        };
        if generation
            .replace(next)
            .is_some_and(|previous| previous != next)
        {
            let _ = speak(None, &|| true, &|_| {});
        }
        if !response.is_closed() {
            let started = std::time::Instant::now();
            tracing::debug!(target:"glosel_perf",stage="speech");
            let outcome = speak(Some(&request), &|| response.is_closed(), &|source| {
                let _ = response.try_send(Event::Source(source));
            });
            tracing::debug!(target:"glosel_perf",stage="speech_end",ok=outcome.is_ok(),cancelled=outcome==Err(SpeechError::Cancelled),elapsed_us=started.elapsed().as_micros());
            let _ = response.try_send(Event::Done(outcome));
        }
    }
}

fn speech_message(action: Action, language: &Language, error: SpeechError) -> String {
    if error != SpeechError::MissingVoice {
        return error.to_string();
    }
    let tag = match action {
        Action::British => "en-GB",
        Action::American => "en-US",
        Action::Read => language.tag(),
    };
    format!("缺少 {tag} 语音，请在 Windows 语言设置中添加")
}

impl Popup {
    // 有声专项复用按钮的请求校验和真实队列，提交前核实原文及外发权限。
    #[cfg(test)]
    pub(crate) fn play_sample(&mut self, action: Action, original: &str, cx: &mut Context<Self>) {
        let request = self
            .speech
            .as_ref()
            .unwrap()
            .request(self.id, action)
            .unwrap();
        assert_eq!(request.original.as_ref(), original);
        assert!(self.pending.is_none());
        if action == Action::Read {
            assert_eq!(request.access, glosel_core::speech::Access::LocalOnly);
            if self.entry.is_none() {
                assert!(!self.body().contains(original));
            }
        } else {
            assert_eq!(original, "apple");
        }
        self.speak(request, cx);
    }

    #[cfg(test)]
    pub(crate) fn sample_failed(&self) -> bool {
        self.speech_error.is_some()
    }

    // 每次点击独享回复通道，同一结果切换口音后，旧的停止按钮和异步回复都应失效。
    fn finish_speech(&mut self, result: &Receiver<Event>, error: Option<String>) -> bool {
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| p.0.same_channel(result))
        {
            return false;
        }
        self.pending = None;
        self.speech_error = error;
        self.revision += 1;
        true
    }

    fn speak(&mut self, request: Request, cx: &mut Context<Self>) {
        self.pending = None;
        self.speech_error = None;
        self.speech_source = None;
        let action = request.action;
        let language = request.language.clone();
        let pending = (|| {
            if self.player.is_none() {
                self.player = Some(Player::start(
                    cx.try_global::<Settings>().map(|s| s.0).unwrap_or_default(),
                )?);
            }
            self.player
                .as_ref()
                .ok_or(SpeechError::Unavailable)?
                .submit(request)
        })();
        match pending {
            Err(reason) => self.speech_error = Some(speech_message(action, &language, reason)),
            Ok(pending) => {
                let result = pending.0.clone();
                self.pending = Some(pending);
                cx.spawn(async move |this, cx| {
                    loop {
                        let event = result
                            .recv()
                            .await
                            .unwrap_or(Event::Done(Err(SpeechError::Unavailable)));
                        let done = matches!(event, Event::Done(_));
                        let _ = this.update(cx, |popup, cx| {
                            if !popup
                                .pending
                                .as_ref()
                                .is_some_and(|p| p.0.same_channel(&result))
                            {
                                return;
                            }
                            match event {
                                Event::Source(source) => {
                                    popup.speech_source = Some(source);
                                    popup.revision += 1;
                                }
                                Event::Done(outcome) => {
                                    let error =
                                        outcome.err().map(|e| speech_message(action, &language, e));
                                    popup.finish_speech(&result, error);
                                }
                            }
                            cx.notify();
                        });
                        if done {
                            break;
                        }
                    }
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
        if let Some(pending) = &self.pending {
            let result = pending.0.clone();
            bar = bar.child(
                div()
                    .id("stop-speech")
                    .cursor_pointer()
                    .text_color(p.accent)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.id == id && this.finish_speech(&result, None) {
                            this.speech_source = None;
                            if let Some(player) = &mut this.player {
                                player.release();
                            }
                            cx.notify();
                        }
                    }))
                    .child("停止"),
            );
        }
        let settings = cx.try_global::<Settings>().map(|s| s.0).unwrap_or_default();
        let label = match self.speech_source.as_ref() {
            Some(Source::Loading) => "查询词典录音…",
            Some(Source::Recording(credit)) => {
                let source = credit.source.clone();
                let terms = credit.terms.clone();
                bar = bar
                    .child(
                        div()
                            .id("speech-credit")
                            .text_xs()
                            .text_color(p.accent)
                            .cursor_pointer()
                            .child(format!("录音 · {}", credit.author))
                            .on_click(move |_, _, cx| cx.open_url(&source)),
                    )
                    .child(
                        div()
                            .id("speech-terms")
                            .text_xs()
                            .text_color(p.accent)
                            .cursor_pointer()
                            .child(credit.license.clone())
                            .on_click(move |_, _, cx| cx.open_url(&terms)),
                    );
                "Wikimedia Commons"
            }
            Some(Source::Piper) => "Piper 本地合成",
            Some(Source::System { fallback: true }) => "已回退系统合成",
            Some(Source::System { fallback: false }) => "系统合成",
            None => {
                let req = offer.actions().first().and_then(|a| offer.request(id, *a));
                match req {
                    Some(ref r)
                        if glosel_engine::pronunciation::eligible(r, settings.free_dictionary) =>
                    {
                        "联网查录音"
                    }
                    Some(ref r) if settings.piper && glosel_platform::speech::piper_eligible(r) => {
                        "Piper 本地合成"
                    }
                    _ => "系统合成",
                }
            }
        };
        Some(
            bar.child(div().text_xs().text_color(p.muted).child(label))
                .when_some(self.speech_error.clone(), |bar, reason| {
                    bar.child(div().text_xs().text_color(p.warn).child(reason))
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
    fn c11_selection_change_and_popup_drop_cancel_inflight_speech() {
        let mut session = Session::default();
        for change_selection in [true, false] {
            let id = session.begin();
            let offer = Offer::translation(
                id,
                "It works.",
                Language::parse("en").unwrap(),
                Access::LocalOnly,
            )
            .unwrap();
            let (queue, rx) = bounded(1);
            let player = Player {
                queue,
                generation: 0,
            };
            let pending = player
                .submit(offer.request(Some(id), Action::Read).unwrap())
                .unwrap();
            let old = pending.0.clone();
            let mut popup = Some(Popup {
                id: Some(id),
                player: Some(player),
                pending: Some(pending),
                ..Default::default()
            });
            // 在已经开始处理请求、尚未产生终态的时刻复用或销毁窗口。
            let mut calls = 0;
            serve(rx, |req, cancelled, report| {
                calls += 1;
                assert_eq!(req.unwrap().id, id);
                assert!(!cancelled());
                let mut view = popup.take().unwrap();
                if change_selection {
                    view.reset(Some(session.begin()), super::super::Source::Fixture);
                    assert!(cancelled());
                    assert!(!view.finish_speech(&old, Some("迟到错误".into())));
                    assert!(view.speech_error.is_none());
                }
                drop(view);
                assert!(cancelled());
                report(Source::Piper);
                Err(SpeechError::Cancelled)
            });
            assert_eq!(calls, 1);
            assert!(old.is_closed() && old.is_empty());
        }
    }

    #[test]
    fn b09_reopening_before_release_is_consumed_still_drops_audio() {
        let id = Session::default().begin();
        let offer = Offer::translation(
            id,
            "test",
            Language::parse("en").unwrap(),
            Access::LocalOnly,
        )
        .unwrap();
        let (tx, rx) = bounded(1);
        let mut player = Some(Player {
            queue: tx,
            generation: 0,
        });
        let mut pending = player
            .as_ref()
            .unwrap()
            .submit(offer.request(Some(id), Action::Read).unwrap())
            .unwrap();
        let mut events = Vec::new();
        serve(rx, |req, _, _| {
            events.push(req.is_some());
            if let Some(mut queue) = player.take() {
                queue.release();
                pending = queue
                    .submit(offer.request(Some(id), Action::Read).unwrap())
                    .unwrap();
            }
            Ok(())
        });
        assert_eq!(events, [true, false, true]);
        assert_eq!(pending.0.try_recv(), Ok(Event::Done(Ok(()))));
    }

    #[test]
    fn b09_old_speech_cannot_stop_or_overwrite_a_new_accent() {
        let language = Language::parse("en").unwrap();
        let missing = |action| speech_message(action, &language, SpeechError::MissingVoice);
        assert!(missing(Action::British).contains("en-GB"));
        assert!(missing(Action::American).contains("en-US"));
        assert!(missing(Action::Read).contains(" en "));
        let mut popup = Popup::default();
        let (tx, first) = bounded(1);
        let (next, second) = bounded(1);
        popup.pending = Some(Pending(first.clone()));
        popup.pending = Some(Pending(second.clone()));
        assert!(tx.is_closed());
        assert!(!popup.finish_speech(&first, None));
        assert!(!popup.finish_speech(&first, Some(missing(Action::British))));
        assert!(!next.is_closed());
        assert!(popup.finish_speech(&second, Some(missing(Action::American))));
        assert_eq!(popup.speech_error, Some(missing(Action::American)));
        let (tx, stale) = bounded(1);
        popup.pending = Some(Pending(stale.clone()));
        popup.reset(None, super::super::Source::Echo);
        assert!(tx.is_closed());
        assert!(!popup.finish_speech(&stale, Some(missing(Action::British))));
        assert!(popup.speech_error.is_none());
    }

    #[test]
    fn hiding_replaces_queued_speech_with_release() {
        let (tx, rx) = bounded(1);
        let mut player = Player {
            queue: tx,
            generation: 0,
        };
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
        serve(rx, |request, _, _| {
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
        let player = Player {
            queue: tx,
            generation: 0,
        };
        let (started, ready) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let limit = Duration::from_secs(3);
        let worker = std::thread::spawn(move || {
            let mut count = 0;
            serve(rx, |req, cancelled, _| {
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
        assert_eq!(third.0.try_recv().unwrap(), Event::Done(Ok(())));
    }
}
