//! 首次引导只在无参启动且配置确实不存在时显示。完成前不安装托盘和取词监听。
use crate::{settings::Settings, startup::RunMode};
use anyhow::{Context as _, Result};
use glosel_core::config::{Config, Provider};
use gpui::{prelude::*, *};
use std::{io, path::PathBuf, sync::Arc};
#[cfg(test)]
mod tests;

pub(super) fn needed(mode: &RunMode, config: Option<&Config>) -> bool {
    matches!(mode, RunMode::Resident) && config.is_none()
}

#[derive(Clone)]
struct Choices {
    provider: Provider,
    package: Option<PathBuf>,
    autostart: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            provider: Provider::Offline,
            package: None,
            autostart: true,
        }
    }
}

struct Completed {
    config: Config,
    registration_failed: bool,
}

impl Choices {
    fn finish(
        &self,
        settings: &Settings,
        check_cloud: impl FnOnce() -> Result<()>,
        install: impl FnOnce(&str) -> Result<()>,
        register: impl FnOnce() -> io::Result<()>,
    ) -> Result<Completed> {
        anyhow::ensure!(settings.load()?.is_none(), "配置已存在，请关闭引导后重启");
        if self.provider == Provider::GoogleCloud {
            check_cloud()?;
        }
        if let Some(path) = &self.package {
            install(path.to_str().context("词库目录编码无效")?)
                .context("词库安装失败，请检查数据包或选择跳过")?;
        }
        // 原子创建也能拒绝检查之后才出现的配置。只有保存成功后才允许注册。
        let config = settings.create_profile(self.provider)?;
        let registration_failed = !settings.portable() && self.autostart && register().is_err();
        Ok(Completed {
            config,
            registration_failed,
        })
    }
}

struct Welcome {
    settings: Arc<Settings>,
    choices: Choices,
    busy: bool,
    error: Option<String>,
    saved: Option<Config>,
    done: Option<tokio::sync::oneshot::Sender<Config>>,
}

pub(super) fn show(
    cx: &mut App,
    settings: Settings,
    start: impl FnOnce(&mut App, Option<Config>) + 'static,
) {
    let (done, ready) = tokio::sync::oneshot::channel();
    let bounds = Bounds::centered(None, size(px(620.), px(560.)), cx);
    let opening = cx.open_window(
        WindowOptions {
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(510.), px(415.))),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title("开始使用 Glosel");
            window.activate_window();
            window.on_window_should_close(cx, |window, cx| {
                !window
                    .root::<Welcome>()
                    .flatten()
                    .is_some_and(|entity| entity.read(cx).busy)
            });
            cx.new(|_| Welcome {
                settings: Arc::new(settings),
                choices: Choices::default(),
                busy: false,
                error: None,
                saved: None,
                done: Some(done),
            })
        },
    );
    cx.spawn(async move |cx| {
        let Ok(window) = opening.await else {
            tracing::error!("无法打开首次引导");
            cx.update(|cx| cx.quit());
            return;
        };
        match ready.await {
            Ok(config) => {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                cx.update(|cx| start(cx, Some(config)));
            }
            Err(_) => cx.update(|cx| cx.quit()),
        }
    })
    .detach();
    cx.activate(true);
}

impl Welcome {
    fn select_package(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.saved.is_some() {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择包含 manifest.json 的 ECDICT 包目录".into()),
        });
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match selected {
                    Ok(Ok(Some(mut paths))) => {
                        this.choices.package = paths.pop();
                        this.error = None;
                    }
                    Ok(Ok(None)) => {}
                    _ => this.error = Some("无法选择词库目录".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn enter(&mut self, config: Config) {
        if let Some(tx) = self.done.take() {
            self.busy = true;
            let _ = tx.send(config);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(config) = self.saved.take() {
            self.enter(config);
            return;
        }
        let settings = self.settings.clone();
        let choices = self.choices.clone();
        self.busy = true;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    choices.finish(
                        &settings,
                        || {
                            let key = glosel_platform::google_api_key()
                                .context("请先在 Windows 凭据管理器添加 Google Cloud 凭据")?;
                            glosel_engine::Google::new(&key)
                                .context("请检查 Google Cloud 凭据格式")?;
                            Ok(())
                        },
                        |path| {
                            tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()?
                                .block_on(super::dictionary_update::run(path, false))
                        },
                        glosel_platform::enable_autostart,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Err(error) => this.error = Some(error.to_string()),
                    Ok(completed) if completed.registration_failed => {
                        this.saved = Some(completed.config);
                        this.error = Some(
                            "配置已保存，无法注册登录启动项。请检查权限或已有同名启动项。".into(),
                        );
                    }
                    Ok(completed) => this.enter(completed.config),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn control(
    p: crate::theme::Palette,
    id: &'static str,
    label: &'static str,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .px_3()
        .py_2()
        .rounded_md()
        .text_sm()
        .bg(if active { p.primary } else { p.tint })
        .text_color(if active { p.on_primary } else { p.accent })
        .hover(|s| s.opacity(0.85))
        .child(label)
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let provider = self.choices.provider;
        let detail = match provider {
            Provider::Offline => "仅查本地英语单词与短语，不联网。未安装词库时会提示安装。",
            Provider::GoogleWeb => {
                "本地未命中或未安装词库时，点击「译」或按 Alt + Q 可能将原文放入 Google 网页请求 URL。"
            }
            Provider::GoogleCloud => {
                "本地未命中或未安装词库时，允许将原文发给 Google Cloud，可能计费。请先添加 Windows 普通凭据 Glosel/GoogleTranslation/v2。"
            }
        };
        let locked = self.busy || self.saved.is_some();
        let providers = div().flex().flex_wrap().gap_2().children(
            [
                (Provider::Offline, "local", "仅本地词典"),
                (Provider::GoogleWeb, "web", "Google 网页翻译"),
                (Provider::GoogleCloud, "cloud", "Google Cloud"),
            ]
            .into_iter()
            .map(|(option, key, label)| {
                control(p, key, label, provider == option).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if !this.busy && this.saved.is_none() {
                            this.choices.provider = option;
                            this.error = None;
                            cx.notify();
                        }
                    },
                ))
            }),
        );
        let selected = self.choices.package.is_some();
        let save_label = if self.busy {
            "处理中…"
        } else if self.saved.is_some() {
            "进入托盘"
        } else {
            "保存并进入托盘"
        };
        let login_label = if self.choices.autostart {
            "✓ 已开启"
        } else {
            "已关闭"
        };
        let body = div()
            .id("welcome")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_6()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("开始使用 Glosel"),
                    )
                    .child("选中文字后，点击「译」或按 Alt + Q 查询。仅划词不会提交查询。")
                    .child(div().font_weight(FontWeight::BOLD).child("选择查询服务"))
                    .child(providers.opacity(if locked { 0.65 } else { 1. }))
                    .child(div().text_color(p.muted).child(detail))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("本机 ECDICT 词库"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                control(p, "skip", "跳过安装", !selected).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if !this.busy && this.saved.is_none() {
                                            this.choices.package = None;
                                            this.error = None;
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                            .child(
                                control(
                                    p,
                                    "package",
                                    if selected {
                                        "重新选择目录"
                                    } else {
                                        "选择本地包目录"
                                    },
                                    selected,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.select_package(cx))),
                            ),
                    )
                    .child(
                        div().text_color(p.muted).child(
                            self.choices
                                .package
                                .as_ref()
                                .map(|path| format!("保存时校验并安装 {}", path.display()))
                                .unwrap_or_else(|| {
                                    "可稍后在「设置 → 词库」安装。跳过会保留已有词库。".into()
                                }),
                        ),
                    )
                    .child(if self.settings.portable() {
                        div()
                            .text_color(p.muted)
                            .child("便携版将数据保存在程序旁的 GloselData 文件夹，不设置登录启动。")
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .border_t_1()
                            .border_color(p.border)
                            .pt_3()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child("登录 Windows 时自动启动"),
                            )
                            .child(
                                control(p, "autostart", login_label, self.choices.autostart)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.busy && this.saved.is_none() {
                                            this.choices.autostart = !this.choices.autostart;
                                            cx.notify();
                                        }
                                    })),
                            )
                    }),
            );
        // 主操作和错误提示固定在滚动区外，避免长目录挤走保存、取消入口。
        let footer = div()
            .flex_none()
            .bg(p.panel)
            .border_t_1()
            .border_color(p.border)
            .px_6()
            .py_4()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(self.error.clone(), |footer, error| {
                footer.child(div().text_color(p.danger).child(error))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_color(p.muted).text_xs().child(
                        if self.saved.is_some() {
                            "配置已保存，关闭窗口即可退出。"
                        } else {
                            "保存后开始监听划词和快捷键。模拟复制默认关闭。"
                        },
                    ))
                    .when(!locked, |row| {
                        row.child(control(p, "cancel", "取消", false).on_click(cx.listener(
                            |this, _, w, _| {
                                if !this.busy && this.saved.is_none() {
                                    w.remove_window();
                                }
                            },
                        )))
                    })
                    .child(
                        control(p, "save", save_label, true)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .font_family(font)
            .text_color(p.text)
            .text_sm()
            .line_height(rems(1.4375))
            .child(body)
            .child(footer)
    }
}
