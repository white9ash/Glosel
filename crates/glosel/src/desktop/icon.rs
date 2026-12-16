//! 图标复用独立的非激活工具窗口，不持有原文。
use crate::popup::native;
use anyhow::Result;
use async_channel::Sender;
use glosel_core::{
    RequestId,
    interaction::{Anchor, Input},
};
use glosel_platform::{Command, WindowCheck, hide_icon, show_icon_with_check};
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

impl Render for Icon {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::Flyout::resolve(window, cx);
        div()
            .id("translate-selection")
            .role(Role::Button)
            .aria_label("翻译选中文字")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            // 原生窗口的圆角半径为宽度的四分之一，边框沿用同一轮廓。
            .rounded(px(6.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_color(p.accent)
            .font_family(font)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(15.))
            .line_height(px(20.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover).border_color(p.accent))
            .active(move |s| s.bg(p.pressed))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.pressed = view.id),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.finish(true)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.finish(false)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, _, _, _| view.finish(false)),
            )
            .child("译")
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
            let options = WindowOptions {
                kind: WindowKind::PopUp,
                titlebar: None,
                show: false,
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(24.), px(24.)),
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
