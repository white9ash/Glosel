//! 本地程序图标只用于设置列表，不能用于判定程序身份或授权。
use std::{mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, SelectObject,
    },
    Storage::FileSystem::GetDriveTypeW,
    UI::{
        Shell::ExtractIconExW,
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx},
    },
};

/// 在后台从本地固定磁盘上的程序提取 32 × 32 BGRA 图标。路径不可用时由界面回退。
pub fn application_icon(path: &str) -> Option<Vec<u8>> {
    let bytes = path.as_bytes();
    if bytes.len() < 7
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || path.contains('\0')
        || !path.to_ascii_lowercase().ends_with(".exe")
    {
        return None;
    }
    const DRIVE_FIXED: u32 = 3;
    let root = [u16::from(bytes[0]), 58, 92, 0];
    // SAFETY: 盘符根路径以 NUL 结尾，调用期间数组有效。
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return None;
    }
    let path = Path::new(path);
    // 不跟随指向网络共享的目录链接，也不主动下载云端占位文件。
    let parts = path.ancestors().collect::<Vec<_>>();
    for part in parts.into_iter().rev().skip(1) {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        if part.symlink_metadata().ok()?.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
            != 0
        {
            return None;
        }
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut icon = ptr::null_mut();
    // SAFETY: 路径以 NUL 结尾，只请求一个大图标，输出指针独占且可写。
    if unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut icon, ptr::null_mut(), 1) } != 1
        || icon.is_null()
    {
        return None;
    }
    const SIDE: i32 = 32;
    const LEN: usize = 32 * 32 * 4;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIDE,
            biHeight: -SIDE,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = ptr::null_mut();
    // SAFETY: 所有 GDI 句柄都在本线程创建、使用和释放。32 位无压缩顶向下 DIB
    // 的每行正好 128 字节。恢复原位图并同步 GDI 后才复制像素，最后释放各自的资源。
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, ptr::null_mut(), 0);
        let mut result = None;
        if !dc.is_null() && !bitmap.is_null() && !data.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                ptr::write_bytes(data.cast::<u8>(), 0, LEN);
                let ok = DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, ptr::null_mut(), DI_NORMAL);
                SelectObject(dc, old);
                if GdiFlush() != 0 && ok != 0 {
                    let pixels = std::slice::from_raw_parts(data.cast::<u8>(), LEN);
                    if pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
                        result = Some(pixels.to_vec());
                    }
                }
            }
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DestroyIcon(icon);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::application_icon;
    #[test]
    fn skip_non_local_or_non_program_icons() {
        for name in [
            r"\\server\share\code.exe",
            "Code.exe",
            r"C:\example.txt",
            "C:\\bad\0.exe",
        ] {
            assert!(application_icon(name).is_none());
        }
    }
}
