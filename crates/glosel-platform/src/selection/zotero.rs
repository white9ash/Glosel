//! Zotero PDF 的选区由文档提供，焦点在当前页 region 的子控件。
use super::{Foreground, SelectionError, check_access, pattern};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
    UIA_CONTROLTYPE_ID, UIA_DocumentControlTypeId, UIA_GroupControlTypeId,
};

fn reader(path: &str) -> bool {
    path.rsplit(['/', '\\'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("zotero.exe"))
}

fn node(
    target: Foreground,
    element: &IUIAutomationElement,
    kind: UIA_CONTROLTYPE_ID,
) -> Result<(), SelectionError> {
    check_access(element)?;
    // SAFETY: 只查询当前 MTA 持有的节点，不读取控件值或窗口标题。
    unsafe {
        if u32::try_from(element.CurrentProcessId()?).ok() != Some(target.process)
            || element.CurrentFrameworkId()? != "Gecko"
            || element.CurrentControlType()? != kind
        {
            return Err(SelectionError::Unsupported);
        }
    }
    Ok(())
}

pub(super) fn provider(
    target: Foreground,
    uia: &IUIAutomation,
    focused: &IUIAutomationElement,
    region: &IUIAutomationElement,
    check: &impl Fn() -> Result<(), SelectionError>,
) -> Result<IUIAutomationTextPattern, SelectionError> {
    if !target.app_path().is_some_and(|path| reader(&path)) {
        return Err(SelectionError::Unsupported);
    }
    node(target, focused, UIA_GroupControlTypeId)?;
    node(target, region, UIA_GroupControlTypeId)?;
    // SAFETY: 同一 MTA 内只沿控件树的直接上级核对固定路径，不跨文档。
    unsafe {
        if region.CurrentAriaRole()? != "region" {
            return Err(SelectionError::Unsupported);
        }
        check()?;
        let walker = uia.ControlViewWalker()?;
        let viewer = walker.GetParentElement(region)?;
        node(target, &viewer, UIA_GroupControlTypeId)?;
        if viewer.CurrentAutomationId()? != "viewerContainer" {
            return Err(SelectionError::Unsupported);
        }
        check()?;
        let wrapper = walker.GetParentElement(&viewer)?;
        node(target, &wrapper, UIA_GroupControlTypeId)?;
        let document = walker.GetParentElement(&wrapper)?;
        node(target, &document, UIA_DocumentControlTypeId)?;
        check()?;
        pattern(&document)
    }
}

fn restore_lines(raw: &str, pieces: &[String]) -> Result<String, SelectionError> {
    if pieces.len() < 2 || pieces.iter().any(String::is_empty) || pieces.concat() != raw {
        return Err(SelectionError::Changed);
    }
    let mut text = String::new();
    for piece in pieces {
        if !text.is_empty() && !text.ends_with(['\r', '\n']) && !piece.starts_with(['\r', '\n']) {
            text.push('\n');
        }
        text.push_str(piece);
    }
    Ok(text)
}

pub(super) fn lines(
    range: &IUIAutomationTextRange,
    raw: String,
    check: &impl Fn() -> Result<(), SelectionError>,
) -> Result<String, SelectionError> {
    use windows::Win32::UI::Accessibility::{
        TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START, TextUnit_Line,
    };
    if raw.is_empty() || !super::spans_rows(range)? {
        return Ok(raw);
    }
    // Gecko 的跨行 GetText 可能丢失换行。每步只移动克隆，先截到原选区再取文本。
    // SAFETY: 所有范围来自当前 MTA 的同一文档，移动后检查端点前进且未越界。
    unsafe {
        let line = range.Clone()?;
        line.MoveEndpointByRange(END, range, START)?;
        let mut pieces = Vec::new();
        loop {
            check()?;
            let moved = line.MoveEndpointByUnit(END, TextUnit_Line, 1)?;
            let last = moved == 0 || line.CompareEndpoints(END, range, END)? >= 0;
            if last {
                line.MoveEndpointByRange(END, range, END)?;
            }
            if line.CompareEndpoints(END, &line, START)? <= 0
                || line.CompareEndpoints(START, range, START)? < 0
                || line.CompareEndpoints(END, range, END)? > 0
                || super::spans_rows(&line)?
            {
                return Err(SelectionError::Changed);
            }
            check()?;
            let piece = line.GetText(-1)?.to_string();
            if piece.is_empty() || pieces.len() >= raw.len() {
                return Err(SelectionError::Changed);
            }
            pieces.push(piece);
            if last {
                break;
            }
            line.MoveEndpointByRange(START, &line, END)?;
        }
        restore_lines(&raw, &pieces)
    }
}

pub(super) fn validate(
    target: Foreground,
    uia: &IUIAutomation,
    focused: &IUIAutomationElement,
    enclosing: &IUIAutomationElement,
) -> Result<(), SelectionError> {
    node(target, enclosing, UIA_GroupControlTypeId)?;
    // SAFETY: 读取文本之前，用本次的 UIA 客户端确认范围只属于焦点所在页。
    unsafe {
        let region = uia.ControlViewWalker()?.GetParentElement(focused)?;
        if enclosing.CurrentAriaRole()? != "region"
            || !uia.CompareElements(&region, enclosing)?.as_bool()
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
    fn c02_zotero_requires_known_reader_and_exact_line_contents() {
        assert!(reader(r"C:\Apps\ZOTERO.EXE"));
        for path in ["", "firefox.exe", "myZotero.exe", "D:/zotero.exe.bak"] {
            assert!(!reader(path));
        }
        let join =
            |raw, first: &str, second: &str| restore_lines(raw, &[first.into(), second.into()]);
        assert_eq!(join("甲🙂乙", "甲🙂", "乙").unwrap(), "甲🙂\n乙");
        assert_eq!(join("A\r\nB", "A\r", "\nB").unwrap(), "A\r\nB");
        assert_eq!(join("A\nB", "A\n", "B").unwrap(), "A\nB");
        for (first, second) in [("B", "A"), ("A", "C"), ("AB", ""), ("A", "AB")] {
            assert!(matches!(
                join("AB", first, second),
                Err(SelectionError::Changed)
            ));
        }
        assert!(restore_lines("AB", &["AB".into()]).is_err());
    }
}
