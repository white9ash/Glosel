//! 图标的定位和远离检测共用物理坐标及目标屏幕的有效 DPI。
use crate::popup_axis;
use glosel_core::interaction::Anchor;
use std::io;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

/// 划词图标的逻辑边长。
pub const ICON_SIZE: i32 = 24;
/// 与 GPUI 绘制共用的逻辑圆角半径。
pub const ICON_RADIUS: i32 = 7;
/// 透明窗口四周为阴影预留的逻辑像素，不计入定位和命中范围。
pub const ICON_PADDING: i32 = 8;

/// 按窗口客户区的物理像素坐标判断点击，排除阴影和透明角落。
pub fn icon_hit_test(x: i32, y: i32, width: i32, height: i32) -> bool {
    const WINDOW_SIZE: i32 = ICON_SIZE + 2 * ICON_PADDING;
    let inset = |span| (span * ICON_PADDING + WINDOW_SIZE / 2) / WINDOW_SIZE;
    let (dx, dy) = (inset(width), inset(height));
    inside_button(x - dx, y - dy, width - 2 * dx, height - 2 * dy)
}

fn inside_button(x: i32, y: i32, width: i32, height: i32) -> bool {
    if !(0..width).contains(&x) || !(0..height).contains(&y) {
        return false;
    }
    let radius = width.min(height) as f32 * ICON_RADIUS as f32 / ICON_SIZE as f32;
    let distance = |pos: i32, span: i32| {
        let inset = pos.min(span - 1 - pos) as f32 + 0.5;
        (radius - inset).max(0.)
    };
    let dx = distance(x, width);
    let dy = distance(y, height);
    dx * dx + dy * dy <= radius * radius
}

#[derive(Clone, Copy, Debug)]
pub(super) struct IconBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    margin: i32,
}

impl IconBounds {
    fn new(point: Anchor, work: RECT, dpi: i32) -> Self {
        let (x, width) = popup_axis(point.x, ICON_SIZE, work.left, work.right, dpi);
        let (y, height) = popup_axis(point.y, ICON_SIZE, work.top, work.bottom, dpi);
        Self {
            x,
            y,
            width,
            height,
            margin: 48 * dpi / 96,
        }
    }

    pub(super) fn at(anchor: Anchor) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut x = 0;
        let mut y = 0;
        // SAFETY: 借用松开点所在的显示器句柄，所有输出地址在同步调用期间有效。
        unsafe {
            let monitor = MonitorFromPoint(
                POINT {
                    x: anchor.x,
                    y: anchor.y,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            if GetMonitorInfoW(monitor, &mut info) == 0
                || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0
                || x == 0
                || info.rcWork.left >= info.rcWork.right
                || info.rcWork.top >= info.rcWork.bottom
            {
                return None;
            }
        }
        Some(Self::new(anchor, info.rcWork, x as i32))
    }

    pub(super) fn contains(self, point: Anchor, expanded: bool) -> bool {
        if !expanded {
            return inside_button(point.x - self.x, point.y - self.y, self.width, self.height);
        }
        // 远离检测仍按外扩的矩形，经过透明角落时不提前收起图标。
        let gap = self.margin;
        (self.x - gap..self.x + self.width + gap).contains(&point.x)
            && (self.y - gap..self.y + self.height + gap).contains(&point.y)
    }

    // 先按按钮本身定位，再为阴影扩窗，避免改变靠近工作区边缘时的翻转条件。
    fn window(self) -> RECT {
        let inset = |span| (span * ICON_PADDING + ICON_SIZE / 2) / ICON_SIZE;
        let (dx, dy) = (inset(self.width), inset(self.height));
        RECT {
            left: self.x - dx,
            top: self.y - dy,
            right: self.x + self.width + dx,
            bottom: self.y + self.height + dy,
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(anchor: Anchor) -> Option<Self> {
        Some(Self::new(
            anchor,
            RECT {
                left: -1000,
                top: -1000,
                right: 1000,
                bottom: 1000,
            },
            96,
        ))
    }
}

// GPUI 0.3 对 WM_MOUSEACTIVATE 默认返回 MA_ACTIVATE。仅此窗口保留原应用焦点并正常收到点击。
unsafe extern "system" fn icon_proc(
    hwnd: HWND,
    message: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    if message == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as isize;
    }
    // 图标没有标题栏和可拖动边框。整个窗口均为客户区，避免系统预留的左右边框裁掉“T”。
    if message == WM_NCCALCSIZE {
        return 0;
    }
    if message == WM_NCHITTEST {
        // 只限制命中，不裁剪 GPUI 的半透明边缘。副屏的屏幕坐标可能为负。
        let mut rect = RECT::default();
        // SAFETY: 子类回调期间窗口有效，系统同步写入栈上的矩形。
        if unsafe { GetWindowRect(hwnd, &mut rect) } != 0
            && icon_hit_test(
                l as i16 as i32 - rect.left,
                (l >> 16) as i16 as i32 - rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            )
        {
            return HTCLIENT as isize;
        }
        return HTTRANSPARENT as isize;
    }
    // SAFETY: 子类仅在图标所属线程注册，其他消息按原参数交回 GPUI。
    unsafe { DefSubclassProc(hwnd, message, w, l) }
}

/// 收起本线程的图标。仅在图标被外部激活时让 Windows 自行选择下一前台窗口。
/// 返回 true 表示点击复核必须等待系统的前台变更通知。
pub fn hide_icon(handle: isize) -> io::Result<bool> {
    let hwnd = handle as HWND;
    // SAFETY: 只操作调用方刚取得的本线程图标句柄，在 GPUI 更新回调外同步隐藏。
    unsafe {
        if !hwnd.is_null() && GetForegroundWindow() == hwnd {
            ShowWindow(hwnd, SW_HIDE);
            if IsWindowVisible(hwnd) != 0 {
                return Err(io::Error::other("图标仍然可见"));
            }
            return Ok(true);
        }
    }
    super::hide_popup(handle).map(|()| false)
}

/// 在松开点所在工作区显示不激活的 GPUI 图标。须在原窗口线程、GPUI 更新回调外调用。
pub fn show_icon(handle: isize, anchor: Anchor) -> io::Result<()> {
    show_icon_with_check(handle, anchor, super::WindowCheck::Off)
}

/// 仅在交互验收下将图标暴露为独立的可定位窗口，仍不激活。
pub fn show_icon_with_check(
    handle: isize,
    anchor: Anchor,
    check: super::WindowCheck,
) -> io::Result<()> {
    let bounds = IconBounds::at(anchor)
        .ok_or_else(|| io::Error::other("无法定位划词图标"))?
        .window();
    let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
    let hwnd = handle as HWND;
    // SAFETY: 使用同线程 GPUI 弹出的工具窗口，扩展样式原含 TOPMOST。重复安装同一子类只更新数据。
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let next = if check == super::WindowCheck::Interactive {
            (style & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW
        } else {
            style
        };
        let frame = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let borderless = (frame
            & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX))
            | WS_POPUP;
        if style == 0
            || (frame != borderless && SetWindowLongW(hwnd, GWL_STYLE, borderless as i32) == 0)
            || SetWindowLongW(hwnd, GWL_EXSTYLE, (next | WS_EX_NOACTIVATE) as i32) == 0
            || SetWindowSubclass(hwnd, Some(icon_proc), 1, 0) == 0
        {
            return Err(io::Error::last_os_error());
        }
        // 隐藏时先将窗口移到目标屏，等 GPUI 同步处理 WM_DPICHANGED 再确定最终尺寸。
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.left,
            bounds.top,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client) == 0 {
            return Err(io::Error::last_os_error());
        }
        if (client.right - client.left, client.bottom - client.top) != (width, height) {
            tracing::warn!(
                width = client.right - client.left,
                height = client.bottom - client.top,
                expected_width = width,
                expected_height = height,
                "划词图标尺寸异常"
            );
            return Err(io::Error::other("划词图标客户区与预定尺寸不一致"));
        }
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.left,
            bounds.top,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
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
    fn rounded_hits_exclude_transparent_pixels_without_shrinking_the_away_area() {
        let work = RECT {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: 0,
        };
        for (dpi, side, first_on_top) in [(96, 24, 4), (120, 30, 6), (144, 36, 7), (192, 48, 10)] {
            let icon = IconBounds::new(Anchor { x: -400, y: -300 }, work, dpi);
            assert_eq!((icon.width, icon.height), (side, side));
            let at = |x, y| Anchor {
                x: icon.x + x,
                y: icon.y + y,
            };
            for x in 0..side {
                for y in 0..side {
                    let hit = icon.contains(at(x, y), false);
                    assert_eq!(hit, icon.contains(at(side - 1 - x, y), false));
                    assert_eq!(hit, icon.contains(at(y, x), false));
                    assert!(icon.contains(at(x, y), true));
                    if y == 0 {
                        assert_eq!(hit, (first_on_top..side - first_on_top).contains(&x));
                    }
                }
            }
            assert!(icon.contains(at(side / 2, side / 2), false));
            assert!(!icon.contains(at(-1, side / 2), false));
            assert!(!icon.contains(at(side, side / 2), false));
        }
    }

    #[test]
    fn window_shadow_never_extends_button_hit_area() {
        for dpi in [96, 110, 120, 144, 168, 192, 240] {
            let work = RECT {
                left: -1600,
                top: -900,
                right: 0,
                bottom: 0,
            };
            let button = IconBounds::new(Anchor { x: -1, y: -1 }, work, dpi);
            let window = button.window();
            let width = window.right - window.left;
            let height = window.bottom - window.top;
            assert!(window.left < button.x && window.top < button.y);
            for x in 0..width {
                for y in 0..height {
                    let point = Anchor {
                        x: window.left + x,
                        y: window.top + y,
                    };
                    assert_eq!(
                        icon_hit_test(x, y, width, height),
                        button.contains(point, false)
                    );
                }
            }
        }
    }

    #[test]
    fn corners_flip_and_path_from_anchor_stays_inside_even_on_secondary_display() {
        for dpi in [96, 120, 144, 192] {
            for left in [-1920, 0, 1920] {
                let work = RECT {
                    left,
                    top: -240,
                    right: left + 1920,
                    bottom: 800,
                };
                for x in [left, work.right - 1] {
                    for y in [work.top, work.bottom - 1] {
                        let start = Anchor { x, y };
                        let icon = IconBounds::new(start, work, dpi);
                        let gap = 12 * dpi / 96;
                        assert_eq!(icon.width, 24 * dpi / 96);
                        assert_eq!(
                            icon.x,
                            if x == left {
                                x + gap
                            } else {
                                x - gap - icon.width
                            }
                        );
                        assert_eq!(
                            icon.y,
                            if y == work.top {
                                y + gap
                            } else {
                                y - gap - icon.height
                            }
                        );
                        for step in 0..=100 {
                            let p = Anchor {
                                x: x + (icon.x + icon.width / 2 - x) * step / 100,
                                y: y + (icon.y + icon.height / 2 - y) * step / 100,
                            };
                            assert!(icon.contains(p, true));
                        }
                        assert!(!icon.contains(
                            Anchor {
                                x: icon.x - 48 * dpi / 96 - 1,
                                y: icon.y
                            },
                            true
                        ));
                    }
                }
            }
        }
    }
}
