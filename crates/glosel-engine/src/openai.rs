//! OpenAI 兼容的 Chat Completions 翻译与固定样例检查。
mod stream;
use crate::{
    cache::Cache,
    http::{read_limited, transport},
};
use glosel_core::{Failure, Translator, config::OpenAiService, speech::Language};
use reqwest::{
    Client, Response,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::Mutex;

const SAMPLE: &str = "Read at your own pace.";
const PROMPT: &str = "请将用户提供的原文翻译为简体中文，只输出译文。";

const REQUEST_LIMIT: Duration = Duration::from_secs(9);
const MAX_REPLY: usize = 1024 * 1024;
const MAX_ENTRY: usize = 32 * 1024;

#[cfg(test)]
mod tests;

/// 只向指定服务提交一次非流式公开样例。调用方须为同一服务读取专属凭据。
pub async fn check_openai_connection(service: &OpenAiService, key: &str) -> Result<(), Failure> {
    check(service, key, REQUEST_LIMIT).await
}

async fn check(service: &OpenAiService, key: &str, limit: Duration) -> Result<(), Failure> {
    // 主动测试即使遇到流式配置也只使用固定的公开指令和样例。
    let probe = OpenAi::build(service, key, PROMPT, false, limit)?;
    complete(probe.request(SAMPLE).await?, 64 * 1024).await?;
    Ok(())
}

/// 绑定单个兼容服务的翻译器。仅在成功返回后才能使用完整译文。
#[derive(Clone)]
pub struct OpenAi {
    id: String,
    client: Client,
    url: String,
    auth: HeaderValue,
    model: String,
    prompt: String,
    stream: bool,
    // 实例配置不可变。端点、凭据、模型、提示词（含目标语）或模式变化时重新装配。
    cache: Arc<Mutex<Cache<String>>>,
}

impl OpenAi {
    /// 从已校验的配置和该服务、端点专属的凭据构造。此时不发起请求。
    pub fn new(service: &OpenAiService, key: &str) -> Result<Self, Failure> {
        Self::build(
            service,
            key,
            service.system_prompt(),
            service.stream(),
            REQUEST_LIMIT,
        )
    }

    fn build(
        service: &OpenAiService,
        key: &str,
        prompt: &str,
        stream: bool,
        limit: Duration,
    ) -> Result<Self, Failure> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Failure::Denied);
        }
        let mut auth =
            HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| Failure::Denied)?;
        auth.set_sensitive(true);
        // 禁用环境代理、重定向和自动重试，避免跨目标转发或重复计费。
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .timeout(limit)
            .build()
            .map_err(|_| Failure::Unavailable)?;
        Ok(Self {
            id: service.id().to_owned(),
            client,
            url: format!("{}/chat/completions", service.base_url()),
            auth,
            model: service.model().to_owned(),
            prompt: prompt.to_owned(),
            stream,
            cache: Arc::default(),
        })
    }

    async fn request(&self, text: &str) -> Result<Response, Failure> {
        let response = self
            .client
            .post(&self.url)
            .header(AUTHORIZATION, self.auth.clone())
            .json(&json!({
                "model":self.model,
                "stream":self.stream,
                "messages":[{"role":"system","content":self.prompt},{"role":"user","content":text}]
            }))
            .send()
            .await
            .map_err(transport)?;
        match response.status().as_u16() {
            200 => Ok(response),
            401 | 403 => Err(Failure::Denied),
            408 | 504 => Err(Failure::Timeout),
            413 => Err(Failure::TooLong),
            429 => Err(Failure::Quota),
            400..=499 => Err(Failure::InvalidRequest),
            500..=599 => Err(Failure::Unavailable),
            _ => Err(Failure::InvalidResponse),
        }
    }
}

impl Translator for OpenAi {
    fn same_service(&self, other: &Self) -> bool {
        self.id == other.id || (self.url == other.url && self.model == other.model)
    }

    async fn translate(
        &self,
        text: &str,
        mut emit: impl FnMut(&str) + Send,
    ) -> Result<Option<Language>, Failure> {
        if text.trim().is_empty() {
            return Err(Failure::InvalidRequest);
        }
        // 同一实例串行查询，后到的同文请求可直接复用完整结果。取消会释放锁与暂存片段。
        let mut cache = self.cache.lock().await;
        if let Some(hit) = cache.get(text) {
            emit(hit);
            return Ok(None);
        }
        let response = self.request(text).await?;
        let budget = MAX_ENTRY.saturating_sub(text.len());
        let result = if self.stream {
            // 有些兼容服务在 HTTP 200 下直接返回 JSON 拒绝或限额错误。
            // 不能把这种完整的错误响应当作 SSE 断流转交给下一服务。
            if response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|header| header.to_str().ok())
                .and_then(|kind| kind.split(';').next())
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
            {
                complete(response, MAX_REPLY).await?;
                return Err(Failure::InvalidResponse);
            }
            let mut pending = Some(String::new());
            stream::read(response, |part| {
                if let Some(output) = &mut pending {
                    if output.len() + part.len() <= budget {
                        output.push_str(part);
                    } else {
                        // 超限仍可完整显示，禁止缓存截断后的前缀。
                        pending = None;
                    }
                }
                emit(part);
            })
            .await?;
            pending
        } else {
            let output = complete(response, MAX_REPLY).await?;
            emit(&output);
            (output.len() <= budget).then_some(output)
        };
        if let Some(output) = result {
            cache.insert(text, output);
        }
        Ok(None)
    }
}

async fn complete(response: Response, limit: usize) -> Result<String, Failure> {
    let body = read_limited(response, limit).await?;
    let reply: Value = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
    let choice = choice(&reply)?.ok_or(Failure::InvalidResponse)?;
    let text = content(&choice["message"])?;
    if text.trim().is_empty() || choice.get("finish_reason").is_some_and(Value::is_null) {
        return Err(Failure::InvalidResponse);
    }
    Ok(text.to_owned())
}

// 只接受单个文本候选。末尾的用量事件可不携带候选。
fn choice(reply: &Value) -> Result<Option<&Value>, Failure> {
    let error = &reply["error"];
    if !error.is_null() {
        return Err(
            match error["code"].as_str().or_else(|| error["type"].as_str()) {
                Some("invalid_api_key" | "permission_denied") => Failure::Denied,
                Some("insufficient_quota" | "rate_limit_exceeded") => Failure::Quota,
                Some("invalid_request_error" | "context_length_exceeded") => {
                    Failure::InvalidRequest
                }
                _ => Failure::InvalidResponse,
            },
        );
    }
    let choices = reply["choices"]
        .as_array()
        .ok_or(Failure::InvalidResponse)?;
    let choice = match choices.as_slice() {
        [] if reply["usage"].is_object() => return Ok(None),
        [one] if one.get("index").is_none_or(|i| i.as_u64() == Some(0)) => one,
        _ => return Err(Failure::InvalidResponse),
    };
    match &choice["finish_reason"] {
        Value::Null => {}
        Value::String(reason) if reason == "stop" => {}
        Value::String(reason) if reason == "length" => return Err(Failure::Interrupted),
        Value::String(reason) if reason == "content_filter" => return Err(Failure::InvalidRequest),
        _ => return Err(Failure::InvalidResponse),
    }
    Ok(Some(choice))
}

fn content(message: &Value) -> Result<&str, Failure> {
    if !message.is_object()
        || !message["tool_calls"].is_null()
        || !message["function_call"].is_null()
        || message.get("role").is_some_and(|role| role != "assistant")
    {
        return Err(Failure::InvalidResponse);
    }
    if !message["refusal"].is_null() {
        return Err(Failure::InvalidRequest);
    }
    match &message["content"] {
        Value::Null => Ok(""),
        Value::String(text) => Ok(text),
        _ => Err(Failure::InvalidResponse),
    }
}
