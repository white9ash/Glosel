//! 图标复用独立的非激活工具窗口，不持有原文。
use crate::popup::native;
use anyhow::Result;
use async_channel::Sender;
use glosel_core::{
    RequestId,
    interaction::{Anchor, Input},
};
use glosel_platform::{
    Command, ICON_PADDING, ICON_RADIUS, ICON_SIZE, WindowCheck, hide_icon, icon_hit_test,
    show_icon_with_check,
};
use gpui::{prelude::*, *};
use std::time::Instant;

struct Icon {
    letters: [gpui::Path; 2],
    scale: f32,
    id: Option<RequestId>,
    pressed: Option<RequestId>,
    tx: Sender<Command>,
}

impl Icon {
    fn finish(&mut self, inside: bool) {
        let Some(id) = self.id.take() else { return };
        let input = if inside && self.pressed.take() == Some(id) {
            Input::Click(id, Instant::now())
        } else {
            Input::CancelIcon(id)
        };
        let _ = self.tx.try_send(Command::Input(input));
    }
}

// T 的横笔边缘贴齐物理像素，奇数宽的竖笔在中线两侧均分半像素，保持左右对称。
fn letter(scale: f32, pressed: bool) -> Result<gpui::Path> {
    let center = (ICON_PADDING + ICON_SIZE / 2) as f32;
    let shift = if pressed { 1. / scale } else { 0. };
    let at = |x, y| point(px(center + x), px(center + y + shift));
    let snap = |v: f32| (v * scale).round() / scale;
    let arm = snap(5.6);
    let stem = snap(2.45) / 2.;
    let top = snap(-5.6);
    let under = top + snap(2.25);
    let bottom = snap(6.55);
    let r = 0.72;
    let mut t = PathBuilder::fill();
    t.move_to(at(-arm + r, top));
    t.line_to(at(arm - r, top));
    t.curve_to(at(arm, top + r), at(arm, top));
    t.line_to(at(arm, under - r));
    t.curve_to(at(arm - r, under), at(arm, under));
    t.line_to(at(stem + r, under));
    t.curve_to(at(stem, under + r), at(stem, under));
    t.line_to(at(stem, bottom - r));
    t.curve_to(at(stem - r, bottom), at(stem, bottom));
    t.line_to(at(-stem + r, bottom));
    t.curve_to(at(-stem, bottom - r), at(-stem, bottom));
    t.line_to(at(-stem, under + r));
    t.curve_to(at(-stem - r, under), at(-stem, under));
    t.line_to(at(-arm + r, under));
    t.curve_to(at(-arm, under - r), at(-arm, under));
    t.line_to(at(-arm, top + r));
    t.curve_to(at(-arm + r, top), at(-arm, top));
    t.close();
    t.build()
}

fn shadows(scale: f32, depth: f32) -> Vec<BoxShadow> {
    let edge = px(1. / scale);
    vec![
        BoxShadow::new(px(0.), px(depth), black().opacity(0.12)).blur_radius(px(1.4)),
        BoxShadow::new(px(0.), px(2. * depth), black().opacity(0.09)).blur_radius(px(2.4 * depth)),
        // 内描边和顶部高光始终只有一个物理像素。
        BoxShadow::new(px(0.), px(0.), black().opacity(0.09))
            .spread_radius(edge)
            .inset(),
        BoxShadow::new(px(0.), edge, white().opacity(0.22)).inset(),
    ]
}

// 按下后 GPUI 会捕获鼠标，松手可能绕过原生窗口命中测试。
fn inside_icon(position: Point<Pixels>, window: &Window) -> bool {
    let physical = |p: Pixels| (f32::from(p) * window.scale_factor()).round() as i32;
    let size = window.viewport_size();
    icon_hit_test(
        physical(position.x),
        physical(position.y),
        physical(size.width),
        physical(size.height),
    )
}

impl Render for Icon {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::theme::IconColors::resolve(window, cx);
        let scale = window.scale_factor();
        if self.scale != scale {
            match letters(scale) {
                Ok(paths) => {
                    self.letters = paths;
                    self.scale = scale;
                }
                Err(error) => tracing::warn!(%error, "保留原有划词图标字形"),
            }
        }
        let pressed = self.pressed.is_some();
        let letter = self.letters[usize::from(pressed)].clone();
        let background = |[start, end]: [Rgba; 2]| {
            linear_gradient(
                165.,
                linear_color_stop(start, 0.),
                linear_color_stop(end, 1.),
            )
        };
        let button = div()
            .id("translate-selection")
            .role(Role::Button)
            .aria_label("翻译选中文字")
            .size(px(ICON_SIZE as f32))
            // 由 GPUI 在透明窗口上一次绘制圆角，保留抗锯齿过渡。
            .rounded(px(ICON_RADIUS as f32))
            .bg(background(if pressed { p.pressed } else { p.normal }))
            .shadow(shadows(scale, if pressed { 0.5 } else { 1. }))
            .cursor_pointer()
            // 持续跟踪按钮进出。Windows 离窗时只刷新窗口状态，按钮仍可能保留上次命中。
            .hover(|s| {
                if !pressed && window.is_window_hovered() {
                    s.bg(background(p.hover)).shadow(shadows(scale, 1.15))
                } else {
                    s
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.pressed = view.id.filter(|_| inside_icon(event.position, window));
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, window, _| {
                    view.finish(inside_icon(event.position, window));
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.finish(false)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, _, _, _| view.finish(false)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.paint_path(letter, p.ink);
                    },
                )
                .size_full(),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(button)
    }
}

fn letters(scale: f32) -> Result<[gpui::Path; 2]> {
    Ok([letter(scale, false)?, letter(scale, true)?])
}

#[derive(Default)]
pub(super) struct IconWindow {
    window: Option<WindowHandle<Icon>>,
    visible: bool,
}

impl IconWindow {
    pub(super) fn visible(&self) -> bool {
        self.visible
    }

    // 首次创建会让出界面线程。保持隐藏，调用方恢复后先检查排队中的失效事件。
    pub async fn prepare(&mut self, cx: &mut AsyncApp, tx: Sender<Command>) -> Result<()> {
        if self.window.is_none() {
            let letters = letters(1.)?;
            let side = px((ICON_SIZE + 2 * ICON_PADDING) as f32);
            let options = WindowOptions {
                kind: WindowKind::PopUp,
                window_background: WindowBackgroundAppearance::Transparent,
                titlebar: None,
                show: false,
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(side, side),
                ))),
                ..Default::default()
            };
            self.window = Some(
                cx.open_window(options, move |window, cx| {
                    window.set_window_title("Glosel · 划词");
                    window.on_window_should_close(cx, |window, cx| {
                        if let Some(view) = window.root::<Icon>().flatten() {
                            view.update(cx, |icon, _| icon.finish(false));
                        }
                        false
                    });
                    cx.new(|_| Icon {
                        letters,
                        scale: 1.,
                        id: None,
                        pressed: None,
                        tx,
                    })
                })
                .await?,
            );
        }
        Ok(())
    }

    pub fn show(
        &mut self,
        cx: &mut AsyncApp,
        id: RequestId,
        point: Anchor,
        check: WindowCheck,
    ) -> Result<()> {
        let Some(window) = self.window else {
            anyhow::bail!("图标窗口不可用")
        };
        let handle = window.update(cx, |icon, w, cx| {
            icon.id = Some(id);
            icon.pressed = None;
            cx.notify();
            w.refresh();
            native(w)
        })??;
        show_icon_with_check(handle, point, check)?;
        self.visible = true;
        Ok(())
    }

    pub fn hide(&mut self, cx: &mut AsyncApp) -> bool {
        if !std::mem::take(&mut self.visible) {
            return false;
        }
        if let Some(window) = self.window {
            let result = window
                .update(cx, |icon, w, _| {
                    icon.id = None;
                    icon.pressed = None;
                    native(w)
                })
                .and_then(|handle| hide_icon(handle?).map_err(Into::into));
            match result {
                Ok(activated) => return activated,
                Err(_) => self.destroy(cx),
            }
        }
        false
    }

    pub fn destroy(&mut self, cx: &mut AsyncApp) {
        self.visible = false;
        if let Some(window) = self.window.take() {
            let _ = window.update(cx, |_, w, _| w.remove_window());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Icon, Input};
    use glosel_core::Session;

    #[test]
    fn callbacks_require_both_ends_of_one_left_click() {
        let mut session = Session::default();
        let old = session.begin();
        let id = session.begin();
        for (pressed, inside, valid) in [
            (None, true, false),
            (Some(old), true, false),
            (Some(id), false, false),
            (Some(id), true, true),
        ] {
            let (tx, rx) = async_channel::unbounded();
            let mut view = Icon {
                letters: super::letters(1.).unwrap(),
                scale: 1.,
                id: Some(id),
                pressed,
                tx,
            };
            view.finish(inside);
            view.finish(true);
            match rx.try_recv().unwrap() {
                Command::Input(Input::Click(current, _)) => assert!(valid && current == id),
                Command::Input(Input::CancelIcon(current)) => assert!(!valid && current == id),
                _ => panic!(),
            }
            assert!(rx.is_empty());
        }
    }
}
