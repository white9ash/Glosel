//! 首次引导只在无参启动且配置确实不存在时显示。完成前不安装托盘和取词监听。
use super::{
    dictionary_update::{self, Format},
    query,
};
use crate::{settings::Settings, startup::RunMode};
use anyhow::{Context as _, Result};
use glosel_core::config::{Config, Provider};
use gpui::{prelude::*, *};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};
#[cfg(test)]
mod tests;

pub(super) fn needed(mode: &RunMode, config: Option<&Config>) -> bool {
    matches!(mode, RunMode::Resident) && config.is_none()
}

#[derive(Clone)]
struct Choices {
    provider: Provider,
    package: Option<(Format, PathBuf)>,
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
        install: impl FnOnce(Format, &Path) -> Result<()>,
        register: impl FnOnce() -> io::Result<()>,
    ) -> Result<Completed> {
        anyhow::ensure!(settings.load()?.is_none(), "配置已存在，请关闭引导后重启");
        if self.provider == Provider::GoogleCloud {
            check_cloud()?;
        }
        if let Some((format, path)) = &self.package {
            install(*format, path)
                .map_err(|error| anyhow::anyhow!("{error} 可重新选择或取消选择后跳过安装。"))?;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Availability {
    Checking,
    Ready,
    Missing,
    Broken,
}

impl Availability {
    fn detect(result: Result<()>) -> Self {
        match result {
            Ok(()) => Self::Ready,
            Err(e) if e.downcast_ref() == Some(&glosel_core::Failure::DictionaryMissing) => {
                Self::Missing
            }
            Err(_) => Self::Broken,
        }
    }

    fn hint(self, provider: Provider) -> &'static str {
        match self {
            Self::Checking => "正在检查本机词库。没有词库时，跳过安装将无法离线查词。",
            Self::Ready => "已检测到可用词库。跳过安装即可使用现有词库。",
            Self::Broken => "现有词库未通过检查。请修复或更新词库，避免查询失败。",
            Self::Missing if provider == Provider::Offline => {
                "跳过后暂时无法查词。可右击托盘图标，在「设置 → 词库」补装。"
            }
            Self::Missing => "跳过后无法离线查词，查询时可能向所选服务发送原文。",
        }
    }
}

struct Welcome {
    availability: Availability,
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
    let bounds = Bounds::centered(None, size(px(640.), px(620.)), cx);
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
            cx.new(|cx| {
                cx.spawn(async move |this, cx| {
                    let status = cx
                        .background_spawn(async { Availability::detect(query::check_dictionary()) })
                        .await;
                    let _ = this.update(cx, |this: &mut Welcome, cx| {
                        this.availability = status;
                        cx.notify();
                    });
                })
                .detach();
                Welcome {
                    availability: Availability::Checking,
                    settings: Arc::new(settings),
                    choices: Choices::default(),
                    busy: false,
                    error: None,
                    saved: None,
                    done: Some(done),
                }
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
    fn select_package(&mut self, format: Format, cx: &mut Context<Self>) {
        if self.busy || self.saved.is_some() {
            return;
        }
        let dialog = cx.prompt_for_paths(format.prompt());
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match selected {
                    Ok(Ok(Some(mut paths))) if !paths.is_empty() => {
                        this.choices.package = paths.pop().map(|path| (format, path));
                        this.error = None;
                    }
                    Ok(Ok(_)) => {}
                    _ => this.error = Some("无法选择词库".into()),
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
                        Format::install,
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
        .bg(if active { p.accent } else { p.tint })
        .text_color(if active { p.on_accent } else { p.accent })
        .hover(|s| s.opacity(0.85))
        .child(label)
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let provider = self.choices.provider;
        let detail = match provider {
            Provider::Offline => "仅查本地英文单词和短语，不联网。",
            Provider::GoogleWeb => {
                "本地未命中或未安装词库时，点击「T」或按 Alt + Q 可能将原文放入 Google 网页请求 URL。"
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
        let selected = self.choices.package.as_ref().map(|(format, _)| *format);
        let skipping = selected.is_none() && self.availability != Availability::Ready;
        let save_label = if self.busy {
            "处理中…"
        } else if self.saved.is_some() {
            "进入托盘"
        } else if skipping {
            "跳过安装并进入托盘"
        } else if selected.is_some() {
            "安装并进入托盘"
        } else {
            "保存并进入托盘"
        };
        let login_label = if self.choices.autostart {
            "✓ 已开启"
        } else {
            "已关闭"
        };
        let source_buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                control(p, "upstream", "打开 ECDICT 页面 ↗", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if !this.busy && this.saved.is_none() {
                            cx.open_url(dictionary_update::ECDICT_PAGE);
                        }
                    },
                )),
            )
            .children(
                [
                    ("csv", "选择 ecdict.csv", Format::Csv),
                    ("package", "选择词库包目录", Format::Package),
                ]
                .into_iter()
                .map(|(id, label, format)| {
                    control(p, id, label, selected == Some(format)).on_click(
                        cx.listener(move |this, _, _, cx| this.select_package(format, cx)),
                    )
                }),
            );
        let package = match &self.choices.package {
            Some((_, path)) => div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(format!("待安装 · {}", path.display())),
                )
                .child(control(p, "skip", "取消选择", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if !this.busy && this.saved.is_none() {
                            this.choices.package = None;
                            this.error = None;
                            cx.notify();
                        }
                    },
                ))),
            None => div()
                .text_color(p.muted)
                .child("已有词库包，请选含 manifest.json 和 ecdict-p03.sqlite 的目录。"),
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
                    .child("安装后，在记事本选中 bilingual，按 Alt + Q 查看「双语的」。")
                    .child(div().font_weight(FontWeight::BOLD).child("选择查询服务"))
                    .child(providers.opacity(if locked { 0.65 } else { 1. }))
                    .child(div().text_color(p.muted).child(detail))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("本机 ECDICT 词库"),
                    )
                    .child(div().text_color(p.muted).child(dictionary_update::CSV_HELP))
                    .child(source_buttons.opacity(if locked { 0.65 } else { 1. }))
                    .child(package)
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
            .bg(p.surface)
            .border_t_1()
            .border_color(p.border)
            .px_6()
            .py_4()
            .flex()
            .flex_col()
            .gap_2()
            .when(selected.is_none() && self.saved.is_none(), |footer| {
                footer.child(
                    div()
                        .text_color(if skipping { p.warn } else { p.muted })
                        .child(self.availability.hint(provider)),
                )
            })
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
                            "进入托盘后开始监听划词和快捷键。模拟复制默认关闭。"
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
                        control(p, "save", save_label, !skipping || locked)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.toolbar)
            .font_family(font)
            .text_color(p.text)
            .text_sm()
            .line_height(rems(1.4375))
            .child(body)
            .child(footer)
    }
}
