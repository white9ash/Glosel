use super::Foreground;
use async_channel::Sender;
use glosel_core::{
    RequestId,
    config::{Hotkeys, Shortcut},
    interaction::{Anchor, Input},
};
mod icon;
mod listener;
mod menu;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
mod popup;
pub use icon::{
    ICON_PADDING, ICON_RADIUS, ICON_SIZE, hide_icon, icon_hit_test, show_icon, show_icon_with_check,
};
use listener::Hooks;
pub use listener::Listening;
pub use popup::{POPUP_PADDING, POPUP_RADIUS, PopupPlacement, position_popup, position_popup_at};
use std::{io, mem::size_of, ptr::null_mut, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
            VK_ESCAPE,
        },
        Shell::{
            DefSubclassProc, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_WARNING,
            NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, SetWindowSubclass, Shell_NotifyIconW,
        },
        WindowsAndMessaging::*,
    },
};

// 图标和弹窗均在透明工具窗口内绘制，按物理像素中心判断圆角。
fn rounded_hit(x: i32, y: i32, width: i32, height: i32, radius: f32) -> bool {
    if !(0..width).contains(&x) || !(0..height).contains(&y) {
        return false;
    }
    let distance = |pos: i32, span: i32| {
        let inset = pos.min(span - 1 - pos) as f32 + 0.5;
        (radius - inset).max(0.)
    };
    let dx = distance(x, width);
    let dy = distance(y, height);
    dx * dx + dy * dy <= radius * radius
}

fn borderless(frame: u32) -> u32 {
    (frame & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX))
        | WS_POPUP
}

const CHANGE_ICON: u32 = WM_APP + 6;
const ICON: u32 = WM_APP + 1;
const VISIBLE: u32 = WM_APP + 2;
const EXIT: u32 = WM_APP + 3;
const SHELL_CALLBACK: u32 = WM_APP + 4;
const CLIPBOARD_WARNING: u32 = WM_APP + 5;
const SELECT: i32 = 1;
const DISMISS: i32 = 2;
const BOOK: i32 = 3;

/// GPUI 把 Shift 加数字折叠为符号。按当前输入布局还原，只接受数字行的 Shift 组合。
pub fn shifted_digit(key: &str) -> Option<char> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;
    let mut units = key.encode_utf16();
    let unit = units.next()?;
    if units.next().is_some() {
        return None;
    }
    // SAFETY: 仅传入单个 UTF-16 码元，不读取键盘状态或其他窗口的输入。
    from_scan(unsafe { VkKeyScanW(unit) })
}

fn from_scan(scan: i16) -> Option<char> {
    let [key, modifiers] = scan.to_le_bytes();
    (modifiers == 1 && key.is_ascii_digit()).then_some(key as char)
}

#[test]
fn b19_decodes_shifted_digits_but_rejects_altgr_and_oem_keys() {
    assert_eq!(from_scan(0x0139), Some('9'));
    assert_eq!(from_scan(0x0130), Some('0'));
    for code in [-1, 0x0039, 0x0639, 0x0141, 0x01bf] {
        assert!(from_scan(code).is_none());
    }
    assert!(shifted_digit("escape").is_none());
}

fn register(hwnd: HWND, id: i32, key: Shortcut) -> bool {
    let (ctrl, alt, shift, key) = key.parts();
    let mut flags = MOD_NOREPEAT;
    if ctrl {
        flags |= MOD_CONTROL;
    }
    if alt {
        flags |= MOD_ALT;
    }
    if shift {
        flags |= MOD_SHIFT;
    }
    // SAFETY: 仅在窗口所属线程传入该窗口，空句柄表示当前线程。
    unsafe { RegisterHotKey(hwnd, id, flags, key.into()) != 0 }
}

/// 仅在保存时用当前工作线程短暂试注册新增组合。常驻窗口已有的绑定不受影响。
pub fn check_hotkeys(old: Hotkeys, new: Hotkeys) -> Result<(), Shortcut> {
    probe_changes(old, new, |key| {
        if !register(null_mut(), SELECT, key) {
            return false;
        }
        // SAFETY: 上一步在本线程成功注册，立即撤销相同的标识。
        unsafe { UnregisterHotKey(null_mut(), SELECT) != 0 }
    })
}

fn probe_changes(
    old: Hotkeys,
    new: Hotkeys,
    mut available: impl FnMut(Shortcut) -> bool,
) -> Result<(), Shortcut> {
    new.additions(old)
        .try_for_each(|key| if available(key) { Ok(()) } else { Err(key) })
}

#[test]
fn b19_conflict_probes_only_new_shortcuts() {
    let old = Hotkeys::default();
    let book = Shortcut::new(true, true, false, "B").unwrap();
    let next = Hotkeys {
        vocabulary: Some(book),
        ..old
    };
    let mut seen = Vec::new();
    assert!(
        probe_changes(old, next, |key| {
            seen.push(key);
            false
        }) == Err(book)
    );
    assert!(seen == [book]);
    assert!(probe_changes(next, old, |_| panic!("清除绑定不应注册")).is_ok());
    assert!(probe_changes(old, old, |_| panic!("不应重新注册")).is_ok());
}

// 警告不接收任何选区、进程路径或剪贴板内容。系统通知关闭时仍可悬停查看提示。
fn clipboard_warning(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut notice = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO | NIF_TIP,
        dwInfoFlags: NIIF_WARNING | NIIF_NOSOUND,
        ..Default::default()
    };
    let message = glosel_core::Failure::ClipboardRestore.to_string();
    for (buf, value) in [
        (&mut notice.szInfoTitle[..], "Glosel · 请检查剪贴板"),
        (&mut notice.szInfo[..], message.as_str()),
        (&mut notice.szTip[..], &format!("剪贴板恢复未确认 · {tip}")),
    ] {
        let limit = buf.len() - 1;
        for (slot, ch) in buf.iter_mut().take(limit).zip(value.encode_utf16()) {
            *slot = ch;
        }
    }
    notice
}

// Shell 通知也可能同步送达，统一转成队列消息，避免在窗口过程内操作界面。
unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _: usize,
    _: usize,
) -> isize {
    // SAFETY: 参数来自同线程的系统子类过程。仅转发标量，其他消息交还原窗口。
    unsafe {
        if message == SHELL_CALLBACK {
            PostMessageW(hwnd, ICON, wparam, lparam);
            return 0;
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

/// 消息循环向界面转发离散输入和托盘操作。
pub enum Command {
    /// 系统快捷键，保留消息产生时的光标物理坐标。
    Hotkey(Foreground, std::time::Instant, Anchor),
    /// 外部手势、取消事件或窗口回调。
    Input(Input<Foreground>),
    /// 点击图标后发生的外部前台切换，句柄仅用于比对事件来源。
    IconForeground(isize),
    /// 首个获准预览可并行准备隐藏窗口，不携带选区，也不授权显示。
    PrepareIcon(RequestId),
    /// 左击托盘，打开可滚动的离线样例。
    Demo,
    /// 仅离线交互验收使用的长文本和播放取消样例。
    LongDemo,
    /// 仅离线验收使用的英文原文朗读样例。
    EnglishDemo,
    /// 打开或激活生词本。
    Vocabulary,
    /// 打开或激活设置。
    Preferences,
    /// 主动新开 VS Code 窗口。托盘不带编号，弹窗操作必须与当前请求匹配。
    LaunchVsCode(Option<RequestId>),
    /// 用户在当前 Edge PDF 提示中点击了单次本地复制按钮。
    CopyPdfOnce(RequestId, std::time::Instant),
    /// 从当前缺库提示进入设置，不附带选区。
    DictionarySettings(RequestId),
    /// 显示版本信息。
    About,
    /// 请求将图标开关保存到磁盘。
    ToggleIcon(bool),
    /// 设置窗口已经完成保存。
    IconSaved(bool),
    /// 测量脚本主动收起窗口。
    Close,
    /// 中键打开配置目录，不改变当前查询。
    OpenConfig,
    /// 右击托盘退出。
    Quit,
}

/// 独立的阻塞消息循环。释放时撤销热键和图标。
pub struct Tray {
    window: isize,
    enabled: Arc<AtomicBool>,
    visibility: mpsc::Sender<Option<RequestId>>,
    worker: Option<thread::JoinHandle<()>>,
}

// 热键冲突时保留图标入口。预览安装失败时，先由 Hooks 清理部分注册。
fn install_inputs<H>(
    mode: Listening,
    hotkey: bool,
    mut install: impl FnMut(Listening) -> io::Result<H>,
) -> io::Result<Option<H>> {
    if mode == Listening::Preview {
        match install(mode) {
            Ok(hooks) => return Ok(Some(hooks)),
            Err(error) => tracing::warn!(%error, "划词图标监听失败"),
        }
    }
    if !hotkey {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "翻译快捷键注册失败且划词图标不可用，请检查快捷键占用",
        ));
    }
    if mode == Listening::Off {
        return Ok(None);
    }
    Ok(install(Listening::Popup)
        .map_err(|error| tracing::warn!(%error, "外部关闭监听失败，请用 Esc 收起弹窗"))
        .ok())
}

impl Tray {
    /// 启动托盘并注册 Alt+Q，冲突时返回系统错误。
    pub fn launch(tx: Sender<Command>, status: &'static str) -> io::Result<Self> {
        Self::listen(tx, status, Listening::Off)
    }

    /// 监听和托盘共用无界控制通道。外部输入单独限流，保留退出和热键。
    pub fn listen(tx: Sender<Command>, status: &'static str, mode: Listening) -> io::Result<Self> {
        Self::configured(tx, status, mode, Hotkeys::default(), false)
    }

    /// 为常驻模式注册已验证的用户快捷键。生词本冲突不影响翻译。
    pub fn configured(
        tx: Sender<Command>,
        status: &'static str,
        mode: Listening,
        keys: Hotkeys,
        resident: bool,
    ) -> io::Result<Self> {
        if mode != Listening::Off && tx.capacity().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "监听需要无界控制通道",
            ));
        }
        let (ready, rx) = mpsc::sync_channel(1);
        let enabled = Arc::new(AtomicBool::new(mode == Listening::Preview));
        let requested = enabled.clone();
        let (visibility, changes) = mpsc::channel();
        let worker = thread::Builder::new().name("tray".into()).spawn(move || {
            // SAFETY: 隐藏消息窗口由本线程独占。字符串以零结尾，系统图标为借用，
            // 通知结构和消息在调用期间有效，退出循环后在原线程清理句柄。
            unsafe {
                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    windows_sys::core::w!("STATIC"),
                    null_mut(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                if hwnd.is_null() {
                    let _ = ready.send(Err(io::Error::last_os_error()));
                    return;
                }
                let mut icon = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                    uCallbackMessage: SHELL_CALLBACK,
                    hIcon: LoadIconW(null_mut(), IDI_INFORMATION),
                    ..Default::default()
                };
                if SetWindowSubclass(hwnd, Some(tray_proc), 1, 0) == 0 {
                    let _ = ready.send(Err(io::Error::last_os_error()));
                    DestroyWindow(hwnd);
                    return;
                }
                let hotkey = register(hwnd, SELECT, keys.translate);
                let mut hooks = match install_inputs(mode, hotkey || resident, |scope| {
                    Hooks::install(scope, tx.clone())
                }) {
                    Ok(hooks) => hooks,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        DestroyWindow(hwnd);
                        return;
                    }
                };
                let book = keys.vocabulary.is_some_and(|key| register(hwnd, BOOK, key));
                let mut entry = if hotkey {
                    format!("{} 取词", keys.translate)
                } else {
                    tracing::warn!("翻译快捷键注册失败，请换用其他组合");
                    format!("{} 不可用", keys.translate)
                };
                if keys.vocabulary.is_some() && !book {
                    tracing::warn!("生词本快捷键注册失败，请在设置中更换组合");
                    entry.push_str(" · 生词本快捷键不可用");
                }
                let controls = if resident {
                    "左键生词本 · 右键菜单"
                } else {
                    "左键示例 · 中键配置目录 · 右键退出"
                };
                let tip = format!("Glosel · {status} · {entry} · {controls}");
                for (slot, ch) in icon.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
                    *slot = ch;
                }
                if Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
                    let _ = ready.send(Err(io::Error::other("无法添加托盘图标")));
                    if hotkey {
                        UnregisterHotKey(hwnd, SELECT);
                    }
                    if book {
                        UnregisterHotKey(hwnd, BOOK);
                    }
                    DestroyWindow(hwnd);
                    return;
                }
                if ready.send(Ok(hwnd as isize)).is_ok() {
                    let mut msg = MSG::default();
                    let mut esc = false;
                    let mut shown = None;
                    let mut warned = false;
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        // 用户下一次主动操作托盘后恢复模式提示，切换查询或收起弹窗不清除警告。
                        if warned
                            && msg.message == ICON
                            && matches!(msg.lParam as u32, WM_LBUTTONUP | WM_MBUTTONUP)
                        {
                            warned = Shell_NotifyIconW(NIM_MODIFY, &icon) == 0;
                        }
                        let action = match msg.message {
                            EXIT => break,
                            CHANGE_ICON if resident => {
                                let next = requested.load(Ordering::Acquire);
                                if let Some(listener) = hooks.as_mut() {
                                    if listener.set_preview(next).is_err() {
                                        tracing::warn!("无法更新划词监听，请重启应用");
                                    }
                                } else if next {
                                    hooks = Hooks::install(Listening::Preview, tx.clone())
                                        .map_err(|_| tracing::warn!("划词监听不可用"))
                                        .ok();
                                }
                                continue;
                            }
                            CLIPBOARD_WARNING => {
                                if Shell_NotifyIconW(NIM_MODIFY, &clipboard_warning(hwnd, &tip))
                                    == 0
                                {
                                    tracing::warn!("无法更新剪贴板恢复提示");
                                } else {
                                    warned = true;
                                }
                                continue;
                            }
                            ICON if msg.lParam as u32 == WM_LBUTTONUP => {
                                Hooks::reset();
                                if resident {
                                    Command::Vocabulary
                                } else {
                                    Command::Demo
                                }
                            }
                            ICON if msg.lParam as u32 == WM_MBUTTONUP => Command::OpenConfig,
                            ICON if msg.lParam as u32 == WM_RBUTTONUP && resident => {
                                Hooks::reset();
                                let Some(action) =
                                    menu::show(hwnd, requested.load(Ordering::Acquire))
                                else {
                                    continue;
                                };
                                action
                            }
                            ICON if msg.lParam as u32 == WM_RBUTTONUP => Command::Quit,
                            WM_HOTKEY if msg.wParam == BOOK as usize && book => {
                                Hooks::reset();
                                Command::Vocabulary
                            }
                            WM_HOTKEY if msg.wParam == SELECT as usize && hotkey => {
                                Hooks::reset();
                                let target = Foreground::capture();
                                if target.process == std::process::id() {
                                    continue;
                                }
                                Command::Hotkey(
                                    target,
                                    std::time::Instant::now(),
                                    Anchor {
                                        x: msg.pt.x,
                                        y: msg.pt.y,
                                    },
                                )
                            }
                            WM_HOTKEY if msg.wParam == DISMISS as usize && esc => {
                                let Some(id) = shown else { continue };
                                Command::Input(Input::Dismiss(id))
                            }
                            VISIBLE => {
                                let Ok(next) = changes.try_recv() else {
                                    continue;
                                };
                                shown = next;
                                if let Some(listener) = hooks.as_mut() {
                                    listener.watch_popup(shown);
                                }
                                if shown.is_some() && !esc {
                                    esc = RegisterHotKey(
                                        hwnd,
                                        DISMISS,
                                        MOD_NOREPEAT,
                                        VK_ESCAPE.into(),
                                    ) != 0;
                                    if !esc {
                                        tracing::warn!("Esc 注册失败，可右击托盘退出");
                                    }
                                } else if shown.is_none() && esc {
                                    UnregisterHotKey(hwnd, DISMISS);
                                    esc = false;
                                }
                                continue;
                            }
                            _ => {
                                DispatchMessageW(&msg);
                                continue;
                            }
                        };
                        if tx.try_send(action).is_err() {
                            break;
                        }
                    }
                }
                drop(hooks);
                Shell_NotifyIconW(NIM_DELETE, &icon);
                if hotkey {
                    UnregisterHotKey(hwnd, SELECT);
                }
                if book {
                    UnregisterHotKey(hwnd, BOOK);
                }
                UnregisterHotKey(hwnd, DISMISS);
                DestroyWindow(hwnd);
            }
        })?;
        let window = match rx
            .recv()
            .map_err(io::Error::other)
            .and_then(|result| result)
        {
            Ok(window) => window,
            Err(error) => {
                // 注册失败也须等待原线程撤销已经成功的部分，再允许下一次启动。
                let _ = worker.join();
                return Err(error);
            }
        };
        Ok(Self {
            window,
            enabled,
            visibility,
            worker: Some(worker),
        })
    }

    /// 文件成功发布后通知监听线程。状态通过原子变量传递，不信任系统消息的参数。
    pub fn set_icon(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        // SAFETY: 仅唤醒本实例的托盘窗口，不传递指针。
        if unsafe { PostMessageW(self.window as HWND, CHANGE_ICON, 0, 0) } == 0 {
            tracing::warn!("无法通知划词监听线程");
        }
    }

    /// 随弹窗代次调整 Esc 的注册范围。已排队的关闭不能作用于新窗口。
    pub fn set_visible(&self, id: Option<RequestId>) {
        if self.visibility.send(id).is_ok() {
            // SAFETY: 队列只传递唤醒通知，编号经 Rust 通道传递。
            unsafe {
                PostMessageW(self.window as HWND, VISIBLE, 0, 0);
            }
        }
    }

    /// 单独通知托盘检查剪贴板，不改变当前选区、弹窗或快捷键。
    pub fn warn_clipboard(&self) {
        // SAFETY: 托盘存活期间只投递固定消息，不传递指针或请求正文。
        if unsafe { PostMessageW(self.window as HWND, CLIPBOARD_WARNING, 0, 0) } == 0 {
            tracing::warn!("无法发送剪贴板恢复提示");
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: 窗口线程收到退出消息后自行释放资源。
        if unsafe { PostMessageW(self.window as HWND, EXIT, 0, 0) } != 0
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}

/// 窗口验收选项。正常使用时保留工具窗口样式，所有模式下点击均不激活。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowCheck {
    /// 常驻或性能测量。
    Off,
    /// 只读回查尺寸和工作区。
    Geometry,
    /// 让交互样例也能通过系统窗口列表定位。
    Interactive,
}

/// 收起当前线程的弹窗，保留渲染资源供下次使用。必须在 GPUI 更新回调外调用。
pub fn hide_popup(handle: isize) -> io::Result<()> {
    popup::finish_drag(handle as HWND);
    // SAFETY: 仅操作调用方刚从本线程弹窗取得的窗口标识，不传递指针或接管所有权。
    unsafe {
        if SetWindowPos(
            handle as HWND,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_HIDEWINDOW | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Listening, install_inputs};

    #[test]
    fn warning_is_silent_and_preserves_tray_controls() {
        use super::*;
        let notice = clipboard_warning(null_mut(), "Glosel · 本地词典 · 右键退出");
        let decode = |buf: &[u16]| {
            let len = buf.iter().position(|&ch| ch == 0).unwrap();
            String::from_utf16(&buf[..len]).unwrap()
        };
        assert_eq!(notice.uFlags, NIF_INFO | NIF_TIP);
        assert_eq!(notice.dwInfoFlags, NIIF_WARNING | NIIF_NOSOUND);
        assert_eq!(decode(&notice.szInfoTitle), "Glosel · 请检查剪贴板");
        assert_eq!(
            decode(&notice.szInfo),
            glosel_core::Failure::ClipboardRestore.to_string()
        );
        assert_eq!(
            decode(&notice.szTip),
            "剪贴板恢复未确认 · Glosel · 本地词典 · 右键退出"
        );
    }

    #[test]
    #[ignore = "B19 已录制并预览后运行，临时占用 Ctrl+Shift+9 60 秒，验证保存冲突与释放"]
    fn hotkey_conflict_on_desktop() {
        use super::*;
        let old = Hotkeys::default();
        let key = Shortcut::new(true, false, true, "9").unwrap();
        let new = Hotkeys {
            vocabulary: Some(key),
            ..old
        };
        assert!(register(null_mut(), SELECT, key), "组合已被其他程序占用");
        // 由另一线程模拟设置页的保存检查，不消费全局热键消息或用户按键。
        let blocked = thread::spawn(move || check_hotkeys(old, new)).join();
        if matches!(blocked, Ok(Err(conflict)) if conflict == key) {
            eprintln!("已占用 Ctrl+Shift+9，请在 60 秒内点击确认保存，核对提示及原绑定。");
            thread::sleep(std::time::Duration::from_secs(60));
        }
        // SAFETY: 仅在注册成功的同一线程撤销本次测试持有的编号。
        assert_ne!(unsafe { UnregisterHotKey(null_mut(), SELECT) }, 0);
        assert!(matches!(blocked, Ok(Err(conflict)) if conflict == key));
        assert!(check_hotkeys(old, new).is_ok());
    }

    fn assert_shortcuts_available(keys: super::Hotkeys, available: bool) {
        use super::*;
        for key in std::iter::once(keys.translate).chain(keys.vocabulary) {
            let acquired = register(null_mut(), SELECT, key);
            if acquired {
                // SAFETY: 只在注册成功的同一线程撤销本次探测占用的编号。
                assert_ne!(unsafe { UnregisterHotKey(null_mut(), SELECT) }, 0);
            }
            assert_eq!(acquired, available, "{key} 的注册状态不符");
        }
    }

    fn desktop_keys() -> super::Hotkeys {
        super::Hotkeys {
            vocabulary: Some(super::Shortcut::new(true, false, true, "8").unwrap()),
            ..Default::default()
        }
    }

    #[test]
    #[ignore = "B19 退出隔离验收实例后运行，短暂试注册本轮两个组合"]
    fn hotkeys_released_on_desktop() {
        assert_shortcuts_available(desktop_keys(), true);
    }

    #[test]
    #[ignore = "C08 需要 Windows 桌面，临时创建托盘并注册 Alt+Q 和 Ctrl+Shift+8，不监听划词"]
    fn c08_tray_drop_releases_both_hotkeys_before_restart() {
        use super::*;
        let keys = desktop_keys();
        assert_shortcuts_available(keys, true);
        for _ in 0..3 {
            let (tx, rx) = async_channel::unbounded();
            let tray = Tray::configured(tx, "离线退出验收", Listening::Off, keys, true).unwrap();
            // 常驻模式允许部分快捷键不可用，启动成功本身不足以证明两组均已注册。
            assert_shortcuts_available(keys, false);
            drop(tray);
            assert!(rx.is_closed(), "托盘线程仍持有命令发送端");
            assert_shortcuts_available(keys, true);
        }
    }

    #[test]
    #[ignore = "托盘交互验收。需先退出 Glosel，临时注册 Alt+Q，不读写剪贴板"]
    fn clipboard_warning_on_desktop() {
        use super::*;
        let (tx, rx) = async_channel::unbounded();
        let tray = Tray::launch(tx, "恢复提示测试").unwrap();
        tray.warn_clipboard();
        eprintln!("核对系统通知和托盘提示。左击清除提示，右击结束，最长 60 秒。");
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(60) {
            match rx.try_recv() {
                Ok(Command::Quit) => break,
                Err(async_channel::TryRecvError::Closed) => panic!("托盘线程提前退出"),
                _ => thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
    }

    #[test]
    fn either_entry_can_survive_an_independent_registration_failure() {
        use Listening::*;
        assert!(matches!(
            install_inputs(Preview, false, Ok),
            Ok(Some(Preview))
        ));
        assert!(install_inputs(Popup, false, Ok).is_err());
        assert!(install_inputs(Off, false, Ok).is_err());
        let fail_preview = |mode| match mode {
            Preview => Err(std::io::Error::other("模拟注册失败")),
            _ => Ok(mode),
        };
        assert!(install_inputs(Preview, false, fail_preview).is_err());
        assert!(matches!(
            install_inputs(Preview, true, fail_preview),
            Ok(Some(Popup))
        ));
        assert!(matches!(install_inputs(Off, true, Ok), Ok(None)));
    }
}
