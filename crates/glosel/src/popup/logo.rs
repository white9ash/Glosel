//! 弹窗专用的 Glosel 字标。轮廓随程序嵌入，不依赖系统字体或用户的正文字体。
use gpui::{Rgba, Role, prelude::*, px, svg};

const WORDMARK: &[u8] = include_bytes!("../../assets/glosel.svg");
const WIDTH: f32 = 60.;
const HEIGHT: f32 = 20.;

pub(super) fn wordmark(ink: Rgba) -> impl IntoElement {
    svg()
        .data(WORDMARK)
        .id("glosel-wordmark")
        .role(Role::Image)
        .aria_label("Glosel")
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .text_color(ink)
}

#[cfg(test)]
mod tests {
    use super::{HEIGHT, WIDTH, WORDMARK};
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::Arc;

    #[test]
    fn wordmark_keeps_six_separate_letters_at_popup_scales() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(WORDMARK).unwrap();
        for scale in [1., 1.25, 1.5, 2.] {
            let width = (WIDTH * scale) as usize;
            let height = (HEIGHT * scale) as usize;
            let dimensions = size(DevicePixels(width as i32), DevicePixels(height as i32));
            let image = renderer
                .render_parsed(&svg, SvgSize::Size(dimensions))
                .unwrap();
            assert_eq!(image.size(0), dimensions);
            let pixels = image.as_bytes(0).unwrap();
            // 以半透明度为界扫描列，检查六个字母彼此分开，左右边缘留白。
            let ink: Vec<_> = (0..width)
                .map(|x| (0..height).any(|y| pixels[(y * width + x) * 4 + 3] >= 128))
                .collect();
            assert!(!ink[0] && !ink[width - 1]);
            assert_eq!(
                ink.windows(2).filter(|pair| !pair[0] && pair[1]).count(),
                6,
                "scale={scale}"
            );
        }
    }
}
