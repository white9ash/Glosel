//! OpenAI 兼容服务的主动检查。固定输入，不接收用户选区或自定义提示词。
use crate::http::{read_limited, transport};
use glosel_core::{Failure, config::OpenAiService};
use reqwest::{
    Client,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::time::Duration;

const SAMPLE: &str = "Read at your own pace.";
const PROMPT: &str = "请将用户提供的原文翻译为简体中文，只输出译文。";

#[cfg(test)]
mod tests;

/// 只向指定服务提交一次非流式公开样例。调用方须为同一服务读取专属凭据。
pub async fn check_openai_connection(service: &OpenAiService, key: &str) -> Result<(), Failure> {
    check(service, key, Duration::from_secs(9)).await
}

async fn check(service: &OpenAiService, key: &str, limit: Duration) -> Result<(), Failure> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Failure::Denied);
    }
    let mut auth = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| Failure::Denied)?;
    auth.set_sensitive(true);
    // 使用独立客户端。禁用环境代理、重定向和自动重试，避免跨目标转发或重复计费。
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(limit)
        .build()
        .map_err(|_| Failure::Unavailable)?;
    let response = client
        .post(format!("{}/chat/completions", service.base_url()))
        .header(AUTHORIZATION, auth)
        .json(&json!({
            "model":service.model(),
            "stream":false,
            "messages":[{"role":"system","content":PROMPT},{"role":"user","content":SAMPLE}]
        }))
        .send()
        .await
        .map_err(transport)?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(Failure::Denied),
        408 | 504 => return Err(Failure::Timeout),
        429 => return Err(Failure::Quota),
        400..=499 => return Err(Failure::InvalidRequest),
        _ => return Err(Failure::Unavailable),
    }
    let body = read_limited(response, 64 * 1024).await?;
    let reply: Value = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
    let content = reply["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    if !reply["error"].is_null() || content.trim().is_empty() {
        return Err(Failure::InvalidResponse);
    }
    Ok(())
}
