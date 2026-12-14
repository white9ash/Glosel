//! 虚拟时间重放输入、读取、翻译回调，不需要桌面或真实计时器。
use glosel_core::{
    Event, Failure, Session, Update,
    interaction::{Action, Anchor, Input, Interaction, READ_LIMIT},
};
use std::time::{Duration, Instant};

const POINT: Anchor = Anchor { x: -8, y: 120 };

#[test]
fn release_deadline_and_read_completion_gate_exactly_one_icon() {
    let mut session = Session::default();
    let mut state = Interaction::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for read in [30, 200, 260] {
        let Action::Preview(id, ..) = state.apply(&mut session, Input::Release(1, POINT, start))
        else {
            panic!()
        };
        assert!(!state.show_icon(id, at(200)));
        assert!(state.finish_read(id, at(read)));
        assert_eq!(state.icon_deadline(), Some((id, at(200))));
        if read < 200 {
            assert!(!state.show_icon(id, at(199)));
        }
        assert!(state.show_icon(id, at(read.max(200))));
        assert!(!state.show_icon(id, at(600_000)));
        assert!(state.expire(&mut session, at(600_000)).is_none());
        assert_eq!(
            state.apply(&mut session, Input::<u8>::Click(id, at(600_000))),
            Action::Verify(id, at(600_000))
        );
        assert_eq!(
            state.apply(&mut session, Input::<u8>::Click(id, at(600_001))),
            Action::Ignore
        );
        assert!(!state.verified(id));
        assert!(state.finish_read(id, at(600_100)));
        assert!(state.verified(id));
        assert!(!state.verified(id));
        assert!(session.accepts(id));
    }
}

#[test]
fn cancellation_wins_at_deadline_and_old_icon_cannot_consume_next_selection() {
    let mut session = Session::default();
    let mut state = Interaction::default();
    let start = Instant::now();
    let due = start + Duration::from_millis(200);
    for reason in [
        Input::<u8>::Key,
        Input::Away,
        Input::Press,
        Input::Wheel,
        Input::Switch,
    ] {
        let Action::Preview(old, ..) = state.apply(&mut session, Input::Release(1, POINT, start))
        else {
            panic!()
        };
        assert!(state.finish_read(old, start + Duration::from_millis(30)));
        assert_eq!(state.apply(&mut session, reason), Action::Clear);
        assert!(!state.show_icon(old, due));
        let Action::Preview(new, ..) = state.apply(&mut session, Input::Release(1, POINT, start))
        else {
            panic!()
        };
        assert!(state.finish_read(new, start));
        assert!(state.show_icon(new, due));
        for input in [Input::<u8>::Click(old, due), Input::CancelIcon(old)] {
            assert_eq!(state.apply(&mut session, input), Action::Ignore);
        }
        assert_eq!(
            state.apply(&mut session, Input::<u8>::CancelIcon(new)),
            Action::Clear
        );
    }
}

#[test]
fn preview_cancellation_precedes_same_tick_completion() {
    let start = Instant::now();
    let mut session = Session::default();
    let mut state = Interaction::default();
    for ms in [30, 199, 200, 260] {
        let at = start + Duration::from_millis(ms);
        for reason in [
            Input::<u8>::Key,
            Input::Away,
            Input::Press,
            Input::Wheel,
            Input::Switch,
            Input::Overflow,
            Input::Close,
        ] {
            let Action::Preview(id, ..) =
                state.apply(&mut session, Input::Release(1, POINT, start))
            else {
                panic!()
            };
            assert_eq!(state.apply(&mut session, reason), Action::Clear);
            assert!(!state.finish_read(id, at));
            assert!(!session.accepts(id));
            assert_eq!(state.reading(), None);
        }
    }
}

#[test]
fn replacement_hotkey_and_old_window_callback_have_independent_lifetimes() {
    let start = Instant::now();
    let mut session = Session::default();
    let mut state = Interaction::default();
    let release = Input::Release(1, POINT, start);
    let Action::Preview(a, ..) = state.apply(&mut session, release) else {
        panic!()
    };
    let Action::Preview(b, ..) = state.apply(&mut session, release) else {
        panic!()
    };
    assert!(!state.finish_read(a, start));
    assert!(state.finish_read(b, start + Duration::from_millis(260)));
    assert!(!state.finish_read(b, start + Duration::from_millis(261)));
    assert_eq!(state.expire(&mut session, start + READ_LIMIT * 10), None);
    assert!(session.accepts(b));
    assert_eq!(state.apply(&mut session, Input::<u8>::Key), Action::Clear);
    let hotkey = Input::Hotkey(1, start);
    let Action::Query(first, ..) = state.apply(&mut session, hotkey) else {
        panic!()
    };
    let Action::Query(second, ..) = state.apply(&mut session, hotkey) else {
        panic!()
    };
    assert!(!state.finish_read(first, start));
    assert!(state.finish_read(second, start));
    for input in [Input::<u8>::Dismiss(first), Input::Away, Input::Key] {
        assert_eq!(state.apply(&mut session, input), Action::Ignore);
    }
    for update in [
        Update::Chunk("A".into()),
        Update::End(Ok(())),
        Update::End(Err(Failure::Network)),
    ] {
        assert!(session.take_update(Event::local(first, update)).is_none());
    }
    assert_eq!(
        session.take_update(Event::local(second, Update::End(Ok(())))),
        Some(Update::End(Ok(())))
    );
    assert_eq!(state.popup_id(), Some(second));
    assert_eq!(
        state.apply(&mut session, Input::<u8>::Dismiss(first)),
        Action::Ignore
    );
    assert_eq!(
        state.apply(&mut session, Input::<u8>::Dismiss(second)),
        Action::Clear
    );
}

#[test]
fn esc_closes_the_visible_generation_even_after_a_terminal_event() {
    let mut state = Interaction::default();
    let mut session = Session::default();
    let now = Instant::now();
    for terminal in [
        None,
        Some(Update::End(Ok(()))),
        Some(Update::End(Err(Failure::Timeout))),
        Some(Update::EmptySelection),
        Some(Update::SelectionFailed("取词失败".into())),
    ] {
        let Action::Query(id, ..) = state.apply(&mut session, Input::Hotkey(1, now)) else {
            panic!()
        };
        assert!(state.finish_read(id, now));
        if let Some(end) = terminal {
            assert!(session.take_update(Event::local(id, end)).is_some());
            assert!(!session.accepts(id));
        }
        for input in [Input::<u8>::Key, Input::Away, Input::CancelIcon(id)] {
            assert_eq!(state.apply(&mut session, input), Action::Ignore);
        }
        state.expire(&mut session, now + Duration::from_secs(3600));
        assert_eq!(state.popup_id(), Some(id));
        let esc = Input::<u8>::Dismiss(id);
        assert_eq!(state.apply(&mut session, esc), Action::Clear);
        assert_eq!(state.popup_id(), None);
        assert!(
            session
                .take_update(Event::local(id, Update::Chunk("迟到".into())))
                .is_none()
        );
        assert_eq!(state.apply(&mut session, esc), Action::Ignore);
        let Action::Preview(next, ..) = state.apply(&mut session, Input::Release(1, POINT, now))
        else {
            panic!()
        };
        assert_eq!(state.apply(&mut session, esc), Action::Ignore);
        assert!(session.accepts(next));
    }
}

#[test]
fn timeout_and_external_close_allow_a_new_query() {
    let start = Instant::now();
    let mut session = Session::default();
    let mut state = Interaction::default();
    for input in [Input::Release(1, POINT, start), Input::Hotkey(1, start)] {
        state.apply(&mut session, input);
        let (id, _) = state.reading().unwrap();
        assert_eq!(
            state.expire(&mut session, start + READ_LIMIT - Duration::from_nanos(1)),
            None
        );
        assert!(!state.finish_read(id, start + READ_LIMIT));
        assert_eq!(state.expire(&mut session, start + READ_LIMIT), Some(id));
        assert_eq!(session.accepts(id), matches!(input, Input::Hotkey(..)));
        assert_eq!(state.expire(&mut session, start + READ_LIMIT), None);
    }
    for reason in [
        Input::<u8>::Wheel,
        Input::Press,
        Input::Switch,
        Input::Close,
        Input::Overflow,
    ] {
        let Action::Query(id, ..) = state.apply(&mut session, Input::Hotkey(1, start)) else {
            panic!()
        };
        assert!(state.finish_read(id, start));
        assert_eq!(state.apply(&mut session, reason), Action::Clear);
        assert_eq!(state.popup_id(), None);
        assert_eq!(
            session.take_update(Event::local(id, Update::Chunk("迟到".into()))),
            None
        );
    }
}
