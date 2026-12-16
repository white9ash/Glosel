//! 可独立打开的生词本。检索和删除都经同一个 SQLite 工作线程执行。
use super::field::{Field, Submitted};
use crate::{
    popup::Popup,
    ui::{self, button},
};

#[cfg(test)]
mod tests {
    use super::Results;
    use glosel_core::vocabulary::{Item, Page, Record, SavedRecord, VocabularyError};

    #[test]
    fn details_and_delete_target_stay_hidden_until_the_latest_page_arrives() {
        let page = || Page {
            count: 1,
            index: 0,
            items: vec![Item {
                saved: SavedRecord {
                    id: 7,
                    record: Record::from_entry(
                        &crate::popup::sample_entry("跑"),
                        std::time::UNIX_EPOCH,
                    )
                    .unwrap(),
                },
                local: None,
                utc: "1970-01-01 00:00:00".into(),
            }],
        };
        let mut state = Results::default();
        let first = state.begin();
        assert!(state.finish(first, Ok(page())));
        assert_eq!(state.current().map(|item| item.saved.id), Some(7));
        state.confirm = Some(7);
        let refresh = state.begin();
        assert!(state.current().is_none());
        assert!(state.confirm.is_none());
        assert!(!state.finish(first, Ok(page())));
        assert!(state.current().is_none());
        assert!(state.finish(refresh, Ok(page())));
        assert_eq!(state.current().map(|item| item.saved.id), Some(7));
        assert!(state.confirm.is_none());
    }

    #[test]
    fn b15_late_search_and_errors_cannot_replace_the_latest_filter() {
        let mut state = Results::default();
        let empty = state.empty_label();
        let first = state.begin();
        state.query = "双语".into();
        let latest = state.begin();
        assert!(state.finish(latest, Ok(Page::default())));
        assert_ne!(state.empty_label(), empty);
        assert!(!state.finish(first, Err(VocabularyError::Busy)));
        assert!(state.error.is_none());
        assert!(state.current().is_none());
        state.confirm = Some(8);
        let generation = state.begin();
        assert!(state.confirm.is_none());
        assert!(state.finish(generation, Err(VocabularyError::Busy)));
        assert!(state.error.is_some());
    }
}

use anyhow::Result;
use glosel_core::{
    RequestId, Session,
    dictionary::EntryKind,
    vocabulary::{Item, Order, PAGE_SIZE, Page, Vocabulary, VocabularyError},
};
use gpui::{prelude::*, *};

use std::sync::Arc;

pub(super) fn run() -> Result<()> {
    let (appearance, speech) = crate::settings::Settings::standard()?
        .load()
        .ok()
        .flatten()
        .map(|config| (config.appearance().clone(), config.speech()))
        .unwrap_or_default();
    let book = open_book()?;
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            crate::theme::install(cx, &appearance);
            cx.set_global(crate::speech_worker::Settings(speech));
            let opening = open_window(book, cx);
            cx.spawn(async move |cx| {
                if opening.await.is_err() {
                    tracing::error!("无法打开生词本窗口");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
    Ok(())
}

fn open_book() -> Result<Vocabulary> {
    let directory = glosel_platform::config_dir()?;
    Ok(tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(Vocabulary::open(directory))?)
}

fn open_window(book: Vocabulary, cx: &mut App) -> Task<Result<WindowHandle<Notebook>>> {
    let bounds = Bounds::centered(None, size(px(840.), px(560.)), cx);
    cx.open_window(
        WindowOptions {
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(410.))),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title("生词本 · Glosel");
            window.activate_window();
            let entity = cx.new(|cx| Notebook::new(book, cx));
            let focus = entity.read(cx).search.read(cx).focus.clone();
            window.focus(&focus, cx);
            window.on_window_should_close(cx, |window, cx| {
                !window
                    .root::<Notebook>()
                    .flatten()
                    .is_some_and(|entity| entity.read(cx).busy())
            });
            entity
        },
    )
}

pub(super) async fn show(
    current: &mut Option<WindowHandle<Notebook>>,
    cx: &mut AsyncApp,
) -> Result<()> {
    if let Some(window) = current
        && window
            .update(cx, |view, window, cx| {
                window.activate_window();
                if !view.busy() && view.results.confirm.is_none() {
                    view.load(0, cx);
                }
            })
            .is_ok()
    {
        return Ok(());
    }
    let book = cx
        .background_executor()
        .spawn(async { open_book() })
        .await?;
    *current = Some(cx.update(|cx| open_window(book, cx)).await?);
    cx.update(|cx| cx.activate(true));
    Ok(())
}

#[derive(Default)]
struct Results {
    page: Page,
    query: String,
    order: Order,
    selected: Option<i64>,
    confirm: Option<i64>,
    generation: u64,
    loading: bool,
    error: Option<VocabularyError>,
}

impl Results {
    fn begin(&mut self) -> u64 {
        self.generation += 1;
        self.loading = true;
        self.confirm = None;
        self.error = None;
        self.generation
    }

    fn finish(&mut self, generation: u64, page: Result<Page, VocabularyError>) -> bool {
        if self.generation != generation {
            return false;
        }
        self.loading = false;
        match page {
            Ok(page) => {
                self.page = page;
                if self.current().is_none() {
                    self.selected = self.page.items.first().map(|item| item.saved.id);
                }
            }
            Err(error) => {
                self.error = Some(error);
                self.page = Page::default();
                self.selected = None;
            }
        }
        true
    }

    // 详情与底栏共用当前记录，刷新期间隐藏旧内容和对应的删除入口。
    fn current(&self) -> Option<&Item> {
        if self.loading {
            return None;
        }
        self.page
            .items
            .iter()
            .find(|item| Some(item.saved.id) == self.selected)
    }

    fn position(&self) -> Option<usize> {
        self.page
            .items
            .iter()
            .position(|item| Some(item.saved.id) == self.selected)
    }

    fn empty_label(&self) -> &'static str {
        if self.loading {
            "正在读取…"
        } else if self.error.is_some() {
            "读取失败，请刷新重试"
        } else if self.query.is_empty() {
            "还没有收藏"
        } else {
            "没有匹配的词条"
        }
    }
}

pub(super) struct Notebook {
    book: Arc<Vocabulary>,
    search: Entity<Field>,
    results: Results,
    pending: Option<Task<()>>,
    typed: Option<String>,
    export_open: bool,
    deleting: bool,
    exchanging: bool,
    notice: Option<String>,
    list: ScrollHandle,
    scrollbar: ui::Scrollbar,
    detail: Entity<Popup>,
    session: Session,
    words: async_channel::Sender<(RequestId, String)>,
}

impl Notebook {
    fn new(book: Vocabulary, cx: &mut Context<Self>) -> Self {
        let search = Field::search(cx);
        cx.subscribe(&search, |this, _, _: &Submitted, cx| this.submit(cx))
            .detach();
        cx.observe(&search, |this, field, cx| {
            let value = field.read(cx).value().map(|s| s.trim().to_owned());
            if this.typed != value {
                this.typed = value;
                this.results.confirm = None;
                this.schedule(cx);
                cx.notify();
            }
        })
        .detach();
        let detail = cx.new(|_| Popup::default());
        let words = Self::word_worker(detail.downgrade(), cx);
        let mut this = Self {
            book: Arc::new(book),
            search,
            results: Results::default(),
            pending: None,
            typed: Some(String::new()),
            export_open: false,
            deleting: false,
            exchanging: false,
            notice: None,
            list: ScrollHandle::new(),
            scrollbar: ui::Scrollbar::default(),
            detail,
            words,
            session: Session::default(),
        };
        this.load(0, cx);
        this
    }

    // 队列只保留最新的待查单词。读库失败时仍展示收藏，并保留系统发音和复制。
    fn word_worker(
        detail: WeakEntity<Popup>,
        cx: &mut Context<Self>,
    ) -> async_channel::Sender<(RequestId, String)> {
        let (tx, rx) = async_channel::bounded::<(RequestId, String)>(1);
        let (reply, results) = async_channel::bounded(1);
        let worker = std::thread::Builder::new()
            .name("notebook-dictionary".into())
            .spawn(move || {
                let resolve = super::query::saved_words();
                while let Ok((id, original)) = rx.recv_blocking() {
                    if let Some(entry) = resolve(original)
                        && reply.force_send((id, entry)).is_err()
                    {
                        break;
                    }
                }
            });
        if worker.is_err() {
            tracing::warn!("无法启动生词本音标查询线程");
        }
        cx.spawn(async move |_, cx| {
            while let Ok((id, entry)) = results.recv().await {
                if detail
                    .update(cx, |view, cx| {
                        if view.supplement_saved(id, *entry) {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        tx
    }

    fn show_detail(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.results.current() else {
            return;
        };
        let id = self.session.begin();
        self.detail.update(cx, |view, cx| {
            view.show_saved(id, item);
            cx.notify();
        });
        let record = &item.saved.record;
        if record.kind == EntryKind::Word {
            let _ = self.words.force_send((id, record.original.clone()));
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.deleting || self.exchanging
    }

    fn exchange(&mut self, suggested: Option<&'static str>, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.results.confirm = None;
        self.export_open = false;
        self.results.error = None;
        self.exchanging = true;
        self.notice = Some("正在处理生词文件…".into());
        cx.notify();
        let book = self.book.clone();
        let picker = if let Some(name) = suggested {
            let home = std::env::var_os("USERPROFILE")
                .map(std::path::PathBuf::from)
                .unwrap_or_default();
            let dialog = cx.prompt_for_new_path(&home, Some(name));
            cx.spawn(async move |_, _| dialog.await?)
        } else {
            let dialog = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("导入 CSV 或 JSON".into()),
            });
            cx.spawn(async move |_, _| Ok(dialog.await??.and_then(|mut files| files.pop())))
        };
        cx.spawn(async move |this, cx| {
            let import = suggested.is_none();
            let result = match picker.await {
                Ok(Some(path)) => Some(
                    cx.background_spawn(async move {
                        super::exchange::transfer(&book, &path, import).await
                    })
                    .await,
                ),
                Ok(None) => None,
                Err(_) => Some(Err(anyhow::anyhow!("无法打开文件选择器"))),
            };
            let _ = this.update(cx, |this, cx| {
                this.exchanging = false;
                let refresh = import && matches!(result, Some(Ok(_)));
                this.notice = result.map(|result| result.unwrap_or_else(|e| e.to_string()));
                this.schedule(cx);
                if refresh {
                    this.load(0, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load(&mut self, index: u64, cx: &mut Context<Self>) {
        self.load_page(index, false, cx);
    }

    fn load_page(&mut self, index: u64, last: bool, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let generation = self.results.begin();
        self.session.close();
        self.detail.update(cx, |view, _| {
            view.reset(None, crate::popup::Source::Dictionary)
        });
        let query = self.results.query.clone();
        let order = self.results.order;
        let book = self.book.clone();
        cx.spawn(async move |this, cx| {
            let page = book.search(query, order, index).await;
            let _ = this.update(cx, |this, cx| {
                if this.results.finish(generation, page) {
                    this.list = ScrollHandle::new();
                    if last {
                        this.results.selected =
                            this.results.page.items.last().map(|item| item.saved.id);
                    }
                    if let Some(i) = this.results.position() {
                        this.list.scroll_to_item(i);
                    }
                    this.show_detail(cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // 组合输入期间不查询。替换任务会取消上一次计时，已发出的查询由 generation 过滤。
    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        if self.busy() || self.typed.as_ref().is_none_or(|q| q == &self.results.query) {
            return;
        }
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(220));
        self.pending = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.submit(cx));
        }));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || self.search.read(cx).value().is_none() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.export_open {
            self.export_open = false;
            cx.notify();
            if key == "escape" {
                cx.stop_propagation();
                window.prevent_default();
            }
            return;
        }
        if self.busy()
            || self.results.loading
            || self.pending.is_some()
            || !matches!(key, "up" | "down")
        {
            return;
        }
        let Some(i) = self.results.position() else {
            return;
        };
        cx.stop_propagation();
        window.prevent_default();
        let page = &self.results.page;
        if key == "up" && i == 0 {
            if page.index > 0 {
                self.load_page(page.index - 1, true, cx);
            }
        } else if key == "down" && i + 1 == page.items.len() {
            if page.index + 1 < page.count.div_ceil(PAGE_SIZE) {
                self.load_page(page.index + 1, false, cx);
            }
        } else {
            let next = if key == "up" { i - 1 } else { i + 1 };
            self.select(next, cx);
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.results.page.items.get(index) {
            self.results.selected = Some(item.saved.id);
            self.results.confirm = None;
            self.list.scroll_to_item(index);
            self.show_detail(cx);
            cx.notify();
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(query) = self.search.read(cx).value() else {
            return;
        };
        self.pending = None;
        self.results.query = query.trim().to_owned();
        self.load(0, cx);
    }

    fn delete(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.busy() || self.results.loading || self.results.selected != Some(id) {
            return;
        }
        if self.results.confirm != Some(id) {
            self.results.confirm = Some(id);
            cx.notify();
            return;
        }
        self.deleting = true;
        self.results.confirm = None;
        let book = self.book.clone();
        cx.spawn(async move |this, cx| {
            let outcome = book.remove(id).await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = false;
                this.schedule(cx);
                match outcome {
                    Ok(_) => this.load(this.results.page.index, cx),
                    Err(error) => {
                        this.results.error = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn panel(&self, p: crate::theme::Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_1().min_h_0();
        if self.results.current().is_none() {
            return body
                .p_4()
                .flex_col()
                .gap_3()
                .justify_center()
                .items_center()
                .text_color(p.muted)
                .when(
                    !self.results.loading && self.results.error.is_none(),
                    |body| {
                        let glyph = if self.results.query.is_empty() {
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
                        if self.results.query.is_empty() {
                            body.child(
                                "选中英文单词或短语，点击本地词典弹窗中的空心星，即可在这里复习。",
                            )
                        } else {
                            body.child("试试更短的原文或中文释义。").child(
                                button(p, "all", "查看全部收藏").on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.search.update(cx, |field, cx| field.clear(window, cx));
                                    },
                                )),
                            )
                        }
                    },
                );
        };
        let generation = self.results.generation;
        let list = div()
            .id("items")
            .role(Role::ListBox)
            .aria_label("收藏列表")
            .h_full()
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
                        div()
                            .id(("word", id as u64))
                            .role(Role::ListBoxOption)
                            .aria_label(label.clone())
                            .aria_selected(selected)
                            .px_3()
                            .py_2()
                            .border_l(px(3.))
                            .border_color(if selected { p.accent } else { p.surface })
                            .cursor_pointer()
                            .when(selected, |row| row.bg(p.tint).text_color(p.accent))
                            .when(!selected, |row| row.hover(move |s| s.bg(p.hover)))
                            .active(move |s| s.bg(p.pressed))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(rems(1.25))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(
                                        record
                                            .definition
                                            .trim_start()
                                            .lines()
                                            .next()
                                            .unwrap_or_default()
                                            .to_owned(),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy() && this.results.generation == generation {
                                    this.select(index, cx);
                                }
                            }))
                    }),
            );
        let details = div().flex_1().min_w_0().child(self.detail.clone());
        let sidebar = div()
            .relative()
            .w(relative(0.32))
            .max_w(rems(22.))
            .flex_none()
            .border_r_1()
            .border_color(p.divider)
            .child(list);
        body.child(self.scrollbar.attach(sidebar, p, &self.list, cx))
            .child(details)
    }

    fn delete_actions(&self, p: crate::theme::Palette, id: i64, cx: &mut Context<Self>) -> Div {
        let generation = self.results.generation;
        let confirm = self.results.confirm == Some(id);
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(confirm, |bar| {
                bar.child(
                    button(p, "cancel", "取消").on_click(cx.listener(|this, _, _, cx| {
                        this.results.confirm = None;
                        cx.notify();
                    })),
                )
            })
            .child(
                ui::action_button(
                    p,
                    "delete",
                    "\u{e74d}",
                    if self.deleting {
                        "正在删除…"
                    } else if confirm {
                        "确认删除"
                    } else {
                        "删除"
                    },
                )
                .text_color(p.danger)
                .when(confirm, |b| b.bg(p.danger_bg))
                .hover(move |b| b.bg(p.danger_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.results.generation == generation
                        && confirm == (this.results.confirm == Some(id))
                    {
                        this.delete(id, cx);
                    }
                })),
            )
    }
}

impl Render for Notebook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let field = self.search.clone();
        let open_on_press = !self.export_open;
        let page = &self.results.page;
        let index = page.index;
        let pages = page.count.div_ceil(PAGE_SIZE);
        let oldest = self.results.order == Order::Oldest;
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
                cx.try_global::<super::perf::Controls>(),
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
            .child(
                ui::window_header(p, "生词本").child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            button(p, "import", "导入")
                                .on_click(cx.listener(|this, _, _, cx| this.exchange(None, cx))),
                        )
                        .child(
                            div()
                                .relative()
                                .child(
                                    button(p, "export", "导出全部")
                                        .child(ui::symbol("\u{e70d}"))
                                        .aria_toggled(self.export_open.into())
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if !this.busy() {
                                                    this.export_open = open_on_press;
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                )
                                .when(self.export_open, |anchor| {
                                    anchor.child(deferred(
                                        div()
                                            .absolute()
                                            .top_full()
                                            .right_0()
                                            .mt_1()
                                            .w(rems(10.))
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
                                                this.export_open = false;
                                                cx.notify();
                                            }))
                                            .children(
                                                [
                                                    ("csv", "导出全部 CSV", "glosel.csv"),
                                                    ("json", "导出全部 JSON", "glosel.json"),
                                                ]
                                                .into_iter()
                                                .map(|(id, label, name)| {
                                                    button(p, id, label).on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.exchange(Some(name), cx)
                                                        },
                                                    ))
                                                }),
                                            ),
                                    ))
                                }),
                        )
                        .child(
                            ui::toolbar_button(p, "refresh", "\u{e72c}", "刷新").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.load(this.results.page.index, cx)
                                }),
                            ),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(field)
                    .child(
                        ui::primary(p, "find", "搜索")
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    )
                    .child(
                        ui::action_button(
                            p,
                            "order",
                            if oldest { "\u{e74a}" } else { "\u{e74b}" },
                            if oldest {
                                "最早优先"
                            } else {
                                "最新优先"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy() {
                                this.results.order = match this.results.order {
                                    Order::Oldest => Order::Newest,
                                    Order::Newest => Order::Oldest,
                                };
                                this.load(0, cx);
                            }
                        })),
                    ),
            )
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
            .child(self.panel(p, cx))
            .child(
                ui::window_footer(p)
                    .min_h(rems(2.25))
                    .child(div().flex().items_center().flex_wrap().gap_2().when(
                        !self.results.loading,
                        |bar| {
                            bar.child(format!("共 {} 条", page.count))
                                .when(pages > 1, |bar| {
                                    bar.child(format!("第 {} / {} 页", index + 1, pages))
                                        .when(index > 0, |bar| {
                                            bar.child(button(p, "previous", "上一页").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.load(index - 1, cx)
                                                }),
                                            ))
                                        })
                                        .when(index + 1 < pages, |bar| {
                                            bar.child(button(p, "next", "下一页").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.load(index + 1, cx)
                                                }),
                                            ))
                                        })
                                })
                        },
                    ))
                    .when_some(self.results.current(), |bar, item| {
                        bar.child(self.delete_actions(p, item.saved.id, cx))
                    }),
            )
    }
}
