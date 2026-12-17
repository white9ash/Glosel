//! 通过共享输入控件关联启用顺序与服务定义，凭据和测试仅按用户指令读取或发送。
use super::*;
use crate::theme::Palette;
use form::line;
use glosel_core::config::draft::Engine;
use std::sync::LazyLock;

fn brand(id: &str, endpoint: Option<&str>, p: Palette) -> AnyElement {
    static GOOGLE: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../../assets/translate.png").to_vec(),
        ))
    });
    static CLOUD: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../../../assets/googlecloud-color.svg").to_vec(),
        ))
    });
    static DEEPSEEK: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../../../assets/deepseek-color.svg").to_vec(),
        ))
    });
    // 兼容服务按端点识别，用户填写的 ID 不能证明请求会发给哪个服务商。
    let host = endpoint
        .and_then(|url| url.strip_prefix("https://"))
        .and_then(|url| url.split('/').next());
    let image = match (id, host) {
        ("google-web", None) => &GOOGLE,
        ("google-cloud", None) => &CLOUD,
        (_, Some("api.deepseek.com")) => &DEEPSEEK,
        (_, Some("api.openai.com")) => {
            return svg()
                .data(include_bytes!("../../../assets/openai.svg").as_slice())
                .size(px(25.))
                .text_color(p.text)
                .into_any_element();
        }
        _ => {
            return ui::icons::BOT
                .draw(p.accent)
                .size(px(23.))
                .into_any_element();
        }
    };
    img(Arc::clone(image)).size(px(26.)).into_any_element()
}

struct ServiceDrag(EntityId, usize);

impl Render for ServiceDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, _) = crate::theme::resolve(window, cx);
        div()
            .bg(p.highlight)
            .text_color(p.accent)
            .rounded(px(4.))
            .px_3()
            .py_1()
            .shadow_sm()
            .child(format!("服务 {}", self.1 + 1))
    }
}

fn reorder<T: PartialEq>(items: &mut Vec<T>, source: &T, target: usize) {
    if target < items.len()
        && let Some(from) = items.iter().position(|v| v == source)
        && from != target
    {
        let item = items.remove(from);
        items.insert(target, item);
    }
}

#[derive(Clone, Copy)]
pub(super) enum Status {
    Passed,
    Failed,
    Missing,
    Ready,
    Unavailable,
}

fn display(id: &str) -> &str {
    match id {
        "google-web" => "Google 翻译",
        "google-cloud" => "Google Cloud",
        "deepseek" => "DeepSeek",
        "" => "新建 AI 服务",
        other => other,
    }
}

fn route(order: &[String], fallback: bool) -> String {
    let mut route = String::from("本地词典");
    if let Some(first) = order.first()
        && !fallback
        && !matches!(first.as_str(), "google-web" | "google-cloud")
    {
        return "仅本地词典 · 首位为 AI，需要授权顺序调用".into();
    }
    for id in order.iter().take(if fallback { order.len() } else { 1 }) {
        route.push_str("  →  ");
        route.push_str(display(id));
    }
    route
}

fn disable<T: PartialEq>(draft: &mut Draft<T>, source: &T) {
    draft.order.retain(|v| v != source);
    if draft.order.is_empty() {
        draft.fallback = false;
    }
}

impl Preferences {
    fn check_key(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Ok(mut draft) = self.read_draft(cx) else {
            self.message = Some(Warning("请先完成输入法选字".into()));
            cx.notify();
            return;
        };
        // 仅生成选中服务的凭据地址，不启用该服务，也不改变草稿调用策略。
        let checked = draft.map(Clone::clone);
        draft.order = vec![id.clone()];
        draft.fallback = false;
        let config = match draft.validate() {
            Ok(c) => c,
            Err(e) => {
                self.locate(&e);
                cx.notify();
                return;
            }
        };
        let Some(target) = config
            .services()
            .next()
            .and_then(CredentialTarget::for_service)
        else {
            return;
        };
        self.busy = true;
        self.message = Some(Info("正在检查凭据…".into()));
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_spawn(async move {
                    match target.read() {
                        Ok(_) => Status::Ready,
                        Err(glosel_platform::CredentialError::Missing) => Status::Missing,
                        Err(_) => Status::Unavailable,
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = None;
                if this
                    .read_draft(cx)
                    .is_ok_and(|d| d.engines == checked.engines)
                {
                    this.statuses.insert(id, status);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn editor(&self, p: Palette, i: usize, ai: &Engine<Entity<Field>>, cx: &Context<Self>) -> Div {
        let key = ai.id.entity_id();
        let advanced = self.advanced.contains(&key);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(line("服务 ID", &ai.id))
            .child(line("API 根地址", &ai.base_url))
            .child(line("模型名", &ai.model))
            .child(
                row().child(
                    button(
                        p,
                        ("advanced", i),
                        if advanced {
                            "收起高级选项"
                        } else {
                            "高级选项"
                        },
                        false,
                    )
                    .aria_toggled(advanced.into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |this, _| {
                            if !this.advanced.remove(&key) {
                                this.advanced.insert(key);
                            }
                        })
                    })),
                ),
            )
            .when(advanced, |b| {
                b.child(line("系统提示词", &ai.prompt)).child(setting_row(
                    p,
                    "流式输出",
                    "",
                    ui::switch(p, ("stream", i), "流式输出", ai.stream).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                let engine = &mut this.draft.engines[i];
                                engine.stream = !engine.stream;
                                this.statuses.clear();
                            })
                        },
                    )),
                ))
            })
    }

    fn service_row(
        &self,
        p: Palette,
        field: &Entity<Field>,
        rank: Option<usize>,
        cx: &Context<Self>,
    ) -> Div {
        let key = field.entity_id();
        let ai = self
            .draft
            .engines
            .iter()
            .enumerate()
            .find(|(_, ai)| ai.id == *field);
        let id = field.read(cx).value().unwrap_or_default();
        let enabled = rank.is_some();
        let expanded = self.expanded.contains(&key);
        let model = match ai {
            Some((_, ai)) => ai
                .model
                .read(cx)
                .value()
                .filter(|s| !s.is_empty())
                .unwrap_or("OpenAI 兼容服务"),
            None if id == "google-web" => "网页版 · 无需密钥",
            None => "Cloud Translation · 需要密钥",
        };
        let icon = brand(
            id,
            ai.and_then(|(_, service)| service.base_url.read(cx).value()),
            p,
        );
        let info = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(display(id).to_owned()),
                    )
                    .when(rank == Some(0), |b| {
                        b.child(
                            div()
                                .flex_none()
                                .px_2()
                                .rounded_sm()
                                .text_xs()
                                .text_color(p.accent)
                                .bg(p.tint)
                                .child("首选"),
                        )
                    }),
            )
            .child(
                div()
                    .truncate()
                    .text_color(p.muted)
                    .text_size(rems(0.8125))
                    .child(model.to_owned()),
            );
        let status = self.statuses.get(id).map(|s| {
            let (label, color) = match s {
                Status::Passed => ("✓ 测试通过", p.success),
                Status::Failed => ("测试失败", p.danger),
                Status::Missing => ("未配置密钥", p.warn),
                Status::Ready => ("密钥已配置", p.success),
                Status::Unavailable => ("密钥不可用", p.warn),
            };
            div().text_size(rems(0.8125)).text_color(color).child(label)
        });
        let source = field.clone();
        let bar = div()
            .id(("service", key))
            .anchor_scroll(self.anchor_for(key))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .when_some(rank, |b, i| {
                b.drag_over::<ServiceDrag>(move |s, _, _, _| s.bg(p.highlight))
                    .on_drop(cx.listener(move |this, drag: &ServiceDrag, _, cx| {
                        this.edit(cx, |this, _| {
                            if let Some(field) = this
                                .draft
                                .order
                                .iter()
                                .find(|v| v.entity_id() == drag.0)
                                .cloned()
                            {
                                reorder(&mut this.draft.order, &field, i);
                            }
                        })
                    }))
                    .child(
                        div()
                            .id(("drag", key))
                            .cursor(CursorStyle::OpenHand)
                            .aria_label("拖动调整顺序")
                            .text_color(p.muted)
                            .hover(move |s| s.text_color(p.accent))
                            .child(ui::icons::GRIP.draw(p.muted))
                            .on_drag(ServiceDrag(key, i), |d, _, _, cx| {
                                cx.new(|_| ServiceDrag(d.0, d.1))
                            }),
                    )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded_md()
                    .child(icon),
            )
            .child(info)
            .children(status)
            .child(
                ui::switch(p, ("enable", key), "启用服务", enabled)
                    .aria_label(format!("启用 {}", display(id)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |this, _| {
                            if enabled {
                                disable(&mut this.draft, &source);
                            } else if !this.draft.order.contains(&source) {
                                this.draft.order.push(source.clone());
                                this.reveal = Some(key);
                            }
                        })
                    })),
            )
            .child(
                ui::action(p, ("more", key), "服务选项")
                    .aria_label(format!("{} 服务选项", display(id)))
                    .focusable()
                    .tab_stop(true)
                    .aria_toggled(expanded.into())
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.highlight))
                    .child(
                        (if expanded {
                            ui::icons::UP
                        } else {
                            ui::icons::MORE
                        })
                        .draw(p.text),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |this, _| {
                            if !this.expanded.remove(&key) {
                                this.expanded.insert(key);
                            }
                        })
                    })),
            );
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .when(rank.is_some_and(|i| i > 0), |b| {
                b.border_t_1().border_color(p.divider)
            })
            .child(bar);
        if expanded {
            let mut actions = row();
            if let Some(i) = rank.filter(|&i| i > 0) {
                let selected = field.clone();
                actions = actions
                    .child(
                        button(p, ("first", key), "设为首选", false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    reorder(&mut this.draft.order, &selected, 0);
                                    this.reveal = Some(key);
                                })
                            },
                        )),
                    )
                    .child(button(p, ("up", key), "上移", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| this.draft.order.swap(i - 1, i))
                        },
                    )));
            }
            if id != "google-web" {
                let target = id.to_owned();
                actions = actions.child(button(p, ("check", key), "检查密钥", false).on_click(
                    cx.listener(move |this, _, _, cx| this.check_key(target.clone(), cx)),
                ));
            }
            if enabled {
                actions = actions.child(
                    button(p, ("preview", key), "核对与测试", false)
                        .on_click(cx.listener(|this, _, _, cx| this.review(true, cx))),
                );
            }
            if let Some((i, _)) = ai {
                actions = actions.child(
                    button(p, ("remove", key), "删除服务", false)
                        .text_color(p.danger)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                let removed = this.draft.engines.remove(i);
                                disable(&mut this.draft, &removed.id);
                                this.advanced.remove(&key);
                                this.expanded.remove(&key);
                                this.statuses.clear();
                            })
                        })),
                );
            }
            let help = if id == "google-web" {
                "请求网址包含原文。连接测试会发送一次公开样例。"
            } else {
                "密钥由 Windows 凭据管理器保存。启用后在「核对与测试」中复制凭据地址。"
            };
            panel = panel.child(
                div()
                    .px_4()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(ai, |b, (index, engine)| {
                        b.child(self.editor(p, index, engine, cx))
                    })
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(rems(0.8125))
                            .child(help),
                    )
                    .child(actions),
            );
        }
        panel
    }

    pub(super) fn translation(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.draft;
        let names = d
            .order
            .iter()
            .map(|id| id.read(cx).value().unwrap_or_default().to_owned())
            .collect::<Vec<_>>();
        let inactive = self
            .builtin
            .iter()
            .chain(d.engines.iter().map(|e| &e.id))
            .filter(|id| !d.order.contains(id))
            .collect::<Vec<_>>();
        section(p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_md()
                    .bg(p.highlight)
                    .px_4()
                    .py_3()
                    .text_color(p.accent)
                    .child(ui::icons::ROUTE.draw(p.accent))
                    .child(div().flex_1().min_w_0().child(route(&names, d.fallback))),
            )
            .child(
                row()
                    .mt_1()
                    .justify_between()
                    .child(title(p, "已启用的服务"))
                    .child(
                        row()
                            .when(!d.order.is_empty(), |b| {
                                b.child(
                                    button(p, "preview-services", "核对与测试", false).on_click(
                                        cx.listener(|this, _, _, cx| this.review(true, cx)),
                                    ),
                                )
                            })
                            .child(add_button(p, "add-ai", "添加服务").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.edit(cx, |this, cx| {
                                        let engine = Engine {
                                            id: Self::input(
                                                String::new(),
                                                "英文小写 ID，如 deepseek",
                                                cx,
                                            ),
                                            base_url: Self::input(
                                                String::new(),
                                                "https://example.com/v1",
                                                cx,
                                            ),
                                            model: Self::input(String::new(), "模型名", cx),
                                            prompt: Self::input(
                                                Engine::default().prompt,
                                                "系统提示词",
                                                cx,
                                            ),
                                            stream: false,
                                        };
                                        let focus = engine.id.read(cx).focus.clone();
                                        this.expanded.insert(engine.id.entity_id());
                                        this.reveal = Some(engine.id.entity_id());
                                        this.draft.order.push(engine.id.clone());
                                        this.draft.engines.push(engine);
                                        window.focus(&focus, cx);
                                    })
                                },
                            ))),
                    ),
            )
            .child(
                card(p)
                    .when(d.order.is_empty(), |b| {
                        b.p_4().text_color(p.muted).child(
                            "当前仅查本地词典。可在下方启用 Google 翻译，或添加 OpenAI 兼容服务。",
                        )
                    })
                    .children(
                        d.order
                            .iter()
                            .enumerate()
                            .map(|(i, id)| self.service_row(p, id, Some(i), cx)),
                    ),
            )
            .when(!d.order.is_empty(), |b| {
                b.child(setting(
                    p,
                    "允许服务回退",
                    if d.fallback {
                        "已授权按顺序调用，原文可能发给多个服务并产生额外费用。"
                    } else {
                        "关闭时只调用首位的 Google 服务。使用 AI 需开启此项。"
                    },
                    ui::switch(p, "fallback", "允许服务回退", d.fallback).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.edit(cx, |this, _| this.draft.fallback = !this.draft.fallback)
                        },
                    )),
                ))
            })
            .when(!inactive.is_empty(), |b| {
                b.child(title(p, "未启用的服务").mt_2())
                    .child(
                        card(p).children(inactive.into_iter().enumerate().map(|(i, field)| {
                            self.service_row(p, field, None, cx)
                                .when(i > 0, |b| b.border_t_1().border_color(p.divider))
                        })),
                    )
            })
    }
}
#[cfg(test)]
mod tests {
    use super::{Config, disable, reorder, route};
    #[test]
    fn moving_service_preserves_intermediate_order() {
        let mut list = vec![1, 2, 3];
        reorder(&mut list, &1, 2);
        assert_eq!(list, [2, 3, 1]);
        reorder(&mut list, &1, 0);
        reorder(&mut list, &4, 1);
        reorder(&mut list, &2, 3);
        assert_eq!(list, [1, 2, 3]);
    }

    #[test]
    fn route_respects_authorization_and_last_disable_resets_it() {
        let mut d = Config::parse("version=1").unwrap().draft();
        d.order = vec!["google-web".into(), "deepseek".into()];
        assert_eq!(route(&d.order, false), "本地词典  →  Google 翻译");
        d.fallback = true;
        assert_eq!(
            route(&d.order, true),
            "本地词典  →  Google 翻译  →  DeepSeek"
        );
        disable(&mut d, &"google-web".to_owned());
        assert!(d.fallback);
        assert!(route(&d.order, false).contains("仅本地词典"));
        disable(&mut d, &"deepseek".to_owned());
        assert!(!d.fallback);
        assert_eq!(route(&d.order, false), "本地词典");
    }
}
