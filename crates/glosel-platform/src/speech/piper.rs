//! 可选本机模型。信任目录由进程环境显式指定，不执行从配置、词条或网络取得的命令。
use super::{Audio, STEP, SpeechError, sapi::wav_header};
use std::{
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Component, PathBuf, Prefix},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
const MAX_PCM: u64 = 44_100 * 600;

fn attach(child: &Child) -> Result<OwnedHandle, SpeechError> {
    // SAFETY: 不继承句柄，创建匿名作业，非空返回值由 OwnedHandle 独占。
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(SpeechError::Unavailable);
    }
    // SAFETY: 句柄刚创建且有效，只接管一次，关闭时回收本次合成进程树。
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: 结构大小与信息类别配套，两个句柄均由调用范围持有。
    let ok = unsafe {
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) != 0
            && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0
    };
    if !ok {
        return Err(SpeechError::Unavailable);
    }
    Ok(job)
}

fn command() -> Result<Command, SpeechError> {
    let dir = PathBuf::from(std::env::var_os("GLOSEL_PIPER_DIR").ok_or(SpeechError::Unavailable)?);
    if !dir.is_absolute()
        || !matches!(dir.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
    {
        return Err(SpeechError::Unavailable);
    }
    let python = dir.join(r"Scripts\python.exe");
    let model = dir.join("en_US-ljspeech-medium.onnx");
    let config = dir.join("en_US-ljspeech-medium.onnx.json");
    if !python.is_file() || !model.is_file() || !config.is_file() {
        return Err(SpeechError::Unavailable);
    }
    let mut cmd = Command::new(python);
    cmd.creation_flags(0x08000000)
        .current_dir(&dir)
        .args(["-I", "-B", "-X", "utf8", "-m", "piper_tts", "-m"])
        .arg(model)
        .arg("-c")
        .arg(config)
        .arg("--output-raw")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

pub(super) fn synthesize(text: &str, cancelled: &impl Fn() -> bool) -> Result<Audio, SpeechError> {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    let mut child = command()?.spawn().map_err(|_| SpeechError::Unavailable)?;
    let result = collect(&mut child, text, cancelled);
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

fn collect(
    child: &mut Child,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Audio, SpeechError> {
    let _job = attach(child)?;
    let mut input = child.stdin.take().ok_or(SpeechError::Unavailable)?;
    let output = child.stdout.take().ok_or(SpeechError::Unavailable)?;
    let text = text.to_owned();
    // 独立排空输出。写满管道、模型卡住时仍可超时或取消。
    let writer = thread::Builder::new()
        .spawn(move || input.write_all(text.as_bytes()))
        .map_err(|_| SpeechError::Unavailable)?;
    let reader = thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            output
                .take(MAX_PCM + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        })
        .map_err(|_| SpeechError::Unavailable)?;
    let start = Instant::now();
    loop {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        if start.elapsed() >= Duration::from_secs(15) {
            return Err(SpeechError::Timeout);
        }
        if let Some(status) = child.try_wait().map_err(|_| SpeechError::Unavailable)? {
            if !status.success() {
                return Err(SpeechError::Unavailable);
            }
            if reader.is_finished() && writer.is_finished() {
                break;
            }
        }
        thread::sleep(STEP);
    }
    writer
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or(SpeechError::Unavailable)?;
    let pcm = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or(SpeechError::Unavailable)?;
    if pcm.iter().all(|v| *v == 0) {
        return Err(SpeechError::Unavailable);
    }
    let mut bytes = wav_header(pcm.len() as u64)?;
    bytes.extend(pcm);
    Ok(Audio {
        bytes,
        content_type: "audio/wav".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需指定隔离的 Piper 1.9.1 环境与 LJSpeech 模型，不播放或存储音频"]
    fn b08_local_piper_returns_pcm_and_cancels() {
        let start = Instant::now();
        let audio = synthesize(
            "Read at your own pace. Watch the trees by the lake and listen to the wind.",
            &|| false,
        )
        .unwrap();
        assert!(audio.bytes.len() > 44100 && audio.bytes.starts_with(b"RIFF"));
        println!(
            "bytes={} elapsed_ms={}",
            audio.bytes.len(),
            start.elapsed().as_millis()
        );
        let start = Instant::now();
        assert!(matches!(
            synthesize(&"It works. ".repeat(80), &|| start.elapsed()
                >= Duration::from_millis(450)),
            Err(SpeechError::Cancelled)
        ));
        println!("cancel_ms={}", start.elapsed().as_millis());
    }
}
