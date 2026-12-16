//! 翻译弹窗标题栏的 Glosel 标志。
use gpui::{prelude::*, *};

// 在 24 × 24 画布上把 G 的左下弧延伸成对话气泡的尾角，内横笔保留清晰的开口。
fn outline(bounds: Bounds<Pixels>) -> anyhow::Result<Path> {
    let unit = bounds.size.width.min(bounds.size.height) / 24.;
    let at = |x: f32, y: f32| bounds.center() + point(unit * (x - 12.), unit * (y - 12.));
    let mut g = PathBuilder::fill();
    g.move_to(at(18.6, 7.9));
    g.line_to(at(17.1, 9.));
    g.curve_to(at(16.4, 8.9), at(16.7, 9.3));
    g.cubic_bezier_to(at(7., 11.6), at(13.5, 4.9), at(7., 6.8));
    g.cubic_bezier_to(at(16.95, 13.45), at(7., 17.7), at(15., 18.8));
    g.line_to(at(12.5, 13.45));
    g.curve_to(at(12., 12.95), at(12., 13.45));
    g.line_to(at(12., 11.35));
    g.curve_to(at(12.5, 10.85), at(12., 10.85));
    g.line_to(at(19.45, 10.85));
    g.curve_to(at(20., 11.4), at(20., 10.85));
    g.cubic_bezier_to(at(9., 18.85), at(20., 17.15), at(14.7, 20.85));
    g.line_to(at(4.98, 20.25));
    g.curve_to(at(4.35, 19.62), at(4.1, 20.55));
    g.line_to(at(5.45, 15.95));
    g.cubic_bezier_to(at(4.2, 11.6), at(4.65, 14.7), at(4.2, 13.25));
    g.cubic_bezier_to(at(18.7, 7.2), at(4.2, 3.8), at(14.3, 1.05));
    g.curve_to(at(18.6, 7.9), at(19., 7.6));
    g.close();
    g.build()
}

pub(super) fn mark(ink: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| match outline(bounds) {
            Ok(path) => window.paint_path(path, ink),
            Err(error) => tracing::warn!(%error, "无法绘制 Glosel 标志"),
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::outline;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn popup_mark_builds_at_fractional_origins() {
        for x in [24., 24.25, 24.5, 24.75] {
            let bounds = Bounds::new(point(px(x), px(18.)), size(px(20.), px(20.)));
            assert!(outline(bounds).is_ok());
        }
    }
}
