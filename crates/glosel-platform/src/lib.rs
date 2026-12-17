//! Windows 事件、只读选区和手动取词的系统边界。
#[cfg(windows)]
mod app_icon;
#[cfg(windows)]
mod running;
#[cfg(windows)]
pub use running::running_applications;
#[cfg(windows)]
pub mod copy;
#[cfg(windows)]
mod credentials;
#[cfg(windows)]
pub use app_icon::application_icon;
#[cfg(windows)]
pub use credentials::{CredentialBackup, CredentialError, CredentialTarget, google_api_key};
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod selection;
#[cfg(windows)]
pub mod speech;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
pub use startup::{
    DataProfile, Instance, autostart_enabled, config_dir, enable_autostart, open_config_dir,
    open_dictionary_dir, publish_config, set_autostart,
};
#[cfg(windows)]
mod timing;
#[cfg(windows)]
mod vscode;
#[cfg(windows)]
pub use desktop::{
    Command, ICON_PADDING, ICON_RADIUS, ICON_SIZE, Listening, POPUP_PADDING, POPUP_RADIUS,
    PopupPlacement, Tray, WindowCheck, check_hotkeys, hide_icon, hide_popup, icon_hit_test,
    position_popup, position_popup_at, shifted_digit, show_icon, show_icon_with_check,
};
#[cfg(windows)]
pub use selection::{Foreground, SelectionError, SelectionSnapshot, SelectionSource};
#[cfg(windows)]
pub use timing::SelectionTimings;
#[cfg(windows)]
pub use vscode::{is_installed_vscode, launch_vscode};

/// 按所在屏幕 DPI 折算尺寸。优先放在光标后方，空间不足时翻转并限制到工作区内。
#[cfg(any(windows, test))]
fn popup_axis(cursor: i32, logical: i32, start: i32, end: i32, dpi: i32) -> (i32, i32) {
    let extent = (logical * dpi / 96).min(end - start);
    let gap = 12 * dpi / 96;
    let after = cursor + gap;
    let before = cursor - gap - extent;
    let origin = if after + extent <= end { after } else { before };
    (origin.clamp(start, end - extent), extent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_respects_negative_origins_and_tiny_work_areas() {
        assert_eq!(popup_axis(-600, 360, -1920, 0, 96), (-588, 360));
        assert_eq!(popup_axis(-5, 360, -1920, 0, 144), (-563, 540));
        assert_eq!(popup_axis(15, 360, 0, 220, 96), (0, 220));
        assert_eq!(popup_axis(800, 320, 0, 840, 96), (468, 320));
    }

    #[test]
    fn both_popup_sizes_flip_at_each_corner_across_displays() {
        for (dpi, gap, w, demo, query) in [
            (96, 12, 390, 290, 185),
            (120, 15, 487, 362, 231),
            (144, 18, 585, 435, 277),
            (192, 24, 780, 580, 370),
        ] {
            for (left, top) in [(0, 0), (-1920, -200), (1920, 80)] {
                for (logical, expected) in [(290, demo), (185, query)] {
                    let right = left + 1920;
                    let bottom = top + 1040;
                    for (x, px) in [(left, left + gap), (right - 1, right - 1 - gap - w)] {
                        for (y, py) in [(top, top + gap), (bottom - 1, bottom - 1 - gap - expected)]
                        {
                            assert_eq!(popup_axis(x, 390, left, right, dpi), (px, w));
                            assert_eq!(popup_axis(y, logical, top, bottom, dpi), (py, expected));
                        }
                    }
                }
            }
        }
    }
}
