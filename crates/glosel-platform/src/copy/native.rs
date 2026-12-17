//! 手动快捷键专用的 Win32 复制后端。禁止将全局 Ctrl+C 作为通用回退。
use super::{
    Clipboard, CopyError, CopyMode, CopyPolicy, CopyResult,
    snapshot::{Snapshot, Window, sequence},
};
use crate::timing::{Profile, Stage};
use crate::{Foreground, SelectionError, SelectionSource};
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, GetLastError, HWND},
    System::DataExchange::{GetClipboardOwner, GetOpenClipboardWindow},
    System::SystemServices::APPCOMMAND_COPY,
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::{Controls::EM_GETSEL, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const MESSAGE_TIMEOUT_MS: u32 = 200;
const OBSERVE_LIMIT: Duration = Duration::from_millis(650);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    EditorKey,
    EditMessage,
    PdfMessage { check_sample: bool },
}

fn is_editor(exe: &str, class: &str) -> bool {
    ["Code.exe", "Code - Insiders.exe"]
        .iter()
        .any(|s| exe.eq_ignore_ascii_case(s))
        && class.starts_with("Chrome_WidgetWin_")
}

fn choose(mode: &CopyMode, failure: &SelectionError, exe: &str, class: &str) -> Option<Action> {
    if !mode.can_retry(failure) {
        return None;
    }
    match mode {
        CopyMode::EdgePdf { .. } | CopyMode::EdgePdfOnce(_)
            if exe.eq_ignore_ascii_case("msedge.exe") && class == "Chrome_WidgetWin_1" =>
        {
            Some(Action::PdfMessage {
                check_sample: matches!(mode, CopyMode::EdgePdf { check_sample: true }),
            })
        }
        CopyMode::VsCode if is_editor(exe, class) => Some(Action::EditorKey),
        CopyMode::Edit(allowed)
            if exe.eq_ignore_ascii_case(allowed) && class.eq_ignore_ascii_case("Edit") =>
        {
            Some(Action::EditMessage)
        }
        _ => None,
    }
}

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    // SAFETY: 输出指针有效，窗口不存在时保留零值。
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut id);
    }
    id
}

fn class(hwnd: HWND) -> String {
    let mut buf = [0; 256];
    // SAFETY: 使用与传入容量相匹配的本地缓冲区。
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n as usize])
}

pub(crate) fn image_path(process: u32) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: 仅申请查询权限，读取本地缓冲区后立即释放进程句柄。
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        if ok == 0 && GetLastError() == ERROR_INSUFFICIENT_BUFFER {
            // 仅对长路径申请额外缓冲，常规焦点复核沿用栈上空间。
            let mut large = vec![0u16; 32768];
            size = large.len() as u32;
            let retry = QueryFullProcessImageNameW(handle, 0, large.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            return if retry != 0 {
                String::from_utf16(&large[..size as usize]).ok()
            } else {
                None
            };
        }
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
    }
    String::from_utf16(&buf[..size as usize]).ok()
}

fn executable(process: u32) -> Option<String> {
    let path = image_path(process)?;
    path.rsplit('\\').next().map(str::to_owned)
}

impl Foreground {
    /// 在后台核对前台和焦点窗口所属进程。身份不明时不能套用应用授权。
    pub fn app_path(self) -> Option<String> {
        let process = pid(self.active as HWND);
        if process == 0
            || process != self.process
            || pid(self.focus as HWND) != process
            || !self.is_current()
        {
            return None;
        }
        let path = image_path(process)?;
        (self.is_current()
            && pid(self.active as HWND) == process
            && pid(self.focus as HWND) == process)
            .then_some(path)
    }
}

pub(super) fn notepad_owner(owner: HWND) -> bool {
    !owner.is_null()
        && executable(pid(owner)).is_some_and(|exe| exe.eq_ignore_ascii_case("Notepad.exe"))
}

fn edit_message(hwnd: HWND, message: u32) -> Result<usize, CopyError> {
    let mut result = 0;
    // SAFETY: 仅对核验过的 Edit 使用无指针的 EM_GETSEL 或 WM_COPY，设定跨线程等待上限。
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            message,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            MESSAGE_TIMEOUT_MS,
            &mut result,
        )
    };
    if sent == 0 {
        return Err(CopyError::Unavailable);
    }
    Ok(result)
}

fn pdf_copy(active: HWND, focus: HWND) -> Result<(), CopyError> {
    let mut handled = 0;
    // SAFETY: 仅向复核过的前台 Edge 窗口发送无指针的复制命令，限定跨线程等待时间。
    let sent = unsafe {
        SendMessageTimeoutW(
            active,
            WM_APPCOMMAND,
            focus as usize,
            (APPCOMMAND_COPY as isize) << 16,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            MESSAGE_TIMEOUT_MS,
            &mut handled,
        )
    };
    if sent == 0 || handled == 0 {
        return Err(CopyError::Unavailable);
    }
    Ok(())
}

fn edit_bounds(hwnd: HWND) -> Result<usize, CopyError> {
    // SAFETY: 只读取窗口样式，失败或为密码框均拒绝。
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    if style == 0 || style & ES_PASSWORD != 0 {
        return Err(CopyError::Skipped);
    }
    let bounds = edit_message(hwnd, EM_GETSEL)?;
    if bounds as u32 == u32::MAX || (bounds & 0xffff) == (bounds >> 16) {
        return Err(CopyError::Empty);
    }
    Ok(bounds)
}

// EM_GETSEL 可能阻塞，返回时即使边界未变，原请求也可能已取消或超时。
fn checked_edit_bounds(
    read: impl FnOnce() -> Result<usize, CopyError>,
    current: impl FnOnce() -> bool,
) -> Result<usize, CopyError> {
    let bounds = read()?;
    if !current() {
        return Err(CopyError::Changed);
    }
    Ok(bounds)
}

fn keys_released() -> bool {
    [
        VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN, VK_Q, VK_F24,
    ]
    .iter()
    .all(|&key| {
        // SAFETY: 仅在本次显式请求中检查组合键是否仍按下，不修改键盘状态。
        unsafe { GetAsyncKeyState(i32::from(key)) >= 0 }
    })
}

// VS Code 处理 Alt 的过程中可能重建 UIA 焦点节点。等按键释放后再采样，
// 采样期间若窗口、焦点或请求改变则取消，不把新对象当成旧对象。
pub(crate) fn prepare_editor(
    target: Foreground,
    current: &impl Fn() -> bool,
    initialize: impl FnOnce() -> Result<(), SelectionError>,
) -> Result<(), SelectionError> {
    let active = target.active as HWND;
    if !executable(pid(active)).is_some_and(|exe| is_editor(&exe, &class(active))) {
        return Ok(());
    }
    initialize()?;
    let until = Instant::now() + Duration::from_millis(600);
    let mut released = None;
    loop {
        if !current() || !target.is_current() || Instant::now() >= until {
            tracing::info!(stage = "release", "组合键未及时松开或前台已改变");
            return Err(SelectionError::Changed);
        }
        if keys_released() {
            if released.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(45) {
                return Ok(());
            }
        } else {
            released = None;
        }
        thread::sleep(Duration::from_millis(8));
    }
}

fn editor_key() -> Result<(), CopyError> {
    let pair = [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F24,
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
    // SAFETY: 数组完整包含同一个按键的按下和释放，结构大小与系统 ABI 一致。
    let sent = unsafe { SendInput(2, pair.as_ptr(), size_of::<INPUT>() as i32) };
    if sent == 1 {
        // SAFETY: 只补发本次未能投递的 F24 释放事件，不释放用户的修饰键。
        unsafe {
            SendInput(1, &pair[1], size_of::<INPUT>() as i32);
        }
    }
    if sent == 0 {
        return Err(CopyError::Unavailable);
    }
    Ok(())
}

fn stable_update(original: u32, observed: u32, locked: u32) -> bool {
    // 等待开锁期间即使同一进程再次写入，也不能读取或覆盖它的新内容。
    original != 0 && observed != 0 && observed != original && locked == observed
}

// 观察只确定何时可以尝试加锁。消息超时后仍可能迟到写入，不能把未观察到变化当作恢复成功。
fn wait_for_update(
    original: u32,
    dispatched: bool,
    mut sample: impl FnMut() -> (Duration, u32, bool),
    mut pause: impl FnMut(),
) -> Result<u32, CopyError> {
    loop {
        let (elapsed, observed, publishing) = sample();
        if elapsed >= OBSERVE_LIMIT {
            return Err(if dispatched && observed == original && !publishing {
                CopyError::Empty
            } else {
                CopyError::RestoreFailed
            });
        }
        if observed != 0 && observed != original && !publishing {
            return Ok(observed);
        }
        pause();
    }
}

struct Native<'a> {
    profile: Profile<'a>,
    window: Window,
    target: Foreground,
    process: u32,
    action: Action,
    current: &'a dyn Fn() -> bool,
    valid: &'a dyn Fn() -> bool,
    bounds: Option<usize>,
    owner: HWND,
}

impl Native<'_> {
    fn current_edit_bounds(&self) -> Result<usize, CopyError> {
        checked_edit_bounds(
            || {
                self.profile
                    .time(Stage::Bounds, || edit_bounds(self.target.focus as HWND))
            },
            || (self.current)() && self.target.is_current(),
        )
    }

    fn valid(&self) -> bool {
        self.profile.time(Stage::Validate, || self.check_target())
    }

    fn check_target(&self) -> bool {
        let foreground = self.target.is_current();
        let active_pid = pid(self.target.active as HWND) == self.process;
        let focus_pid = pid(self.target.focus as HWND) == self.process;
        let valid = foreground && active_pid && focus_pid && (self.valid)();
        if !valid {
            tracing::info!(
                stage = "target",
                foreground,
                active_pid,
                focus_pid,
                "目标校验失败"
            );
        }
        valid
    }

    fn observe(&mut self, original: u32, dispatched: bool) -> Result<CopyResult, CopyError> {
        let start = Instant::now();
        let observed = wait_for_update(
            original,
            dispatched,
            || {
                // 同一窗口发布多种格式期间序号仍可能变化，等发布结束再加锁核验。
                // SAFETY: 查询借用的系统窗口标识，不解引用或释放。
                let publishing = unsafe {
                    let open = GetOpenClipboardWindow();
                    !open.is_null() && open == GetClipboardOwner() && pid(open) == self.process
                };
                (start.elapsed(), sequence(), publishing)
            },
            || thread::sleep(Duration::from_millis(8)),
        )?;
        let lock = self.window.lock().map_err(|_| CopyError::RestoreFailed)?;
        let owner = lock.owner();
        let copied = sequence();
        if copied == 0 || owner.is_null() {
            return Err(CopyError::RestoreFailed);
        }
        if !stable_update(original, observed, copied)
            || pid(owner) != self.process
            || (self.action == Action::EditMessage && owner != self.target.focus as HWND)
        {
            return Err(CopyError::Changed);
        }
        self.owner = owner;
        let text = lock.text();
        super::snapshot::verify_update(copied, owner, sequence(), lock.owner())?;
        Ok(CopyResult {
            sequence: copied,
            text,
        })
    }
}

impl Clipboard for Native<'_> {
    type Snapshot = Snapshot;

    fn is_current(&self) -> bool {
        if !self.valid() {
            return false;
        }
        // 同一个 Edit 内改选不会改变焦点。快照后及条件恢复后均复核边界，
        // 读取失败、改为密码样式或选区消失时丢弃结果，不能跳过已发出复制的恢复。
        self.bounds.is_none_or(|expected| {
            let same = self.current_edit_bounds().is_ok_and(|now| now == expected);
            if !same {
                tracing::info!(stage = "edit-selection", "请求已失效或无法确认原选区");
            }
            same
        })
    }

    fn snapshot(&mut self) -> Result<(u32, Snapshot), CopyError> {
        if !self.valid() {
            return Err(CopyError::Changed);
        }
        match self.action {
            Action::EditMessage => self.bounds = Some(self.current_edit_bounds()?),
            _ if !keys_released() => return Err(CopyError::Changed),
            _ => {}
        }
        self.profile.time(Stage::Snapshot, || {
            let lock = self.window.lock()?;
            let owner = lock.owner();
            if matches!(self.action, Action::PdfMessage { check_sample: true })
                && (lock.text()? != "GLOSEL-P02-TEST-42" || lock.owner() != owner)
            {
                return Err(CopyError::UnsafeSnapshot);
            }
            // 延迟渲染可能使读操作本身改变序号。仍持锁且所有者不变时重新完整备份一次。
            match lock.save() {
                Err(CopyError::Changed) if owner == lock.owner() => {
                    tracing::info!(stage = "resnapshot", "备份时剪贴板变化，持锁重新备份");
                    lock.save()
                }
                result => result,
            }
        })
    }

    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError> {
        let focus = self.target.focus as HWND;
        if self.action != Action::EditorKey && !self.is_current() {
            return Err(CopyError::Changed);
        }
        if sequence() != original || !self.target.is_current() {
            tracing::info!(stage = "preflight", "发送前焦点或剪贴板已经变化");
            return Err(CopyError::Changed);
        }
        // 消息超时不代表对方没有处理，仍要观察并清理可确认的写入。
        let dispatched = match self.action {
            Action::PdfMessage { .. } if !keys_released() => return Err(CopyError::Changed),
            Action::PdfMessage { .. } | Action::EditMessage => {
                self.profile.time(Stage::Dispatch, || {
                    if self.action == Action::EditMessage {
                        edit_message(focus, WM_COPY).is_ok()
                    } else {
                        pdf_copy(self.target.active as HWND, focus).is_ok()
                    }
                })
            }
            Action::EditorKey if keys_released() => {
                self.profile.time(Stage::Dispatch, editor_key)?;
                true
            }
            _ => {
                tracing::info!(stage = "keys", "发送前组合键状态已改变");
                return Err(CopyError::Changed);
            }
        };
        self.profile
            .time(Stage::Observe, || self.observe(original, dispatched))
    }

    fn restore_if_current(&mut self, copied: u32, saved: Snapshot) -> Result<(), CopyError> {
        self.profile.time(Stage::Restore, || {
            self.window
                .lock()
                .map_err(|_| CopyError::RestoreFailed)?
                .restore(copied, self.owner, saved)
        })
    }
}

pub(crate) fn copy_from(
    target: Foreground,
    mode: &CopyMode,
    failure: SelectionError,
    profile: Profile<'_>,
    current: &dyn Fn() -> bool,
    valid: impl Fn() -> bool,
) -> Result<(String, SelectionSource), SelectionError> {
    let active = target.active as HWND;
    let process = pid(active);
    if process == 0 || !target.is_current() {
        return Err(SelectionError::Changed);
    }
    let Some(exe) = executable(process) else {
        return Err(failure);
    };
    let hwnd = if matches!(
        mode,
        CopyMode::VsCode | CopyMode::EdgePdf { .. } | CopyMode::EdgePdfOnce(_)
    ) {
        active
    } else {
        target.focus as HWND
    };
    let Some(action) = choose(mode, &failure, &exe, &class(hwnd)) else {
        return Err(failure);
    };
    // 按下快捷键时 UIA 可能先于松键完成。仅在已确认的 PDF 回退路径等待，
    // 不持有剪贴板锁。等待结束后依然要重新核对焦点、选区、请求和进程。
    if matches!(action, Action::PdfMessage { .. }) {
        profile.time(Stage::Prepare, || {
            let until = Instant::now() + Duration::from_millis(600);
            while !keys_released() {
                if Instant::now() >= until || !target.is_current() || !valid() {
                    return Err(SelectionError::Changed);
                }
                thread::sleep(Duration::from_millis(8));
            }
            Ok(())
        })?;
    }
    tracing::info!(
        stage = "begin",
        ?action,
        empty = matches!(failure, SelectionError::Empty),
        "开始受限复制"
    );
    let mut backend = Native {
        profile,
        window: Window::new()?,
        target,
        process,
        action,
        current,
        valid: &valid,
        bounds: None,
        owner: null_mut(),
    };
    let policy = CopyPolicy {
        enabled: !matches!(mode, CopyMode::Off),
        app_allowed: true,
    };
    let source = match action {
        Action::PdfMessage { .. } => SelectionSource::EdgePdfCopy,
        Action::EditMessage => SelectionSource::EditCopy,
        Action::EditorKey => SelectionSource::VsCodeCopy,
    };
    let text = match policy.fallback_for(mode, &failure, &mut backend) {
        Ok(text) => text,
        Err(CopyError::Empty) => return Err(SelectionError::Empty),
        Err(error) => return Err(error.into()),
    };
    Ok((text, source))
}

#[cfg(test)]
mod delayed;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_identity_is_an_absolute_path_or_unknown() {
        let path = image_path(std::process::id()).unwrap();
        let actual = std::path::Path::new(&path);
        assert!(actual.is_absolute());
        assert_eq!(
            actual.file_name(),
            std::env::current_exe().unwrap().file_name()
        );
        assert!(image_path(0).is_none());
        assert!(
            Foreground {
                active: 0,
                focus: 0,
                process: 0
            }
            .app_path()
            .is_none()
        );
    }

    #[test]
    fn c05_one_time_pdf_copy_requires_the_same_region_and_zero_ranges() {
        let once = CopyMode::EdgePdfOnce(vec![4, 2]);
        let missing = SelectionError::PdfNoRange(vec![4, 2]);
        let allowed = |mode: &CopyMode, reason: &SelectionError| {
            choose(mode, reason, "msedge.exe", "Chrome_WidgetWin_1")
        };
        assert_eq!(
            allowed(&once, &missing),
            Some(Action::PdfMessage {
                check_sample: false
            })
        );
        for other in [
            SelectionError::PdfNoRange(vec![4, 3]),
            SelectionError::PdfUnavailable,
            SelectionError::Empty,
            SelectionError::Changed,
            SelectionError::Protected,
        ] {
            assert_eq!(allowed(&once, &other), None);
        }
        assert_eq!(allowed(&CopyMode::Off, &missing), None);
        assert_eq!(
            choose(&once, &missing, "chrome.exe", "Chrome_WidgetWin_1"),
            None
        );
        assert_eq!(choose(&once, &missing, "msedge.exe", "Edit"), None);
        assert!(!once.allows_source(SelectionSource::Focused));
        assert!(!once.allows_source(SelectionSource::EdgePdfCopy));
        assert!(once.allows_source(SelectionSource::EdgePdfNoRangeCopy));
    }

    #[test]
    fn edge_pdf_requires_specific_failure_and_process() {
        let mode = CopyMode::EdgePdf { check_sample: true };
        let class = "Chrome_WidgetWin_1";
        let missing = SelectionError::PdfUnavailable;
        assert_eq!(
            choose(&mode, &missing, "msedge.exe", class),
            Some(Action::PdfMessage { check_sample: true })
        );
        for reason in [
            SelectionError::Empty,
            SelectionError::Unsupported,
            SelectionError::Changed,
            SelectionError::Protected,
        ] {
            assert_eq!(choose(&mode, &reason, "msedge.exe", class), None);
        }
        for denied in [
            CopyMode::Off,
            CopyMode::VsCode,
            CopyMode::Edit("msedge.exe".into()),
        ] {
            assert_eq!(choose(&denied, &missing, "msedge.exe", class), None);
        }
        assert_eq!(choose(&mode, &missing, "chrome.exe", class), None);
        assert_eq!(choose(&mode, &missing, "msedge.exe", "Edit"), None);
    }

    #[test]
    fn reject_rewrite_while_waiting_for_clipboard_lock() {
        assert!(stable_update(40, 41, 41));
        assert!(!stable_update(40, 41, 42));
        assert!(!stable_update(40, 0, 42));
        assert!(!stable_update(0, 41, 41));
        assert!(!stable_update(40, 40, 40));
        assert!(stable_update(u32::MAX, 1, 1));
    }

    #[test]
    fn only_explicit_code_target_can_retry_empty() {
        let mode = CopyMode::VsCode;
        for reason in [SelectionError::Empty, SelectionError::Unsupported] {
            assert_eq!(
                choose(&mode, &reason, "Code.exe", "Chrome_WidgetWin_1"),
                Some(Action::EditorKey)
            );
            assert_eq!(
                choose(&mode, &reason, "chrome.exe", "Chrome_WidgetWin_1"),
                None
            );
            assert_eq!(choose(&mode, &reason, "Code.exe", "Edit"), None);
            assert_eq!(
                choose(&CopyMode::Off, &reason, "Code.exe", "Chrome_WidgetWin_1"),
                None
            );
        }
        for reason in [SelectionError::Protected, SelectionError::Changed] {
            assert_eq!(
                choose(&mode, &reason, "Code.exe", "Chrome_WidgetWin_1"),
                None
            );
        }
    }

    #[test]
    fn edit_requires_exact_application_class_and_unsupported() {
        let mode = CopyMode::Edit("app.exe".into());
        let reason = SelectionError::Unsupported;
        assert_eq!(
            choose(&mode, &reason, "APP.EXE", "Edit"),
            Some(Action::EditMessage)
        );
        assert_eq!(choose(&mode, &reason, "other.exe", "Edit"), None);
        assert_eq!(choose(&mode, &reason, "app.exe", "RichEdit50W"), None);
        assert_eq!(
            choose(&mode, &SelectionError::Empty, "app.exe", "Edit"),
            None
        );
    }
}
