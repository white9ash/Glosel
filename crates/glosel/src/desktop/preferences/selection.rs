//! 应用摘要和权限编辑。隐藏图标按文件名匹配，取词权限始终按完整路径匹配。
use super::*;
use crate::theme::Palette;
use glosel_core::config::{Adapter, draft::Application};

pub(super) fn summary<T>(rule: &Application<T>) -> &'static str {
    if rule.deny {
        "禁止取词"
    } else if rule.copy == Adapter::Off {
        "仅 UIA 取词"
    } else if rule.upload {
        "允许复制 · 允许复制外发"
    } else {
        "允许复制 · 复制内容仅本地查询"
    }
}

fn revoke<T>(rules: &mut [Application<T>]) {
    for rule in rules {
        rule.copy = Adapter::Off;
        rule.upload = false;
    }
}

impl Preferences {
    fn browse(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择应用程序 (.exe)".into()),
        });
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let result = dialog.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = None;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or_default();
                            if !glosel_core::config::valid_executable(name)
                                || path.to_str().is_none()
                            {
                                this.message = Some(Error("请选择有效的 .exe 文件".into()));
                            } else if let Some(i) = index {
                                if let Some(app) = this.draft.apps.get_mut(i)
                                    && app.copy == Adapter::Off
                                {
                                    this.expanded.remove(&app.path.entity_id());
                                    app.path =
                                        Self::input(path.display().to_string(), "程序完整路径", cx);
                                    this.expanded.insert(app.path.entity_id());
                                }
                            } else if this.draft.excluded.iter().any(|e| {
                                e.read(cx)
                                    .value()
                                    .is_some_and(|v| v.eq_ignore_ascii_case(name))
                            }) {
                                this.message = Some(Warning("此应用已在列表中".into()));
                            } else {
                                this.draft.excluded.push(Self::input(
                                    name.to_owned(),
                                    "程序.exe",
                                    cx,
                                ));
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => this.message = Some(Error("无法打开文件选择器".into())),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn exclusions(&self, p: Palette, cx: &Context<Self>) -> Div {
        let open = self.exclusions;
        let count = self.draft.excluded.len();
        item(p)
            .flex_col()
            .items_stretch()
            .child(
                ui::action(p, "exclusions", "隐藏图标的应用")
                    .p_0()
                    .gap_3()
                    .min_h(px(28.))
                    .text_sm()
                    .focusable()
                    .tab_stop(true)
                    .aria_toggled(open.into())
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.highlight))
                    .child(ui::icons::HIDDEN.draw(p.text))
                    .child("隐藏图标的应用")
                    .child(div().flex_1())
                    .child(div().text_color(p.muted).child(format!("{count} 个应用")))
                    .child(chevron(open, p))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.edit(cx, |this, _| this.exclusions = !this.exclusions)
                    })),
            )
            .when(open, |b| {
                b.child(
                    div()
                        .text_color(p.muted)
                        .child("按程序文件名匹配。隐藏图标后仍可使用翻译快捷键。"),
                )
                .children(self.draft.excluded.iter().enumerate().map(|(i, field)| {
                    div()
                        .id(("exclude-row", i))
                        .anchor_scroll(self.anchor_for(field.entity_id()))
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(field.clone())
                        .child(
                            button(p, ("exclude", i), "移除", false).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.edit(cx, |this, _| {
                                        this.draft.excluded.remove(i);
                                    })
                                },
                            )),
                        )
                }))
                .child(
                    row()
                        .child(
                            button(p, "select-app", "选择应用", false)
                                .on_click(cx.listener(|this, _, _, cx| this.browse(None, cx))),
                        )
                        .child(button(p, "manual", "手动输入", false).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.edit(cx, |this, cx| {
                                    let field = Self::input(String::new(), "程序.exe", cx);
                                    let focus = field.read(cx).focus.clone();
                                    this.reveal = Some(field.entity_id());
                                    this.draft.excluded.push(field);
                                    window.focus(&focus, cx);
                                })
                            },
                        ))),
                )
            })
    }

    fn rule(
        &self,
        i: usize,
        app: &Application<Entity<Field>>,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let path = app.path.read(cx).value().unwrap_or_default();
        let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
        let label = match name.to_ascii_lowercase().as_str() {
            "code.exe" => "Visual Studio Code",
            "keepass.exe" => "KeePass",
            "msedge.exe" => "Microsoft Edge",
            "" => "新应用",
            _ => name,
        };
        let icon = match self.app_icons.get(path) {
            Some(Some(image)) => img(image.clone())
                .size(px(24.))
                .flex_none()
                .into_any_element(),
            _ => ui::icons::APP
                .draw(p.accent)
                .size(px(22.))
                .into_any_element(),
        };
        let id = app.path.entity_id();
        let open = self.expanded.contains(&id);
        let hint = path.to_owned();
        item(p)
            .flex_col()
            .items_stretch()
            .child(
                ui::action(p, ("rule", i), "编辑应用规则")
                    .anchor_scroll(self.anchor_for(id))
                    .p_0()
                    .gap_3()
                    .min_h(px(26.))
                    .text_sm()
                    .focusable()
                    .tab_stop(true)
                    .aria_toggled(open.into())
                    .aria_label(format!("{label}，{}", summary(app)))
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.highlight))
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(label.to_owned()),
                    )
                    .when(app.deny, |b| {
                        b.child(ui::icons::LOCK.draw(p.muted).size(px(15.)))
                    })
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(rems(0.8125))
                            .child(summary(app)),
                    )
                    .child(chevron(open, p))
                    .tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, hint.clone().into())).into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |this, _| {
                            if !this.expanded.remove(&id) {
                                this.expanded.insert(id);
                            }
                        })
                    })),
            )
            .when(open, |b| {
                b.when(app.copy == Adapter::Off, |b| {
                    b.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("完整路径")
                            .child(app.path.clone())
                            .child(button(p, ("browse", i), "浏览", false).on_click(
                                cx.listener(move |this, _, _, cx| this.browse(Some(i), cx)),
                            )),
                    )
                })
                .when(app.copy != Adapter::Off, |b| {
                    b.child(div().truncate().child(path.to_owned()))
                        .child("修改路径前请先关闭此应用的复制权限。")
                })
                .child(setting_row(
                    p,
                    "禁止取词",
                    "同时禁用自动图标和快捷键。",
                    ui::switch(p, ("deny", i), "禁止取词", app.deny).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                let rule = &mut this.draft.apps[i];
                                rule.deny = !rule.deny;
                                revoke(std::slice::from_mut(rule));
                            })
                        },
                    )),
                ))
                .when(!app.deny && self.draft.copy, |b| {
                    b.child(
                        row().child("模拟复制").children(
                            [
                                (Adapter::Off, "关闭"),
                                (Adapter::Vscode, "VS Code"),
                                (Adapter::EdgePdf, "Edge PDF"),
                                (Adapter::Edit, "原生 Edit"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(n, (adapter, label))| {
                                button(p, ("adapter", 4 * i + n), label, app.copy == adapter)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.edit(cx, |this, _| {
                                            let rule = &mut this.draft.apps[i];
                                            if rule.copy != adapter {
                                                rule.copy = adapter;
                                                rule.upload = false;
                                            }
                                        })
                                    }))
                            }),
                        ),
                    )
                })
                .when(app.copy != Adapter::Off, |b| {
                    b.child(setting_row(
                        p,
                        "允许复制外发",
                        "将复制取得的原文发送给已配置的在线服务。切换复制方式后需重新授权。",
                        ui::switch(p, ("upload", i), "允许复制外发", app.upload).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    let rule = &mut this.draft.apps[i];
                                    rule.upload = !rule.upload;
                                })
                            }),
                        ),
                    ))
                })
                .child(
                    row().justify_end().child(
                        button(p, ("remove-rule", i), "移除规则", false)
                            .text_color(p.danger)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    this.expanded.remove(&id);
                                    this.draft.apps.remove(i);
                                })
                            })),
                    ),
                )
            })
    }

    // 同一窗口每个路径最多查询一次，包括失败的路径。仅保留当前规则中的图标。
    fn load_icons(&mut self, cx: &mut Context<Self>) {
        let paths = self
            .draft
            .apps
            .iter()
            .filter_map(|app| app.path.read(cx).value())
            .filter(|v| v.to_ascii_lowercase().ends_with(".exe"))
            .map(str::to_owned)
            .collect::<HashSet<_>>();
        self.app_icons.retain(|path, _| paths.contains(path));
        let pending = paths
            .into_iter()
            .filter(|path| !self.app_icons.contains_key(path))
            .collect::<Vec<_>>();
        if pending.is_empty() {
            return;
        }
        self.app_icons
            .extend(pending.iter().map(|path| (path.clone(), None)));
        cx.spawn(async move |this, cx| {
            let icons = cx
                .background_spawn(async move {
                    pending
                        .into_iter()
                        .filter_map(|path| {
                            let pixels = glosel_platform::application_icon(&path)?;
                            let frame =
                                image::Frame::new(image::RgbaImage::from_raw(32, 32, pixels)?);
                            Some((path, Arc::new(RenderImage::new([frame]))))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for (path, icon) in icons {
                    if let Some(entry) = this.app_icons.get_mut(&path) {
                        *entry = Some(icon);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn selection(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        self.load_icons(cx);
        let d = &self.draft;
        let grants = d.apps.iter().filter(|a| a.copy != Adapter::Off).count();
        section(p)
            .child(title(p, "划词图标"))
            .child(
                card(p)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .pl_4()
                            .child(ui::icons::POINTER.draw(p.text))
                            .child(
                                setting_row(
                                    p,
                                    "选中文字后显示图标",
                                    "关闭后仍可使用翻译快捷键",
                                    ui::switch(p, "icon", "选中文字后显示图标", d.icon).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.edit(cx, |this, _| {
                                                this.draft.icon = !this.draft.icon
                                            })
                                        }),
                                    ),
                                )
                                .flex_1()
                                .pl_3(),
                            ),
                    )
                    .child(self.exclusions(p, cx)),
            )
            .child(
                row()
                    .mt_3()
                    .justify_between()
                    .child(title(p, "应用取词规则"))
                    .child(add_button(p, "add-rule", "添加规则").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.edit(cx, |this, cx| {
                                let path = Self::input(String::new(), r"C:\Example\App.exe", cx);
                                let focus = path.read(cx).focus.clone();
                                this.expanded.insert(path.entity_id());
                                this.reveal = Some(path.entity_id());
                                this.draft.apps.push(Application {
                                    path,
                                    deny: true,
                                    copy: Adapter::Off,
                                    upload: false,
                                });

                                window.focus(&focus, cx);
                            })
                        },
                    ))),
            )
            .child(
                card(p)
                    .child(setting_row(
                        p,
                        "允许按规则模拟复制",
                        "仅对指定应用生效，可能暂时改动剪贴板",
                        ui::switch(p, "copy-enabled", "允许按规则模拟复制", d.copy).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    if this.draft.copy && grants > 0 {
                                        this.confirm_copy = !this.confirm_copy;
                                    } else {
                                        this.draft.copy = !this.draft.copy;
                                        this.confirm_copy = false;
                                    }
                                })
                            }),
                        ),
                    ))
                    .when(self.confirm_copy, |b| {
                        b.child(
                            item(p)
                                .flex_wrap()
                                .text_color(p.warn)
                                .child(format!("关闭将清除 {grants} 个应用的复制和外发授权。"))
                                .child(button(p, "cancel-clear", "取消", false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.edit(cx, |this, _| this.confirm_copy = false)
                                    }),
                                ))
                                .child(
                                    button(p, "clear", "关闭并清除", false)
                                        .text_color(p.danger)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.edit(cx, |this, _| {
                                                this.confirm_copy = false;
                                                this.draft.copy = false;
                                                revoke(&mut this.draft.apps);
                                            })
                                        })),
                                ),
                        )
                    })
                    .when(d.apps.is_empty(), |b| {
                        b.child(
                            item(p)
                                .text_color(p.muted)
                                .child("默认使用 UIA 取词。新增规则默认禁止取词，移除后恢复默认。"),
                        )
                    })
                    .children(
                        d.apps
                            .iter()
                            .enumerate()
                            .map(|(i, app)| self.rule(i, app, p, cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Adapter, Application, revoke, summary};
    #[test]
    fn revocation_clears_upload_without_changing_deny() {
        let mut rules = [
            Application {
                path: (),
                deny: false,
                copy: Adapter::Edit,
                upload: true,
            },
            Application {
                path: (),
                deny: true,
                copy: Adapter::Off,
                upload: false,
            },
        ];
        assert_eq!(summary(&rules[0]), "允许复制 · 允许复制外发");
        revoke(&mut rules);
        assert!(rules.iter().all(|r| r.copy == Adapter::Off && !r.upload));
        assert_eq!(summary(&rules[0]), "仅 UIA 取词");
        assert_eq!(summary(&rules[1]), "禁止取词");
    }
}
