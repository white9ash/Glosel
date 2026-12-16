//! 通过已有滚动句柄绘制滑块，不向正文中插入会影响自动测高和选区的元素。
use crate::theme::Palette;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

struct Track {
    bounds: Bounds<Pixels>,
    top: Pixels,
    height: Pixels,
    max: Pixels,
}

impl Track {
    fn new(scroll: &ScrollHandle) -> Option<Self> {
        let viewport = scroll.bounds();
        let max = scroll.max_offset().y;
        let available = viewport.size.height;
        if max <= px(0.) || available <= px(24.) {
            return None;
        }
        let height = (available * (available / (available + max))).max(px(24.));
        let top = (available - height) * (-scroll.offset().y / max).clamp(0., 1.);
        let bounds = Bounds::new(
            point(viewport.right(), viewport.top()),
            size(px(12.), available),
        );
        Some(Self {
            bounds,
            top,
            height,
            max,
        })
    }

    fn offset(&self, top: Pixels) -> Pixels {
        -self.max * (top / (self.bounds.size.height - self.height)).clamp(0., 1.)
    }
}

#[derive(Default, Clone)]
pub(crate) struct Scrollbar {
    grab: Rc<Cell<Option<Pixels>>>,
    hover: Rc<Cell<bool>>,
}

impl Scrollbar {
    /// 在滚动区域右侧的 12 px 留白中绘制滑块。父容器接收拖动，以便指针横向移出时仍可滚动。
    pub(crate) fn attach<T: 'static>(
        &self,
        panel: Div,
        p: Palette,
        handle: &ScrollHandle,
        cx: &Context<T>,
    ) -> Div {
        let scroll = handle.clone();
        let dragging = self.grab.get().is_some();
        let thumb = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let Some(track) = Track::new(&scroll) else {
                    return;
                };
                let hover = dragging || track.bounds.contains(&window.mouse_position());
                let width = if hover { px(6.) } else { px(3.) };
                let rect = Bounds::new(
                    point(
                        track.bounds.center().x - width / 2.,
                        track.bounds.top() + track.top,
                    ),
                    size(width, track.height),
                );
                window.paint_quad(
                    fill(rect, p.muted.opacity(if hover { 0.78 } else { 0.42 }))
                        .corner_radii(width / 2.),
                );
            },
        )
        .absolute()
        .inset_0();
        let down = self.clone();
        let pressed = handle.clone();
        let motion = self.clone();
        let moving = handle.clone();
        let release = |bar: Self| {
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                if bar.grab.take().is_some() {
                    cx.notify();
                }
            })
        };
        panel
            .child(thumb)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    if let Some(track) =
                        Track::new(&pressed).filter(|t| t.bounds.contains(&e.position))
                    {
                        let y = e.position.y - track.bounds.top();
                        let grab = if (track.top..=track.top + track.height).contains(&y) {
                            y - track.top
                        } else {
                            track.height / 2.
                        };
                        down.grab.set(Some(grab));
                        pressed.set_offset(point(px(0.), track.offset(y - grab)));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    motion.grab.set(None);
                }
                let Some(track) = Track::new(&moving) else {
                    return;
                };
                if let Some(grab) = motion.grab.get() {
                    moving.set_offset(point(
                        px(0.),
                        track.offset(e.position.y - track.bounds.top() - grab),
                    ));
                    cx.notify();
                }
                let hover = track.bounds.contains(&e.position);
                if motion.hover.replace(hover) != hover {
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, release(self.clone()))
            .on_mouse_up_out(MouseButton::Left, release(self.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::Track;
    use gpui::{Bounds, point, px, size};
    #[test]
    fn thumb_travel_covers_the_entire_document() {
        let t = Track {
            bounds: Bounds::new(point(px(10.), px(30.)), size(px(12.), px(100.))),
            top: px(0.),
            height: px(24.),
            max: px(400.),
        };
        assert_eq!(t.offset(px(-20.)), px(0.));
        assert_eq!(t.offset(px(38.)), px(-200.));
        assert_eq!(t.offset(px(90.)), px(-400.));
    }
}
