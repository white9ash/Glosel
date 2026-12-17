//! 设置草稿与正在运行的服务隔离。预览后冻结表单，保存和连接测试使用同一配置快照。
mod editor;
mod form;
mod presets;
mod selection;
mod shortcuts;
mod translation;
mod view;
use super::{
    dictionary_update::{self, Format},
    field::Field,
    services,
};
use crate::{
    settings::{KeyChange, KeyChanges, Settings},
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
    General,
    Speech,
    About,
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
    let bounds = Bounds::centered(None, size(px(900.), px(690.)), cx);
    cx.open_window(
        WindowOptions {
            focus: false,
            titlebar: Some(TitlebarOptions {
                title: Some("设置 · Glosel".into()),
                appears_transparent: cfg!(windows),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(630.), px(410.))),
            ..Default::default()
        },
        move |window, cx| {
            let id = window.window_handle().window_id();
            crate::theme::preview(cx, id, config.appearance());
            window.set_window_title("设置 · Glosel");
            window.activate_window();
            let entity = cx.new(|cx| {
                let saved = config.draft();
                let font = Preferences::font_input(&saved, cx);
                let builtin =
                    ["google-web", "google-cloud"].map(|id| Field::new(id.into(), "", cx));
                Preferences {
                    font,
                    closing: false,
                    app_icons: Default::default(),
                    exclusions: false,
                    reveal: None,
                    anchor: None,
                    confirm_copy: false,
                    rule_editor: None,
                    picker: None,
                    draft: Preferences::fields(&saved, &builtin, cx),
                    saved,
                    window: id,
                    notify,
                    settings: Arc::new(settings),
                    baseline,

                    choosing_provider: false,
                    provider_scroll: ScrollHandle::new(),
                    editor: None,
                    menu: None,
                    keys: Default::default(),
                    builtin,
                    statuses: Default::default(),
                    sliding: None,
                    scrolls: Default::default(),
                    scrollbar: ui::Scrollbar::default(),
                    autostart,
                    recorder: cx.focus_handle(),
                    recording: None,
                    tab: Tab::Selection,
                    preview: None,
                    busy: false,
                    message: None,
                }
            });
            let focus = entity.read(cx).recorder.clone();
            window.focus(&focus, cx);
            window.on_window_should_close(cx, |window, cx| {
                window.root::<Preferences>().flatten().is_none_or(|entity| {
                    entity.update(cx, |this, cx| {
                        if this.busy {
                            return false;
                        }
                        if this.dirty(cx) || this.editor.is_some() || this.rule_editor.is_some() {
                            this.closing = true;
                            this.recording = None;
                            cx.notify();
                            return false;
                        }
                        true
                    })
                })
            });
            entity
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
        if dictionary
            && !view.busy
            && !view.closing
            && view.rule_editor.is_none()
            && view.picker.is_none()
            && !view.choosing_provider
            && view.editor.is_none()
        {
            view.menu = None;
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
    closing: bool,
    app_icons: std::collections::HashMap<String, Option<Arc<RenderImage>>>,
    exclusions: bool,
    reveal: Option<EntityId>,
    anchor: Option<(EntityId, ScrollAnchor)>,
    confirm_copy: bool,
    rule_editor: Option<selection::RuleEditor>,
    picker: Option<selection::Picker>,
    notify: Option<async_channel::Sender<glosel_platform::Command>>,
    settings: Arc<Settings>,
    baseline: Option<String>,
    saved: Draft<String>,
    choosing_provider: bool,
    provider_scroll: ScrollHandle,
    editor: Option<editor::Editor>,
    menu: Option<(Entity<Field>, Point<Pixels>)>,
    keys: KeyChanges,
    builtin: [Entity<Field>; 2],
    statuses: std::collections::HashMap<String, translation::Status>,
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
    fn anchor_for(&self, key: EntityId) -> Option<ScrollAnchor> {
        self.anchor
            .as_ref()
            .filter(|(id, _)| *id == key)
            .map(|(_, anchor)| anchor.clone())
    }

    fn font_input(saved: &Draft<String>, cx: &mut Context<Self>) -> Entity<Field> {
        let font = Preferences::input(saved.appearance.font_family.clone(), "留空使用系统字体", cx);
        cx.observe(&font, |this: &mut Preferences, field, cx| {
            if let Some(value) = field.read(cx).value()
                && value != this.draft.appearance.font_family
                && !this.busy
                && this.preview.is_none()
            {
                this.draft.appearance.font_family = value.to_owned();
                crate::theme::preview(cx, this.window, &this.draft.appearance);
                cx.notify();
            }
        })
        .detach();
        font
    }
    fn fields(
        saved: &Draft<String>,
        builtin: &[Entity<Field>; 2],
        cx: &mut Context<Self>,
    ) -> Draft<Entity<Field>> {
        let mut draft = saved.map(|v| Self::input(v.clone(), "请输入", cx));
        // 共用同一个 ID 输入框，重命名服务时同步更新调用顺序。
        for (id, field) in saved.order.iter().zip(&mut draft.order) {
            if let Some(i) = saved.engines.iter().position(|e| e.id == *id) {
                *field = draft.engines[i].id.clone();
            } else if let Some(built) = builtin.iter().find(|b| b.read(cx).value() == Some(id)) {
                *field = built.clone();
            }
        }
        draft
    }

    fn input(value: String, placeholder: &'static str, cx: &mut Context<Self>) -> Entity<Field> {
        let field = Field::new(value, placeholder, cx);
        cx.observe(&field, |this, field, cx| {
            if this.draft.engines.iter().any(|e| {
                e.id == field || e.model == field || e.base_url == field || e.prompt == field
            }) {
                this.statuses.clear();
            }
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

    fn review(&mut self, explicit: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.recording = None;
        let Ok(draft) = self.read_draft(cx) else {
            self.message = Some(Warning("请先完成输入法选字".into()));
            cx.notify();
            return;
        };
        let changes = view::changes(&self.saved, &draft);
        if changes.count == 0 && self.keys.is_empty() && !explicit {
            return;
        }
        match draft.validate() {
            Ok(config) => {
                self.message = None;
                crate::theme::preview(cx, self.window, config.appearance());
                self.preview = Some(Arc::new(config));
                self.scrolls.remove("review-body");
                // 手写 TOML 的注释可能在编码时丢失，沿用原先的保存前提示。
                let comments = self.baseline.as_deref().is_some_and(|s| s.contains('#'));
                if !changes.review && self.keys.is_empty() && !explicit && !comments {
                    self.save(cx);
                }
            }
            Err(error) => {
                self.locate(&error);
            }
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.preview.clone().filter(|_| !self.busy) else {
            return;
        };
        let settings = self.settings.clone();
        let expected = self.baseline.clone();
        let keys = self.keys.clone();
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
                    settings.apply_with_keys(expected.as_deref(), &config, &keys, |target| {
                        target
                            .read()
                            .context("请在服务编辑窗口中填写新增服务的 API Key，原配置未修改")?;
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
                        for (id, change) in std::mem::take(&mut this.keys) {
                            this.statuses.insert(
                                id,
                                if change.value.is_some() {
                                    translation::Status::Ready
                                } else {
                                    translation::Status::Missing
                                },
                            );
                        }
                        if let Ok(saved) = this.read_draft(cx) {
                            this.saved = saved;
                        }
                        this.preview = None;
                        Success(
                            if this.notify.is_some() {
                                "已保存。划词图标开关已同步，其他配置重启后生效。"
                            } else {
                                "已保存。请重启常驻进程使配置生效。"
                            }
                            .to_owned(),
                        )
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
        let pending = self.keys.get(&id).cloned();
        self.test_service(config, id, pending, cx);
    }

    fn test_service(
        &mut self,
        config: Arc<Config>,
        id: String,
        pending: Option<KeyChange>,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = Some(Info(format!("正在测试 {id}…")));
        let tested = id.clone();
        cx.spawn(async move |this, cx| {
            let msg = cx
                .background_spawn(async move {
                    let started = std::time::Instant::now();
                    let result = Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(anyhow::Error::from)
                        .and_then(|rt| {
                            rt.block_on(services::connect(
                                &config,
                                &id,
                                |target| {
                                    if let Some(change) = pending {
                                        if &change.target != target {
                                            return Err(glosel_platform::CredentialError::Missing);
                                        }
                                        change
                                            .value
                                            .map(|v| v.to_string())
                                            .ok_or(glosel_platform::CredentialError::Missing)
                                    } else {
                                        target.read()
                                    }
                                },
                                Google::web,
                                Google::new,
                            ))
                        });
                    match result {
                        Ok(()) => Success(format!(
                            "{id} 连接测试通过，用时 {} ms",
                            started.elapsed().as_millis()
                        )),
                        Err(error) => {
                            let reason = if error.is::<glosel_platform::CredentialError>() {
                                "请在服务编辑窗口中填写或更新 API Key，未发送请求".to_owned()
                            } else {
                                error.to_string()
                            };
                            Error(format!(
                                "{id} 测试失败，用时 {} ms。{reason}",
                                started.elapsed().as_millis()
                            ))
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if this.editor.is_none() {
                    this.statuses.insert(
                        tested,
                        if matches!(msg, Success(_)) {
                            translation::Status::Passed
                        } else {
                            translation::Status::Failed
                        },
                    );
                }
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
            .child(inset(p).p_4().child(title(p,"首次安装 ECDICT"))
                .child(dictionary_update::CSV_HELP)
                .child(row().child(upstream).child(csv)))
            .child(inset(p).p_4().child(title(p,"安装或更新词库包"))
                .child("选择含 manifest.json 和 ecdict-p03.sqlite 的可信目录。已有托管词库时，请用更高版本的词库包更新。")
                .child(row().child(package))
                .child("安装不会改写收藏。安装后请重新选词查询。"))
            .child(inset(p).p_4().child(title(p,"离线英美音标（可选）"))
                .child("下载 en_UK.txt 和 en_US.txt 原文件，放在同一目录。安装后重启生效，仅补充 ECDICT 的单词音标。")
                .child(row().child(ipa_source).child(ipa)))
    }

    fn summary(&self, p: crate::theme::Palette, config: &Config, cx: &mut Context<Self>) -> Div {
        let (route, probe) = service_notice(config);
        let draft = config.draft();
        let permissions = inset(p)
            .child(title(p, "取词与权限"))
            .child(format!(
                "划词图标{}　模拟复制{}　允许复制外发 {} 条",
                yes(draft.icon),
                yes(draft.copy),
                config.upload_rule_count()
            ))
            .when(!draft.excluded.is_empty(), |panel| {
                panel.child(format!("隐藏图标　{}", draft.excluded.join("、")))
            })
            .children(draft.apps.iter().map(|app| {
                let adapter = match app.copy {
                    glosel_core::config::Adapter::Off => "",
                    glosel_core::config::Adapter::Vscode => " · VS Code",
                    glosel_core::config::Adapter::EdgePdf => " · Edge PDF",
                    glosel_core::config::Adapter::Edit => " · 原生 Edit",
                };
                div().text_color(p.muted).child(format!(
                    "{}　{}{adapter}",
                    app.path,
                    selection::summary(app)
                ))
            }))
            .children(
                self.saved
                    .apps
                    .iter()
                    .filter(|app| {
                        !draft
                            .apps
                            .iter()
                            .any(|new| new.path.eq_ignore_ascii_case(&app.path))
                    })
                    .map(|app| {
                        div()
                            .text_color(p.warn)
                            .child(format!("移除规则并恢复默认取词　{}", app.path))
                    }),
            );
        section(p)
            .when(
                self.baseline.as_deref().is_some_and(|s| s.contains('#')),
                |b| {
                    b.child(
                        div()
                            .text_color(p.warn)
                            .child("配置将按统一格式保存，原文件注释可能丢失。"),
                    )
                },
            )
            .when(!self.keys.is_empty(), |b| {
                b.child(
                    inset(p)
                        .child(title(p, "Windows 凭据管理器"))
                        .children(self.keys.iter().map(|(id, change)| {
                            let address = draft
                                .engines
                                .iter()
                                .find(|ai| ai.id == *id)
                                .map_or("Google Cloud", |ai| ai.base_url.as_str());
                            div().text_color(p.warn).child(format!(
                                "{id}　{address}　{}",
                                if change.value.is_some() {
                                    "写入或替换密钥"
                                } else {
                                    "清除密钥并停用服务"
                                }
                            ))
                        }))
                        .child("凭据由同一 Windows 账户的各版本共用。取消保存不会改动系统凭据。"),
                )
            })
            .child(title(p, "翻译服务与外发范围"))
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
            .child(permissions)
            .child(
                inset(p)
                    .child(title(p, "其他设置"))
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
                    .child(if draft.speech.free_dictionary {
                        "已开启联网词典录音，点击发音时可能请求在线服务。"
                    } else {
                        "词典录音已关闭。"
                    }),
            )
            .child("密钥仅写入 Windows 凭据管理器，不会写入配置文件。")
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
    div().flex().flex_col().gap_3().text_color(p.muted)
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

fn chevron(expanded: bool, p: crate::theme::Palette) -> Svg {
    (if expanded {
        ui::icons::DOWN
    } else {
        ui::icons::NEXT
    })
    .draw(p.secondary)
    .size(px(16.))
}
fn inset(p: crate::theme::Palette) -> Div {
    card(p).p_3().gap_2()
}

fn card(p: crate::theme::Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .rounded(px(9.))
        .bg(p.surface)
        .border_1()
        .border_color(p.divider)
        .text_color(p.text)
}

fn item(p: crate::theme::Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(p.divider)
}

fn add_button(p: crate::theme::Palette, id: &'static str, label: &'static str) -> Stateful<Div> {
    ui::action(p, id, label)
        .focusable()
        .tab_stop(true)
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .hover(move |s| s.bg(p.hover))
        .focus_visible(move |s| s.bg(p.highlight))
        .min_h(px(30.))
        .child(ui::icons::PLUS.draw(p.text).size(px(16.)))
        .child(label)
}

fn setting(
    p: crate::theme::Palette,
    name: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> Div {
    setting_row(p, name, help, control)
        .bg(p.surface)
        .border_1()
        .border_color(p.divider)
        .rounded(px(9.))
}
fn setting_row(
    p: crate::theme::Palette,
    name: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_none()
        .text_color(p.text)
        .px_4()
        .py_3()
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
                            .text_size(rems(0.85))
                            .line_height(rems(1.25))
                            .text_color(p.muted)
                            .child(help),
                    )
                }),
        )
        .child(control)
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
