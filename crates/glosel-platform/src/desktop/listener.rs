//! 与托盘共用消息线程。只向界面发送离散事件，不转发按键值或鼠标轨迹。
use super::{Command, Foreground, RequestId, icon::IconBounds};
use async_channel::Sender;
use glosel_core::interaction::{Anchor, Input};
use std::{cell::RefCell, io, ptr::null_mut, time::Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        Input::KeyboardAndMouse::GetDoubleClickTime,
        WindowsAndMessaging::*,
    },
};

/// 托盘消息线程需要的外部事件范围。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listening {
    /// 专项诊断，不安装监听。
    Off,
    /// 只接收关闭弹窗所需的事件。
    Popup,
    /// 额外识别划词和候选取消。
    Preview,
}

struct Metrics {
    drag: (u32, u32),
    double: (u32, u32),
    interval: u32,
    placement: fn(Anchor) -> Option<IconBounds>,
}

impl Metrics {
    fn system() -> Self {
        // SAFETY: 只读取系统参数，不传入指针。
        unsafe {
            Self {
                drag: (
                    GetSystemMetrics(SM_CXDRAG) as u32,
                    GetSystemMetrics(SM_CYDRAG) as u32,
                ),
                double: (
                    GetSystemMetrics(SM_CXDOUBLECLK) as u32 / 2,
                    GetSystemMetrics(SM_CYDOUBLECLK) as u32 / 2,
                ),
                interval: GetDoubleClickTime(),
                placement: IconBounds::at,
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Click {
    point: Anchor,
    root: isize,
    time: u32,
}

struct Press {
    start: Click,
    dragged: bool,
    double: bool,
}

#[derive(Default)]
struct Gesture {
    press: Option<Press>,
    last: Option<Click>,
    area: Option<IconBounds>,
    icon_pressed: bool,
    verifying: bool,
}

impl Gesture {
    fn down(&mut self, start: Click, metrics: &Metrics) {
        let double = self.last.take().is_some_and(|last| {
            last.root == start.root
                && start.time.wrapping_sub(last.time) <= metrics.interval
                && start.point.x.abs_diff(last.point.x) <= metrics.double.0
                && start.point.y.abs_diff(last.point.y) <= metrics.double.1
        });
        self.press = Some(Press {
            start,
            dragged: false,
            double,
        });
        self.area = None;
        self.icon_pressed = false;
        self.verifying = false;
    }

    // 越界只发一次。即使在下一条消息前折返，也不能撤销已发生的拖选或远离。
    fn moved(&mut self, point: Anchor, metrics: &Metrics) -> bool {
        if let Some(press) = &mut self.press {
            press.dragged |= point.x.abs_diff(press.start.point.x) >= metrics.drag.0
                || point.y.abs_diff(press.start.point.y) >= metrics.drag.1;
        }
        if self.area.is_some_and(|area| !area.contains(point, true)) {
            self.area = None;
            self.icon_pressed = false;
            return true;
        }
        false
    }

    fn up(
        &mut self,
        point: Anchor,
        root: Option<isize>,
        capture: impl FnOnce() -> Foreground,
        metrics: &Metrics,
    ) -> Option<Foreground> {
        self.moved(point, metrics);
        let press = self.press.take()?;
        // 外部按下后在弹窗内或其他窗口松开，只结束手势，不再读取前台信息。
        let root = root.filter(|&root| root != 0 && root == press.start.root)?;
        let target = capture();
        if root != target.active
            || target.focus == 0
            || target.process == 0
            || target.process == std::process::id()
        {
            return None;
        }
        if !press.dragged && !press.double {
            self.last = Some(press.start);
            return None;
        }
        self.area = (metrics.placement)(point);
        self.area.map(|_| target)
    }
}

struct Listener {
    popup: Option<WordSelection>,
    tx: Sender<Command>,
    preview: bool,
    metrics: Metrics,
    gesture: Gesture,
    overflow: bool,
}

// 同一线程独占手势状态。队列为退出、热键和失效保留独立余量。
const INPUT_LIMIT: usize = 64;

impl Listener {
    fn selection_changed(&mut self, hook: HWINEVENTHOOK, window: isize) {
        if let Some(watch) = &self.popup
            && watch.hook == hook
            && watch.focus == window
        {
            let id = watch.id;
            self.popup = None;
            self.send(Input::Dismiss(id));
        }
    }

    fn send(&mut self, input: Input<Foreground>) {
        self.enqueue(Command::Input(input));
    }

    fn enqueue(&mut self, command: Command) {
        if self.tx.len() >= INPUT_LIMIT {
            self.gesture = Gesture::default();
            if !self.overflow {
                self.overflow = true;
                let _ = self.tx.try_send(Command::Input(Input::Overflow));
            }
            return;
        }
        self.overflow = false;
        let _ = self.tx.try_send(command);
    }

    fn foreground(&mut self, window: isize) {
        if self.gesture.verifying {
            // 等待界面判断是否正好回到原窗口，期间按键仍须使复核失效。
            self.enqueue(Command::IconForeground(window));
        } else {
            self.cancel(Input::Switch);
        }
    }

    fn cancel(&mut self, input: Input<Foreground>) {
        let waiting = self.gesture.area.is_some() || self.gesture.verifying;
        self.gesture = Gesture::default();
        if waiting || !matches!(input, Input::Key) {
            self.send(input);
        }
    }

    fn mouse(
        &mut self,
        message: u32,
        point: Anchor,
        time: u32,
        hit: impl FnOnce(Anchor) -> Option<isize>,
        capture: impl FnOnce() -> Foreground,
    ) {
        match message {
            WM_MOUSEMOVE => {
                if self.preview && self.gesture.moved(point, &self.metrics) {
                    self.send(Input::Away);
                }
            }
            WM_LBUTTONUP if self.gesture.icon_pressed => {
                self.gesture.icon_pressed = false;
                // 非激活窗口可能收不到越界释放。只补发取消，提交始终由 GPUI 判定。
                if self
                    .gesture
                    .area
                    .take()
                    .is_some_and(|area| area.contains(point, false))
                {
                    self.gesture.verifying = true;
                } else {
                    self.cancel(Input::Press);
                }
            }
            WM_LBUTTONUP if self.gesture.press.is_some() => {
                let at = Instant::now();
                if let Some(target) = self.gesture.up(point, hit(point), capture, &self.metrics) {
                    self.send(Input::Release(target, point, at));
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL => {
                let Some(root) = hit(point) else {
                    if let Some(area) = self.gesture.area {
                        if message == WM_LBUTTONDOWN && area.contains(point, false) {
                            self.gesture.icon_pressed = true;
                        } else {
                            self.cancel(Input::Press);
                        }
                        return;
                    }
                    // 内部按下后拖出窗口，即使在外部松开也没有外部起点。
                    self.gesture = Gesture::default();
                    return;
                };
                if message == WM_LBUTTONDOWN && self.preview && root != 0 {
                    self.gesture
                        .down(Click { point, root, time }, &self.metrics);
                    self.send(Input::Press);
                } else if matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
                    self.cancel(Input::Wheel);
                } else {
                    self.cancel(Input::Press);
                }
            }
            _ => {}
        }
    }
}

// None 表示本进程，0 表示归属不明，只能取消，不能成为预览来源。
fn external_root(point: Anchor) -> Option<isize> {
    let mut pid = 0;
    // SAFETY: 命中测试使用物理坐标。借用系统窗口标识，不读取标题或跨进程指针。
    unsafe {
        let hwnd = WindowFromPhysicalPoint(POINT {
            x: point.x,
            y: point.y,
        });
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return Some(0);
        }
        (pid != std::process::id()).then(|| GetAncestor(hwnd, GA_ROOT) as isize)
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

fn with_listener(f: impl FnOnce(&mut Listener)) {
    ACTIVE.with(|slot| {
        if let Ok(mut active) = slot.try_borrow_mut()
            && let Some(listener) = active.as_mut()
        {
            f(listener);
        }
    });
}

unsafe extern "system" fn mouse(code: i32, w: usize, l: isize) -> isize {
    if code == HC_ACTION as i32 && l != 0 {
        // SAFETY: 系统在有效低级鼠标回调期间提供 MSLLHOOKSTRUCT，只复制坐标和时间。
        let data = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        let point = Anchor {
            x: data.pt.x,
            y: data.pt.y,
        };
        with_listener(|listener| {
            listener.mouse(
                w as u32,
                point,
                data.time,
                external_root,
                Foreground::capture,
            )
        });
    }
    // SAFETY: 原样传递回调参数，不拦截输入。
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

unsafe extern "system" fn keyboard(code: i32, w: usize, l: isize) -> isize {
    if code == HC_ACTION as i32 && matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        with_listener(|listener| listener.cancel(Input::Key));
    }
    // SAFETY: 不解引用键盘数据，原样交给下一个回调。
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

unsafe extern "system" fn switched(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    with_listener(|listener| listener.foreground(hwnd as isize));
}

// 仅关注原文档的选区变化，不读取按键、选区内容或插入点坐标。
struct WordSelection {
    id: RequestId,
    focus: isize,
    hook: HWINEVENTHOOK,
}

unsafe extern "system" fn selection_changed(
    hook: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    with_listener(|listener| listener.selection_changed(hook, hwnd as isize));
}

#[derive(Default)]
pub(super) struct Hooks {
    selection: HWINEVENTHOOK,
    mouse: HHOOK,
    keyboard: HHOOK,
    foreground: HWINEVENTHOOK,
}

impl Hooks {
    pub(super) fn watch_popup(&mut self, shown: Option<RequestId>) {
        with_listener(|listener| listener.popup = None);
        // SAFETY: 托盘线程独占钩子，先使旧回调失效再撤销。窗口仅作系统标识，
        // 类名使用定长缓冲区，静态回调只在本线程接收指定进程、线程的选区事件。
        unsafe {
            if !self.selection.is_null() {
                UnhookWinEvent(self.selection);
                self.selection = null_mut();
            }
            let Some(id) = shown else { return };
            let target = Foreground::capture();
            if target.focus == 0 || target.process == 0 || target.process == std::process::id() {
                return;
            }
            let mut process = 0;
            let thread = GetWindowThreadProcessId(target.focus as HWND, &mut process);
            if thread == 0 || process != target.process {
                return;
            }
            let mut buf = [0u16; 16];
            let n = GetClassNameW(target.focus as HWND, buf.as_mut_ptr(), buf.len() as i32);
            if !buf[..n as usize].iter().copied().eq("_WwG".encode_utf16()) {
                return;
            }
            self.selection = SetWinEventHook(
                EVENT_OBJECT_TEXTSELECTIONCHANGED,
                EVENT_OBJECT_TEXTSELECTIONCHANGED,
                null_mut(),
                Some(selection_changed),
                target.process,
                thread,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if self.selection.is_null() {
                tracing::warn!("无法监听 Word 选区变化，仍可用 Esc 收起弹窗");
            } else {
                with_listener(|listener| {
                    listener.popup = Some(WordSelection {
                        id,
                        focus: target.focus,
                        hook: self.selection,
                    })
                });
            }
        }
    }

    pub(super) fn install(mode: Listening, tx: Sender<Command>) -> io::Result<Self> {
        let mut hooks = Self::default();
        if mode == Listening::Off {
            return Ok(hooks);
        }
        let preview = mode == Listening::Preview;
        ACTIVE.with(|slot| {
            slot.replace(Some(Listener {
                popup: None,
                tx,
                preview,
                metrics: Metrics::system(),
                gesture: Gesture::default(),
                overflow: false,
            }))
        });
        // SAFETY: 回调为进程内静态函数，低级钩子和进程外事件均在本消息线程回调。
        // 每次注册立即保存句柄，部分失败也由 Drop 在同线程撤销。
        unsafe {
            let module = GetModuleHandleW(null_mut());
            if module.is_null() {
                return Err(io::Error::last_os_error());
            }
            hooks.mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
            if hooks.mouse.is_null() {
                return Err(io::Error::last_os_error());
            }
            hooks.foreground = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(switched),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if hooks.foreground.is_null() {
                return Err(io::Error::last_os_error());
            }
            if preview {
                hooks.keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
                if hooks.keyboard.is_null() {
                    return Err(io::Error::last_os_error());
                }
            }
        }
        Ok(hooks)
    }

    pub(super) fn set_preview(&mut self, enabled: bool) -> io::Result<()> {
        Self::reset();
        // SAFETY: 在安装线程变更本对象的键盘钩子，撤销成功后立即清空句柄。
        unsafe {
            if enabled && self.keyboard.is_null() {
                let module = GetModuleHandleW(null_mut());
                if module.is_null() {
                    return Err(io::Error::last_os_error());
                }
                self.keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
                if self.keyboard.is_null() {
                    return Err(io::Error::last_os_error());
                }
            }
            with_listener(|listener| listener.preview = enabled);
            if !enabled && !self.keyboard.is_null() {
                if UnhookWindowsHookEx(self.keyboard) == 0 {
                    return Err(io::Error::last_os_error());
                }
                self.keyboard = null_mut();
            }
        }
        Ok(())
    }

    pub(super) fn reset() {
        with_listener(|listener| {
            listener.gesture = Gesture::default();
            listener.overflow = false;
        });
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        self.watch_popup(None);
        ACTIVE.with(|slot| slot.replace(None));
        // SAFETY: 仅撤销本线程成功注册的非空句柄，每个句柄只释放一次。
        unsafe {
            if !self.keyboard.is_null() {
                UnhookWindowsHookEx(self.keyboard);
            }
            if !self.foreground.is_null() {
                UnhookWinEvent(self.foreground);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
        }
    }
}

#[cfg(test)]
mod tests;
