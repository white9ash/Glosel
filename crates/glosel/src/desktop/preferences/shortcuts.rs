//! 按键录制只监听设置窗口内专门取得焦点的控件，不监听其他程序的输入。
use super::{Preferences, button, row, section, subtitle, title};
use glosel_core::config::{Hotkeys, Shortcut};
use gpui::{prelude::*, *};

#[derive(Clone, Copy)]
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
                        self.message = Some("快捷键重复，已保留原组合".into());
                    } else {
                        self.draft.hotkeys = keys;
                    }
                }
                _ => {
                    self.message = Some(
                        "请使用 Ctrl 或 Alt，可加 Shift，再按字母或数字。已保留原组合。".into(),
                    )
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
                this.message = Some(
                    if result.is_ok() {
                        this.autostart = Some(!previous);
                        "已更新当前用户登录启动项，无需另存设置。"
                    } else {
                        "无法修改启动项，请检查权限和同名注册项。"
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn shortcuts(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let panel=section(p).child(title(p, "全局快捷键")).child(describe(self.draft.hotkeys))
            .child("使用 Ctrl 或 Alt，可加 Shift，再按字母或数字。Esc 取消。若其他程序已拦截组合，请换一组。保存后重启生效。");
        let panel =
            if let Some(binding) = self.recording {
                panel.child(
                    row()
                        .child(match binding {
                            Binding::Translate => "正在录制翻译键…",
                            Binding::Book => "正在录制生词本键…",
                        })
                        .child(button(p, "cancel-record", "取消录制", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.recording = None;
                                cx.notify();
                            }),
                        )),
                )
            } else {
                panel.child(
                    row()
                        .children(
                            [
                                ("translate-key", "录制翻译", Binding::Translate),
                                ("book-key", "录制生词本", Binding::Book),
                            ]
                            .into_iter()
                            .map(|(id, label, binding)| {
                                button(p, id, label, false).on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if !this.busy {
                                            this.recording = Some(binding);
                                            this.message = None;
                                            window.focus(&this.recorder, cx);
                                            cx.notify();
                                        }
                                    },
                                ))
                            }),
                        )
                        .child(
                            button(p, "unbind", "清除生词本绑定", false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if !this.busy {
                                        this.draft.hotkeys.vocabulary = None;
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                )
            };
        let panel = panel.child(subtitle(p, "登录时启动 Glosel"));
        if self.settings.portable() {
            return panel
                .child("便携版不管理登录启动项。移动时请同时保留 glosel.portable 和 GloselData。");
        }
        let panel = panel.child("仅修改当前用户的启动项，点击立即生效。");
        if let Some(enabled) = self.autostart {
            panel.child(
                row().child(
                    button(
                        p,
                        "startup",
                        if enabled {
                            "已开启 · 点击关闭"
                        } else {
                            "已关闭 · 点击开启"
                        },
                        enabled,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx))),
                ),
            )
        } else {
            panel.child("无法读取启动项或存在同名冲突，已禁用此开关。")
        }
    }
}
