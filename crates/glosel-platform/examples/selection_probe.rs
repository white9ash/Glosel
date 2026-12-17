//! 仅对前台 P0-2 样例做显式测量，不记录窗口标题、选区或剪贴板数据。
#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use glosel_platform::{Foreground, SelectionError, copy::CopyMode};
    use std::{process::ExitCode, time::Instant};
    use windows_sys::Win32::{
        System::DataExchange::GetClipboardSequenceNumber,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW},
    };

    let mut args = std::env::args().skip(1);
    let case = args.next().unwrap_or_default();
    let mut wait = false;
    let mut series = false;
    let mut compare = false;
    let flags_ok = args.all(|arg| match arg.as_str() {
        "--wait" => !std::mem::replace(&mut wait, true),
        "--series" => !std::mem::replace(&mut series, true),
        "--compare" => !std::mem::replace(&mut compare, true),
        _ => false,
    });
    if !matches!(
        case.as_str(),
        "a" | "b"
            | "bravo"
            | "lines"
            | "c"
            | "d"
            | "right"
            | "empty"
            | "protected"
            | "token"
            | "changed"
            | "ambiguous"
            | "no_range"
    ) || !flags_ok
    {
        eprintln!(
            "用法 selection_probe <a|b|bravo|lines|c|d|right|empty|protected|token|changed|no_range|ambiguous> [--wait] [--series] [--compare]"
        );
        return ExitCode::FAILURE;
    }
    if wait {
        eprintln!("请在 5 秒内切换到 Glosel-P02 测试文件并选中文字");
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    let target = Foreground::capture();
    let is_sample = || {
        let mut title = [0u16; 512];
        // SAFETY: 缓冲区长度与传入容量一致，系统写入的有效字符数不含终止符。
        let len = unsafe {
            GetWindowTextW(
                GetForegroundWindow(),
                title.as_mut_ptr(),
                title.len() as i32,
            )
        };
        let marker = if case == "token" {
            "GLOSEL-P02-TEST-42"
        } else {
            "Glosel-P02"
        };
        len > 0 && String::from_utf16_lossy(&title[..len as usize]).contains(marker)
    };
    // SAFETY: 只查询系统序号，不打开或修改剪贴板。
    let sequence = || unsafe { GetClipboardSequenceNumber() };
    if !is_sample() || !target.is_current() {
        eprintln!("跳过，前台不是 Glosel-P02 样例窗口");
        return ExitCode::FAILURE;
    }
    let before = sequence();
    let mut matched = true;
    for index in 0..if series { 11 } else { 1 } {
        if !target.is_current() || !is_sample() || before == 0 || sequence() != before {
            return ExitCode::FAILURE;
        }
        let start = Instant::now();
        let live = || {
            start.elapsed() < glosel_core::interaction::READ_LIMIT
                && is_sample()
                && sequence() == before
        };
        let (result, timing) = target.measure_hotkey(&CopyMode::Off, live);
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        // 只对符合预期的公开词做两次快照，模拟预览和点击复核，不显示窗口。
        if compare
            && let Ok((value, source)) = &result
            && classify(value) == case
        {
            let first = target.read_preview(live);
            let same = first.is_ok_and(|preview| {
                preview.text == *value
                    && preview.source == *source
                    && target.read_preview(live).is_ok_and(|next| next == preview)
            });
            print!("preview_match={same} ");
            matched &= same;
        }
        // 不启用复制，只验证两次独立 UIA 调用能否定位同一阅读区域和范围特征。
        if compare
            && matches!(case.as_str(), "no_range" | "ambiguous")
            && let Err(SelectionError::PdfConfirmation(region)) = &result
        {
            let same = matches!(target.read_for_hotkey(&CopyMode::Off, live),
                Err(SelectionError::PdfConfirmation(next)) if next == *region);
            print!("region_match={same} ");
            matched &= same;
        }
        let after = sequence();
        let focus = target.is_current() && is_sample();
        let clipboard = before != 0 && before == after;
        let status = if start.elapsed() >= glosel_core::interaction::READ_LIMIT {
            "timeout"
        } else {
            match result {
                Ok((value, source)) => {
                    print!("source={source:?} ");
                    classify(&value)
                }
                Err(SelectionError::Empty) => "empty",
                Err(SelectionError::EditorUnavailable) => "editor_unavailable",
                Err(SelectionError::PdfConfirmation(key)) if key.has_ranges() => "ambiguous",
                Err(SelectionError::PdfConfirmation(_)) => "no_range",
                Err(SelectionError::PdfUnavailable) => "pdf_unavailable",
                Err(SelectionError::Protected) => "protected",
                Err(SelectionError::Unsupported) => "unsupported",
                Err(SelectionError::Changed) => "changed",
                Err(SelectionError::Automation(_)) => "automation",
                Err(SelectionError::Copy(_)) => "copy_error",
                Err(SelectionError::Denied) => "denied",
            }
        };
        println!(
            "case={case} status={status} ms={elapsed:.2} focus_stable={focus} clipboard_stable={clipboard} index={index} {timing}"
        );
        matched &= status == case;
        if !focus || !clipboard || (status != case && !repeat_mismatch(&case, status)) {
            return ExitCode::FAILURE;
        }
    }
    if matched {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

// 已知的空返回和 PDF 多余换行也要测量连续调用。任何不匹配仍使整组失败。
// 对未知文本、权限异常、焦点变化等不继续采样。
#[cfg(any(windows, test))]
fn repeat_mismatch(case: &str, status: &str) -> bool {
    matches!(
        (case, status),
        ("a" | "b" | "bravo" | "c" | "d" | "lines" | "right", "empty")
            | ("lines", "extra_breaks")
            | ("right", "right_extra_breaks")
    )
}

// 阅读器和 Word 可能为文末段落添加换行，不忽略其他字符或空格。
#[cfg(any(windows, test))]
fn classify(value: &str) -> &'static str {
    // 半词选区的端点都在行内，不能像整行样例一样容忍末尾段落符。
    if value == "Bravo" {
        return "bravo";
    }
    match value
        .trim_end_matches(['\r', '\n'])
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .as_str()
    {
        "GloselAlpha" => "a",
        "GloselBravo" => "b",
        "GloselCharlie" => "c",
        "GloselDelta" => "d",
        "GLOSEL-P02-TEST-42" => "token",
        "GloselAlpha\nGloselBravo" => "lines",
        "GloselCharlie\nGloselDelta" => "right",
        "GloselBrav" => "b_missing_last",
        "loselBravo" => "b_missing_first",
        other if other.trim() == "GloselBravo" => "b_padded",
        other => {
            // 仅区分两个公开样例词之间的分隔符，不打印实际取词内容。
            for (first, last, joined, breaks, spacing) in [
                (
                    "GloselAlpha",
                    "GloselBravo",
                    "joined",
                    "extra_breaks",
                    "other_spacing",
                ),
                (
                    "GloselCharlie",
                    "GloselDelta",
                    "right_joined",
                    "right_extra_breaks",
                    "right_other_spacing",
                ),
            ] {
                if let Some(gap) = other.strip_prefix(first).and_then(|s| s.strip_suffix(last)) {
                    return match gap {
                        "" => joined,
                        s if s.chars().all(|c| c == '\n') => breaks,
                        s if s.chars().all(char::is_whitespace) => spacing,
                        _ => "mismatch",
                    };
                }
            }
            "mismatch"
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("需要 Windows 交互桌面");
}

#[cfg(test)]
mod tests {
    use super::{classify, repeat_mismatch};
    #[test]
    fn partial_word_requires_exact_endpoints() {
        assert_eq!(classify("Bravo"), "bravo");
        for shifted in ["lBrav", "ravo", "Bravo\r", "Bravo ", "GloselBravo"] {
            assert_ne!(classify(shifted), "bravo");
        }
        assert!(!repeat_mismatch("bravo", "mismatch"));
    }
    #[test]
    fn repeats_only_known_non_sensitive_mismatches() {
        assert!(repeat_mismatch("a", "empty"));
        assert!(repeat_mismatch("lines", "extra_breaks"));
        assert!(!repeat_mismatch("lines", "right_extra_breaks"));
        assert!(!repeat_mismatch("protected", "empty"));
        for status in [
            "changed",
            "protected",
            "mismatch",
            "unsupported",
            "automation",
            "b",
        ] {
            assert!(!repeat_mismatch("a", status));
        }
    }
    #[test]
    fn accepts_paragraph_conventions_but_not_missing_boundaries() {
        assert_eq!(classify("GLOSEL-P02-TEST-42"), "token");
        assert_eq!(classify("GloselAlpha\r\nGloselBravo\r"), "lines");
        assert_eq!(classify("GloselAlpha GloselBravo"), "other_spacing");
        assert_eq!(classify("GloselAlphaGloselBravo"), "joined");
        assert_eq!(classify("GloselAlpha\r\n\r\nGloselBravo"), "extra_breaks");
        assert_eq!(classify("GloselAlpha "), "mismatch");
        assert_eq!(classify("GloselCharlie\r\nGloselDelta"), "right");
        assert_eq!(
            classify("GloselCharlie\n\nGloselDelta"),
            "right_extra_breaks"
        );
        assert_eq!(
            classify("GloselCharlie \nGloselDelta"),
            "right_other_spacing"
        );
        assert_eq!(classify("GloselAlpha\nGloselDelta"), "mismatch");
        assert_eq!(classify("GloselBrav"), "b_missing_last");
        assert_eq!(classify("loselBravo"), "b_missing_first");
        assert_eq!(classify("\r\nGloselBravo"), "b_padded");
    }
}
