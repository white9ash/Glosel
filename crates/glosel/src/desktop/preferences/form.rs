//! 只有草稿可编辑。切换到更严格的取词方式时清掉不再适用的授权。
use super::{Field, Preferences, button, inset, row, section, subtitle, title};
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
            .child(row().children(themes))
            .child(line("字体名称", &self.font))
            .child("例如 Microsoft YaHei UI。留空或本机缺少字体时使用系统字体。点击「校验并预览」查看字体效果。")
            .child(row().child(format!("基础字号　{} px", a.font_size)).children(sizes))
            .child(subtitle(p, "词条预览"))
            .child(div().border_1().border_color(p.divider).rounded(px(6.)).p_4()
                .child(ui::entry_title(p, true, "bilingual"))
                .child(row().mt_2().text_base().line_height(rems(1.5625))
                    .child(div().italic().child("adj."))
                    .child(div().text_color(p.text).child("双语的，使用两种语言的"))))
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
                .child(
                    row()
                        .child(
                            button(
                                p,
                                ("deny", i),
                                if app.deny {
                                    "禁止取词"
                                } else {
                                    "允许 UIA"
                                },
                                app.deny,
                            )
                            .on_click(cx.listener(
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
                        )
                        .when(!app.deny && d.copy, |bar| {
                            bar.child(
                                button(p, ("copy", i), copy, app.copy != Adapter::Off).on_click(
                                    cx.listener(move |this, _, _, cx| {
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
                                    }),
                                ),
                            )
                        })
                        .when(!app.deny && d.copy && app.copy != Adapter::Off, |bar| {
                            bar.child(
                                button(
                                    p,
                                    ("upload", i),
                                    if app.upload {
                                        "允许复制外发"
                                    } else {
                                        "复制仅本地"
                                    },
                                    app.upload,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.edit(cx, |this, _| {
                                            if let Some(app) = this.draft.apps.get_mut(i) {
                                                app.upload = !app.upload;
                                            }
                                        })
                                    },
                                )),
                            )
                        })
                        .child(button(p, ("remove-rule", i), "移除规则", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    if i < this.draft.apps.len() {
                                        this.draft.apps.remove(i);
                                    }
                                })
                            }),
                        )),
                )
        });
        section(p)
            .child(row().child(title(p, "划词图标")).child(button(p,"icon",if d.icon {"已开启"}else{"已关闭"},d.icon)
                .on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,_|this.draft.icon = !this.draft.icon)))))
            .child("下列程序只关闭自动图标，仍可用快捷键。每行填写一个文件名，如 Code.exe。")
            .children(excluded)
            .child(row().child(button(p,"add-exclusion","添加图标排除项",false).on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,cx| {
                this.draft.excluded.push(Field::new(String::new(),"程序.exe",cx));
            })))))
            .child(subtitle(p, "应用取词规则"))
            .child("禁止取词同时阻止图标和快捷键。移除规则后恢复默认 UIA 取词。模拟复制可能暂时改动剪贴板，只适用于已指定的程序。")
            .child(row().child(button(p,"copy-enabled",if d.copy {"允许按规则模拟复制"}else{"模拟复制已关闭"},d.copy)
                .on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,_| {
                    this.draft.copy = !this.draft.copy;
                    if !this.draft.copy {
                        for rule in &mut this.draft.apps {rule.copy=Adapter::Off;rule.upload=false;}
                    }
                })))))
            .when(d.copy, |body|body.child("点击复制方式切换适配器。允许复制外发会把复制取得的原文交给配置的在线服务。关闭总开关会清除各应用的复制和外发授权。"))
            .children(rules)
            .child(row().child(button(p,"add-rule","添加应用规则",false).on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,cx| {
                this.draft.apps.push(Application {path:Field::new(String::new(),r"C:\Example\App.exe",cx),deny:true,copy:Adapter::Off,upload:false});
            })))))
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
                .child(
                    row()
                        .child(
                            button(
                                p,
                                ("stream", i),
                                if ai.stream {
                                    "流式已开启"
                                } else {
                                    "流式已关闭"
                                },
                                ai.stream,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.edit(cx, |this, _| {
                                        if let Some(ai) = this.draft.engines.get_mut(i) {
                                            ai.stream = !ai.stream;
                                        }
                                    })
                                },
                            )),
                        )
                        .child(button(p, ("remove-ai", i), "删除定义", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |this, _| {
                                    if i < this.draft.engines.len() {
                                        this.draft.engines.remove(i);
                                    }
                                })
                            }),
                        )),
                )
        });
        section(p).child(title(p, "启用顺序"))
            .child("每行一个服务 ID。移除全部即离线。内置服务为 google-web 和 google-cloud。也可填写下方定义的 AI 服务 ID。")
            .children(order)
            .child(row().child(button(p,"add-service","添加服务 ID",false).on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,cx|{
                this.draft.order.push(Field::new(String::new(),"服务 ID",cx));
            }))))
            .child(button(p,"fallback",if d.fallback {"允许顺序调用和回退"}else{"自动回退已关闭"},d.fallback)
                .on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,_|this.draft.fallback = !this.draft.fallback)))))
            .child("开启顺序调用后，原文可能转交给多个服务。关闭时只运行排在第一位的 Google 服务，AI 排首位时仅查本地词典。")
            .child(subtitle(p, "发音与朗读"))
            .child(row()
                .child(button(p,"free-dictionary",if d.speech.free_dictionary {"词典录音已开启"} else {"词典录音已关闭"},d.speech.free_dictionary)
                    .on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,_|this.draft.speech.free_dictionary = !this.draft.speech.free_dictionary))))
                .child(button(p,"piper",if d.speech.piper {"Piper 已开启"} else {"Piper 已关闭"},d.speech.piper)
                    .on_click(cx.listener(|this,_,_,cx|this.edit(cx,|this,_|this.draft.speech.piper = !this.draft.speech.piper)))))
            .child("联网模式下，点击单词口音才向 dictionaryapi.dev 查询该词，并从 Wikimedia Commons 获取录音。受限选区仅用本机。")
            .child("Piper 只朗读英语原文，需设置 GLOSEL_PIPER_DIR。录音或模型不可用时回退 Windows。")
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
