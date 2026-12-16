//! GPUI 默认在 WM_MOUSEACTIVATE 时激活窗口。结果窗需要接收鼠标，同时保留原应用焦点。
use super::{Anchor, Frame, POPUP_PADDING, POPUP_RADIUS, WindowCheck};
use std::{cell::Cell, io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
        },
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const DRAG_TIMER: usize = 0x474c;

#[derive(Clone, Copy)]
struct Drag {
    hwnd: HWND,
    offset: Anchor,
    last: Anchor,
}

impl Drag {
    fn new(hwnd: HWND, origin: Anchor, point: Anchor) -> Self {
        Self {
            hwnd,
            offset: Anchor {
                x: point.x - origin.x,
                y: point.y - origin.y,
            },
            last: point,
        }
    }

    fn move_to(&mut self, point: Anchor) -> Option<Anchor> {
        if self.last == point {
            return None;
        }
        self.last = point;
        Some(Anchor {
            x: point.x - self.offset.x,
            y: point.y - self.offset.y,
        })
    }
}

// GPUI 线程只复用一个结果窗。按下时只记相对位置，不保存轨迹。
thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

fn cursor() -> Option<Anchor> {
    let mut point = POINT::default();
    // SAFETY: 系统同步写入本地坐标。
    (unsafe { GetCursorPos(&mut point) } != 0).then_some(Anchor {
        x: point.x,
        y: point.y,
    })
}

fn active(hwnd: HWND) -> Option<Drag> {
    DRAG.get().filter(|drag| drag.hwnd == hwnd)
}

pub(in crate::desktop) fn finish(hwnd: HWND) {
    if active(hwnd).is_some() {
        DRAG.set(None);
        // SAFETY: 只撤销本线程在此窗口设置的拖动定时器。
        unsafe {
            KillTimer(hwnd, DRAG_TIMER);
        }
    }
    // SAFETY: 仅在本线程、当前窗口仍持有捕获时释放，不影响其他窗口。
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}

fn start(hwnd: HWND) {
    let (Some(point), Ok(frame)) = (cursor(), Frame::read(hwnd)) else {
        return;
    };
    // SAFETY: 仅为本线程窗口启动无回调的消息定时器，捕获在松开、取消或隐藏时释放。
    unsafe {
        if SetTimer(hwnd, DRAG_TIMER, 16, None) == 0 {
            return;
        }
        SetCapture(hwnd);
    }
    DRAG.set(Some(Drag::new(hwnd, frame.origin, point)));
}

fn move_title(mut drag: Drag) {
    if !primary_down() {
        drop_title(drag);
        return;
    }
    let Some(point) = cursor() else {
        finish(drag.hwnd);
        return;
    };
    let Some(origin) = drag.move_to(point) else {
        return;
    };
    DRAG.set(Some(drag));
    // SAFETY: 窗口由当前线程持有，只移动位置，保留大小、层级和前台焦点。
    if unsafe {
        SetWindowPos(
            drag.hwnd,
            null_mut(),
            origin.x,
            origin.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        )
    } == 0
    {
        finish(drag.hwnd);
    }
}

// 只在松手时限制窗口，拖动途中允许跨过屏幕边界。小屏优先保留左上角标题。
fn visible_origin(frame: Frame, work: RECT) -> Anchor {
    Anchor {
        x: frame
            .origin
            .x
            .clamp(work.left, (work.right - frame.width).max(work.left)),
        y: frame
            .origin
            .y
            .clamp(work.top, (work.bottom - frame.height).max(work.top)),
    }
}

fn drop_title(drag: Drag) {
    let hwnd = drag.hwnd;
    finish(hwnd);
    // 以最后一次拖动点选择目标屏，不能让仍占多数面积的原屏把窗口拉回去。
    let Ok(work) = super::work_area(drag.last, None) else {
        return;
    };
    // 移到另一块屏幕后，系统可能按新 DPI 改变外框尺寸。
    for _ in 0..2 {
        let Ok(frame) = Frame::read(hwnd) else { return };
        let at = visible_origin(frame, work);
        if at == frame.origin {
            break;
        }
        // SAFETY: 只移动当前线程的结果窗，不改变焦点、大小或层级。
        if unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                at.x,
                at.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            )
        } == 0
        {
            break;
        }
    }
}

fn primary_down() -> bool {
    // SAFETY: 仅在标题拖动中检查鼠标主键是否仍按住，兼容系统左右键互换。
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(button.into()) < 0
    }
}

fn inside(frame: Frame, x: i32, y: i32, dpi: i32) -> bool {
    let padding = (POPUP_PADDING * dpi + 48) / 96;
    super::super::rounded_hit(
        x - frame.origin.x - padding,
        y - frame.origin.y - padding,
        frame.width - 2 * padding,
        frame.height - 2 * padding,
        POPUP_RADIUS as f32 * dpi as f32 / 96.,
    )
}

unsafe extern "system" fn popup_proc(
    hwnd: HWND,
    message: u32,
    w: usize,
    l: isize,
    _: usize,
    inspect: usize,
) -> isize {
    match message {
        WM_NCCALCSIZE => return 0,
        WM_NCHITTEST => {
            // SAFETY: 回调期间句柄有效，仅同步读取当前窗口的 DPI。
            let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
            if let Ok(frame) = Frame::read(hwnd)
                && !inside(frame, l as i16 as i32, (l >> 16) as i16 as i32, dpi)
            {
                return HTTRANSPARENT as isize;
            }
            // 正文和标题继续交给 GPUI，保留原有拖动区域。
        }
        WM_MOUSEACTIVATE => {
            if inspect != 0 {
                tracing::info!(stage = "mouse_activate", activate = false);
            }
            return MA_NOACTIVATE as isize;
        }
        WM_ACTIVATE if inspect != 0 && u32::from(w as u16) != WA_INACTIVE => {
            tracing::info!(
                stage = "activated",
                by_click = u32::from(w as u16) == WA_CLICKACTIVE
            );
        }
        // 系统标题拖动的默认处理还会尝试激活窗口。只接管 GPUI 命中的标题区域。
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => {
            start(hwnd);
            return 0;
        }
        WM_NCRBUTTONDOWN | WM_NCRBUTTONUP if w == HTCAPTION as usize => return 0,
        WM_TIMER if w == DRAG_TIMER => {
            // 非前台窗口拖出边界后可能收不到移动和松开消息。
            if let Some(drag) = active(hwnd) {
                move_title(drag);
            }
            return 0;
        }
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
            if let Some(drag) = active(hwnd) {
                move_title(drag);
                return 0;
            }
        }
        WM_LBUTTONUP | WM_NCLBUTTONUP => {
            if let Some(drag) = active(hwnd) {
                drop_title(drag);
                return 0;
            }
        }
        WM_CANCELMODE | WM_CAPTURECHANGED | WM_NCDESTROY => finish(hwnd),
        WM_SHOWWINDOW if w == 0 => finish(hwnd),
        _ => {}
    }
    // SAFETY: 子类只在本线程的结果窗口安装，其他消息原样交给 GPUI。
    unsafe { DefSubclassProc(hwnd, message, w, l) }
}

pub(super) fn prepare(hwnd: HWND, check: WindowCheck) -> io::Result<()> {
    finish(hwnd);
    // SAFETY: 仅调整本线程结果窗。GPUI 弹窗原样式带 TOPMOST，重复安装同一子类只更新数据。
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let frame = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let borderless = super::super::borderless(frame);
        let mut next = style | WS_EX_NOACTIVATE;
        if check == WindowCheck::Interactive {
            next = (next & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW;
        }
        if style == 0
            || (frame != borderless && SetWindowLongW(hwnd, GWL_STYLE, borderless as i32) == 0)
            || (next != style && SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32) == 0)
            || SetWindowSubclass(
                hwnd,
                Some(popup_proc),
                1,
                usize::from(check == WindowCheck::Interactive),
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_shadow_and_rounded_corners_are_outside_at_each_scale() {
        for dpi in [96, 120, 144, 192] {
            let frame = Frame {
                origin: Anchor { x: -900, y: -100 },
                width: 406 * dpi / 96,
                height: 200 * dpi / 96,
            };
            let inset = POPUP_PADDING * dpi / 96;
            for x in [inset, frame.width - 1 - inset] {
                for y in [inset, frame.height - 1 - inset] {
                    assert!(!inside(frame, x - 900, y - 100, dpi));
                }
                assert!(inside(frame, x - 900, 0, dpi));
            }
            for y in [inset - 1, frame.height - inset] {
                assert!(!inside(frame, -750, y - 100, dpi));
            }
            assert!(inside(frame, -750, inset - 100, dpi));
        }
    }

    #[test]
    fn c06_drop_keeps_all_edges_inside_the_destination_work_area() {
        let work = RECT {
            left: -1920,
            top: -120,
            right: 0,
            bottom: 920,
        };
        for (x, y, left, top) in [
            (-2100, -130, -1920, -120),
            (-15, -130, -585, -120),
            (-2100, 900, -1920, 290),
            (-15, 900, -585, 290),
            (-1000, 80, -1000, 80),
        ] {
            let frame = Frame {
                origin: Anchor { x, y },
                width: 585,
                height: 630,
            };
            assert_eq!(visible_origin(frame, work), Anchor { x: left, y: top });
            let tiny = RECT {
                right: -1700,
                bottom: 50,
                ..work
            };
            assert_eq!(visible_origin(frame, tiny), Anchor { x: -1920, y: -120 });
        }
    }

    #[test]
    fn drag_keeps_its_grab_point_outside_the_original_frame_and_deduplicates_ticks() {
        let start = Anchor { x: 230, y: 115 };
        let mut drag = Drag::new(null_mut(), Anchor { x: 80, y: 100 }, start);
        assert_eq!(drag.move_to(start), None);
        let outside = Anchor { x: -540, y: -10 };
        assert_eq!(drag.move_to(outside), Some(Anchor { x: -690, y: -25 }));
        assert_eq!(drag.move_to(outside), None);
        assert_eq!(drag.move_to(start), Some(Anchor { x: 80, y: 100 }));
    }
}
