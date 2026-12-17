//! Chromium 的可聚焦表格行和列表项可由网页根文档提供选区。
//! 只允许实测的两层结构，并在读取正文前从选区反向确认归属。
use super::{Foreground, Profile, SelectionError, SelectionSource, check_access, pattern};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
    TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START,
    UIA_CONTROLTYPE_ID, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_TableControlTypeId,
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

struct Structure {
    source: SelectionSource,
    role: &'static str,
    parent_kind: UIA_CONTROLTYPE_ID,
    parent_role: &'static str,
}

fn structure(kind: UIA_CONTROLTYPE_ID) -> Result<Structure, SelectionError> {
    if kind == UIA_DataItemControlTypeId {
        Ok(Structure {
            source: SelectionSource::WebTableRow,
            role: "row",
            parent_kind: UIA_TableControlTypeId,
            parent_role: "grid",
        })
    } else if kind == UIA_ListItemControlTypeId {
        Ok(Structure {
            source: SelectionSource::WebListItem,
            role: "listitem",
            parent_kind: UIA_ListControlTypeId,
            parent_role: "list",
        })
    } else {
        Err(SelectionError::Unsupported)
    }
}

pub(super) fn provider(
    target: Foreground,
    uia: &IUIAutomation,
    focused: &IUIAutomationElement,
    kind: UIA_CONTROLTYPE_ID,
    check: &impl Fn() -> Result<(), SelectionError>,
) -> Result<(IUIAutomationTextPattern, SelectionSource), SelectionError> {
    let path = structure(kind)?;
    if !target.app_path().is_some_and(|path| browser(&path)) {
        return Err(SelectionError::Unsupported);
    }
    check_node(target, focused)?;
    // SAFETY: 仅沿当前 MTA 的控件树查直接上级。逐级核对权限，不跨文档继续查找。
    unsafe {
        if focused.CurrentAriaRole()? != path.role {
            return Err(SelectionError::Unsupported);
        }
        let walker = uia.ControlViewWalker()?;
        let parent = walker.GetParentElement(focused)?;
        check_node(target, &parent)?;
        if parent.CurrentControlType()? != path.parent_kind
            || parent.CurrentAriaRole()? != path.parent_role
        {
            return Err(SelectionError::Unsupported);
        }
        check()?;
        let document = walker.GetParentElement(&parent)?;
        check_node(target, &document)?;
        if document.CurrentControlType()? != UIA_DocumentControlTypeId
            || document.CurrentAutomationId()? != "RootWebArea"
            || document.CurrentAriaRole()? != "document"
        {
            return Err(SelectionError::Unsupported);
        }
        Ok((pattern(&document)?, path.source))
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
    focused: &IUIAutomationElement,
    range: &IUIAutomationTextRange,
    profile: Profile<'_>,
    source: SelectionSource,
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
        let parent = walker.GetParentElement(&text)?;
        let owner = match source {
            SelectionSource::WebListItem => parent,
            SelectionSource::WebTableRow => {
                check_node(target, &parent)?;
                if parent.CurrentControlType()? != UIA_DataItemControlTypeId
                    || parent.CurrentAriaRole()? != "gridcell"
                {
                    return Err(SelectionError::Changed);
                }
                walker.GetParentElement(&parent)?
            }
            _ => return Err(SelectionError::Changed),
        };
        if !uia.CompareElements(&owner, focused)?.as_bool() {
            return Err(SelectionError::Changed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c02_web_item_allows_only_known_focus_and_parent_pairs() {
        use windows::Win32::UI::Accessibility::{UIA_ButtonControlTypeId, UIA_EditControlTypeId};
        let list = structure(UIA_ListItemControlTypeId).unwrap();
        assert_eq!(list.source, SelectionSource::WebListItem);
        assert_eq!(
            (list.role, list.parent_kind, list.parent_role),
            ("listitem", UIA_ListControlTypeId, "list")
        );
        let row = structure(UIA_DataItemControlTypeId).unwrap();
        assert_eq!(row.source, SelectionSource::WebTableRow);
        assert_eq!(
            (row.role, row.parent_kind, row.parent_role),
            ("row", UIA_TableControlTypeId, "grid")
        );
        for kind in [
            UIA_EditControlTypeId,
            UIA_ButtonControlTypeId,
            UIA_ListControlTypeId,
            UIA_TextControlTypeId,
            UIA_DocumentControlTypeId,
        ] {
            assert!(matches!(structure(kind), Err(SelectionError::Unsupported)));
        }
    }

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
