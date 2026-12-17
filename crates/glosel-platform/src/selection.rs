use crate::copy::{self, CopyError, CopyMode};
use crate::timing::{self, Profile, SelectionTimings, Stage};
use thiserror::Error;
use windows::Win32::{
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
            IUIAutomationTextRange, IUIAutomationTextRangeArray, UIA_DocumentControlTypeId,
            UIA_GroupControlTypeId, UIA_PaneControlTypeId, UIA_TextPatternId,
        },
        WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo},
    },
};

mod pdf;
pub use pdf::PdfSelection;
mod web_item;
mod zotero;

/// 不携带原文或系统控件信息的取词错误。
#[derive(Debug, Error)]
pub enum SelectionError {
    /// 应用被拒绝或无法确认其身份。
    #[error("应用已禁用取词或无法确认应用身份")]
    Denied,
    /// 取词过程中窗口、焦点或选区已经切换。
    #[error("焦点或选区已改变")]
    Changed,
    /// 密码框或无法确认控件属性。
    #[error("受保护的输入框或权限未知")]
    Protected,
    /// 未提供 UIA 文本选区。
    #[error("该控件不支持 UIA 取词")]
    Unsupported,
    /// 没有选中有效字符。
    #[error("未选中文字")]
    Empty,
    /// 原生扩展未响应或已停用。
    #[error("未连接到 Glosel 划词支持。请在设置中安装或更新 VS Code 扩展，再打开文本编辑器。")]
    EditorUnavailable,
    /// 阅读器没有提供范围或跨行边界不可靠。
    #[error("无法确认 PDF 选区，未提交。请双击完整单词，或用 Chrome 打开 PDF 后重试。")]
    PdfUnavailable,
    /// 已识别 Edge PDF，零范围或范围边界不可靠，可在明确授权后复查。
    #[error("无法确认 Edge PDF 高亮边界，未提交。")]
    PdfConfirmation(PdfSelection),
    /// COM 初始化或读取失败。
    #[error("无法读取 UIA 选区")]
    Automation(#[from] windows::core::Error),
    /// 受限复制失败，不返回剪贴板内容。
    #[error(transparent)]
    Copy(#[from] CopyError),
}

/// 取词诊断仅标注提供选区的节点类型。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelectionSource {
    /// 焦点控件自身。
    Focused,
    /// 焦点分组的直接上级文档。
    ParentDocument,
    /// Chromium 网页文档提供，已核实选区位于当前焦点表格行内。
    WebTableRow,
    /// Chromium 网页文档提供，已核实文本直属当前焦点列表项。
    WebListItem,
    /// Zotero 内置 PDF 阅读器，已核对选区属于当前焦点所在的阅读区域。
    ZoteroPdf,
    /// VS Code 原生选区。随机版本仅用于当前图标复核，不包含内容。
    VsCode([u8; 16]),
    /// 经典 Edit 控件的 WM_COPY。
    EditCopy,
    /// 已识别的 Edge PDF，复制前后有可复核的选区范围。
    EdgePdfCopy,
    /// 已识别的 Edge PDF 只返回零个范围，复制结果限本地使用。
    EdgePdfNoRangeCopy,
}

impl std::fmt::Debug for SelectionSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 选区版本只用于复核，不能随诊断信息输出。
        f.write_str(match self {
            Self::Focused => "Focused",
            Self::ParentDocument => "ParentDocument",
            Self::WebTableRow => "WebTableRow",
            Self::WebListItem => "WebListItem",
            Self::ZoteroPdf => "ZoteroPdf",
            Self::VsCode(_) => "VsCode",
            Self::EditCopy => "EditCopy",
            Self::EdgePdfCopy => "EdgePdfCopy",
            Self::EdgePdfNoRangeCopy => "EdgePdfNoRangeCopy",
        })
    }
}

impl SelectionSource {
    fn with_pdf_range(self, has_range: bool) -> Self {
        if self == Self::EdgePdfCopy && !has_range {
            Self::EdgePdfNoRangeCopy
        } else {
            self
        }
    }
}

/// 取词与后续查询传递的选区和来源，UIA 接口始终留在 MTA 工作线程。
#[derive(PartialEq)]
pub struct SelectionSnapshot {
    /// 保留原始标点、换行和前后空白。
    pub text: String,
    /// 提供选区的控件类型。
    pub source: SelectionSource,
    /// 每个范围的首尾矩形。提供方不支持可见矩形时仍保留范围数量。
    pub bounds: Vec<Option<[f64; 8]>>,
}

/// 手势结束或快捷键触发时的前台窗口和焦点控件标识，不持有句柄。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Foreground {
    pub(crate) active: isize,
    pub(crate) focus: isize,
    pub(crate) process: u32,
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在当前线程成功初始化 COM 后创建，在所有接口释放后配对调用。
        unsafe { CoUninitialize() }
    }
}

fn check_access(element: &IUIAutomationElement) -> Result<(), SelectionError> {
    // SAFETY: 接口在当前 MTA 内创建并持有引用，属性查询失败按受保护处理。
    if matches!(unsafe { element.CurrentIsPassword() }, Ok(v) if !v.as_bool()) {
        Ok(())
    } else {
        Err(SelectionError::Protected)
    }
}

fn pattern(element: &IUIAutomationElement) -> Result<IUIAutomationTextPattern, SelectionError> {
    check_access(element)?;
    // SAFETY: 接口来自当前 MTA，模式标识和返回接口类型匹配。
    unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.map_err(|error| {
        // windows-rs 将成功返回的空接口包装成 HRESULT(0) 错误。真正的 COM 失败不允许回退。
        if error.code().is_err() {
            SelectionError::Automation(error)
        } else {
            SelectionError::Unsupported
        }
    })
}

fn check_count(count: i32) -> Result<(), SelectionError> {
    match count {
        0 => Err(SelectionError::Empty),
        1 => Ok(()),
        _ => Err(SelectionError::Changed),
    }
}

fn text_provider(
    target: Foreground,
    uia: &IUIAutomation,
    focused: &IUIAutomationElement,
    check: &impl Fn() -> Result<(), SelectionError>,
) -> Result<(IUIAutomationTextPattern, SelectionSource), SelectionError> {
    match pattern(focused) {
        Ok(provider) => return Ok((provider, SelectionSource::Focused)),
        Err(SelectionError::Unsupported) => {}
        Err(error) => return Err(error),
    }
    // SAFETY: 两个接口来自同一 MTA。访问上级前检查焦点类型，上级同样检查密码属性。
    unsafe {
        // Edge PDF 的焦点可能停在文档内的分组。禁止从输入框或空选区扩大查找范围。
        if !focused.CurrentHasKeyboardFocus()?.as_bool() {
            return Err(SelectionError::Changed);
        }
        let kind = focused.CurrentControlType()?;
        if kind != UIA_GroupControlTypeId {
            check()?;
            return web_item::provider(target, uia, focused, kind, check);
        }
        let parent = uia.ControlViewWalker()?.GetParentElement(focused)?;
        if parent.CurrentControlType()? != UIA_DocumentControlTypeId {
            check()?;
            let provider = zotero::provider(target, uia, focused, &parent, check)?;
            return Ok((provider, SelectionSource::ZoteroPdf));
        }
        Ok((pattern(&parent)?, SelectionSource::ParentDocument))
    }
}

// Chrome 内置阅读器的原始树中，PDF 文档经嵌入对象、网页根节点连接到插件。
// 只在发现特定混合换行时检查，不读文件名、标题或相邻文本。
fn chrome_pdf(uia: &IUIAutomation, focused: &IUIAutomationElement) -> windows::core::Result<bool> {
    // SAFETY: 同一 MTA 中只查询焦点文档及其固定三级祖先的结构属性。
    unsafe {
        if focused.CurrentControlType()? != UIA_DocumentControlTypeId
            || focused.CurrentFrameworkId()? != "Chrome"
            || !focused.CurrentAutomationId()?.is_empty()
        {
            return Ok(false);
        }
        let walker = uia.RawViewWalker()?;
        let object = walker.GetParentElement(focused)?;
        let root = walker.GetParentElement(&object)?;
        let plugin = walker.GetParentElement(&root)?;
        Ok(object.CurrentControlType()? == UIA_PaneControlTypeId
            && root.CurrentControlType()? == UIA_DocumentControlTypeId
            && root.CurrentAutomationId()? == "RootWebArea"
            && plugin.CurrentControlType()? == UIA_PaneControlTypeId
            && plugin.CurrentAutomationId()? == "plugin")
    }
}

fn pdf_breaks(text: String, is_pdf: impl FnOnce() -> bool) -> String {
    if !text.contains("\r\n\n") || !is_pdf() {
        return text;
    }
    // 只移除两段非空文本之间独立 CRLF+LF 的最后一个 LF。原样保留边界和更长的空行。
    let mut output = String::with_capacity(text.len());
    let mut start = 0;
    for (pos, separator) in text.match_indices("\r\n\n") {
        let end = pos + separator.len();
        if pos != 0
            && end != text.len()
            && !text[..pos].ends_with(['\r', '\n'])
            && !text[end..].starts_with(['\r', '\n'])
        {
            output.push_str(&text[start..end - 1]);
            start = end;
        }
    }
    output.push_str(&text[start..]);
    output
}

fn edge_pdf(uia: &IUIAutomation, focused: &IUIAutomationElement) -> Result<bool, SelectionError> {
    // SAFETY: 仅核对当前 MTA 内焦点分组的直接文档和嵌入对象属性。
    unsafe {
        if focused.CurrentControlType()? != UIA_GroupControlTypeId
            || focused.CurrentFrameworkId()? != "Chrome"
            || focused.CurrentAriaRole()? != "region"
            || !focused.CurrentHasKeyboardFocus()?.as_bool()
        {
            return Ok(false);
        }
        let walker = uia.RawViewWalker()?;
        let document = walker.GetParentElement(focused)?;
        check_access(&document)?;
        let embed = walker.GetParentElement(&document)?;
        Ok(document.CurrentControlType()? == UIA_DocumentControlTypeId
            && uia
                .CompareElements(
                    &document,
                    &uia.ControlViewWalker()?.GetParentElement(focused)?,
                )?
                .as_bool()
            && embed.CurrentControlType()? == UIA_PaneControlTypeId
            && embed.CurrentAutomationId()? == "pdf-embed"
            && embed.CurrentClassName()? == "absolute-embed")
    }
}

// 标识原阅读区域，防止换页签后误用旧弹窗。标识不代表选区内容。
fn pdf_region(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    use windows_sys::Win32::System::Ole::{
        SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound,
    };
    // SAFETY: 当前 MTA 中调用 UIA，返回数组由调用方销毁。仅按实际下界读取有界的一维整数数组。
    unsafe {
        let array = element.GetRuntimeId().ok()?;
        if array.is_null() {
            return None;
        }
        let count = (*array).rgsabound[0].cElements;
        let mut base = 0i32;
        let result = (|| {
            if (*array).cDims != 1
                || (*array).cbElements as usize != size_of::<i32>()
                || !(2..=64).contains(&count)
                || SafeArrayGetLBound(array.cast(), 1, &mut base) < 0
            {
                return None;
            }
            (0..count)
                .map(|offset| {
                    let index = base.checked_add_unsigned(offset)?;
                    let mut value = 0i32;
                    (SafeArrayGetElement(
                        array.cast(),
                        &index,
                        std::ptr::from_mut(&mut value).cast(),
                    ) >= 0)
                        .then_some(value)
                })
                .collect()
        })();
        SafeArrayDestroy(array.cast());
        result
    }
}

fn same_ranges(
    original: &IUIAutomationTextRangeArray,
    pattern: &IUIAutomationTextPattern,
) -> windows::core::Result<bool> {
    // SAFETY: 同一 MTA 中持有两组选区引用，长度一致后逐一比较端点。
    unsafe {
        let current = pattern.GetSelection()?;
        let count = original.Length()?;
        if current.Length()? != count {
            return Ok(false);
        }
        for index in 0..count {
            if !original
                .GetElement(index)?
                .Compare(&current.GetElement(index)?)?
                .as_bool()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn unreliable_pdf_range(count: i32, text: &str) -> bool {
    count == 0
        || (!text.trim().is_empty()
            && (count != 1 || text.trim_end_matches(['\r', '\n']).contains(['\r', '\n'])))
}

// 同一行可分成多个字形矩形。只有所有矩形共享垂直区间，才能确认它们在同一行。
// 不依赖返回顺序，遇到无效矩形时不把它当作允许复制的证据。
fn separate_rows(rows: impl IntoIterator<Item = (f64, f64)>) -> Option<bool> {
    let (mut top, mut bottom) = (f64::NEG_INFINITY, f64::INFINITY);
    for (y, height) in rows {
        let end = y + height;
        if !y.is_finite() || !end.is_finite() || end <= y {
            return None;
        }
        top = top.max(y);
        bottom = bottom.min(end);
    }
    top.is_finite().then_some(top >= bottom)
}

// UIA 明确返回空白时直接结束。仅在没有可用范围等特定失败时允许进入一次平台复核。
fn resolve_uia(
    mode: &CopyMode,
    result: Result<(String, SelectionSource), SelectionError>,
    fallback: impl FnOnce(SelectionError) -> Result<(String, SelectionSource), SelectionError>,
) -> Result<(String, SelectionSource), SelectionError> {
    match result {
        Ok((text, _)) if text.trim().is_empty() => Err(SelectionError::Empty),
        Err(error) if mode.can_retry(&error) => fallback(error),
        // 单次确认后若出现可读选区、不同区域或其他歧义，原先的单次授权随即失效。
        Ok(_) | Err(SelectionError::PdfConfirmation(_) | SelectionError::PdfUnavailable)
            if matches!(mode, CopyMode::EdgePdfOnce(_)) =>
        {
            Err(SelectionError::Changed)
        }
        other => other,
    }
}

fn range_bounds(range: &IUIAutomationTextRange) -> Option<[f64; 8]> {
    counted_bounds(range).map(|(_, bounds)| bounds)
}

fn counted_bounds(range: &IUIAutomationTextRange) -> Option<(u32, [f64; 8])> {
    use windows_sys::Win32::System::Ole::{
        SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound,
    };
    // SAFETY: UIA 返回调用方所有的一维 double 数组。核对维数、元素宽度及上下界，
    // 只取首尾两个完整矩形，在所有非空路径上销毁数组，不跨线程保留指针。
    unsafe {
        let array = range.GetBoundingRectangles().ok()?;
        if array.is_null() {
            return None;
        }
        let count = (*array).rgsabound[0].cElements;
        let mut base = 0;
        let mut values = [0f64; 8];
        let ok = (*array).cDims == 1
            && (*array).cbElements as usize == size_of::<f64>()
            && count >= 4
            && count.is_multiple_of(4)
            && SafeArrayGetLBound(array.cast(), 1, &mut base) >= 0
            && (0..4)
                .chain(count - 4..count)
                .zip(&mut values)
                .all(|(offset, value)| {
                    base.checked_add_unsigned(offset).is_some_and(|index| {
                        SafeArrayGetElement(array.cast(), &index, std::ptr::from_mut(value).cast())
                            >= 0
                            && value.is_finite()
                    })
                });
        SafeArrayDestroy(array.cast());
        ok.then_some((count / 4, values))
    }
}

fn spans_rows(range: &IUIAutomationTextRange) -> Result<bool, SelectionError> {
    use windows_sys::Win32::System::Ole::{
        SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound,
    };
    // SAFETY: 调用者已确认有且仅有一个选区。系统返回一维矩形数组，四个 double 为一组。
    // 检查维数、元素宽度和数量后按下界读取每组的顶边和高度。离开前释放数组。
    unsafe {
        let array = range.GetBoundingRectangles()?;
        if array.is_null() {
            return Err(SelectionError::Unsupported);
        }
        let mut base = 0i32;
        let count = (*array).rgsabound[0].cElements;
        let valid = (*array).cDims == 1
            && (*array).cbElements as usize == size_of::<f64>()
            && count.is_multiple_of(4)
            && SafeArrayGetLBound(array.cast(), 1, &mut base) >= 0;
        let result = valid.then(|| {
            let read = |offset| {
                let mut value = 0f64;
                let index = base.checked_add_unsigned(offset)?;
                (SafeArrayGetElement(array.cast(), &index, std::ptr::from_mut(&mut value).cast())
                    >= 0)
                    .then_some(value)
            };
            separate_rows((0..count).step_by(4).map(|i| {
                (
                    read(i + 1).unwrap_or(f64::NAN),
                    read(i + 3).unwrap_or(f64::NAN),
                )
            }))
        });
        SafeArrayDestroy(array.cast());
        result.flatten().ok_or(SelectionError::Unsupported)
    }
}

// Edge 的同一行也可能整体偏移一个字符，字数及行数均不变。只核对词的可见边界，
// 不用扩展后的范围读取正文。合法的半词也可能被拒绝，此时保留显式授权的复制路径。
fn pdf_word_edges_match(
    selected: [f64; 8],
    first: [f64; 8],
    last: [f64; 8],
) -> Result<bool, SelectionError> {
    let valid = |rect: &[f64]| {
        rect.iter().all(|n| n.is_finite())
            && rect[2] > 0.
            && rect[3] > 0.
            && (rect[0] + rect[2]).is_finite()
            && (rect[1] + rect[3]).is_finite()
    };
    if ![&selected[..4], &selected[4..], &first[..4], &last[4..]]
        .into_iter()
        .all(valid)
    {
        return Err(SelectionError::Unsupported);
    }
    Ok(selected[0] == first[0]
        && selected[1] == first[1]
        && selected[3] == first[3]
        && selected[4] + selected[6] == last[4] + last[6]
        && selected[5] == last[5]
        && selected[7] == last[7])
}

// Edge 会在行末整词后附带下一行的插入点。只有两个矩形且分别与完整单词、
// 折叠的选区末端逐项相同时才能忽略尾框。不能只凭宽度忽略窄字符。
fn pdf_word_with_caret(
    selected: (u32, [f64; 8]),
    word: (u32, [f64; 8]),
    end: (u32, [f64; 8]),
) -> bool {
    let ((2, s), (1, w), (1, e)) = (selected, word, end) else {
        return false;
    };
    s[..4] == w[..4]
        && s[4..] == e[..4]
        && s[2] > 1.
        && s[3] > 0.
        && s[6] == 1.
        && s[7] > 0.
        && s[5] >= s[1] + s[3]
}

fn ambiguous_pdf_bounds(range: &IUIAutomationTextRange) -> Result<bool, SelectionError> {
    use windows::Win32::UI::Accessibility::{
        TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START,
        TextUnit_Character, TextUnit_Word,
    };
    let multiple_rows = spans_rows(range)?;
    let selected = counted_bounds(range).ok_or(SelectionError::Unsupported)?;
    if multiple_rows && (selected.0 != 2 || selected.1[6] != 1.) {
        return Ok(true);
    }
    // SAFETY: 原范围由当前 MTA 持有，仅移动克隆上的端点。末端不包含在选区中，
    // 因此从末端回退一个 UIA 字符后再定位尾词。任何接口失败都不能视为复制许可。
    unsafe {
        let first = range.Clone()?;
        first.ExpandToEnclosingUnit(TextUnit_Word)?;
        let last = range.Clone()?;
        last.MoveEndpointByRange(START, range, END)?;
        if multiple_rows {
            return Ok(!range.Compare(&first)?.as_bool()
                || last.CompareEndpoints(START, &last, END)? != 0
                || !pdf_word_with_caret(
                    selected,
                    counted_bounds(&first).ok_or(SelectionError::Unsupported)?,
                    counted_bounds(&last).ok_or(SelectionError::Unsupported)?,
                ));
        }
        if last.MoveEndpointByUnit(START, TextUnit_Character, -1)? != -1
            || last.CompareEndpoints(START, range, START)? < 0
        {
            return Err(SelectionError::Unsupported);
        }
        last.ExpandToEnclosingUnit(TextUnit_Word)?;
        Ok(!pdf_word_edges_match(
            selected.1,
            range_bounds(&first).ok_or(SelectionError::Unsupported)?,
            range_bounds(&last).ok_or(SelectionError::Unsupported)?,
        )?)
    }
}

impl Foreground {
    /// 同时记录前台和焦点窗口，附上进程编号以识别窗口句柄复用。
    pub fn capture() -> Self {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: 使用完整的输出结构，零线程 ID 表示当前前台线程。不解引用系统句柄。
        if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
            return Self {
                active: 0,
                focus: 0,
                process: 0,
            };
        }
        let mut process = 0;
        // SAFETY: 只借用前台句柄。目标已销毁时进程编号保持为零。
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                info.hwndActive.0,
                &mut process,
            );
        }
        Self {
            active: info.hwndActive.0 as isize,
            focus: info.hwndFocus.0 as isize,
            process,
        }
    }

    /// 判断前台窗口和子窗口焦点是否仍与触发时一致。
    pub fn is_current(self) -> bool {
        self.active != 0 && self.process != 0 && self == Self::capture()
    }

    /// 仅比对前台事件来源。后台必须另行核实实时进程、窗口和焦点。
    pub fn matches_window(self, window: isize) -> bool {
        self.active != 0 && self.active == window
    }

    /// 仅供后台复核使用。前台事件可能早于焦点恢复，最多等四次，每次 5 毫秒。
    pub fn wait_for_focus(self, live: impl Fn() -> bool) -> bool {
        self.check_focus(live, Self::capture, || {
            std::thread::sleep(std::time::Duration::from_millis(5))
        })
    }

    fn check_focus(
        self,
        live: impl Fn() -> bool,
        mut capture: impl FnMut() -> Self,
        mut pause: impl FnMut(),
    ) -> bool {
        for attempt in 0..=4 {
            if !live() || self.process == 0 || self.active == 0 || self.focus == 0 {
                break;
            }
            let now = capture();
            if now == self {
                return true;
            }
            // 一旦出现其他窗口、进程或有焦点的其他控件，立即失效，不等待用户再切回来。
            if now.active != self.active
                || now.process != self.process
                || now.focus != 0
                || attempt == 4
            {
                break;
            }
            tracing::debug!(target:"glosel_perf",stage="focus_pending");
            pause();
        }
        false
    }

    /// 从后台 MTA 线程读取选区。失败时不读取剪贴板。
    pub fn read(self) -> Result<String, SelectionError> {
        self.read_with_source().map(|(text, _)| text)
    }

    /// 使用与正常取词相同的路径，额外返回选择来源，便于兼容性测试。
    pub fn read_with_source(self) -> Result<(String, SelectionSource), SelectionError> {
        self.read_for_hotkey(&CopyMode::Off, || true)
    }

    /// 图标两次读取固定关闭复制。尽量记录范围，使相同文字在不同位置也能区分。
    pub fn read_preview(
        self,
        current: impl Fn() -> bool,
    ) -> Result<SelectionSnapshot, SelectionError> {
        self.preview_inner(current, Profile::default())
    }

    /// 在只读预览或点击复核时分段计时。失败时同样返回耗时，不记录选区内容。
    pub fn measure_preview(
        self,
        current: impl Fn() -> bool,
    ) -> (Result<SelectionSnapshot, SelectionError>, SelectionTimings) {
        timing::measure(|profile| self.preview_inner(current, profile))
    }

    fn preview_inner(
        self,
        current: impl Fn() -> bool,
        profile: Profile<'_>,
    ) -> Result<SelectionSnapshot, SelectionError> {
        let mut bounds = Vec::new();
        let (text, source) =
            self.read_inner(&CopyMode::Off, current, profile, Some(&mut bounds))?;
        Ok(SelectionSnapshot {
            text,
            source,
            bounds,
        })
    }

    /// 只在显式快捷键路径使用。过期请求不能继续触发复制。
    pub fn read_for_hotkey(
        self,
        mode: &CopyMode,
        current: impl Fn() -> bool,
    ) -> Result<(String, SelectionSource), SelectionError> {
        self.read_inner(mode, current, Profile::default(), None)
    }

    /// 使用与手动快捷键相同的权限和取消条件，成功与失败均返回分段耗时。
    pub fn measure_hotkey(
        self,
        mode: &CopyMode,
        current: impl Fn() -> bool,
    ) -> (
        Result<(String, SelectionSource), SelectionError>,
        SelectionTimings,
    ) {
        timing::measure(|profile| self.read_inner(mode, current, profile, None))
    }

    fn read_inner(
        self,
        mode: &CopyMode,
        current: impl Fn() -> bool,
        profile: Profile<'_>,
        bounds: Option<&mut Vec<Option<[f64; 8]>>>,
    ) -> Result<(String, SelectionSource), SelectionError> {
        if !current() || !self.is_current() {
            return Err(SelectionError::Changed);
        }
        let (_apartment, uia) = profile.time(Stage::Com, || -> windows::core::Result<_> {
            // SAFETY: 本线程初始化 MTA。初始化成功后创建守卫，自动化对象先于守卫释放。
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                let apartment = Apartment;
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                Ok((apartment, uia))
            }
        })?;
        // SAFETY: 客户端引用在后续检查过程中始终有效。
        let focused = profile.time(Stage::Focus, || unsafe { uia.GetFocusedElement() })?;
        let mut pdf_ranges = None;
        let result = self.read_uia(&uia, &focused, &mut pdf_ranges, &current, bounds, profile);
        if !current() || !self.is_current() {
            return Err(SelectionError::Changed);
        }
        resolve_uia(mode, result, |error| {
            let (text, source) = copy::copy_from(self, mode, error, profile, &current, || {
                if !current() || !self.is_current() || check_access(&focused).is_err() {
                    return false;
                }
                // SAFETY: 原焦点接口仍由本线程持有。任何属性读取失败均拒绝复制。
                unsafe {
                    let Ok(now) = uia.GetFocusedElement() else {
                        return false;
                    };
                    let same = uia
                        .CompareElements(&focused, &now)
                        .is_ok_and(|v| v.as_bool());
                    let has_focus = now.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool());
                    let native_matches = !matches!(mode, CopyMode::Edit(_))
                        || now
                            .CurrentNativeWindowHandle()
                            .is_ok_and(|h| h.0 as isize == self.focus);
                    let accessible = check_access(&now).is_ok();
                    let live = current();
                    let valid = same
                        && has_focus
                        && native_matches
                        && accessible
                        && live
                        && (!matches!(mode, CopyMode::EdgePdf { .. } | CopyMode::EdgePdfOnce(_))
                            || pdf_ranges.as_ref().is_some_and(|(provider, ranges, _)| {
                                edge_pdf(&uia, &now).unwrap_or(false)
                                    && same_ranges(ranges, provider).unwrap_or(false)
                                    && self.is_current()
                                    && current()
                            }));
                    if !valid {
                        let old_focus =
                            focused.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool());
                        let same_type = focused
                            .CurrentControlType()
                            .is_ok_and(|id| now.CurrentControlType().is_ok_and(|next| next == id));
                        let same_bounds = focused.CurrentBoundingRectangle().is_ok_and(|rect| {
                            now.CurrentBoundingRectangle()
                                .is_ok_and(|next| next == rect)
                        });
                        tracing::info!(
                            stage = "uia-focus",
                            same,
                            old_focus,
                            same_type,
                            same_bounds,
                            has_focus,
                            native_matches,
                            accessible,
                            live
                        );
                    }
                    valid
                }
            })?;
            // 空范围数组两次比较相等也不能证明选区没有变化，保留本地回退，禁止外发。
            let has_range = pdf_ranges.is_some_and(|(_, _, count)| count > 0);
            Ok((text, source.with_pdf_range(has_range)))
        })
    }

    fn read_uia(
        self,
        uia: &IUIAutomation,
        focused: &IUIAutomationElement,
        pdf_ranges: &mut Option<(IUIAutomationTextPattern, IUIAutomationTextRangeArray, i32)>,
        current: &impl Fn() -> bool,
        mut bounds: Option<&mut Vec<Option<[f64; 8]>>>,
        profile: Profile<'_>,
    ) -> Result<(String, SelectionSource), SelectionError> {
        // Word 的焦点和文本接口调用都可能阻塞数百毫秒。每次返回后先检查改选，
        // 避免过期请求在串行工作线程上继续等待下一次跨进程调用。
        let check = || {
            if current() && self.is_current() {
                Ok(())
            } else {
                Err(SelectionError::Changed)
            }
        };
        check()?;
        // SAFETY: 使用当前 MTA 内的接口；按数组实际长度访问，读取前核对密码属性。
        unsafe {
            let (pattern, source) = profile.time(Stage::Provider, || {
                text_provider(self, uia, focused, &check)
            })?;
            check()?;
            let read_ranges = || -> Result<_, SelectionError> {
                let ranges = profile.time(Stage::Uia, || pattern.GetSelection())?;
                check()?;
                let count = profile.time(Stage::Uia, || ranges.Length())?;
                Ok((ranges, count))
            };
            let initial = read_ranges()?;
            let retry = initial.1 == 0
                && source == SelectionSource::ParentDocument
                && edge_pdf(uia, focused)?;
            let (ranges, count) = pdf::retry_empty(
                initial,
                retry,
                check,
                || std::thread::sleep(std::time::Duration::from_millis(40)),
                || {
                    let now = uia.GetFocusedElement()?;
                    check_access(&now)?;
                    if !uia.CompareElements(focused, &now)?.as_bool() || !edge_pdf(uia, &now)? {
                        return Err(SelectionError::Changed);
                    }
                    check()?;
                    read_ranges()
                },
            )?;
            profile.range_count(count);
            let needs_owner = matches!(
                source,
                SelectionSource::WebTableRow
                    | SelectionSource::WebListItem
                    | SelectionSource::ZoteroPdf
            );
            if needs_owner {
                check_count(count)?;
            }
            let mut parts = vec![];
            for index in 0..count {
                let range = profile.time(Stage::Uia, || ranges.GetElement(index))?;
                if needs_owner {
                    check()?;
                    profile.time(Stage::Recheck, || {
                        use windows::Win32::UI::Accessibility::{
                            TextPatternRangeEndpoint_End as END,
                            TextPatternRangeEndpoint_Start as START,
                        };
                        let span = range.CompareEndpoints(START, &range, END)?;
                        if span == 0 {
                            profile.check_caret(|| true);
                            return Err(SelectionError::Empty);
                        }
                        if span > 0 {
                            return Err(SelectionError::Changed);
                        }
                        let text = range.GetEnclosingElement()?;
                        if source == SelectionSource::ZoteroPdf {
                            zotero::validate(self, uia, focused, &text)
                        } else {
                            web_item::validate(self, uia, focused, &text, source)
                        }
                    })?;
                    check()?;
                }
                let part = profile.time(Stage::Uia, || range.GetText(-1))?;
                check()?;
                if part.is_empty() && !needs_owner {
                    // 仅在诊断空返回时额外查端点，正常取词不增加跨进程调用。
                    profile.check_caret(|| {
                        use windows::Win32::UI::Accessibility::{
                            TextPatternRangeEndpoint_End as END,
                            TextPatternRangeEndpoint_Start as START,
                        };
                        profile.time(Stage::Uia, || {
                            range
                                .CompareEndpoints(START, &range, END)
                                .is_ok_and(|n| n == 0)
                        })
                    });
                }
                if let Some(bounds) = &mut bounds {
                    bounds.push(profile.time(Stage::Bounds, || range_bounds(&range)));
                }
                let part = if source == SelectionSource::ZoteroPdf {
                    profile.time(Stage::Bounds, || {
                        zotero::lines(&range, part.to_string(), &check)
                    })?
                } else {
                    pdf_breaks(part.to_string(), || {
                        source == SelectionSource::Focused
                            && chrome_pdf(uia, focused).unwrap_or(false)
                    })
                };
                if !part.is_empty() {
                    parts.push(part);
                }
            }
            let text = parts.join("\n");
            check()?;
            // 只对已识别的 Edge PDF 做额外检查。普通插入点和纯空白不走复制。
            let ambiguous = if source == SelectionSource::ParentDocument
                && (count == 0 || !text.trim().is_empty())
                && edge_pdf(uia, focused)?
            {
                check()?;
                if unreliable_pdf_range(count, &text) {
                    true
                } else {
                    let range = ranges.GetElement(0)?;
                    profile.time(Stage::Bounds, || ambiguous_pdf_bounds(&range))?
                }
            } else {
                false
            };
            // 读取可能阻塞。复核范围前先丢弃已取消或已换窗的请求。
            check()?;
            if !profile
                .time(Stage::Recheck, || {
                    uia.CompareElements(focused, &uia.GetFocusedElement()?)
                })?
                .as_bool()
            {
                return Err(SelectionError::Changed);
            }
            check()?;
            if !profile.time(Stage::Recheck, || same_ranges(&ranges, &pattern))? {
                return Err(SelectionError::Changed);
            }
            if ambiguous {
                let key = pdf_region(focused)
                    .and_then(|region| PdfSelection::capture(region, &ranges, count, &text));
                check()?;
                *pdf_ranges = Some((pattern, ranges, count));
                return Err(key.map_or(
                    SelectionError::PdfUnavailable,
                    SelectionError::PdfConfirmation,
                ));
            }
            if parts.is_empty() {
                return Err(SelectionError::Empty);
            }
            Ok((text, source))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vscode_diagnostics_omit_selection_version() {
        let source = SelectionSource::VsCode([42; 16]);
        assert_eq!(format!("{source:?}"), "VsCode");
    }

    #[test]
    fn c03_cancelled_preview_never_starts_com_even_when_measured() {
        let target = Foreground {
            active: 0,
            focus: 0,
            process: 0,
        };
        assert!(matches!(
            target.read_preview(|| false),
            Err(SelectionError::Changed)
        ));
        let (result, timing) = target.measure_preview(|| false);
        assert!(matches!(result, Err(SelectionError::Changed)));
        let line = timing.to_string();
        for stage in ["com", "focus", "provider", "uia", "bounds", "recheck"] {
            assert!(line.contains(&format!(" {stage}_us=0 ")));
        }
    }

    #[test]
    fn focus_wait_only_retries_an_unfocused_original_window() {
        let original = Foreground {
            active: 7,
            focus: 9,
            process: 11,
        };
        let pending = Foreground {
            focus: 0,
            ..original
        };
        assert!(!original.matches_window(8));
        assert!(original.matches_window(7));
        let mut frames = [pending, pending, original].into_iter();
        assert!(original.check_focus(|| true, || frames.next().unwrap(), || {}));
        for changed in [
            Foreground {
                active: 8,
                ..pending
            },
            Foreground {
                process: 12,
                ..pending
            },
            Foreground {
                focus: 10,
                ..original
            },
        ] {
            assert!(!original.check_focus(|| true, || changed, || panic!()));
        }
        let mut pauses = 0;
        assert!(!original.check_focus(|| true, || pending, || pauses += 1));
        assert_eq!(pauses, 4);
        assert!(!original.check_focus(|| false, || panic!(), || panic!()));
        let live = std::cell::Cell::new(true);
        assert!(!original.check_focus(|| live.get(), || pending, || live.set(false)));
    }

    #[test]
    fn zero_pdf_ranges_cannot_attest_to_the_copied_selection() {
        use SelectionSource::*;
        assert_eq!(EdgePdfCopy.with_pdf_range(false), EdgePdfNoRangeCopy);
        assert_eq!(EdgePdfCopy.with_pdf_range(true), EdgePdfCopy);
        for source in [
            Focused,
            ParentDocument,
            WebTableRow,
            WebListItem,
            ZoteroPdf,
            EditCopy,
        ] {
            assert_eq!(source.with_pdf_range(false), source);
        }
    }

    #[test]
    fn uia_text_blanks_and_hard_failures_never_enter_copy() {
        for mode in [
            CopyMode::Off,
            CopyMode::Edit("app.exe".into()),
            CopyMode::EdgePdf {
                check_sample: false,
            },
        ] {
            for source in [
                SelectionSource::Focused,
                SelectionSource::ParentDocument,
                SelectionSource::WebTableRow,
                SelectionSource::WebListItem,
                SelectionSource::ZoteroPdf,
            ] {
                assert!(mode.allows_source(source));
                let text = "  甲\r\nβ🙂  ";
                let value = resolve_uia(&mode, Ok((text.into(), source)), |_| panic!("UIA 已命中"));
                assert_eq!(value.unwrap(), (text.into(), source));
                for blank in ["", " \r\n\t", "　\u{a0}"] {
                    assert!(matches!(
                        resolve_uia(&mode, Ok((blank.into(), source)), |_| panic!("明确空白")),
                        Err(SelectionError::Empty)
                    ));
                }
            }
            for failure in [
                SelectionError::Denied,
                SelectionError::Protected,
                SelectionError::Changed,
                SelectionError::Automation(windows::core::Error::empty()),
            ] {
                let reason = std::mem::discriminant(&failure);
                let error = resolve_uia(&mode, Err(failure), |_| panic!("禁止复制")).unwrap_err();
                assert_eq!(std::mem::discriminant(&error), reason);
            }
        }
    }

    #[test]
    fn c05_new_range_invalidates_the_one_time_copy_request() {
        let once = CopyMode::EdgePdfOnce(crate::PdfSelection::new(vec![1, 2], &[], "").unwrap());
        for result in [
            Ok(("other".into(), SelectionSource::ParentDocument)),
            Err(SelectionError::PdfConfirmation(
                crate::PdfSelection::new(vec![1, 3], &[], "").unwrap(),
            )),
            Err(SelectionError::PdfUnavailable),
        ] {
            assert!(matches!(
                resolve_uia(&once, result, |_| panic!("选区改变不可复制")),
                Err(SelectionError::Changed)
            ));
        }
    }

    #[test]
    fn only_adapter_specific_uia_failures_reach_preflight_once() {
        use SelectionSource::*;
        for (mode, expected) in [
            (CopyMode::Off, [None, None, None]),
            (
                CopyMode::Edit("app.exe".into()),
                [Some(EditCopy), None, None],
            ),
            (
                CopyMode::EdgePdf {
                    check_sample: false,
                },
                [None, None, Some(EdgePdfCopy)],
            ),
        ] {
            let failures = [
                SelectionError::Unsupported,
                SelectionError::Empty,
                SelectionError::PdfUnavailable,
            ];
            for (failure, allowed) in failures.into_iter().zip(expected) {
                let mut attempts = 0;
                let result = resolve_uia(&mode, Err(failure), |_| {
                    attempts += 1;
                    Ok(("sample".into(), allowed.unwrap()))
                });
                assert_eq!(attempts, usize::from(allowed.is_some()));
                assert_eq!(result.ok().map(|(_, source)| source), allowed);
            }
        }
    }

    #[test]
    fn c02_pdf_checks_all_rows_in_either_direction() {
        assert_eq!(separate_rows([(442., 38.)]), Some(false));
        assert_eq!(separate_rows([(442., 38.), (460., 38.)]), Some(false));
        for rows in [
            [(442., 38.), (442., 38.), (495., 38.)],
            [(495., 38.), (442., 38.), (495., 38.)],
            [(-30., 30.), (-60., 30.), (-60., 30.)],
        ] {
            assert_eq!(separate_rows(rows), Some(true));
        }
        assert_eq!(separate_rows([]), None);
        for invalid in [(442., 0.), (f64::NAN, 38.), (0., f64::INFINITY)] {
            assert_eq!(separate_rows([(1., 1.), (3., 1.), invalid]), None);
        }
    }

    #[test]
    fn c02_edge_only_ignores_a_verified_trailing_caret() {
        let word = [357., 442., 212., 38.];
        let end = [357., 495., 1., 37.];
        let pair = |[x, y, w, h]: [f64; 4], [a, b, c, d]: [f64; 4]| [x, y, w, h, a, b, c, d];
        let s = (2, pair(word, end));
        let w = (1, pair(word, word));
        let e = (1, pair(end, end));
        assert!(pdf_word_with_caret(s, w, e));
        assert!(!pdf_word_with_caret((3, s.1), w, e));
        assert!(!pdf_word_with_caret(s, (2, w.1), e));
        assert!(!pdf_word_with_caret(s, w, (2, e.1)));
        for index in 0..8 {
            let mut changed = s;
            changed.1[index] += 1.;
            assert!(!pdf_word_with_caret(changed, w, e));
        }
        for tail in [
            [357., 495., 39., 37.],
            [357., 442., 1., 37.],
            [357., 495., 1., 0.],
        ] {
            assert!(!pdf_word_with_caret(
                (2, pair(word, tail)),
                w,
                (1, pair(tail, tail))
            ));
        }
    }

    #[test]
    fn c02_pdf_rejects_shifted_single_rows_and_invalid_word_bounds() {
        let rect = |x, width| [x, 363., width, 41., x, 363., width, 41.];
        let whole = rect(305., 229.);
        assert!(pdf_word_edges_match(whole, whole, whole).unwrap());
        for partial in [rect(325., 209.), rect(305., 209.), rect(315., 209.)] {
            assert!(!pdf_word_edges_match(partial, whole, whole).unwrap());
        }
        let first = rect(-120., 40.);
        let last = rect(-50., 30.);
        let mut phrase = first;
        phrase[4..].copy_from_slice(&last[4..]);
        assert!(pdf_word_edges_match(phrase, first, last).unwrap());
        phrase[5] += 1.;
        assert!(!pdf_word_edges_match(phrase, first, last).unwrap());
        for bad in [rect(1., 0.), rect(f64::NAN, 5.), rect(f64::MAX, f64::MAX)] {
            let error = pdf_word_edges_match(bad, whole, whole).unwrap_err();
            assert!(
                !CopyMode::EdgePdf {
                    check_sample: false
                }
                .can_retry(&error)
            );
        }
    }

    #[test]
    fn edge_pdf_ambiguous_ranges_exclude_carets_and_blank_selections() {
        assert!(unreliable_pdf_range(0, ""));
        assert!(unreliable_pdf_range(1, "甲\r\n乙"));
        assert!(unreliable_pdf_range(2, "a\nb"));
        assert!(unreliable_pdf_range(2, "a"));
        assert!(!unreliable_pdf_range(2, "\n "));
        for value in ["", " ", "\r\n \n", "word", "word\r\n"] {
            assert!(!unreliable_pdf_range(1, value));
        }
    }

    #[test]
    fn only_chrome_pdf_internal_mixed_breaks_are_normalized() {
        let mixed = "甲。\r\n\nβ\r\n\n🌍";
        assert_eq!(pdf_breaks(mixed.into(), || true), "甲。\r\nβ\r\n🌍");
        assert_eq!(pdf_breaks(mixed.into(), || false), mixed);
        for text in [
            "\r\n\n甲",
            "甲\r\n\n",
            "甲\r\n\n\n乙",
            "甲\n\r\n\n乙",
            "甲\r\n\r\n乙",
            "甲\n\n乙",
            "甲\r\n乙",
        ] {
            assert_eq!(pdf_breaks(text.into(), || true), text);
        }
        assert_eq!(
            pdf_breaks("abc".into(), || panic!("普通文本无需查询 UIA")),
            "abc"
        );
    }

    #[test]
    fn cancelled_request_stops_before_desktop_access() {
        let target = Foreground {
            active: 1,
            focus: 2,
            process: 3,
        };
        let result = target.read_for_hotkey(&CopyMode::Off, || false);
        assert!(matches!(result, Err(SelectionError::Changed)));
        let (result, timing) = target.measure_hotkey(&CopyMode::Edit("test.exe".into()), || false);
        assert!(matches!(result, Err(SelectionError::Changed)));
        let line = timing.to_string();
        for field in [
            "checks=0",
            "com_us=0",
            "focus_us=0",
            "snapshot_us=0",
            "dispatch_us=0",
            "restore_us=0",
        ] {
            assert!(line.split_whitespace().any(|value| value == field));
        }
    }
}
