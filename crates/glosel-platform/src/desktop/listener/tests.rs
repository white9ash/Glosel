use super::*;

const TARGET: Foreground = Foreground {
    active: 7,
    focus: 8,
    process: 11,
};

fn listener(preview: bool) -> (Listener, async_channel::Receiver<Command>) {
    let (tx, rx) = async_channel::unbounded();
    (
        Listener {
            popup: None,
            tx,
            preview,
            metrics: Metrics {
                drag: (4, 4),
                double: (2, 2),
                interval: 500,
                placement: IconBounds::fixture,
            },
            gesture: Gesture::default(),
            overflow: false,
        },
        rx,
    )
}

fn mouse(input: &mut Listener, message: u32, x: i32, time: u32, root: Option<isize>) {
    input.mouse(message, Anchor { x, y: -30 }, time, |_| root, || TARGET);
}

#[test]
fn ordinary_click_never_reads_and_double_click_requires_same_window_and_time() {
    for (second, x, root, valid) in [
        (600, -9, 7, true),
        (601, -9, 7, false),
        (200, -6, 7, false),
        (200, -9, 9, false),
    ] {
        let (mut state, rx) = listener(true);
        for (at, x, root) in [(100, -10, 7), (second, x, root)] {
            mouse(&mut state, WM_LBUTTONDOWN, x, at, Some(root));
            mouse(&mut state, WM_LBUTTONUP, x, at + 10, Some(root));
            assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
            if at == 100 {
                assert!(rx.is_empty());
            }
        }
        assert_eq!(
            matches!(
                rx.try_recv(),
                Ok(Command::Input(Input::Release(TARGET, _, _)))
            ),
            valid
        );
    }
}

#[test]
fn movement_coalesces_but_crossing_and_returning_cannot_undo_drag_or_away() {
    let (mut state, rx) = listener(true);
    mouse(&mut state, WM_LBUTTONDOWN, -1, 0, Some(7));
    for x in [3, 0] {
        mouse(&mut state, WM_MOUSEMOVE, x, 1, Some(7));
    }
    mouse(&mut state, WM_LBUTTONUP, 0, 2, Some(7));
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::Input(Input::Release(
            TARGET,
            Anchor { x: 0, y: -30 },
            _
        )))
    ));
    for i in 0..10_000 {
        state.mouse(
            WM_MOUSEMOVE,
            Anchor { x: i % 73, y: -30 },
            3,
            |_| panic!(),
            || panic!(),
        );
    }
    assert!(rx.is_empty());
    for x in [84, 0, 100] {
        mouse(&mut state, WM_MOUSEMOVE, x, 4, Some(7));
    }
    state.cancel(Input::Switch);
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Away))));
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Switch))));
    assert!(rx.is_empty());
}

#[test]
fn icon_left_click_is_internal_but_right_wheel_and_drag_out_cancel() {
    for (button, release, cancelled) in [
        (WM_LBUTTONDOWN, 24, false),
        (WM_LBUTTONDOWN, 37, true),
        (WM_RBUTTONDOWN, 24, true),
        (WM_MOUSEWHEEL, 24, true),
    ] {
        let (mut state, rx) = listener(true);
        state.gesture.area = IconBounds::fixture(Anchor { x: 0, y: -54 });
        mouse(&mut state, button, 24, 0, None);
        mouse(&mut state, WM_LBUTTONUP, release, 1, None);
        assert_eq!(
            matches!(rx.try_recv(), Ok(Command::Input(Input::Press))),
            cancelled
        );
        assert!(rx.is_empty());
    }
}

#[test]
fn transparent_icon_corners_cancel_press_and_captured_release() {
    let center = Anchor { x: 24, y: -30 };
    let corner = Anchor { x: 12, y: -42 };
    for (down, up) in [(corner, center), (center, corner)] {
        let (mut state, rx) = listener(true);
        state.gesture.area = IconBounds::fixture(Anchor { x: 0, y: -54 });
        for (message, point) in [(WM_LBUTTONDOWN, down), (WM_LBUTTONUP, up)] {
            state.mouse(message, point, 0, |_| None, || panic!("透明角落不应取词"));
        }
        assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
        assert!(rx.is_empty());
        assert!(!state.gesture.verifying && !state.gesture.icon_pressed);
    }
}

#[test]
fn internal_drag_scroll_and_cross_window_release_cannot_trigger_reads() {
    for preview in [false, true] {
        let (mut state, rx) = listener(preview);
        for message in [WM_MOUSEWHEEL, WM_LBUTTONDOWN, WM_RBUTTONDOWN] {
            mouse(&mut state, message, 0, 0, None);
        }
        mouse(&mut state, WM_LBUTTONUP, 90, 1, Some(7));
        assert!(rx.is_empty());
        mouse(&mut state, WM_LBUTTONDOWN, 0, 2, Some(7));
        mouse(
            &mut state,
            WM_LBUTTONUP,
            50,
            3,
            Some(if preview { 9 } else { 7 }),
        );
        mouse(&mut state, WM_MOUSEHWHEEL, 60, 4, Some(7));
        state.cancel(Input::Switch);
        assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
        assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Wheel))));
        assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Switch))));
        assert!(rx.is_empty());
    }
}

#[test]
fn crossing_a_popup_boundary_never_reuses_a_press_or_reads_the_foreground() {
    let (mut state, rx) = listener(true);
    for (start, end) in [
        (None, Some(7)),
        (Some(7), None),
        (Some(7), Some(0)),
        (Some(7), Some(9)),
    ] {
        mouse(&mut state, WM_LBUTTONDOWN, 0, 0, start);
        if start.is_some() {
            assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
        }
        state.mouse(
            WM_LBUTTONUP,
            Anchor { x: 100, y: -30 },
            12,
            |_| end,
            || panic!("越界释放不应读取前台"),
        );
        mouse(&mut state, WM_LBUTTONUP, 101, 15, Some(7));
        assert!(rx.is_empty());
        assert!(state.gesture.press.is_none() && state.gesture.last.is_none());
    }
}

#[test]
fn c01_selection_watch_requires_a_specific_external_focus_thread() {
    assert!(watchable(TARGET, 23, TARGET.process));
    assert!(!watchable(TARGET, 0, TARGET.process));
    assert!(!watchable(TARGET, 23, TARGET.process + 1));
    assert!(!watchable(
        Foreground { focus: 0, ..TARGET },
        23,
        TARGET.process
    ));
    for process in [0, std::process::id()] {
        assert!(!watchable(Foreground { process, ..TARGET }, 23, process));
    }
}

#[test]
fn c03_selection_change_dismisses_only_the_watched_popup_once() {
    use glosel_core::{
        Session,
        interaction::{Action, Interaction},
    };
    for preview in [false, true] {
        let (mut state, rx) = listener(preview);
        let mut session = Session::default();
        let mut ui = Interaction::default();
        let now = Instant::now();
        let Action::Query(id, ..) = ui.apply(&mut session, Input::Hotkey(TARGET, now)) else {
            panic!()
        };
        let hook = std::ptr::dangling_mut();
        state.popup = Some(PopupSelection {
            id,
            focus: TARGET.focus,
            hook,
        });
        state.cancel(Input::Key);
        state.selection_changed(hook, TARGET.active);
        state.selection_changed(null_mut(), TARGET.focus);
        assert!(rx.is_empty());

        state.selection_changed(hook, TARGET.focus);
        state.selection_changed(hook, TARGET.focus);
        let Command::Input(dismiss) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(rx.is_empty());
        assert!(dismiss == Input::Dismiss(id));
        assert!(matches!(ui.apply(&mut session, dismiss), Action::Clear));
        assert!(!session.accepts(id));
        assert!(!ui.finish_read(id, now));

        let Action::Query(next, ..) = ui.apply(&mut session, Input::Hotkey(TARGET, now)) else {
            panic!()
        };
        assert!(matches!(ui.apply(&mut session, dismiss), Action::Ignore));
        assert_eq!(ui.popup_id(), Some(next));
        assert!(session.accepts(next));
    }
}

#[test]
fn popup_interactions_preserve_query_and_external_input_closes_it() {
    use glosel_core::{
        Event, Session, Update,
        interaction::{Action, Interaction},
    };
    use std::time::Duration;

    for preview in [false, true] {
        for outside in [
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
            WM_MOUSEWHEEL,
            WM_MOUSEHWHEEL,
            EVENT_SYSTEM_FOREGROUND,
        ] {
            let (mut state, rx) = listener(preview);
            let mut session = Session::default();
            let mut ui = Interaction::default();
            let now = Instant::now();
            let Action::Query(id, ..) = ui.apply(&mut session, Input::Hotkey(TARGET, now)) else {
                panic!()
            };
            assert!(ui.finish_read(id, now));
            // 标题拖动或正文选择从弹窗内开始。越界、折返及在原应用内松开均不启动预览。
            mouse(&mut state, WM_LBUTTONDOWN, 1, 0, None);
            for x in [-500, 0, 800] {
                mouse(&mut state, WM_MOUSEMOVE, x, 1, Some(7));
            }
            mouse(&mut state, WM_LBUTTONUP, 800, 2, Some(7));
            for message in [
                WM_LBUTTONDOWN,
                WM_LBUTTONUP,
                WM_RBUTTONDOWN,
                WM_MBUTTONDOWN,
                WM_XBUTTONDOWN,
                WM_MOUSEWHEEL,
                WM_MOUSEHWHEEL,
            ] {
                mouse(&mut state, message, 0, 3, None);
            }
            state.cancel(Input::Key);
            assert!(rx.is_empty());
            assert_eq!(
                ui.expire(&mut session, now + Duration::from_secs(3600)),
                None
            );
            assert_eq!(ui.popup_id(), Some(id));
            assert!(session.accepts(id));
            if outside == EVENT_SYSTEM_FOREGROUND {
                state.cancel(Input::Switch);
            } else {
                mouse(&mut state, outside, 50, 4, Some(7));
            }
            let Command::Input(reason) = rx.try_recv().unwrap() else {
                panic!()
            };
            let expected = match outside {
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Input::Wheel,
                EVENT_SYSTEM_FOREGROUND => Input::Switch,
                _ => Input::Press,
            };
            assert!(reason == expected);
            assert!(matches!(ui.apply(&mut session, reason), Action::Clear));
            assert!(rx.is_empty());
            assert!(ui.popup_id().is_none());
            assert!(
                session
                    .take_update(Event::local(id, Update::End(Ok(()))))
                    .is_none()
            );
            if outside == WM_LBUTTONDOWN {
                mouse(&mut state, WM_LBUTTONUP, 90, 5, Some(7));
                assert_eq!(
                    matches!(rx.try_recv(), Ok(Command::Input(Input::Release(..)))),
                    preview
                );
            }
        }
    }
}

#[test]
fn only_icon_recheck_forwards_the_window_and_keeps_key_cancellation() {
    let (mut state, rx) = listener(true);
    state.foreground(7);
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Switch))));
    state.gesture.verifying = true;
    state.foreground(7);
    assert!(matches!(rx.try_recv(), Ok(Command::IconForeground(7))));
    state.cancel(Input::Key);
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Key))));
    state.foreground(8);
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Switch))));
}

#[test]
fn overload_abandons_partial_gestures_and_preserves_control_commands() {
    let (mut state, rx) = listener(true);
    for _ in 0..INPUT_LIMIT {
        state.cancel(Input::Wheel);
    }
    for _ in 0..1000 {
        mouse(&mut state, WM_LBUTTONDOWN, 0, 0, Some(7));
    }
    state.tx.try_send(Command::Quit).unwrap();
    assert_eq!(rx.len(), INPUT_LIMIT + 2);
    for _ in 0..INPUT_LIMIT {
        assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Wheel))));
    }
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Overflow))));
    assert!(matches!(rx.try_recv(), Ok(Command::Quit)));
    mouse(&mut state, WM_LBUTTONUP, 80, 1, Some(7));
    assert!(rx.is_empty());
    mouse(&mut state, WM_LBUTTONDOWN, 0, 2, Some(7));
    mouse(&mut state, WM_LBUTTONUP, 80, 3, Some(7));
    state.cancel(Input::Key);
    state.cancel(Input::Key);
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Press))));
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::Input(Input::Release(..)))
    ));
    assert!(matches!(rx.try_recv(), Ok(Command::Input(Input::Key))));
    assert!(rx.is_empty());
}
