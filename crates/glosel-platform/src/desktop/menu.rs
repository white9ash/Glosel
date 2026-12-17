//! 托盘线程独占菜单句柄。返回编号仅映射固定动作。
use super::Command;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::*,
};

const LABELS: [&str; 6] = [
    "启用划词图标",
    "生词本",
    "设置",
    "启动 VS Code（读屏优化）",
    "关于 Glosel",
    "退出",
];

fn action(id: i32, enabled: bool) -> Option<Command> {
    match id {
        1 => Some(Command::ToggleIcon(!enabled)),
        2 => Some(Command::Vocabulary),
        3 => Some(Command::Preferences),
        4 => Some(Command::LaunchVsCode(None)),
        5 => Some(Command::About),
        6 => Some(Command::Quit),
        _ => None,
    }
}

pub(super) fn show(owner: HWND, enabled: bool) -> Option<Command> {
    let mut point = POINT::default();
    // SAFETY: owner 为当前线程拥有的隐藏窗口，系统在调用中复制字符串。
    // 只同步使用临时菜单，无论取消、成功或构造失败均在本线程销毁。
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let ready = LABELS.iter().enumerate().all(|(i, label)| {
            let wide = label.encode_utf16().chain([0]).collect::<Vec<_>>();
            let flags = if i == 0 && enabled {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            AppendMenuW(menu, flags | MF_STRING, i + 1, wide.as_ptr()) != 0
        });
        let id = if ready {
            SetForegroundWindow(owner);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                owner,
                std::ptr::null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            choice
        } else {
            0
        };
        DestroyMenu(menu);
        action(id, enabled)
    }
}

#[test]
fn b19_menu_order_toggle_and_cancel() {
    assert_eq!(
        LABELS,
        [
            "启用划词图标",
            "生词本",
            "设置",
            "启动 VS Code（读屏优化）",
            "关于 Glosel",
            "退出"
        ]
    );
    assert!(matches!(action(1, false), Some(Command::ToggleIcon(true))));
    assert!(matches!(action(1, true), Some(Command::ToggleIcon(false))));
    assert!(matches!(action(2, true), Some(Command::Vocabulary)));
    assert!(matches!(action(3, true), Some(Command::Preferences)));
    assert!(matches!(action(4, true), Some(Command::LaunchVsCode(None))));
    assert!(matches!(action(5, true), Some(Command::About)));
    assert!(matches!(action(6, true), Some(Command::Quit)));
    assert!(action(0, true).is_none());
}
