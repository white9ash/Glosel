//! Windows 系统语音。仅在后台线程按需枚举音色、合成和播放，不访问在线服务。
mod cache;
mod piper;
mod sapi;
use cache::{Audio, AudioCache, Key};
use glosel_core::speech::{Action, Language, Request};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        Core::MediaSource,
        Playback::MediaPlayer,
        SpeechSynthesis::{SpeechSynthesizer, VoiceInformation},
    },
    Storage::Streams::IRandomAccessStream,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Interface},
};
use windows_future::AsyncStatus;

const STEP: Duration = Duration::from_millis(15);

/// 固定的错误类别，系统错误、文本和音频不向上透传。
#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum SpeechError {
    /// 没有匹配当前语言或指定口音的音色。
    #[error("未安装匹配的 Windows 语音，请在系统语言设置中添加")]
    MissingVoice,
    /// 系统组件或音频设备不可用。
    #[error("系统语音不可用，请检查音色和播放设备")]
    Unavailable,
    /// 合成或播放超时。
    #[error("系统语音超时")]
    Timeout,
    /// 请求已失效。
    #[error("已停止")]
    Cancelled,
}

impl From<windows::core::Error> for SpeechError {
    fn from(_: windows::core::Error) -> Self {
        Self::Unavailable
    }
}

// WinRT 必须在原线程配对退出，不能把已经初始化的会话传给其他线程。
struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在当前线程成功初始化后创建。守卫不能跨线程，流和播放器已先释放。
        unsafe { RoUninitialize() }
    }
}

/// 一个语音工作线程持有一个会话。首次有效请求时初始化，在线程退出前释放。
#[derive(Default)]
pub struct SpeechSession {
    cache: AudioCache,
    apartment: Option<Apartment>,
}

fn matches_voice(action: Action, lang: &Language, installed: &str) -> bool {
    match action {
        Action::British => installed.eq_ignore_ascii_case("en-GB"),
        Action::American => installed.eq_ignore_ascii_case("en-US"),
        Action::Read => {
            let tag = lang.tag();
            installed.eq_ignore_ascii_case(tag)
                || (!tag.contains('-')
                    && installed
                        .split('-')
                        .next()
                        .is_some_and(|p| p.eq_ignore_ascii_case(tag)))
        }
    }
}

enum Voice {
    Winrt(VoiceInformation),
    Desktop(String),
}

fn select_voice(action: Action, lang: &Language) -> Result<Voice, SpeechError> {
    let voices = SpeechSynthesizer::AllVoices()?;
    for index in 0..voices.Size()? {
        let voice = voices.GetAt(index)?;
        if matches_voice(action, lang, &voice.Language()?.to_string()) {
            return Ok(Voice::Winrt(voice));
        }
    }
    sapi::select(action, lang)
        .map(Voice::Desktop)
        .ok_or(SpeechError::MissingVoice)
}

impl SpeechSession {
    fn initialize(&mut self) -> Result<(), SpeechError> {
        if self.apartment.is_none() {
            // SAFETY: 当前语音线程只在成功时保存守卫，失败时不调用 RoUninitialize。
            unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
            self.apartment = Some(Apartment(std::marker::PhantomData));
        }
        Ok(())
    }

    fn with_stream<T>(
        &mut self,
        action: Action,
        language: &Language,
        text: &str,
        cancelled: &impl Fn() -> bool,
        consume: impl FnOnce(&IRandomAccessStream, &str, bool) -> Result<T, SpeechError>,
    ) -> Result<T, SpeechError> {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        // 跨请求保留同一多线程单元。缺音色及缓存命中也不能在两次调用之间反初始化。
        self.initialize()?;
        let voice = select_voice(action, language)?;
        self.with_voice(&voice, action, language, text, cancelled, consume)
    }

    fn with_voice<T>(
        &mut self,
        voice: &Voice,
        action: Action,
        language: &Language,
        text: &str,
        cancelled: &impl Fn() -> bool,
        consume: impl FnOnce(&IRandomAccessStream, &str, bool) -> Result<T, SpeechError>,
    ) -> Result<T, SpeechError> {
        let cache = &mut self.cache;
        let key = Key {
            text: text.to_owned(),
            language: language.clone(),
            action,
            voice: match voice {
                Voice::Winrt(voice) => format!("winrt:{}", voice.Id()?),
                Voice::Desktop(token) => format!("sapi:{token}"),
            },
        };
        if let Some(audio) = cache.take(&key)
            && let Ok(stream) = audio.open()
        {
            return Self::consume_audio(cache, key, audio, stream, true, cancelled, consume);
        }
        let voice = match voice {
            Voice::Desktop(token) => {
                let audio = sapi::synthesize(token, text, cancelled)?;
                let stream = audio.open()?;
                return Self::consume_audio(cache, key, audio, stream, false, cancelled, consume);
            }
            Voice::Winrt(voice) => voice,
        };
        let synth = SpeechSynthesizer::new()?;
        synth.SetVoice(voice)?;
        let op = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?;
        let start = Instant::now();
        while op.Status()? == AsyncStatus::Started {
            if cancelled() || start.elapsed() >= Duration::from_secs(15) {
                let _ = op.Cancel();
                return Err(if cancelled() {
                    SpeechError::Cancelled
                } else {
                    SpeechError::Timeout
                });
            }
            thread::sleep(STEP);
        }
        let stream = op.GetResults()?;
        let result = if cancelled() {
            Err(SpeechError::Cancelled)
        } else if stream.Size()? <= 44 {
            Err(SpeechError::Unavailable)
        } else {
            let content = stream.ContentType()?.to_string();
            let input: IRandomAccessStream = stream.cast()?;
            let audio = Audio::capture(&input, content.clone());
            input.Seek(0)?;
            let result = if cancelled() {
                Err(SpeechError::Cancelled)
            } else {
                consume(&input, &content, false)
            };
            cache.finish(key, audio, result.is_ok() && !cancelled());
            result
        };
        let _ = stream.Close();
        let _ = synth.Close();
        result
    }

    fn consume_audio<T>(
        cache: &mut AudioCache,
        key: Key,
        audio: Audio,
        stream: IRandomAccessStream,
        hit: bool,
        cancelled: &impl Fn() -> bool,
        consume: impl FnOnce(&IRandomAccessStream, &str, bool) -> Result<T, SpeechError>,
    ) -> Result<T, SpeechError> {
        let result = if cancelled() {
            Err(SpeechError::Cancelled)
        } else {
            consume(&stream, &audio.content_type, hit)
        };
        let _ = stream.Close();
        cache.finish(key, Some(audio), result.is_ok() && !cancelled());
        result
    }

    /// 以公开样例无声检查所选操作的合成和缓存重放，返回字节数及第二次是否命中缓存。
    pub fn check_synthesis(
        &mut self,
        action: Action,
        language: &Language,
        sample: &str,
    ) -> Result<(u64, bool), SpeechError> {
        let mut run = || {
            self.with_stream(action, language, sample, &|| false, |s, content, hit| {
                let audio =
                    Audio::capture(s, content.to_owned()).ok_or(SpeechError::Unavailable)?;
                Ok((audio, hit))
            })
        };
        let (initial, _) = run()?;
        let (second, hit) = run()?;
        if initial != second {
            return Err(SpeechError::Unavailable);
        }
        Ok((initial.bytes.len() as u64, hit))
    }

    /// 清空音频缓存，保留当前线程的 WinRT 初始化状态。
    pub fn clear_cache(&mut self) {
        self.cache = AudioCache::default();
    }

    /// 后台阻塞播放一次。调用方关闭结果或切换口音时需让取消条件保持为真。
    pub fn play(
        &mut self,
        request: &Request,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), SpeechError> {
        self.with_stream(
            request.action,
            &request.language,
            &request.original,
            &cancelled,
            |stream, content, _| play_stream(stream, content, &cancelled),
        )
    }

    /// 播放单次下载的录音。不写入系统语音缓存。
    pub fn play_recording(
        &mut self,
        bytes: Vec<u8>,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), SpeechError> {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        if !(128..=512 * 1024).contains(&bytes.len()) {
            return Err(SpeechError::Unavailable);
        }
        self.initialize()?;
        let audio = Audio {
            bytes,
            content_type: "audio/mpeg".into(),
        };
        let stream = audio.open()?;
        let result = play_stream(&stream, &audio.content_type, &cancelled);
        let _ = stream.Close();
        result
    }

    /// 仅在用户选择本机 Piper 且原文是匹配的英语时调用。
    pub fn play_piper(
        &mut self,
        request: &Request,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), SpeechError> {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        if !piper_eligible(request) {
            return Err(SpeechError::Unavailable);
        }
        self.initialize()?;
        let key = Key {
            text: request.original.to_string(),
            language: request.language.clone(),
            action: request.action,
            voice: "piper:en_US-ljspeech-medium".into(),
        };
        let cached = self.cache.take(&key);
        let hit = cached.is_some();
        let audio = match cached {
            Some(audio) => audio,
            None => piper::synthesize(&request.original, &cancelled)?,
        };
        let stream = audio.open()?;
        Self::consume_audio(
            &mut self.cache,
            key,
            audio,
            stream,
            hit,
            &cancelled,
            |stream, content, _| play_stream(stream, content, &cancelled),
        )
    }
}

/// 限定本轮本地模型的语言、长度及纯文本输入。拒绝 Piper 的音素控制序列。
pub fn piper_eligible(request: &Request) -> bool {
    request.action == Action::Read
        && matches!(request.language.tag(), "en" | "en-us")
        && !request.original.trim().is_empty()
        && request.original.len() <= 8192
        && !request.original.contains("[[")
        && !request.original.contains('\0')
}

fn play_stream(
    stream: &IRandomAccessStream,
    content: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<(), SpeechError> {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    let source = MediaSource::CreateFromStream(stream, &HSTRING::from(content))?;
    let player = MediaPlayer::new()?;
    let result = play_source(&player, &source, cancelled);
    let _ = player.Pause();
    let _ = player.Close();
    let _ = source.Close();
    result
}

fn play_source(
    player: &MediaPlayer,
    source: &MediaSource,
    cancelled: &impl Fn() -> bool,
) -> Result<(), SpeechError> {
    let (finished, status) = mpsc::channel();
    let failed = finished.clone();
    player.SetAutoPlay(false)?;
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        let _ = finished.send(Ok(()));
        Ok(())
    }))?;
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        let _ = failed.send(Err(SpeechError::Unavailable));
        Ok(())
    }))?;
    player.SetSource(source)?;
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    player.Play()?;
    let start = Instant::now();
    loop {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        if start.elapsed() >= Duration::from_secs(600) {
            return Err(SpeechError::Timeout);
        }
        match status.recv_timeout(STEP) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err(SpeechError::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b08_piper_requires_matching_plain_english_and_read_action() {
        for (tag, action, text, eligible) in [
            ("en", Action::Read, "It works.", true),
            ("en-US", Action::Read, "take into account", true),
            ("en-GB", Action::Read, "It works.", false),
            ("zh", Action::Read, "中文", false),
            ("en", Action::American, "apple", false),
            ("en", Action::Read, "[[ test ]]", false),
            ("en", Action::Read, "  ", false),
            ("en", Action::Read, "a\0b", false),
        ] {
            let req = Request {
                id: glosel_core::Session::default().begin(),
                original: text.into(),
                language: Language::parse(tag).unwrap(),
                action,
                access: glosel_core::speech::Access::LocalOnly,
            };
            assert_eq!(piper_eligible(&req), eligible);
        }
    }

    #[test]
    #[ignore = "需要 Windows 桌面美式英语音色，使用内存流，不播放或保存音频"]
    fn b08_desktop_english_synthesis_and_cancellation() {
        let mut speech = SpeechSession::default();
        let en = Language::parse("en").unwrap();
        let (bytes, hit) = speech
            .check_synthesis(Action::American, &en, "bilingual")
            .unwrap();
        assert!(bytes > 44 && hit);
        let token = sapi::select(Action::American, &en).unwrap();
        let calls = std::cell::Cell::new(0);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() > 1
        };
        assert!(matches!(
            sapi::synthesize(&token, "It works.", &cancelled),
            Err(SpeechError::Cancelled)
        ));
        let voice = Voice::Desktop(token);
        speech.clear_cache();
        for (action, text) in [
            (Action::American, "bilingual"),
            (Action::Read, "take into account"),
            (Action::Read, "It works."),
        ] {
            let mut audio = None;
            for expected in [false, true] {
                speech
                    .with_voice(
                        &voice,
                        action,
                        &en,
                        text,
                        &|| false,
                        |stream, content, hit| {
                            assert_eq!(hit, expected);
                            let current = Audio::capture(stream, content.to_owned()).unwrap();
                            assert!(
                                current.bytes[44..]
                                    .as_chunks::<2>()
                                    .0
                                    .iter()
                                    .any(|p| i16::from_le_bytes(*p).unsigned_abs() > 256)
                            );
                            if let Some(previous) = &audio {
                                assert!(previous == &current);
                            }
                            audio = Some(current);
                            Ok(())
                        },
                    )
                    .unwrap();
            }
        }
    }

    #[test]
    #[ignore = "需要 Windows zh-CN 音色。连续枚举、合成和读取缓存，不播放或保存音频"]
    fn b08_windows_session_recovers_and_reuses_complete_audio() {
        let mut speech = SpeechSession::default();
        let zh = Language::parse("zh-CN").unwrap();
        let en = Language::parse("en").unwrap();
        // qaa 为测试保留的语言标签，本机不应有该音色。缺音色后仍要能继续合成。
        let absent = Language::parse("qaa").unwrap();
        let sample = "按自己的节奏阅读。";
        for _ in 0..3 {
            assert_eq!(
                speech.check_synthesis(Action::Read, &absent, sample),
                Err(SpeechError::MissingVoice)
            );
            for action in [Action::British, Action::American] {
                match speech.check_synthesis(action, &en, "bilingual") {
                    Ok((n, hit)) => assert!(n > 44 && hit),
                    Err(error) => assert_eq!(error, SpeechError::MissingVoice),
                }
            }
            let (bytes, hit) = speech.check_synthesis(Action::Read, &zh, sample).unwrap();
            assert!(bytes > 44 && hit);
            let mut consume = |expected, result| {
                speech.with_stream(Action::Read, &zh, sample, &|| false, |stream, _, cached| {
                    assert_eq!(cached, expected);
                    assert_eq!(stream.Position()?, 0);
                    result
                })
            };
            // 模拟播放端在命中后取消、重试后失败，两次都不能保留缓存。
            for (cached, error) in [
                (true, SpeechError::Cancelled),
                (false, SpeechError::Unavailable),
            ] {
                assert_eq!(consume(cached, Err(error)), Err(error));
            }
            consume(false, Ok(())).unwrap();
            consume(true, Ok(())).unwrap();
            speech.clear_cache();
        }
        verify_voice_isolation(&mut speech, &zh, sample).unwrap();
    }

    // 在同一 WinRT 会话内直接选择已安装音色，不修改系统默认项。最多取三个，避免触发容量淘汰。
    fn verify_voice_isolation(
        speech: &mut SpeechSession,
        language: &Language,
        sample: &str,
    ) -> Result<(), SpeechError> {
        let voices = SpeechSynthesizer::AllVoices()?;
        let mut saved = Vec::new();
        let mut capture = |voice: &Voice, expected_hit| {
            speech.with_voice(
                voice,
                Action::Read,
                language,
                sample,
                &|| false,
                |stream, content, hit| {
                    assert_eq!(hit, expected_hit);
                    assert_eq!(stream.Position()?, 0);
                    Audio::capture(stream, content.to_owned()).ok_or(SpeechError::Unavailable)
                },
            )
        };
        for index in 0..voices.Size()? {
            let voice = voices.GetAt(index)?;
            if matches_voice(Action::Read, language, &voice.Language()?.to_string()) {
                let name = voice.DisplayName()?;
                let voice = Voice::Winrt(voice);
                let audio = capture(&voice, false)?;
                println!("voice={name} bytes={}", audio.bytes.len());
                saved.push((voice, audio));
                if saved.len() == 3 {
                    break;
                }
            }
        }
        assert!(!saved.is_empty());
        for (voice, audio) in saved.into_iter().rev() {
            assert!(capture(&voice, true)? == audio);
        }
        Ok(())
    }

    #[test]
    fn match_the_requested_accent_or_original_language_only() {
        let en = Language::parse("en").unwrap();
        for (tag, gb, us) in [
            ("en-US", false, true),
            ("EN-gb", true, false),
            ("zh-CN", false, false),
            ("en-AU", false, false),
        ] {
            assert_eq!(matches_voice(Action::British, &en, tag), gb);
            assert_eq!(matches_voice(Action::American, &en, tag), us);
        }
        assert!(matches_voice(Action::Read, &en, "en-AU"));
        assert!(!matches_voice(Action::Read, &en, "zh-CN"));
        assert!(!matches_voice(
            Action::Read,
            &Language::parse("zh-TW").unwrap(),
            "zh-CN"
        ));
    }

    #[test]
    fn cancelled_jobs_never_enter_winrt() {
        let mut session = SpeechSession::default();
        let result = session.with_stream(
            Action::Read,
            &Language::parse("en").unwrap(),
            "It works.",
            &|| true,
            |_, _, _| -> Result<(), SpeechError> { panic!("不应播放") },
        );
        assert_eq!(result, Err(SpeechError::Cancelled));
        assert!(session.apartment.is_none());
    }
}
