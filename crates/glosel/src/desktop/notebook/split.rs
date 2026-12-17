//! 生词本分栏宽度独立于用户配置，持久化时只写逻辑像素数，0 表示自动。
use super::Notebook;
use crate::theme::Palette;
use gpui::{prelude::*, *};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const MIN_LIST: f32 = 212.;
const MIN_DETAIL: f32 = 360.;

fn layout(preferred: Option<u32>, window: f32, rem: f32) -> f32 {
    let width = preferred.map_or_else(|| (window * 0.32).min(22. * rem), |n| n as f32);
    width.min(window - MIN_DETAIL).max(MIN_LIST)
}

fn save(path: &Path, width: u32) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = writeln!(file, "{width}");
    drop(file);
    let result = result.and_then(|_| glosel_platform::publish_config(&tmp, path, true));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) struct SavedWidth(PathBuf, Option<u32>);

pub(super) struct Split {
    preferred: Option<u32>,
    drag: Option<Pixels>,
    writer: async_channel::Sender<u32>,
}

impl Split {
    pub(super) fn open(dir: &Path) -> SavedWidth {
        let path = dir.join("notebook-width");
        let mut data = String::new();
        let width = fs::File::open(&path)
            .ok()
            .and_then(|file| file.take(16).read_to_string(&mut data).ok())
            .and_then(|_| data.trim().parse::<u32>().ok())
            .filter(|n| *n >= MIN_LIST as u32 && *n < 65536);
        SavedWidth(path, width)
    }

    pub(super) fn new(SavedWidth(path, preferred): SavedWidth, cx: &App) -> Self {
        let (writer, rx) = async_channel::bounded(1);
        // 松开鼠标才落盘，快速连续调整时只保留最后一次请求。
        cx.background_executor()
            .spawn(async move {
                while let Ok(width) = rx.recv().await {
                    if save(&path, width).is_err() {
                        tracing::warn!("无法保存生词本分栏宽度");
                    }
                }
            })
            .detach();
        Self {
            preferred,
            drag: None,
            writer,
        }
    }

    pub(super) fn width(&self, window: &Window) -> Pixels {
        px(layout(
            self.preferred,
            window.viewport_size().width.into(),
            window.rem_size().into(),
        ))
    }

    fn finish(&mut self) {
        if self.drag.take().is_some() {
            let _ = self.writer.force_send(self.preferred.unwrap_or_default());
        }
    }
}

impl Notebook {
    pub(super) fn divider(
        &self,
        width: Pixels,
        p: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let active = self.split.drag.is_some();
        // 命中区域向详情侧扩展，不占用列表滚动条的拖动区域。
        div()
            .id("split")
            .absolute()
            .left(width - px(1.))
            .top_0()
            .h_full()
            .w(px(7.))
            .cursor_col_resize()
            .occlude()
            .border_l_1()
            .border_color(if active { p.accent } else { p.divider })
            .hover(move |s| s.border_color(p.accent))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::ui::ActionHint(p, "拖动调整宽度，双击恢复默认".into()))
                    .into()
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.split.drag = Some(event.position.x - width);
                    if event.click_count == 2 {
                        this.split.preferred = None;
                        this.split.finish();
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub(super) fn track_divider(&self, body: Div, cx: &Context<Self>) -> Div {
        body.when(self.split.drag.is_some(), |body| body.cursor_col_resize())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(grab) = this.split.drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.split.finish();
                } else {
                    let width = f32::from(event.position.x - grab).round() as u32;
                    this.split.preferred = Some(layout(
                        Some(width),
                        window.viewport_size().width.into(),
                        window.rem_size().into(),
                    ) as u32);
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.split.drag.is_some() {
                        this.split.finish();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.split.drag.is_some() {
                        this.split.finish();
                        cx.notify();
                    }
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::layout;

    #[test]
    fn resizing_preserves_readable_panes_and_default_ratio() {
        assert_eq!(layout(None, 1000., 16.), 320.);
        assert_eq!(layout(None, 1800., 16.), 352.);
        assert_eq!(layout(Some(80), 840., 16.), 212.);
        assert_eq!(layout(Some(420), 640., 20.), 280.);
        assert_eq!(layout(Some(420), 840., 20.), 420.);
    }
}
