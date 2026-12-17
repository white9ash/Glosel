//! 可独立打开的生词本。检索和删除都经同一个 SQLite 工作线程执行。
mod split;
mod titlebar;
mod view;
use super::field::{Field, Submitted};
use crate::{popup::Popup, ui};
use split::{SavedWidth, Split};

#[cfg(test)]
mod tests {
    use super::{EntryKind, Menu, PageTarget, Results, view::date_label};
    use glosel_core::vocabulary::{Item, Page, Record, SavedRecord, VocabularyError};

    fn item(id: i64) -> Item {
        Item {
            day_count: 1,
            saved: SavedRecord {
                id,
                record: Record::from_entry(
                    &crate::popup::sample_entry("跑"),
                    std::time::UNIX_EPOCH,
                )
                .unwrap(),
            },
            local: None,
            utc: "1970-01-01 00:00:00".into(),
        }
    }

    #[test]
    fn b15_group_dates_and_filtered_empty_state() {
        let mut row = item(1);
        assert_eq!(date_label(&row), "1970-01-01");
        for (days, expected) in [(0, "今天"), (1, "昨天"), (3, "2026-12-14")] {
            row.local = Some(("2026-12-14 15:00:00".into(), days));
            assert_eq!(date_label(&row), expected);
        }
        let state = Results {
            kind: Some(EntryKind::Phrase),
            ..Results::default()
        };
        assert_eq!(state.empty_label(), "没有匹配的词条");
    }

    #[test]
    fn b15_delete_keeps_position_or_selects_last_remaining_item() {
        let mut state = Results::default();
        state.page.items = vec![item(9), item(7), item(6)];
        state.apply_target(0, PageTarget::AfterDelete(1));
        assert_eq!(state.selected, Some(7));
        state.apply_target(0, PageTarget::AfterDelete(3));
        assert_eq!(state.selected, Some(6));
        state.apply_target(1, PageTarget::AfterDelete(0));
        assert_eq!(state.selected, Some(6));
        state.page.items.clear();
        state.apply_target(0, PageTarget::AfterDelete(0));
        assert!(state.selected.is_none());
    }

    #[test]
    fn refresh_keeps_previous_frame_but_disables_actions_until_latest_page_arrives() {
        let page = || Page {
            count: 1,
            index: 0,
            items: vec![item(7)],
        };
        let mut state = Results::default();
        let first = state.begin();
        assert!(state.finish(first, Ok(page())));
        assert_eq!(state.current().map(|item| item.saved.id), Some(7));
        state.menu = Some(Menu::Confirm(7));
        state.query = "新查询".into();
        let refresh = state.begin();
        assert!(state.current().is_none());
        assert!(state.menu.is_none());
        assert_eq!(state.visible().map(|item| item.saved.id), Some(7));
        assert_eq!(state.display_query, "");
        assert!(!state.mark_slow(first));
        assert!(!state.finish(first, Ok(page())));
        assert!(state.current().is_none());
        assert!(state.mark_slow(refresh));
        assert!(state.visible().is_none());
        assert!(state.finish(refresh, Ok(page())));
        assert_eq!(state.display_query, "新查询");
        assert!(!state.mark_slow(refresh));
        assert_eq!(state.current().map(|item| item.saved.id), Some(7));
        assert!(state.menu.is_none());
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
        state.menu = Some(Menu::Confirm(8));
        let generation = state.begin();
        assert!(state.menu.is_none());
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

fn open_book() -> Result<(Vocabulary, SavedWidth)> {
    let directory = glosel_platform::config_dir()?;
    let width = Split::open(&directory);
    let book = tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(Vocabulary::open(directory))?;
    Ok((book, width))
}

fn open_window(
    (book, width): (Vocabulary, SavedWidth),
    cx: &mut App,
) -> Task<Result<WindowHandle<Notebook>>> {
    let bounds = Bounds::centered(None, size(px(840.), px(560.)), cx);
    cx.open_window(
        WindowOptions {
            focus: false,
            titlebar: Some(TitlebarOptions {
                title: Some("生词本 · Glosel".into()),
                appears_transparent: cfg!(windows),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(410.))),
            ..Default::default()
        },
        move |window, cx| {
            window.activate_window();
            let entity = cx.new(|cx| Notebook::new(book, width, cx));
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
                if !view.busy() && view.results.menu.is_none() {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Export,
    More,
    Confirm(i64),
}

enum PageTarget {
    Current,
    Last,
    AfterDelete(usize),
}

#[derive(Default)]
struct Results {
    page: Page,
    display_query: String,
    slow: bool,
    query: String,
    kind: Option<EntryKind>,
    order: Order,
    selected: Option<i64>,
    menu: Option<Menu>,
    generation: u64,
    loading: bool,
    error: Option<VocabularyError>,
}

impl Results {
    fn begin(&mut self) -> u64 {
        self.generation += 1;
        self.loading = true;
        self.slow = false;
        self.menu = None;
        self.error = None;
        self.generation
    }

    fn mark_slow(&mut self, generation: u64) -> bool {
        if !self.loading || generation != self.generation {
            return false;
        }
        self.slow = true;
        true
    }

    fn finish(&mut self, generation: u64, page: Result<Page, VocabularyError>) -> bool {
        if self.generation != generation {
            return false;
        }
        self.loading = false;
        self.slow = false;
        self.display_query.clone_from(&self.query);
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

    // 加载期间不可操作旧内容，短查询保留上一页的只读画面。
    fn current(&self) -> Option<&Item> {
        if self.loading {
            return None;
        }
        self.visible()
    }

    fn visible(&self) -> Option<&Item> {
        if self.slow {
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

    // 删除后优先展示补到原位置的下一项，末项被删时选中前一项。
    fn apply_target(&mut self, requested: u64, target: PageTarget) {
        let position = match target {
            PageTarget::Current => return,
            PageTarget::AfterDelete(i) if self.page.index == requested => Some(i),
            PageTarget::Last | PageTarget::AfterDelete(_) => None,
        };
        let rows = &self.page.items;
        self.selected = position
            .and_then(|i| rows.get(i))
            .or_else(|| rows.last())
            .map(|item| item.saved.id);
    }

    fn empty_label(&self) -> &'static str {
        if self.loading {
            "正在读取…"
        } else if self.error.is_some() {
            "读取失败，请刷新重试"
        } else if self.query.is_empty() && self.kind.is_none() {
            "还没有收藏"
        } else {
            "没有匹配的词条"
        }
    }
}

pub(super) struct Notebook {
    split: Split,
    loading_delay: Option<Task<()>>,
    book: Arc<Vocabulary>,
    search: Entity<Field>,
    results: Results,
    pending: Option<Task<()>>,
    typed: Option<String>,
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
    fn new(book: Vocabulary, width: SavedWidth, cx: &mut Context<Self>) -> Self {
        let search = Field::search(cx);
        cx.subscribe(&search, |this, _, _: &Submitted, cx| this.submit(cx))
            .detach();
        cx.observe(&search, |this, field, cx| {
            let value = field.read(cx).value().map(|s| s.trim().to_owned());
            if this.typed != value {
                this.typed = value;
                this.results.menu = None;
                this.schedule(cx);
                cx.notify();
            }
        })
        .detach();
        let detail = cx.new(|_| Popup::default());
        let words = Self::word_worker(detail.downgrade(), cx);
        let mut this = Self {
            split: Split::new(width, cx),
            loading_delay: None,
            book: Arc::new(book),
            search,
            results: Results::default(),
            pending: None,
            typed: Some(String::new()),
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
            view.show_saved(id, item, &self.results.display_query);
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
        self.results.menu = None;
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
        self.load_page(index, PageTarget::Current, cx);
    }

    fn load_page(&mut self, index: u64, target: PageTarget, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let generation = self.results.begin();
        self.session.close();
        self.detail.update(cx, |view, _| view.suspend_saved());
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(150));
        self.loading_delay = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |this, cx| {
                if this.results.mark_slow(generation) {
                    cx.notify();
                }
            });
        }));
        let query = self.results.query.clone();
        let order = self.results.order;
        let kind = self.results.kind;
        let book = self.book.clone();
        cx.spawn(async move |this, cx| {
            let page = book.search_filtered(query, kind, order, index).await;
            let _ = this.update(cx, |this, cx| {
                if this.results.finish(generation, page) {
                    this.loading_delay = None;
                    if this.results.current().is_none() {
                        this.detail.update(cx, |view, _| {
                            view.reset(None, crate::popup::Source::Dictionary)
                        });
                    }
                    if !matches!(target, PageTarget::AfterDelete(_)) {
                        this.list = ScrollHandle::new();
                    }
                    this.results.apply_target(index, target);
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
        if event.keystroke.key == "f"
            && event.keystroke.modifiers
                == (Modifiers {
                    control: true,
                    ..Default::default()
                })
            && self.search.read(cx).value().is_some()
        {
            self.results.menu = None;
            self.search
                .update(cx, |field, cx| field.focus_search(window, cx));
            cx.stop_propagation();
            window.prevent_default();
            cx.notify();
            return;
        }
        if event.keystroke.modifiers.modified() || self.search.read(cx).value().is_none() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.results.menu.take().is_some() {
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
                self.load_page(page.index - 1, PageTarget::Last, cx);
            }
        } else if key == "down" && i + 1 == page.items.len() {
            if page.index + 1 < page.count.div_ceil(PAGE_SIZE) {
                self.load(page.index + 1, cx);
            }
        } else {
            let next = if key == "up" { i - 1 } else { i + 1 };
            self.select(next, cx);
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.results.page.items.get(index) {
            self.results.selected = Some(item.saved.id);
            self.results.menu = None;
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

    fn filter(&mut self, kind: Option<EntryKind>, order: Order, cx: &mut Context<Self>) {
        if self.busy() || self.search.read(cx).value().is_none() {
            return;
        }
        self.results.kind = kind;
        self.results.order = order;
        self.submit(cx);
    }

    fn delete(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.busy()
            || self.results.loading
            || self.pending.is_some()
            || self.results.selected != Some(id)
        {
            return;
        }
        if self.results.menu != Some(Menu::Confirm(id)) {
            self.results.menu = Some(Menu::Confirm(id));
            cx.notify();
            return;
        }
        let Some(position) = self.results.position() else {
            return;
        };
        self.deleting = true;
        self.results.menu = None;
        let book = self.book.clone();
        cx.spawn(async move |this, cx| {
            let outcome = book.remove(id).await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = false;
                this.schedule(cx);
                match outcome {
                    Ok(_) => this.load_page(
                        this.results.page.index,
                        PageTarget::AfterDelete(position),
                        cx,
                    ),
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
}
