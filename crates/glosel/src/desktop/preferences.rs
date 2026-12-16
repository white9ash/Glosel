//! 设置草稿与正在运行的服务隔离。预览后冻结表单，保存和连接测试使用同一配置快照。
mod form;
mod shortcuts;
use super::{
    dictionary_update::{self, Format},
    field::Field,
    services,
};
use crate::{
    settings::Settings,
    ui::{self, choice as button, primary},
};
use Feedback::*;
use anyhow::{Context as _, Result, bail};
use glosel_core::config::{Config, TranslationService, draft::Draft};
use glosel_engine::Google;
use glosel_platform::CredentialTarget;
use gpui::{prelude::*, *};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone)]
enum Feedback {
    Info(String),
    Warning(String),
    Success(String),
    Error(String),
}
use tokio::runtime::Builder;

pub(super) fn run() -> Result<()> {
    let settings = Settings::standard()?;
    let autostart = glosel_platform::autostart_enabled().ok();
    let baseline = settings.source()?;
    let config = Config::parse(baseline.as_deref().unwrap_or("version=1"))?;
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            crate::theme::install(cx, config.appearance());
            let opening = open_window(settings, baseline, config, autostart, None, cx);
            cx.spawn(async move |cx| {
                if opening.await.is_err() {
                    tracing::error!("无法打开设置窗口");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
    Ok(())
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Tab {
    Selection,
    Translation,
    Dictionary,
    Appearance,
    Shortcuts,
}

fn open_window(
    settings: Settings,
    baseline: Option<String>,
    config: Config,
    autostart: Option<bool>,
    notify: Option<async_channel::Sender<glosel_platform::Command>>,
    cx: &mut App,
) -> Task<Result<WindowHandle<Preferences>>> {
    let bounds = Bounds::centered(None, size(px(810.), px(640.)), cx);
    cx.open_window(
        WindowOptions {
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(630.), px(410.))),
            ..Default::default()
        },
        move |window, cx| {
            let id = window.window_handle().window_id();
            crate::theme::preview(cx, id, config.appearance());
            window.set_window_title("设置 · Glosel");
            window.activate_window();
            window.on_window_should_close(cx, |window, cx| {
                !window
                    .root::<Preferences>()
                    .flatten()
                    .is_some_and(|entity| entity.read(cx).busy)
            });
            cx.new(|cx| Preferences {
                window: id,
                notify,
                settings: Arc::new(settings),
                baseline,
                saved: config.draft(),
                advanced: HashSet::new(),
                sliding: None,
                scrolls: Default::default(),
                scrollbar: ui::Scrollbar::default(),
                draft: config
                    .draft()
                    .map(|s| Preferences::input(s.clone(), "请输入", cx)),
                font: Preferences::input(
                    config.appearance().font_family.clone(),
                    "留空使用系统字体",
                    cx,
                ),
                autostart,
                recorder: cx.focus_handle(),
                recording: None,
                tab: Tab::Selection,
                preview: None,
                busy: false,
                message: None,
            })
        },
    )
}

pub(super) async fn show(
    current: &mut Option<WindowHandle<Preferences>>,
    tx: async_channel::Sender<glosel_platform::Command>,
    dictionary: bool,
    cx: &mut AsyncApp,
) -> Result<()> {
    let activate = |view: &mut Preferences, window: &mut Window, cx: &mut Context<Preferences>| {
        if dictionary && !view.busy {
            // 返回编辑态仍保留未保存的草稿。
            view.preview = None;
            view.recording = None;
            view.tab = Tab::Dictionary;
            view.message = None;
            cx.notify();
        }
        window.activate_window();
    };
    if let Some(window) = current
        && window.update(cx, activate).is_ok()
    {
        return Ok(());
    }
    let (settings, baseline, config, autostart) = cx
        .background_executor()
        .spawn(async {
            let settings = Settings::standard()?;
            let baseline = settings.source()?.context("配置已移除")?;
            let config = Config::parse(&baseline)?;
            Ok::<_, anyhow::Error>((
                settings,
                baseline,
                config,
                glosel_platform::autostart_enabled().ok(),
            ))
        })
        .await?;
    let window = cx
        .update(|cx| open_window(settings, Some(baseline), config, autostart, Some(tx), cx))
        .await?;
    *current = Some(window);
    if dictionary {
        window.update(cx, activate)?;
    }
    cx.update(|cx| cx.activate(true));
    Ok(())
}

pub(super) async fn toggle(
    current: Option<WindowHandle<Preferences>>,
    enabled: bool,
    cx: &mut AsyncApp,
) -> Result<()> {
    if current.is_some_and(|w| w.update(cx, |view, _, _| view.busy).unwrap_or(false)) {
        bail!("设置正在保存");
    }
    let (before, after) = cx
        .background_executor()
        .spawn(async move { Settings::standard()?.change_icon(enabled) })
        .await?;
    if let Some(w) = current {
        let _ = w.update(cx, |view, _, cx| {
            view.sync_icon(&before, &after, enabled, cx)
        });
    }
    Ok(())
}

pub(super) struct Preferences {
    window: WindowId,
    notify: Option<async_channel::Sender<glosel_platform::Command>>,
    settings: Arc<Settings>,
    baseline: Option<String>,
    saved: Draft<String>,
    advanced: HashSet<EntityId>,
    sliding: Option<Bounds<Pixels>>,
    scrolls: std::collections::HashMap<&'static str, ScrollHandle>,
    scrollbar: ui::Scrollbar,
    draft: Draft<Entity<Field>>,
    font: Entity<Field>,
    recorder: FocusHandle,
    recording: Option<shortcuts::Binding>,
    autostart: Option<bool>,
    tab: Tab,
    preview: Option<Arc<Config>>,
    pub(super) busy: bool,
    message: Option<Feedback>,
}

impl Preferences {
    fn input(value: String, placeholder: &'static str, cx: &mut Context<Self>) -> Entity<Field> {
        let field = Field::new(value, placeholder, cx);
        cx.observe(&field, |this, _, cx| {
            if !this.busy && this.preview.is_none() {
                this.message = None;
                cx.notify();
            }
        })
        .detach();
        field
    }

    pub(super) fn sync_icon(
        &mut self,
        old: &str,
        new: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.baseline.as_deref() == Some(old) {
            self.draft.icon = enabled;
            self.saved.icon = enabled;
            self.preview = None;
            self.baseline = Some(new.to_owned());
            self.message = Some(Info("托盘已更新图标开关。".into()));
            cx.notify();
        }
    }
    fn read_draft(&self, cx: &App) -> Result<Draft<String>> {
        let mut composing = false;
        let mut draft = self.draft.map(|field| {
            field
                .read(cx)
                .value()
                .unwrap_or_else(|| {
                    composing = true;
                    ""
                })
                .to_owned()
        });
        if composing {
            bail!("请先完成输入法选字");
        }
        draft.appearance.font_family = self
            .font
            .read(cx)
            .value()
            .context("请先完成输入法选字")?
            .to_owned();
        Ok(draft)
    }

    fn review(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.recording = None;
        match self.read_draft(cx).and_then(|d| Ok(d.validate()?)) {
            Ok(config) => {
                self.message = None;
                crate::theme::preview(cx, self.window, config.appearance());
                self.preview = Some(Arc::new(config));
            }
            Err(error) => self.message = Some(Error(error.to_string())),
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.preview.clone().filter(|_| !self.busy) else {
            return;
        };
        let settings = self.settings.clone();
        let expected = self.baseline.clone();
        self.busy = true;
        self.message = Some(Info("正在保存…".into()));
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let previous = Config::parse(expected.as_deref().unwrap_or("version=1"))?;
                    if let Err(key) =
                        glosel_platform::check_hotkeys(previous.hotkeys(), config.hotkeys())
                    {
                        bail!("{key} 已被占用或系统不支持，未更改原配置");
                    }
                    settings.apply(expected.as_deref(), &config, |target| {
                        target.read().context(
                            "请在 Windows 凭据管理器中配置新增服务的普通凭据，原配置未修改",
                        )?;
                        Ok(())
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = Some(match result {
                    Ok(text) => {
                        if let Some(tx) = &this.notify {
                            let _ =
                                tx.try_send(glosel_platform::Command::IconSaved(this.draft.icon));
                        }
                        this.baseline = Some(text);
                        if let Ok(saved) = this.read_draft(cx) {
                            this.saved = saved;
                        }
                        this.preview = None;
                        Success("已保存。请退出并重新启动 Glosel，使配置生效。".to_owned())
                    }
                    Err(error) => Error(error.to_string()),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn probe(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(config) = self.preview.clone().filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        self.message = Some(Info(format!("正在测试 {id}…")));
        cx.spawn(async move |this, cx| {
            let msg = cx
                .background_spawn(async move {
                    let result = Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(anyhow::Error::from)
                        .and_then(|rt| {
                            rt.block_on(services::connect(
                                &config,
                                &id,
                                CredentialTarget::read,
                                Google::web,
                                Google::new,
                            ))
                        });
                    match result {
                        Ok(()) => Success(format!("{id} 连接测试通过")),
                        Err(error) => Error(format!("{id} 测试失败，{error}")),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = Some(msg);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install(&mut self, format: Format, cx: &mut Context<Self>) {
        if self.busy || self.preview.is_some() {
            return;
        }
        let dialog = cx.prompt_for_paths(format.prompt());
        self.busy = true;
        self.message = Some(Info("等待选择本机词库…".into()));
        cx.spawn(async move |this, cx| {
            let msg = match dialog.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    let _ = this.update(cx, |this, cx| {
                        this.message = Some(Info("正在校验并安装词库，请稍候…".into()));
                        cx.notify();
                    });
                    let result = cx
                        .background_spawn(async move { format.install(&paths[0]) })
                        .await;
                    match result {
                        Ok(()) if format == Format::Ipa => {
                            Success("英美音标库已安装。请退出并重新启动 Glosel。".to_owned())
                        }
                        Ok(()) => {
                            Success("词库已启用。请重新选中 bilingual 查词，无需重启。".to_owned())
                        }
                        Err(error) => Error(error.to_string()),
                    }
                }
                Ok(Ok(_)) => Info("已取消安装".to_owned()),
                _ => Error("无法打开选择器".to_owned()),
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = Some(msg);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn dictionary(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let csv = primary(p, "csv", "选择 ecdict.csv 并建库")
            .on_click(cx.listener(|this, _, _, cx| this.install(Format::Csv, cx)));
        let upstream = button(p, "upstream", "打开 ECDICT 页面 ↗", false).on_click(cx.listener(
            |this, _, _, cx| {
                if !this.busy {
                    cx.open_url(dictionary_update::ECDICT_PAGE);
                }
            },
        ));
        let package = button(p, "install", "选择词库包目录", false)
            .on_click(cx.listener(|this, _, _, cx| this.install(Format::Package, cx)));
        let ipa_source = button(p, "ipa-source", "打开 IPA Dictionary ↗", false).on_click(
            cx.listener(|this, _, _, cx| {
                if !this.busy {
                    cx.open_url(glosel_engine::ipa::SOURCE);
                }
            }),
        );
        let ipa = button(p, "ipa", "选择音标文件目录", false)
            .on_click(cx.listener(|this, _, _, cx| this.install(Format::Ipa, cx)));
        section(p)
            .child(title(p, "首次安装 ECDICT"))
            .child(dictionary_update::CSV_HELP)
            .child(row().child(upstream).child(csv))
            .child(subtitle(p, "安装或更新词库包"))
            .child("选择含 manifest.json 和 ecdict-p03.sqlite 的可信目录。已有托管词库时，请用更高版本的词库包更新。")
            .child(row().child(package))
            .child("安装不会改写收藏。安装后请重新选词查询。")
            .child(subtitle(p, "离线英美音标（可选）"))
            .child("下载 en_UK.txt 和 en_US.txt 原文件，放在同一目录。安装后重启生效，仅补充 ECDICT 的单词音标。")
            .child(row().child(ipa_source).child(ipa))
    }

    fn summary(&self, p: crate::theme::Palette, config: &Config, cx: &mut Context<Self>) -> Div {
        let (route, probe) = service_notice(config);
        let draft = config.draft();
        section(p)
            .child(title(p, "核对设置"))
            .child(shortcuts::describe(config.hotkeys()))
            .child(format!(
                "外观　{}　{}　{} px",
                theme_name(draft.appearance.theme),
                if draft.appearance.font_family.is_empty() {
                    "系统字体"
                } else {
                    &draft.appearance.font_family
                },
                draft.appearance.font_size
            ))
            .child(format!(
                "自动图标{}　排除 {} 个程序　应用规则 {} 条　模拟复制{}　允许复制外发 {} 条",
                yes(draft.icon),
                draft.excluded.len(),
                draft.apps.len(),
                yes(draft.copy),
                config.upload_rule_count()
            ))
            .children(draft.apps.iter().map(|app| {
                div().text_xs().child(format!(
                    "{}　{}　复制 {:?}　外发{}",
                    app.path,
                    if app.deny { "禁止取词" } else { "UIA" },
                    app.copy,
                    yes(app.upload)
                ))
            }))
            .child(div().text_color(p.warn).child(route))
            .when_some(probe, |summary, note| summary.child(note))
            .children(config.services().enumerate().map(|(index, service)| {
                let id = service.id().to_owned();
                let address = match service {
                    TranslationService::GoogleWeb => "Google 网页翻译".to_owned(),
                    TranslationService::GoogleCloud => "Google Cloud".to_owned(),
                    TranslationService::OpenAi(ai) => format!("{}　{}", ai.base_url(), ai.model()),
                };
                let target = CredentialTarget::for_service(service);
                inset(p)
                    .child(row().child(format!("{}. {id}", index + 1)).child(
                        button(p, ("test", index), "测试连接", false).on_click(
                            cx.listener(move |this, _, _, cx| this.probe(id.clone(), cx)),
                        ),
                    ))
                    .child(address)
                    .when_some(target, |card, target| {
                        let name = target.name().to_owned();
                        card.child(
                            div()
                                .text_xs()
                                .child(format!("Windows 普通凭据地址　{name}")),
                        )
                        .child(
                            button(p, ("target", index), "复制凭据地址", false).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                                    this.message =
                                        Some(Success("已复制凭据地址，未读取密码".into()));
                                    cx.notify();
                                }),
                            ),
                        )
                    })
            }))
            .child("保存仅写配置，不写入凭据。配置将按统一格式保存，原文件注释可能丢失。")
    }
}

// 常驻查询和手动测试的授权范围不同。AI 排首位但未开启顺序调用时仍可手动测试。
fn service_notice(config: &Config) -> (&'static str, Option<&'static str>) {
    let route = match config.services().next() {
        None => return ("仅查本地词典，未配置在线翻译服务。", None),
        Some(_) if config.allows_fallback() => {
            "允许把同一份原文依次交给以下服务，可能产生多次费用。"
        }
        Some(TranslationService::OpenAi(_)) => "首位为 AI 但未授权顺序调用，常驻查询只查本地词典。",
        Some(TranslationService::GoogleWeb) => "仅调用 Google 网页翻译，请求 URL 包含原文。",
        Some(TranslationService::GoogleCloud) => "仅调用 Google Cloud，可能产生费用。",
    };
    (
        route,
        Some(
            "测试连接只向所选服务发送一次公开样例，不使用选区，不回退。请先核对地址，个人密钥服务可能计费。",
        ),
    )
}

fn theme_name(mode: glosel_core::config::Theme) -> &'static str {
    use glosel_core::config::Theme;
    match mode {
        Theme::System => "跟随系统",
        Theme::Light => "浅色",
        Theme::Dark => "深色",
    }
}

fn yes(active: bool) -> &'static str {
    if active { "开启" } else { "关闭" }
}
fn row() -> Div {
    div().flex().items_center().gap_2().flex_wrap()
}
fn section(p: crate::theme::Palette) -> Div {
    div().flex().flex_col().gap_3().p_4().text_color(p.muted)
}

fn title(p: crate::theme::Palette, label: &'static str) -> Div {
    div()
        .text_base()
        .text_color(p.text)
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn subtitle(p: crate::theme::Palette, label: &'static str) -> Div {
    title(p, label)
        .mt_1()
        .pt_4()
        .border_t_1()
        .border_color(p.divider)
}

fn inset(p: crate::theme::Palette) -> Div {
    section(p).p_3().gap_2().bg(p.toolbar).rounded(px(4.))
}

fn setting(
    p: crate::theme::Palette,
    name: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(name),
                )
                .when(!help.is_empty(), |col| {
                    col.child(
                        div()
                            .mt_1()
                            .text_size(rems(0.8125))
                            .line_height(rems(1.25))
                            .child(help),
                    )
                }),
        )
        .child(control)
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let editing = self.preview.is_none();
        let content = match &self.preview {
            Some(config) => self.summary(p, config, cx),
            None => match self.tab {
                Tab::Shortcuts => self.shortcuts(p, cx),
                Tab::Appearance => self.appearance(p, window.appearance(), cx),
                Tab::Selection => self.selection(p, cx),
                Tab::Translation => self.translation(p, cx),
                Tab::Dictionary => self.dictionary(p, cx),
            },
        };
        let tabs = row()
            .gap_1()
            .id("settings-tabs")
            .role(Role::TabList)
            .aria_label("设置分类")
            .children(
                [
                    (Tab::Selection, "selection", "取词与权限"),
                    (Tab::Translation, "translation", "翻译服务"),
                    (Tab::Dictionary, "dictionary", "词库"),
                    (Tab::Appearance, "appearance", "外观"),
                    (Tab::Shortcuts, "shortcuts", "快捷键与启动"),
                ]
                .into_iter()
                .map(|(tab, id, label)| {
                    let selected = self.tab == tab;
                    ui::action(p, id, label)
                        .role(Role::Tab)
                        .focusable()
                        .tab_stop(true)
                        .focus_visible(move |s| s.bg(p.highlight))
                        .aria_selected(selected)
                        .border_b_2()
                        .border_color(if selected { p.accent } else { p.surface })
                        .text_color(if selected { p.accent } else { p.muted })
                        .hover(move |s| s.bg(p.hover))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.busy {
                                this.recording = None;
                                this.tab = tab;
                                this.message = None;
                                cx.notify();
                            }
                        }))
                }),
            );
        let body_id = if editing {
            match self.tab {
                Tab::Selection => "selection-body",
                Tab::Translation => "translation-body",
                Tab::Dictionary => "package-body",
                Tab::Appearance => "appearance-body",
                Tab::Shortcuts => "shortcuts-body",
            }
        } else {
            "review-body"
        };
        let scroll = self.scrolls.entry(body_id).or_default();
        div()
            .id("settings")
            .role(Role::Group)
            .aria_label(match self.recording {
                Some(shortcuts::Binding::Book) => "正在录制生词本快捷键",
                Some(shortcuts::Binding::Translate) => "正在录制翻译快捷键",
                None => "Glosel 设置",
            })
            .track_focus(&self.recorder)
            .on_key_down(cx.listener(Self::record))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.sliding = None;
                } else if let Some(track) = this.sliding {
                    this.slide(track, event.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.sliding = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.sliding = None),
            )
            .size_full()
            .flex()
            .flex_col()
            .font_family(font)
            .bg(p.surface)
            .text_color(p.text)
            .text_sm()
            .line_height(rems(1.375))
            .child(ui::window_header(p, "设置").when(editing, |bar| bar.child(tabs)))
            .child(
                self.scrollbar.attach(
                    div().relative().flex_1().min_h_0().child(
                        div()
                            .id(body_id)
                            .h_full()
                            .mr(px(12.))
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .child(content.pr_1()),
                    ),
                    p,
                    scroll,
                    cx,
                ),
            )
            .when_some(self.message.clone(), |body, msg| {
                let (ink, background, msg) = match msg {
                    Success(msg) => (p.success, p.tint, msg),
                    Error(msg) => (p.danger, p.danger_bg, msg),
                    Info(msg) => (p.accent, p.tint, msg),
                    Warning(msg) => (p.warn, p.toolbar, msg),
                };
                body.child(
                    div()
                        .id("settings-message")
                        .max_h(rems(4.5))
                        .overflow_y_scroll()
                        .bg(background)
                        .text_color(ink)
                        .px_4()
                        .py_1()
                        .child(msg),
                )
            })
            .child(
                ui::window_footer(p)
                    .child(
                        row()
                            .when(!self.read_draft(cx).is_ok_and(|d| d == self.saved), |r| {
                                r.child(
                                    div()
                                        .text_color(p.warn)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("未保存"),
                                )
                            })
                            .child(if editing && self.tab == Tab::Dictionary {
                                "词库安装后立即生效，音标库需重启"
                            } else {
                                "配置保存后重启生效"
                            }),
                    )
                    .child(
                        row()
                            .when(editing, |bar| {
                                bar.child(
                                    primary(p, "review", "校验并预览")
                                        .on_click(cx.listener(|this, _, _, cx| this.review(cx))),
                                )
                            })
                            .when(!editing, |bar| {
                                bar.child(button(p, "return", "返回编辑", false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        if !this.busy {
                                            this.preview = None;
                                            this.message = None;
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .child(
                                    primary(p, "save", "确认保存")
                                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                                )
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, service_notice};

    #[test]
    fn c07_preview_separates_resident_queries_from_explicit_probes() {
        for settings in ["", "provider='offline'", "order=[]"] {
            let config = Config::parse(&format!("version=1\n[translation]\n{settings}")).unwrap();
            let (route, probe) = service_notice(&config);
            assert!(route.contains("仅查本地词典"));
            assert!(probe.is_none());
        }
        for (first, expected) in [("google-web", "URL"), ("google-cloud", "费用")] {
            let config =
                Config::parse(&format!("version=1\ntranslation.provider='{first}'")).unwrap();
            let (route, probe) = service_notice(&config);
            assert!(route.contains(expected));
            assert!(probe.is_some());
        }
        for fallback in [false, true] {
            let config = Config::parse(&format!(
                r#"version=1
translation.order=['local','google-web']
translation.allow_fallback={fallback}
[[translation.openai]]
id='local'
base_url='http://127.0.0.1:8080/v1'
model='example'"#
            ))
            .unwrap();
            let (route, probe) = service_notice(&config);
            assert!(route.contains(if fallback {
                "依次"
            } else {
                "只查本地词典"
            }));
            assert!(probe.is_some());
        }
    }
}
