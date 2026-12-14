//! P0-3 的 Windows 合成探针。只使用内置样例，不播放、不落盘、不更改默认音色。
#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    if std::env::args().nth(1).as_deref() == Some("--runtime") {
        use glosel_core::speech::Language;
        use glosel_platform::speech::{SpeechError, check_synthesis};
        for (tag, sample) in [
            ("en-GB", "bilingual"),
            ("en-US", "bilingual"),
            ("zh-CN", "按自己的节奏阅读。"),
        ] {
            let Some(language) = Language::parse(tag) else {
                return Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            };
            match check_synthesis(&language, sample) {
                Ok((bytes, hit)) => println!("locale={tag} bytes={bytes} cache_hit={hit}"),
                Err(SpeechError::MissingVoice) => println!("locale={tag} unavailable"),
                Err(reason) => {
                    return Err(windows::core::Error::new(
                        windows::Win32::Foundation::E_FAIL,
                        reason.to_string(),
                    ));
                }
            }
        }
        return Ok(());
    }
    // SAFETY: 独立命令行进程的主线程，成功初始化后在同一线程配对反初始化。
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = check_voices();
    // SAFETY: check_voices 已返回，包括错误路径上的所有 WinRT 对象都已释放。
    unsafe { RoUninitialize() };
    result
}

#[cfg(windows)]
fn check_voices() -> windows::core::Result<()> {
    use std::time::Instant;
    use windows::{
        Media::SpeechSynthesis::SpeechSynthesizer,
        Storage::Streams::{Buffer, DataReader, InputStreamOptions},
        core::{Error, HSTRING},
    };
    let voices = SpeechSynthesizer::AllVoices()?;
    let count = voices.Size()?;
    println!("voices={count}");
    for index in 0..count {
        println!("installed={}", voices.GetAt(index)?.Language()?);
    }
    let mut passed = 0;
    for (locale, sample) in [
        ("en-US", "Read at your own pace."),
        ("en-GB", "Read at your own pace."),
        ("zh-CN", "按自己的节奏阅读。"),
    ] {
        let mut matched = false;
        for index in 0..count {
            let voice = voices.GetAt(index)?;
            if !voice.Language()?.to_string().eq_ignore_ascii_case(locale) {
                continue;
            }
            matched = true;
            let started = Instant::now();
            let synth = SpeechSynthesizer::new()?;
            synth.SetVoice(&voice)?;
            let stream = synth
                .SynthesizeTextToStreamAsync(&HSTRING::from(sample))?
                .join()?;
            let bytes = stream.Size()?;
            let header = stream
                .ReadAsync(&Buffer::Create(12)?, 12, InputStreamOptions::None)?
                .join()?;
            let reader = DataReader::FromBuffer(&header)?;
            let mut signature = [0u8; 12];
            reader.ReadBytes(&mut signature)?;
            let wav = bytes > 44 && signature.starts_with(b"RIFF") && signature.ends_with(b"WAVE");
            println!(
                "locale={locale} voice={} bytes={bytes} wav={wav} elapsed_ms={}",
                voice.DisplayName()?,
                started.elapsed().as_millis()
            );
            reader.Close()?;
            stream.Close()?;
            synth.Close()?;
            if !wav {
                return Err(Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "未得到有效 WAV 音频头",
                ));
            }
            passed += 1;
            break;
        }
        if !matched {
            println!("locale={locale} unavailable");
        }
    }
    if passed == 0 {
        return Err(Error::new(
            windows::Win32::Foundation::E_FAIL,
            "缺少样例所需音色",
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("该探针仅适用于 Windows");
}
