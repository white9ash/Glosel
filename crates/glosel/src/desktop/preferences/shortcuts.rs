//! 按键录制只监听设置窗口内专门取得焦点的控件，不监听其他程序的输入。
use super::{Preferences, button, row, section, setting, title};
use glosel_core::config::{Hotkeys, Shortcut};
use gpui::{prelude::*, *};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Binding {
    Translate,
    Book,
}

pub(super) fn describe(keys: Hotkeys) -> String {
    format!(
        "翻译　{}　　生词本　{}",
        keys.translate,
        keys.vocabulary
            .map(|k| k.to_string())
            .unwrap_or_else(|| "未绑定".into())
    )
}

impl Preferences {
    pub(super) fn record(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(binding) = self.recording.take() else {
            return;
        };
        cx.stop_propagation();
        window.prevent_default();
        let k = &event.keystroke;
        let m = k.modifiers;
        self.message = None;
        if k.key != "escape" {
            let recorded = Shortcut::new(m.control, m.alt, m.shift, &k.key).or_else(|err| {
                let digit = glosel_platform::shifted_digit(&k.key).ok_or(err)?;
                Shortcut::new(m.control, m.alt, true, &digit.to_string())
            });
            match recorded {
                Ok(key) if !m.platform && !m.function => {
                    let mut keys = self.draft.hotkeys;
                    match binding {
                        Binding::Translate => keys.translate = key,
                        Binding::Book => keys.vocabulary = Some(key),
                    }
                    if Some(keys.translate) == keys.vocabulary {
                        self.message = Some(super::Warning("快捷键重复，已保留原组合".into()));
                    } else {
                        self.draft.hotkeys = keys;
                    }
                }
                _ => {
                    self.message = Some(super::Warning(
                        "请使用 Ctrl 或 Alt，可加 Shift，再按字母或数字。已保留原组合。".into(),
                    ))
                }
            }
        }
        cx.notify();
    }

    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let Some(previous) = self.autostart else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { glosel_platform::set_autostart(!previous) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = Some(if result.is_ok() {
                    this.autostart = Some(!previous);
                    super::Success("已更新当前用户登录启动项，无需另存设置。".into())
                } else {
                    super::Error("无法修改启动项，请检查权限和同名注册项。".into())
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn shortcuts(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let bindings = [
            (
                "translate-key",
                "翻译选中文字",
                Binding::Translate,
                Some(self.draft.hotkeys.translate),
            ),
            (
                "book-key",
                "打开生词本",
                Binding::Book,
                self.draft.hotkeys.vocabulary,
            ),
        ];
        section(p)
            .child(title(p, "全局快捷键"))
            .child("使用 Ctrl 或 Alt，可加 Shift，再按字母或数字。Esc 取消录制。若组合已被其他程序占用，请换一组。")
            .children(bindings.into_iter().map(|(id, name, binding, key)| {
                let recording = self.recording == Some(binding);
                let mut controls = row();
                if recording {
                    controls = controls.child(div().text_color(p.accent).child("请按下快捷键…"))
                        .child(button(p, "cancel-record", "取消录制", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.recording = None;
                                cx.notify();
                            })));
                } else {
                    controls = if let Some(key) = key {
                        controls.child(row().gap_1().children(key.to_string().split('+').map(|part| {
                            div().px_2().py_1().rounded(px(4.)).bg(p.toolbar)
                                .text_color(p.text).text_size(rems(0.8125))
                                .child(part.to_owned())
                        })))
                    } else {
                        controls.child("未绑定")
                    };
                    if self.recording.is_none() {
                        controls = controls.child(button(p, id, "录制", false)
                            .aria_label(if binding == Binding::Book { "录制生词本快捷键" } else { "录制翻译快捷键" })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if !this.busy {
                                    this.recording = Some(binding);
                                    this.message = None;
                                    window.focus(&this.recorder, cx);
                                    cx.notify();
                                }
                            })));
                        if binding == Binding::Book && key.is_some() {
                            controls = controls.child(button(p, "unbind", "清除绑定", false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.busy {
                                        this.draft.hotkeys.vocabulary = None;
                                        cx.notify();
                                    }
                                })));
                        }
                    }
                }
                setting(p, name, "", controls)
            }))
    }

    pub(super) fn general(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let panel = section(p).child(title(p, "登录时启动 Glosel"));
        if self.settings.portable() {
            return panel
                .child("便携版不管理登录启动项。移动时请同时保留 glosel.portable 和 GloselData。");
        }
        if let Some(enabled) = self.autostart {
            panel.child(setting(
                p,
                "自动启动",
                "仅修改当前用户的启动项，点击立即生效。",
                crate::ui::switch(p, "startup", "登录时启动 Glosel", enabled)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx))),
            ))
        } else {
            panel.child("无法读取启动项或存在同名冲突，已禁用此开关。")
        }
    }
}
