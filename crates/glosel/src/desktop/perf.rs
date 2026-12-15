//! 复用现有正文测量回传。排版完成与屏幕实际呈现是不同的观测点。
use glosel_core::{Failure, Translator, config::Config, speech::Language};
use glosel_core::{RequestId, interaction::Action};
use std::time::Instant;

// 只有显式离线验收会话可在生词本中显示测量控件。
pub(super) struct Controls(pub async_channel::Sender<glosel_platform::Command>);
impl gpui::Global for Controls {}

pub(super) fn validate(config: Option<&Config>) -> anyhow::Result<()> {
    let Some(config) = config else {
        anyhow::bail!("验收需预先创建隔离配置")
    };
    anyhow::ensure!(
        config.services().next().is_none()
            && !config.draft().copy
            && config.collins_loopback_port().is_none()
            && config.hotkeys().vocabulary.is_some(),
        "验收仅接受禁用模拟复制、无在线服务且已配置生词本快捷键的离线配置"
    );
    Ok(())
}

pub(super) const ORIGINAL: &str = "按自己的节奏阅读。";
pub(super) const ENGLISH: &str = "It works.";
pub(super) const LONG: &str = "这是离线朗读测试。请按自己的节奏阅读。你可以在播放时点击停止，也可以按退出键关闭窗口。第一段，观察湖边的树木。第二段，听一听风吹树叶的声音。第三段，回到书桌前，记下今天的阅读笔记。";
pub(super) struct Fixture;
impl Translator for Fixture {
    async fn translate(
        &self,
        text: &str,
        mut emit: impl FnMut(&str) + Send,
    ) -> Result<Option<Language>, Failure> {
        if text == ENGLISH {
            emit("它有效。");
            return Ok(Language::parse("en"));
        }
        if text == LONG {
            for page in 1..=20 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                emit(&format!(
                    "Paragraph {page}. Read at your own pace. Watch the trees by the lake and listen to the wind.\n\n"
                ));
            }
            return Ok(Language::parse("zh-CN"));
        }
        if text != ORIGINAL {
            return Err(Failure::Denied);
        }
        for chunk in ["Read ", "at your ", "own pace."] {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            emit(chunk);
        }
        Ok(Language::parse("zh-CN"))
    }
}

#[derive(Default)]
pub(super) struct Timeline(Option<Query>);

struct Query {
    id: RequestId,
    start: Instant,
    first: bool,
    chunk: bool,
    end: Option<Instant>,
}

impl Timeline {
    pub fn chunk(&mut self, id: RequestId) {
        if let Some(q) = self
            .0
            .as_mut()
            .filter(|q| q.id == id && !q.chunk && q.end.is_none())
        {
            q.chunk = true;
            tracing::debug!(target:"glosel_perf",stage="first_chunk",elapsed_us=q.start.elapsed().as_micros());
        }
    }

    pub fn start<T>(&mut self, action: &Action<T>) {
        self.0 = match *action {
            Action::Demo(id) => Some(Query {
                id,
                start: Instant::now(),
                first: true,
                chunk: false,
                end: None,
            }),
            Action::Query(id, _, start) | Action::Verify(id, start) => Some(Query {
                id,
                start,
                first: true,
                chunk: false,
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
    fn b22_measurement_requires_offline_config_and_book_key() {
        assert!(validate(None).is_err());
        let base = "version=1\nhotkeys.vocabulary='Ctrl+Shift+8'\n";
        for extra in [
            "",
            "translation.provider='google-web'",
            "selection.copy_enabled=true",
        ] {
            let parsed = Config::parse(&format!("{base}{extra}")).unwrap();
            assert_eq!(validate(Some(&parsed)).is_ok(), extra.is_empty());
        }
        assert!(validate(Some(&Config::parse("version=1").unwrap())).is_err());
    }

    #[tokio::test]
    async fn b08_fixture_reports_original_language_for_public_samples_only() {
        let mut chunks = Vec::new();
        let lang = Fixture
            .translate(ORIGINAL, |s| chunks.push(s.to_owned()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(chunks, ["Read ", "at your ", "own pace."]);
        assert_eq!(lang.tag(), "zh-cn");
        let mut translation = String::new();
        let lang = Fixture
            .translate(ENGLISH, |s| translation.push_str(s))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lang.tag(), "en");
        assert_eq!(translation, "它有效。");
        assert!(Fixture.translate(&translation, |_| panic!()).await.is_err());
        assert!(Fixture.translate("other", |_| panic!()).await.is_err());
    }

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
