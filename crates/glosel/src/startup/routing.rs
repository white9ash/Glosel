//! 常驻入口按配置顺序装配候选。所有凭据读取都在启动时完成，不进入取词线程。
use super::Service;
use anyhow::{Result, bail};
use glosel_core::{
    Failure, Translator,
    config::{Config, TranslationService},
    speech::Language,
};
use glosel_engine::{CollinsLoopback, Google, OpenAi};
use glosel_platform::{CredentialError, CredentialTarget};

/// 已启用且可用的翻译器。位置从 1 开始，跳过缺失凭据后仍与配置顺序对应。
#[derive(Clone)]
pub enum Candidate {
    /// Google 网页或 Cloud，沿用各自的缓存和暂停策略。
    Google(Google),
    /// 固定配置序号和专属客户端，不在界面或日志展示用户定义的标识。
    Ai(usize, OpenAi),
}

impl Translator for Candidate {
    fn same_service(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Google(a), Self::Google(b)) => a.is_web() == b.is_web(),
            (Self::Ai(_, a), Self::Ai(_, b)) => a.same_service(b),
            _ => false,
        }
    }

    fn allows_fallback(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Google(a), Self::Google(b)) => a.allows_fallback(b),
            _ => true,
        }
    }

    async fn translate(
        &self,
        text: &str,
        emit: impl FnMut(&str) + Send,
    ) -> Result<Option<Language>, Failure> {
        match self {
            Self::Google(engine) => engine.translate(text, emit).await,
            Self::Ai(_, engine) => engine.translate(text, emit).await,
        }
    }
}

pub(crate) fn key_for(
    service: TranslationService<'_>,
    read: impl FnOnce(&CredentialTarget) -> Result<String, CredentialError>,
) -> Result<Option<String>, CredentialError> {
    CredentialTarget::for_service(service)
        .as_ref()
        .map(read)
        .transpose()
}

pub(crate) fn ordered(
    config: &Config,
    mut read: impl FnMut(&CredentialTarget) -> Result<String, CredentialError>,
    mut web: impl FnMut() -> Result<Google, Failure>,
    mut cloud: impl FnMut(&str) -> Result<Google, Failure>,
) -> Result<Service> {
    if !config.allows_fallback() {
        bail!("未授权按顺序转交翻译请求");
    }
    let mut candidates = Vec::new();
    for (index, service) in config.services().enumerate() {
        let position = index + 1;
        let key = match key_for(service, &mut read) {
            Ok(key) => key,
            Err(reason) => {
                tracing::warn!(position, %reason, "凭据不可用，已跳过该服务");
                continue;
            }
        };
        let engine = match (service, key.as_deref()) {
            (TranslationService::GoogleWeb, None) => web().map(Candidate::Google),
            (TranslationService::GoogleCloud, Some(key)) => cloud(key).map(Candidate::Google),
            (TranslationService::OpenAi(ai), Some(key)) => {
                OpenAi::new(ai, key).map(|client| Candidate::Ai(position, client))
            }
            _ => bail!("凭据与服务不匹配"),
        };
        match engine {
            Ok(engine) => candidates.push(engine),
            Err(reason) => tracing::warn!(position, %reason, "服务初始化失败，已跳过"),
        }
    }
    if candidates.is_empty() {
        bail!("没有可用的翻译服务，请检查 translation.order 并运行 --check-credentials");
    }
    let dictionary = config
        .collins_loopback_port()
        .map(CollinsLoopback::new)
        .transpose()?;
    Ok(Service::Ordered(candidates, dictionary))
}
