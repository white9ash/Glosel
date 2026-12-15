//! Windows 系统语音探针。仅显式指定 --measure-playback 时播放公开中文短句。
#[cfg(windows)]
fn measure_playback() -> Result<(), glosel_platform::speech::SpeechError> {
    use glosel_core::speech::{Access, Action, Language, Request};
    use glosel_platform::speech::{SpeechError, SpeechSession};
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    let sample = "按自己的节奏阅读。";
    let language = Language::parse("zh-CN").ok_or(SpeechError::Unavailable)?;
    let idle = |stage: &str, seconds| {
        println!("stage={stage}");
        sleep(Duration::from_secs(seconds));
    };
    idle("baseline", 15);
    println!("stage=synthesis");
    let mut speech = SpeechSession::default();
    let (bytes, hit) = speech.check_synthesis(Action::Read, &language, sample)?;
    speech.clear_cache();
    println!("bytes={bytes} cache_hit={hit}");
    idle("synth_idle", 20);
    let request = Request {
        id: glosel_core::Session::default().begin(),
        original: sample.into(),
        language,
        action: Action::Read,
        access: Access::LocalOnly,
    };
    println!("stage=playback");
    for _ in 0..3 {
        let start = Instant::now();
        speech.play(&request, || false)?;
        println!("play_ms={}", start.elapsed().as_millis());
    }
    idle("play_idle", 70);
    println!("stage=cancel");
    let start = Instant::now();
    if speech.play(&request, || start.elapsed() >= Duration::from_millis(750))
        != Err(SpeechError::Cancelled)
    {
        return Err(SpeechError::Unavailable);
    }
    println!("cancel_ms={}", start.elapsed().as_millis());
    speech.clear_cache();
    idle("cancel_idle", 20);
    Ok(())
}

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    if std::env::args().nth(1).as_deref() == Some("--measure-playback") {
        return measure_playback().map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        });
    }
    if std::env::args().nth(1).as_deref() == Some("--runtime") {
        use glosel_core::speech::{Action, Language};
        use glosel_platform::speech::{SpeechError, SpeechSession};
        let mut speech = SpeechSession::default();
        for (case, action, tag, sample) in [
            ("word", Action::British, "en", "bilingual"),
            ("word", Action::American, "en", "bilingual"),
            ("phrase", Action::Read, "en", "take into account"),
            ("sentence", Action::Read, "en", "It works."),
            ("sentence", Action::Read, "zh-CN", "按自己的节奏阅读。"),
        ] {
            let Some(language) = Language::parse(tag) else {
                return Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            };
            match speech.check_synthesis(action, &language, sample) {
                Ok((bytes, hit)) => {
                    println!(
                        "case={case} action={action:?} locale={tag} bytes={bytes} cache_hit={hit}"
                    )
                }
                Err(SpeechError::MissingVoice) => {
                    println!("case={case} action={action:?} locale={tag} unavailable")
                }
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
