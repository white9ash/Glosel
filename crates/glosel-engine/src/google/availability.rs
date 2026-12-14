//! 每个服务实例独立管理成功缓存、连续失败和冷却。没有后台重试任务。
use glosel_core::{Failure, PauseReason};
use reqwest::{Response, header::RETRY_AFTER};
use std::{
    collections::VecDeque,
    time::{Duration, SystemTime},
};
use tokio::time::Instant;

type Translation = (String, String);
const DEFAULT_WAIT: Duration = Duration::from_secs(60);
const TRANSIENT_WAIT: Duration = Duration::from_secs(30);

fn paused(reason: PauseReason, wait: Duration) -> Failure {
    Failure::Paused {
        reason,
        seconds: wait
            .as_secs()
            .saturating_add(u64::from(wait.subsec_nanos() != 0)),
    }
}

#[derive(Default)]
pub(super) struct State {
    cache: VecDeque<(String, Translation)>,
    pause: Option<(Instant, Duration, PauseReason)>,
    failures: u8,
}

impl State {
    pub(super) fn lookup(&mut self, text: &str) -> Result<Option<Translation>, Failure> {
        if let Some(index) = self.cache.iter().position(|(key, _)| key == text)
            && let Some(entry) = self.cache.remove(index)
        {
            let hit = entry.1.clone();
            self.cache.push_front(entry);
            return Ok(Some(hit));
        }
        self.check_cooldown()?;
        Ok(None)
    }

    pub(super) fn check_cooldown(&mut self) -> Result<(), Failure> {
        if let Some((start, wait, reason)) = self.pause {
            let left = wait.saturating_sub(start.elapsed());
            if !left.is_zero() {
                return Err(paused(reason, left));
            }
            self.pause = None;
        }
        Ok(())
    }

    pub(super) fn remember(&mut self, text: &str, result: &Translation) {
        self.failures = 0;
        if result.0.len() + result.1.len() <= 32 * 1024 {
            self.cache.push_front((text.to_owned(), result.clone()));
            self.cache.truncate(32);
        }
    }

    // 只在一次尝试明确失败时更新。丢弃 Future、命中缓存或校验失败都不会累计。
    pub(super) fn failed(
        &mut self,
        error: Failure,
        status: Option<u16>,
        advice: Option<Duration>,
    ) -> Failure {
        let advised = advice.filter(|d| !d.is_zero());
        let wait = advised.unwrap_or(DEFAULT_WAIT);
        let (reason, wait) = match error {
            Failure::WebRateLimited => (PauseReason::WebLimit, wait),
            Failure::Quota => (PauseReason::Quota, wait),
            Failure::Denied => (PauseReason::Denied, wait),
            Failure::WebUnavailable if matches!(status, Some(401 | 403)) => {
                (PauseReason::WebDenied, wait)
            }
            _ if status == Some(503) && advised.is_some() => (PauseReason::Busy, wait),
            Failure::Timeout
            | Failure::Network
            | Failure::InvalidResponse
            | Failure::WebUnavailable
            | Failure::Unavailable => {
                self.failures += 1;
                if self.failures < 3 {
                    return error;
                }
                (PauseReason::Repeated, TRANSIENT_WAIT)
            }
            _ => return error,
        };
        self.failures = 0;
        self.pause = Some((Instant::now(), wait, reason));
        paused(reason, wait)
    }
}

pub(super) fn server_wait(response: &Response) -> Option<Duration> {
    retry_after(
        response.headers().get(RETRY_AFTER)?.to_str().ok()?,
        SystemTime::now(),
    )
}

fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    // 整数解析会接受前导加号。等待秒数只接受十进制数字，其余按 HTTP 日期解析。
    if value.bytes().all(|b| b.is_ascii_digit()) {
        return value.parse().ok().map(Duration::from_secs);
    }
    httpdate::parse_http_date(value)
        .ok()?
        .duration_since(now)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::advance;

    #[tokio::test(start_paused = true)]
    async fn cache_hits_do_not_extend_cooldown_and_old_entries_are_evicted() {
        let mut state = State::default();
        for i in 0..33 {
            state.remember(&i.to_string(), &("译文".into(), "en".into()));
        }
        assert!(state.lookup("0").unwrap().is_none());
        let now = SystemTime::UNIX_EPOCH;
        let wait = retry_after("Thu, 01 Jan 1970 00:01:00 GMT", now).unwrap();
        assert_eq!(retry_after("60", now), Some(wait));
        assert!(retry_after("bad", now).is_none());
        assert_eq!(retry_after("+7", now), None);
        assert_eq!(
            retry_after(
                "Thu, 01 Jan 1970 00:01:00 GMT",
                now + Duration::from_secs(61)
            ),
            None
        );
        state.failed(Failure::WebRateLimited, Some(429), Some(wait));
        assert!(state.lookup("1").unwrap().is_some());
        advance(Duration::from_millis(59_999)).await;
        assert_eq!(
            state.lookup("new"),
            Err(Failure::Paused {
                reason: PauseReason::WebLimit,
                seconds: 1
            })
        );
        advance(Duration::from_millis(1)).await;
        assert!(state.lookup("new").unwrap().is_none());
        state.remember("new", &("新".into(), "en".into()));
        assert!(state.lookup("1").unwrap().is_some());
        assert!(state.lookup("2").unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn only_completed_transient_failures_count_and_real_success_resets() {
        let mut state = State::default();
        for _ in 0..2 {
            assert_eq!(state.failed(Failure::Network, None, None), Failure::Network);
        }
        state.remember("saved", &("成功".into(), "en".into()));
        for error in [
            Failure::Timeout,
            Failure::TooLong,
            Failure::InvalidRequest,
            Failure::InvalidResponse,
        ] {
            assert_eq!(state.failed(error, None, None), error);
        }
        assert!(state.lookup("saved").unwrap().is_some());
        let paused = Failure::Paused {
            reason: PauseReason::Repeated,
            seconds: 30,
        };
        assert_eq!(state.failed(Failure::Unavailable, Some(502), None), paused);
        assert_eq!(state.lookup("new"), Err(paused));
        advance(TRANSIENT_WAIT).await;
        assert!(state.lookup("new").unwrap().is_none());
        assert_eq!(state.failed(Failure::Network, None, None), Failure::Network);
    }
}
