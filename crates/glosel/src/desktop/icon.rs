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
        let pressed = self.pressed.is_some();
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
            .child(crate::logo::mark(p.ink, pressed));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(button)
    }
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
