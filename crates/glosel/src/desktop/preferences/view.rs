//! 设置窗口固定导航和操作区。各页独立滚动，核对期间只展示冻结的草稿。
use super::*;
use crate::{theme::Palette, ui::icons};
use glosel_core::config::ConfigError;

const PAGES: [(Tab, &str, &str, icons::Icon); 8] = [
    (Tab::General, "general", "常规", icons::GEAR),
    (Tab::Selection, "selection", "取词与权限", icons::POINTER),
    (
        Tab::Translation,
        "translation",
        "翻译服务",
        icons::TRANSLATE,
    ),
    (Tab::Dictionary, "dictionary", "离线词库", icons::BOOK),
    (Tab::Speech, "speech", "发音与朗读", icons::SOUND),
    (Tab::Appearance, "appearance", "外观", icons::PALETTE),
    (Tab::Shortcuts, "shortcuts", "快捷键", icons::KEYBOARD),
    (Tab::About, "about", "关于", icons::INFO),
];

pub(super) struct Changes {
    pub count: usize,
    pub review: bool,
}

// 按用户能操作的项目计数。应用授权、服务范围或联网来源的变更仍需核对。
pub(super) fn changes(a: &Draft<String>, b: &Draft<String>) -> Changes {
    let sensitive = [
        a.excluded != b.excluded,
        a.apps != b.apps,
        a.copy != b.copy,
        a.vscode != b.vscode,
        a.order != b.order || a.engines != b.engines,
        a.fallback != b.fallback,
        a.speech.free_dictionary != b.speech.free_dictionary,
    ];
    let ordinary = [
        a.icon != b.icon,
        a.hotkeys.translate != b.hotkeys.translate,
        a.hotkeys.vocabulary != b.hotkeys.vocabulary,
        a.appearance.theme != b.appearance.theme,
        a.appearance.font_size != b.appearance.font_size,
        a.appearance.font_family != b.appearance.font_family,
        a.speech.piper != b.speech.piper,
    ];
    Changes {
        count: sensitive.into_iter().chain(ordinary).filter(|x| *x).count(),
        review: sensitive.contains(&true),
    }
}

impl Preferences {
    pub(super) fn dirty(&self, cx: &App) -> bool {
        !self.keys.is_empty() || !self.read_draft(cx).is_ok_and(|d| d == self.saved)
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.draft = Self::fields(&self.saved, &self.builtin, cx);
        self.font = Self::font_input(&self.saved, cx);
        self.size_input = Self::size_input(self.saved.appearance.font_size, cx);
        self.preview = None;
        self.recording = None;
        self.statuses.clear();
        self.vscode_status = None;
        self.keys.clear();
        self.menu = None;
        self.confirm_copy = false;
        self.exclusions = false;
        self.message = None;
        crate::theme::preview(cx, self.window, &self.saved.appearance);
        cx.notify();
    }

    pub(super) fn locate(&mut self, error: &ConfigError) {
        match *error {
            ConfigError::Path(n) | ConfigError::Permission(n) => {
                if let Some(rule) = self.draft.apps.get(n - 1) {
                    self.reveal = Some(rule.path.entity_id());
                }
            }
            ConfigError::Exclusion(n) => {
                self.exclusions = true;
                self.reveal = self
                    .draft
                    .excluded
                    .get(n - 1)
                    .map(|field| field.entity_id());
            }
            ConfigError::OpenAi(n, _) => {
                if let Some(engine) = self.draft.engines.get(n - 1) {
                    self.reveal = Some(engine.id.entity_id());
                }
            }
            _ => {}
        }
        self.tab = match error {
            ConfigError::Exclusion(_) | ConfigError::Path(_) | ConfigError::Permission(_) => {
                Tab::Selection
            }
            ConfigError::Appearance => Tab::Appearance,
            ConfigError::Shortcut | ConfigError::DuplicateShortcut => Tab::Shortcuts,
            _ => Tab::Translation,
        };
        self.message = Some(Error(match error {
            ConfigError::Exclusion(n) => format!("隐藏图标的应用第 {n} 项需要不重复的 .exe 文件名"),
            ConfigError::Path(n) => {
                format!("应用规则第 {n} 项需要不重复的 .exe 完整路径，请用「浏览」选择程序")
            }
            ConfigError::Permission(n) => {
                format!("应用规则第 {n} 项的复制方式与程序或取词权限不匹配")
            }
            ConfigError::OpenAi(_, reason) => format!(
                "请检查 AI 服务。{}",
                reason
                    .replace("system_prompt", "系统提示词")
                    .replace("base_url", "API 根地址")
                    .replace("model", "模型名")
                    .replace("id", "服务 ID")
            ),
            ConfigError::Appearance => {
                "请检查字体名称，去掉首尾空格，使用 12 至 20 px 的字号".into()
            }
            _ => error.to_string(),
        }));
    }

    fn navigation(
        &self,
        p: Palette,
        compact: bool,
        short: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("navigation")
            .role(Role::TabList)
            .aria_label("设置分类")
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .w(px(if compact { 60. } else { 184. }))
            .h_full()
            .overflow_y_scroll()
            .px_2()
            .py_3()
            .when(short, |b| b.gap(px(2.)).py(px(5.)))
            .border_r_1()
            .border_color(p.divider)
            .children(PAGES.map(|(tab, id, label, glyph)| {
                let selected = self.tab == tab;
                ui::action(p, id, label)
                    .role(Role::Tab)
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(true)
                    .min_h(px(44.))
                    .when(short, |b| b.min_h(px(33.)).py_0())
                    .text_base()
                    .gap_3()
                    .when(compact, |b| b.gap(px(8.)).pr_0())
                    .rounded_md()
                    .pl_0()
                    .when(tab == Tab::About, |b| b.mt_auto())
                    .when(selected, |b| b.bg(p.highlight).text_color(p.accent))
                    .hover(move |s| s.bg(if selected { p.highlight } else { p.hover }))
                    .focus_visible(move |s| s.bg(p.pressed))
                    .child(
                        div()
                            .w(px(3.))
                            .h(px(22.))
                            .rounded_full()
                            .when(selected, |b| b.bg(p.accent)),
                    )
                    .child(
                        glyph
                            .draw(if selected { p.accent } else { p.text })
                            .size(px(19.)),
                    )
                    .when(!compact, |b| b.child(label))
                    .when(compact, |b| {
                        b.tooltip(move |_, cx| cx.new(|_| ui::ActionHint(p, label.into())).into())
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy {
                            this.recording = None;
                            this.menu = None;
                            this.tab = tab;
                            this.message = None;
                            cx.notify();
                        }
                    }))
            }))
    }

    fn controls(&self, p: Palette, cx: &Context<Self>) -> Div {
        let count = self
            .read_draft(cx)
            .map_or(1, |d| changes(&self.saved, &d).count)
            + self.keys.len();
        let enabled = count > 0 && !self.busy;
        let reviewing = self.preview.is_some();
        let note = if count > 0 {
            format!("有 {count} 项未保存的更改")
        } else {
            match self.tab {
                Tab::Dictionary => "词库安装后立即生效，音标库需重启",
                Tab::General if !self.settings.portable() => "登录启动项立即生效",
                Tab::Selection if self.notify.is_some() => {
                    "图标和 VS Code 开关保存后生效，应用规则需重启"
                }
                _ => "配置保存后重启生效",
            }
            .into()
        };
        let back = if reviewing {
            "返回编辑"
        } else {
            "撤销更改"
        };
        let label = if reviewing { "确认保存" } else { "保存" };
        ui::window_footer(p)
            .py(px(10.))
            .pr_4()
            .child(
                row()
                    .text_color(if count > 0 { p.text } else { p.muted })
                    .when(count > 0, |r| {
                        r.child(div().size(px(9.)).rounded_full().bg(rgb(0xe69519)))
                    })
                    .child(note),
            )
            .child(
                row()
                    .child(
                        button(p, "undo", back, false)
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .text_color(p.text)
                            .when(!enabled && !reviewing, |b| {
                                b.bg(p.toolbar)
                                    .text_color(p.secondary)
                                    .border_color(p.divider)
                                    .cursor_default()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy {
                                    if reviewing {
                                        this.preview = None;
                                        this.message = None;
                                        cx.notify();
                                    } else if enabled {
                                        this.undo(cx);
                                    }
                                }
                            })),
                    )
                    .child(
                        primary(p, "save", label)
                            .min_w(px(92.))
                            .justify_center()
                            .when(!enabled, |b| {
                                b.bg(p.pressed).text_color(p.secondary).cursor_default()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if enabled {
                                    if reviewing {
                                        this.save(cx)
                                    } else {
                                        this.review(false, cx)
                                    }
                                }
                            })),
                    ),
            )
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.recording.is_some() {
            return self.record(event, window, cx);
        }
        let k = &event.keystroke;
        if !self.closing && self.fonts.is_some() {
            if k.key == "escape" {
                self.close_fonts(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if !self.closing && (self.picker.is_some() || self.rule_editor.is_some()) {
            if k.key == "escape" {
                self.close_app_dialog(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if !self.closing && (self.choosing_provider || self.editor.is_some() || self.menu.is_some())
        {
            if k.key == "escape" {
                self.cancel_editor(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if k.key == "escape" && (self.closing || self.preview.is_some()) {
            if self.closing {
                self.closing = false;
            } else {
                self.preview = None;
                self.message = None;
            }
            cx.notify();
        } else if !self.closing
            && k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.shift
            && k.key == "s"
        {
            if self.preview.is_none() {
                self.review(false, cx)
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let compact = window.viewport_size().width < px(800.)
            || window.viewport_size().width < window.rem_size() * 46.;
        let root = div()
            .id("settings")
            .role(Role::Group)
            .aria_label(match self.recording {
                Some(shortcuts::Binding::Book) => "正在录制生词本快捷键",
                Some(shortcuts::Binding::Translate) => "正在录制翻译快捷键",
                None => "Glosel 设置",
            })
            .track_focus(&self.recorder)
            .on_key_down(cx.listener(Self::keys))
            .size_full()
            .flex()
            .flex_col()
            .font_family(font)
            .bg(p.toolbar)
            .text_color(p.text)
            .text_sm()
            .line_height(rems(1.375))
            .child(ui::titlebar::bar(window, p, "设置", None, div()));
        if self.closing {
            return root.child(
                div().flex().flex_1().items_center().justify_center().child(
                    card(p)
                        .p_5()
                        .gap_3()
                        .max_w(px(460.))
                        .child(title(p, "放弃未保存的更改？"))
                        .child("关闭后将丢弃设置草稿。已安装的词库和已修改的登录启动项会保留。")
                        .child(
                            row()
                                .justify_end()
                                .child(
                                    button(p, "discard", "放弃并关闭", false)
                                        .text_color(p.danger)
                                        .on_click(cx.listener(|_, _, w, _| w.remove_window())),
                                )
                                .child(primary(p, "continue", "继续编辑").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.closing = false;
                                        cx.notify();
                                    },
                                ))),
                        ),
                ),
            );
        }
        if self.picker.is_some() || self.rule_editor.is_some() {
            self.load_icons(cx);
            if let Some(picker) = &self.picker {
                return root.child(self.pick_app(picker, p, window, cx));
            }
            if let Some(rule) = &self.rule_editor {
                return root.child(self.edit_rule(rule, p, window, cx));
            }
        }
        if let Some(fonts) = &self.fonts {
            return root.child(self.font_dialog(fonts, p, window, cx));
        }
        if self.choosing_provider {
            return root.child(self.providers(p, window, cx));
        }
        if let Some(editor) = &self.editor {
            return root.child(self.editor_dialog(editor, p, window, cx));
        }
        let editing = self.preview.is_none();
        let (_, id, label, _) = PAGES
            .iter()
            .copied()
            .find(|page| page.0 == self.tab)
            .unwrap_or(PAGES[1]);
        // 等待展开项完成布局后定位，避免根据行高估算滚动距离。
        self.anchor = self.reveal.take().map(|key| {
            let anchor = ScrollAnchor::for_handle(self.scrolls.entry(id).or_default().clone());
            anchor.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
            (key, anchor)
        });
        let (id, label, content) = if let Some(config) = &self.preview {
            ("review-body", "核对设置", self.summary(p, config, cx))
        } else {
            (
                id,
                label,
                match self.tab {
                    Tab::Shortcuts => self.shortcuts(p, cx),
                    Tab::General => self.general(p, cx),
                    Tab::Speech => self.speech(p, cx),
                    Tab::Appearance => self.appearance(p, window.appearance(), cx),
                    Tab::Selection => self.selection(p, cx),
                    Tab::Translation => self.translation(p, cx),
                    Tab::Dictionary => self.dictionary(p, cx),
                    Tab::About => section(p).child(
                        card(p)
                            .p_4()
                            .gap_3()
                            .child(title(p, glosel_core::release::PRODUCT))
                            .child("选中文字后点击划词图标或按翻译快捷键。左击托盘打开生词本。")
                            .child(row().child(
                                button(p, "version", "关于与检查更新", false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        let ok = if let Some(tx) = &this.notify {
                                            tx.try_send(glosel_platform::Command::About).is_ok()
                                        } else {
                                            std::env::current_exe()
                                                .and_then(|path| {
                                                    std::process::Command::new(path)
                                                        .arg("--about")
                                                        .spawn()
                                                })
                                                .is_ok()
                                        };
                                        if !ok {
                                            this.message = Some(Error("无法打开关于窗口".into()));
                                            cx.notify();
                                        }
                                    }),
                                ),
                            )),
                    ),
                },
            )
        };
        let scroll = self.scrolls.entry(id).or_default().clone();
        root.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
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
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(editing, |r| {
                    r.child(self.navigation(
                        p,
                        compact,
                        window.viewport_size().height < px(540.),
                        cx,
                    ))
                })
                .child(
                    self.scrollbar.attach(
                        div().relative().flex_1().min_w_0().h_full().child(
                            div()
                                .id(id)
                                .h_full()
                                .mr(px(12.))
                                .overflow_y_scroll()
                                .track_scroll(&scroll)
                                .child(
                                    div()
                                        .pl(px(26.))
                                        .pr(px(14.))
                                        .py_5()
                                        .child(
                                            div()
                                                .text_size(rems(1.45))
                                                .line_height(rems(2.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .mb_4()
                                                .child(label),
                                        )
                                        .child(content),
                                ),
                        ),
                        p,
                        &scroll,
                        cx,
                    ),
                ),
        )
        .when_some(self.message.clone(), |body, msg| {
            let (ink, bg, msg) = match msg {
                Success(m) => (p.success, p.tint, m),
                Error(m) => (p.danger, p.danger_bg, m),
                Info(m) => (p.accent, p.tint, m),
                Warning(m) => (p.warn, p.tint, m),
            };
            body.child(
                div()
                    .id("settings-message")
                    .max_h(rems(4.5))
                    .overflow_y_scroll()
                    .bg(bg)
                    .text_color(ink)
                    .px_4()
                    .py_1()
                    .child(msg),
            )
        })
        .child(self.controls(p, cx))
        .when_some(self.menu.clone(), |root, (field, position)| {
            root.child(self.service_menu(field, position, p, cx))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, changes};
    #[test]
    fn creating_an_enabled_service_counts_once() {
        let config = Config::parse("version=1").unwrap();
        let a = config.draft();
        let mut b = config.draft();
        b.engines.push(Default::default());
        b.order.push(String::new());
        let change = changes(&a, &b);
        assert_eq!(change.count, 1);
        assert!(change.review);
    }

    #[test]
    fn ordinary_changes_count_separately_and_authorizations_require_review() {
        let config = Config::parse("version=1").unwrap();
        let a = config.draft();
        let mut b = config.draft();
        assert_eq!(changes(&a, &b).count, 0);
        b.vscode = true;
        assert_eq!(changes(&a, &b).count, 1);
        assert!(changes(&a, &b).review);
        b.vscode = false;
        b.icon = !a.icon;
        b.appearance.font_size = 17;
        assert_eq!(changes(&a, &b).count, 2);
        assert!(!changes(&a, &b).review);
        b.order.push("google-web".into());
        assert!(changes(&a, &b).review);
        b.order.clear();
        b.copy = true;
        assert!(changes(&a, &b).review);
        b.copy = false;
        b.speech.free_dictionary = true;
        assert!(changes(&a, &b).review);
    }
}
