//! 本机模拟英汉词典。请求与响应是联测约定，真实 Collins 协议待授权后核实。
use glosel_core::{
    Failure,
    dictionary::{DictionaryEntry, DictionarySource, Phonetics, Sense},
    text::{PreparedText, TextClass},
};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::Value;
use std::{num::NonZeroU16, time::Duration};

/// 独立于翻译客户端，不持有 API 密钥，不缓存词条。
#[derive(Clone)]
pub struct CollinsLoopback {
    client: Client,
    port: NonZeroU16,
}

impl CollinsLoopback {
    /// 固定使用本机 IPv4 地址，禁用代理与重定向。
    pub fn new(port: NonZeroU16) -> Result<Self, Failure> {
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(|_| Failure::Unavailable)?;
        Ok(Self { client, port })
    }

    /// 只在显式确认且允许外发的本地未命中路径调用。失败或无有效义项时转普通翻译。
    pub async fn lookup(&self, original: String) -> Option<Box<DictionaryEntry>> {
        let text = PreparedText::new(&original)?;
        let key = match text.classify() {
            TextClass::Translation => return None,
            TextClass::Word(key) | TextClass::Phrase(key) => key,
        };
        if key.len() > 512 {
            return None;
        }
        let mut response = self
            .client
            .post(format!("http://127.0.0.1:{}/dictionary", self.port))
            .json(&serde_json::json!({"query":key}))
            .send()
            .await
            .ok()?;
        if response.status() != StatusCode::OK {
            return None;
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if data.len() + chunk.len() > 64 * 1024 {
                return None;
            }
            data.extend_from_slice(&chunk);
        }
        let json: Value = serde_json::from_slice(&data).ok()?;
        let headword = json["headword"].as_str()?.trim();
        if !headword.eq_ignore_ascii_case(&key) {
            return None;
        }
        let senses: Vec<_> = json["senses"]
            .as_array()?
            .iter()
            .filter_map(|sense| {
                let meaning = sense["meaning"].as_str()?.trim();
                if meaning.is_empty() {
                    return None;
                }
                Some(Sense {
                    part_of_speech: field(sense, "pos"),
                    meaning: meaning.to_owned(),
                })
            })
            .collect();
        if senses.is_empty() {
            return None;
        }
        Some(Box::new(DictionaryEntry {
            original,
            headword: headword.to_owned(),
            lemmatized: false,
            source: DictionarySource::CollinsLoopback,
            phonetics: Phonetics {
                british: field(&json, "uk"),
                american: field(&json, "us"),
                general: None,
            },
            part_of_speech: None,
            senses,
        }))
    }
}

fn field(json: &Value, name: &str) -> Option<String> {
    json[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
