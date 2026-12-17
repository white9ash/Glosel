//! 生词本的操作图标。路径共用 20 × 20 画布，按钮负责可访问名称与点击范围。
use super::{Palette, action_icon, toolbar_icon};
use gpui::{Div, Rgba, Stateful, Svg, prelude::*, px, svg};

#[derive(Clone, Copy)]
pub(crate) struct Icon(&'static [u8]);

macro_rules! stroke {
    ($path:literal) => {
        Icon(concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $path,
            r#""/></svg>"#
        ).as_bytes())
    };
}

pub(crate) const IMPORT: Icon =
    stroke!("M10 2.5V12m-4-4 4 4 4-4M2.5 12v3a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-3");
pub(crate) const EXPORT: Icon =
    stroke!("M10 12V2.5m-4 4 4-4 4 4M2.5 12v3a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-3");
pub(crate) const NEWEST: Icon = stroke!("M2 4h8M2 10h6M2 16h3M14.5 3.5v13m-3.5-3.5 3.5 3.5L18 13");
pub(crate) const OLDEST: Icon = stroke!("M2 4h3M2 10h6M2 16h8M14.5 16.5v-13M11 7l3.5-3.5L18 7");
pub(crate) const REFRESH: Icon = stroke!("M17 3v5h-5M17 8a7.1 7.1 0 1 0-.4 5");
pub(crate) const DOWN: Icon = stroke!("M4 7l6 6 6-6");
pub(crate) const UP: Icon = stroke!("M4 13l6-6 6 6");
pub(crate) const PREVIOUS: Icon = stroke!("M12.5 4l-6 6 6 6");
pub(crate) const NEXT: Icon = stroke!("M7.5 4l6 6-6 6");
pub(crate) const SEARCH: Icon =
    stroke!("M14 8.5a5.75 5.75 0 1 1-11.5 0 5.75 5.75 0 1 1 11.5 0M12.5 12.5l5 5");
pub(crate) const CLEAR: Icon = stroke!("M5 5l10 10M15 5 5 15");
pub(crate) const COPY: Icon = stroke!(
    "M7 4.5V4a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2M5 7h6a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2Z"
);
pub(crate) const CHECK: Icon = stroke!("M3 10l4.5 4.5L17 5");
pub(crate) const DELETE: Icon = stroke!(
    "M2.5 5h15M7 5V3.5A1.5 1.5 0 0 1 8.5 2h3A1.5 1.5 0 0 1 13 3.5V5M4.5 5l.7 11a2 2 0 0 0 2 2h5.6a2 2 0 0 0 2-2l.7-11M8 9v5M12 9v5"
);

impl Icon {
    pub(crate) fn draw(self, ink: Rgba) -> Svg {
        svg().data(self.0).flex_none().size(px(18.)).text_color(ink)
    }

    // GPUI 的 SVG 需要显式指定颜色。悬停整个按钮时同步改变图标和文字。
    pub(crate) fn toolbar(
        self,
        p: Palette,
        id: &'static str,
        label: &'static str,
    ) -> Stateful<Div> {
        let icon = self
            .draw(p.muted)
            .group_hover(id, move |s| s.text_color(p.accent));
        toolbar_icon(p, id, icon, label).group(id)
    }

    pub(crate) fn labeled(
        self,
        p: Palette,
        id: &'static str,
        label: &'static str,
        ink: Rgba,
    ) -> Stateful<Div> {
        action_icon(p, id, self.draw(ink), label)
            .gap(px(6.))
            .hover(move |s| s.bg(p.hover))
            .child(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::Arc;

    #[test]
    fn notebook_icons_render_with_clear_edges_and_distinct_directions() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for side in [14, 16, 18, 23, 27, 36] {
            let dimensions = size(DevicePixels(side), DevicePixels(side));
            let mut masks = std::collections::HashSet::new();
            for icon in [
                IMPORT, EXPORT, NEWEST, OLDEST, REFRESH, DOWN, UP, PREVIOUS, NEXT, SEARCH, CLEAR,
                COPY, CHECK, DELETE,
            ] {
                let svg = renderer.parse_svg(icon.0).unwrap();
                let image = renderer
                    .render_parsed(&svg, SvgSize::Size(dimensions))
                    .unwrap();
                let alpha: Vec<_> = image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|px| px[3])
                    .collect();
                let n = side as usize;
                assert!(alpha.iter().any(|&a| a >= 128));
                assert!((0..n).all(|i| {
                    [
                        alpha[i],
                        alpha[n * (n - 1) + i],
                        alpha[n * i],
                        alpha[n * i + n - 1],
                    ]
                    .into_iter()
                    .all(|a| a < 128)
                }));
                assert!(masks.insert(alpha), "图标重合，边长 {side}");
            }
        }
    }
}
