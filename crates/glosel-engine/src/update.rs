//! 由用户发起的应用更新查询。与翻译客户端、凭据和词库安装相互独立。
use crate::http::{read_limited, transport};
use glosel_core::{
    Failure,
    release::{OFFICIAL, Release, ReleaseError, VERSION},
};
use reqwest::{Client, StatusCode, header::ACCEPT, redirect::Policy};
use std::{cmp::Ordering, time::Duration};
use thiserror::Error;

const MAX_BYTES: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// 只为更高的正式版本保留可打开的发布页。
#[derive(Debug, Eq, PartialEq)]
pub enum Update {
    /// 本机与正式版优先级相同。
    Current,
    /// 本机版本更高，不提示降级。
    Ahead,
    /// 已验证仓库、标签和版本优先级。
    Available(Release),
}

/// 检查失败只返回可展示的分类，不包含请求、响应正文或外部链接。
#[derive(Debug, Error, Eq, PartialEq)]
pub enum CheckError {
    /// 请求或读取响应超过截止时间。
    #[error("检查超时，请稍后重试。")]
    Timeout,
    /// 无法建立连接，或读取途中断开。
    #[error("无法连接 GitHub，请检查网络后重试。")]
    Network,
    /// 公开接口未找到对应的正式发布。
    #[error("GitHub 上未找到公开正式版。")]
    NotFound,
    /// 接口限流或拒绝匿名请求。
    #[error("GitHub 暂时拒绝请求，请稍后再试。")]
    Restricted,
    /// 非预期状态码（包括重定向）或客户端初始化失败。
    #[error("更新服务暂不可用，请稍后重试。")]
    Unavailable,
    /// 响应过大。
    #[error("发布信息过大，已停止检查。")]
    TooLarge,
    /// 发布对象不符合正式渠道约定。
    #[error(transparent)]
    Metadata(#[from] ReleaseError),
}

fn request_error(failure: Failure) -> CheckError {
    match failure {
        Failure::Timeout => CheckError::Timeout,
        Failure::InvalidResponse => CheckError::TooLarge,
        _ => CheckError::Network,
    }
}

/// 只请求一次固定的 GitHub Releases 最新正式版接口。丢弃 Future 即取消。
pub async fn check() -> Result<Update, CheckError> {
    fetch(
        Client::builder().https_only(true),
        OFFICIAL.latest_url(),
        TIMEOUT,
    )
    .await
}

/// 仅用于跨 crate 联测。固定 IPv4 回环地址，不接受外部地址、凭据或代理。
#[cfg(any(test, feature = "loopback-tests"))]
pub async fn check_loopback(port: u16, timeout: Duration) -> Result<Update, CheckError> {
    let endpoint = OFFICIAL.latest_url();
    let path = endpoint
        .strip_prefix("https://api.github.com/")
        .ok_or(CheckError::Unavailable)?;
    let url = format!("http://127.0.0.1:{port}/{path}");
    fetch(Client::builder().no_proxy(), url, timeout).await
}

async fn fetch(
    builder: reqwest::ClientBuilder,
    url: String,
    timeout: Duration,
) -> Result<Update, CheckError> {
    let request = builder
        .user_agent("Glosel")
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(timeout)
        .build()
        .map_err(|_| CheckError::Unavailable)?
        .get(url)
        .header(ACCEPT, "application/vnd.github+json");
    // 仅在显式验收时记录发起次数，不记录地址、请求头或响应内容。
    tracing::debug!(target: "glosel_perf", stage = "update_request");
    let response = request
        .send()
        .await
        .map_err(transport)
        .map_err(request_error)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => return Err(CheckError::NotFound),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            return Err(CheckError::Restricted);
        }
        _ => return Err(CheckError::Unavailable),
    }
    let bytes = read_limited(response, MAX_BYTES)
        .await
        .map_err(request_error)?;
    let release = OFFICIAL.parse(&bytes)?;
    Ok(match release.compare_to(VERSION)? {
        Ordering::Greater => Update::Available(release),
        Ordering::Equal => Update::Current,
        Ordering::Less => Update::Ahead,
    })
}

#[cfg(test)]
mod tests;
