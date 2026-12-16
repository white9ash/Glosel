//! 只有草稿可编辑。切换到更严格的取词方式时清掉不再适用的授权。
use super::{Field, Preferences, button, inset, row, section, setting, subtitle, title};
use crate::ui;
use glosel_core::config::{
    Adapter,
    draft::{Application, Engine},
};
use gpui::{prelude::*, *};

fn line(name: &'static str, input: &Entity<Field>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(rems(6.5)).flex_none().child(name))
        .child(input.clone())
}

impl Preferences {
    pub(super) fn appearance(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        use glosel_core::config::Theme;
        let a = &self.draft.appearance;
        let themes = [Theme::System, Theme::Light, Theme::Dark]
            .into_iter()
            .enumerate()
            .map(|(i, mode)| {
                button(p, ("theme", i), super::theme_name(mode), a.theme == mode).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |this, cx| {
                            this.draft.appearance.theme = mode;
                            crate::theme::preview(cx, this.window, &this.draft.appearance);
                        })
                    }),
                )
            });
        let sizes = [("smaller", "减小", -1i8), ("larger", "增大", 1)]
            .into_iter()
            .map(|(id, label, delta)| {
                button(p, id, label, false).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |this, cx| {
                        let a = &mut this.draft.appearance;
                        a.font_size = a.font_size.saturating_add_signed(delta).clamp(12, 20);
                        crate::theme::preview(cx, this.window, a);
                    })
                }))
            });
        section(p)
            .child(title(p, "主题与字体"))
            .child(setting(
                p,
                "主题",
                "切换后可在本窗口查看效果。",
                row().children(themes),
            ))
            .child(setting(
                p,
                "字体名称",
                "留空或缺少字体时使用系统字体。点击「校验并预览」应用字体。",
                div().flex().w(relative(0.46)).child(self.font.clone()),
            ))
            .child(setting(
                p,
                "基础字号",
                "可在 12 至 20 px 之间调整。",
                row().child(format!("{} px", a.font_size)).children(sizes),
            ))
            .child(subtitle(p, "词条预览"))
            .child(
                div()
                    .bg(p.toolbar)
                    .rounded(px(6.))
                    .p_4()
                    .child(ui::entry_title(p, true, "bilingual"))
                    .child(
                        row()
                            .mt_2()
                            .text_base()
                            .line_height(rems(1.5625))
                            .child(div().italic().child("adj."))
                            .child(div().text_color(p.text).child("双语的，使用两种语言的")),
                    ),
            )
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self, &mut App)) {
        if !self.busy && self.preview.is_none() {
            change(self, cx);
            self.message = None;
            cx.notify();
        }
    }

    pub(super) fn selection(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let d = &self.draft;
        let excluded = d.excluded.iter().enumerate().map(|(i, field)| {
            row()
                .child(field.clone())
                .child(
                    button(p, ("exclude", i), "移除", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if i < this.draft.excluded.len() {
                                    this.draft.excluded.remove(i);
                                }
                            })
                        },
                    )),
                )
        });
        let rules = d.apps.iter().enumerate().map(|(i, app)| {
            let copy = match app.copy {
                Adapter::Off => "复制关闭",
                Adapter::Vscode => "VS Code",
                Adapter::EdgePdf => "Edge PDF",
                Adapter::Edit => "原生 Edit",
            };
            inset(p)
                .when(app.copy == Adapter::Off, |body| {
                    body.child(line("程序完整路径", &app.path))
                })
                .when(app.copy != Adapter::Off, |body| {
                    body.child(app.path.read(cx).value().unwrap_or_default().to_owned())
                        .child(div().text_xs().child(
                            "修改路径前请先切换到「复制关闭」，避免沿用其他程序的复制权限。",
                        ))
                })
                .child(setting(
                    p,
                    "禁止取词",
                    "同时禁用自动图标和快捷键。",
                    ui::switch(p, ("deny", i), "禁止取词", app.deny).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if let Some(app) = this.draft.apps.get_mut(i) {
                                    app.deny = !app.deny;
                                    app.copy = Adapter::Off;
                                    app.upload = false;
                                }
                            })
                        },
                    )),
                ))
                .when(!app.deny && d.copy, |body| {
                    body.child(setting(
                        p,
                        "复制方式",
                        "点击切换适配器。更改后需重新允许复制外发。",
                        button(p, ("copy", i), copy, false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    if let Some(app) = this.draft.apps.get_mut(i) {
                                        app.copy = match app.copy {
                                            Adapter::Off => Adapter::Vscode,
                                            Adapter::Vscode => Adapter::EdgePdf,
                                            Adapter::EdgePdf => Adapter::Edit,
                                            Adapter::Edit => Adapter::Off,
                                        };
                                        app.upload = false;
                                    }
                                })
                            },
                        )),
                    ))
                })
                .when(!app.deny && d.copy && app.copy != Adapter::Off, |body| {
                    body.child(setting(
                        p,
                        "允许复制外发",
                        "允许将复制取得的原文发送给已配置的在线服务。",
                        ui::switch(p, ("upload", i), "允许复制外发", app.upload).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    if let Some(app) = this.draft.apps.get_mut(i) {
                                        app.upload = !app.upload;
                                    }
                                })
                            }),
                        ),
                    ))
                })
                .child(row().justify_end().child(
                    button(p, ("remove-rule", i), "移除规则", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if i < this.draft.apps.len() {
                                    this.draft.apps.remove(i);
                                }
                            })
                        },
                    )),
                ))
        });
        section(p)
            .child(title(p, "划词图标"))
            .child(setting(
                p,
                "选中文字后显示图标",
                "关闭后仍可使用翻译快捷键。",
                ui::switch(p, "icon", "选中文字后显示图标", d.icon).on_click(cx.listener(
                    |this, _, _, cx| this.edit(cx, |this, _| this.draft.icon = !this.draft.icon),
                )),
            ))
            .child("在以下程序中隐藏图标。每行填写一个文件名，如 Code.exe。")
            .children(excluded)
            .child(row().child(
                button(p, "add-exclusion", "添加图标排除项", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit(cx, |this, cx| {
                            this.draft
                                .excluded
                                .push(Field::new(String::new(), "程序.exe", cx));
                        })
                    },
                )),
            ))
            .child(subtitle(p, "应用取词规则"))
            .child("默认使用 UIA 取词。新增规则默认禁止取词，移除规则后恢复默认行为。")
            .child(setting(
                p,
                "允许按规则模拟复制",
                "仅限指定程序，可能暂时改动剪贴板。关闭会清除所有应用的复制和外发授权。",
                ui::switch(p, "copy-enabled", "允许按规则模拟复制", d.copy).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit(cx, |this, _| {
                            this.draft.copy = !this.draft.copy;
                            if !this.draft.copy {
                                for rule in &mut this.draft.apps {
                                    rule.copy = Adapter::Off;
                                    rule.upload = false;
                                }
                            }
                        })
                    },
                )),
            ))
            .children(rules)
            .child(row().child(
                button(p, "add-rule", "添加应用规则", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit(cx, |this, cx| {
                            this.draft.apps.push(Application {
                                path: Field::new(String::new(), r"C:\Example\App.exe", cx),
                                deny: true,
                                copy: Adapter::Off,
                                upload: false,
                            });
                        })
                    },
                )),
            ))
    }

    pub(super) fn translation(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let d = &self.draft;
        let order = d.order.iter().enumerate().map(|(i, id)| {
            row()
                .child(format!("{}", i + 1))
                .child(id.clone())
                .when(i > 0, |bar| {
                    bar.child(button(p, ("up", i), "上移", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if i < this.draft.order.len() {
                                    this.draft.order.swap(i - 1, i);
                                }
                            })
                        },
                    )))
                })
                .child(
                    button(p, ("disable", i), "移除", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if i < this.draft.order.len() {
                                    this.draft.order.remove(i);
                                }
                                if this.draft.order.is_empty() {
                                    this.draft.fallback = false;
                                }
                            })
                        },
                    )),
                )
        });
        let engines = d.engines.iter().enumerate().map(|(i, ai)| {
            inset(p)
                .child(line("服务 ID", &ai.id))
                .child(line("API 根地址", &ai.base_url))
                .child(line("模型名", &ai.model))
                .child(line("系统提示词", &ai.prompt))
                .child(setting(
                    p,
                    "流式输出",
                    "",
                    ui::switch(p, ("stream", i), "流式输出", ai.stream).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if let Some(ai) = this.draft.engines.get_mut(i) {
                                    ai.stream = !ai.stream;
                                }
                            })
                        },
                    )),
                ))
                .child(row().justify_end().child(
                    button(p, ("remove-ai", i), "删除定义", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.edit(cx, |this, _| {
                                if i < this.draft.engines.len() {
                                    this.draft.engines.remove(i);
                                }
                            })
                        },
                    )),
                ))
        });
        section(p).child(title(p, "启用顺序"))
            .child("每行一个服务 ID。移除全部即离线。内置服务为 google-web 和 google-cloud。也可填写下方定义的 AI 服务 ID。")
            .children(order)
            .child(row().child(button(p,"add-service","添加服务 ID",false).on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,cx|{
                this.draft.order.push(Field::new(String::new(),"服务 ID",cx));
            }))))
            )
            .child(setting(p, "允许顺序调用和回退", "开启后，原文可能交给多个服务。关闭时只运行首位的 Google 服务，AI 排在首位时仅查本地词典。",
                ui::switch(p, "fallback", "允许顺序调用和回退", d.fallback)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, |this, _| this.draft.fallback = !this.draft.fallback)))))
            .child(subtitle(p, "发音与朗读"))
            .child(setting(p, "词典录音", "联网模式下，点击弹窗的单词口音才向 dictionaryapi.dev 查询并从 Wikimedia Commons 获取录音。受限选区和生词本仅用本机。",
                ui::switch(p, "free-dictionary", "词典录音", d.speech.free_dictionary)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, |this, _| this.draft.speech.free_dictionary = !this.draft.speech.free_dictionary)))))
            .child(setting(p, "Piper 本地朗读", "仅朗读英语原文，需设置 GLOSEL_PIPER_DIR。录音或模型不可用时回退到 Windows 语音。",
                ui::switch(p, "piper", "Piper 本地朗读", d.speech.piper)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, |this, _| this.draft.speech.piper = !this.draft.speech.piper)))))
            .child(subtitle(p, "OpenAI 兼容服务"))
            .child("不要在此填写密钥。点「校验并预览」可复制启用服务的 Windows 普通凭据地址，再到系统凭据管理器保存密钥。")
            .children(engines)
            .child(row().child(button(p,"add-ai","添加 AI 定义",false).on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,cx|{
                this.draft.engines.push(Engine {
                    id:Field::new(String::new(),"英文小写 ID",cx),base_url:Field::new(String::new(),"https://example.com/v1",cx),
                    model:Field::new(String::new(),"模型名",cx),prompt:Field::new(Engine::default().prompt,"系统提示词",cx),stream:false,
                });
            })))))
    }
}
