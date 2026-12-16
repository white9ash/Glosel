//! 保留每次弹出的物理锚点。用户移动窗口后，后续内容更新以窗口当前位置为准。
mod input;
use super::WindowCheck;
use crate::popup_axis;
use glosel_core::interaction::Anchor;
pub(super) use input::finish as finish_drag;
use std::{io, mem::size_of};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

/// 结果窗四周留给阴影的逻辑像素，计入窗口尺寸，但不参与鼠标命中。
pub const POPUP_PADDING: i32 = 8;
/// GPUI 与原生命中测试共用的结果窗圆角半径。
pub const POPUP_RADIUS: i32 = 10;
const WIDTH: i32 = 390 + 2 * POPUP_PADDING;
const MIN_HEIGHT: i32 = 112;
const MAX_HEIGHT: i32 = 420;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    origin: Anchor,
    width: i32,
    height: i32,
}

impl Frame {
    fn read(hwnd: HWND) -> io::Result<Self> {
        let mut r = RECT::default();
        // SAFETY: 系统仅在同步调用期间写入本地 RECT，不保存窗口引用。
        if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            origin: Anchor {
                x: r.left,
                y: r.top,
            },
            width: r.right - r.left,
            height: r.bottom - r.top,
        })
    }

    fn fit(
        anchor: Anchor,
        moved: Option<Anchor>,
        work: RECT,
        dpi: i32,
        height: i32,
        minimum: i32,
    ) -> Self {
        let height = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
        let (x, width) = popup_axis(anchor.x, WIDTH, work.left, work.right, dpi);
        let (y, height) = popup_axis(anchor.y, height, work.top, work.bottom, dpi);
        let Some(at) = moved else {
            return Self {
                origin: Anchor { x, y },
                width,
                height,
            };
        };

        // 手动放置后优先缩短正文视区，保留标题和至少一行正文。工作区过小时以边界为准。
        let min_height = (minimum.clamp(MIN_HEIGHT, MAX_HEIGHT) * dpi / 96).min(height);
        let x = at.x.clamp(work.left, work.right - width);
        let y = at.y.clamp(work.top, work.bottom - min_height);
        Self {
            origin: Anchor { x, y },
            width,
            height: height.min(work.bottom - y),
        }
    }
}

fn work_area(anchor: Anchor, moved: Option<HWND>) -> io::Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 句柄来自当前线程的结果窗或触发点，系统同步写入已初始化的本地结构。
    unsafe {
        let monitor = match moved {
            Some(hwnd) => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(
                POINT {
                    x: anchor.x,
                    y: anchor.y,
                },
                MONITOR_DEFAULTTONEAREST,
            ),
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let work = info.rcWork;
    if work.left >= work.right || work.top >= work.bottom {
        return Err(io::Error::other("显示器工作区为空"));
    }
    Ok(work)
}

/// 一次可见会话的定位记录。只保存坐标，不持有原生窗口句柄。
pub struct PopupPlacement {
    anchor: Anchor,
    last: Anchor,
    dragged: bool,
    check: WindowCheck,
}

impl PopupPlacement {
    /// 在图标松开点或快捷键触发点显示紧凑窗口。示例使用当前光标。
    /// 须在 GPUI 窗口更新回调外调用，避免同步缩放导致重复借用。
    pub fn show(handle: isize, check: WindowCheck, anchor: Option<Anchor>) -> io::Result<Self> {
        Self::open(handle, MIN_HEIGHT, check, anchor)
    }

    fn open(
        handle: isize,
        height: i32,
        check: WindowCheck,
        anchor: Option<Anchor>,
    ) -> io::Result<Self> {
        let hwnd = handle as HWND;
        input::prepare(hwnd, check)?;
        let anchor = match anchor {
            Some(point) => point,
            None => {
                let mut point = POINT::default();
                // SAFETY: 光标位置写入调用期间有效的本地结构。
                if unsafe { GetCursorPos(&mut point) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Anchor {
                    x: point.x,
                    y: point.y,
                }
            }
        };
        let mut placement = Self {
            anchor,
            last: anchor,
            dragged: false,
            check,
        };
        placement.apply(hwnd, height, MIN_HEIGHT, None, 0)?;
        Ok(placement)
    }

    /// 按 GPUI 实测逻辑高度调整当前可见窗口，不激活、不重新显示已隐藏窗口。
    pub fn resize(&mut self, handle: isize, height: i32) -> io::Result<()> {
        self.resize_with_minimum(handle, height, MIN_HEIGHT)
    }

    /// 拖动后尽量保留窗口原点，空间不足时为实际操作栏和首行正文留出逻辑高度。
    pub fn resize_with_minimum(
        &mut self,
        handle: isize,
        height: i32,
        minimum: i32,
    ) -> io::Result<()> {
        let hwnd = handle as HWND;
        let current = Frame::read(hwnd)?;
        // GPUI 测量的是客户区，SetWindowPos 使用外框高度。无标题栏的窗口也可能有系统边框。
        let mut client = RECT::default();
        // SAFETY: 仅查询本线程现有窗口，输出结构在同步调用期间有效。
        if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let border = (current.height - (client.bottom - client.top)).max(0);
        self.apply(hwnd, height, minimum, Some(current), border)
    }

    fn moved_origin(&mut self, current: Option<Frame>) -> Option<Anchor> {
        let origin = current?.origin;
        self.dragged |= origin != self.last;
        self.dragged.then_some(origin)
    }

    fn apply(
        &mut self,
        hwnd: HWND,
        height: i32,
        minimum: i32,
        current: Option<Frame>,
        border: i32,
    ) -> io::Result<()> {
        let moved = self.moved_origin(current);
        let work = work_area(self.anchor, moved.map(|_| hwnd))?;

        // 跨屏首次移动后窗口 DPI 才可能改变。最多按新 DPI 再校正一次。
        for attempt in 0..2 {
            // SAFETY: 仅查询、定位本线程窗口，不传入指针或转移所有权。
            unsafe {
                let dpi = GetDpiForWindow(hwnd) as i32;
                if dpi == 0 {
                    return Err(io::Error::last_os_error());
                }
                let border = (border * 96 + dpi - 1) / dpi;
                let outer = height.saturating_add(border);
                let target = Frame::fit(
                    self.anchor,
                    moved,
                    work,
                    dpi,
                    outer,
                    minimum.saturating_add(border),
                );
                if attempt == 0 && current == Some(target) {
                    self.last = target.origin;
                    return Ok(());
                }
                let flags = if current.is_none() {
                    SWP_SHOWWINDOW | SWP_FRAMECHANGED
                } else {
                    SWP_NOZORDER
                };
                if SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    target.origin.x,
                    target.origin.y,
                    target.width,
                    target.height,
                    SWP_NOACTIVATE | flags,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                if GetDpiForWindow(hwnd) as i32 != dpi {
                    continue;
                }
                let actual = Frame::read(hwnd)?;
                self.last = actual.origin;
                if self.check != WindowCheck::Off {
                    let Frame {
                        origin,
                        width,
                        height,
                    } = actual;
                    let inside = origin.x >= work.left
                        && origin.y >= work.top
                        && origin.x + width <= work.right
                        && origin.y + height <= work.bottom;
                    tracing::info!(
                        stage = "geometry",
                        dpi,
                        width,
                        height,
                        inside,
                        matched = actual == target,
                        dragged = self.dragged,
                        monitors = GetSystemMetrics(SM_CMONITORS)
                    );
                }
                return Ok(());
            }
        }
        Err(io::Error::other("弹窗所在屏幕的 DPI 不稳定"))
    }
}

/// 在当前光标处显示指定逻辑高度的弹窗。
pub fn position_popup(handle: isize, height: i32, check: WindowCheck) -> io::Result<()> {
    position_popup_at(handle, height, check, None)
}

/// 在指定触发点定位弹窗。需要随后按内容调整时使用 [PopupPlacement::show]。
pub fn position_popup_at(
    handle: isize,
    height: i32,
    check: WindowCheck,
    anchor: Option<Anchor>,
) -> io::Result<()> {
    PopupPlacement::open(handle, height, check, anchor).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT {
        left: -1920,
        top: -200,
        right: 0,
        bottom: 840,
    };

    #[test]
    fn measured_height_flips_around_the_original_anchor_at_each_scale() {
        for dpi in [96, 120, 144, 192] {
            let gap = 12 * dpi / 96;
            for x in [WORK.left, WORK.right - 1] {
                for y in [WORK.top, WORK.bottom - 1] {
                    for (measured, expected) in [(25, 112), (167, 167), (5000, 420)] {
                        let frame =
                            Frame::fit(Anchor { x, y }, None, WORK, dpi, measured, MIN_HEIGHT);
                        assert_eq!(frame.width - 2 * POPUP_PADDING * dpi / 96, 390 * dpi / 96);
                        assert_eq!(frame.height, expected * dpi / 96);
                        assert_eq!(
                            frame.origin.x,
                            if x == WORK.left {
                                x + gap
                            } else {
                                x - gap - frame.width
                            }
                        );
                        assert_eq!(
                            frame.origin.y,
                            if y == WORK.top {
                                y + gap
                            } else {
                                y - gap - frame.height
                            }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn automatic_growth_can_flip_but_a_drag_disables_reanchoring_until_reopen() {
        let anchor = Anchor { x: -1500, y: 600 };
        let compact = Frame::fit(anchor, None, WORK, 96, 80, MIN_HEIGHT);
        assert_eq!(compact.origin.y, 612);
        let mut placement = PopupPlacement {
            anchor,
            last: compact.origin,
            dragged: false,
            check: WindowCheck::Off,
        };
        let auto = placement.moved_origin(Some(compact));
        assert!(auto.is_none());
        let mut window = Frame::fit(anchor, auto, WORK, 96, 800, MIN_HEIGHT);
        assert_eq!(window.origin.y, 168);
        placement.last = window.origin;
        assert_eq!(placement.moved_origin(Some(window)), None);

        let dragged = Anchor { x: -790, y: 650 };
        window.origin = dragged;
        for (measured, expected) in [(80, 112), (900, 190), (150, 150)] {
            let moved = placement.moved_origin(Some(window));
            window = Frame::fit(anchor, moved, WORK, 96, measured, MIN_HEIGHT);
            placement.last = window.origin;
            assert_eq!(window.origin, dragged);
            assert_eq!(window.height, expected);
        }
        assert_eq!(Frame::fit(anchor, None, WORK, 96, 80, MIN_HEIGHT), compact);
    }

    #[test]
    fn c06_growing_controls_after_drag_keep_one_visible_line() {
        let at = Anchor { x: -1000, y: 650 };
        for dpi in [96, 120, 144, 192] {
            let frame = Frame::fit(at, Some(at), WORK, dpi, 600, 185);
            assert_eq!(frame.origin.y, at.y.min(WORK.bottom - 185 * dpi / 96));
            assert!(frame.height >= 185 * dpi / 96);
            assert!(frame.origin.y + frame.height <= WORK.bottom);
        }
    }

    #[test]
    fn moved_window_uses_the_new_monitors_scale_and_available_space() {
        let anchor = Anchor { x: 600, y: 550 };
        let moved = Some(Anchor { x: -1100, y: -80 });
        let frame = Frame::fit(anchor, moved, WORK, 144, 999, MIN_HEIGHT);
        assert_eq!(Some(frame.origin), moved);
        assert_eq!((frame.width, frame.height), (609, 630));
        let tiny = RECT {
            left: -250,
            top: 25,
            right: -15,
            bottom: 118,
        };
        for origin in [None, moved] {
            let frame = Frame::fit(anchor, origin, tiny, 192, 999, MIN_HEIGHT);
            assert_eq!(frame.origin, Anchor { x: -250, y: 25 });
            assert_eq!((frame.width, frame.height), (235, 93));
        }
    }
}
