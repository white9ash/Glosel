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

fn typography(window: &mut Window, cx: &App) -> (Theme, SharedString) {
    let style = cx
        .try_global::<Preview>()
        .filter(|v| v.0 == window.window_handle().window_id())
        .map(|v| &v.1)
        .or_else(|| cx.try_global::<Style>());
    window.set_rem_size(px(style.map_or(16, |s| s.size) as f32));
    (
        style.map_or(Theme::System, |s| s.mode),
        style.map_or_else(|| SYSTEM_FONT.into(), |s| s.family.clone()),
    )
}

pub(crate) fn resolve(window: &mut Window, cx: &App) -> (Palette, SharedString) {
    let (mode, font) = typography(window, cx);
    (Palette::new(mode, window.appearance()), font)
}

fn colors(mode: Theme, system: WindowAppearance) -> impl Fn(u32, u32) -> Rgba {
    let dark = match mode {
        Theme::System => matches!(
            system,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
        Theme::Dark => true,
        Theme::Light => false,
    };
    move |light, night| rgb(if dark { night } else { light })
}

// 划词弹窗、设置和生词本共用同一组文字、表面与交互颜色。
#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub surface: Rgba,
    pub toolbar: Rgba,
    pub tint: Rgba,
    pub input: Rgba,
    pub border: Rgba,
    pub divider: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    /// 日期、摘要等次要信息，保证选中、悬停和按下时仍可读。
    pub secondary: Rgba,
    pub accent: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub highlight: Rgba,
    pub success: Rgba,
    pub warn: Rgba,
    pub mark: Rgba,
    pub danger: Rgba,
    pub danger_bg: Rgba,
    pub on_accent: Rgba,
}

impl Palette {
    pub(crate) fn new(mode: Theme, system: WindowAppearance) -> Self {
        let pair = colors(mode, system);
        Self {
            surface: pair(0xffffff, 0x292929),
            toolbar: pair(0xf6f6f6, 0x222222),
            tint: pair(0xf0f5fa, 0x313e4a),
            input: pair(0xf7f8fa, 0x333436),
            border: pair(0xc8cbd0, 0x57585b),
            divider: pair(0xe6e6e6, 0x3d3d3d),
            text: pair(0x1b1b1b, 0xf5f5f5),
            muted: pair(0x5a5c60, 0xbfc1c5),
            secondary: pair(0x60656c, 0xadb4bc),
            accent: pair(0x005a9e, 0x89d4ff),
            hover: pair(0xe9eaec, 0x38393b),
            pressed: pair(0xdce2e9, 0x414448),
            highlight: pair(0xcce4fc, 0x214f73),
            success: pair(0x11663b, 0x8adba8),
            warn: pair(0x945006, 0xffcf86),
            mark: pair(0x245f94, 0xa2d0fa),
            danger: pair(0x963a25, 0xffb7a8),
            danger_bg: pair(0xffefea, 0x502d29),
            on_accent: pair(0xffffff, 0x112d41),
        }
    }
}

// 桌面图标与弹窗标记分别配色。每一对颜色从上到下组成同方向的渐变。
#[derive(Clone, Copy)]
pub(crate) struct IconColors {
    pub ink: Rgba,
    pub normal: [Rgba; 2],
    pub hover: [Rgba; 2],
    pub pressed: [Rgba; 2],
}

impl IconColors {
    pub(crate) fn resolve(window: &mut Window, cx: &App) -> Self {
        let (mode, _) = typography(window, cx);
        Self::new(mode, window.appearance())
    }

    fn new(mode: Theme, system: WindowAppearance) -> Self {
        let pair = colors(mode, system);
        Self {
            ink: pair(0xffffff, 0xebf5ff),
            normal: [pair(0x406e99, 0x465f79), pair(0x30567d, 0x32485f)],
            hover: [pair(0x4776a1, 0x506d8b), pair(0x38638c, 0x3c5771)],
            pressed: [pair(0x335c83, 0x394f66), pair(0x2b4e70, 0x2c4055)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IconColors, Palette, Theme, WindowAppearance};
    #[test]
    fn b20_fixed_themes_override_system_and_keep_text_readable() {
        let light = Palette::new(Theme::Light, WindowAppearance::Dark);
        let dark = Palette::new(Theme::Dark, WindowAppearance::Light);
        assert_ne!(light.toolbar, dark.toolbar);
        for (appearance, p) in [
            (WindowAppearance::Light, light),
            (WindowAppearance::VibrantLight, light),
            (WindowAppearance::Dark, dark),
            (WindowAppearance::VibrantDark, dark),
        ] {
            assert_eq!(Palette::new(Theme::System, appearance).toolbar, p.toolbar);
            let icon = IconColors::new(Theme::System, appearance);
            for (fg, bg) in [
                (p.text, p.surface),
                (p.text, p.toolbar),
                (p.text, p.input),
                (p.muted, p.input),
                (p.accent, p.input),
                (p.text, p.tint),
                (p.text, p.highlight),
                (p.text, p.hover),
                (p.text, p.pressed),
                (p.muted, p.toolbar),
                (p.muted, p.surface),
                (p.muted, p.highlight),
                (p.muted, p.tint),
                (p.muted, p.hover),
                (p.muted, p.pressed),
                (p.secondary, p.surface),
                (p.secondary, p.toolbar),
                (p.secondary, p.tint),
                (p.secondary, p.hover),
                (p.secondary, p.pressed),
                (p.mark, p.surface),
                (p.warn, p.surface),
                (p.warn, p.toolbar),
                (p.warn, p.tint),
                (p.accent, p.surface),
                (p.accent, p.tint),
                (p.accent, p.toolbar),
                (p.accent, p.hover),
                (p.accent, p.pressed),
                (p.accent, p.highlight),
                (p.on_accent, p.accent),
                (p.danger, p.surface),
                (p.danger, p.toolbar),
                (p.danger, p.pressed),
                (p.danger, p.danger_bg),
            ]
            .into_iter()
            .chain(
                [icon.normal, icon.hover, icon.pressed]
                    .into_iter()
                    .flatten()
                    .map(|bg| (icon.ink, bg)),
            ) {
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
