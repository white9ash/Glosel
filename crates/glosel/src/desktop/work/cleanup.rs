//! 将失效事件插入复制与恢复之间，覆盖后台队列、条件恢复与界面交付。
use super::*;
use glosel_platform::copy::{Clipboard, CopyPolicy, CopyResult};

struct Pending<F> {
    after_send: F,
    ticket: Weak<()>,
    restore: Result<(), CopyError>,
    attempts: usize,
}

impl<F: FnMut()> Clipboard for Pending<F> {
    type Snapshot = ();

    fn is_current(&self) -> bool {
        self.ticket.strong_count() > 0
    }

    fn snapshot(&mut self) -> Result<(u32, ()), CopyError> {
        Ok((10, ()))
    }

    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError> {
        assert_eq!(original, 10);
        (self.after_send)();
        Ok(CopyResult {
            sequence: 11,
            text: Ok("sample".into()),
        })
    }

    fn restore_if_current(&mut self, copied: u32, _: ()) -> Result<(), CopyError> {
        self.attempts += 1;
        assert_eq!(copied, 11);
        std::mem::replace(&mut self.restore, Ok(()))
    }
}

#[derive(Clone, Copy)]
enum DuringCopy {
    Close,
    Switch,
    Replace,
    Timeout,
    Keep,
}

#[test]
fn cleanup_and_warning_survive_cancellation_but_only_current_request_gets_an_error() {
    use DuringCopy::*;
    for change in [Close, Switch, Replace, Timeout, Keep] {
        for restore in [
            Ok(()),
            Err(CopyError::Changed),
            Err(CopyError::RestoreFailed),
            Err(CopyError::Unavailable),
        ] {
            let success = restore.is_ok();
            let warn = matches!(
                restore,
                Err(CopyError::RestoreFailed | CopyError::Unavailable)
            );
            let (jobs, queue) = async_channel::bounded(1);
            let mut flow = Coordinator::new(jobs);
            let at = Instant::now();
            let Action::Query(id, ..) = flow.apply(Input::Hotkey(1, at)) else {
                panic!()
            };
            // 每轮只让工作线程执行第一个任务。保留真实队列以核对是否产生额外查库请求。
            let (tx, incoming) = async_channel::bounded(1);
            let first = queue.try_recv().unwrap();
            let mut clipboard = Pending {
                ticket: first.ticket.clone(),
                after_send: || match change {
                    Close => {
                        flow.apply(Input::Dismiss(id));
                    }
                    Switch => {
                        flow.apply(Input::Switch);
                    }
                    Replace => {
                        flow.apply(Input::Hotkey(2, Instant::now()));
                    }
                    Timeout => {
                        assert_eq!(flow.expire(at + READ_LIMIT), Some(id));
                    }
                    Keep => {}
                },
                restore,
                attempts: 0,
            };
            tx.try_send(first).unwrap();
            tx.close();
            let (results, replies) = async_channel::unbounded();
            let mut warnings = 0;
            serve(
                incoming,
                results,
                || warnings += 1,
                |_| {
                    let text = CopyPolicy {
                        enabled: true,
                        app_allowed: true,
                    }
                    .fallback(&SelectionError::Unsupported, &mut clipboard)?;
                    Ok(Output::Read(SelectionSnapshot {
                        text,
                        source: SelectionSource::EditCopy,
                        bounds: vec![],
                    }))
                },
            );
            assert_eq!(clipboard.attempts, 1);
            assert_eq!(warnings, usize::from(warn));
            match change {
                Keep => {
                    let delivery = flow.deliver(replies.try_recv().unwrap(), |_| true);
                    if warn {
                        assert!(
                            matches!(delivery, Some(Delivery::Finished(current, _, Access::LocalOnly,
                            Err(SelectionError::Copy(CopyError::RestoreFailed)))) if current == id)
                        );
                    } else if success {
                        assert!(
                            matches!(delivery, Some(Delivery::Querying(current, None)) if current == id)
                        );
                        assert!(matches!(
                            queue.try_recv().unwrap().work,
                            Work::Lookup { .. }
                        ));
                    } else {
                        assert!(
                            matches!(delivery, Some(Delivery::Finished(current, _, Access::LocalOnly,
                            Err(SelectionError::Copy(CopyError::Changed)))) if current == id)
                        );
                    }
                }
                Replace => {
                    let replacement = queue.try_recv().unwrap();
                    assert_eq!(replacement.target, 2);
                    assert!(matches!(replacement.work, Work::Hotkey));
                    assert_eq!(flow.popup_id(), Some(replacement.id));
                }
                Close | Switch => assert_eq!(flow.popup_id(), None),
                Timeout => assert_eq!(flow.reading(), None),
            }
            assert!(queue.is_empty() && replies.is_empty());
        }
    }
}

#[test]
fn warning_precedes_delivery_and_queued_errors_cannot_reopen_after_close() {
    let (jobs, incoming) = async_channel::bounded(1);
    let mut flow = Coordinator::new(jobs.clone());
    flow.apply(Input::Hotkey(1, Instant::now()));
    jobs.close();
    let (results, replies) = async_channel::unbounded();
    let mut warnings = 0;
    serve(
        incoming,
        results,
        || {
            assert!(replies.is_empty());
            warnings += 1;
        },
        |_| Err(CopyError::RestoreFailed.into()),
    );
    assert_eq!(warnings, 1);
    flow.apply(Input::Close);
    assert!(
        flow.deliver(replies.try_recv().unwrap(), |_| true)
            .is_none()
    );
    assert_eq!(flow.popup_id(), None);
    assert!(replies.is_empty());
}
