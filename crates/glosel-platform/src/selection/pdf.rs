//! 单次确认只携带同一进程内可比对的选区特征，不跨线程持有 UIA 接口或正文。
use super::{SelectionError, counted_bounds};
use std::{
    hash::{BuildHasher, RandomState},
    sync::LazyLock,
};
use windows::Win32::UI::Accessibility::IUIAutomationTextRangeArray;

/// Edge PDF 单次确认时必须一致的阅读区域与范围信息。它本身不授予复制权限。
#[derive(Clone, PartialEq, Eq)]
pub struct PdfSelection {
    region: Vec<i32>,
    ranges: Option<u64>,
}

impl std::fmt::Debug for PdfSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfSelection")
            .field("has_ranges", &self.has_ranges())
            .finish_non_exhaustive()
    }
}

impl PdfSelection {
    /// 按 UIA 返回顺序记录各范围的矩形数、首尾边界和原始文本的进程内指纹。
    /// 零范围没有可比较的内容，只能在同一阅读区域再次报告零范围时继续。
    pub fn new(region: Vec<i32>, bounds: &[(u32, [f64; 8])], text: &str) -> Option<Self> {
        if !(2..=64).contains(&region.len()) || bounds.len() > 64 {
            return None;
        }
        let ranges = if bounds.is_empty() {
            if !text.is_empty() {
                return None;
            }
            None
        } else {
            if text.trim().is_empty() {
                return None;
            }
            let mut geometry = Vec::with_capacity(bounds.len());
            for (count, edges) in bounds {
                if *count == 0
                    || !edges.iter().all(|v| v.is_finite())
                    || edges.as_chunks::<4>().0.iter().any(|r| {
                        r[2] <= 0.
                            || r[3] <= 0.
                            || !(r[0] + r[2]).is_finite()
                            || !(r[1] + r[3]).is_finite()
                    })
                {
                    return None;
                }
                geometry.push((*count, edges.map(f64::to_bits)));
            }
            static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
            Some(KEY.hash_one((text, geometry)))
        };
        Some(Self { region, ranges })
    }

    /// 区分无范围和有范围但边界不可信的选区，避免两种授权互换。
    pub fn has_ranges(&self) -> bool {
        self.ranges.is_some()
    }

    pub(super) fn capture(
        region: Vec<i32>,
        ranges: &IUIAutomationTextRangeArray,
        count: i32,
        text: &str,
    ) -> Option<Self> {
        if !(0..=64).contains(&count) {
            return None;
        }
        let mut bounds = Vec::new();
        for i in 0..count {
            // SAFETY: 仅在读取选区的 MTA 内按刚核实的范围数访问，接口不会离开该线程。
            let range = unsafe { ranges.GetElement(i) }.ok()?;
            bounds.push(counted_bounds(&range)?);
        }
        Self::new(region, &bounds, text)
    }
}

// 为可能延迟的 Edge 选区只读重试一次。等待和读取前后都要检查取消。
pub(super) fn retry_empty<T>(
    initial: T,
    retry: bool,
    check: impl Fn() -> Result<(), SelectionError>,
    wait: impl FnOnce(),
    read: impl FnOnce() -> Result<T, SelectionError>,
) -> Result<T, SelectionError> {
    if !retry {
        return Ok(initial);
    }
    check()?;
    wait();
    check()?;
    let next = read()?;
    check()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c02_zero_ranges_retry_once_and_respect_cancellation() {
        use std::cell::Cell;
        let reads = Cell::new(0);
        for (retry, expected) in [(false, 0), (true, 1)] {
            let result = retry_empty(
                0,
                retry,
                || Ok(()),
                || {},
                || {
                    reads.set(reads.get() + 1);
                    Ok(1)
                },
            );
            assert_eq!(result.unwrap(), expected);
        }
        assert_eq!(reads.get(), 1);
        assert_eq!(retry_empty(0, true, || Ok(()), || {}, || Ok(0)).unwrap(), 0);
        let live = Cell::new(true);
        assert!(matches!(
            retry_empty(
                0,
                true,
                || live.get().then_some(()).ok_or(SelectionError::Changed),
                || live.set(false),
                || panic!()
            ),
            Err(SelectionError::Changed)
        ));
    }

    #[test]
    fn c05_once_checks_range_kind_text_and_geometry() {
        use crate::{SelectionSource, copy::CopyMode};
        let region = vec![4, 2];
        let rect = [10., 2., 40., 8., 10., 14., 60., 8.];
        let snapshot =
            |count, edges, text| PdfSelection::new(region.clone(), &[(count, edges)], text);
        let zero = PdfSelection::new(region.clone(), &[], "").unwrap();
        let initial = snapshot(2, rect, "Alpha\nBravo").unwrap();
        let once = CopyMode::EdgePdfOnce(initial.clone());
        let accepts = |key| once.can_retry(&SelectionError::PdfConfirmation(key));
        assert!(accepts(snapshot(2, rect, "Alpha\nBravo").unwrap()));
        assert!(!accepts(zero.clone()));
        assert!(
            !CopyMode::EdgePdfOnce(zero)
                .can_retry(&SelectionError::PdfConfirmation(initial.clone()))
        );
        assert!(!accepts(snapshot(2, rect, "Alpha\nDelta").unwrap()));
        assert!(!accepts(snapshot(3, rect, "Alpha\nBravo").unwrap()));
        let mut shifted = rect;
        shifted[4] += 1.;
        assert!(!accepts(snapshot(2, shifted, "Alpha\nBravo").unwrap()));
        assert!(!accepts(
            PdfSelection::new(vec![4, 3], &[(2, rect)], "Alpha\nBravo").unwrap()
        ));
        assert!(once.allows_source(SelectionSource::EdgePdfCopy));
        assert!(!once.allows_source(SelectionSource::EdgePdfNoRangeCopy));
        assert!(snapshot(2, rect, "  ").is_none());
        assert!(snapshot(0, rect, "x").is_none());
        assert!(snapshot(1, [f64::NAN; 8], "x").is_none());
        assert!(PdfSelection::new(vec![], &[], "").is_none());
        assert!(!format!("{initial:?}").contains("Alpha"));
    }
}
