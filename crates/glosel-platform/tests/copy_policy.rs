//! 使用内存剪贴板控制并发写入时机，不接触真实桌面内容。
#![cfg(windows)]
use glosel_platform::{
    SelectionError,
    copy::{Clipboard, CopyError, CopyPolicy, CopyResult},
};

const ALLOW: CopyPolicy = CopyPolicy {
    enabled: true,
    app_allowed: true,
};

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Normal,
    NoChange,
    UnknownFormat,
    BeforeCopy,
    AfterCopy,
    SameOwnerRewrite,
    DifferentOwner,
    Blank,
    ReadFailure,
    RestoreFailure,
    InvalidResult,
    CancelBeforeSend,
    CancelAfterSend,
    LoseFocusDuringRestore,
    Timeout,
}

#[derive(Clone, PartialEq)]
struct Formats {
    text: String,
    html: Vec<u8>,
    image: Vec<u8>,
}

fn sample(text: &str) -> Formats {
    Formats {
        text: text.into(),
        html: b"<b>test</b>".to_vec(),
        image: vec![0, 1, 0, 255],
    }
}

struct Memory {
    scenario: Scenario,
    data: Formats,
    sequence: u32,
    owned_by_target: bool,
    snapshots: usize,
    copies: usize,
    restores: usize,
}

impl Memory {
    fn new(scenario: Scenario) -> Self {
        Self {
            scenario,
            data: sample("old"),
            sequence: 4,
            owned_by_target: false,
            snapshots: 0,
            copies: 0,
            restores: 0,
        }
    }

    fn overwrite(&mut self) {
        self.sequence += 1;
        self.data = sample("new");
        self.owned_by_target = self.scenario == Scenario::SameOwnerRewrite;
    }

    fn run(&mut self) -> Result<String, CopyError> {
        ALLOW.fallback(&SelectionError::Unsupported, self)
    }
}

impl Clipboard for Memory {
    type Snapshot = Formats;

    fn is_current(&self) -> bool {
        match self.scenario {
            Scenario::CancelBeforeSend => self.snapshots == 0,
            Scenario::CancelAfterSend => self.copies == 0,
            Scenario::LoseFocusDuringRestore => self.restores == 0,
            _ => true,
        }
    }

    fn snapshot(&mut self) -> Result<(u32, Formats), CopyError> {
        self.snapshots += 1;
        if self.scenario == Scenario::UnknownFormat {
            return Err(CopyError::UnsafeSnapshot);
        }
        Ok((self.sequence, self.data.clone()))
    }

    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError> {
        if self.scenario == Scenario::BeforeCopy {
            self.overwrite();
        }
        if self.sequence != original {
            return Err(CopyError::Changed);
        }
        self.copies += 1;
        if self.scenario == Scenario::Timeout {
            return Err(CopyError::Empty);
        }
        if self.scenario == Scenario::NoChange {
            // 即使后端误将旧数据交给策略，序号检查也必须拒绝。
            return Ok(CopyResult {
                sequence: self.sequence,
                text: Ok(self.data.text.clone()),
            });
        }
        self.sequence += 1;
        self.owned_by_target = true;
        self.data = Formats {
            text: if self.scenario == Scenario::Blank {
                "　\n"
            } else {
                "中文🦀\nB"
            }
            .into(),
            html: vec![],
            image: vec![],
        };
        let text = if self.scenario == Scenario::ReadFailure {
            Err(CopyError::Unavailable)
        } else {
            Ok(self.data.text.clone())
        };
        let result = CopyResult {
            sequence: if self.scenario == Scenario::InvalidResult {
                0
            } else {
                self.sequence
            },
            text,
        };
        if matches!(
            self.scenario,
            Scenario::AfterCopy | Scenario::SameOwnerRewrite
        ) {
            self.overwrite();
        }
        if self.scenario == Scenario::DifferentOwner {
            // 即使序号仍与返回值一致，所有者已不符也不能恢复。
            self.owned_by_target = false;
            self.data = sample("new");
        }
        Ok(result)
    }

    fn restore_if_current(&mut self, copied: u32, saved: Formats) -> Result<(), CopyError> {
        if self.sequence != copied || !self.owned_by_target {
            return Err(CopyError::Changed);
        }
        self.restores += 1;
        if self.scenario == Scenario::RestoreFailure {
            return Err(CopyError::RestoreFailed);
        }
        self.sequence += 1;
        self.data = saved;
        self.owned_by_target = false;
        Ok(())
    }
}

#[test]
fn cancellation_blocks_dispatch_but_never_abandons_an_attributed_copy() {
    let mut pending = Memory::new(Scenario::CancelBeforeSend);
    assert!(matches!(pending.run(), Err(CopyError::Changed)));
    assert_eq!(
        (pending.snapshots, pending.copies, pending.restores),
        (1, 0, 0)
    );
    for scenario in [Scenario::CancelAfterSend, Scenario::LoseFocusDuringRestore] {
        let mut sent = Memory::new(scenario);
        assert!(matches!(sent.run(), Err(CopyError::Changed)));
        assert_eq!((sent.copies, sent.restores), (1, 1));
        assert!(sent.data == sample("old"));
    }
}

#[test]
fn timeout_never_returns_old_data_or_restores_without_a_writer() {
    let mut model = Memory::new(Scenario::Timeout);
    assert!(matches!(model.run(), Err(CopyError::Empty)));
    assert_eq!((model.copies, model.restores), (1, 0));
    assert!(model.data == sample("old"));
}

#[test]
fn blocked_paths_do_not_even_snapshot() {
    let mut model = Memory::new(Scenario::Normal);
    for policy in [
        CopyPolicy::default(),
        CopyPolicy {
            enabled: false,
            ..ALLOW
        },
        CopyPolicy {
            app_allowed: false,
            ..ALLOW
        },
    ] {
        assert!(matches!(
            policy.fallback(&SelectionError::Unsupported, &mut model),
            Err(CopyError::Skipped)
        ));
    }
    for reason in [
        SelectionError::Protected,
        SelectionError::Changed,
        SelectionError::Empty,
    ] {
        assert!(matches!(
            ALLOW.fallback(&reason, &mut model),
            Err(CopyError::Skipped)
        ));
    }
    assert_eq!((model.snapshots, model.copies, model.restores), (0, 0, 0));
}

#[test]
fn restores_every_format_before_returning_text_or_error() {
    for scenario in [Scenario::Normal, Scenario::Blank, Scenario::ReadFailure] {
        let mut model = Memory::new(scenario);
        let result = model.run();
        match scenario {
            Scenario::Blank => assert!(matches!(result, Err(CopyError::Empty))),
            Scenario::ReadFailure => assert!(matches!(result, Err(CopyError::Unavailable))),
            _ => assert_eq!(result.unwrap(), "中文🦀\nB"),
        }
        assert!(model.data == sample("old"));
        assert_eq!((model.copies, model.restores), (1, 1));
    }
}

#[test]
fn never_reuses_old_text_or_partially_backs_up() {
    let mut unchanged = Memory::new(Scenario::NoChange);
    assert!(matches!(unchanged.run(), Err(CopyError::Changed)));
    assert_eq!(unchanged.restores, 0);
    let mut unknown = Memory::new(Scenario::UnknownFormat);
    assert!(matches!(unknown.run(), Err(CopyError::UnsafeSnapshot)));
    assert_eq!(unknown.copies, 0);
}

#[test]
fn invalid_sequences_and_restore_failures_never_return_text() {
    let mut zero = Memory::new(Scenario::Normal);
    zero.sequence = 0;
    assert!(matches!(zero.run(), Err(CopyError::UnsafeSnapshot)));
    assert_eq!(zero.copies, 0);
    let mut invalid = Memory::new(Scenario::InvalidResult);
    assert!(matches!(invalid.run(), Err(CopyError::RestoreFailed)));
    assert_eq!(invalid.restores, 0);
    let mut failed = Memory::new(Scenario::RestoreFailure);
    assert!(matches!(failed.run(), Err(CopyError::RestoreFailed)));
    assert_eq!(failed.restores, 1);
}

#[test]
fn newer_writes_survive_before_copy_and_before_restore() {
    for scenario in [
        Scenario::BeforeCopy,
        Scenario::AfterCopy,
        Scenario::SameOwnerRewrite,
        Scenario::DifferentOwner,
    ] {
        let mut model = Memory::new(scenario);
        assert!(matches!(model.run(), Err(CopyError::Changed)));
        assert!(model.data == sample("new"));
        assert_eq!(model.restores, 0);
        assert_eq!(model.copies, usize::from(scenario != Scenario::BeforeCopy));
    }
}
