//! 复用现有正文测量回传。排版完成与屏幕实际呈现是不同的观测点。
use glosel_core::{RequestId, interaction::Action};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Timeline(Option<Query>);

struct Query {
    id: RequestId,
    start: Instant,
    first: bool,
    end: Option<Instant>,
}

impl Timeline {
    pub fn start<T>(&mut self, action: &Action<T>) {
        self.0 = match *action {
            Action::Query(id, _, start) | Action::Verify(id, start) => Some(Query {
                id,
                start,
                first: true,
                end: None,
            }),
            Action::Ignore => return,
            _ => None,
        };
    }

    pub fn end(&mut self, id: RequestId) {
        if let Some(q) = self.0.as_mut().filter(|q| q.id == id && q.end.is_none()) {
            let now = Instant::now();
            q.end = Some(now);
            tracing::debug!(target: "glosel_perf", stage = "terminal", elapsed_us = now.duration_since(q.start).as_micros());
        }
    }

    // 仅在界面确认请求和正文版本仍然有效后调用。首轮排版也可能已是终态。
    pub fn layout(&mut self, id: RequestId) {
        let Some(q) = self.0.as_mut().filter(|q| q.id == id) else {
            return;
        };
        let now = Instant::now();
        if q.first {
            q.first = false;
            tracing::debug!(target: "glosel_perf", stage = "first_layout", elapsed_us = now.duration_since(q.start).as_micros());
        }
        if let Some(end) = q.end {
            tracing::debug!(target: "glosel_perf", stage = "result_layout", elapsed_us = now.duration_since(end).as_micros());
            self.0 = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_follows_only_the_current_query_and_finishes_once() {
        let mut timeline = Timeline::default();
        let mut session = glosel_core::Session::default();
        let old = session.begin();
        let id = session.begin();
        timeline.start(&Action::Query(old, (), Instant::now()));
        timeline.start(&Action::<()>::Verify(id, Instant::now()));
        timeline.end(old);
        timeline.layout(old);
        assert!(
            timeline
                .0
                .as_ref()
                .is_some_and(|q| q.first && q.end.is_none())
        );
        timeline.layout(id);
        assert!(timeline.0.as_ref().is_some_and(|q| !q.first));
        timeline.end(id);
        timeline.layout(id);
        timeline.layout(id);
        assert!(timeline.0.is_none());
        timeline.start(&Action::Query(session.begin(), (), Instant::now()));
        timeline.start(&Action::<()>::Clear);
        assert!(timeline.0.is_none());
    }
}
