mod definitions;
pub(crate) mod favorite;
mod saved;
mod speech;
use crate::startup::Service;
use crate::theme::Palette;
use crate::ui::{self, action_button, toolbar_button};
use anyhow::{Result, bail};
use glosel_core::dictionary::{DictionaryEntry, DictionarySource, EntryKind};
use glosel_core::speech::{Access, Language, Offer};
use glosel_core::{Failure, RequestId, Update};
use glosel_platform::{POPUP_PADDING, POPUP_RADIUS};
use gpui::{prelude::*, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    sync::{Arc, LazyLock},
};

// Google 官方 color-regular@2x，离线嵌入，避免为标识额外联网。
static GOOGLE_BADGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/google-translate.png").to_vec(),
    ))
});

/// 弹窗标题的来源标识。只保存展示信息，不持有服务客户端或凭据。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    Echo,
    Fixture,
    Dictionary,
    CollinsLoopback,
    Google(&'static str),
    OpenAi(usize),
    Selection,
    Clipboard,
    LocalOnly,
}

impl From<&Service> for Source {
    fn from(service: &Service) -> Self {
        match service {
            Service::Echo { .. } => Self::Echo,
            Service::Dictionary => Self::Dictionary,
            Service::Google(..) => Self::Google(service.status()),
            Service::Ordered(candidates, _) => candidates
                .first()
                .map(Self::from)
                .unwrap_or(Self::Selection),
        }
    }
}

impl From<&crate::startup::routing::Candidate> for Source {
    fn from(engine: &crate::startup::routing::Candidate) -> Self {
        use crate::startup::routing::Candidate;
        match engine {
            Candidate::Google(engine) if engine.is_web() => Self::Google("Google 网页翻译"),
            Candidate::Google(_) => Self::Google("Google Cloud · BYOK"),
            Candidate::Ai(position, _) => Self::OpenAi(*position),
        }
    }
}

impl Source {
    fn label(self) -> String {
        match self {
            Self::Echo => "离线原型 · 模拟回显",
            Self::Fixture => "本地验收 · 模拟流式",
            Self::Dictionary => "ECDICT · 本地词典",
            Self::CollinsLoopback => "Collins · 本机模拟",
            Self::Google(label) => label,
            Self::OpenAi(position) => return format!("AI 翻译 · 服务 {position}"),
            Self::Selection => "取词",
            Self::Clipboard => "剪贴板",
            Self::LocalOnly => "仅本地查询",
        }
        .to_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyKind {
    Entry(EntryKind),
    Text,
}

#[derive(Default, Debug, PartialEq, Eq)]
enum DisplayMode {
    #[default]
    Reading,
    Querying(BodyKind),
    Ready(BodyKind),
    Empty,
    Failure(String),
}

/// 仅把排版结果发回事件循环，避免在 GPUI 绘制期间同步调整原生窗口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Measurement {
    pub id: RequestId,
    revision: u64,
    pub height: i32,
    pub minimum: i32,
}

impl Measurement {
    fn new(
        id: RequestId,
        revision: u64,
        window: Pixels,
        viewport: Pixels,
        text: Pixels,
        line: Pixels,
    ) -> Self {
        // 将当前正文视区替换成完整的排版高度，标题、按钮和内边距按实际布局计入。
        // 向上取整并预留一个逻辑像素，吸收非整数缩放下的边缘舍入。
        let height = |body| f32::from(window - viewport + body).ceil() as i32 + 1;
        Self {
            id,
            revision,
            height: height(text),
            minimum: height(text.min(line)),
        }
    }
}

pub(super) struct SettingsLink(pub async_channel::Sender<glosel_platform::Command>);
impl Global for SettingsLink {}

#[derive(Default)]
pub struct Popup {
    pub(super) id: Option<RequestId>,
    measurements: Option<async_channel::Sender<Measurement>>,
    last_measurement: Rc<Cell<Option<Measurement>>>,
    revision: u64,
    text: String,
    tags: Vec<Range<usize>>,
    entry: Option<Box<DictionaryEntry>>,
    saved: Option<saved::Heading>,
    original: Option<String>,
    access: Access,
    language: Option<Language>,
    speech: Option<Offer>,
    player: Option<speech::Player>,
    pending: Option<speech::Pending>,
    speech_error: Option<String>,
    speech_source: Option<crate::speech_worker::Source>,
    favorite: favorite::State,
    scroll: ScrollHandle,
    scrollbar: ui::Scrollbar,
    anchor: Option<usize>,
    selection: Range<usize>,
    copied: bool,
    copy_feedback: Option<Task<()>>,
    missing_dictionary: bool,
    offer_editor_window: bool,
    offer_pdf_copy: bool,
    mode: DisplayMode,
    source: Source,
}

pub(super) fn native(window: &Window) -> Result<isize> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .as_raw()
    else {
        bail!("无法获取 Windows 窗口句柄");
    };
    Ok(handle.hwnd.get())
}

impl Popup {
    pub(super) fn new(measurements: async_channel::Sender<Measurement>) -> Self {
        Self {
            measurements: Some(measurements),
            ..Default::default()
        }
    }

    pub(super) fn accepts(&self, measurement: Measurement) -> bool {
        self.id == Some(measurement.id) && self.revision == measurement.revision
    }

    #[cfg(test)]
    pub(super) fn completed_speech(&self) -> Option<&crate::speech_worker::Source> {
        if self.pending.is_some() || self.speech_error.is_some() {
            return None;
        }
        self.speech_source.as_ref()
    }

    #[cfg(test)]
    pub(super) fn scroll_extent(&self) -> Pixels {
        self.scroll.max_offset().y
    }

    #[cfg(test)]
    pub(super) fn body_height(&self) -> Pixels {
        self.scroll.bounds().size.height
    }

    // 仅显式样例验证使用，不输出正文。
    pub(super) fn sample_status(&self) -> &'static str {
        if self.mode == DisplayMode::Empty {
            return "empty";
        }
        match self
            .text
            .trim_end_matches(['\r', '\n'])
            .replace("\r\n", "\n")
            .as_str()
        {
            "GloselAlpha" => "a",
            "GloselBravo" => "b",
            "GLOSEL-P02-TEST-42" => "token",
            "GloselDelta" => "d",
            "GloselCharlie\nGloselDelta" => "right",
            "GloselAlpha\nGloselBrav" => "lines_missing_last",
            "GloselAlpha\nGloselBravo" => "lines",
            _ => "other",
        }
    }

    /// 同步切换可见编号和内容，收起时撤销旧窗口的选区、复制反馈及排版结果。
    pub(super) fn reset(&mut self, id: Option<RequestId>, source: Source) {
        if id.is_none()
            && let Some(player) = &mut self.player
        {
            player.release();
        }
        self.id = id;
        self.begin(source);
    }

    /// 保存本轮选区的外发上限和普通翻译的隐藏原文，复用窗口时清空。
    pub(super) fn remember_query(&mut self, id: RequestId, access: Access, original: Option<&str>) {
        if self.id == Some(id) && !self.can_copy() {
            self.access = access;
            self.original = original.map(str::to_owned);
        }
    }

    fn begin(&mut self, source: Source) {
        *self = Self {
            id: self.id,
            measurements: self.measurements.take(),
            player: self.player.take(),
            revision: self.revision,
            source,
            ..Default::default()
        };
    }

    fn fail(&mut self, error: Failure) {
        let source = match error {
            Failure::ClipboardRestore => Source::Clipboard,
            Failure::CopyLocalOnly => Source::LocalOnly,
            Failure::DictionaryMissing
            | Failure::DictionaryMiss
            | Failure::DictionaryUnavailable => Source::Dictionary,
            Failure::Timeout if self.mode == DisplayMode::Reading => Source::Selection,
            _ => self.source,
        };
        let mut message = error.to_string();
        if matches!(error, Failure::Paused { .. }) {
            message.push_str("。到期后请重新查询，期间仍可查本地词条和缓存。");
        }
        self.begin(source);
        self.missing_dictionary = error == Failure::DictionaryMissing;
        self.mode = DisplayMode::Failure(message);
    }

    /// 仅在会话接受切换事件后更新来源，并在同一轮渲染前清空旧片段。
    pub(super) fn apply_service(
        &mut self,
        service: &Service,
        attempt: Option<glosel_core::AttemptId>,
        update: Update,
    ) {
        if matches!(update, Update::Reset)
            && let (Service::Ordered(candidates, _), Some(id)) = (service, attempt)
            && let Some(engine) = candidates.get(id.index())
        {
            self.source = Source::from(engine);
        }
        self.apply(update);
    }

    /// 仅消费会话已核对编号的事件。正文片段可预览，成功结束后才允许选择和复制。
    pub(super) fn apply(&mut self, update: Update) {
        self.revision += 1;
        match update {
            Update::Reset => {
                let original = self.original.take();
                let access = self.access;
                self.begin(self.source);
                self.access = access;
                self.original = original;
                self.mode = DisplayMode::Querying(BodyKind::Text);
            }
            Update::Chunk(text) => self.text.push_str(&text),
            Update::Language(language) => self.language = Some(language),
            Update::Dictionary(entry) => {
                let access = self.access;
                self.begin(match entry.source {
                    DictionarySource::Ecdict => Source::Dictionary,
                    DictionarySource::CollinsLoopback => Source::CollinsLoopback,
                });
                self.access = access;
                self.mode = DisplayMode::Querying(BodyKind::Entry(entry.kind()));
                self.text = entry.definitions_with_tags(|range| self.tags.push(range));
                self.entry = Some(entry);
            }
            Update::EmptySelection => {
                self.begin(Source::Selection);
                self.mode = DisplayMode::Empty;
            }
            Update::SelectionFailed(message) => {
                self.begin(Source::Selection);
                self.mode = DisplayMode::Failure(message);
            }
            Update::OfferEditorWindow(message) => {
                self.begin(Source::Selection);
                self.mode = DisplayMode::Failure(message);
                self.offer_editor_window = true;
            }
            Update::OfferPdfCopy => {
                self.begin(Source::Selection);
                self.mode = DisplayMode::Failure(
                    "Edge 未提供 PDF 选区范围。请确认高亮仍正确。点击后仅复制当前选区一次，尝试恢复剪贴板，只查本地词典。剪贴板历史可能保留内容。".into()
                );
                self.offer_pdf_copy = true;
            }
            Update::End(Err(error)) => self.fail(error),
            Update::End(Ok(())) => {
                if let DisplayMode::Querying(kind) = self.mode
                    && !self.text.trim().is_empty()
                {
                    self.mode = DisplayMode::Ready(kind);
                    // 仅在同一查询回退期间保留原文。成功后只有可朗读的结果需要它。
                    let original = self.original.take();
                    self.speech = self.id.and_then(|id| match kind {
                        BodyKind::Entry(_) => {
                            Offer::dictionary(id, self.entry.as_deref()?, self.access)
                        }
                        BodyKind::Text
                            if matches!(self.source, Source::Google(_) | Source::Fixture) =>
                        {
                            Offer::translation(
                                id,
                                original.as_deref()?,
                                self.language.take()?,
                                self.access,
                            )
                        }
                        BodyKind::Text => None,
                    });
                } else {
                    self.fail(Failure::InvalidResponse);
                }
            }
        }
    }

    fn body(&self) -> &str {
        match &self.mode {
            DisplayMode::Reading => "正在取词…",
            DisplayMode::Querying(_) if self.text.trim().is_empty() => "正在查询…",
            DisplayMode::Querying(_) | DisplayMode::Ready(_) => &self.text,
            DisplayMode::Empty => "未选中文字",
            DisplayMode::Failure(message) => message,
        }
    }

    // 仅识别已有词条或译文的排版，排除加载、空选区和失败提示。
    pub(super) fn has_result_body(&self) -> bool {
        matches!(self.mode, DisplayMode::Querying(_) | DisplayMode::Ready(_))
            && !self.text.trim().is_empty()
    }

    fn can_copy(&self) -> bool {
        matches!(self.mode, DisplayMode::Ready(_)) && (self.saved.is_none() || self.id.is_some())
    }

    // 查库前还不能确定结果来源，避免把预选的在线服务误标为本地查询的来源。
    pub(super) fn visible_source(&self) -> Option<Source> {
        match self.mode {
            DisplayMode::Reading => None,
            DisplayMode::Querying(_) if self.text.trim().is_empty() => None,
            _ => Some(self.source),
        }
    }

    fn google_badge(&self) -> bool {
        matches!(self.visible_source(), Some(Source::Google(_)))
            && !matches!(self.mode, DisplayMode::Failure(_))
    }

    fn streaming(&self) -> bool {
        self.mode == DisplayMode::Querying(BodyKind::Text)
            && matches!(self.visible_source(), Some(Source::OpenAi(_)))
    }

    fn select_from(&mut self, pos: usize) {
        self.anchor = Some(self.text.floor_char_boundary(pos));
        self.selection = 0..0;
        self.copied = false;
        self.copy_feedback = None;
    }

    fn select_to(&mut self, pos: usize) {
        if let Some(from) = self.anchor {
            let to = self.text.floor_char_boundary(pos);
            self.selection = from.min(to)..from.max(to);
        }
    }

    fn finish_selection(&mut self, pos: usize) {
        self.select_to(pos);
        self.anchor = None;
    }

    fn copy_text(&self) -> Option<&str> {
        if !self.can_copy() {
            return None;
        }
        if self.selection.is_empty() {
            Some(&self.text)
        } else {
            self.text.get(self.selection.clone())
        }
    }

    fn copy_to(&mut self, write: impl FnOnce(&str)) -> bool {
        let Some(value) = self.copy_text() else {
            return false;
        };
        write(value);
        self.copied = true;
        true
    }
}

impl Popup {
    fn is_word(&self) -> bool {
        matches!(
            self.mode,
            DisplayMode::Querying(BodyKind::Entry(EntryKind::Word))
                | DisplayMode::Ready(BodyKind::Entry(EntryKind::Word))
        )
    }

    fn copy_label(&self) -> &'static str {
        if self.copied {
            "已复制"
        } else if self.selection.is_empty() && (self.entry.is_some() || self.saved.is_some()) {
            "复制释义"
        } else if self.selection.is_empty() {
            "复制全文"
        } else {
            "复制选区"
        }
    }

    fn editor_window_command(
        &self,
        id: Option<RequestId>,
        revision: u64,
    ) -> Option<glosel_platform::Command> {
        if id.is_some() && self.id == id && self.revision == revision && self.offer_editor_window {
            Some(glosel_platform::Command::LaunchVsCode(id))
        } else {
            None
        }
    }

    fn pdf_copy_command(
        &self,
        id: Option<RequestId>,
        revision: u64,
    ) -> Option<glosel_platform::Command> {
        let id = id?;
        (self.id == Some(id) && self.revision == revision && self.offer_pdf_copy)
            .then(|| glosel_platform::Command::CopyPdfOnce(id, std::time::Instant::now()))
    }

    fn header(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = self.id;
        let revision = self.revision;

        let badge = self.google_badge();
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_grow(1.)
            .flex_shrink_0()
            .max_w_full()
            .flex_wrap()
            .min_h(px(28.))
            .text_xs()
            .line_height(rems(1.25))
            .text_color(p.muted)
            .cursor_move()
            .window_control_area(WindowControlArea::Drag)
            .when(badge, |title| {
                title.child("机器翻译").child(
                    div()
                        .bg(rgb(0xffffff))
                        .rounded_sm()
                        .p_1()
                        .child(img(Arc::clone(&GOOGLE_BADGE)).w(px(176.)).h(px(16.))),
                )
            })
            .when(!badge, |title| {
                ui::brand(title, p, self.visible_source().map(Source::label))
            })
            .when(self.streaming(), |title| {
                title.child(div().text_color(p.accent).child("翻译中…"))
            });
        // 允许整组操作换行，避免长来源或大字号把按钮挤出可点击区域。
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_1()
            .children(self.favorite_button(p, cx))
            .when(
                self.offer_pdf_copy && cx.has_global::<SettingsLink>(),
                |header| {
                    header.child(
                        action_button(p, "pdf-copy-once", "\u{e8c8}", "仅本次复制查词")
                            .text_color(p.accent)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(command) = this.pdf_copy_command(id, revision) {
                                    let _ = cx.global::<SettingsLink>().0.try_send(command);
                                }
                            })),
                    )
                },
            )
            .when(
                self.offer_editor_window && cx.has_global::<SettingsLink>(),
                |header| {
                    header.child(
                        action_button(p, "editor-window", "\u{e8a7}", "新开 VS Code 窗口")
                            .text_color(p.accent)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(command) = this.editor_window_command(id, revision) {
                                    let _ = cx.global::<SettingsLink>().0.try_send(command);
                                }
                            })),
                    )
                },
            )
            .when(
                self.missing_dictionary && cx.has_global::<SettingsLink>(),
                |header| {
                    header.child(
                        action_button(p, "dictionary-settings", "\u{e713}", "安装词库")
                            .text_color(p.accent)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(id) = id
                                    && this.id == Some(id)
                                    && this.revision == revision
                                    && this.missing_dictionary
                                {
                                    let _ = cx
                                        .global::<SettingsLink>()
                                        .0
                                        .try_send(glosel_platform::Command::DictionarySettings(id));
                                }
                            })),
                    )
                },
            )
            .when(self.can_copy(), |header| {
                header.child(self.copy_button(p, cx))
            });
        ui::header(p).relative().child(title).child(actions).when(
            self.id.is_some()
                && matches!(self.mode, DisplayMode::Reading | DisplayMode::Querying(_)),
            |bar| {
                // 进度线不占据标题布局，流式刷新不改变按钮位置。
                bar.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .w(relative(0.24))
                        .h(px(2.))
                        .rounded_full()
                        .bg(p.accent)
                        .with_animation(
                            "query-progress",
                            Animation::new(std::time::Duration::from_millis(1400))
                                .repeat()
                                .with_max_fps(24.),
                            |line, phase| {
                                line.left(relative(
                                    0.38 * (1. - (phase * std::f32::consts::TAU).cos()),
                                ))
                            },
                        ),
                )
            },
        )
    }

    fn copy_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = self.id;
        let revision = self.revision;
        let button = if self.saved.is_some() {
            let (icon, ink) = if self.copied {
                (ui::icons::CHECK, p.success)
            } else {
                (ui::icons::COPY, p.muted)
            };
            icon.labeled(p, "copy", self.copy_label(), ink)
                .text_color(ink)
        } else {
            let icon = if self.copied { "\u{e73e}" } else { "\u{e8c8}" };
            toolbar_button(p, "copy", icon, self.copy_label())
                .when(self.copied, |button| button.text_color(p.accent))
        };
        button.on_click(cx.listener(move |this, _, _, cx| {
            if this.id != id || this.revision != revision {
                return;
            }
            if this.copy_to(|value| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
            }) {
                this.copy_success(cx);
            }
        }))
    }
    pub(crate) fn copy_success(&mut self, cx: &mut Context<Self>) {
        self.copied = true;
        // 替换任务或复用窗口会取消旧计时，连续复制从最后一次重新计算。
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(1500));
        self.copy_feedback = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |popup, cx| {
                popup.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, font) = crate::theme::resolve(window, cx);
        let id = self.id;
        let revision = self.revision;
        let (definitions, layout) = self.definitions(p);
        let down = layout.clone();
        let up = layout.clone();
        let definitions = definitions
            .when(!self.has_result_body(), |body| {
                body.text_color(if matches!(self.mode, DisplayMode::Failure(_)) {
                    p.warn
                } else {
                    p.muted
                })
            })
            .when(self.can_copy(), |body| body.cursor_text())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if this.id != id || this.revision != revision || !this.can_copy() {
                        return;
                    }
                    this.select_from(down.index(event.position));
                    cx.notify();
                }),
            );
        // 保持滚动容器只有一个测量项，词头和音标参与排版但不参与正文选取。
        let content = div()
            .flex()
            .flex_col()
            .w_full()
            .flex_none()
            .when(self.saved.is_some() || self.entry.is_some(), |content| {
                content.child(self.entry_heading(p, cx))
            })
            .child(definitions);
        let embedded = self.saved.is_some();
        let body = div()
            .id("body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .mx_4()
            .when(embedded, |body| body.mx(px(24.)).mt(px(6.)).mb_3())
            .when(self.entry.is_some(), |body| body.my_3())
            .when(!embedded && self.entry.is_none(), |body| body.my_4())
            .child(content);
        let scroll = self.scroll.clone();
        let measurements = self.measurements.clone();
        let last = self.last_measurement.clone();
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .when(!embedded, |panel| {
                panel
                    .rounded(px(POPUP_RADIUS as f32))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), black().opacity(0.08)).blur_radius(px(1.5)),
                        BoxShadow::new(px(0.), px(2.), black().opacity(0.13)).blur_radius(px(4.)),
                    ])
                    .border_1()
                    .border_color(p.border)
            })
            .text_color(p.text)
            .font_family(font)
            .text_base()
            .line_height(rems(1.5625))
            .when(!embedded, |panel| panel.child(self.header(p, cx)))
            .children(self.favorite.feedback(p))
            .child(body)
            .when_some(self.saved.as_ref(), |panel, saved| {
                panel.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .pl(px(24.))
                        .pr(px(16.))
                        .py(px(10.))
                        .text_xs()
                        .text_color(p.secondary)
                        .child(saved.caption.clone())
                        .child(self.copy_button(p, cx)),
                )
            })
            .when(
                !embedded && !self.is_word() && self.speech.is_some(),
                |popup| {
                    let footer = ui::footer(p).rounded_b(px((POPUP_RADIUS - 1) as f32));
                    popup.child(self.speech_bar(footer, p, cx))
                },
            )
            // 只允许从正文起选。拖入弹窗留白时仍按正文布局取相应行的边界。
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.anchor = None;
                }
                if this.anchor.is_some() && this.id == id && this.revision == revision {
                    this.select_to(layout.index(event.position));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                    if this.anchor.is_some() && this.id == id && this.revision == revision {
                        // 快速拖动可能没有中间移动事件，松手时再核对一次终点。
                        this.finish_selection(up.index(event.position));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.anchor = None),
            )
            .on_children_prepainted(move |_, window, _| {
                // 滚动容器把子项布局保存在 ScrollHandle 中，滚动偏移不改变其高度。
                let (Some(id), Some(tx), Some(text)) =
                    (id, &measurements, scroll.bounds_for_item(0))
                else {
                    return;
                };
                let size = Measurement::new(
                    id,
                    revision,
                    window.viewport_size().height,
                    scroll.bounds().size.height,
                    text.size.height,
                    window.rem_size() * 1.5625,
                );
                // 选字、悬停和内部滚动也会重绘，相同测量无需再次定位。
                if last.replace(Some(size)) != Some(size) {
                    let _ = tx.force_send(size);
                }
            });
        let panel = self.scrollbar.attach(panel, p, &self.scroll, cx);
        if embedded {
            panel
        } else {
            div().size_full().p(px(POPUP_PADDING as f32)).child(panel)
        }
    }
}

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
enum WordDetail<'a> {
    Text(String),
    Sound(&'static str, &'a str),
}

fn word_details(entry: &DictionaryEntry, grouped: bool) -> Vec<WordDetail<'_>> {
    if entry.kind() != EntryKind::Word {
        return Vec::new();
    }
    let mut details = Vec::new();
    if entry.lemmatized {
        details.push(WordDetail::Text(format!("原形  {}", entry.headword)));
    }
    let sounds = &entry.phonetics;
    if !grouped && let Some(uk) = &sounds.british {
        details.push(WordDetail::Sound("英 ", uk));
    }
    if !grouped && let Some(us) = &sounds.american {
        details.push(WordDetail::Sound("美 ", us));
    }
    if sounds.british.is_none()
        && sounds.american.is_none()
        && let Some(sound) = &sounds.general
    {
        details.push(WordDetail::Sound("", sound));
    }
    if let Some(pos) = &entry.part_of_speech {
        details.push(WordDetail::Text(pos.clone()));
    }
    details
}

impl Popup {
    fn entry_heading(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let word = self.is_word();
        let heading = div()
            .flex()
            .flex_col()
            .w_full()
            .mb_2()
            .when_some(self.entry.as_deref(), |heading, entry| {
                heading.child(ui::entry_title(p, word, &entry.original))
            })
            .when(self.saved.is_some(), |heading| {
                heading
                    .pb(px(14.))
                    .mb(px(18.))
                    .border_b_1()
                    .border_color(p.divider)
            });
        if !word {
            // 嵌入详情已有生词本底栏，短语朗读紧跟词头，避免两个工具栏叠放。
            return heading.when(self.saved.is_some(), |heading| {
                heading.child(self.speech_bar(div().mt_1(), p, cx))
            });
        }
        let labels = if let Some(entry) = self.entry.as_deref() {
            word_details(entry, self.speech.is_some())
        } else {
            self.saved
                .as_ref()
                .map(saved::Heading::labels)
                .unwrap_or_default()
        };
        let details = div()
            .mt_1()
            .line_height(rems(1.25))
            .text_color(p.muted)
            .children(labels.into_iter().map(|item| match item {
                WordDetail::Text(text) => div().child(text).into_any_element(),
                WordDetail::Sound(prefix, sound) => {
                    speech::phonetic_label(p, prefix, sound, self.revision).into_any_element()
                }
            }));
        heading.child(self.speech_bar(details, p, cx))
    }
}

#[cfg(test)]
pub(crate) fn sample_entry(meaning: &str) -> Box<glosel_core::dictionary::DictionaryEntry> {
    use glosel_core::dictionary::{DictionaryEntry, DictionarySource, Sense};
    Box::new(DictionaryEntry {
        original: "run".into(),
        headword: "run".into(),
        lemmatized: false,
        phonetics: Default::default(),
        part_of_speech: None,
        senses: vec![Sense {
            part_of_speech: None,
            meaning: meaning.into(),
        }],
        source: DictionarySource::Ecdict,
    })
}
