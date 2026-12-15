//! 系统语音组件在独立进程加载。原文只经过匿名管道，返回固定状态码。
//! 主进程沿用串行播放队列，每次只发送一个请求，收起或取消后关闭管道。
use glosel_core::{
    Session,
    speech::{Access, Action, Language, Request},
};
use glosel_platform::speech::{AudioCache, SpeechError, play};
use std::{
    io::{self, IsTerminal, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

pub(crate) const ARG: &str = "--speech-worker";
const CREATE_NO_WINDOW: u32 = 0x08000000;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const STEP: Duration = Duration::from_millis(15);
type Outcome = Result<(), SpeechError>;

fn send(mut out: impl Write, request: &Request) -> io::Result<()> {
    let text = request.original.as_bytes();
    let tag = request.language.tag().as_bytes();
    if text.is_empty() || text.len() > MAX_TEXT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let action = match request.action {
        Action::Read => 0,
        Action::British => 1,
        Action::American => 2,
    };
    out.write_all(&[action, tag.len() as u8])?;
    out.write_all(&(text.len() as u32).to_le_bytes())?;
    out.write_all(tag)?;
    out.write_all(text)?;
    out.flush()
}

fn read(mut input: impl Read, session: &mut Session) -> Option<Request> {
    let mut header = [0; 6];
    input.read_exact(&mut header).ok()?;
    let action = match header[0] {
        0 => Action::Read,
        1 => Action::British,
        2 => Action::American,
        _ => return None,
    };
    let len = u32::from_le_bytes(header[2..].try_into().ok()?) as usize;
    if !(1..=MAX_TEXT).contains(&len) {
        return None;
    }
    let mut tag = vec![0; header[1] as usize];
    input.read_exact(&mut tag).ok()?;
    let language = Language::parse(std::str::from_utf8(&tag).ok()?)?;
    let mut text = vec![0; len];
    input.read_exact(&mut text).ok()?;
    Some(Request {
        id: session.begin(),
        action,
        language,
        original: String::from_utf8(text).ok()?.into(),
        access: Access::LocalOnly,
    })
}

fn encode(outcome: Outcome) -> u8 {
    match outcome {
        Ok(()) => 0,
        Err(SpeechError::MissingVoice) => 1,
        Err(SpeechError::Timeout) => 2,
        Err(SpeechError::Cancelled) => 3,
        Err(SpeechError::Unavailable) => 4,
    }
}

fn decode(code: u8) -> Outcome {
    match code {
        0 => Ok(()),
        1 => Err(SpeechError::MissingVoice),
        2 => Err(SpeechError::Timeout),
        3 => Err(SpeechError::Cancelled),
        _ => Err(SpeechError::Unavailable),
    }
}

// 主程序退出后即使还在播放，读端也会立即收到 EOF。无需监听端口或创建临时文件。
pub(crate) fn run() -> io::Result<()> {
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (tx, rx) = async_channel::bounded::<Request>(1);
    thread::Builder::new()
        .name("speech-input".into())
        .spawn(move || {
            let mut session = Session::default();
            let mut input = io::stdin().lock();
            while let Some(request) = read(&mut input, &mut session) {
                if tx.send_blocking(request).is_err() {
                    break;
                }
            }
        })?;
    let mut cache = AudioCache::default();
    let mut out = io::stdout().lock();
    while let Ok(request) = rx.recv_blocking() {
        let result = play(&mut cache, &request, || rx.is_closed());
        out.write_all(&[encode(result)])?;
        out.flush()?;
    }
    Ok(())
}

struct Worker {
    child: Child,
    replies: mpsc::Receiver<u8>,
}

impl Worker {
    fn start() -> io::Result<Self> {
        let child = Command::new(std::env::current_exe()?)
            .arg(ARG)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (tx, replies) = mpsc::channel();
        let mut worker = Self { child, replies };
        let mut output = worker
            .child
            .stdout
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        thread::Builder::new()
            .name("speech-status".into())
            .spawn(move || {
                let mut code = [0];
                while output.read_exact(&mut code).is_ok() {
                    if tx.send(code[0]).is_err() {
                        break;
                    }
                }
            })?;
        tracing::debug!(target:"glosel_perf",stage="speech_worker",pid=worker.child.id());
        Ok(worker)
    }

    fn speak(&mut self, request: &Request, cancelled: &dyn Fn() -> bool) -> Outcome {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        let input = self.child.stdin.as_mut().ok_or(SpeechError::Unavailable)?;
        send(input, request).map_err(|_| SpeechError::Unavailable)?;
        let start = Instant::now();
        loop {
            if cancelled() {
                return Err(SpeechError::Cancelled);
            }
            // 平台层已有合成和播放超时，此处还需覆盖子进程异常。
            if start.elapsed() >= Duration::from_secs(620) {
                return Err(SpeechError::Timeout);
            }
            match self.replies.recv_timeout(STEP) {
                Ok(code) => return decode(code),
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => return Err(SpeechError::Unavailable),
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let start = Instant::now();
        while matches!(self.child.try_wait(), Ok(None))
            && start.elapsed() < Duration::from_millis(350)
        {
            thread::sleep(STEP);
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
        let status = self.child.wait();
        tracing::debug!(target:"glosel_perf",stage="speech_released",pid=self.child.id(),clean=status.is_ok_and(|s|s.success()));
    }
}

#[derive(Default)]
pub(crate) struct Playback(Option<Worker>);
impl Playback {
    pub(crate) fn process(
        &mut self,
        req: Option<&Request>,
        cancelled: &dyn Fn() -> bool,
    ) -> Outcome {
        let Some(req) = req else {
            self.0 = None;
            return Ok(());
        };
        if self.0.is_none() {
            self.0 = Some(Worker::start().map_err(|_| SpeechError::Unavailable)?);
        }
        let result = self
            .0
            .as_mut()
            .ok_or(SpeechError::Unavailable)?
            .speak(req, cancelled);
        if result.is_err() {
            self.0 = None
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pipe_round_trip_is_local_only_and_rejects_truncated_or_oversized_frames() {
        let mut session = Session::default();
        for action in [Action::Read, Action::British, Action::American] {
            let req = Request {
                id: session.begin(),
                original: "Hello\n中文📖".into(),
                language: Language::parse("zh-CN").unwrap(),
                action,
                access: Access::AllowConfigured,
            };
            let mut data = Vec::new();
            send(&mut data, &req).unwrap();
            let got = read(data.as_slice(), &mut session).unwrap();
            assert_eq!(got.original, req.original);
            assert_eq!(got.action, action);
            assert_eq!(got.language, req.language);
            assert_eq!(got.access, Access::LocalOnly);
            for end in 0..data.len() {
                assert!(read(&data[..end], &mut session).is_none())
            }
            data[2..6].fill(255);
            assert!(read(data.as_slice(), &mut session).is_none());
        }
    }

    #[test]
    fn only_known_success_code_can_report_completion() {
        for result in [
            Ok(()),
            Err(SpeechError::Cancelled),
            Err(SpeechError::Timeout),
            Err(SpeechError::MissingVoice),
            Err(SpeechError::Unavailable),
        ] {
            assert_eq!(decode(encode(result)), result)
        }
        assert_eq!(decode(255), Err(SpeechError::Unavailable))
    }
}
