//! Win32 快照验证。访问桌面的测试必须显式运行，写入测试仅用公开样例。
use super::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP};

const TOKEN: &str = "GLOSEL-P02-TEST-42";
type TestResult<T = ()> = Result<T, CopyError>;

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn text(s: &str) -> TestResult<Snapshot> {
    Ok(Snapshot(vec![(UNICODE, Block::duplicate(&wide(s))?)]))
}

fn registered(name: &str) -> TestResult<u32> {
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: 格式名为测试内固定的、以零结尾的 UTF-16 字符串。
    let id = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    if id == 0 {
        return Err(CopyError::Unavailable);
    }
    Ok(id)
}

// 每一步使用上一步提交的序号和所有者。清理也必须通过同一检查。
struct Session {
    window: Window,
    other: Window,
    expected: u32,
    owner: HWND,
    initial: Option<Snapshot>,
}

impl Session {
    fn start(window: Window, initial: Snapshot, expected: u32, owner: HWND) -> TestResult<Self> {
        Ok(Self {
            window,
            other: Window::new()?,
            expected,
            owner,
            initial: Some(initial),
        })
    }

    fn checked(&self) -> TestResult<Locked<'_>> {
        let lock = self.window.lock()?;
        if let Err(error) = verify_update(self.expected, self.owner, sequence(), lock.owner()) {
            println!(
                "STOP check owner_same={} sequence_same={}",
                self.owner == lock.owner(),
                self.expected == sequence()
            );
            return Err(error);
        }
        Ok(lock)
    }

    fn replace(&mut self, sample: Snapshot, other: bool, expected: &str) -> TestResult {
        let window = if other { &self.other } else { &self.window };
        let empty = sample.0.is_empty();
        let lock = window.lock()?;
        lock.restore(self.expected, self.owner, sample)
            .inspect_err(|_| {
                println!(
                    "STOP prewrite owner_same={} sequence_same={}",
                    self.owner == lock.owner(),
                    self.expected == sequence()
                );
            })?;
        // 本测试主动发布数据，CloseClipboard 之后才完成这一笔写入。
        // 重新持锁确认仍由本次专用窗口拥有，绝不接纳其他窗口发布的数据。
        drop(lock);
        let committed = window.lock()?;
        let seq = sequence();
        if seq == 0 || committed.owner() != window.0 {
            return Err(CopyError::Changed);
        }
        if (!empty && committed.text()? != expected) || seq != sequence() {
            return Err(CopyError::Changed);
        }
        self.owner = window.0;
        self.expected = seq;
        Ok(())
    }

    fn verify_text(&self, expected: &str) -> TestResult {
        if self.checked()?.text()? != expected {
            return Err(CopyError::Unavailable);
        }
        Ok(())
    }

    fn run(&mut self) -> TestResult {
        let start = Instant::now();
        let html = registered("HTML Format")?;
        let rtf = registered("Rich Text Format")?;
        let html_data = html_sample();
        let rtf_data = b"{\\rtf1\\ansi\\b Glosel}\0";
        let url = wide("https://example.invalid/Glosel");
        let web = [
            (html, html_data.as_bytes()),
            (rtf, rtf_data.as_slice()),
            (registered("UniformResourceLocatorW")?, url.as_slice()),
            (
                registered("Chromium internal source RFH token")?,
                b"\0Glosel\xff\0sample",
            ),
            (
                registered("Chromium internal source URL")?,
                b"https://example.invalid/\0",
            ),
            (
                registered("Web Custom Format Map")?,
                br#"{"text/example":"Web Custom Format0"}"#,
            ),
            (registered("Web Custom Format0")?, b"Glosel\0sample"),
        ];
        let mut rich = text("Glosel")?;
        for (id, data) in web {
            rich.0.push((id, Block::duplicate(data)?));
        }
        self.replace(rich, false, "Glosel")?;
        let (_, saved) = self.checked()?.save()?;
        self.replace(text("选区🦀\r\nB")?, true, "选区🦀\r\nB")?;
        self.verify_text("选区🦀\r\nB")?;
        self.replace(saved, false, "Glosel")?;
        self.verify_text("Glosel")?;
        for (id, expected) in web {
            self.checked()?.read(id, LIMIT, |data| {
                if !data.starts_with(expected) {
                    return Err(CopyError::RestoreFailed);
                }
                Ok(())
            })?;
        }
        println!(
            "PASS Unicode + HTML + RTF + browser formats, elapsed_us={}",
            start.elapsed().as_micros()
        );

        for (kind, id, data) in [
            ("DIB", u32::from(CF_DIB), image_sample()),
            ("HDROP", u32::from(CF_HDROP), file_sample()),
            ("unknown", registered("Glosel.P02.Unsupported")?, vec![7; 8]),
        ] {
            let mut mixed = text("public")?;
            mixed.0.push((id, Block::duplicate(&data)?));
            self.replace(mixed, true, "public")?;
            let lock = self.checked()?;
            if !matches!(lock.save(), Err(CopyError::UnsafeSnapshot)) {
                return Err(CopyError::UnsafeSnapshot);
            }
            // 只读取本测试写入的三种 HGLOBAL，不访问系统合成的位图句柄。
            lock.read(id, LIMIT, |bytes| {
                if bytes.starts_with(&data) {
                    Ok(())
                } else {
                    Err(CopyError::Changed)
                }
            })?;
            drop(lock);
            self.checked()?;
            println!("PASS skip {kind}, sequence unchanged");
        }

        for same_window in [true, false] {
            self.replace(text("original")?, false, "original")?;
            let (_, saved) = self.checked()?.save()?;
            self.replace(text("selection")?, true, "selection")?;
            let stale = (self.expected, self.owner);
            self.replace(text("newer")?, same_window, "newer")?;
            let result = self.checked()?.restore(stale.0, stale.1, saved);
            if !matches!(result, Err(CopyError::Changed)) {
                return Err(CopyError::RestoreFailed);
            }
            self.verify_text("newer")?;
            println!("PASS preserve newer write, same_window={same_window}");
        }
        let held = self.checked()?;
        let blocked = thread::spawn(|| -> TestResult<u128> {
            let contender = Window::new()?;
            let start = Instant::now();
            if matches!(contender.lock(), Err(CopyError::Unavailable)) {
                Ok(start.elapsed().as_millis())
            } else {
                Err(CopyError::Changed)
            }
        });
        let elapsed = blocked.join().map_err(|_| CopyError::Unavailable)??;
        drop(held);
        self.checked()?;
        println!("PASS busy clipboard, elapsed_ms={elapsed}");
        Ok(())
    }

    fn finish(&mut self) -> TestResult {
        let initial = self.initial.take().ok_or(CopyError::Unavailable)?;
        self.replace(initial, false, TOKEN)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.initial.is_some() && (self.owner == self.window.0 || self.owner == self.other.0) {
            let _ = self.finish();
        }
    }
}

fn html_sample() -> String {
    let header = |a, b, c, d| {
        format!(
            "Version:1.0\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n"
        )
    };
    let prefix = "<html><body><!--StartFragment-->";
    let fragment = "<b>Glosel</b>";
    let suffix = "<!--EndFragment--></body></html>";
    let a = header(0, 0, 0, 0).len();
    let c = a + prefix.len();
    let d = c + fragment.len();
    format!(
        "{}{prefix}{fragment}{suffix}\0",
        header(a, d + suffix.len(), c, d)
    )
}

fn image_sample() -> Vec<u8> {
    // 一像素 24 位 DIB，含四字节对齐的像素行。
    let mut data = vec![0; 44];
    data[0] = 40;
    data[4] = 1;
    data[8] = 1;
    data[12] = 1;
    data[14] = 24;
    data[40] = 255;
    data
}

fn file_sample() -> Vec<u8> {
    // DROPFILES 仅含虚构路径，既不创建也不打开文件。
    let mut data = vec![0; 20];
    data[0] = 20;
    data[16] = 1;
    data.extend(wide("C:\\Glosel-P02-fixture.txt\0"));
    data
}

pub(super) fn isolated(window: Window) -> TestResult {
    let owner = window.0;
    let mut session = Session::start(window, Snapshot(Vec::new()), sequence(), owner)?;
    session.run()?;
    session.finish()?;
    if !session.checked()?.formats()?.is_empty() {
        return Err(CopyError::RestoreFailed);
    }
    Ok(())
}

fn with_fixture(run: impl FnOnce(&mut Session) -> TestResult) -> TestResult {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: 与本线程成功的初始化严格配对。
            unsafe { CoUninitialize() };
        }
    }
    // SAFETY: 当前测试线程使用 MTA 查询记事本标记策略。
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|_| CopyError::Unavailable)?;
    let _apartment = Apartment;
    let window = Window::new()?;
    let lock = window.lock()?;
    let owner = lock.owner();
    if !super::super::native::notepad_owner(owner) {
        println!("STOP owner_not_notepad");
        return Err(CopyError::Skipped);
    }
    if !plain_text_formats(&lock.formats()?) || lock.text()? != TOKEN {
        println!("STOP fixture_mismatch");
        return Err(CopyError::Skipped);
    }
    let (expected, saved) = lock.save()?;
    if lock.owner() != owner || lock.text()? != TOKEN {
        return Err(CopyError::Changed);
    }
    drop(lock);
    println!("PASS fixture verified");
    let mut session = Session::start(window, saved, expected, owner)?;
    let result = run(&mut session);
    if session.initial.is_some() {
        session.finish()?;
        session.verify_text(TOKEN)?;
        println!("PASS original fixture restored");
    }
    result
}

#[test]
#[ignore = "仅限明确授权后手动运行，必须先在记事本复制指定样例"]
fn guarded_desktop() -> TestResult {
    with_fixture(Session::run)
}

#[test]
#[ignore = "需先从记事本复制样例，看到 READY 后在记事本再次复制"]
fn notepad_rewrite() -> TestResult {
    with_fixture(|session| {
        session.replace(text("original")?, false, "original")?;
        let (_, stale) = session.checked()?.save()?;
        session.replace(text("selection")?, true, "selection")?;
        println!("READY 在记事本再次复制指定样例，最多等待 60 秒");
        let start = Instant::now();
        while sequence() == session.expected {
            if start.elapsed() >= Duration::from_secs(60) {
                return Err(CopyError::Empty);
            }
            thread::sleep(Duration::from_millis(10));
        }
        // 新写入优先于清理。仅在外部写入确为约定样例时才验证过期恢复请求。
        session.initial = None;
        let lock = session.window.lock()?;
        let owner = lock.owner();
        if !super::super::native::notepad_owner(owner)
            || !plain_text_formats(&lock.formats()?)
            || lock.text()? != TOKEN
        {
            return Err(CopyError::Changed);
        }
        let before = sequence();
        let result = lock.restore(session.expected, session.owner, stale);
        if !matches!(result, Err(CopyError::Changed))
            || sequence() != before
            || lock.owner() != owner
            || lock.text()? != TOKEN
        {
            return Err(CopyError::RestoreFailed);
        }
        println!("PASS external Notepad write preserved, sequence and owner unchanged");
        Ok(())
    })
}

fn compare_block(block: &Block, bytes: &[u8]) -> TestResult {
    // SAFETY: 快照由本线程独占，检查实际分配长度后短暂锁定，只读比较。
    unsafe {
        if GlobalSize(block.0) != bytes.len() {
            return Err(CopyError::Changed);
        }
        let ptr = GlobalLock(block.0);
        if ptr.is_null() {
            return Err(CopyError::Unavailable);
        }
        let equal = std::slice::from_raw_parts(ptr.cast::<u8>(), bytes.len()) == bytes;
        GlobalUnlock(block.0);
        equal.then_some(()).ok_or(CopyError::Changed)
    }
}

// 只使用私有内存，不打开系统剪贴板。来源标识和自定义数据可能包含零字节和非 UTF-8 内容。
#[test]
fn binary_snapshot_preserves_bytes_beyond_nul() -> TestResult {
    let mut bytes = [0, 0xff, 0x93, 0, 4, 0, 5, 0, 6, 7, 8, 9, 0, 1, 2, 3];
    let block = Block::duplicate(&bytes)?;
    compare_block(&block, &bytes)?;
    bytes[15] ^= 1;
    assert!(matches!(
        compare_block(&block, &bytes),
        Err(CopyError::Changed)
    ));
    Ok(())
}

// 只读核对系统当前暴露的格式与 HGLOBAL 字节。既不记录数据，也不写回快照。
fn compare_blocks(lock: &Locked<'_>, saved: &Snapshot) -> TestResult {
    let ids = lock.formats()?;
    if !ids.iter().copied().eq(saved.0.iter().map(|(id, _)| *id)) {
        return Err(CopyError::Changed);
    }
    for (id, block) in &saved.0 {
        lock.read(*id, LIMIT, |bytes| compare_block(block, bytes))?;
    }
    Ok(())
}

#[test]
#[ignore = "需明确授权后只读备份当前桌面剪贴板，可选等待一次外部取词后比对"]
fn compare_desktop_snapshot() -> TestResult {
    let window = Window::new()?;
    let (original, saved) = {
        let lock = window.lock()?;
        let (original, saved) = lock.save()?;
        compare_blocks(&lock, &saved)?;
        if original != sequence() {
            return Err(CopyError::Changed);
        }
        (original, saved)
    };
    println!("READY formats={} byte_match=true", saved.0.len());
    if std::env::var_os("GLOSEL_VERIFY_RESTORE").as_deref() != Some("1".as_ref()) {
        return Ok(());
    }
    let start = Instant::now();
    while sequence() == original {
        if start.elapsed() > Duration::from_secs(60) {
            return Err(CopyError::Unavailable);
        }
        thread::sleep(Duration::from_millis(15));
    }
    // 只观测下一次变化。先给受限复制事务时间完成，不持锁阻塞读取或恢复。
    thread::sleep(Duration::from_millis(1500));
    let lock = window.lock()?;
    let after = sequence();
    if after == 0 || after == original {
        return Err(CopyError::Changed);
    }
    compare_blocks(&lock, &saved)?;
    if sequence() != after {
        return Err(CopyError::Changed);
    }
    println!(
        "PASS formats={} order_match=true byte_match=true",
        saved.0.len()
    );
    Ok(())
}
