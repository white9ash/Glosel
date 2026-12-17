//! 生词本与设置的操作图标。路径共用 20 × 20 画布，按钮负责可访问名称与点击范围。
use super::{Palette, action_icon, toolbar_icon};
use gpui::{Div, Rgba, Stateful, Svg, prelude::*, px, svg};

#[derive(Clone, Copy)]
pub(crate) struct Icon(&'static [u8]);

macro_rules! stroke {
    ($path:literal) => {
        stroke!($path, "0 0 20 20")
    };
    ($path:literal,$bounds:literal) => {
        stroke!($path, $bounds, "1.7")
    };
    ($path:literal,$bounds:literal,$weight:literal) => {
        Icon(
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox=""#,
                $bounds,
                r#"" fill="none" stroke="black" stroke-width=""#,
                $weight,
                r#"" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
                $path,
                r#""/></svg>"#
            )
            .as_bytes(),
        )
    };
}

// 设置图标的外轮廓较靠近边缘，额外预留小尺寸抗锯齿空间。
macro_rules! setting_icon {
    ($path:literal) => {
        stroke!($path, "-1 -1 22 22")
    };
}
pub(crate) const GEAR: Icon = setting_icon!(
    "M8 3 8.6 1.8h2.8L12 3l.3 1.2 1.6.7 1.8-.6 2 2-.7 1.8.7 1.6 1 .4v2.5l-1.6.5-.8 1.3.5 1.5-2 1.8-1.6-.7-1.4.6-.5 1H8.7l-.6-1-1.4-.6-1.6.7-2-1.8.5-1.5-.8-1.3-1.4-.5V10l1.5-.5.6-1.6-.7-1.8 2-2 1.9.7 1.2-.6Z M13.2 10.4a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 1 1 6.4 0"
);
pub(crate) const POINTER: Icon = setting_icon!("M3 2 17 11l-6 .8 3.3 5.2-2.5 1.3-3.2-5.4-4 4Z");
pub(crate) const TRANSLATE: Icon =
    setting_icon!("M2 5h10M7 2v3M10 5q-.7 6-8 10M4 8q1.4 3 5 5M10 18l4.1-10 4.2 10M11.4 15h5.5");
pub(crate) const BOOK: Icon =
    setting_icon!("M10 5Q6.5 2.4 2 3.7v12.8q4.4-1.5 8 1 3.6-2.5 8-1V3.7Q13.5 2.4 10 5v12.5");
pub(crate) const SOUND: Icon =
    setting_icon!("M2 7h3l5-4v14l-5-4H2Z M13.5 7a5 5 0 0 1 0 6M16 4a9 9 0 0 1 0 12");
pub(crate) const PALETTE: Icon = setting_icon!(
    "M10 18a8 8 0 1 1 8-8c0 3-2 3.3-4 3.3-1.6 0-2.1.9-1.6 2.2Q13.5 18 10 18Z M6 7h.2M10 5h.2M14 7h.2M5 11h.2"
);
pub(crate) const KEYBOARD: Icon = setting_icon!(
    "M3 4h14q1.5 0 1.5 1.5v9q0 1.5-1.5 1.5H3q-1.5 0-1.5-1.5v-9Q1.5 4 3 4ZM5 7.5h.1M8.2 7.5h.1M11.4 7.5h.1M14.6 7.5h.1M5 10h.1M8.2 10h.1M11.4 10h.1M14.6 10h.1M7 13h6"
);
pub(crate) const INFO: Icon = setting_icon!("M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0M10 9v5M10 6v.2");
pub(crate) const APP: Icon =
    setting_icon!("M3 3h14q1 0 1 1v12q0 1-1 1H3q-1 0-1-1V4q0-1 1-1ZM2 7h16");
pub(crate) const LOCK: Icon = setting_icon!("M4 9h12v9H4ZM6.5 9V6a3.5 3.5 0 0 1 7 0v3M10 12.5v2");
pub(crate) const HIDDEN: Icon = setting_icon!(
    "M2 2l16 16M6 5q-3 2-4.6 5 5 8 12.6 5M9 4Q15 3 18.6 10l-2 3M7.5 8a3 3 0 0 0 4.5 4"
);
pub(crate) const PLUS: Icon = setting_icon!("M10 3v14M3 10h14");
pub(crate) const ROUTE: Icon = setting_icon!(
    "M6 4a2 2 0 1 1-4 0 2 2 0 1 1 4 0ZM6 16a2 2 0 1 1-4 0 2 2 0 1 1 4 0ZM18 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0ZM4 6v8M6 15l8-7"
);
pub(crate) const GRIP: Icon = stroke!(
    "M7 4h1M12 4h1M7 10h1M12 10h1M7 16h1M12 16h1",
    "0 0 20 20",
    "2.6"
);
pub(crate) const MORE: Icon = stroke!("M3 10h1M9.5 10h1M16 10h1", "0 0 20 20", "2.6");
pub(crate) const BOT: Icon =
    setting_icon!("M3 6h14v11H3ZM10 6V2M8.5 2h3M7 10v2M13 10v2M1 10v3M19 10v3");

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
    fn interface_icons_render_with_clear_edges_and_distinct_directions() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for side in [14, 16, 18, 23, 27, 36] {
            let dimensions = size(DevicePixels(side), DevicePixels(side));
            let mut masks = std::collections::HashSet::new();
            for icon in [
                IMPORT, EXPORT, NEWEST, OLDEST, REFRESH, DOWN, UP, PREVIOUS, NEXT, SEARCH, CLEAR,
                COPY, CHECK, DELETE, GEAR, POINTER, TRANSLATE, BOOK, SOUND, PALETTE, KEYBOARD,
                INFO, APP, LOCK, HIDDEN, PLUS, ROUTE, GRIP, MORE, BOT,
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
                assert!(
                    alpha.iter().any(|&a| a >= 128),
                    "边长 {side}，图标 {}",
                    String::from_utf8_lossy(icon.0)
                );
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
