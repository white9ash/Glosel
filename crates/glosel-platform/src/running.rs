//! 在用户主动打开选择器时枚举可见顶层应用。只读程序路径，不读取窗口标题或选区。
use crate::copy::image_path;
use std::collections::BTreeSet;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible,
        WS_EX_TOOLWINDOW,
    },
};

unsafe extern "system" fn collect(hwnd: HWND, data: isize) -> i32 {
    let mut id = 0;
    // SAFETY: 系统提供当前被枚举的窗口，进程 ID 使用本地可写变量接收。
    unsafe {
        if IsWindowVisible(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return 1;
        }
        GetWindowThreadProcessId(hwnd, &mut id);
    }
    if id != 0 && id != std::process::id() {
        // SAFETY: EnumWindows 同步调用此回调，data 指向调用方在枚举期间独占的集合。
        unsafe { &mut *(data as *mut BTreeSet<u32>) }.insert(id);
    }
    1
}

fn unique(paths: impl Iterator<Item = String>) -> Vec<String> {
    let mut paths = paths
        .filter(|p| p.to_ascii_lowercase().ends_with(".exe"))
        .collect::<Vec<_>>();
    paths.sort_by_cached_key(|path| {
        (
            path.rsplit('\\').next().unwrap_or_default().to_lowercase(),
            path.to_lowercase(),
        )
    });
    paths.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    paths
}

/// 列出具有可见窗口的应用程序，按文件名排序，跳过无法查询的进程。
pub fn running_applications() -> std::io::Result<Vec<String>> {
    let mut ids = BTreeSet::<u32>::new();
    // SAFETY: 仅传递当前栈上的集合给同步回调，指针不会在枚举结束后保留。
    if unsafe { EnumWindows(Some(collect), std::ptr::from_mut(&mut ids) as isize) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unique(ids.into_iter().filter_map(image_path)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn different_paths_with_same_name_are_distinct() {
        let result = super::unique(
            [
                r"C:\a\Zoom.exe",
                r"C:\a\app.exe",
                r"c:\A\APP.EXE",
                r"D:\b\app.exe",
                "other.dll",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(result, [r"C:\a\app.exe", r"D:\b\app.exe", r"C:\a\Zoom.exe"]);
    }
}
