//! 在用户进入资源页后异步核对词库，常规设置不触发数据库访问。
use super::*;
use crate::theme::Palette;
use dictionary_update::Resource;

#[derive(Default)]
pub(super) struct Resources {
    state: Option<[Resource; 2]>,
    revision: u64,
    pub installing: Option<Format>,
    pub retry: Option<Format>,
}

fn status(state: Option<&Resource>, p: Palette) -> Div {
    let (label, color) = match state {
        None => ("正在校验…", p.muted),
        Some(Resource::Missing) => ("未安装", p.muted),
        Some(Resource::Invalid) => ("校验失败", p.danger),
        Some(Resource::Ready { .. }) => ("已安装", p.success),
    };
    div().text_sm().text_color(color).child(label)
}

fn details(state: Option<&Resource>, p: Palette) -> Div {
    let mut bar = row().text_color(p.muted).text_sm().gap_4();
    match state {
        Some(Resource::Ready {
            version,
            entries,
            bytes,
        }) => {
            if let Some(v) = version {
                bar = bar.child(format!("版本  {v}"));
            }
            let size = if *bytes < 1024 * 1024 {
                format!("{:.1} KiB", *bytes as f64 / 1024.)
            } else {
                format!("{:.1} MiB", *bytes as f64 / 1048576.)
            };
            bar.child(format!("词条  {entries}"))
                .child(format!("大小  {size}"))
        }
        Some(Resource::Invalid) => bar
            .text_color(p.danger)
            .child("文件不完整、损坏或不可读，请核对目录权限和备份后重新校验。"),
        _ => bar,
    }
}

impl Preferences {
    pub(super) fn refresh_resources(&mut self, cx: &mut Context<Self>) {
        self.resources.revision += 1;
        let revision = self.resources.revision;
        self.resources.state = None;
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_spawn(async { dictionary_update::inspect() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.resources.revision == revision {
                    this.resources.state = Some(state);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn sample_word(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = Some(Info("正在离线查询 bilingual…".into()));
        cx.spawn(async move |this, cx| {
            let sample = cx
                .background_spawn(async { dictionary_update::sample() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = Some(match sample {
                    Ok(s) => Success(format!("bilingual　{s}")),
                    Err(_) => Warning("未能查到 bilingual，请确认词库包含此词并重新校验。".into()),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dictionary(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        if self.resources.revision == 0 {
            self.refresh_resources(cx);
        }
        let words = self.resources.state.as_ref().map(|d| &d[0]);
        let sounds = self.resources.state.as_ref().map(|d| &d[1]);
        let installed = matches!(words, Some(Resource::Ready { .. }));
        let ipa = matches!(sounds, Some(Resource::Ready { .. }));
        let install = |id: &'static str, label: &'static str, format: Format| {
            let active = self.resources.installing == Some(format);
            let label = if active {
                "正在处理…"
            } else if self.resources.retry == Some(format) {
                "重试安装"
            } else {
                label
            };
            primary(p, id, label)
                .when(self.busy, |b| b.opacity(0.55))
                .on_click(cx.listener(move |this, _, _, cx| this.install(format, cx)))
        };
        let source = |id: &'static str, url: &'static str| {
            button(p, id, "获取文件 ↗", false).on_click(cx.listener(move |this, _, _, cx| {
                if !this.busy {
                    cx.open_url(url);
                }
            }))
        };
        let tools = row()
            .child(
                button(p, "refresh-resources", "重新校验", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if !this.busy && this.resources.state.is_some() {
                            this.message = None;
                            this.refresh_resources(cx);
                        }
                    },
                )),
            )
            .child(
                button(p, "open-resource-dir", "打开词库目录", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if !this.busy && glosel_platform::open_dictionary_dir().is_err() {
                            this.message = Some(Error("无法打开词库目录，请检查权限。".into()));
                            cx.notify();
                        }
                    },
                )),
            );
        section(p)
            .child(row().justify_between().child(title(p,"本机资源")).child(tools))
            .child(inset(p).p_4().gap_3()
                .child(row().justify_between().child(title(p,"ECDICT 英汉词典")).child(status(words,p)))
                .when(words.is_some_and(|r|!matches!(r,Resource::Missing)),|b|b.child(details(words,p)))
                .child(div().text_color(p.muted).child(if installed{
                    "选择更高版本的词库包更新。新查询立即生效，不影响收藏。"
                }else{"可用指定版本的 ecdict.csv 建库，或选择包含 manifest.json 和 ecdict-p03.sqlite 的本机词库包目录。"}))
                .child(row()
                    .when(matches!(words,Some(Resource::Missing)),|b|b.child(install("csv","选择 CSV 建库",Format::Csv)))
                    .child(if installed {install("package","更新词库包",Format::Package)} else {install("package","安装词库包",Format::Package)})
                    .when(installed,|b|b.child(button(p,"sample-word","测试查词",false).on_click(cx.listener(|this,_,_,cx|this.sample_word(cx)))))
                    .when(!installed,|b|b.child(source("ecdict-source",dictionary_update::ECDICT_PAGE)))))
            .child(inset(p).p_4().gap_3()
                .child(row().justify_between().child(title(p,"英美音标库")).child(status(sounds,p)))
                .when(sounds.is_some_and(|r|!matches!(r,Resource::Missing)),|b|b.child(details(sounds,p)))
                .child(div().text_color(p.muted).child("补充 ECDICT 的单词音标。选择同时包含 en_UK.txt 和 en_US.txt 的目录，安装后重启生效。"))
                .child(row().child(install("ipa",if ipa{"更新音标库"}else{"安装音标库"},Format::Ipa)).child(source("ipa-source",glosel_engine::ipa::SOURCE))))
            .child(div().text_sm().child("仅使用可信的本机文件。安装独立生效，撤销设置不会回滚已安装的资源。"))
    }
}
