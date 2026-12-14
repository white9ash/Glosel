//! 仅限新建的非交互窗口站。创建或验证失败必须在访问剪贴板前停止。
use super::*;
use std::{io, process::Command, ptr::null};
use windows_sys::Win32::{
    System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::{
        CWF_CREATE_ONLY, WINSTA_ACCESSCLIPBOARD, WINSTA_ACCESSGLOBALATOMS, WINSTA_CREATEDESKTOP,
        WINSTA_READATTRIBUTES, WSF_VISIBLE,
    },
};

#[test]
#[ignore = "需允许创建非交互窗口站，禁止回退到当前桌面"]
fn isolated_clipboard() {
    // 窗口站对进程全局生效，子进程只运行此项，进程退出时由系统回收窗口站和桌面。
    const CHILD: &str = "GLOSEL_STATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "copy::snapshot::station::isolated_clipboard",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(result.success(), "隔离测试失败");
        return;
    }
    enter_station();
    let window = Window::new().unwrap();
    {
        let lock = window.lock().unwrap();
        assert!(lock.formats().unwrap().is_empty());
        // SAFETY: 仅在已验证的新建非交互窗口站内，以当前持锁窗口建立初始所有权。
        assert_ne!(unsafe { EmptyClipboard() }, 0);
    }
    probe::isolated(window).unwrap();
}

fn enter_station() {
    let name: Vec<_> = format!("GloselTest-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    let rights = WINSTA_ACCESSCLIPBOARD
        | WINSTA_ACCESSGLOBALATOMS
        | WINSTA_CREATEDESKTOP
        | WINSTA_READATTRIBUTES;
    // SAFETY: 创建全新、不继承、非交互的窗口站，拒绝打开已有窗口站。
    // 仅设置本测试子进程和当前线程的对象，不切换输入桌面。
    unsafe {
        let station = CreateWindowStationW(name.as_ptr(), CWF_CREATE_ONLY, rights as u32, null());
        assert!(
            !station.is_null(),
            "新建隔离站失败，未访问剪贴板：{}",
            io::Error::last_os_error()
        );
        assert_ne!(
            SetProcessWindowStation(station),
            0,
            "设置窗口站失败：{}",
            io::Error::last_os_error()
        );
        let desk = CreateDesktopW(
            windows_sys::core::w!("GloselTest"),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(
            !desk.is_null(),
            "新建测试桌面失败：{}",
            io::Error::last_os_error()
        );
        assert_ne!(
            SetThreadDesktop(desk),
            0,
            "设置测试桌面失败：{}",
            io::Error::last_os_error()
        );
        assert_eq!(GetThreadDesktop(GetCurrentThreadId()), desk);
        assert_eq!(GetProcessWindowStation(), station);
        let mut flags = USEROBJECTFLAGS::default();
        assert_ne!(
            GetUserObjectInformationW(
                station,
                UOI_FLAGS,
                std::ptr::from_mut(&mut flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                null_mut()
            ),
            0
        );
        assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0, "禁止使用交互窗口站");
    }
}
