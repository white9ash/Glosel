//! WinRT 缺少英语音色时，尝试本机 Windows 桌面英语音色。只写内存，不使用默认输出设备。
use super::{Action, Audio, Language, STEP, SpeechError, matches_voice};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Media::Speech::{
            ISpObjectToken, ISpVoice, ISpeechBaseStream, SAFT22kHz16BitMono, SPF_ASYNC,
            SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE, SPVOICESTATUS, SpMemoryStream,
            SpObjectToken, SpVoice,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STREAM_SEEK_END, STREAM_SEEK_SET,
        },
    },
    core::{HSTRING, Interface, PCWSTR},
};

const TOKENS: &str = r"SOFTWARE\Microsoft\Speech\Voices\Tokens";
// 仅允许 Windows 桌面内置音色，不枚举用户安装的第三方引擎。
const VOICES: [(&str, &str, &str); 3] = [
    ("en-GB", "809", "TTS_MS_EN-GB_HAZEL_11.0"),
    ("en-US", "409", "TTS_MS_EN-US_ZIRA_11.0"),
    ("en-US", "409", "TTS_MS_EN-US_DAVID_11.0"),
];

pub(super) fn select(action: Action, language: &Language) -> Option<String> {
    select_installed(action, language, |path, code| {
        let Ok(attrs) = windows_registry::LOCAL_MACHINE.open(format!(r"{path}\Attributes")) else {
            return false;
        };
        attrs.get_string("Vendor").as_deref() == Ok("Microsoft")
            && attrs.get_string("Language").as_deref() == Ok(code)
    })
}

fn select_installed(
    action: Action,
    language: &Language,
    installed: impl Fn(&str, &str) -> bool,
) -> Option<String> {
    for (locale, code, name) in VOICES {
        if !matches_voice(action, language, locale) {
            continue;
        }
        let path = format!(r"{TOKENS}\{name}");
        if installed(&path, code) {
            return Some(format!(r"HKEY_LOCAL_MACHINE\{path}"));
        }
    }
    None
}

pub(super) fn synthesize(
    token: &str,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Audio, SpeechError> {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    if text.is_empty() || text.contains('\0') {
        return Err(SpeechError::Unavailable);
    }
    let input = HSTRING::from(text);
    let id = HSTRING::from(token);
    // SAFETY: 仅在 SpeechSession 已初始化的同一线程内使用 COM。指定的令牌只读，
    // 文本和令牌以 NUL 结尾并保留至朗读结束。强制按纯文本处理，禁用 XML 和文件输入。
    let (voice, memory) = unsafe {
        let token: ISpObjectToken = CoCreateInstance(&SpObjectToken, None, CLSCTX_INPROC_SERVER)?;
        token.SetId(PCWSTR::null(), &id, false)?;
        let stream: ISpeechBaseStream =
            CoCreateInstance(&SpMemoryStream, None, CLSCTX_INPROC_SERVER)?;
        let format = stream.Format()?;
        format.SetType(SAFT22kHz16BitMono)?;
        stream.putref_Format(&format)?;
        let memory = stream.cast::<IStream>()?;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
        voice.SetOutput(&stream, false)?;
        voice.SetVoice(&token)?;
        voice.Speak(&input, (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None)?;
        (voice, memory)
    };
    let start = Instant::now();
    loop {
        let stopped = cancelled();
        if stopped || start.elapsed() >= Duration::from_secs(15) {
            // SAFETY: 同线程清空当前合成队列，空指针表示不追加新文本。
            let _ = unsafe { voice.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None) };
            return Err(if stopped {
                SpeechError::Cancelled
            } else {
                SpeechError::Timeout
            });
        }
        let mut status = SPVOICESTATUS::default();
        // SAFETY: 状态结构在调用期间可写，不请求书签字符串。
        unsafe { voice.GetStatus(&mut status, std::ptr::null_mut())? };
        if status.dwRunningState == SPRS_DONE.0 as u32 {
            status.hrLastResult.ok()?;
            break;
        }
        std::thread::sleep(STEP);
    }
    read_audio(&memory)
}

fn read_audio(memory: &IStream) -> Result<Audio, SpeechError> {
    let mut size = 0;
    // SAFETY: 合成已经结束，独占流位置，size 指向可写的 u64。
    unsafe {
        memory.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        memory.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let mut bytes = wav_header(size)?;
    bytes.resize(44 + size as usize, 0);
    let mut read = 0;
    // SAFETY: 已检查 PCM 字节数，预留的 44 字节头之后恰有 size 字节可写。
    unsafe {
        memory
            .Read(
                bytes[44..].as_mut_ptr().cast(),
                size as u32,
                Some(&mut read),
            )
            .ok()?
    };
    if u64::from(read) != size {
        return Err(SpeechError::Unavailable);
    }
    Ok(Audio {
        bytes,
        content_type: "audio/wav".into(),
    })
}

pub(super) fn wav_header(size: u64) -> Result<Vec<u8>, SpeechError> {
    // 与固定的单声道 22,050 Hz、16 位 PCM 格式及播放时间上限一致。
    if size == 0 || size > 44_100 * 600 || !size.is_multiple_of(2) {
        return Err(SpeechError::Unavailable);
    }
    let mut bytes = Vec::with_capacity(44 + size as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + size as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(22_050u32.to_le_bytes());
    bytes.extend(44_100u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((size as u32).to_le_bytes());
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b08_desktop_voice_never_substitutes_a_different_accent() {
        let en = Language::parse("en").unwrap();
        let gb = Language::parse("en-GB").unwrap();
        let us_only = |_: &str, code: &str| code == "409";
        let gb_only = |_: &str, code: &str| code == "809";
        assert!(select_installed(Action::Read, &en, us_only).is_some());
        assert!(select_installed(Action::Read, &gb, us_only).is_none());
        assert!(select_installed(Action::British, &en, us_only).is_none());
        assert!(select_installed(Action::American, &en, gb_only).is_none());
        assert!(
            select_installed(Action::British, &en, gb_only)
                .unwrap()
                .contains("HAZEL")
        );
        assert!(
            select_installed(Action::American, &en, |path, _| path.contains("DAVID"))
                .unwrap()
                .contains("DAVID")
        );
        assert!(
            select_installed(
                Action::Read,
                &Language::parse("zh").unwrap(),
                |_, _| panic!()
            )
            .is_none()
        );
    }

    #[test]
    fn b08_pcm_header_requires_complete_samples_and_bounded_duration() {
        let header = wav_header(44100).unwrap();
        assert_eq!(header.len(), 44);
        assert_eq!(&header[..4], b"RIFF");
        assert_eq!(&header[4..8], &44136u32.to_le_bytes());
        assert_eq!(&header[8..16], b"WAVEfmt ");
        assert_eq!(&header[24..28], &22050u32.to_le_bytes());
        assert_eq!(&header[36..40], b"data");
        assert_eq!(&header[40..], &44100u32.to_le_bytes());
        for size in [0, 1, 44101, 44100 * 600 + 2, u64::MAX] {
            assert_eq!(wav_header(size), Err(SpeechError::Unavailable));
        }
        assert!(matches!(
            synthesize("", "a\0b", &|| false),
            Err(SpeechError::Unavailable)
        ));
        assert!(matches!(
            synthesize("", "sample", &|| true),
            Err(SpeechError::Cancelled)
        ));
    }
}
