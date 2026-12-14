//! 对齐 Zotero PDF Translate 的默认 Google 服务。查询串含原文，不输出 URL。
use glosel_core::Failure;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

// 与插件对同一段 UTF-8 文本计算的公开查询校验值一致，不依赖登录状态。
fn checksum(text: &str) -> String {
    const SEED: u32 = 406_644;
    let mut sum = SEED;
    for byte in text.bytes() {
        sum = sum.wrapping_add(u32::from(byte)).wrapping_mul(1025);
        sum ^= sum >> 6;
    }
    sum = sum.wrapping_mul(9);
    sum ^= sum >> 11;
    sum = (sum.wrapping_mul(32_769) ^ 3_293_161_072) % 1_000_000;
    format!("{sum}.{}", sum ^ SEED)
}

pub(super) fn url(endpoint: &str, text: &str, source: &'static str) -> String {
    let encoded = utf8_percent_encode(text, COMPONENT);
    let check = checksum(text);
    format!(
        "{endpoint}?client=gtx&sl={source}&tl=zh-CN&hl=en&dt=at&dt=bd&dt=ex&dt=ld&dt=md&dt=qca&dt=rw&dt=rm&dt=ss&dt=t&source=bh&ssel=0&tsel=0&kc=1&tk={check}&q={encoded}"
    )
}

type Translation = (String, String);

pub(super) fn parse(bytes: &[u8]) -> Result<Translation, Failure> {
    let root: Value = serde_json::from_slice(bytes).map_err(|_| Failure::InvalidResponse)?;
    let source = root[2]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Failure::InvalidResponse)?;
    let rows = root[0].as_array().ok_or(Failure::InvalidResponse)?;
    let mut result = String::new();
    for row in rows {
        // 部分行仅有音译或读音，不把原文、读音或词典附加字段拼入译文。
        if row.is_null() {
            continue;
        }
        let parts = row.as_array().ok_or(Failure::InvalidResponse)?;
        match parts.first() {
            Some(Value::String(part)) if !part.is_empty() => result.push_str(part),
            Some(Value::Null) if parts.get(1).is_some_and(Value::is_null) => {}
            _ => return Err(Failure::InvalidResponse),
        }
    }
    if result.trim().is_empty() {
        return Err(Failure::InvalidResponse);
    }
    Ok((result, source.to_owned()))
}

pub(super) fn check_status(status: u16) -> Result<(), Failure> {
    match status {
        200 => Ok(()),
        429 => Err(Failure::WebRateLimited),
        408 | 504 => Err(Failure::Timeout),
        413 | 414 => Err(Failure::TooLong),
        401 | 403 | 500..=599 => Err(Failure::WebUnavailable),
        400..=499 => Err(Failure::InvalidRequest),
        _ => Err(Failure::InvalidResponse),
    }
}

pub(super) fn rate_limit_hint(bytes: &[u8]) -> &'static str {
    // 只识别有限的公开提示语，不返回服务器给出的链接、地址或原文片段。
    let body = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    if body.contains("unusual traffic") || body.contains("异常流量") {
        "unusual_traffic"
    } else if body.contains("too many requests") || body.contains("rate limit") {
        "rate_limit"
    } else if body.trim().is_empty() {
        "empty"
    } else {
        "unspecified"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_query_and_reserved_characters() {
        assert_eq!(checksum("📖"), "907617.781589");
        assert_eq!(checksum("これはペンです。"), "995123.596807");
        assert!(
            url("https://example.invalid", "a&b=+#?%", "auto").ends_with("&q=a%26b%3D%2B%23%3F%25")
        );
    }
}
