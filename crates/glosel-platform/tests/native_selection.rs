//! 仅在交互桌面手动运行。父进程提供测试控件，子进程通过真实 UIA 读取。
#![cfg(windows)]
#[path = "native_selection/perf.rs"]
mod perf;

use glosel_platform::{
    Foreground, SelectionError, SelectionSource,
    copy::{CopyError, CopyMode},
};
use std::{cell::Cell, process::Command, ptr::null_mut, time::Instant};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
    UI::{
        Controls::{EM_GETSEL, EM_SETSEL},
        Input::KeyboardAndMouse::{GetFocus, SetFocus},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

thread_local! {
    // 子类过程始终在父进程的窗口线程执行。序号为零时一律拦截。
    static COPY_REQUESTS: Cell<u32> = const { Cell::new(0) };
    static ALLOWED_SEQUENCE: Cell<u32> = const { Cell::new(0) };
    static BLUR_TO: Cell<HWND> = const { Cell::new(null_mut()) };
    static RESELECT: Cell<bool> = const { Cell::new(false) };
    static MUTATION: Cell<Option<&'static str>> = const { Cell::new(None) };
    static COPY_DELAY: Cell<u64> = const { Cell::new(0) };
}

const TOKEN: &str = "GLOSEL-P02-TEST-42";
const CHANGE_FIXTURE: u32 = WM_APP + 27;

// 父进程只在一次只读测试中响应一次信号。消息不携带句柄或文本。
unsafe extern "system" fn change_fixture(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _: usize,
    field: usize,
) -> isize {
    // SAFETY: 控件由本线程创建，子类过程与父窗口同寿命。只修改自建 RichEdit。
    unsafe {
        if message == CHANGE_FIXTURE {
            let field = field as HWND;
            if GetForegroundWindow() != hwnd || GetFocus() != field {
                return 0;
            }
            match MUTATION.take() {
                Some("uia_reselect") => {
                    SendMessageW(field, EM_SETSEL, 6, 9);
                }
                Some("uia_rewrite") => {
                    if SetWindowTextW(field, windows_sys::core::w!("Other 世界!")) == 0 {
                        return 0;
                    }
                    SendMessageW(field, EM_SETSEL, 0, 5);
                }
                Some("uia_blur") => {
                    SetFocus(BLUR_TO.replace(null_mut()));
                }
                _ => return 0,
            }
            return 1;
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn sequence() -> u32 {
    // SAFETY: 只查询系统序号，无指针参数。
    unsafe { GetClipboardSequenceNumber() }
}

// 只比较一次性公开标记和终止符，不解码或输出其他剪贴板内容。
fn fixture_sequence(host: HWND) -> u32 {
    let expected: Vec<u16> = TOKEN.encode_utf16().chain([0]).collect();
    let before = sequence();
    assert_ne!(before, 0);
    // 高频复测时，其他程序可能短暂持锁。只在原序号仍有效时等待，不把新写入当成样例。
    let deadline = Instant::now() + std::time::Duration::from_millis(80);
    // SAFETY: 使用本线程创建的样例窗口。只有打开成功才进入下方成对关闭的代码。
    while unsafe { OpenClipboard(host) } == 0 {
        assert!(
            Instant::now() < deadline && sequence() == before,
            "剪贴板被占用或已变化，停止测试"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // SAFETY: 使用本线程的测试窗口打开剪贴板。只在持锁且容量足够时比较固定长度的
    // Unicode 文本，解锁后不再持有借用，关闭剪贴板后才断言。
    let matches = unsafe {
        let block = if sequence() == before {
            GetClipboardData(u32::from(CF_UNICODETEXT))
        } else {
            null_mut()
        };
        let ok = if !block.is_null() && GlobalSize(block) >= expected.len() * 2 {
            let ptr = GlobalLock(block);
            if ptr.is_null() {
                false
            } else {
                let same =
                    std::slice::from_raw_parts(ptr.cast::<u16>(), expected.len()) == expected;
                GlobalUnlock(block);
                same
            }
        } else {
            false
        };
        CloseClipboard() != 0 && ok
    };
    assert!(
        matches && sequence() == before,
        "样例不匹配或剪贴板已变化，停止测试"
    );
    before
}

// 只允许明确启用的普通 Edit 在本轮样例序号下处理一次 WM_COPY。
unsafe extern "system" fn guard_copy(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _: usize,
    allow: usize,
) -> isize {
    if message == WM_COPY {
        COPY_REQUESTS.set(COPY_REQUESTS.get() + 1);
        let expected = ALLOWED_SEQUENCE.replace(0);
        if allow == 0 || expected == 0 || sequence() != expected {
            return 0;
        }
        let delay = COPY_DELAY.replace(0);
        if delay != 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            // SAFETY: 延迟后重新核对自建控件焦点和剪贴板，条件变化则不再写入。
            if sequence() != expected || unsafe { GetFocus() } != hwnd {
                return 0;
            }
        }
        // SAFETY: 仅让本线程自建的普通 Edit 处理原消息。失焦场景切换到同窗口兄弟控件。
        unsafe {
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            let next = BLUR_TO.replace(null_mut());
            if !next.is_null() {
                SetFocus(next);
            }
            if RESELECT.replace(false) {
                SendMessageW(hwnd, EM_SETSEL, 6, 9);
            }
            return result;
        }
    }
    // SAFETY: 在控件所属线程内将原消息和参数交还系统子类过程。
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[test]
#[ignore = "需要交互桌面，短暂显示测试窗口"]
fn native_selection() {
    run(Suite::ReadOnly);
}

#[test]
#[ignore = "交互桌面，在 UIA 读取期间切换自建 RichEdit 的选区、文字或焦点"]
fn uia_stability() {
    run(Suite::Stability);
}

#[test]
#[ignore = "会修改真实剪贴板，仅限先复制指定可丢弃样例后单独运行"]
fn classic_edit_copy() {
    run(Suite::Copy);
}

#[test]
#[ignore = "需要先授权并复制公开样例，故意让同一标记的写入晚于观察期限"]
fn classic_edit_late() {
    run(Suite::Late);
}

#[test]
#[ignore = "需复制指定样例，另行启动 Glosel 并在测试窗口按 Alt+Q"]
fn classic_edit_hotkey() {
    run(Suite::Hotkey);
}

#[derive(Clone, Copy, PartialEq)]
enum Suite {
    ReadOnly,
    Stability,
    Rapid,
    Late,
    Copy,
    Hotkey,
    UiaPerf,
    EditPerf,
}

fn run(suite: Suite) {
    if matches!(suite, Suite::UiaPerf | Suite::EditPerf | Suite::Rapid)
        && std::env::var_os("GLOSEL_PERF_PARENT").is_some()
    {
        perf::worker(suite);
        return;
    }
    if let Ok(case) = std::env::var("GLOSEL_UIA_FIXTURE") {
        check_selection(&case);
        return;
    }
    // SAFETY: 父窗口和子控件均在本线程创建、处理消息并销毁。选区只作用于测试控件。
    unsafe {
        let host = CreateWindowExW(
            0,
            windows_sys::core::w!("#32770"),
            windows_sys::core::w!("Glosel UIA"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            380,
            320,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(!host.is_null());
        assert!(
            !windows_sys::Win32::System::LibraryLoader::LoadLibraryW(windows_sys::core::w!(
                "Msftedit.dll"
            ))
            .is_null()
        );
        let edit = |y, style, class| {
            CreateWindowExW(
                0,
                class,
                windows_sys::core::w!("Hello 世界!"),
                WS_CHILD | WS_VISIBLE | WS_BORDER | style,
                12,
                y,
                300,
                30,
                host,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        let normal = edit(
            10,
            ES_MULTILINE as u32,
            windows_sys::core::w!("RICHEDIT50W"),
        );
        let protected = edit(50, ES_PASSWORD as u32, windows_sys::core::w!("RICHEDIT50W"));
        let classic = edit(90, 0, windows_sys::core::w!("EDIT"));
        let classic_password = edit(130, ES_PASSWORD as u32, windows_sys::core::w!("EDIT"));
        assert!(!classic.is_null() && !classic_password.is_null());
        assert!(!normal.is_null() && !protected.is_null());
        if suite == Suite::Stability {
            assert_ne!(
                SetWindowSubclass(host, Some(change_fixture), 2, normal as usize),
                0
            );
        }
        let lines = CreateWindowExW(
            0,
            windows_sys::core::w!("EDIT"),
            windows_sys::core::w!("GloselAlpha\r\nGloselBravo"),
            WS_CHILD | WS_VISIBLE | WS_BORDER | ES_MULTILINE as u32 | ES_NOHIDESEL as u32,
            12,
            170,
            300,
            65,
            host,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(!lines.is_null());
        for field in [normal, protected, classic_password] {
            assert_ne!(SetWindowSubclass(field, Some(guard_copy), 1, 0), 0);
        }
        for field in [classic, lines] {
            assert_ne!(SetWindowSubclass(field, Some(guard_copy), 1, 1), 0);
        }
        SetForegroundWindow(host);
        // Windows 可能拒绝后台进程切换前台窗口。只等待测试人员主动激活，绝不读取其他窗口。
        let until = Instant::now() + std::time::Duration::from_secs(60);
        while GetForegroundWindow() != host && Instant::now() < until {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            if IsWindow(host) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // 等待对话框激活时的默认选中动作结束，再设置待测选区。
        let settled = Instant::now() + std::time::Duration::from_millis(700);
        while Instant::now() < settled {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        SetFocus(normal);
        assert_eq!(GetForegroundWindow(), host, "测试窗口没有获得前台焦点");
        assert_eq!(GetFocus(), normal);
        let original = Foreground::capture();
        assert!(original.is_current());
        SetFocus(protected);
        assert_eq!(GetFocus(), protected);
        assert!(!original.is_current());
        assert!(matches!(original.read(), Err(SelectionError::Changed)));
        println!("同窗口切换焦点后拒绝过期请求");
        if matches!(suite, Suite::UiaPerf | Suite::EditPerf | Suite::Rapid) {
            perf::compare(
                suite,
                host,
                if suite != Suite::EditPerf {
                    normal
                } else {
                    lines
                },
            );
            DestroyWindow(host);
            return;
        }
        if suite == Suite::Hotkey {
            SetFocus(lines);
            SendMessageW(lines, EM_SETSEL, 0, 24);
            let before = fixture_sequence(host);
            ALLOWED_SEQUENCE.set(before);
            println!("READY --copy-edit {} --check", fixture_exe());
            let deadline = Instant::now() + std::time::Duration::from_secs(120);
            let mut copied_at = None;
            while IsWindow(host) != 0 && Instant::now() < deadline {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if COPY_REQUESTS.get() != 0 && sequence() != before {
                    // 等待取词线程恢复并完成焦点复核，再检查原样例。
                    if copied_at
                        .get_or_insert_with(Instant::now)
                        .elapsed()
                        .as_secs()
                        >= 3
                    {
                        break;
                    }
                }
                perf::wait_for_input();
            }
            assert_eq!(COPY_REQUESTS.get(), 1);
            assert_ne!(fixture_sequence(host), before);
            assert_eq!(GetForegroundWindow(), host);
            assert_eq!(GetFocus(), lines);
            assert_eq!(SendMessageW(lines, EM_GETSEL, 0, 0), 24 << 16);
            println!("PASS hotkey WM_COPY=1 restored=true selection_stable=true");
            DestroyWindow(host);
            return;
        }
        let baseline = [
            ("latin", normal, 0, 5),
            ("chinese", normal, 6, 9),
            ("latin", normal, 0, 5),
            ("blank", normal, 5, 6),
            ("empty", normal, 3, 3),
            ("password", protected, 0, 5),
            ("password_copy", protected, 0, 5),
            ("classic", classic, 0, 5),
            ("wrong_app", classic, 0, 5),
            ("cancelled", classic, 0, 5),
            ("classic_empty", classic, 3, 3),
            ("rich_allowed", normal, 0, 5),
            ("classic_password", classic_password, 0, 5),
            ("classic_password_copy", classic_password, 0, 5),
        ];
        let copies = [
            ("edit_latin", classic, 0, 5),
            ("edit_chinese", classic, 6, 9),
            ("edit_lines", lines, 0, 24),
            ("edit_blank", classic, 5, 6),
            ("edit_blur", classic, 0, 5),
            ("edit_reselect", classic, 0, 5),
            ("edit_cancel_after", classic, 0, 5),
            ("edit_slow", classic, 0, 5),
            ("edit_latin", classic, 0, 5),
        ];
        let races = [
            ("uia_reselect", normal, 0, 5),
            ("uia_rewrite", normal, 0, 5),
            ("uia_blur", normal, 0, 5),
            ("uia_cancel", normal, 0, 5),
            ("latin", normal, 0, 5),
        ];
        let late = [("edit_late", classic, 0, 18), ("edit_latin", classic, 0, 5)];
        let writing = matches!(suite, Suite::Copy | Suite::Late);
        let (test, cases) = if suite == Suite::Late {
            ("classic_edit_late", late.as_slice())
        } else if writing {
            ("classic_edit_copy", copies.as_slice())
        } else if suite == Suite::Stability {
            ("uia_stability", races.as_slice())
        } else {
            ("native_selection", baseline.as_slice())
        };
        let mut previous = sequence();
        for &(case, field, start, end) in cases {
            SetFocus(field);
            if suite == Suite::Late {
                // 迟到写入只发布同一公开标记。子进程返回时序号应未变，
                // 父进程完成迟到写入后则必须改变，不能把文本相同误当成已恢复。
                let value = if case == "edit_late" {
                    windows_sys::core::w!("GLOSEL-P02-TEST-42")
                } else {
                    windows_sys::core::w!("Hello 世界!")
                };
                assert_ne!(SetWindowTextW(field, value), 0);
            }
            if suite == Suite::Stability {
                assert_ne!(
                    SetWindowTextW(normal, windows_sys::core::w!("Hello 世界!")),
                    0
                );
                if matches!(case, "uia_reselect" | "uia_rewrite" | "uia_blur") {
                    MUTATION.set(Some(case));
                }
                if case == "uia_blur" {
                    BLUR_TO.set(protected);
                }
            }
            SendMessageW(field, EM_SETSEL, start, end);
            let bounds = (end << 16) | start as isize;
            assert_eq!(SendMessageW(field, EM_GETSEL, 0, 0), bounds);
            COPY_REQUESTS.set(0);
            if writing {
                assert_eq!(fixture_sequence(host), previous);
                ALLOWED_SEQUENCE.set(previous);
                if case == "edit_blur" {
                    BLUR_TO.set(normal);
                }
                RESELECT.set(case == "edit_reselect");
                COPY_DELAY.set(match case {
                    "edit_slow" => 300,
                    "edit_late" => 1300,
                    _ => 0,
                });
            }
            let mut worker = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", test, "--nocapture"])
                .env("GLOSEL_UIA_FIXTURE", case)
                .env("GLOSEL_UIA_PARENT", std::process::id().to_string())
                .spawn()
                .unwrap();
            let mut msg = MSG::default();
            let begin = Instant::now();
            loop {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                if let Some(status) = worker.try_wait().unwrap() {
                    ALLOWED_SEQUENCE.set(0);
                    assert_eq!(COPY_REQUESTS.get(), u32::from(writing), "{case}");
                    assert!(MUTATION.get().is_none());
                    let expected = if matches!(case, "edit_reselect" | "uia_reselect") {
                        (9 << 16) | 6
                    } else {
                        bounds
                    };
                    assert_eq!(SendMessageW(field, EM_GETSEL, 0, 0), expected);
                    assert_eq!(GetForegroundWindow(), host);
                    assert_eq!(
                        GetFocus(),
                        match case {
                            "edit_blur" => normal,
                            "uia_blur" => protected,
                            _ => field,
                        }
                    );
                    if writing {
                        let restored = fixture_sequence(host);
                        assert_ne!(restored, previous);
                        previous = restored;
                        if case == "edit_late" {
                            assert_eq!(
                                windows_sys::Win32::System::DataExchange::GetClipboardOwner(),
                                field
                            );
                            println!(
                                "edit_late WM_COPY=1 late_write=true owner_is_edit=true restored=false"
                            );
                        } else {
                            println!("{case} WM_COPY=1 restored=true selection_as_expected=true");
                        }
                    }
                    assert!(status.success(), "{case}");
                    break;
                }
                if begin.elapsed().as_secs() > 10 {
                    let _ = worker.kill();
                    let _ = worker.wait();
                    panic!("控件测试超时");
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        DestroyWindow(host);
    }
}

fn fixture_exe() -> String {
    std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn check_selection(case: &str) {
    let parent: u32 = std::env::var("GLOSEL_UIA_PARENT").unwrap().parse().unwrap();
    let target = Foreground::capture();
    let mut pid = 0;
    // SAFETY: 只核对当前窗口所属进程和剪贴板序号，不读取剪贴板内容。
    let before = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        assert_eq!(pid, parent, "测试窗口未获得焦点");
        GetClipboardSequenceNumber()
    };
    assert_ne!(before, 0, "无法验证剪贴板序号");
    let writing = case.starts_with("edit_");
    let mode = match case {
        "wrong_app" => CopyMode::Edit("Glosel-non-target.exe".into()),
        "password_copy"
        | "classic_password_copy"
        | "classic_empty"
        | "rich_allowed"
        | "cancelled" => CopyMode::Edit(fixture_exe()),
        _ if writing => CopyMode::Edit(fixture_exe()),
        _ => CopyMode::Off,
    };
    let start = Instant::now();
    let calls = Cell::new(0usize);
    let result = target.read_for_hotkey(&mode, || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 && matches!(case, "uia_reselect" | "uia_rewrite" | "uia_blur") {
            let mut response = 0;
            // SAFETY: 仅通知已确认属于测试父进程的前台样例窗口，消息无指针，等待有上限。
            unsafe {
                let host = GetForegroundWindow();
                let mut owner = 0;
                GetWindowThreadProcessId(host, &mut owner);
                assert_eq!(owner, parent);
                assert!(target.is_current());
                assert_ne!(
                    SendMessageTimeoutW(
                        host,
                        CHANGE_FIXTURE,
                        0,
                        0,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        1000,
                        &mut response
                    ),
                    0
                );
            }
            assert_eq!(response, 1);
        }
        match case {
            "cancelled" => false,
            "uia_cancel" => calls.get() < 2,
            "edit_cancel_after" => sequence() == before,
            _ => true,
        }
    });
    println!("{case} {:?}", start.elapsed());
    match &result {
        Ok((_, source)) => println!("source={source:?}"),
        Err(error) => println!("{error}"),
    }
    assert_eq!(sequence() != before, writing && case != "edit_late");
    assert_eq!(
        target.is_current(),
        !matches!(case, "edit_blur" | "uia_blur")
    );
    match case {
        "latin" | "rich_allowed" => {
            assert!(matches!(result, Ok((s, SelectionSource::Focused)) if s == "Hello"))
        }
        "chinese" => assert!(matches!(result, Ok((s, SelectionSource::Focused)) if s == "世界!")),
        "empty" | "blank" | "classic_empty" | "edit_blank" => {
            assert!(matches!(result, Err(SelectionError::Empty)))
        }
        "cancelled" | "uia_reselect" | "uia_rewrite" | "uia_cancel" | "uia_blur" => {
            assert!(matches!(result, Err(SelectionError::Changed)))
        }
        "edit_blur" | "edit_reselect" | "edit_cancel_after" => assert!(matches!(
            result,
            Err(SelectionError::Copy(CopyError::Changed))
        )),
        "edit_late" => {
            assert!(matches!(
                result,
                Err(SelectionError::Copy(CopyError::RestoreFailed))
            ));
            assert!(start.elapsed() >= std::time::Duration::from_millis(850));
        }
        "edit_latin" | "edit_slow" => {
            if case == "edit_slow" {
                assert!(start.elapsed() >= std::time::Duration::from_millis(300));
            }
            assert!(matches!(result, Ok((s, SelectionSource::EditCopy)) if s == "Hello"))
        }
        "edit_chinese" => {
            assert!(matches!(result, Ok((s, SelectionSource::EditCopy)) if s == "世界!"))
        }
        "edit_lines" => assert!(
            matches!(result, Ok((s, SelectionSource::EditCopy)) if s == "GloselAlpha\r\nGloselBravo")
        ),
        // 经典 Edit 在部分系统未提供 TextPattern。绝不能用其他内容填补。
        "classic" | "wrong_app" => assert!(
            matches!(result, Err(SelectionError::Unsupported))
                || matches!(result, Ok((s, SelectionSource::Focused)) if s == "Hello")
        ),
        "password" | "classic_password" | "password_copy" | "classic_password_copy" => {
            assert!(matches!(result, Err(SelectionError::Protected)));
        }
        _ => panic!("未知测试场景"),
    }
}
