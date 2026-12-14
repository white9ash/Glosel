//! 按窗口解析系统外观，跟随系统时不缓存深浅色状态。
use glosel_core::config::{Appearance, Theme};
use gpui::{App, Global, Rgba, SharedString, Window, WindowAppearance, px, rgb};

const SYSTEM_FONT: &str = ".SystemUIFont";

struct Style {
    mode: Theme,
    family: SharedString,
    size: u8,
}
impl Global for Style {}

struct Preview(gpui::WindowId, Style);
impl Global for Preview {}
pub(crate) fn install(cx: &mut App, appearance: &Appearance) {
    let style = build(cx, appearance);
    cx.set_global(style);
}
pub(crate) fn preview(cx: &mut App, window: gpui::WindowId, appearance: &Appearance) {
    let style = build(cx, appearance);
    cx.set_global(Preview(window, style));
}
fn build(cx: &App, appearance: &Appearance) -> Style {
    let family = if appearance.font_family.is_empty() {
        None
    } else {
        cx.text_system()
            .all_font_names()
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(&appearance.font_family))
    };
    Style {
        mode: appearance.theme,
        family: family.map(Into::into).unwrap_or_else(|| SYSTEM_FONT.into()),
        size: appearance.font_size,
    }
}

pub(crate) fn resolve(window: &mut Window, cx: &App) -> (Palette, SharedString) {
    let style = cx
        .try_global::<Preview>()
        .filter(|v| v.0 == window.window_handle().window_id())
        .map(|v| &v.1)
        .or_else(|| cx.try_global::<Style>());
    window.set_rem_size(px(style.map_or(16, |s| s.size) as f32));
    (
        Palette::new(style.map_or(Theme::System, |s| s.mode), window.appearance()),
        style.map_or_else(|| SYSTEM_FONT.into(), |s| s.family.clone()),
    )
}

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub bg: Rgba,
    pub panel: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub border: Rgba,
    pub accent: Rgba,
    pub tint: Rgba,
    pub hover: Rgba,
    pub highlight: Rgba,
    pub warn: Rgba,
    pub favorite: Rgba,
    pub favorite_hover: Rgba,
    pub danger: Rgba,
    pub danger_bg: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
}
impl Palette {
    fn new(mode: Theme, system: WindowAppearance) -> Self {
        let dark = match mode {
            Theme::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Theme::Dark => true,
            Theme::Light => false,
        };
        let pair = |light, night| rgb(if dark { night } else { light });
        Self {
            bg: pair(0xf5f8f7, 0x142020),
            panel: pair(0xffffff, 0x1d2b2b),
            text: pair(0x192f35, 0xecf6f1),
            muted: pair(0x526963, 0xb2c6c2),
            border: pair(0xc3d7d1, 0x46615d),
            accent: pair(0x096051, 0x92edd3),
            tint: pair(0xe0f1eb, 0x22443e),
            hover: pair(0xc9ebdf, 0x30544c),
            highlight: pair(0xbde8db, 0x306458),
            warn: pair(0x805016, 0xffd398),
            favorite: pair(0xf8f1dd, 0x453921),
            favorite_hover: pair(0xf5e7bc, 0x584628),
            danger: pair(0x963a25, 0xffb7a8),
            danger_bg: pair(0xffefea, 0x502d29),
            primary: pair(0x116b5b, 0x91e2cb),
            on_primary: pair(0xffffff, 0x103831),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Palette, Theme, WindowAppearance};
    #[test]
    fn b20_fixed_themes_override_system_and_keep_text_readable() {
        let light = Palette::new(Theme::Light, WindowAppearance::Dark);
        let dark = Palette::new(Theme::Dark, WindowAppearance::Light);
        assert_ne!(light.bg, dark.bg);
        for (appearance, p) in [
            (WindowAppearance::Light, light),
            (WindowAppearance::VibrantLight, light),
            (WindowAppearance::Dark, dark),
            (WindowAppearance::VibrantDark, dark),
        ] {
            assert_eq!(Palette::new(Theme::System, appearance).bg, p.bg);
            for (fg, bg) in [
                (p.text, p.bg),
                (p.muted, p.panel),
                (p.accent, p.tint),
                (p.warn, p.favorite),
                (p.danger, p.danger_bg),
                (p.on_primary, p.primary),
            ] {
                let luminance = |v: gpui::Rgba| {
                    let linear = |n: f32| {
                        if n <= 0.04045 {
                            n / 12.92
                        } else {
                            ((n + 0.055) / 1.055).powf(2.4)
                        }
                    };
                    0.2126 * linear(v.r) + 0.7152 * linear(v.g) + 0.0722 * linear(v.b)
                };
                let a = luminance(fg);
                let b = luminance(bg);
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
            }
        }
    }
}
