//! 重放经典 Edit 的消息超时。虚拟时钟驱动实际观察循环和复制事务，不接触系统剪贴板。
use super::*;
use std::cell::Cell;

struct Delayed {
    now: u32,
    write_at: u32,
    sequence: u32,
    data: &'static str,
    cancelled: bool,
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
        !self.cancelled || self.now == 0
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
