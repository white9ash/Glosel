//! B10–B13 组合回归。以实际收到的请求和会话终态核对权限，不只检查配置列表。
use super::*;
use glosel_core::PauseReason;
use tokio::net::TcpListener;

const TEXT: &str = "Read at your own pace.";
const LIMIT: Duration = Duration::from_secs(8);

#[tokio::test]
async fn b10_legacy_disabled_and_explicit_modes_never_forward_after_failure() {
    timeout(LIMIT, async {
        let ai = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        for (name, flag, provider, failure) in [
            (
                "google-web",
                "--google-web",
                Provider::GoogleWeb,
                Failure::WebUnavailable,
            ),
            (
                "google-cloud",
                "--google",
                Provider::GoogleCloud,
                Failure::Unavailable,
            ),
        ] {
            // 所有配置都保存了两个可连接的 AI 定义。显式命令还要覆盖已授权的 AI 首选项。
            let order = format!("'{name}','a','b'");
            for (mode, config) in [
                (
                    RunMode::Resident,
                    routing::settings(&ai, &format!("provider='{name}'")),
                ),
                (
                    RunMode::Resident,
                    routing::settings(&ai, &format!("order=[{order}]")),
                ),
                (RunMode::Resident, routing::config(&ai, &order, false)),
                (
                    RunMode::parse(&[flag.into()]).unwrap(),
                    routing::config(&ai, "'a','b'", true),
                ),
            ] {
                let resident = matches!(mode, RunMode::Resident);
                let plan = mode.plan(Some(config)).unwrap();
                assert!(plan.ordered_config().is_none());
                assert_eq!(plan.service, Some(provider));
                let resolve = query::resolver(&plan, || Ok(None));
                let mut q = Queries::new(&plan, &google, &resolve);
                if resident {
                    q.click(TEXT);
                } else {
                    q.read_hotkey(TEXT);
                }
                let (_, socket, events) = q.pending(Sample::English).await;
                Endpoints::respond(socket, "502 Bad Gateway", "").await;
                q.failed(events, failure).await;
                routing::idle(&ai).await;
                // 下一次主动查询仍只交给原服务，成功后才允许复用。
                q.hotkey(
                    TEXT,
                    Expected::Request(Sample::English, "按自己的节奏阅读。"),
                )
                .await;
                routing::idle(&ai).await;
            }
        }
        // 旧配置的 AI 首项处于本地模式，不能越过它使用后面的网页服务。
        for setting in ["provider='offline'", "order=['a','google-web']"] {
            let plan = RunMode::Resident
                .plan(Some(routing::settings(&ai, setting)))
                .unwrap();
            let resolve = query::resolver(&plan, || Ok(None));
            let mut q = Queries::new(&plan, &google, &resolve);
            q.hotkey(TEXT, Expected::Failed(Failure::DictionaryUnavailable))
                .await;
            routing::idle(&ai).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn b12_google_can_forward_to_ai_but_limits_block_even_a_warm_backup() {
    timeout(LIMIT, async {
        let ai = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google = Endpoints::bind().await;
        for (name, key_index, reason) in [
            ("google-web", 0, PauseReason::WebLimit),
            ("google-cloud", 1, PauseReason::Quota),
        ] {
            let order = format!("'{name}','b','a'");
            let plan = RunMode::Resident
                .plan(Some(routing::config(&ai, &order, true)))
                .unwrap();
            let resolve = query::resolver(&plan, || Ok(None));
            let mut q = Queries::new(&plan, &google, &resolve);
            q.click(TEXT);
            let (_, socket, mut events) = q.pending(Sample::English).await;
            routing::idle(&ai).await;
            Endpoints::respond(socket, "502 Bad Gateway", "").await;
            let second = routing::receive_text(&ai, "b", key_index, TEXT).await;
            Endpoints::respond(
                second,
                "200 OK",
                r#"{"choices":[{"message":{"content":"备用译文"}}]}"#,
            )
            .await;
            for (index, update) in [
                (0, Update::Reset),
                (1, Update::Reset),
                (1, Update::Chunk("备用译文".into())),
                (1, Update::End(Ok(()))),
            ] {
                let event = events.recv().await.unwrap();
                assert_eq!(event.attempt().unwrap().index(), index);
                q.consume(event, Some(update));
            }
            assert!(events.recv().await.is_none());
            q.popup.assert_result(Source::OpenAi(2), "备用译文");
            routing::idle(&ai).await;
            google.assert_idle().await;

            // 同文仍先查第一项。限流和后续暂停都不能转交或显示上一轮的备用译文。
            q.read_hotkey(TEXT);
            let (_, socket, events) = q.pending(Sample::English).await;
            Endpoints::respond(socket, "429 Too Many Requests\r\nRetry-After: 60", "").await;
            let paused = Failure::Paused {
                reason,
                seconds: 60,
            };
            q.failed(events, paused).await;
            q.click(TEXT);
            q.finish(Expected::Paused(paused)).await;
            routing::idle(&ai).await;
        }
    })
    .await
    .unwrap();
}
