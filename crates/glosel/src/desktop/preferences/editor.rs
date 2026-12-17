//! 服务弹窗持有独立输入框。确认后才合入设置草稿，最终保存前不写系统凭据。
use super::*;
use crate::theme::Palette;
use form::line;
use glosel_core::config::{ConfigError, draft::Engine};
use translation::{disable, display, reorder};
use zeroize::Zeroizing;

pub(super) struct Editor {
    adding_builtin: bool,
    original: Option<String>,
    ai: Option<Engine<Entity<Field>>>,
    secret: Entity<Field>,
    scroll: ScrollHandle,
    advanced: bool,
    clear: bool,
    deleting: bool,
}

struct Candidate {
    config: Config,
    id: String,
    change: Option<KeyChange>,
}

impl Editor {
    fn candidate(&self, view: &Preferences, cx: &App) -> Result<Candidate> {
        // 新服务和已停用的服务都能单独校验、测试，不能借用其他服务的授权。
        let mut isolated = Config::parse("version=1")?.draft();
        let read = |field: &Entity<Field>| {
            field
                .read(cx)
                .value()
                .map(str::to_owned)
                .context("请先完成输入法选字")
        };
        let id = if let Some(ai) = &self.ai {
            let id = read(&ai.id)?;
            let mut engines = view.read_draft(cx)?.engines;
            let base_url = read(&ai.base_url)?;
            if self.clear {
                anyhow::ensure!(
                    self.original.as_ref() == Some(&id)
                        && engines.iter().any(|e| e.id == id && e.base_url == base_url),
                    "清除密钥时请保留原服务 ID 和地址，或先取消清除"
                );
            }
            engines.retain(|e| Some(&e.id) != self.original.as_ref());
            engines.push(Engine {
                id: id.clone(),
                base_url,
                model: read(&ai.model)?,
                prompt: read(&ai.prompt)?,
                stream: ai.stream,
            });
            isolated.engines = engines;
            id
        } else {
            self.original.clone().context("请重新选择服务")?
        };
        isolated.order.push(id.clone());
        let config = isolated.validate().map_err(|e| match e {
            ConfigError::OpenAi(_, reason) => anyhow::anyhow!(
                "{}",
                reason
                    .replace("system_prompt", "系统提示词")
                    .replace("base_url", "API 根地址")
                    .replace("model", "模型名")
                    .replace("id", "服务 ID")
            ),
            _ => anyhow::anyhow!(e),
        })?;
        let target = config
            .services()
            .next()
            .and_then(CredentialTarget::for_service);
        let value = self.secret.read(cx).value().context("请先完成输入法选字")?;
        let change = if let Some(target) = target {
            if self.clear {
                Some(KeyChange {
                    target,
                    value: None,
                })
            } else if value.is_empty() {
                view.keys
                    .get(&id)
                    .filter(|c| c.target == target && c.value.is_some())
                    .cloned()
            } else {
                anyhow::ensure!(
                    CredentialTarget::valid_key(value),
                    "API Key 只能包含可打印的英文字符，不能含空白，最多 1280 个字符"
                );
                Some(KeyChange {
                    target,
                    value: Some(Zeroizing::new(value.to_owned())),
                })
            }
        } else {
            None
        };
        Ok(Candidate { config, id, change })
    }
}

impl Preferences {
    fn secret_input(cx: &mut Context<Self>) -> Entity<Field> {
        let secret = Field::password(cx);
        cx.observe(&secret, |this, _, cx| {
            if !this.busy {
                this.message = None;
                cx.notify();
            }
        })
        .detach();
        secret
    }

    pub(super) fn open_editor(
        &mut self,
        field: Option<&Entity<Field>>,
        duplicate: bool,
        preset: Option<presets::Preset>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.choosing_provider = false;
        self.menu = None;
        self.message = None;
        let original = field.and_then(|f| f.read(cx).value()).map(str::to_owned);
        let existing = field.and_then(|f| self.draft.engines.iter().find(|ai| ai.id == *f));
        let ai = if field.is_none() || existing.is_some() {
            let mut model = preset
                .map(|p| {
                    p.engine(|id| {
                        self.draft
                            .engines
                            .iter()
                            .any(|ai| ai.id.read(cx).value() == Some(id))
                    })
                })
                .unwrap_or_default();
            if let Some(service) = existing {
                let copy = |f: &Entity<Field>| f.read(cx).value().unwrap_or_default().to_owned();
                if !duplicate {
                    model.id = copy(&service.id);
                }
                model.base_url = copy(&service.base_url);
                model.model = copy(&service.model);
                model.prompt = copy(&service.prompt);
                model.stream = service.stream;
            }
            Some(Engine {
                id: Self::input(model.id, "小写英文 ID，如 deepseek", cx),
                base_url: Self::input(model.base_url, "https://example.com/v1", cx),
                model: Self::input(model.model, "模型名", cx),
                prompt: Self::input(model.prompt, "系统提示词", cx),
                stream: model.stream,
            })
        } else {
            None
        };
        let secret = Self::secret_input(cx);
        let focus = if let Some(engine) = &ai {
            // 光标移动也会触发通知。仅地址内容真正变化时丢弃已经输入的密钥。
            for input in [&engine.id, &engine.base_url] {
                let mut previous = input.read(cx).value().map(str::to_owned);
                cx.observe(input, move |this, field, cx| {
                    let current = field.read(cx).value().map(str::to_owned);
                    if current == previous {
                        return;
                    }
                    previous = current;
                    if let Some(editor) = &mut this.editor
                        && editor
                            .ai
                            .as_ref()
                            .is_some_and(|a| a.id == field || a.base_url == field)
                        && editor.secret.read(cx).value() != Some("")
                    {
                        editor.secret = Self::secret_input(cx);
                        this.message =
                            Some(Warning("服务 ID 或地址已更改，请重新输入密钥。".into()));
                        cx.notify();
                    }
                })
                .detach();
            }
            engine.id.read(cx).focus.clone()
        } else if original.as_deref() == Some("google-web") {
            self.recorder.clone()
        } else {
            secret.read(cx).focus.clone()
        };
        let original = if duplicate { None } else { original };
        let clear = original
            .as_ref()
            .and_then(|id| self.keys.get(id))
            .is_some_and(|c| c.value.is_none());
        let adding_builtin =
            preset.is_some() && field.is_some_and(|f| !self.draft.order.contains(f));
        self.editor = Some(Editor {
            adding_builtin,
            original,
            ai,
            secret,
            scroll: ScrollHandle::new(),
            advanced: false,
            clear,
            deleting: false,
        });
        self.message = match preset.map(|p| p.id) {
            Some("ollama") => Some(Info(
                "请填写本机已安装的模型名。若本机服务忽略密钥，可填非敏感占位值 ollama。".into(),
            )),
            Some("qwen") => Some(Info("默认使用北京地域，请按账号所在地域核对地址。".into())),
            _ => None,
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn cancel_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.editor = None;
        self.choosing_provider = false;
        self.menu = None;
        self.message = None;
        window.focus(&self.recorder, cx);
        cx.notify();
    }

    fn finish_editor(&mut self, test: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let original = editor.original.clone();
        let index = self
            .draft
            .engines
            .iter()
            .position(|e| e.id.read(cx).value() == original.as_deref());
        if editor.deleting {
            if let Some(i) = index {
                let removed = self.draft.engines.remove(i);
                disable(&mut self.draft, &removed.id);
                if let Some(id) = original {
                    self.keys.remove(&id);
                    self.statuses.remove(&id);
                }
            }
            self.cancel_editor(window, cx);
            return;
        }
        let Candidate { config, id, change } = match editor.candidate(self, cx) {
            Ok(data) => data,
            Err(err) => {
                self.message = Some(Error(err.to_string()));
                cx.notify();
                return;
            }
        };
        if test {
            self.test_service(Arc::new(config), id, change, cx);
            return;
        }
        let Some(editor) = self.editor.take() else {
            return;
        };
        if let Some(old) = original {
            self.keys.remove(&old);
            self.statuses.remove(&old);
        }
        let field = if let Some(engine) = editor.ai {
            let next = engine.id.clone();
            if let Some(i) = index {
                let old = std::mem::replace(&mut self.draft.engines[i], engine);
                for field in &mut self.draft.order {
                    if *field == old.id {
                        *field = next.clone();
                    }
                }
            } else {
                self.draft.engines.push(engine);
                self.draft.order.push(next.clone());
            }
            next
        } else {
            self.builtin[usize::from(id == "google-cloud")].clone()
        };
        if editor.adding_builtin && !self.draft.order.contains(&field) {
            self.draft.order.push(field.clone());
        }
        if let Some(change) = change {
            if change.value.is_none() {
                disable(&mut self.draft, &field);
            }
            self.keys.insert(id, change);
        }
        self.reveal = Some(field.entity_id());
        self.cancel_editor(window, cx);
    }

    pub(super) fn service_menu(
        &self,
        field: Entity<Field>,
        position: Point<Pixels>,
        p: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let rank = self.draft.order.iter().position(|v| v == &field);
        let custom = !self.builtin.contains(&field);
        let id = field.read(cx).value().unwrap_or_default().to_owned();
        let mut entries = vec![("edit", "编辑服务")];
        if self
            .keys
            .get(&id)
            .is_none_or(|change| change.value.is_some())
        {
            entries.push(("test", "测试连接…"));
        }
        if id != "google-web" && !self.keys.contains_key(&id) {
            entries.push(("key", "检查密钥"));
        }
        if rank.is_some_and(|i| i > 0) {
            entries.extend([("first", "设为首选"), ("up", "上移")]);
        }
        if custom {
            entries.extend([("copy", "复制配置"), ("delete", "删除服务…")]);
        }
        let panel =
            card(p)
                .shadow_md()
                .p_1()
                .w(rems(10.))
                .occlude()
                .children(entries.into_iter().map(|(action, label)| {
                    let field = field.clone();
                    let id = id.clone();
                    ui::action(p, action, label)
                        .min_h(px(33.))
                        .focusable()
                        .tab_stop(true)
                        .text_sm()
                        .hover(move |s| s.bg(p.hover))
                        .focus_visible(move |s| s.bg(p.highlight))
                        .when(action == "delete", |b| b.text_color(p.danger))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.menu = None;
                            if this.busy {
                                return;
                            }
                            match action {
                                "key" => this.check_key(id.clone(), cx),
                                "up" | "first" => {
                                    let dest = if action == "first" {
                                        0
                                    } else {
                                        rank.unwrap_or_default().saturating_sub(1)
                                    };
                                    reorder(&mut this.draft.order, &field, dest);
                                    this.reveal = Some(field.entity_id());
                                }
                                _ => {
                                    this.open_editor(
                                        Some(&field),
                                        action == "copy",
                                        None,
                                        window,
                                        cx,
                                    );
                                    if let Some(e) = &mut this.editor {
                                        e.deleting = action == "delete";
                                        if e.deleting {
                                            window.focus(&this.recorder, cx);
                                        }
                                    }
                                    if action == "test" {
                                        this.message = Some(Info(
                                            "核对服务地址后点「测试连接」，将发送一次公开样例。"
                                                .into(),
                                        ));
                                    }
                                }
                            }
                            cx.notify();
                        }))
                }));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }),
            )
            .child(
                anchored()
                    .position(position)
                    .anchor(Anchor::TopRight)
                    .snap_to_window()
                    .child(
                        panel.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    ),
            )
    }

    pub(super) fn editor_dialog(
        &self,
        e: &Editor,
        p: Palette,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let adding = e.original.is_none() || e.adding_builtin;
        let original = e.original.as_deref().unwrap_or_default();
        let heading = if e.deleting {
            "删除服务？"
        } else if adding {
            "添加翻译服务"
        } else {
            "编辑翻译服务"
        };
        let label = if e.deleting {
            "删除服务"
        } else if adding {
            "添加"
        } else {
            "确定"
        };
        let mut body = section(p).text_color(p.text);
        if e.deleting {
            body = body.child(format!(
                "将从草稿移除 {} 及其启用顺序。已保存的 Windows 凭据会保留。",
                display(original)
            ));
        } else if self.busy {
            body = body.child("正在等待连接测试结果…");
        } else {
            if let Some(ai) = &e.ai {
                body = body
                    .child(
                        setting_row(p, "服务类型", "", div().child("OpenAI 兼容服务"))
                            .px_0()
                            .py_0(),
                    )
                    .child(line("服务 ID", &ai.id))
                    .child(line("API 根地址", &ai.base_url))
                    .child(line("模型名", &ai.model));
            } else {
                body = body.child(title(p, display_builtin(original))).child(
                    if original == "google-web" {
                        "网页翻译无需密钥，请求网址包含原文。"
                    } else {
                        "Cloud Translation Basic v2 · 使用个人密钥"
                    },
                );
            }
            if original != "google-web" {
                let pending = self
                    .keys
                    .get(original)
                    .is_some_and(|key| key.value.is_some());
                if !e.clear {
                    body = body.child(line("API Key", &e.secret)).child(
                        div()
                            .text_color(p.muted)
                            .text_size(rems(0.84))
                            .child(if pending {
                                "已有待写入的密钥。更改服务 ID 或地址后请重新输入。"
                            } else {
                                "只在确认保存后写入 Windows 凭据管理器。已有密钥不会回显。"
                            }),
                    );
                }
                if !adding {
                    body = body.child(
                        row()
                            .child(
                                button(
                                    p,
                                    "clear-key",
                                    if e.clear {
                                        "取消清除"
                                    } else {
                                        "清除密钥"
                                    },
                                    false,
                                )
                                .text_color(if e.clear { p.accent } else { p.danger })
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(e) = &mut this.editor {
                                            e.clear = !e.clear;
                                        }
                                        this.message = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(e.clear, |b| {
                                b.child(
                                    div()
                                        .text_color(p.warn)
                                        .child("确认保存后将清除该服务的系统密钥，并停用服务。"),
                                )
                            }),
                    );
                }
            }
            if let Some(ai) = &e.ai {
                body = body
                    .child(
                        row().child(
                            button(
                                p,
                                "advanced",
                                if e.advanced {
                                    "收起高级选项"
                                } else {
                                    "高级选项"
                                },
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(e) = &mut this.editor {
                                    e.advanced = !e.advanced;
                                }
                                cx.notify();
                            })),
                        ),
                    )
                    .when(e.advanced, |b| {
                        b.child(line("系统提示词", &ai.prompt)).child(
                            setting_row(
                                p,
                                "流式输出",
                                "",
                                ui::switch(p, "stream", "流式输出", ai.stream).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(service) =
                                            this.editor.as_mut().and_then(|e| e.ai.as_mut())
                                        {
                                            service.stream = !service.stream;
                                        }
                                        this.message = None;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .px_0(),
                        )
                    });
            }
        }
        let actions = row()
            .justify_between()
            .child(row().when(!e.deleting && !e.clear, |b| {
                b.child(
                    button(p, "test-editor", "测试连接", false)
                        .on_click(cx.listener(|this, _, w, cx| this.finish_editor(true, w, cx))),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(rems(0.8125))
                        .child("发送公开样例，可能计费"),
                )
            }))
            .child(
                row()
                    .child(
                        button(p, "cancel-editor", "取消", false)
                            .on_click(cx.listener(|this, _, w, cx| this.cancel_editor(w, cx))),
                    )
                    .child(
                        primary(p, "accept-editor", label)
                            .when(e.deleting, |b| b.bg(p.danger))
                            .on_click(
                                cx.listener(|this, _, w, cx| this.finish_editor(false, w, cx)),
                            ),
                    ),
            );
        self.dialog(heading, body, actions, &e.scroll, window, cx)
    }

    pub(super) fn dialog(
        &self,
        heading: &'static str,
        body: Div,
        actions: Div,
        scroll: &ScrollHandle,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let (p, _) = crate::theme::resolve(window, cx);
        let search = self
            .fonts
            .as_ref()
            .map(|f| &f.query)
            .or_else(|| self.picker.as_ref().map(|a| &a.filter));
        let panel = card(p)
            .p_5()
            .gap_3()
            .when(window.viewport_size().height < px(520.), |b| {
                b.py_3().gap_2()
            })
            .w(px(558.))
            .max_h(window.viewport_size().height - px(74.))
            .when(search.is_some(), |panel| panel.h(px(560.)))
            .shadow_md()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            )
            // 搜索框在列表滚动期间保持可见，便于随时修改过滤条件。
            .when_some(search, |panel, input| {
                panel.child(row().flex_none().child(input.clone()))
            })
            .child(
                div()
                    .id("editor-fields")
                    .when(search.is_some(), |body| body.flex_1())
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(body),
            )
            .when_some(self.message.clone(), |b, msg| {
                let (color, msg) = match msg {
                    Success(s) => (p.success, s),
                    Info(s) => (p.accent, s),
                    Error(s) => (p.danger, s),
                    Warning(s) => (p.warn, s),
                };
                b.child(
                    div()
                        .id("editor-message")
                        .overflow_y_scroll()
                        .max_h(rems(3.))
                        .text_color(color)
                        .child(msg),
                )
            })
            .child(actions.when(self.busy, |b| b.opacity(0.5)));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .bg(p.pressed)
            .child(self.scrollbar.attach(panel, p, scroll, cx))
    }
}

fn display_builtin(id: &str) -> &'static str {
    if id == "google-web" {
        "Google 翻译"
    } else {
        "Google Cloud"
    }
}
