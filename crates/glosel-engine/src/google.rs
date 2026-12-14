//! Google Translate 网页接口与个人密钥模式的 Google Cloud Translation Basic v2。
use glosel_core::{Failure, Translator};
use reqwest::{Client, StatusCode, header::HeaderValue, redirect::Policy};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::Mutex;

mod availability;
mod web;

const CLOUD_ENDPOINT: &str = "https://translation.googleapis.com/language/translate/v2";
const WEB_ENDPOINT: &str = "https://translate.google.com/translate_a/single";
const MAX_RESPONSE: usize = 1024 * 1024;

/// 固定英文样例的单次诊断。所有字符串字段来自本地分类，不含 URL 或服务端原始数据。
#[derive(Debug)]
pub struct WebCheck {
    /// 实际收到的 HTTP 响应码，不使用本地缓存或冷却状态推断。
    pub status: u16,
    /// 响应媒体类型的白名单分类。
    pub media: &'static str,
    /// 服务器是否返回了 Retry-After 字段。
    pub retry_header: bool,
    /// 服务器建议的等待时间。缺失或无法解析时为空，不代入本地默认值。
    pub retry_after: Option<Duration>,
    /// 固定样例结果分类，错误页只标记其明确给出的通用提示。
    pub category: &'static str,
    /// HTTP 状态及译文有效性检查结果。
    pub outcome: Result<(), Failure>,
}

// 密钥只能与 Cloud 同时构造。缺少或无效的密钥绝不改变目标服务。
#[derive(Clone)]
enum Access {
    Web,
    Cloud(HeaderValue),
}

/// 复用连接池。密钥不拼入 URL，不为引擎或服务响应派生 Debug。
#[derive(Clone)]
pub struct Google {
    client: Client,
    access: Access,
    state: Arc<Mutex<availability::State>>,
    #[cfg(any(test, feature = "loopback-tests"))]
    test_url: Option<String>,
}

impl Google {
    /// 创建免密钥的网页翻译适配器。仅在用户主动触发时提交文本。
    pub fn web() -> Result<Self, Failure> {
        Self::with_access(Access::Web)
    }

    /// 使用当前用户的个人密钥创建 Cloud v2 客户端。构造过程不发请求。
    pub fn new(key: &str) -> Result<Self, Failure> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Failure::Denied);
        }
        let mut key = HeaderValue::from_str(key).map_err(|_| Failure::Denied)?;
        key.set_sensitive(true);
        Self::with_access(Access::Cloud(key))
    }

    fn with_access(access: Access) -> Result<Self, Failure> {
        let client = Self::client(true)?;
        Ok(Self {
            client,
            access,
            state: Arc::default(),
            #[cfg(any(test, feature = "loopback-tests"))]
            test_url: None,
        })
    }

    /// 指示当前实例是否使用免密钥的网页接口。
    pub fn is_web(&self) -> bool {
        matches!(self.access, Access::Web)
    }

    /// 工作区联测专用。只接受本机端口，Cloud 固定用假凭据，禁止代理和重定向。
    #[cfg(any(test, feature = "loopback-tests"))]
    pub fn loopback(port: u16, web: bool) -> Result<Self, Failure> {
        let (mut engine, path) = if web {
            (Self::web()?, "/translate_a/single")
        } else {
            (Self::new("fixture")?, "/language/translate/v2")
        };
        engine.client = Self::client(false)?;
        engine.test_url = Some(format!("http://127.0.0.1:{port}{path}"));
        Ok(engine)
    }

    fn client(https_only: bool) -> Result<Client, Failure> {
        let builder = Client::builder();
        let builder = if https_only {
            builder
        } else {
            builder.no_proxy()
        };
        builder
            .https_only(https_only)
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            // 在会话的 10 秒截止前归类网络超时，保留调度和界面交付余量。
            .timeout(Duration::from_secs(9))
            .build()
            .map_err(|_| Failure::Unavailable)
    }

    /// 翻译一个非空选区，返回中文正文和自动检测的源语言代码。
    pub async fn translate_detected(&self, text: &str) -> Result<(String, String), Failure> {
        if text.trim().is_empty() {
            return Err(Failure::InvalidRequest);
        }
        // 网页模式按本地策略限制单次选区，禁止自动拆分。Cloud 另检查实际 JSON 大小。
        if text.len() > 100_000 || (self.is_web() && text.chars().count() > 5_000) {
            return Err(Failure::TooLong);
        }
        // 同一实例串行检查缓存和暂停状态。等待中的任务随选区取消而丢弃。
        let mut state = self.state.lock().await;
        let lookup = std::time::Instant::now();
        if let Some(hit) = state.lookup(text)? {
            tracing::debug!(target: "glosel_perf", stage = "cache_hit", elapsed_us = lookup.elapsed().as_micros());
            return Ok(hit);
        }
        let network = std::time::Instant::now();
        let request = match &self.access {
            Access::Web => self.web_request(text, "auto").await,
            Access::Cloud(key) => {
                let post = self
                    .client
                    .post(self.endpoint(CLOUD_ENDPOINT))
                    .header("x-goog-api-key", key.clone())
                    .json(&json!({"q": text, "target": "zh-CN", "format": "text"}));
                self.execute(post).await
            }
        };
        let response = request.map_err(|error| state.failed(error, None, None))?;
        let status = response.status();
        let wait = availability::server_wait(&response);
        let outcome = if self.is_web() {
            match web::check_status(status.as_u16()) {
                Ok(()) => read_body(response)
                    .await
                    .and_then(|bytes| web::parse(&bytes)),
                Err(error) => Err(error),
            }
        } else {
            // 只有成功和 403 的分类需要正文。错误页过大或断流不能掩盖限流状态。
            match status {
                StatusCode::OK => read_body(response)
                    .await
                    .and_then(|bytes| parse_cloud(status, &bytes)),
                StatusCode::FORBIDDEN => {
                    parse_cloud(status, &read_body(response).await.unwrap_or_default())
                }
                _ => parse_cloud(status, &[]),
            }
        };
        let result = outcome.map_err(|error| state.failed(error, Some(status.as_u16()), wait))?;
        tracing::debug!(target: "glosel_perf", stage = "network", elapsed_us = network.elapsed().as_micros());
        state.remember(text, &result);
        Ok(result)
    }

    async fn web_request(
        &self,
        text: &str,
        source: &'static str,
    ) -> Result<reqwest::Response, Failure> {
        let get = self
            .client
            .get(web::url(self.endpoint(WEB_ENDPOINT), text, source));
        self.execute(get).await
    }

    /// 使用与 Zotero 面板一致的固定英文样例与语言。仅在显式诊断时调用一次。
    pub async fn check_web_english(&self) -> Result<WebCheck, Failure> {
        if !self.is_web() {
            return Err(Failure::Unavailable);
        };
        let mut state = self.state.lock().await;
        state.check_cooldown()?;
        let response = self.web_request("Read at your own pace.", "en-US").await?;
        let status = response.status().as_u16();
        let retry_header = response
            .headers()
            .contains_key(reqwest::header::RETRY_AFTER);
        let retry_after = availability::server_wait(&response);
        let media = match response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
        {
            Some("text/html") => "html",
            Some("text/plain") => "plain",
            Some("application/json") => "json",
            None => "absent",
            _ => "other",
        };
        let mut outcome = web::check_status(status);
        if let Err(error) = outcome {
            // 诊断保留本次原始 HTTP 分类，后续调用仍受暂停策略保护。
            state.failed(error, Some(status), retry_after);
        }
        // 即使错误页为空、过长或中途断开，也保留已经收到的状态码。
        let category = if status == 200 {
            outcome = read_body(response)
                .await
                .and_then(|bytes| web::parse(&bytes))
                .and_then(|(translated, lang)| {
                    if matches!(lang.as_str(), "en" | "en-US")
                        && translated.chars().any(|c| ('一'..='鿿').contains(&c))
                    {
                        Ok(())
                    } else {
                        Err(Failure::InvalidResponse)
                    }
                });
            if outcome.is_ok() {
                "translated"
            } else {
                "invalid_result"
            }
        } else if status == 429 {
            match read_body(response).await {
                Ok(bytes) => web::rate_limit_hint(&bytes),
                Err(_) => "unreadable",
            }
        } else {
            "http_error"
        };
        Ok(WebCheck {
            status,
            media,
            retry_header,
            retry_after,
            category,
            outcome,
        })
    }

    fn endpoint(&self, endpoint: &'static str) -> &str {
        #[cfg(any(test, feature = "loopback-tests"))]
        if let Some(url) = self.test_url.as_deref() {
            return url;
        }
        endpoint
    }

    async fn execute(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, Failure> {
        let request = builder.build().map_err(|_| Failure::InvalidRequest)?;
        if request
            .body()
            .and_then(|b| b.as_bytes())
            .is_some_and(|b| b.len() > 100_000)
        {
            return Err(Failure::TooLong);
        }
        self.client.execute(request).await.map_err(transport)
    }
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if chunk.len() > MAX_RESPONSE - bytes.len() {
            return Err(Failure::InvalidResponse);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

impl Translator for Google {
    fn allows_fallback(&self, next: &Self) -> bool {
        // 即使组装时误把两个模式放进同一队列，也不能互相转交或重复请求同一实例。
        self.is_web() == next.is_web() && !Arc::ptr_eq(&self.state, &next.state)
    }

    async fn translate(
        &self,
        text: &str,
        mut emit: impl FnMut(&str) + Send,
    ) -> Result<Option<glosel_core::speech::Language>, Failure> {
        let (translated, source) = self.translate_detected(text).await?;
        emit(&translated);
        Ok(glosel_core::speech::Language::parse(&source))
    }
}

fn transport(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::Timeout
    } else {
        Failure::Network
    }
}

fn parse_cloud(status: StatusCode, bytes: &[u8]) -> Result<(String, String), Failure> {
    // 仅在内存里识别错误类别，不向界面或日志转发可能包含输入内容的服务端消息。
    match status.as_u16() {
        200 => {}
        429 => return Err(Failure::Quota),
        403 => {
            let body = String::from_utf8_lossy(bytes);
            let quota = [
                "Daily Limit Exceeded",
                "User Rate Limit Exceeded",
                "quotaExceeded",
                "rateLimitExceeded",
                "RESOURCE_EXHAUSTED",
            ]
            .iter()
            .any(|tag| body.contains(tag));
            return Err(if quota {
                Failure::Quota
            } else {
                Failure::Denied
            });
        }
        401 => return Err(Failure::Denied),
        400 => return Err(Failure::InvalidRequest),
        408 | 504 => return Err(Failure::Timeout),
        413 => return Err(Failure::TooLong),
        _ => return Err(Failure::Unavailable),
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| Failure::InvalidResponse)?;
    let items = root["data"]["translations"]
        .as_array()
        .ok_or(Failure::InvalidResponse)?;
    let [item] = items.as_slice() else {
        return Err(Failure::InvalidResponse);
    };
    let required = |name: &str| {
        item[name]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or(Failure::InvalidResponse)
    };
    Ok((
        required("translatedText")?,
        required("detectedSourceLanguage")?,
    ))
}

#[cfg(test)]
mod tests;
