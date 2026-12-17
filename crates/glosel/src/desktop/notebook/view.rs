//! 生词本左右分栏、操作菜单和分页。
use super::*;
use crate::{
    theme::Palette,
    ui::{button, search},
};
use glosel_core::vocabulary::Record;

#[derive(Clone, Copy)]
enum CopyPart {
    Original,
    Definition,
    Both,
}

impl CopyPart {
    fn text(self, record: &Record) -> String {
        match self {
            Self::Original => record.original.clone(),
            Self::Definition => record.definition.clone(),
            Self::Both => format!("{}\n{}", record.original, record.definition),
        }
    }
}

fn list_text(
    p: Palette,
    id: &'static str,
    text: &str,
    ranges: Vec<std::ops::Range<usize>>,
) -> InteractiveText {
    let styled = search::marked(text, ranges, p);
    let layout = styled.layout().clone();
    let full: SharedString = text.to_owned().into();
    InteractiveText::new(id, styled).tooltip(move |_, _, cx| {
        // 以 GPUI 排版后的省略结果为准，适应用户字体、缩放与分栏宽度。
        (layout.text() != full.as_ref()).then(|| cx.new(|_| ui::ActionHint(p, full.clone())).into())
    })
}

pub(super) fn date_label(item: &Item) -> &str {
    match &item.local {
        Some((_, 0)) => "今天",
        Some((_, 1)) => "昨天",
        Some((date, _)) => date.get(..10).unwrap_or(date),
        None => item.utc.get(..10).unwrap_or(&item.utc),
    }
}

fn preview<'a>(definition: &'a str, query: &str) -> &'a str {
    let text = definition.trim_start();
    if !query.is_empty() {
        let term = query.to_ascii_lowercase();
        if let Some(line) = text
            .lines()
            .find(|line| line.to_ascii_lowercase().contains(&term))
        {
            return line;
        }
    }
    text.lines().next().unwrap_or_default()
}

fn delete_button(p: Palette, confirm: bool) -> Stateful<Div> {
    let label = if confirm {
        "确认删除"
    } else {
        "删除词条"
    };
    ui::action_icon(p, "delete", ui::symbol("\u{e74d}"), label)
        .text_color(p.danger)
        .hover(move |s| s.bg(p.danger_bg))
        .child(label)
}

fn column(width: Pixels) -> Div {
    div().w(width).flex_none()
}

impl Notebook {
    fn filters(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let oldest = self.results.order == Order::Oldest;
        let tabs = [
            ("all-items", "全部", None),
            ("words", "单词", Some(EntryKind::Word)),
            ("phrases", "短语", Some(EntryKind::Phrase)),
        ];
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(div().flex().px_3().pt_3().pb_1().child(self.search.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_2()
                    .border_b_1()
                    .border_color(p.divider)
                    .children(tabs.into_iter().map(|(id, name, kind)| {
                        let active = self.results.kind == kind;
                        ui::action(p, id, name)
                            .aria_toggled(active.into())
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |s| s.bg(p.highlight))
                            .justify_center()
                            .rounded_none()
                            .py_2()
                            .px_1()
                            .flex_1()
                            .text_sm()
                            .border_b_2()
                            .border_color(if active { p.accent } else { p.surface })
                            .when(active, |tab| {
                                tab.text_color(p.accent).font_weight(FontWeight::SEMIBOLD)
                            })
                            .hover(move |tab| tab.bg(p.hover))
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.results.kind != kind {
                                    this.filter(kind, this.results.order, cx);
                                }
                            }))
                    }))
                    .child(
                        ui::toolbar_button(
                            p,
                            "order",
                            if oldest { "\u{e74a}" } else { "\u{e74b}" },
                            if oldest {
                                "最早优先，切换为最新优先"
                            } else {
                                "最新优先，切换为最早优先"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let next = match this.results.order {
                                Order::Newest => Order::Oldest,
                                Order::Oldest => Order::Newest,
                            };
                            this.filter(this.results.kind, next, cx);
                        })),
                    ),
            )
    }

    fn empty(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_1().min_w_0().min_h_0();

        body.p_4()
            .flex_col()
            .gap_3()
            .justify_center()
            .items_center()
            .text_color(p.muted)
            .when(
                !self.results.loading && self.results.error.is_none(),
                |body| {
                    let glyph = if self.results.query.is_empty() && self.results.kind.is_none() {
                        "\u{e734}"
                    } else {
                        "\u{e721}"
                    };
                    body.child(
                        ui::symbol(glyph)
                            .text_size(rems(1.75))
                            .line_height(rems(2.))
                            .text_color(p.mark),
                    )
                },
            )
            .child(
                div()
                    .text_base()
                    .text_color(p.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.results.empty_label()),
            )
            .when(
                !self.results.loading && self.results.error.is_none(),
                |body| {
                    if self.results.query.is_empty() && self.results.kind.is_none() {
                        body.child(
                            "选中英文单词或短语，点击本地词典弹窗中的空心星，即可在这里复习。",
                        )
                    } else {
                        body.child("试试其他关键词或词条类型。").child(
                            button(p, "all", "查看全部收藏").on_click(cx.listener(
                                |this, _, window, cx| {
                                    if this.busy() {
                                        return;
                                    }
                                    this.results.kind = None;
                                    this.search.update(cx, |field, cx| field.clear(window, cx));
                                },
                            )),
                        )
                    }
                },
            )
    }

    fn sidebar(&self, width: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        let generation = self.results.generation;
        let query = &self.results.display_query;
        let list = div()
            .id("items")
            .role(Role::ListBox)
            .aria_label("收藏列表")
            .flex_1()
            .min_h_0()
            .ml(px(8.))
            .mr(px(12.))
            .overflow_y_scroll()
            .track_scroll(&self.list)
            .children(
                self.results
                    .page
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, row)| {
                        let id = row.saved.id;
                        let selected = self.results.selected == Some(id);
                        let record = &row.saved.record;
                        let label = record
                            .original
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ");
                        let meaning = preview(&record.definition, query);
                        let date = date_label(row);
                        let group =
                            index == 0 || date != date_label(&self.results.page.items[index - 1]);
                        // 分组标题归入首行，滚动句柄的下标始终等于词条下标。
                        let next = self.results.page.items.get(index + 1);
                        let divider = !selected
                            && next.is_some_and(|next| {
                                date_label(next) == date
                                    && Some(next.saved.id) != self.results.selected
                            });
                        div()
                            .when(group, |item| {
                                item.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px(px(12.))
                                        .pt(px(if index == 0 { 10. } else { 16. }))
                                        .pb_1()
                                        .text_color(p.secondary)
                                        .text_xs()
                                        .line_height(rems(1.125))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(date.to_owned()),
                                        )
                                        .child(row.day_count.to_string()),
                                )
                            })
                            .child(
                                div()
                                    .id(("word", id as u64))
                                    .role(Role::ListBoxOption)
                                    .aria_label(label.clone())
                                    .aria_selected(selected)
                                    .relative()
                                    .rounded(px(6.))
                                    .px(px(12.))
                                    .py_2()
                                    .cursor_pointer()
                                    .when(selected, |row| {
                                        row.bg(p.tint).text_color(p.accent).child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .top(relative(0.25))
                                                .w(px(3.))
                                                .h(relative(0.5))
                                                .rounded_full()
                                                .bg(p.accent),
                                        )
                                    })
                                    .when(!selected, |row| {
                                        row.hover(move |s| s.bg(p.hover.opacity(0.65)))
                                    })
                                    .active(move |s| s.bg(p.pressed))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(rems(0.9375))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(list_text(
                                                p,
                                                "original",
                                                &label,
                                                search::original(&label, query),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .mt(px(2.))
                                            .text_size(rems(0.8125))
                                            .line_height(rems(1.25))
                                            .text_color(p.secondary)
                                            .truncate()
                                            .child(list_text(
                                                p,
                                                "preview",
                                                meaning,
                                                search::literal(meaning, query),
                                            )),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.busy()
                                            && !this.results.loading
                                            && this.results.generation == generation
                                        {
                                            this.select(index, cx);
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .mx(px(12.))
                                    .my(px(1.))
                                    .h(px(1.))
                                    .when(divider, |line| line.bg(p.divider.opacity(0.55))),
                            )
                    }),
            );

        let sidebar = column(width)
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .child(self.filters(p, cx))
            .child(list);
        self.scrollbar.attach(sidebar, p, &self.list, cx)
    }

    fn menu(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .top_full()
            .right_0()
            .mt_1()
            .p_1()
            .flex()
            .flex_col()
            .bg(p.surface)
            .shadow_md()
            .rounded(px(6.))
            .border_1()
            .border_color(p.divider)
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.results.menu = None;
                cx.notify();
            }))
    }

    fn copy_item(&mut self, generation: u64, id: i64, part: CopyPart, cx: &mut Context<Self>) {
        if self.results.generation != generation
            || self.results.menu != Some(Menu::More)
            || self.busy()
        {
            return;
        }
        let Some(item) = self.results.current().filter(|it| it.saved.id == id) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(part.text(&item.saved.record)));
        self.results.menu = None;
        self.detail.update(cx, |popup, cx| popup.copy_success(cx));
        cx.notify();
    }

    fn controls(&self, id: i64, word: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let generation = self.results.generation;
        let confirm = self.results.menu == Some(Menu::Confirm(id));
        let open = self.results.menu == Some(Menu::More) || confirm;
        let remove = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
            if this.results.generation == generation
                && confirm == (this.results.menu == Some(Menu::Confirm(id)))
            {
                this.delete(id, cx);
            }
        });
        div()
            .relative()
            .flex()
            .items_center()
            .flex_none()
            .gap_1()
            .child(
                ui::toolbar_button(p, "star", "\u{e735}", "取消收藏")
                    .text_color(p.accent)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.results.generation == generation
                            && !this.busy()
                            && this
                                .results
                                .current()
                                .is_some_and(|item| item.saved.id == id)
                        {
                            this.results.menu = Some(Menu::Confirm(id));
                            cx.notify();
                        }
                    })),
            )
            .child(
                ui::toolbar_button(p, "more", "\u{e712}", "更多操作")
                    .aria_toggled(open.into())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if !this.busy()
                                && this
                                    .results
                                    .current()
                                    .is_some_and(|item| item.saved.id == id)
                            {
                                this.results.menu = (!open).then_some(Menu::More);
                                cx.notify();
                            }
                        }),
                    ),
            )
            .when(open, |bar| {
                bar.child(deferred(
                    self.menu(p, cx)
                        .w(rems(11.))
                        .when(!confirm, |menu| {
                            let options = [
                                (
                                    "copy-original",
                                    if word { "复制单词" } else { "复制短语" },
                                    CopyPart::Original,
                                ),
                                ("copy-definition", "复制释义", CopyPart::Definition),
                                (
                                    "copy-both",
                                    if word {
                                        "复制单词及释义"
                                    } else {
                                        "复制短语及释义"
                                    },
                                    CopyPart::Both,
                                ),
                            ];
                            menu.children(options.into_iter().map(|(key, label, part)| {
                                button(p, key, label).on_click(cx.listener(
                                    move |this, _, _, cx| this.copy_item(generation, id, part, cx),
                                ))
                            }))
                            .child(div().my_1().h(px(1.)).bg(p.divider))
                        })
                        .when(confirm, |menu| {
                            menu.child(button(p, "cancel", "取消").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.results.menu = None;
                                    cx.notify();
                                },
                            )))
                        })
                        .child(delete_button(p, confirm).on_click(remove)),
                ))
            })
    }

    fn panel(&self, width: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.sidebar(width, p, cx));
        let body = body
            .child(self.details(p, cx))
            .child(self.divider(width, p, cx));
        self.track_divider(body, cx)
    }

    fn details(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(item) = self.results.visible() else {
            if self.results.loading && !self.results.slow {
                return div().flex_1();
            }
            return self.empty(p, cx);
        };
        let record = &item.saved.record;
        let id = item.saved.id;
        // 超长原文独立滚动，仍给释义和操作留出空间。
        let word = record.kind == EntryKind::Word;
        let original = record.original.trim();
        let title = div()
            .id(("title", id as u64))
            .flex_1()
            .min_w_0()
            .max_h(rems(5.))
            .overflow_y_scroll()
            .child(
                ui::title_style(p, word)
                    .child(search::marked(
                        original,
                        search::original(original, &self.results.display_query),
                        p,
                    ))
                    .text_size(rems(if word { 1.75 } else { 1.375 }))
                    .line_height(rems(if word { 2.25 } else { 1.875 })),
            );
        let header = div()
            .flex()
            .flex_none()
            .items_start()
            .pl(px(24.))
            .pr(px(16.))
            .pt(px(20.))
            .gap_2()
            .child(title)
            .child(self.controls(id, word, p, cx).mt(px(3.)));
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex_1().min_h_0().child(self.detail.clone()))
            .when(self.results.loading, |pane| {
                pane.child(div().absolute().inset_0().occlude())
            })
    }

    fn header(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.results.menu == Some(Menu::Export);
        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .text_sm()
            .text_color(p.secondary);
        let count = if self.results.query.is_empty() && self.results.kind.is_none() {
            format!("{} 个词条", self.results.page.count)
        } else {
            format!("匹配 {} 个词条", self.results.page.count)
        };
        let title = ui::brand(title, p, None).when(
            !self.results.slow
                && (self.results.error.is_none() || self.results.current().is_some()),
            |title| {
                title.child(
                    div()
                        .border_l_1()
                        .border_color(p.divider)
                        .pl_3()
                        .child(count),
                )
            },
        );
        let actions = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                ui::action_button(p, "import", "\u{e896}", "导入")
                    .on_click(cx.listener(|this, _, _, cx| this.exchange(None, cx))),
            )
            .child(
                div()
                    .relative()
                    .child(
                        ui::action_button(p, "export", "\u{e898}", "导出全部")
                            .child(ui::symbol("\u{e70d}"))
                            .aria_toggled(open.into())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if !this.busy() {
                                        this.results.menu = (!open).then_some(Menu::Export);
                                        cx.notify();
                                    }
                                }),
                            ),
                    )
                    .when(open, |anchor| {
                        anchor.child(deferred(
                            self.menu(p, cx).w(rems(10.)).children(
                                [
                                    ("csv", "导出全部 CSV", "glosel.csv"),
                                    ("json", "导出全部 JSON", "glosel.json"),
                                ]
                                .into_iter()
                                .map(|(id, label, name)| {
                                    button(p, id, label).on_click(cx.listener(
                                        move |this, _, _, cx| this.exchange(Some(name), cx),
                                    ))
                                }),
                            ),
                        ))
                    }),
            )
            .child(
                ui::toolbar_button(p, "refresh", "\u{e72c}", "刷新")
                    .on_click(cx.listener(|this, _, _, cx| this.load(this.results.page.index, cx))),
            );
        ui::header(p)
            .pl(px(20.))
            .pr(px(12.))
            .py(px(6.))
            .bg(p.toolbar)
            .justify_between()
            .child(title)
            .child(actions)
    }

    fn footer(&self, width: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        let page = &self.results.page;
        let pages = page.count.div_ceil(PAGE_SIZE);
        let index = page.index;
        let arrow = |id, icon, label, target: Option<u64>| {
            let button = ui::toolbar_button(p, id, icon, label);
            match target {
                Some(target) if !self.results.loading => {
                    button.on_click(cx.listener(move |this, _, _, cx| this.load(target, cx)))
                }
                _ => button.opacity(0.35).cursor_default(),
            }
        };
        let navigation = column(width)
            .flex()
            .justify_center()
            .items_center()
            .gap_2()
            .when(pages > 0, |bar| {
                bar.child(arrow(
                    "previous",
                    "\u{e76b}",
                    "上一页",
                    index.checked_sub(1),
                ))
                .child(div().min_w(rems(3.)).text_center().child(format!(
                    "{} / {}",
                    index + 1,
                    pages
                )))
                .child(arrow(
                    "next",
                    "\u{e76c}",
                    "下一页",
                    (index + 1 < pages).then_some(index + 1),
                ))
            });
        ui::window_footer(p)
            .pl_0()
            .pr(px(24.))
            .text_color(p.secondary)
            .text_xs()
            .min_h(rems(2.25))
            .child(navigation)
            .when(self.results.visible().is_some(), |bar| {
                bar.child(if self.deleting {
                    "正在删除…"
                } else {
                    "↑ ↓  切换"
                })
            })
    }
}

impl Render for Notebook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let width = self.split.width(window);
        div()
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .font_family(font)
            .text_sm()
            .text_color(p.text)
            .line_height(rems(1.375))
            .when_some(
                cx.try_global::<crate::desktop::perf::Controls>(),
                |body, controls| {
                    use glosel_platform::Command;
                    body.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .mb_2()
                            .child("离线验收")
                            .children(
                                [
                                    (
                                        "settings",
                                        "设置",
                                        (|| Command::Preferences) as fn() -> Command,
                                    ),
                                    // 复用托盘中键命令，核对解压和移动后实际打开的目录。
                                    ("data-dir", "数据目录", || Command::OpenConfig),
                                    ("sample", "流式样例", || Command::Demo),
                                    ("english", "英文样例", || Command::EnglishDemo),
                                    ("long", "长文样例", || Command::LongDemo),
                                    ("quit", "退出验收", || Command::Quit),
                                ]
                                .into_iter()
                                .map(|(id, label, command)| {
                                    let tx = controls.0.clone();
                                    button(p, id, label).on_click(move |_, _, _| {
                                        let _ = tx.try_send(command());
                                    })
                                }),
                            ),
                    )
                },
            )
            .child(self.header(p, cx))
            .when_some(self.results.error.as_ref(), |body, e| {
                body.child(
                    div()
                        .px_4()
                        .py_1()
                        .bg(p.danger_bg)
                        .text_color(p.danger)
                        .child(e.to_string()),
                )
            })
            .when_some(self.notice.clone(), |body, text| {
                body.child(
                    div()
                        .px_4()
                        .py_1()
                        .bg(p.tint)
                        .text_color(p.muted)
                        .child(text),
                )
            })
            .child(self.panel(width, p, cx))
            .child(self.footer(width, p, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{CopyPart, EntryKind, Palette, Record, WindowAppearance, delete_button};
    use glosel_core::config::Theme;

    #[test]
    fn copy_options_preserve_snapshot_spacing_and_line_breaks() {
        let record = Record {
            kind: EntryKind::Phrase,
            original: "Take  into account".into(),
            definition: "考虑，顾及\n第二行📚".into(),
            source: glosel_core::vocabulary::Source::User,
            created_at_ms: 0,
        };
        assert_eq!(CopyPart::Original.text(&record), record.original);
        assert_eq!(CopyPart::Definition.text(&record), record.definition);
        assert_eq!(
            CopyPart::Both.text(&record),
            "Take  into account\n考虑，顾及\n第二行📚"
        );
    }

    #[test]
    fn delete_menu_builds_both_steps_without_duplicate_hover_styles() {
        // GPUI 在调试构建中禁止同一元素重复注册悬停样式。
        let p = Palette::new(Theme::Light, WindowAppearance::Light);
        for confirm in [false, true] {
            let _button = delete_button(p, confirm);
        }
    }
}
