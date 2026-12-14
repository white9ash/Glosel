//! Windows 系统语音。仅在后台线程按需枚举音色、合成和播放，不访问在线服务。
mod cache;
pub use cache::AudioCache;
use cache::{Audio, Key};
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

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在 with_stream 的当前线程成功初始化后创建，所有 WinRT 局部对象先释放。
        unsafe { RoUninitialize() }
    }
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

fn select_voice(action: Action, lang: &Language) -> Result<VoiceInformation, SpeechError> {
    let voices = SpeechSynthesizer::AllVoices()?;
    for index in 0..voices.Size()? {
        let voice = voices.GetAt(index)?;
        if matches_voice(action, lang, &voice.Language()?.to_string()) {
            return Ok(voice);
        }
    }
    Err(SpeechError::MissingVoice)
}

fn with_stream<T>(
    cache: &mut AudioCache,
    action: Action,
    language: &Language,
    text: &str,
    cancelled: &impl Fn() -> bool,
    consume: impl FnOnce(&IRandomAccessStream, &str, bool) -> Result<T, SpeechError>,
) -> Result<T, SpeechError> {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    // SAFETY: 后台调用线程进入多线程单元，初始化失败立即返回，成功由下方守卫配对退出。
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let voice = select_voice(action, language)?;
    let key = Key {
        text: text.to_owned(),
        language: language.clone(),
        action,
        voice: voice.Id()?.to_string(),
    };
    if let Some(audio) = cache.take(&key)
        && let Ok(stream) = audio.open()
    {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        let result = consume(&stream, &audio.content_type, true);
        let _ = stream.Close();
        cache.finish(key, Some(audio), result.is_ok() && !cancelled());
        return result;
    }
    let synth = SpeechSynthesizer::new()?;
    synth.SetVoice(&voice)?;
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

/// 以公开样例无声检查首次合成和缓存重放，返回字节数及是否复用缓存。
pub fn check_synthesis(language: &Language, sample: &str) -> Result<(u64, bool), SpeechError> {
    let mut cache = AudioCache::default();
    let mut run = || {
        with_stream(
            &mut cache,
            Action::Read,
            language,
            sample,
            &|| false,
            |s, content, hit| {
                let audio =
                    Audio::capture(s, content.to_owned()).ok_or(SpeechError::Unavailable)?;
                Ok((audio, hit))
            },
        )
    };
    let (initial, _) = run()?;
    let (second, hit) = run()?;
    if initial != second {
        return Err(SpeechError::Unavailable);
    }
    Ok((initial.bytes.len() as u64, hit))
}

/// 后台阻塞播放一次。调用方关闭结果或切换口音时需让取消条件保持为真。
pub fn play(
    cache: &mut AudioCache,
    request: &Request,
    cancelled: impl Fn() -> bool,
) -> Result<(), SpeechError> {
    with_stream(
        cache,
        request.action,
        &request.language,
        &request.original,
        &cancelled,
        |stream, content, _| {
            let source = MediaSource::CreateFromStream(stream, &HSTRING::from(content))?;
            let player = MediaPlayer::new()?;
            let result = play_source(&player, &source, &cancelled);
            let _ = player.Pause();
            let _ = player.Close();
            let _ = source.Close();
            result
        },
    )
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
        let result = with_stream(
            &mut AudioCache::default(),
            Action::Read,
            &Language::parse("en").unwrap(),
            "It works.",
            &|| true,
            |_, _, _| -> Result<(), SpeechError> { panic!("不应播放") },
        );
        assert_eq!(result, Err(SpeechError::Cancelled));
    }
}
