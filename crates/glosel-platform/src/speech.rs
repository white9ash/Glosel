//! Windows 系统语音。仅在后台线程按需枚举音色、合成和播放，不访问在线服务。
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
        SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer, VoiceInformation},
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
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
    action: Action,
    language: &Language,
    text: &str,
    cancelled: &impl Fn() -> bool,
    consume: impl FnOnce(&SpeechSynthesisStream) -> Result<T, SpeechError>,
) -> Result<T, SpeechError> {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    // SAFETY: 后台调用线程进入多线程单元，初始化失败立即返回，成功由下方守卫配对退出。
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let voice = select_voice(action, language)?;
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
        consume(&stream)
    };
    let _ = stream.Close();
    let _ = synth.Close();
    result
}

/// 在独立线程验证系统合成，返回内存流字节数。不创建播放器或写入音频文件。
pub fn check_synthesis(language: &Language, sample: &str) -> Result<u64, SpeechError> {
    with_stream(Action::Read, language, sample, &|| false, |s| Ok(s.Size()?))
}

/// 后台阻塞播放一次。调用方关闭结果或切换口音时需让取消条件保持为真。
pub fn play(request: &Request, cancelled: impl Fn() -> bool) -> Result<(), SpeechError> {
    with_stream(
        request.action,
        &request.language,
        &request.original,
        &cancelled,
        |stream| {
            let source = MediaSource::CreateFromStream(stream, &stream.ContentType()?)?;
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
            Action::Read,
            &Language::parse("en").unwrap(),
            "It works.",
            &|| true,
            |_| -> Result<(), SpeechError> { panic!("不应播放") },
        );
        assert_eq!(result, Err(SpeechError::Cancelled));
    }
}
