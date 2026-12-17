//! 仅在一次点击后才创建播放线程。队列最多保留一次待播放请求。
mod speaker;
use super::{Palette, Popup};
use crate::speech_worker::{Settings, Source};
use crate::ui::{ActionHint, action_icon};
use async_channel::{Receiver, Sender, bounded};
use glosel_core::config::Speech;
use glosel_core::dictionary::Phonetics;
use glosel_core::speech::{Action, Language, Request};
use glosel_platform::speech::SpeechError;
use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px, rems};
use std::time::Duration;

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
pub(super) struct Pending(Receiver<Event>, Action);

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
        let action = request.action;
        self.queue
            .force_send(Some(Job(request, tx, self.generation)))
            .map_err(|_| SpeechError::Unavailable)?;
        Ok(Pending(rx, action))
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

// 通用音标由词头单独展示，绝不复制到两个口音按钮上。
fn accent_label(action: Action, sounds: &Phonetics) -> (&'static str, Option<&str>) {
    let (short, full, ipa) = match action {
        Action::British => ("英", "英式", &sounds.british),
        Action::American => ("美", "美式", &sounds.american),
        Action::Read => return ("朗读原文", None),
    };
    match ipa {
        Some(sound) => (short, Some(sound)),
        None => (full, None),
    }
}

fn readings(sound: &str) -> (&str, Vec<&str>) {
    // IPA 库用逗号加空格分隔读音。ECDICT 中单独的逗号可能是次重音。
    let mut parts = sound.split(", ").map(str::trim).filter(|s| !s.is_empty());
    (parts.next().unwrap_or_default(), parts.collect())
}

pub(super) fn phonetic_label(
    p: Palette,
    prefix: &'static str,
    sound: &str,
    revision: u64,
) -> Stateful<Div> {
    let (first, others) = readings(sound);
    let row = div()
        .id((prefix, revision))
        .flex()
        .min_w_0()
        .items_center()
        .gap_1()
        .child(div().min_w_0().child(format!("{prefix}/{first}/")));
    if others.is_empty() {
        return row;
    }
    let hint = SharedString::from(format!("/{}/", others.join("/\n/")));
    row.child(
        div()
            .flex_none()
            .rounded(px(4.))
            .px_1()
            .line_height(px(16.))
            .text_xs()
            .text_color(p.accent)
            .bg(p.highlight)
            .child(format!("+{}", others.len())),
    )
    .tooltip(move |_, cx| cx.new(|_| ActionHint(p, hint.clone())).into())
    .tooltip_show_delay(Duration::from_millis(150))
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

    // 只允许当前通道结束播放，切换口音后迟到的点击和异步回复都应失效。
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

    fn stop_speech(&mut self, result: &Receiver<Event>) -> bool {
        if !self.finish_speech(result, None) {
            return false;
        }
        self.speech_source = None;
        if let Some(player) = &mut self.player {
            player.release();
        }
        true
    }

    fn active_speech(&self, action: Action) -> Option<&Receiver<Event>> {
        self.pending
            .as_ref()
            .filter(|p| p.1 == action)
            .map(|p| &p.0)
    }

    fn playing(&self, action: Action) -> bool {
        self.active_speech(action).is_some()
            && !matches!(self.speech_source, None | Some(Source::Loading))
    }

    pub(super) fn speech_bar(&self, bar: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = self.id;
        let embedded = self.saved.is_some();
        let mut bar = bar
            .flex()
            .items_center()
            .flex_wrap()
            .flex_none()
            .gap_x_2()
            .when(embedded, |bar| bar.gap_x(px(8.)))
            .gap_y_1()
            .text_sm();
        let Some(offer) = self.speech.as_ref() else {
            return bar;
        };
        for &action in offer.actions() {
            let (key, label, stop_label) = match action {
                Action::American => ("speak-us", "美式发音", "停止美式发音"),
                Action::British => ("speak-gb", "英式发音", "停止英式发音"),
                Action::Read => ("speak-original", "朗读原文", "停止朗读"),
            };
            let current = self.active_speech(action).cloned();
            let active = current.is_some();
            let mut button = action_icon(
                p,
                key,
                speaker::icon(p.accent, self.playing(action)),
                if active { stop_label } else { label },
            )
            .text_color(p.accent)
            .max_w_full();
            let sounds = self
                .entry
                .as_ref()
                .map(|e| &e.phonetics)
                .or_else(|| self.saved.as_ref().map(|s| &s.sounds));
            if let Some(sounds) = sounds.filter(|_| self.is_word()) {
                let (accent, ipa) = accent_label(action, sounds);
                let size = rems(if embedded { 0.9375 } else { 0.875 });
                button = button
                    .when(!embedded, |b| b.bg(p.tint).rounded(px(6.)))
                    .when(embedded, |b| b.text_size(size))
                    .flex_row_reverse()
                    .gap(px(6.))
                    .when_some(ipa, |button, ipa| {
                        button.child(
                            phonetic_label(p, "", ipa, self.revision)
                                .text_size(size)
                                .text_color(p.text),
                        )
                    })
                    .child(div().flex_none().child(accent));
            } else {
                button = button.child(label);
            }
            // 生词本中整组音标都可点击。各状态保留相同边框，防止播放时挤动相邻按钮。
            let hover = match (active, embedded) {
                (true, _) => p.highlight,
                (false, true) => p.accent.opacity(0.13),
                (false, false) => p.hover,
            };
            button = button.when(embedded, |b| {
                b.min_h(px(30.))
                    .px(px(7.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.accent.opacity(if active { 1. } else { 0.32 }))
                    .bg(p.tint)
            });
            bar = bar.child(
                button
                    .hover(move |s| {
                        let s = s.bg(hover);
                        if embedded {
                            s.border_color(p.accent)
                        } else {
                            s
                        }
                    })
                    .when(active, |b| b.bg(p.highlight))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.id != id {
                            return;
                        }
                        if let Some(result) = &current {
                            if this.stop_speech(result) {
                                cx.notify();
                            }
                        } else if let Some(request) = this
                            .speech
                            .as_ref()
                            .and_then(|s| s.request(this.id, action))
                        {
                            this.speak(request, cx);
                        }
                    })),
            );
        }
        if embedded && self.speech_source.is_none() && self.speech_error.is_none() {
            return bar;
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
        bar.child(
            div()
                .flex_grow(1.)
                .text_right()
                .text_xs()
                .text_color(p.muted)
                .child(label),
        )
        .when_some(self.speech_error.clone(), |bar, reason| {
            bar.child(div().text_xs().text_color(p.warn).child(reason))
        })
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
    fn readings_keep_source_order_and_count_only_alternatives() {
        assert_eq!(
            readings("ˈskɛdʒuɫ, ˈskɛdʒʊɫ"),
            ("ˈskɛdʒuɫ", vec!["ˈskɛdʒʊɫ"])
        );
        assert_eq!(
            readings("ˈɹɛkɝd, ɹəˈkɔɹd, ɹɪˈkɔɹd"),
            ("ˈɹɛkɝd", vec!["ɹəˈkɔɹd", "ɹɪˈkɔɹd"])
        );
        assert_eq!(readings(",eɪ bi: 'si:"), (",eɪ bi: 'si:", vec![]));
        assert_eq!(readings("'ei,bɔm"), ("'ei,bɔm", vec![]));
        assert_eq!(readings(" rʌn,  "), ("rʌn", vec![]));
    }

    #[test]
    fn accent_groups_only_use_their_own_phonetics() {
        let mut sounds = Phonetics {
            general: Some("test".into()),
            ..Default::default()
        };
        assert_eq!(accent_label(Action::British, &sounds), ("英式", None));
        assert_eq!(accent_label(Action::American, &sounds), ("美式", None));
        sounds.british = Some("ədˈvɑːns".into());
        assert_eq!(
            accent_label(Action::British, &sounds),
            ("英", Some("ədˈvɑːns"))
        );
        assert_eq!(accent_label(Action::American, &sounds), ("美式", None));
        sounds.american = Some("ədˈvæns".into());
        assert_eq!(
            accent_label(Action::American, &sounds),
            ("美", Some("ədˈvæns"))
        );
        assert_eq!(accent_label(Action::Read, &sounds), ("朗读原文", None));
    }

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
    fn speaker_only_animates_for_the_current_playback_source() {
        let mut popup = Popup::default();
        let (tx, result) = bounded(1);
        popup.pending = Some(Pending(result.clone(), Action::British));
        assert!(!popup.playing(Action::British));
        popup.speech_source = Some(Source::Loading);
        assert!(!popup.playing(Action::British));
        popup.speech_source = Some(Source::System { fallback: true });
        assert!(popup.playing(Action::British));
        assert!(!popup.playing(Action::American));
        assert!(popup.finish_speech(&result, None));
        assert!(tx.is_closed());
        assert!(!popup.playing(Action::British));
        assert!(popup.speech_source.is_some());
    }

    #[test]
    fn clicking_active_read_button_cancels_and_releases_playback() {
        let (queue, jobs) = bounded(1);
        let (tx, result) = bounded(1);
        let mut popup = Popup {
            pending: Some(Pending(result.clone(), Action::Read)),
            speech_source: Some(Source::Piper),
            player: Some(Player {
                queue,
                generation: 0,
            }),
            ..Default::default()
        };
        assert!(popup.playing(Action::Read));
        let current = popup.active_speech(Action::Read).unwrap().clone();
        assert!(popup.stop_speech(&current));
        assert!(tx.is_closed());
        assert!(jobs.try_recv().unwrap().is_none());
        assert!(!popup.playing(Action::Read));
        assert!(popup.speech_source.is_none());
        assert!(!popup.finish_speech(&result, Some("迟到错误".into())));
        assert!(popup.speech_error.is_none());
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
        popup.pending = Some(Pending(first.clone(), Action::British));
        popup.pending = Some(Pending(second.clone(), Action::American));
        assert!(tx.is_closed());
        popup.speech_source = Some(Source::System { fallback: false });
        assert!(!popup.stop_speech(&first));
        assert!(!popup.playing(Action::British));
        assert!(popup.playing(Action::American));
        assert!(!popup.finish_speech(&first, Some(missing(Action::British))));
        assert!(!next.is_closed());
        assert!(popup.finish_speech(&second, Some(missing(Action::American))));
        assert!(!popup.playing(Action::American));
        assert_eq!(popup.speech_error, Some(missing(Action::American)));
        let (tx, stale) = bounded(1);
        popup.pending = Some(Pending(stale.clone(), Action::British));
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
