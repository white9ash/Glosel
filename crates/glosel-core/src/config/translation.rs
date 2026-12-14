//! 配置文件只描述服务和顺序。客户端、凭据及跨服务转交均由后续装配阶段处理。
use super::{ConfigError, Provider};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU16,
};
use url::{Host, Url};

/// 按用户指定的顺序返回的普通翻译候选。离线模式没有候选。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TranslationService<'a> {
    /// Google 网页翻译。
    GoogleWeb,
    /// Google Cloud Basic v2。
    GoogleCloud,
    /// 用户定义的 OpenAI 兼容服务。
    OpenAi(&'a OpenAiService),
}

impl<'a> TranslationService<'a> {
    /// 配置中用于显式选择服务的标识。不能用它单独绑定凭据。
    pub fn id(self) -> &'a str {
        match self {
            Self::GoogleWeb => "google-web",
            Self::GoogleCloud => "google-cloud",
            Self::OpenAi(service) => service.id(),
        }
    }
}

/// OpenAI 兼容服务的非凭据参数。避免实现 Debug 以免泄露端点、模型或提示词。
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OpenAiService {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) base_url: String,
    #[serde(default)]
    pub(super) model: String,
    #[serde(default = "default_prompt")]
    pub(super) system_prompt: String,
    #[serde(default)]
    pub(super) stream: bool,
}

pub(super) fn default_prompt() -> String {
    "请将用户提供的原文翻译为简体中文，只输出译文。".into()
}

impl OpenAiService {
    /// 配置内唯一的服务标识。凭据绑定还须区分端点。
    pub fn id(&self) -> &str {
        &self.id
    }

    /// 规范化的 API 根地址，不带尾部斜杠。
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// 请求使用的模型名称。
    pub fn model(&self) -> &str {
        &self.model
    }

    /// 保留用户提示词的换行和缩进。
    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    /// 是否请求流式输出，默认关闭。
    pub fn stream(&self) -> bool {
        self.stream
    }
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Translation {
    pub(super) provider: Option<Provider>,
    pub(super) order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) allow_fallback: bool,
    pub(super) collins_loopback_port: Option<NonZeroU16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) openai: Vec<OpenAiService>,
    #[serde(skip)]
    pub(super) index: HashMap<String, usize>,
}

impl Translation {
    pub(super) fn validate(&mut self) -> Result<(), ConfigError> {
        if self.provider.is_some() && self.order.is_some() {
            return Err(ConfigError::TranslationConflict);
        }
        if self.allow_fallback && self.order.as_ref().is_none_or(Vec::is_empty) {
            return Err(ConfigError::FallbackOrder);
        }
        let mut targets = HashSet::new();
        for (index, service) in self.openai.iter_mut().enumerate() {
            let invalid = |message| ConfigError::OpenAi(index + 1, message);
            let id = &service.id;
            if id.is_empty()
                || !id.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')
                })
                || matches!(id.as_str(), "offline" | "google-web" | "google-cloud")
            {
                return Err(invalid(
                    "id 需使用小写字母、数字、短横线或下划线，且不能使用内置名称",
                ));
            }
            if self.index.insert(id.clone(), index).is_some() {
                return Err(invalid("id 重复"));
            }
            service.base_url = endpoint(&service.base_url).ok_or_else(|| {
                invalid(
                    "base_url 需要 HTTPS 地址或本机回环 HTTP 地址，不能带用户信息、查询参数或片段",
                )
            })?;
            if service.model.is_empty()
                || service
                    .model
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(invalid("model 不能为空或包含空白、控制字符"));
            }
            if service.system_prompt.trim().is_empty()
                || service
                    .system_prompt
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err(invalid("system_prompt 不能为空或包含非法控制字符"));
            }
            if !targets.insert((&service.base_url, &service.model)) {
                return Err(invalid("base_url 和 model 组合重复"));
            }
        }
        let mut seen = HashSet::new();
        for (index, id) in self.order.iter().flatten().enumerate() {
            if self.resolve(id).is_none() {
                return Err(ConfigError::UnknownService(index + 1));
            }
            if !seen.insert(id) {
                return Err(ConfigError::DuplicateService(index + 1));
            }
        }
        Ok(())
    }

    fn resolve(&self, id: &str) -> Option<TranslationService<'_>> {
        match id {
            "google-web" => Some(TranslationService::GoogleWeb),
            "google-cloud" => Some(TranslationService::GoogleCloud),
            _ => self
                .index
                .get(id)
                .and_then(|&i| self.openai.get(i))
                .map(TranslationService::OpenAi),
        }
    }

    pub(super) fn services(&self) -> impl Iterator<Item = TranslationService<'_>> {
        let legacy = match self.provider.unwrap_or_default() {
            Provider::Offline => None,
            Provider::GoogleWeb => Some(TranslationService::GoogleWeb),
            Provider::GoogleCloud => Some(TranslationService::GoogleCloud),
        };
        legacy.into_iter().chain(
            self.order
                .iter()
                .flatten()
                .filter_map(|id| self.resolve(id)),
        )
    }
}

// 与后续 HTTP 适配器共用 URL 语义，不通过 DNS 判断回环地址。
fn endpoint(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || authority.contains('@')
        || authority.ends_with(':')
        || raw.contains(['\\', '?', '#'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let local = match url.host()? {
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
        Host::Domain(name) => name == "localhost",
    };
    if url.port() == Some(0) || !(url.scheme() == "https" || (url.scheme() == "http" && local)) {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}
