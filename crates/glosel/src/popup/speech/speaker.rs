//! 发音按钮始终占用同一块空间。只改变两道声波的透明度，不缩放喇叭或文字。
use gpui::{Animation, AnimationExt, Div, Rgba, div, prelude::*, px, svg};
use std::{f32::consts::TAU, time::Duration};

const BODY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
    <path d="M1 5.5h3l4-3.4v11.8l-4-3.4H1z" stroke="black" fill="none" stroke-width="1.4" stroke-linejoin="round"/>
</svg>"#;
const INNER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
    <path d="M10.5 5.6a3.8 3.8 0 0 1 0 4.8" stroke="black" fill="none" stroke-width="1.4" stroke-linecap="round"/>
</svg>"#;
const OUTER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
    <path d="M12.7 3.5a6.8 6.8 0 0 1 0 9" stroke="black" fill="none" stroke-width="1.4" stroke-linecap="round"/>
</svg>"#;

fn waves(icon: Div, ink: Rgba, inner: f32, outer: f32) -> Div {
    icon.children([(INNER, inner), (OUTER, outer)].map(|(path, alpha)| {
        svg()
            .data(path)
            .absolute()
            .inset_0()
            .size_full()
            .text_color(ink)
            .opacity(alpha)
    }))
}

fn pulse(phase: f32) -> f32 {
    0.56 - 0.44 * (phase * TAU).cos()
}

pub(super) fn icon(ink: Rgba, playing: bool) -> impl IntoElement {
    let icon = div()
        .relative()
        .flex_none()
        .size(px(16.))
        .child(svg().data(BODY).size_full().text_color(ink));
    if !playing {
        return waves(icon, ink, 1., 1.).into_any_element();
    }
    icon.with_animation(
        "sound-waves",
        Animation::new(Duration::from_millis(680))
            .repeat()
            .with_max_fps(24.),
        move |icon, phase| waves(icon, ink, pulse(phase + 0.25), pulse(phase)),
    )
    .into_any_element()
}
