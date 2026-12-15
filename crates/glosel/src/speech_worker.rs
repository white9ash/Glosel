//! 系统语音组件在独立进程加载。原文只经过匿名管道，返回固定状态码。
//! 主进程沿用串行播放队列，每次只发送一个请求，收起或取消后关闭管道。
use glosel_core::config::Speech;
use glosel_core::{
    Session,
    speech::{Access, Action, Language, Request},
};
use glosel_engine::pronunciation::{self, Credit};
use glosel_platform::speech::{SpeechError, SpeechSession};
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

pub(crate) struct Settings(pub Speech);
impl gpui::Global for Settings {}

#[derive(Debug, PartialEq, Eq, Clone)]
pub(crate) enum Source {
    Loading,
    Recording(Credit),
    Piper,
    System { fallback: bool },
}

// 管道始终没有联网权限。录音只传二进制，Piper 与系统语音只传原文。
enum Packet {
    Text(Request, bool),
    Recording(Vec<u8>),
}

#[derive(Clone, Copy)]
enum Input<'a> {
    System,
    Piper,
    Recording(&'a [u8]),
}

fn send(mut out: impl Write, request: &Request, source: Input<'_>) -> io::Result<()> {
    if let Input::Recording(bytes) = source {
        if !(128..=512 * 1024).contains(&bytes.len()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        out.write_all(&[4, 0])?;
        out.write_all(&(bytes.len() as u32).to_le_bytes())?;
        out.write_all(bytes)?;
        return out.flush();
    }
    let text = request.original.as_bytes();
    let tag = request.language.tag().as_bytes();
    if text.is_empty() || text.len() > MAX_TEXT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let action = match request.action {
        Action::Read if matches!(source, Input::Piper) => 3,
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

fn read(mut input: impl Read, session: &mut Session) -> Option<Packet> {
    let mut header = [0; 6];
    input.read_exact(&mut header).ok()?;
    let len = u32::from_le_bytes(header[2..].try_into().ok()?) as usize;
    if header[0] == 4 {
        if header[1] != 0 || !(128..=512 * 1024).contains(&len) {
            return None;
        }
        let mut bytes = vec![0; len];
        input.read_exact(&mut bytes).ok()?;
        return Some(Packet::Recording(bytes));
    }
    let action = match header[0] {
        0 | 3 => Action::Read,
        1 => Action::British,
        2 => Action::American,
        _ => return None,
    };
    if !(1..=MAX_TEXT).contains(&len) {
        return None;
    }
    let mut tag = vec![0; header[1] as usize];
    input.read_exact(&mut tag).ok()?;
    let language = Language::parse(std::str::from_utf8(&tag).ok()?)?;
    let mut text = vec![0; len];
    input.read_exact(&mut text).ok()?;
    Some(Packet::Text(
        Request {
            id: session.begin(),
            action,
            language,
            original: String::from_utf8(text).ok()?.into(),
            access: Access::LocalOnly,
        },
        header[0] == 3,
    ))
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
    let (tx, rx) = async_channel::bounded::<Packet>(1);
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
    let mut speech = SpeechSession::default();
    let mut out = io::stdout().lock();
    while let Ok(request) = rx.recv_blocking() {
        let result = match request {
            Packet::Recording(bytes) => speech.play_recording(bytes, || rx.is_closed()),
            Packet::Text(request, true) => speech.play_piper(&request, || rx.is_closed()),
            Packet::Text(request, false) => speech.play(&request, || rx.is_closed()),
        };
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
        #[cfg(not(test))]
        let exe = std::env::current_exe()?;
        // 交互专项运行在 libtest 中，实际播放仍使用预先构建的独立 Release 程序。
        #[cfg(test)]
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/release/glosel.exe");
        let child = Command::new(exe)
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

    fn speak(
        &mut self,
        request: &Request,
        source: Input<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Outcome {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        let input = self.child.stdin.as_mut().ok_or(SpeechError::Unavailable)?;
        send(input, request, source).map_err(|_| SpeechError::Unavailable)?;
        let start = Instant::now();
        loop {
            if cancelled() {
                return Err(SpeechError::Cancelled);
            }
            // 平台层已有合成和播放超时，此处还需覆盖子进程异常。
            let deadline = match source {
                Input::Recording(_) => 20,
                _ => 620,
            };
            if start.elapsed() >= Duration::from_secs(deadline) {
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

fn route(
    settings: Speech,
    req: &Request,
    cancelled: &dyn Fn() -> bool,
    report: &dyn Fn(Source),
    fetch: impl FnOnce() -> Option<pronunciation::Recording>,
    mut play: impl FnMut(Input<'_>) -> Outcome,
) -> Outcome {
    if cancelled() {
        return Err(SpeechError::Cancelled);
    }
    let online = pronunciation::eligible(req, settings.free_dictionary);
    let local = settings.piper && glosel_platform::speech::piper_eligible(req);
    let preferred = if online {
        report(Source::Loading);
        fetch().map(|recording| {
            if cancelled() {
                return Err(SpeechError::Cancelled);
            }
            report(Source::Recording(recording.credit));
            play(Input::Recording(&recording.mp3))
        })
    } else if local {
        report(Source::Piper);
        Some(play(Input::Piper))
    } else {
        None
    };
    if cancelled() || preferred == Some(Err(SpeechError::Cancelled)) {
        return Err(SpeechError::Cancelled);
    }
    if preferred == Some(Ok(())) {
        return Ok(());
    }
    report(Source::System {
        fallback: online || local,
    });
    play(Input::System)
}

fn download(
    req: &Request,
    enabled: bool,
    cancelled: &dyn Fn() -> bool,
) -> Option<pronunciation::Recording> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(async {
        let stop = async {
            while !cancelled() {
                tokio::time::sleep(STEP).await;
            }
        };
        tokio::select! {
            biased;
            _=stop=>None,
            result=pronunciation::recording(req,enabled)=>result.ok(),
        }
    })
}

impl Playback {
    pub(crate) fn process(
        &mut self,
        req: Option<&Request>,
        cancelled: &dyn Fn() -> bool,
        settings: Speech,
        report: &dyn Fn(Source),
    ) -> Outcome {
        let Some(req) = req else {
            self.0 = None;
            return Ok(());
        };
        route(
            settings,
            req,
            cancelled,
            report,
            || download(req, settings.free_dictionary, cancelled),
            |source| self.play(req, source, cancelled),
        )
    }

    fn play(&mut self, req: &Request, source: Input<'_>, cancelled: &dyn Fn() -> bool) -> Outcome {
        if cancelled() {
            return Err(SpeechError::Cancelled);
        }
        if self.0.is_none() {
            self.0 = Some(Worker::start().map_err(|_| SpeechError::Unavailable)?);
        }
        let result = self
            .0
            .as_mut()
            .ok_or(SpeechError::Unavailable)?
            .speak(req, source, cancelled);
        if result.is_err() {
            self.0 = None
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(action: Action) -> Request {
        Request {
            id: Session::default().begin(),
            action,
            language: Language::parse("en").unwrap(),
            original: "apple".into(),
            access: Access::AllowConfigured,
        }
    }

    const BOTH: Speech = Speech {
        free_dictionary: true,
        piper: true,
    };

    fn recording() -> Option<pronunciation::Recording> {
        Some(pronunciation::Recording {
            mp3: vec![0; 128],
            credit: Credit {
                author: "speaker".into(),
                source: String::new(),
                license: "CC BY".into(),
                terms: String::new(),
            },
        })
    }

    #[test]
    #[ignore = "有声回退专项。需构建 Release，清空当前进程 GLOSEL_PIPER_DIR，使用 Windows 美式音色"]
    fn b08_missing_model_and_bad_recording_use_system() {
        assert!(std::env::var_os("GLOSEL_PIPER_DIR").is_none());
        let mut playback = Playback::default();
        for action in [Action::American, Action::Read] {
            let mut req = request(action);
            if action == Action::Read {
                req.original = "It works.".into();
                req.access = Access::LocalOnly;
            }
            let reports = std::cell::RefCell::new(Vec::new());
            route(
                BOTH,
                &req,
                &|| false,
                &|s| reports.borrow_mut().push(s),
                recording,
                |src| playback.play(&req, src, &|| false),
            )
            .unwrap();
            assert_eq!(
                reports.borrow().last(),
                Some(&Source::System { fallback: true })
            );
        }
    }

    #[test]
    #[ignore = "有声取消专项。需 Release 和 Piper，播放固定英文长句后主动停止"]
    fn b09_stop_local_model_does_not_restart_with_system() {
        let mut req = request(Action::Read);
        req.original =
            "Read at your own pace. Watch the trees by the lake and listen to the wind. "
                .repeat(3)
                .into();
        req.access = Access::LocalOnly;
        let mut playback = Playback::default();
        let start = Instant::now();
        let reports = std::cell::RefCell::new(Vec::new());
        let result = playback.process(
            Some(&req),
            &|| start.elapsed() >= Duration::from_secs(5),
            BOTH,
            &|s| reports.borrow_mut().push(s),
        );
        assert_eq!(result, Err(SpeechError::Cancelled));
        assert_eq!(*reports.borrow(), [Source::Piper]);
        assert!(playback.0.is_none());
        println!("stop_ms={}", start.elapsed().as_millis());
    }

    #[test]
    fn b07_speech_settings_are_independent_and_survive_editing() {
        use glosel_core::config::Config;
        let base = Config::parse("version=1\ntranslation.provider='google-web'").unwrap();
        assert_eq!(base.speech(), Speech::default());
        let mut draft = base.draft().map(Clone::clone);
        draft.speech = BOTH;
        let config = draft.validate().unwrap();
        assert_eq!(
            Config::parse(&config.encode().unwrap()).unwrap().speech(),
            BOTH
        );
        assert!(Config::parse("version=1\nspeech.unknown=true").is_err());
    }

    #[test]
    fn b09_offline_and_late_recordings_cannot_start_playback_or_fallback() {
        let mut req = request(Action::British);
        let cancelled = std::cell::Cell::new(false);
        assert_eq!(
            route(
                BOTH,
                &req,
                &|| cancelled.get(),
                &|_| {},
                || {
                    cancelled.set(true);
                    recording()
                },
                |_| panic!()
            ),
            Err(SpeechError::Cancelled)
        );
        for settings in [Speech::default(), BOTH] {
            if settings == BOTH {
                req.access = Access::LocalOnly;
            }
            route(
                settings,
                &req,
                &|| false,
                &|s| assert_eq!(s, Source::System { fallback: false }),
                || panic!(),
                |input| {
                    assert!(matches!(input, Input::System));
                    Ok(())
                },
            )
            .unwrap();
        }
    }

    #[test]
    fn b08_failure_falls_back_once_but_cancellation_never_does() {
        for action in [Action::American, Action::Read] {
            let mut req = request(action);
            if action == Action::Read {
                req.access = Access::LocalOnly;
            }
            for failure in [
                SpeechError::Unavailable,
                SpeechError::Timeout,
                SpeechError::Cancelled,
            ] {
                let mut attempts = 0;
                let outcome = route(
                    BOTH,
                    &req,
                    &|| false,
                    &|_| {},
                    || {
                        assert_ne!(action, Action::Read);
                        recording()
                    },
                    |input| {
                        attempts += 1;
                        match input {
                            Input::System => {
                                assert_eq!(attempts, 2);
                                Ok(())
                            }
                            Input::Recording(_) => {
                                assert_ne!(action, Action::Read);
                                Err(failure)
                            }
                            Input::Piper => {
                                assert_eq!(action, Action::Read);
                                Err(failure)
                            }
                        }
                    },
                );
                if failure == SpeechError::Cancelled {
                    assert_eq!((attempts, outcome), (1, Err(failure)));
                } else {
                    assert_eq!((attempts, outcome), (2, Ok(())));
                }
            }
        }
    }

    #[test]
    fn b09_recording_and_piper_have_separate_bounded_pipe_frames() {
        let mut session = Session::default();
        let req = request(Action::Read);
        let mut data = vec![];
        send(&mut data, &req, Input::Piper).unwrap();
        assert!(
            matches!(read(data.as_slice(),&mut session),Some(Packet::Text(r,true)) if r.access==Access::LocalOnly)
        );
        data.clear();
        assert!(send(&mut data, &req, Input::Recording(&[])).is_err());
        send(&mut data, &req, Input::Recording(&[42; 128])).unwrap();
        assert!(
            matches!(read(data.as_slice(),&mut session),Some(Packet::Recording(bytes)) if bytes==[42;128])
        );
        data[1] = 1;
        assert!(read(data.as_slice(), &mut session).is_none());
        data[1] = 0;
        data[2..6].fill(255);
        assert!(read(data.as_slice(), &mut session).is_none());
    }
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
            send(&mut data, &req, Input::System).unwrap();
            let Packet::Text(got, false) = read(data.as_slice(), &mut session).unwrap() else {
                panic!()
            };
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
