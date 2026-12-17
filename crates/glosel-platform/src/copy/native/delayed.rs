//! 重放经典 Edit 的消息超时。虚拟时钟驱动实际观察循环和复制事务，不接触系统剪贴板。
use super::*;
use std::cell::Cell;

struct Delayed {
    now: u32,
    write_at: u32,
    sequence: u32,
    data: &'static str,
    cancelled: bool,
    cancel_during_bounds: Option<usize>,
    restores: usize,
}

impl Delayed {
    fn new(write_at: u32) -> Self {
        Self {
            now: 0,
            write_at,
            sequence: 10,
            data: "old",
            cancelled: false,
            cancel_during_bounds: None,
            restores: 0,
        }
    }

    fn advance(&mut self, ms: u32) {
        self.now = ms;
        if ms >= self.write_at && self.sequence == 10 {
            self.data = "selection";
            self.sequence += 1;
        }
    }

    fn run(&mut self) -> Result<String, CopyError> {
        CopyPolicy {
            enabled: true,
            app_allowed: true,
        }
        .fallback(&SelectionError::Unsupported, self)
    }
}

impl Clipboard for Delayed {
    type Snapshot = &'static str;

    fn is_current(&self) -> bool {
        let live = Cell::new(!self.cancelled || self.now == 0);
        if !live.get() {
            return false;
        }
        checked_edit_bounds(
            || {
                // 模拟跨线程取边界时关闭弹窗。控件和选区均未改变。
                if self.cancel_during_bounds == Some(self.restores) {
                    live.set(false);
                }
                Ok(0x0005_0000)
            },
            || live.get(),
        )
        .is_ok()
    }

    fn snapshot(&mut self) -> Result<(u32, Self::Snapshot), CopyError> {
        Ok((self.sequence, self.data))
    }

    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError> {
        let start = MESSAGE_TIMEOUT_MS.min(self.write_at);
        let now = Cell::new(start);
        let sequence = wait_for_update(
            original,
            self.write_at <= MESSAGE_TIMEOUT_MS,
            || {
                self.advance(now.get());
                (
                    Duration::from_millis((now.get() - start).into()),
                    self.sequence,
                    false,
                )
            },
            || now.set(now.get() + 1),
        )?;
        Ok(CopyResult {
            sequence,
            text: Ok(self.data.into()),
        })
    }

    fn restore_if_current(&mut self, copied: u32, saved: Self::Snapshot) -> Result<(), CopyError> {
        assert_eq!(copied, self.sequence);
        self.restores += 1;
        self.data = saved;
        self.sequence += 1;
        Ok(())
    }
}

#[test]
fn c05_cancel_during_edit_bounds_prevents_dispatch() {
    let mut target = Delayed::new(100);
    target.cancel_during_bounds = Some(0);
    assert!(matches!(target.run(), Err(CopyError::Changed)));
    assert_eq!(
        (target.now, target.sequence, target.data, target.restores),
        (0, 10, "old", 0)
    );

    // 第二次复核发生在恢复之后。丢弃结果，不能重复恢复。
    let mut sent = Delayed::new(100);
    sent.cancel_during_bounds = Some(1);
    assert!(matches!(sent.run(), Err(CopyError::Changed)));
    assert_eq!(
        (sent.now, sent.sequence, sent.data, sent.restores),
        (100, 12, "old", 1)
    );
}

#[test]
fn message_timeout_still_restores_an_attributed_update_even_after_close() {
    for cancelled in [false, true] {
        let mut target = Delayed::new(300);
        target.cancelled = cancelled;
        let result = target.run();
        if cancelled {
            assert!(matches!(result, Err(CopyError::Changed)));
        } else {
            assert_eq!(result.unwrap(), "selection");
        }
        assert_eq!((target.restores, target.data), (1, "old"));
    }
}

#[test]
fn late_write_at_1300_ms_warns_without_delivering_or_replaying_snapshot() {
    let mut target = Delayed::new(1_300);
    assert!(matches!(target.run(), Err(CopyError::RestoreFailed)));
    assert_eq!((target.now, target.data, target.restores), (850, "old", 0));
    target.advance(1_300);
    assert_eq!((target.data, target.sequence), ("selection", 11));
    target.sequence += 1;
    target.data = "new user copy";
    target.advance(2_000);
    assert_eq!((target.data, target.restores), ("new user copy", 0));
}

#[test]
fn multi_format_copy_waits_for_publication_and_rejects_a_later_write() {
    let mut samples = [(10, false), (11, true), (12, true), (13, false)].into_iter();
    let observed = wait_for_update(
        10,
        true,
        || {
            let (seq, publishing) = samples.next().unwrap();
            (Duration::from_millis(8), seq, publishing)
        },
        || {},
    )
    .unwrap();
    assert_eq!(observed, 13);
    assert!(stable_update(10, observed, 13));
    assert!(!stable_update(10, observed, 14));
}

#[test]
fn finished_dispatch_without_a_write_differs_from_an_incomplete_publication() {
    for (observed, publishing) in [(10, false), (10, true), (0, false), (11, true), (11, false)] {
        let result = wait_for_update(
            10,
            true,
            || (OBSERVE_LIMIT, observed, publishing),
            || panic!(),
        );
        if observed == 10 && !publishing {
            assert!(matches!(result, Err(CopyError::Empty)));
        } else {
            assert!(matches!(result, Err(CopyError::RestoreFailed)));
        }
    }
}
