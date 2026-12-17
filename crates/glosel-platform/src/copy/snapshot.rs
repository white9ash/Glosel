//! 只支持已知的、可逐字节复制的 HGLOBAL 格式，拒绝未知或无法完整备份的内容。
use super::CopyError;
#[cfg(test)]
mod probe;
#[cfg(test)]
mod station;
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, GlobalFree, HGLOBAL, HWND, SetLastError},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT},
    },
    UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
};

const LIMIT: usize = 16 * 1024 * 1024;
const UNICODE: u32 = CF_UNICODETEXT as u32;

pub(super) struct Window(HWND);
pub(super) struct Locked<'a> {
    _window: &'a Window,
}
pub(super) struct Snapshot(Vec<(u32, Block)>);
struct Block(HGLOBAL);

impl Block {
    fn duplicate(bytes: &[u8]) -> Result<Self, CopyError> {
        if bytes.is_empty() {
            return Err(CopyError::UnsafeSnapshot);
        }
        // SAFETY: 按切片长度分配可移动内存，独占写入后立即解锁。失败由 Block 回收。
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()));
            if block.0.is_null() {
                return Err(CopyError::UnsafeSnapshot);
            }
            let dst = GlobalLock(block.0);
            if dst.is_null() {
                return Err(CopyError::UnsafeSnapshot);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
            GlobalUnlock(block.0);
            Ok(block)
        }
    }
}

impl Window {
    pub(super) fn new() -> Result<Self, CopyError> {
        // SAFETY: 在取词线程创建不可见的消息窗口，使用系统内建类，析构时在同线程销毁。
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                null_mut(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(CopyError::Unavailable);
        }
        Ok(Self(hwnd))
    }

    pub(super) fn lock(&self) -> Result<Locked<'_>, CopyError> {
        let deadline = Instant::now() + Duration::from_millis(80);
        loop {
            // SAFETY: 窗口与调用线程相同，只有成功时才构造负责 CloseClipboard 的守卫。
            if unsafe { OpenClipboard(self.0) } != 0 {
                return Ok(Locked { _window: self });
            }
            if Instant::now() >= deadline {
                return Err(CopyError::Unavailable);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: 所有锁已释放，窗口属于本线程。
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: 守卫的生命周期保证打开剪贴板的窗口仍有效。
        unsafe {
            CloseClipboard();
        }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: 仅释放本进程分配且没有移交给系统的块。
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

pub(super) fn sequence() -> u32 {
    // SAFETY: 查询序号不需要打开剪贴板。
    unsafe { GetClipboardSequenceNumber() }
}

const MAX_FORMATS: usize = 32;

// Chromium 把网页自定义格式映射为有界的十进制编号。按确切名称识别，不能只看前缀。
fn web_custom_format(name: &str) -> bool {
    name.strip_prefix("Web Custom Format").is_some_and(|index| {
        !index.is_empty()
            && index.len() <= 2
            && (index.len() == 1 || !index.starts_with('0'))
            && index.bytes().all(|c| c.is_ascii_digit())
            && index.parse::<usize>().is_ok_and(|n| n < MAX_FORMATS)
    })
}

fn supported(format: u32, name: &str) -> bool {
    [CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT, CF_LOCALE]
        .map(u32::from)
        .contains(&format)
        || ((0xc000..=0xffff).contains(&format)
            && (web_custom_format(name)
                || matches!(
                    name,
                    "HTML Format"
                        // Chromium 在同一批中写入页面标识和来源网址。两个数据块都按原字节备份，
                        // 不解析、不输出，也不从其他格式推断或重新构造来源。
                        | "Chromium internal source RFH token"
                        | "Chromium internal source URL"
                        | "UniformResourceLocatorW"
                        | "UniformResourceLocator"
                        | "text/x-moz-url"
                        | "Bookmark List"
                        | "Web Custom Format Map"
                        | "Rich Text Format"
                        | "UTF8_STRING"
                        | "text/html"
                        | "Chromium Web Custom MIME Data Format"
                        | "Chromium Web Custom MIME Data Format Map"
                        | "Chromium Web Custom MIME Data Format 0"
                        | "Chromium Web Custom MIME Data Format 1"
                        | "ExcludeClipboardContentFromMonitorProcessing"
                        | "CanIncludeInClipboardHistory"
                        | "CanUploadToCloudClipboard"
                )))
}

fn notepad_metadata(format: u32, name: &str) -> bool {
    format >= 0xc000 && matches!(name, "DataObject" | "Ole Private Data")
}

fn plain_text_formats(formats: &[u32]) -> bool {
    formats.contains(&UNICODE) && formats.iter().all(|&id| id < 0xc000 && supported(id, ""))
}

fn decode(bytes: &[u8]) -> Result<String, CopyError> {
    let mut utf16 = Vec::new();
    for pair in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit == 0 {
            return String::from_utf16(&utf16).map_err(|_| CopyError::Unavailable);
        }
        utf16.push(unit);
    }
    Err(CopyError::Unavailable)
}

pub(super) fn verify_update(
    copied: u32,
    owner: HWND,
    current: u32,
    current_owner: HWND,
) -> Result<(), CopyError> {
    if copied == 0 || current == 0 || owner.is_null() {
        return Err(CopyError::RestoreFailed);
    }
    if copied != current {
        return Err(CopyError::Changed);
    }
    if current_owner.is_null() {
        return Err(CopyError::RestoreFailed);
    }
    if owner != current_owner {
        return Err(CopyError::Changed);
    }
    Ok(())
}

impl Locked<'_> {
    pub(super) fn owner(&self) -> HWND {
        // SAFETY: 只比较系统借用的窗口句柄，不接管所有权。
        unsafe { GetClipboardOwner() }
    }

    fn formats(&self) -> Result<Vec<u32>, CopyError> {
        let mut result = Vec::new();
        let mut id = 0;
        let mut notepad_text = false;
        // SAFETY: 独占剪贴板时枚举；注册格式名称使用已分配的 UTF-16 输出缓冲区。
        unsafe {
            loop {
                SetLastError(0);
                id = EnumClipboardFormats(id);
                if id == 0 {
                    if GetLastError() != 0 {
                        return Err(CopyError::UnsafeSnapshot);
                    }
                    break;
                }
                let mut name = [0u16; 256];
                let len = if id >= 0xc000 {
                    GetClipboardFormatNameW(id, name.as_mut_ptr(), 256)
                } else {
                    0
                };
                let name = String::from_utf16_lossy(&name[..len as usize]);
                // OLE 对象引用只能由原所有者提供，不能作为 HGLOBAL 字节重放。
                // 仅对记事本的已知文本格式保留可粘贴数据，其他来源仍拒绝。
                let marker = id >= 0xc000 && name == "EnterpriseDataProtectionId";
                if marker || notepad_metadata(id, &name) {
                    if !super::native::notepad_owner(self.owner()) {
                        return Err(CopyError::UnsafeSnapshot);
                    }
                    if marker {
                        // 仅限 WIP 明确关闭时记事本声明但没有实际载荷的标记。
                        // 存在任何数据、系统报错或策略未知均放弃复制。
                        use windows::Security::EnterpriseData::ProtectionPolicyManager;
                        if !matches!(ProtectionPolicyManager::IsProtectionEnabled(), Ok(false)) {
                            return Err(CopyError::UnsafeSnapshot);
                        }
                        SetLastError(0);
                        if !GetClipboardData(id).is_null() || GetLastError() != 0 {
                            return Err(CopyError::UnsafeSnapshot);
                        }
                    }
                    notepad_text = true;
                    continue;
                }
                if !supported(id, &name) || result.len() >= MAX_FORMATS {
                    tracing::info!(stage = "format", id, "不支持的备份格式");
                    return Err(CopyError::UnsafeSnapshot);
                }
                result.push(id);
            }
        }
        if notepad_text && !plain_text_formats(&result) {
            return Err(CopyError::UnsafeSnapshot);
        }
        Ok(result)
    }

    fn read<T>(
        &self,
        id: u32,
        budget: usize,
        consume: impl FnOnce(&[u8]) -> Result<T, CopyError>,
    ) -> Result<T, CopyError> {
        // SAFETY: 仅处理已知 HGLOBAL 格式。保持剪贴板打开，按实际容量限制读取，
        // 闭包无法带出借用。系统持有原始内存，调用者只短暂加锁。
        unsafe {
            SetLastError(0);
            let handle = GetClipboardData(id);
            if handle.is_null() {
                let error = GetLastError();
                tracing::info!(stage = "data", error, id);
                return Err(CopyError::Unavailable);
            }
            let len = GlobalSize(handle);
            if len == 0 || len > budget {
                tracing::info!(stage = "size", id);
                return Err(CopyError::Unavailable);
            }
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                let error = GetLastError();
                tracing::info!(stage = "lock-block", error, id);
                return Err(CopyError::Unavailable);
            }
            let result = consume(std::slice::from_raw_parts(ptr.cast(), len));
            GlobalUnlock(handle);
            result
        }
    }

    pub(super) fn text(&self) -> Result<String, CopyError> {
        self.read(UNICODE, LIMIT, decode)
    }

    pub(super) fn save(&self) -> Result<(u32, Snapshot), CopyError> {
        let original = sequence();
        if original == 0 {
            return Err(CopyError::UnsafeSnapshot);
        }
        let ids = self.formats()?;
        let mut saved = Vec::new();
        let mut budget = LIMIT;
        for &id in &ids {
            let block = self
                .read(id, budget, |bytes| {
                    budget -= bytes.len();
                    Block::duplicate(bytes)
                })
                .map_err(|_| {
                    tracing::info!(stage = "backup-block", id, "无法备份数据块");
                    CopyError::UnsafeSnapshot
                })?;
            saved.push((id, block));
        }
        if ids != self.formats()? || sequence() != original {
            return Err(CopyError::Changed);
        }
        Ok((original, Snapshot(saved)))
    }

    pub(super) fn restore(
        &self,
        copied: u32,
        owner: HWND,
        mut saved: Snapshot,
    ) -> Result<(), CopyError> {
        verify_update(copied, owner, sequence(), self.owner())?;
        let mut failed = false;
        // SAFETY: 从核验到写回始终持锁。预分配的内存只在 SetClipboardData 成功后移交。
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(CopyError::RestoreFailed);
            }
            for (id, block) in &mut saved.0 {
                if SetClipboardData(*id, block.0).is_null() {
                    failed = true;
                } else {
                    block.0 = null_mut();
                }
            }
        }
        if failed {
            return Err(CopyError::RestoreFailed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_requires_matching_nonzero_sequence_and_owner() {
        // 只比较指针标识，不访问实际窗口。
        let mut ids = [0u8; 2];
        let a = std::ptr::from_mut(&mut ids[0]).cast();
        let b = std::ptr::from_mut(&mut ids[1]).cast();
        assert!(verify_update(42, a, 42, a).is_ok());
        for (seq, owner) in [(43, a), (42, b), (43, null_mut())] {
            assert!(matches!(
                verify_update(42, a, seq, owner),
                Err(CopyError::Changed)
            ));
        }
        for result in [
            verify_update(0, a, 0, a),
            verify_update(42, a, 0, a),
            verify_update(42, a, 42, null_mut()),
            verify_update(42, null_mut(), 42, null_mut()),
        ] {
            assert!(matches!(result, Err(CopyError::RestoreFailed)));
        }
    }

    #[test]
    fn notepad_exception_requires_only_standard_text_formats() {
        assert!(plain_text_formats(&[1, UNICODE, 16, 7]));
        assert!(!plain_text_formats(&[]));
        assert!(!plain_text_formats(&[1, 7]));
        assert!(!plain_text_formats(&[UNICODE, 2]));
        assert!(!plain_text_formats(&[UNICODE, 0xc001]));
    }

    #[test]
    fn c05_web_formats_require_known_names_and_registered_ids() {
        for name in [
            "Chromium internal source RFH token",
            "Chromium internal source URL",
            "UniformResourceLocatorW",
            "UniformResourceLocator",
            "text/x-moz-url",
            "Bookmark List",
            "Web Custom Format Map",
            "Web Custom Format0",
            "Web Custom Format12",
            "Web Custom Format31",
        ] {
            assert!(supported(0xc010, name), "{name}");
            assert!(!supported(2, name));
            assert!(!supported(0x10000, name));
        }
        for name in [
            "Web Custom Format",
            "Web Custom Format 2",
            "Web Custom Format00",
            "Web Custom Format32",
            "Web Custom Format+1",
            "Web Custom Format-1",
            "Web Custom Format1x",
            "Web Custom Format MapX",
            "Chromium internal source URL extra",
            "Chromium internal source RFH token extra",
            "WebKit Smart Paste Format",
            "FileContents",
            "FileGroupDescriptorW",
            "Object Descriptor",
            "Ole Private Data",
        ] {
            assert!(!supported(0xc010, name), "{name}");
        }
    }

    #[test]
    fn refuses_opaque_handles_and_unknown_formats() {
        assert!(supported(UNICODE, ""));
        assert!(supported(0xc001, "HTML Format"));
        assert!(!supported(2, "HTML Format"));
        assert!(!supported(0xc001, "Unknown"));
        assert!(!supported(15, ""));
        assert!(!supported(0xc001, "DataObject"));
        assert!(notepad_metadata(0xc001, "DataObject"));
        assert!(notepad_metadata(0xc002, "Ole Private Data"));
        assert!(!notepad_metadata(0xc002, "Object Descriptor"));
        assert!(!notepad_metadata(2, "DataObject"));
    }

    #[test]
    fn strict_unicode_ignores_padding_but_requires_terminator() {
        let data: Vec<_> = "中文🦀\r\nB\0garbage"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&data).unwrap(), "中文🦀\r\nB");
        assert!(decode(&[0, 0xd8, 0, 0]).is_err());
        assert!(decode(&[65, 0]).is_err());
    }
}
