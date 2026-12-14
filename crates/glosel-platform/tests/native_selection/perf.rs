//! 同一个目标窗口分别使用固定休眠和消息唤醒。每种条件启动新子进程，区分首次和连续调用。
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    process::Stdio,
    sync::mpsc,
    time::Duration,
};

const SAMPLES: usize = 11;

#[test]
#[ignore = "交互桌面，连续改选自建 RichEdit，核对文本、空白、取消与下一次读取"]
fn rapid_selection() {
    run(Suite::Rapid);
}

const RAPID: [(usize, isize, &str); 6] = [
    (0, 5, "Hello"),
    (6, 9, "世界!"),
    (5, 6, ""),
    (3, 3, ""),
    (0, 9, "Hello 世界!"),
    (6, 9, "世界!"),
];

fn samples(suite: Suite) -> usize {
    if suite == Suite::Rapid {
        RAPID.len() * 20
    } else {
        SAMPLES
    }
}

#[test]
#[ignore = "交互桌面，仅读取自建 RichEdit"]
fn uia_performance() {
    run(Suite::UiaPerf);
}

#[test]
#[ignore = "会反复修改真实剪贴板，仅限已授权的一次性样例"]
fn edit_performance() {
    run(Suite::EditPerf);
}

pub(super) fn wait_for_input() {
    // SAFETY: 不传内核对象，句柄数量为零。到达新消息即唤醒，最多等 10 ms 以便检查退出。
    unsafe {
        MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

pub(super) fn worker(suite: Suite) {
    let parent: u32 = std::env::var("GLOSEL_PERF_PARENT")
        .unwrap()
        .parse()
        .unwrap();
    let mode = if suite == Suite::EditPerf {
        CopyMode::Edit(fixture_exe())
    } else {
        CopyMode::Off
    };
    for index in 0..samples(suite) {
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap() == 0 {
            // 父窗口校验失败后关闭管道，不能继续读取桌面。
            return;
        }
        assert_eq!(line.trim(), index.to_string());
        let target = Foreground::capture();
        let mut pid = 0;
        // SAFETY: 查询前台窗口所属进程，输出指针来自本地变量。
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        assert_eq!(pid, parent);
        assert!(target.is_current());
        let start = Instant::now();
        // 观测完整调用时长，不让快捷键的 2 秒期限截断慢样本。前台和选区校验照常执行。
        let cancelled = suite == Suite::Rapid && index % RAPID.len() == 4;
        let (result, timing) = target.measure_hotkey(&mode, || !cancelled);
        let wall = start.elapsed().as_micros();
        assert!(target.is_current());
        if suite == Suite::Rapid {
            let expected = RAPID[index % RAPID.len()].2;
            let status = if cancelled {
                assert!(matches!(result, Err(SelectionError::Changed)));
                "cancelled"
            } else if expected.is_empty() {
                assert!(matches!(result, Err(SelectionError::Empty)));
                "empty"
            } else {
                assert!(
                    matches!(result, Ok((value,SelectionSource::Focused)) if value == expected)
                );
                "matched"
            };
            println!("PERF index={index} status={status} wall_us={wall}");
            std::io::stdout().flush().unwrap();
            continue;
        }
        let (value, source) = result.unwrap();
        match source {
            SelectionSource::EditCopy if suite == Suite::EditPerf => {
                assert!(value == "GloselAlpha\r\nGloselBravo");
            }
            SelectionSource::Focused if suite == Suite::UiaPerf => {
                assert!(value == if index % 2 == 0 { "Hello" } else { "世界!" });
            }
            _ => panic!("取词来源不符合预期"),
        }
        println!("PERF index={index} source={source:?} wall_us={wall} {timing}");
        std::io::stdout().flush().unwrap();
    }
}

pub(super) fn compare(suite: Suite, host: HWND, field: HWND) {
    let copy = suite == Suite::EditPerf;
    let name = if suite == Suite::Rapid {
        "perf::rapid_selection"
    } else if copy {
        "perf::edit_performance"
    } else {
        "perf::uia_performance"
    };
    let mut previous = if copy {
        fixture_sequence(host)
    } else {
        sequence()
    };
    assert_ne!(previous, 0);
    for pump in ["poll", "event"] {
        if suite == Suite::Rapid && pump == "poll" {
            continue;
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", name, "--nocapture"])
            .env("GLOSEL_PERF_PARENT", std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, receive) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.starts_with("PERF ") && send.send(line).is_err() {
                    break;
                }
            }
        });
        for index in 0..samples(suite) {
            let (start, end) = if suite == Suite::Rapid {
                let (start, end, _) = RAPID[index % RAPID.len()];
                (start, end)
            } else if copy {
                (0, 24)
            } else if index % 2 == 0 {
                (0, 5)
            } else {
                (6, 9)
            };
            let bounds = (end << 16) | start as isize;
            // SAFETY: 本线程创建的固定样例控件。先核对窗口和选区，子进程才可以读取。
            unsafe {
                assert_eq!(GetForegroundWindow(), host);
                SetFocus(field);
                SendMessageW(field, EM_SETSEL, start, end);
                assert_eq!(GetFocus(), field);
                assert_eq!(SendMessageW(field, EM_GETSEL, 0, 0), bounds);
            }
            COPY_REQUESTS.set(0);
            if copy {
                assert_eq!(fixture_sequence(host), previous);
                ALLOWED_SEQUENCE.set(previous);
            }
            writeln!(child.stdin.as_mut().unwrap(), "{index}").unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let line = loop {
                // SAFETY: 在父窗口所属线程处理本线程队列中的消息。
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                match receive.try_recv() {
                    Ok(line) => break line,
                    Err(mpsc::TryRecvError::Disconnected) => panic!("取词子进程提前退出"),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("单次测量超时");
                }
                if pump == "poll" {
                    std::thread::sleep(Duration::from_millis(10));
                } else {
                    wait_for_input();
                }
            };
            ALLOWED_SEQUENCE.set(0);
            assert_eq!(COPY_REQUESTS.get(), u32::from(copy));
            // SAFETY: 同一线程核对原样例窗口、焦点和选区。
            unsafe {
                assert_eq!(GetForegroundWindow(), host);
                assert_eq!(GetFocus(), field);
                assert_eq!(SendMessageW(field, EM_GETSEL, 0, 0), bounds);
            }
            if copy {
                let restored = fixture_sequence(host);
                assert_ne!(restored, previous);
                previous = restored;
            } else {
                assert_eq!(sequence(), previous);
            }
            println!("pump={pump} {line}");
        }
        assert!(child.wait().unwrap().success());
        reader.join().unwrap();
    }
}
