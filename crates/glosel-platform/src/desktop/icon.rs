//! 图标的定位和远离检测共用物理坐标及目标屏幕的有效 DPI。
use crate::popup_axis;
use glosel_core::interaction::Anchor;
use std::io;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromPoint, SetWindowRgn,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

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
        let (x, width) = popup_axis(point.x, 24, work.left, work.right, dpi);
        let (y, height) = popup_axis(point.y, 24, work.top, work.bottom, dpi);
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
        let gap = if expanded { self.margin } else { 0 };
        (self.x - gap..self.x + self.width + gap).contains(&point.x)
            && (self.y - gap..self.y + self.height + gap).contains(&point.y)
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
    // 图标没有标题栏和可拖动边框。整个窗口均为客户区，避免系统预留的左右边框裁掉“译”。
    if message == WM_NCCALCSIZE {
        return 0;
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
    let bounds = IconBounds::at(anchor).ok_or_else(|| io::Error::other("无法定位划词图标"))?;
    let hwnd = handle as HWND;
    // SAFETY: 使用同线程 GPUI 弹出的工具窗口，扩展样式原含 TOPMOST。重复安装同一子类只更新数据。
    // 成功设置区域后所有权归系统，失败时只释放自行创建的区域。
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
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client) == 0 {
            return Err(io::Error::last_os_error());
        }
        if (client.right - client.left, client.bottom - client.top) != (bounds.width, bounds.height)
        {
            tracing::warn!(
                width = client.right - client.left,
                height = client.bottom - client.top,
                expected_width = bounds.width,
                expected_height = bounds.height,
                "划词图标尺寸异常"
            );
            return Err(io::Error::other("划词图标客户区与预定尺寸不一致"));
        }
        let diameter = bounds.width / 2;
        let region = CreateRoundRectRgn(
            0,
            0,
            bounds.width + 1,
            bounds.height + 1,
            diameter,
            diameter,
        );
        if region.is_null() {
            return Err(io::Error::last_os_error());
        }
        if SetWindowRgn(hwnd, region, 0) == 0 {
            let error = io::Error::last_os_error();
            DeleteObject(region);
            return Err(error);
        }
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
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
