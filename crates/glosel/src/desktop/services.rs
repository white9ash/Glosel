//! 独立命令只接收已校验配置，不创建托盘、监听器或取词任务。
use super::{RunMode, Settings};
use anyhow::{Context, Result, bail};
use glosel_core::config::{Config, TranslationService};
use glosel_platform::{CredentialError, CredentialTarget};

pub(super) fn run(mode: &RunMode) -> Result<()> {
    let config = Settings::standard()?
        .load()?
        .context("未找到 config.toml，请先配置翻译服务")?;
    match mode {
        RunMode::CredentialTarget(id) => {
            let service = selected(&config, id)?;
            if let Some(target) = CredentialTarget::for_service(service) {
                println!("{}", target.name());
            } else {
                println!("Google 网页翻译无需凭据");
            }
            Ok(())
        }
        RunMode::CheckCredentials => inspect(&config, CredentialTarget::read).map(|_| ()),
        _ => bail!("不支持的服务检查命令"),
    }
}

fn selected<'a>(config: &'a Config, id: &str) -> Result<TranslationService<'a>> {
    config
        .services()
        .find(|service| service.id() == id)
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
}
