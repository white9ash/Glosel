//! Chromium 的可聚焦表格行没有 TextPattern，选区由网页根文档提供。
//! 只允许实测的两层结构，并在读取正文前从选区反向确认所属行。
use super::{Foreground, Profile, SelectionError, check_access, pattern};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
    TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START,
    UIA_DataItemControlTypeId, UIA_DocumentControlTypeId, UIA_TableControlTypeId,
    UIA_TextControlTypeId,
};

fn browser(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    name.eq_ignore_ascii_case("chrome.exe") || name.eq_ignore_ascii_case("msedge.exe")
}

fn check_node(target: Foreground, node: &IUIAutomationElement) -> Result<(), SelectionError> {
    check_access(node)?;
    // SAFETY: 节点属于本次 MTA 调用，仅检查进程和框架标识，属性不可用时中止。
    unsafe {
        if u32::try_from(node.CurrentProcessId()?).ok() != Some(target.process)
            || node.CurrentFrameworkId()? != "Chrome"
        {
            return Err(SelectionError::Changed);
        }
    }
    Ok(())
}

pub(super) fn provider(
    target: Foreground,
    uia: &IUIAutomation,
    row: &IUIAutomationElement,
    check: &impl Fn() -> Result<(), SelectionError>,
) -> Result<IUIAutomationTextPattern, SelectionError> {
    if !target.app_path().is_some_and(|path| browser(&path)) {
        return Err(SelectionError::Unsupported);
    }
    check_node(target, row)?;
    // SAFETY: 仅沿当前 MTA 的控件树查直接上级。逐级核对权限，不跨文档继续查找。
    unsafe {
        if row.CurrentAriaRole()? != "row" {
            return Err(SelectionError::Unsupported);
        }
        let walker = uia.ControlViewWalker()?;
        let table = walker.GetParentElement(row)?;
        check_node(target, &table)?;
        if table.CurrentControlType()? != UIA_TableControlTypeId
            || table.CurrentAriaRole()? != "grid"
        {
            return Err(SelectionError::Unsupported);
        }
        check()?;
        let document = walker.GetParentElement(&table)?;
        check_node(target, &document)?;
        if document.CurrentControlType()? != UIA_DocumentControlTypeId
            || document.CurrentAutomationId()? != "RootWebArea"
            || document.CurrentAriaRole()? != "document"
        {
            return Err(SelectionError::Unsupported);
        }
        pattern(&document)
    }
}

pub(super) fn check_count(count: i32) -> Result<(), SelectionError> {
    match count {
        0 => Err(SelectionError::Empty),
        1 => Ok(()),
        _ => Err(SelectionError::Changed),
    }
}

pub(super) fn validate(
    target: Foreground,
    uia: &IUIAutomation,
    row: &IUIAutomationElement,
    range: &IUIAutomationTextRange,
    profile: Profile<'_>,
) -> Result<(), SelectionError> {
    // SAFETY: 数组仅有一个范围，所有接口都在当前 MTA 内。只读结构和端点，
    // 不通过 RangeFromChild 扩展正文。整词末端可能与行范围的末端不一致。
    unsafe {
        let span = range.CompareEndpoints(START, range, END)?;
        if span == 0 {
            profile.check_caret(|| true);
            return Err(SelectionError::Empty);
        }
        if span > 0 {
            return Err(SelectionError::Changed);
        }
        let text = range.GetEnclosingElement()?;
        check_node(target, &text)?;
        if text.CurrentControlType()? != UIA_TextControlTypeId {
            return Err(SelectionError::Changed);
        }
        let walker = uia.ControlViewWalker()?;
        let cell = walker.GetParentElement(&text)?;
        check_node(target, &cell)?;
        if cell.CurrentControlType()? != UIA_DataItemControlTypeId
            || cell.CurrentAriaRole()? != "gridcell"
            || !uia
                .CompareElements(&walker.GetParentElement(&cell)?, row)?
                .as_bool()
        {
            return Err(SelectionError::Changed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c02_web_row_requires_known_browser_and_one_range() {
        for path in [r"C:\Browser\CHROME.EXE", "D:/Edge/msedge.exe"] {
            assert!(browser(path));
        }
        for path in [
            "",
            "chrome.exe.bak",
            "mychrome.exe",
            "msedgewebview2.exe",
            "Code.exe",
        ] {
            assert!(!browser(path));
        }
        assert!(check_count(1).is_ok());
        assert!(matches!(check_count(0), Err(SelectionError::Empty)));
        for count in [-1, 2, i32::MAX] {
            assert!(matches!(check_count(count), Err(SelectionError::Changed)));
        }
    }
}
