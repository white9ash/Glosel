//! 启动与查询共用的本机 HTTP 端点，禁止使用生产地址及真实凭据。
pub(super) mod routing;
use super::{Source, run_fixed};
use crate::startup::{LaunchPlan, RunMode, Service};
use glosel_core::config::{Config, Provider};
use glosel_engine::Google;
use glosel_platform::CredentialError;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

pub(super) enum Sample {
    Selection,
    Word,
    Wrapped,
    UnknownPhrase,
    SixWords,
    ShortSentence,
    Paragraph,
    English,
    Japanese,
    Bilingual,
    EnglishUs,
}

// 每轮创建独立引擎，避免上一次的缓存把越权调用伪装成零次请求。
pub(super) struct Endpoints {
    web: TcpListener,
    cloud: TcpListener,
}

impl Endpoints {
    pub(super) async fn bind() -> Self {
        Self {
            web: TcpListener::bind("127.0.0.1:0").await.unwrap(),
            cloud: TcpListener::bind("127.0.0.1:0").await.unwrap(),
        }
    }

    async fn receive(&self) -> (TcpStream, Provider) {
        tokio::select! {
            web = self.web.accept() => (web.unwrap().0, Provider::GoogleWeb),
            cloud = self.cloud.accept() => (cloud.unwrap().0, Provider::GoogleCloud),
        }
    }

    pub(super) fn assemble(
        &self,
        plan: &LaunchPlan,
        read: impl FnOnce() -> Result<String, CredentialError>,
    ) -> anyhow::Result<Service> {
        plan.assemble_with(
            read,
            |target| Ok(routing::fixture_key(plan.ordered_config().unwrap(), target)),
            || Google::loopback(self.web.local_addr().unwrap().port(), true),
            |key| {
                assert!(key == "fixture");
                Google::loopback(self.cloud.local_addr().unwrap().port(), false)
            },
        )
    }

    pub(super) async fn assert_idle(&self) {
        assert!(
            timeout(Duration::from_millis(5), self.receive())
                .await
                .is_err()
        );
    }

    pub(super) async fn reply(&self, sample: Sample) -> Provider {
        let (socket, provider, body) = self.pending(sample).await;
        Self::respond(socket, "200 OK", &body).await;
        provider
    }

    // 收到并校验完整请求后保留连接，由用例决定正常响应、注入故障或等待取消。
    pub(super) async fn pending(&self, sample: Sample) -> (TcpStream, Provider, String) {
        let (query, encoded, source, detected, translation) = match sample {
            Sample::Word => ("GloselUnknown", "GloselUnknown", "auto", "en", "词"),
            Sample::SixWords => (
                "right in the middle of nowhere",
                "right%20in%20the%20middle%20of%20nowhere",
                "auto",
                "en",
                "就在荒郊野外",
            ),
            Sample::ShortSentence => ("It works.", "It%20works.", "auto", "en", "它有效。"),
            Sample::UnknownPhrase => (
                "unknown  phrase",
                "unknown%20%20phrase",
                "auto",
                "en",
                "未知短语",
            ),
            Sample::Wrapped => (
                "“GloselUnknown!”",
                "%E2%80%9CGloselUnknown!%E2%80%9D",
                "auto",
                "en",
                "带标点",
            ),
            Sample::Paragraph => (
                r"Read, please!\r\n第二行？",
                "Read%2C%20please!%0D%0A%E7%AC%AC%E4%BA%8C%E8%A1%8C%EF%BC%9F",
                "auto",
                "en",
                "段落",
            ),
            Sample::Selection => (
                r"GloselAlpha\nGloselBravo",
                "GloselAlpha%0AGloselBravo",
                "auto",
                "en",
                "ok",
            ),
            Sample::English | Sample::EnglishUs => (
                "Read at your own pace.",
                "Read%20at%20your%20own%20pace.",
                if matches!(sample, Sample::EnglishUs) {
                    "en-US"
                } else {
                    "auto"
                },
                "en",
                "按自己的节奏阅读。",
            ),
            Sample::Japanese => (
                "これはペンです。",
                "%E3%81%93%E3%82%8C%E3%81%AF%E3%83%9A%E3%83%B3%E3%81%A7%E3%81%99%E3%80%82",
                "auto",
                "ja",
                "这是一支笔。",
            ),
            Sample::Bilingual => (
                r"Read at your own pace.\nこれはペンです。",
                "Read%20at%20your%20own%20pace.%0A%E3%81%93%E3%82%8C%E3%81%AF%E3%83%9A%E3%83%B3%E3%81%A7%E3%81%99%E3%80%82",
                "auto",
                "en",
                r"按自己的节奏阅读。📖\n这是一支笔。",
            ),
        };
        let (socket, provider) = self.receive().await;
        let mut stream = BufReader::new(socket);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        let web = provider == Provider::GoogleWeb;
        // 只断言布尔条件，即使失败也不输出请求内容。
        if web {
            assert!(
                line.starts_with("GET /translate_a/single?")
                    && line.contains(&format!("&sl={source}&tl=zh-CN&"))
                    && line.ends_with(&format!("&q={encoded} HTTP/1.1\r\n"))
            );
        } else {
            assert!(line == "POST /language/translate/v2 HTTP/1.1\r\n");
        }
        let mut body_len = 0;
        let mut key = false;
        loop {
            line.clear();
            assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            let (name, value) = line.trim().split_once(": ").unwrap();
            match name.to_ascii_lowercase().as_str() {
                "content-length" => body_len = value.parse::<usize>().unwrap(),
                "x-goog-api-key" => {
                    assert!(value == "fixture");
                    key = true;
                }
                "authorization" | "cookie" => panic!("请求带有额外凭据"),
                _ => {}
            }
        }
        assert_ne!(key, web);
        let response = if web {
            assert_eq!(body_len, 0);
            format!(r#"[[["{translation}"]],null,"{detected}"]"#)
        } else {
            assert!((1..512).contains(&body_len));
            let mut body = vec![0; body_len];
            stream.read_exact(&mut body).await.unwrap();
            assert!(
                std::str::from_utf8(&body)
                    .unwrap()
                    .contains(&format!(r#""q":"{query}""#))
            );
            format!(
                r#"{{"data":{{"translations":[{{"translatedText":"{translation}","detectedSourceLanguage":"{detected}"}}]}}}}"#
            )
        };
        (stream.into_inner(), provider, response)
    }

    pub(super) async fn respond(mut socket: TcpStream, status: &str, body: &str) {
        let message = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(message.as_bytes()).await.unwrap();
    }
}

#[tokio::test]
async fn desktop_assembly_respects_overrides_without_prefetch_or_extra_credentials() {
    use Provider::*;
    let servers = Endpoints::bind().await;
    for (setting, configured) in [
        (None, None),
        (Some("offline"), Some(Offline)),
        (Some("google-web"), Some(GoogleWeb)),
        (Some("google-cloud"), Some(GoogleCloud)),
    ] {
        for (flag, expected) in [
            (None, configured),
            (Some("--dictionary"), Some(Offline)),
            (Some("--google-web"), Some(GoogleWeb)),
            (Some("--google"), Some(GoogleCloud)),
            (Some("--check-google-web-window"), Some(GoogleWeb)),
            (Some("--demo"), None),
            (Some("--measure"), None),
            (Some("--check-uia"), None),
        ] {
            let mode =
                RunMode::parse(&flag.into_iter().map(String::from).collect::<Vec<_>>()).unwrap();
            assert!(mode.uses_tray());
            let config = setting.map(|value| {
                Config::parse(&format!("version=1\ntranslation.provider='{value}'")).unwrap()
            });
            let plan = mode.plan(config).unwrap();
            let mut reads = 0;
            let service = servers
                .assemble(&plan, || {
                    reads += 1;
                    Ok("fixture".into())
                })
                .unwrap();
            assert_eq!(reads, usize::from(expected == Some(GoogleCloud)));
            let (status, source) = match expected {
                None => ("本地回显", Source::Echo),
                Some(Offline) => ("本地词典", Source::Dictionary),
                Some(GoogleWeb) => ("Google 网页翻译", Source::Google("Google 网页翻译")),
                Some(GoogleCloud) => ("Google Cloud · BYOK", Source::Google("Google Cloud · BYOK")),
            };
            assert_eq!(service.status(), status);
            assert_eq!(Source::from(&service), source);
            servers.assert_idle().await;
        }
    }
}

#[test]
fn cloud_credential_failure_prevents_both_clients_from_starting() {
    for mode in [
        RunMode::Resident,
        RunMode::Service(Provider::GoogleCloud),
        RunMode::CheckGoogle(Provider::GoogleCloud),
    ] {
        let config = matches!(mode, RunMode::Resident)
            .then(|| Config::parse("version=1\ntranslation.provider='google-cloud'").unwrap());
        let plan = mode.plan(config).unwrap();
        for reason in [
            CredentialError::Missing,
            CredentialError::Unavailable,
            CredentialError::Invalid,
        ] {
            let error = plan
                .assemble_with(
                    || Err(reason),
                    |_| panic!("单服务不能读取候选凭据"),
                    || panic!("不得切换网页服务"),
                    |_| panic!("缺凭据不能构造客户端"),
                )
                .err()
                .unwrap();
            let message = error.to_string();
            assert!(
                message.contains("Glosel/GoogleTranslation/v2") && message.contains("--dictionary")
            );
        }
        let error = plan
            .assemble(|| Ok("invalid fixture".into()))
            .err()
            .unwrap();
        let message = format!("{error:#}");
        assert!(
            message.contains("Glosel/GoogleTranslation/v2") && !message.contains("invalid fixture")
        );
    }
}

#[tokio::test]
async fn b10_selected_google_probe_reads_only_its_own_credential_and_sends_one_sample() {
    use super::services::connect;
    let servers = Endpoints::bind().await;
    let ai = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = routing::config(&ai, "'a','google-cloud','google-web'", true);
    for (id, provider) in [
        ("google-web", Provider::GoogleWeb),
        ("google-cloud", Provider::GoogleCloud),
    ] {
        let mode = RunMode::parse(&["--check-service".into(), id.into()]).unwrap();
        assert!(!mode.uses_tray());
        let mut reads = 0;
        let probe = connect(
            &config,
            id,
            |target| {
                assert_eq!(target.name(), "Glosel/GoogleTranslation/v2");
                reads += 1;
                Ok("fixture".into())
            },
            || Google::loopback(servers.web.local_addr().unwrap().port(), true),
            |key| {
                assert!(key == "fixture");
                Google::loopback(servers.cloud.local_addr().unwrap().port(), false)
            },
        );
        let (result, actual) = timeout(Duration::from_secs(3), async {
            tokio::join!(probe, servers.reply(Sample::English))
        })
        .await
        .unwrap();
        result.unwrap();
        assert_eq!(actual, provider);
        assert_eq!(reads, usize::from(provider == Provider::GoogleCloud));
        servers.assert_idle().await;
        routing::idle(&ai).await;
    }
}

#[tokio::test]
async fn c10_web_limit_stops_before_second_public_sample() {
    use glosel_core::{Failure, PauseReason};

    let mode = RunMode::parse(&["--check-google-web".into()]).unwrap();
    let plan = mode.plan(None).unwrap();
    let servers = Endpoints::bind().await;
    let service = servers
        .assemble(&plan, || panic!("网页检查不应读取凭据"))
        .unwrap();
    let (result, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(run_fixed(&mode, &service), async {
            let (socket, provider, _) = servers.pending(Sample::English).await;
            assert_eq!(provider, Provider::GoogleWeb);
            Endpoints::respond(socket, "429 Too Many Requests", "private-marker").await;
        })
    })
    .await
    .unwrap();
    let error = result.unwrap_err();
    assert_eq!(
        error.downcast_ref::<Failure>(),
        Some(&Failure::Paused {
            reason: PauseReason::WebLimit,
            seconds: 60,
        })
    );
    assert!(!error.to_string().contains("private-marker"));
    servers.assert_idle().await;
}

#[tokio::test]
async fn fixed_checks_only_send_built_in_samples_on_explicit_execution() {
    use Provider::*;
    use Sample::*;
    let servers = Endpoints::bind().await;
    for (flag, expected, samples) in [
        ("--check-google-web", GoogleWeb, vec![English, Japanese]),
        ("--check-google", GoogleCloud, vec![English, Japanese]),
        ("--check-google-web-en", GoogleWeb, vec![EnglishUs]),
    ] {
        let mode = RunMode::parse(&[flag.into()]).unwrap();
        assert!(!mode.uses_tray());
        let plan = mode.plan(None).unwrap();
        assert!(plan.listening == glosel_platform::Listening::Off);
        let mut reads = 0;
        let service = servers
            .assemble(&plan, || {
                reads += 1;
                Ok("fixture".into())
            })
            .unwrap();
        assert_eq!(reads, usize::from(expected == GoogleCloud));
        servers.assert_idle().await;
        timeout(Duration::from_secs(3), async {
            let (result, ()) = tokio::join!(run_fixed(&mode, &service), async {
                for sample in samples {
                    assert_eq!(servers.reply(sample).await, expected);
                }
            });
            result.unwrap();
        })
        .await
        .unwrap();
        servers.assert_idle().await;
    }
}
