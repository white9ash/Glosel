//! 应用摘要和权限编辑。隐藏图标按文件名匹配，取词权限始终按完整路径匹配。
use super::*;
use crate::theme::Palette;
use glosel_core::config::is_vscode;
use glosel_core::config::{Adapter, draft::Application};

pub(super) fn summary<T>(rule: &Application<T>, path: &str) -> &'static str {
    if rule.deny {
        "禁止取词"
    } else if is_vscode(path) {
        "跟随 VS Code 开关"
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

pub(super) struct Picker {
    pub(super) filter: Entity<Field>,
    paths: Option<Vec<String>>,
    scroll: ScrollHandle,
}

pub(super) struct RuleEditor {
    index: Option<usize>,
    rule: Application<Entity<Field>>,
    scroll: ScrollHandle,
}

fn label(path: &str) -> &str {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    match name.to_ascii_lowercase().as_str() {
        "code.exe" => "Visual Studio Code",
        "msedge.exe" => "Microsoft Edge",
        "chrome.exe" => "Google Chrome",
        "notepad.exe" => "记事本",
        "wechat.exe" | "weixin.exe" => "微信",
        "keepass.exe" => "KeePass",
        "" => "新应用",
        _ => name,
    }
}

fn matches_app(path: &str, search: &str) -> bool {
    let term = search.trim().to_lowercase();
    path.to_lowercase().contains(&term) || label(path).to_lowercase().contains(&term)
}

impl Preferences {
    pub(super) fn close_app_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_none() {
            self.rule_editor = None;
        }
        self.message = None;
        w.focus(&self.recorder, cx);
        cx.notify();
    }

    fn start_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.message = None;
        let filter = Self::input(String::new(), "搜索应用、进程名或路径", cx);
        w.focus(&filter.read(cx).focus.clone(), cx);
        let id = filter.entity_id();
        self.picker = Some(Picker {
            filter,
            paths: None,
            scroll: ScrollHandle::new(),
        });
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async { glosel_platform::running_applications() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(picker) = &mut this.picker
                    && picker.filter.entity_id() == id
                {
                    if result.is_err() {
                        this.message = Some(Warning("无法读取应用列表，请浏览本地文件。".into()));
                    }
                    picker.paths = Some(result.unwrap_or_default());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn select_path(&mut self, path: &str, cx: &mut Context<Self>) {
        let name = path.rsplit('\\').next().unwrap_or_default();
        self.message = None;
        if !glosel_core::config::valid_executable(name) {
            self.message = Some(Error("请选择有效的 .exe 文件".into()));
        } else if let Some(edit) = &mut self.rule_editor {
            if edit.rule.copy == Adapter::Off {
                edit.rule.path = Self::input(path.to_owned(), "程序完整路径", cx);
                self.picker = None;
            }
        } else if self.draft.excluded.iter().any(|f| {
            f.read(cx)
                .value()
                .is_some_and(|v| v.to_lowercase() == name.to_lowercase())
        }) {
            self.message = Some(Warning("该文件名已在隐藏列表中".into()));
        } else {
            let field = Self::input(name.to_owned(), "程序.exe", cx);
            self.reveal = Some(field.entity_id());
            self.draft.excluded.push(field);
            self.picker = None;
        }
        cx.notify();
    }

    fn browse(&mut self, cx: &mut Context<Self>) {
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
                match result {
                    Ok(Ok(Some(paths))) => this.select_path(
                        paths.first().and_then(|p| p.to_str()).unwrap_or_default(),
                        cx,
                    ),
                    Ok(Ok(None)) => {}
                    _ => this.message = Some(Error("无法打开文件选择器".into())),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn icon(&self, path: &str, p: Palette) -> AnyElement {
        match self.app_icons.get(path) {
            Some(Some(image)) => img(image.clone())
                .size(px(25.))
                .flex_none()
                .into_any_element(),
            _ => ui::icons::APP
                .draw(p.accent)
                .size(px(23.))
                .into_any_element(),
        }
    }

    pub(super) fn pick_app(
        &self,
        picker: &Picker,
        p: Palette,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let term = picker.filter.read(cx).value().unwrap_or_default();
        let mut list = div().flex().flex_col().gap_1();
        let mut count = 0;
        for (i, path) in picker
            .paths
            .iter()
            .flatten()
            .enumerate()
            .filter(|(_, s)| matches_app(s, term))
        {
            count += 1;
            let selected = path.clone();
            let hint = path.clone();
            list = list.child(
                ui::action(p, ("running", i), "选择应用")
                    .py_2()
                    .gap_3()
                    .hover(move |b| b.bg(p.hover))
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |b| b.bg(p.highlight))
                    .aria_label(path.clone())
                    .child(self.icon(path, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(label(path).to_owned()),
                            )
                            .child(div().truncate().text_color(p.muted).child(path.clone())),
                    )
                    .child(chevron(false, p))
                    .tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, hint.clone().into())).into())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.select_path(&selected, cx);
                        if this.picker.is_none() {
                            w.focus(&this.recorder, cx);
                        }
                    })),
            );
        }
        let body = section(p)
            .child(if picker.paths.is_none() {
                "正在查找可见窗口…".to_owned()
            } else if count == 0 {
                "未找到匹配应用，可浏览本地文件。".into()
            } else {
                format!("正在运行 · {count} 个应用")
            })
            .child(list);
        let actions = row()
            .justify_between()
            .child(
                button(p, "browse", "浏览本地文件", false)
                    .on_click(cx.listener(|this, _, _, cx| this.browse(cx))),
            )
            .child(
                button(p, "close-picker", "取消", false)
                    .on_click(cx.listener(|this, _, w, cx| this.close_app_dialog(w, cx))),
            );
        self.dialog("选择应用", body, actions, &picker.scroll, w, cx)
    }

    fn open_rule(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.message = None;
        self.confirm_copy = false;
        let existing = index.and_then(|i| self.draft.apps.get(i));
        let path = Self::input(
            existing
                .and_then(|a| a.path.read(cx).value())
                .unwrap_or_default()
                .to_owned(),
            r"C:\Example\App.exe",
            cx,
        );
        w.focus(&self.recorder, cx);
        let rule = Application {
            path,
            deny: existing.is_none_or(|a| a.deny),
            copy: existing.map_or(Adapter::Off, |a| a.copy),
            upload: existing.is_some_and(|a| a.upload),
        };
        self.rule_editor = Some(RuleEditor {
            index,
            rule,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    fn accept_rule(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.rule_editor else {
            return;
        };
        let r = &edit.rule;
        let check = || -> Result<()> {
            let mut draft = Config::parse("version=1")?.draft();
            draft.copy = self.draft.copy;
            draft.apps = self.read_draft(cx)?.apps;
            if let Some(index) = edit.index {
                draft.apps.remove(index);
            }
            draft.apps.push(Application {
                path: r
                    .path
                    .read(cx)
                    .value()
                    .context("请完成输入法选字")?
                    .to_owned(),
                deny: r.deny,
                copy: r.copy,
                upload: r.upload,
            });
            draft
                .validate()
                .context("请选择有效且不重复的 .exe 完整路径，并核对复制方式")?;
            Ok(())
        };
        if let Err(error) = check() {
            self.message = Some(Error(error.to_string()));
            cx.notify();
            return;
        }
        if let Some(edit) = self.rule_editor.take() {
            self.reveal = Some(edit.rule.path.entity_id());
            if let Some(i) = edit.index {
                self.draft.apps[i] = edit.rule;
            } else {
                self.draft.apps.push(edit.rule);
            }
        }
        self.close_app_dialog(w, cx);
    }

    pub(super) fn edit_rule(
        &self,
        editor: &RuleEditor,
        p: Palette,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let rule = &editor.rule;
        let path = rule.path.read(cx).value().unwrap_or_default();
        let mut body = section(p).child(
            row().child(self.icon(path, p)).child(
                div()
                    .text_color(p.text)
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label(path).to_owned()),
            ),
        );
        if rule.copy == Adapter::Off {
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(rule.path.clone())
                    .child(
                        button(p, "pick", "选择应用", false)
                            .on_click(cx.listener(|this, _, w, cx| this.start_picker(w, cx))),
                    )
                    .child(
                        button(p, "browse", "浏览", false)
                            .on_click(cx.listener(|this, _, _, cx| this.browse(cx))),
                    ),
            );
        } else {
            body = body
                .child(div().child(path.to_owned()))
                .child("修改路径前请先关闭此应用的模拟复制。");
        }
        body = body.child(title(p, "取词策略"));
        let mut strategies = row();
        for (i, (name, desc)) in [
            ("禁止取词", "禁用图标和快捷键"),
            if is_vscode(path) {
                ("跟随开关", "仅使用 VS Code 原生扩展")
            } else {
                ("仅 UIA", "仅使用系统自动化取词")
            },
            ("UIA 优先", "失败时允许模拟复制"),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 2 && (!self.draft.copy || is_vscode(path)) {
                continue;
            }
            let selected = if rule.deny {
                i == 0
            } else if rule.copy == Adapter::Off {
                i == 1
            } else {
                i == 2
            };
            strategies = strategies.child(
                button(p, ("strategy", i), name, selected)
                    .tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, desc.into())).into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(edit) = &mut this.rule_editor {
                            let r = &mut edit.rule;
                            if selected {
                                return;
                            }
                            r.deny = i == 0;
                            r.upload = false;
                            let path = r.path.read(cx).value().unwrap_or_default();
                            r.copy = if i != 2 {
                                Adapter::Off
                            } else if Adapter::EdgePdf.supports(path) {
                                Adapter::EdgePdf
                            } else {
                                Adapter::Edit
                            };
                            this.message = None;
                            cx.notify();
                        }
                    })),
            );
        }
        body = body
            .child(strategies)
            .child(div().text_sm().child(if rule.deny {
                "此应用中的划词图标和翻译快捷键都将停用。"
            } else if is_vscode(path) {
                "请在应用兼容性中开启 VS Code，模拟复制不适用于此程序。"
            } else if rule.copy != Adapter::Off {
                "UIA 失败后，仅在手动快捷键取词时尝试复制，可能暂时改动剪贴板。"
            } else if self.draft.copy {
                "仅使用 UI 自动化取词，失败时不尝试复制。"
            } else {
                "仅使用 UI 自动化取词。启用「允许按规则模拟复制」后可选 UIA 优先。"
            }));
        if rule.copy != Adapter::Off {
            let mut adapters = row().child("复制方式");
            for (n, (adapter, name)) in
                [(Adapter::Edit, "原生 Edit"), (Adapter::EdgePdf, "Edge PDF")]
                    .into_iter()
                    .enumerate()
            {
                if adapter.supports(path) {
                    adapters = adapters.child(
                        button(p, ("adapter", n), name, rule.copy == adapter).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(e) = &mut this.rule_editor
                                    && e.rule.copy != adapter
                                {
                                    e.rule.copy = adapter;
                                    e.rule.upload = false;
                                    cx.notify();
                                }
                            }),
                        ),
                    );
                }
            }
            body = body.child(adapters).child(
                setting_row(
                    p,
                    "允许复制结果联网",
                    "允许将复制取得的原文发送给已配置的在线服务。",
                    ui::switch(p, "upload", "允许复制结果联网", rule.upload).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(e) = &mut this.rule_editor {
                                e.rule.upload = !e.rule.upload;
                                cx.notify();
                            }
                        },
                    )),
                )
                .px_0(),
            );
        }
        let actions = row()
            .justify_between()
            .child(row().when_some(editor.index, |b, i| {
                b.child(
                    button(p, "remove-rule", "移除规则", false)
                        .text_color(p.danger)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.draft.apps.remove(i);
                            this.close_app_dialog(w, cx);
                        })),
                )
            }))
            .child(
                row()
                    .child(
                        button(p, "cancel-rule", "取消", false)
                            .on_click(cx.listener(|this, _, w, cx| this.close_app_dialog(w, cx))),
                    )
                    .child(
                        primary(p, "accept-rule", "确定")
                            .on_click(cx.listener(|this, _, w, cx| this.accept_rule(w, cx))),
                    ),
            );
        self.dialog(
            if editor.index.is_some() {
                "编辑应用规则"
            } else {
                "添加应用规则"
            },
            body,
            actions,
            &editor.scroll,
            w,
            cx,
        )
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
                                .on_click(cx.listener(|this, _, w, cx| this.start_picker(w, cx))),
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
        let label = label(path);
        let icon = self.icon(path, p);
        let id = app.path.entity_id();
        let hint = path.to_owned();
        item(p).flex_col().items_stretch().child(
            ui::action(p, ("rule", i), "编辑应用规则")
                .anchor_scroll(self.anchor_for(id))
                .p_0()
                .gap_3()
                .min_h(px(26.))
                .text_sm()
                .focusable()
                .tab_stop(true)
                .aria_label(format!("{label}，{}", summary(app, path)))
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
                        .child(summary(app, path)),
                )
                .child(chevron(false, p))
                .tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, hint.clone().into())).into())
                .on_click(cx.listener(move |this, _, w, cx| this.open_rule(Some(i), w, cx))),
        )
    }

    // 只在选择器存在时保留运行程序的图标缓存。
    pub(super) fn load_icons(&mut self, cx: &mut Context<Self>) {
        let paths = self
            .draft
            .apps
            .iter()
            .filter_map(|app| app.path.read(cx).value())
            .chain(
                self.picker
                    .iter()
                    .flat_map(|picker| picker.paths.iter().flatten().map(String::as_str)),
            )
            .chain(
                self.rule_editor
                    .iter()
                    .filter_map(|e| e.rule.path.read(cx).value()),
            )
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

    fn vscode_action(&mut self, install: bool, cx: &mut Context<Self>) {
        if self.busy || !self.draft.vscode {
            return;
        }
        self.busy = true;
        self.vscode_status = Some(if install {
            "正在安装…"
        } else {
            "正在检查…"
        });
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_spawn(async move {
                    use glosel_platform::vscode;
                    if install
                        && vscode::install(include_bytes!(concat!(
                            env!("OUT_DIR"),
                            "/glosel-selection.vsix"
                        )))
                        .is_err()
                    {
                        return "未能安装。请在 VS Code 中从 VSIX 安装。";
                    }
                    if vscode::connected() {
                        "已连接到 VS Code 扩展"
                    } else if install {
                        "已安装。请重新打开 VS Code 后检查连接。"
                    } else {
                        "未连接。请安装扩展并打开 VS Code。"
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.vscode_status = Some(status);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn selection(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        self.load_icons(cx);
        if self.draft.vscode && self.vscode_status.is_none() {
            self.vscode_action(false, cx);
        }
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
            .child(title(p, "应用兼容性"))
            .child(
                card(p)
                    .child(setting_row(
                        p,
                        "Visual Studio Code",
                        "仅支持代码编辑区。通过原生扩展取词，不使用剪贴板。保存后生效。",
                        ui::switch(p, "vscode", "VS Code 取词", d.vscode).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    this.draft.vscode = !this.draft.vscode;
                                    this.vscode_status = None;
                                })
                            },
                        )),
                    ))
                    .when(d.vscode, |panel| {
                        panel.child(setting_row(
                            p,
                            "Glosel 划词支持",
                            self.vscode_status.unwrap_or("请安装扩展并打开 VS Code。"),
                            row()
                                .gap_2()
                                .child(button(p, "vscode-status", "检查连接", false).on_click(
                                    cx.listener(|this, _, _, cx| this.vscode_action(false, cx)),
                                ))
                                .child(
                                    button(p, "vscode-install", "安装或更新扩展", false).on_click(
                                        cx.listener(|this, _, _, cx| this.vscode_action(true, cx)),
                                    ),
                                ),
                        ))
                    }),
            )
            .child(
                row()
                    .mt_3()
                    .justify_between()
                    .child(title(p, "应用取词规则"))
                    .child(add_button(p, "add-rule", "添加规则").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.open_rule(None, window, cx);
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
    fn search_and_adapter_choices_follow_the_executable() {
        let code = r"C:\Sample\Code.exe";
        assert!(super::matches_app(code, "studio"));
        assert!(super::matches_app(code, "CODE.EXE"));
        assert!(!super::matches_app(code, "msedge"));
        assert!(!Adapter::EdgePdf.supports(code));
    }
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
        assert_eq!(summary(&rules[0], ""), "允许复制 · 允许复制外发");
        revoke(&mut rules);
        assert!(rules.iter().all(|r| r.copy == Adapter::Off && !r.upload));
        assert_eq!(summary(&rules[0], ""), "仅 UIA 取词");
        assert_eq!(summary(&rules[1], ""), "禁止取词");
    }
}
