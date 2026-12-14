use glosel_core::{Event, Failure, Session, Update};
use glosel_engine::Mock;
use std::time::Duration;
use tokio::{runtime::Handle, sync::mpsc::unbounded_channel, time::advance};

const LIMIT: Duration = Duration::from_secs(1);

fn script(ms: u64, parts: &[&str], interrupt: bool) -> Mock {
    Mock {
        delay: Duration::from_millis(ms),
        chunks: parts.iter().map(|s| s.to_string()).collect(),
        interrupt,
    }
}

#[tokio::test(start_paused = true)]
async fn rejects_empty_preserves_utf8_and_paragraphs() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    let runtime = Handle::current();
    assert!(!session.submit(
        id,
        "　\t\n",
        vec![Mock::echo()],
        LIMIT,
        &runtime,
        tx.clone()
    ));
    assert!(rx.try_recv().is_err());
    assert!(session.submit(
        id,
        "  文🦀。\n\n B! ",
        vec![Mock::echo()],
        LIMIT,
        &runtime,
        tx
    ));
    assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
    assert_eq!(
        rx.recv().await.unwrap().1,
        Update::Chunk("文🦀。\n\n B!".into())
    );
    assert_eq!(rx.recv().await.unwrap().1, Update::End(Ok(())));
}

#[tokio::test(start_paused = true)]
async fn timeout_then_broken_stream_then_clean_fallback() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    let engines = vec![
        script(2000, &["迟到"], false),
        script(20, &["半句"], true),
        script(5, &["新", "结果"], false),
    ];
    assert!(session.submit(id, "a", engines, LIMIT, &Handle::current(), tx));
    for expected in [
        Update::Reset,
        Update::Reset,
        Update::Chunk("半句".into()),
        Update::Reset,
        Update::Chunk("新".into()),
        Update::Chunk("结果".into()),
        Update::End(Ok(())),
    ] {
        let event = rx.recv().await.unwrap();
        assert!(session.accepts(event.0));
        assert_eq!(event.1, expected);
    }
}

#[tokio::test(start_paused = true)]
async fn terminal_error_is_reported_once() {
    for (engine, error) in [
        (script(1100, &["迟到"], false), Failure::Timeout),
        (script(1, &[""], true), Failure::Interrupted),
    ] {
        let mut session = Session::default();
        let id = session.begin();
        let (tx, mut rx) = unbounded_channel();
        session.submit(id, "a", vec![engine], LIMIT, &Handle::current(), tx);
        let mut ends = vec![];
        while let Some(event) = rx.recv().await {
            if let Update::End(result) = event.1 {
                ends.push(result);
            }
        }
        assert_eq!(ends, [Err(error)]);
    }
}

#[tokio::test(start_paused = true)]
async fn replaces_slow_query_ignores_late_events_and_closes() {
    let mut session = Session::default();
    let (tx, mut rx) = unbounded_channel();
    let a = session.begin();
    let runtime = Handle::current();
    assert!(session.submit(
        a,
        "A",
        vec![script(500, &["A"], true), Mock::echo()],
        LIMIT,
        &runtime,
        tx.clone()
    ));
    assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
    let b = session.begin();
    assert!(!session.submit(
        a,
        "迟到的选区",
        vec![Mock::echo()],
        LIMIT,
        &runtime,
        tx.clone()
    ));
    assert!(session.submit(b, "B", vec![Mock::echo()], LIMIT, &runtime, tx.clone()));
    assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
    assert_eq!(rx.recv().await.unwrap().1, Update::Chunk("B".into()));
    assert_eq!(rx.recv().await.unwrap().1, Update::End(Ok(())));
    advance(LIMIT * 3).await;
    tokio::task::yield_now().await;
    assert!(rx.try_recv().is_err());
    tx.send(Event::local(a, Update::Chunk("A".into()))).unwrap();
    assert!(!session.accepts(rx.recv().await.unwrap().0));
    session.close();
    tx.send(Event::local(b, Update::End(Ok(())))).unwrap();
    assert!(!session.accepts(rx.recv().await.unwrap().0));
}

#[tokio::test(start_paused = true)]
async fn close_aborts_stream_and_prevents_fallback() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    session.submit(
        id,
        "A",
        vec![script(20, &["一", "二"], true), Mock::echo()],
        LIMIT,
        &Handle::current(),
        tx,
    );
    assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
    assert_eq!(rx.recv().await.unwrap().1, Update::Chunk("一".into()));
    session.close();
    assert!(rx.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn timeout_covers_entire_stream_and_next_engine_gets_a_fresh_limit() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    let engines = vec![
        script(600, &["残片", "超时"], false),
        script(800, &["成功"], false),
        script(1, &["多余"], false),
    ];
    assert!(session.submit(id, "A", engines, LIMIT, &Handle::current(), tx));
    for expected in [
        Update::Reset,
        Update::Chunk("残片".into()),
        Update::Reset,
        Update::Chunk("成功".into()),
        Update::End(Ok(())),
    ] {
        assert_eq!(
            session.take_update(rx.recv().await.unwrap()),
            Some(expected)
        );
    }
    assert!(rx.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn empty_chain_blank_success_and_exhaustion_allow_next_query() {
    let mut session = Session::default();
    let runtime = Handle::current();
    for (engines, expected) in [
        (vec![], vec![Update::End(Err(Failure::Unavailable))]),
        (
            vec![script(1, &["　"], false), script(1, &["有效"], false)],
            vec![
                Update::Reset,
                Update::Chunk("　".into()),
                Update::Reset,
                Update::Chunk("有效".into()),
                Update::End(Ok(())),
            ],
        ),
        (
            vec![script(1, &["残片"], true), script(1100, &["迟到"], false)],
            vec![
                Update::Reset,
                Update::Chunk("残片".into()),
                Update::Reset,
                Update::End(Err(Failure::Timeout)),
            ],
        ),
        (
            vec![Mock::echo()],
            vec![
                Update::Reset,
                Update::Chunk("A".into()),
                Update::End(Ok(())),
            ],
        ),
    ] {
        let id = session.begin();
        let (tx, mut rx) = unbounded_channel();
        assert!(session.submit(id, "A", engines, LIMIT, &runtime, tx.clone()));
        assert!(!session.submit(id, "重复", vec![Mock::echo()], LIMIT, &runtime, tx));
        let mut actual = Vec::new();
        while let Some(event) = rx.recv().await {
            actual.push(session.take_update(event).unwrap());
        }
        assert_eq!(actual, expected);
        assert!(!session.accepts(id));
    }
}

#[tokio::test(start_paused = true)]
async fn closing_event_receiver_drops_in_flight_attempt_before_timeout() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    assert!(session.submit(
        id,
        "A",
        vec![script(500, &["一", "二"], true), Mock::echo()],
        LIMIT,
        &Handle::current(),
        tx.clone()
    ));
    assert_eq!(rx.recv().await.unwrap().1, Update::Reset);
    assert_eq!(rx.recv().await.unwrap().1, Update::Chunk("一".into()));
    drop(rx);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(tx.strong_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn queued_events_from_a_thousand_replacements_leave_only_final_result() {
    let runtime = Handle::current();
    let mut session = Session::default();
    let (tx, mut rx) = unbounded_channel();
    // 每个旧任务先投递 Reset，再被下一次划词取代。界面延后处理整批事件。
    let mut pending = Vec::new();
    for _ in 0..1000 {
        let id = session.begin();
        assert!(session.submit(id, "A", vec![Mock::echo()], LIMIT, &runtime, tx.clone()));
        let event = rx.recv().await.unwrap();
        assert_eq!(event.0, id);
        assert_eq!(event.1, Update::Reset);
        pending.push(event);
    }
    let last = session.begin();
    assert!(session.submit(last, "B", vec![Mock::echo()], LIMIT, &runtime, tx));
    assert_eq!(pending.len(), 1000);
    for event in pending {
        assert!(session.take_update(event).is_none());
    }
    let mut visible = Vec::new();
    while let Some(event) = rx.recv().await {
        visible.push(session.take_update(event).unwrap());
    }
    assert_eq!(
        visible,
        [
            Update::Reset,
            Update::Chunk("B".into()),
            Update::End(Ok(()))
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn b12_only_newer_resets_switch_attempts_and_stale_events_cannot_finish() {
    let mut session = Session::default();
    let id = session.begin();
    let (tx, mut rx) = unbounded_channel();
    assert!(session.submit(
        id,
        "sample",
        vec![
            script(1, &["残片", "迟到"], true),
            script(1, &["完整"], false)
        ],
        LIMIT,
        &Handle::current(),
        tx
    ));
    let first = rx.recv().await.unwrap();
    assert_eq!(first.attempt().unwrap().index(), 0);
    assert_eq!(session.take_update(first), Some(Update::Reset));
    assert_eq!(
        session.take_update(rx.recv().await.unwrap()),
        Some(Update::Chunk("残片".into()))
    );
    let mut old = rx.recv().await.unwrap();
    let switch = rx.recv().await.unwrap();
    assert_eq!(switch.attempt().unwrap().index(), 1);
    assert_eq!(session.take_update(switch), Some(Update::Reset));
    old.1 = Update::End(Err(Failure::Timeout));
    assert!(session.take_update(old).is_none());
    assert!(
        session
            .take_update(Event::local(id, Update::Reset))
            .is_none()
    );
    for expected in [Update::Chunk("完整".into()), Update::End(Ok(()))] {
        let event = rx.recv().await.unwrap();
        assert_eq!(event.attempt().unwrap().index(), 1);
        assert_eq!(session.take_update(event), Some(expected));
    }
    assert!(rx.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn b12_only_transient_failures_can_advance_to_distinct_authorized_services() {
    use Failure::*;
    use glosel_core::{PauseReason, Translator, speech::Language};

    struct Service(u8, Failure, bool);
    impl Translator for Service {
        fn same_service(&self, other: &Self) -> bool {
            self.0 == other.0
        }
        fn allows_fallback(&self, _: &Self) -> bool {
            self.2
        }
        async fn translate(
            &self,
            _: &str,
            mut emit: impl FnMut(&str) + Send,
        ) -> Result<Option<Language>, Failure> {
            emit("片段");
            Err(self.1)
        }
    }

    async fn check(services: Vec<Service>, attempts: usize, last: Failure) {
        let mut session = Session::default();
        let id = session.begin();
        let (tx, mut rx) = unbounded_channel();
        assert!(session.submit(id, "sample", services, LIMIT, &Handle::current(), tx));
        for index in 0..attempts {
            for expected in [Update::Reset, Update::Chunk("片段".into())] {
                let event = rx.recv().await.unwrap();
                assert_eq!(event.attempt().unwrap().index(), index);
                assert_eq!(session.take_update(event), Some(expected));
            }
        }
        let end = rx.recv().await.unwrap();
        assert_eq!(end.attempt().unwrap().index(), attempts - 1);
        assert_eq!(session.take_update(end), Some(Update::End(Err(last))));
        assert!(rx.recv().await.is_none());
    }
    for error in [
        InvalidRequest,
        InvalidResponse,
        TooLong,
        Denied,
        Quota,
        WebRateLimited,
        CopyLocalOnly,
        Paused {
            reason: PauseReason::Busy,
            seconds: 60,
        },
    ] {
        check(
            vec![Service(1, error, true), Service(2, Network, true)],
            1,
            error,
        )
        .await;
    }
    for error in [Interrupted, Network, Unavailable, WebUnavailable, Timeout] {
        check(
            vec![Service(1, error, false), Service(2, Quota, true)],
            1,
            error,
        )
        .await;
        check(
            vec![
                Service(1, error, true),
                Service(2, Timeout, true),
                Service(1, Quota, true),
            ],
            2,
            Timeout,
        )
        .await;
    }
}
