//! 独立命令只接收已校验配置，不创建托盘、监听器或取词任务。
use super::{RunMode, Settings};
use anyhow::{Context, Result, bail};
use glosel_core::Failure;
use glosel_core::config::{Config, TranslationService};
use glosel_engine::{Google, check_openai_connection};
use glosel_platform::{CredentialError, CredentialTarget};

pub(super) fn run(mode: &RunMode) -> Result<()> {
    let config = Settings::standard()?
        .load()?
        .context("未找到 config.toml，请先配置翻译服务")?;
    match mode {
        RunMode::CredentialTarget(id) => {
            let (_, service) = selected(&config, id)?;
            if let Some(target) = CredentialTarget::for_service(service) {
                println!("{}", target.name());
            } else {
                println!("Google 网页翻译无需凭据");
            }
            Ok(())
        }
        RunMode::CheckCredentials => inspect(&config, CredentialTarget::read).map(|_| ()),
        RunMode::CheckService(id) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(connect(
                &config,
                id,
                CredentialTarget::read,
                Google::web,
                Google::new,
            )),
        _ => bail!("不支持的服务检查命令"),
    }
}

fn selected<'a>(config: &'a Config, id: &str) -> Result<(usize, TranslationService<'a>)> {
    config
        .services()
        .enumerate()
        .find(|(_, service)| service.id() == id)
        .map(|(index, service)| (index + 1, service))
        .context("未启用该服务，请检查 translation.order 或 translation.provider")
}

fn key_for(
    service: TranslationService<'_>,
    read: impl FnOnce(&CredentialTarget) -> Result<String, CredentialError>,
) -> Result<Option<String>, CredentialError> {
    CredentialTarget::for_service(service)
        .as_ref()
        .map(read)
        .transpose()
}

// 连接检查只解析一次目标，凭据和请求共用同一份只读配置快照。
pub(super) async fn connect(
    config: &Config,
    id: &str,
    read: impl FnOnce(&CredentialTarget) -> Result<String, CredentialError>,
    web: impl FnOnce() -> Result<Google, Failure>,
    cloud: impl FnOnce(&str) -> Result<Google, Failure>,
) -> Result<()> {
    use TranslationService::*;
    let (position, service) = selected(config, id)?;
    let key = key_for(service, read)
        .context("未发送请求，请用 --credential-target 服务ID 核对 Windows 普通凭据地址")?;
    let provider = match service {
        GoogleWeb => "Google 网页翻译",
        GoogleCloud => "Google Cloud",
        OpenAi(_) => "OpenAI 兼容服务",
    };
    tracing::info!(
        position,
        provider,
        "将向指定服务发送一次公开英文样例，个人密钥服务可能计费"
    );
    let start = std::time::Instant::now();
    match (service, key.as_deref()) {
        (OpenAi(ai), Some(key)) => check_openai_connection(ai, key).await?,
        (GoogleWeb, None) => super::check_google(&web()?, &super::SAMPLES[..1]).await?,
        (GoogleCloud, Some(key)) => super::check_google(&cloud(key)?, &super::SAMPLES[..1]).await?,
        _ => bail!("凭据与服务不匹配，未发送请求"),
    }
    tracing::info!(
        position,
        provider,
        elapsed_ms = start.elapsed().as_millis(),
        "连接测试通过"
    );
    Ok(())
}

// 主动检查才遍历启用列表，逐项丢弃密码。不可用的候选不会阻止检查后续项。
fn inspect(
    config: &Config,
    mut read: impl FnMut(&CredentialTarget) -> Result<String, CredentialError>,
) -> Result<usize> {
    let mut ready = 0;
    for (index, service) in config.services().enumerate() {
        let position = index + 1;
        match key_for(service, &mut read) {
            Ok(_) => ready += 1,
            Err(reason) => tracing::warn!(position, %reason, "已跳过该服务"),
        }
    }
    tracing::info!(ready, "本地凭据检查结束，未连接服务，未验证密钥有效性");
    if ready == 0 {
        bail!("没有可用的翻译服务，请检查启用顺序并用 --credential-target 服务ID 确认普通凭据地址");
    }
    Ok(ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(order: &str) -> Config {
        Config::parse(&format!(
            r#"version=1
translation.order=[{order}]
[[translation.openai]]
id="local-ai"
base_url="http://127.0.0.1:8080/v1"
model="example-model"
"#
        ))
        .unwrap()
    }

    #[test]
    fn b10_inspection_skips_missing_keys_in_order_without_expanding_permissions() {
        let all = config("'local-ai','google-web','google-cloud'");
        let mut names = Vec::new();
        let ready = inspect(&all, |target| {
            names.push(target.name().to_owned());
            Err(CredentialError::Missing)
        })
        .unwrap();
        assert_eq!(ready, 1);
        assert_eq!(names.len(), 2);
        assert!(names[0].starts_with("Glosel/OpenAI/v1/"));
        assert_eq!(names[1], "Glosel/GoogleTranslation/v2");
        let cloud = config("'google-cloud'");
        assert!(selected(&cloud, "local-ai").is_err());
        assert!(selected(&cloud, "google-web").is_err());
        for reason in [
            CredentialError::Missing,
            CredentialError::Invalid,
            CredentialError::Unavailable,
        ] {
            let mut reason = Some(reason);
            let error = inspect(&cloud, |_| Err(reason.take().unwrap())).unwrap_err();
            assert!(error.to_string().contains("没有可用"));
        }
        assert!(inspect(&config(""), |_| panic!("离线不可读凭据")).is_err());
        assert_eq!(inspect(&all, |_| Ok("fixture".into())).unwrap(), 3);
    }

    #[tokio::test]
    async fn b10_switching_endpoint_cannot_reuse_or_forward_the_previous_key() {
        use std::time::Duration;
        use tokio::{
            io::{AsyncBufReadExt, AsyncReadExt, BufReader},
            net::TcpListener,
            time::timeout,
        };
        let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = |server: &TcpListener| {
            Config::parse(&format!(
                r#"version=1
translation.order=["google-cloud","ai","google-web"]
[[translation.openai]]
id="ai"
base_url="http://{}/PRIVATE"
model="example"
system_prompt="PRIVATE"
"#,
                server.local_addr().unwrap()
            ))
            .unwrap()
        };
        let original = at(&first);
        let changed = at(&second);
        let target = CredentialTarget::for_service(selected(&original, "ai").unwrap().1).unwrap();
        let read = |name: &CredentialTarget| {
            if *name == target {
                Ok("fixture".into())
            } else {
                Err(CredentialError::Missing)
            }
        };
        let web = || panic!("不能回退到网页翻译");
        let cloud = |_: &str| panic!("不能回退到 Cloud");
        let disabled = connect(
            &config("'google-cloud'"),
            "local-ai",
            |_| panic!("未启用时禁止读取凭据"),
            web,
            cloud,
        )
        .await;
        assert!(disabled.is_err());
        let missing = connect(&changed, "ai", read, web, cloud).await.unwrap_err();
        assert!(missing.is::<CredentialError>());
        assert!(
            timeout(Duration::from_millis(20), second.accept())
                .await
                .is_err()
        );
        let server = async {
            let mut reader = BufReader::new(first.accept().await.unwrap().0);
            let mut line = String::new();
            let mut size = None;
            let mut auth = false;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(n) = lower.strip_prefix("content-length:") {
                    size = Some(n.trim().parse::<usize>().unwrap());
                }
                auth |= lower.trim() == "authorization: bearer fixture";
            }
            assert!(auth);
            let mut body = vec![0; size.unwrap()];
            reader.read_exact(&mut body).await.unwrap();
            assert!(!String::from_utf8_lossy(&body).contains("PRIVATE"));
            super::super::loopback::Endpoints::respond(
                reader.into_inner(),
                "401 Unauthorized",
                "PRIVATE fixture",
            )
            .await;
        };
        let (result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(connect(&original, "ai", read, web, cloud), server)
        })
        .await
        .unwrap();
        let error = result.unwrap_err();
        assert_eq!(error.downcast_ref::<Failure>(), Some(&Failure::Denied));
        let diagnostic = format!("{error:#?}");
        assert!(
            !diagnostic.contains("PRIVATE")
                && !diagnostic.contains("fixture")
                && !diagnostic.contains("127.0.0.1")
        );
        assert!(
            timeout(Duration::from_millis(20), first.accept())
                .await
                .is_err()
        );
    }
}
