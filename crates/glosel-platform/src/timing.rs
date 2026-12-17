//! 仅为显式测量收集时长。计时区间互不嵌套，汇总后一次输出，避免在剪贴板持锁时写日志。
use std::{
    cell::Cell,
    fmt,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Com,
    Prepare,
    Focus,
    Provider,
    Uia,
    Recheck,
    Validate,
    Bounds,
    Snapshot,
    Dispatch,
    Observe,
    Restore,
}

const COUNT: usize = Stage::Restore as usize + 1;

/// 单次取词的非重叠阶段计时。只输出耗时、复核次数和选区范围类别。
#[derive(Default)]
pub struct SelectionTimings {
    elapsed: [Cell<Duration>; COUNT],
    checks: Cell<u32>,
    total: Duration,
    ranges: Cell<Option<&'static str>>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Profile<'a>(Option<&'a SelectionTimings>);

impl Profile<'_> {
    pub(crate) fn range_count(self, count: i32) {
        if let Some(stats) = self.0 {
            stats.ranges.set(Some(match count {
                0 => "none",
                1 => "single",
                _ => "multiple",
            }));
        }
    }

    pub(crate) fn check_caret(self, collapsed: impl FnOnce() -> bool) {
        if let Some(stats) = self.0
            && stats.ranges.get() == Some("single")
            && collapsed()
        {
            stats.ranges.set(Some("caret"));
        }
    }

    pub(crate) fn time<T>(self, stage: Stage, operation: impl FnOnce() -> T) -> T {
        let Some(stats) = self.0 else {
            return operation();
        };
        let start = Instant::now();
        let result = operation();
        let slot = &stats.elapsed[stage as usize];
        slot.set(slot.get() + start.elapsed());
        if matches!(stage, Stage::Validate) {
            stats.checks.set(stats.checks.get() + 1);
        }
        result
    }
}

pub(crate) fn measure<T>(operation: impl FnOnce(Profile<'_>) -> T) -> (T, SelectionTimings) {
    let mut stats = SelectionTimings::default();
    let start = Instant::now();
    let result = operation(Profile(Some(&stats)));
    stats.total = start.elapsed();
    (result, stats)
}

impl fmt::Display for SelectionTimings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let labels = [
            "com", "prepare", "focus", "provider", "uia", "recheck", "validate", "bounds",
            "snapshot", "dispatch", "observe", "restore",
        ];
        let mut rest = self.total.as_micros();
        write!(f, "total_us={} checks={}", rest, self.checks.get())?;
        for (label, value) in labels.into_iter().zip(&self.elapsed) {
            let us = value.get().as_micros();
            rest = rest.saturating_sub(us);
            write!(f, " {label}_us={us}")?;
        }
        write!(f, " other_us={rest}")?;
        if let Some(kind) = self.ranges.get() {
            write!(f, " ranges={kind}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_diagnostic_only_checks_single_measured_ranges() {
        Profile::default().check_caret(|| panic!("普通取词不探测端点"));
        for (count, collapsed, expected) in [
            (0, false, "none"),
            (1, true, "caret"),
            (1, false, "single"),
            (2, false, "multiple"),
        ] {
            let (_, stats) = measure(|p| {
                p.range_count(count);
                p.check_caret(|| {
                    assert_eq!(count, 1);
                    collapsed
                })
            });
            assert!(stats.to_string().ends_with(&format!("ranges={expected}")));
        }
    }

    #[test]
    fn accumulates_checks_and_preserves_errors_without_logging_result() {
        let (result, stats) = measure(|p| {
            p.time(Stage::Validate, || true);
            p.time(Stage::Validate, || Err::<(), _>("private"))
        });
        assert_eq!(result, Err("private"));
        let line = stats.to_string();
        assert!(line.contains(" checks=2 "));
        assert!(!line.contains("private"));
        let values = line
            .split_whitespace()
            .filter_map(|entry| {
                let (_, n) = entry.split_once("_us=")?;
                n.parse::<u128>().ok()
            })
            .collect::<Vec<_>>();
        assert_eq!(values.len(), COUNT + 2);
        assert_eq!(values[0], values[1..].iter().sum::<u128>());
    }
}
