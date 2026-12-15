//! Free Dictionary API 的英美发音索引。仅跟随已核对的 Commons 文件编号和固定媒体域名。
use crate::http::{read_limited, transport};
use glosel_core::{
    Failure,
    speech::{Access, Action, Request},
};
use reqwest::{Client, redirect::Policy};
use serde_json::Value;
use std::time::Duration;

const PAGE: &str = "https://commons.wikimedia.org/w/index.php?curid=";
const MEDIA: &str = "https://upload.wikimedia.org/wikipedia/commons/transcoded/";
const LIMIT: usize = 512 * 1024;

/// 一次播放所需的授权信息，来源和许可仅在用户点击时打开。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    /// 录音作者。
    pub author: String,
    /// Commons 文件页。
    pub source: String,
    /// 许可名称。
    pub license: String,
    /// Creative Commons 许可页。
    pub terms: String,
}

/// 不持久化，不向日志输出二进制内容。
pub struct Recording {
    /// 原始 MP3 转码流。
    pub mp3: Vec<u8>,
    /// 播放时须展示的署名。
    pub credit: Credit,
}

fn lookup(request: &Request) -> Option<(String, &'static str)> {
    let accent = match request.action {
        Action::British => "uk",
        Action::American => "us",
        Action::Read => return None,
    };
    let word = request.original.trim();
    (request.access == Access::AllowConfigured
        && request.language.tag() == "en"
        && (1..=64).contains(&word.len())
        && word.bytes().all(|c| c.is_ascii_alphabetic()))
    .then(|| (word.to_ascii_lowercase(), accent))
}

/// 仅用户显式启用、权限允许且原文为单一英文词时才能请求。
pub fn eligible(request: &Request, enabled: bool) -> bool {
    enabled && lookup(request).is_some()
}

fn source_id(entries: &Value, word: &str, accent: &str) -> Option<u64> {
    let expected =
        format!("https://api.dictionaryapi.dev/media/pronunciations/en/{word}-{accent}.mp3");
    entries
        .as_array()?
        .iter()
        .filter(|e| {
            e["word"]
                .as_str()
                .is_some_and(|w| w.eq_ignore_ascii_case(word))
        })
        .filter_map(|e| e["phonetics"].as_array())
        .flatten()
        .find_map(|p| {
            if p["audio"].as_str()? != expected {
                return None;
            }
            p["sourceUrl"]
                .as_str()?
                .strip_prefix(PAGE)?
                .parse::<u64>()
                .ok()
                .filter(|n| *n != 0)
        })
}

fn author(html: &str) -> Option<String> {
    let mut text = String::new();
    let mut tag = false;
    for ch in html.chars() {
        match ch {
            '<' => tag = true,
            '>' => tag = false,
            _ if tag => (),
            _ if ch.is_control() || (!ch.is_ascii() && !ch.is_alphanumeric()) => return None,
            _ => text.push(ch),
        }
    }
    let name = text.trim();
    (!tag && (1..=100).contains(&name.len())).then(|| name.to_owned())
}

fn details(data: &Value, id: u64, word: &str, accent: &str) -> Option<(String, Credit)> {
    let page = &data["query"]["pages"][id.to_string()];
    let file = page["title"].as_str()?.strip_prefix("File:")?;
    let stem = format!("En-{accent}-{word}");
    if !["ogg", "oga"]
        .iter()
        .any(|ext| file.eq_ignore_ascii_case(&format!("{stem}.{ext}")))
    {
        return None;
    }
    let info = &page["videoinfo"][0];
    let metadata = &info["extmetadata"];
    let (license, path) = match metadata["LicenseShortName"]["value"]
        .as_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "cc by 3.0 us" => ("CC BY 3.0 US", "by/3.0/us"),
        "cc by 3.0" => ("CC BY 3.0", "by/3.0"),
        "cc by-sa 3.0" => ("CC BY-SA 3.0", "by-sa/3.0"),
        "cc by 4.0" => ("CC BY 4.0", "by/4.0"),
        "cc by-sa 4.0" => ("CC BY-SA 4.0", "by-sa/4.0"),
        _ => return None,
    };
    let url = info["derivatives"].as_array()?.iter().find_map(|d| {
        if d["type"].as_str()? != "audio/mpeg" {
            return None;
        }
        let url = d["src"].as_str()?;
        let hash = url
            .strip_prefix(MEDIA)?
            .strip_suffix(&format!("/{file}/{file}.mp3"))?;
        let (a, b) = hash.split_once('/')?;
        (a.len() == 1
            && b.len() == 2
            && b.starts_with(a)
            && b.bytes().all(|v| v.is_ascii_hexdigit()))
        .then_some(url)
    })?;
    Some((
        url.to_owned(),
        Credit {
            author: author(metadata["Artist"]["value"].as_str()?)?,
            source: format!("{PAGE}{id}"),
            license: license.to_owned(),
            terms: format!("https://creativecommons.org/licenses/{path}/"),
        },
    ))
}

async fn get(client: &Client, url: &str, audio: bool) -> Result<Vec<u8>, Failure> {
    let response = client.get(url).send().await.map_err(transport)?;
    if response.status() != reqwest::StatusCode::OK
        || response
            .content_length()
            .is_some_and(|len| len > LIMIT as u64)
    {
        return Err(Failure::InvalidResponse);
    }
    if audio
        && !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("audio/mpeg"))
    {
        return Err(Failure::InvalidResponse);
    }
    let bytes = read_limited(response, LIMIT).await?;
    if audio
        && (bytes.len() < 128
            || !(bytes.starts_with(b"ID3") || bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0))
    {
        return Err(Failure::InvalidResponse);
    }
    Ok(bytes)
}

async fn json(client: &Client, url: &str) -> Result<Value, Failure> {
    serde_json::from_slice(&get(client, url, false).await?).map_err(|_| Failure::InvalidResponse)
}

/// 仅在点击后下载指定口音。总超时包含索引、署名核对和音频，不缓存、不跟随重定向。
pub async fn recording(request: &Request, enabled: bool) -> Result<Recording, Failure> {
    if !enabled {
        return Err(Failure::Denied);
    }
    let (word, accent) = lookup(request).ok_or(Failure::Denied)?;
    tokio::time::timeout(Duration::from_secs(9), fetch(&word, accent))
        .await
        .map_err(|_| Failure::Timeout)?
}

async fn fetch(word: &str, accent: &str) -> Result<Recording, Failure> {
    let client = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .user_agent("Glosel/0.1 (Windows desktop dictionary; user-requested pronunciation)")
        .build()
        .map_err(|_| Failure::Unavailable)?;
    let entries = json(
        &client,
        &format!("https://api.dictionaryapi.dev/api/v2/entries/en/{word}"),
    )
    .await?;
    let id = source_id(&entries, word, accent).ok_or(Failure::Unavailable)?;
    let data = json(&client,&format!("https://commons.wikimedia.org/w/api.php?action=query&format=json&pageids={id}&prop=videoinfo&viprop=url%7Cderivatives%7Cextmetadata")).await?;
    let (url, credit) = details(&data, id, word, accent).ok_or(Failure::Unavailable)?;
    let mp3 = get(&client, &url, true).await?;
    Ok(Recording { mp3, credit })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::{Session, speech::Language};
    use serde_json::json;

    #[tokio::test]
    async fn b07_invalid_audio_and_timeout_fail_closed() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/sample", listener.local_addr().unwrap());
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(1))
            .build()
            .unwrap();
        for (mime, len, body) in [
            ("audio/mpeg", 0, ""),
            ("text/html", 128, "ID3"),
            ("audio/mpeg", 128, "bad"),
            ("audio/mpeg", LIMIT + 1, "ID3"),
        ] {
            let respond = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0; 2048];
                assert!(stream.read(&mut buf).await.unwrap() > 0);
                let payload = if len == 0 {
                    String::new()
                } else {
                    format!("{body:0<128}")
                };
                let _=stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{payload}").as_bytes()).await;
            };
            let (result, ()) = tokio::join!(get(&client, &url, true), respond);
            assert!(matches!(result, Err(Failure::InvalidResponse)));
        }
        assert!(matches!(
            get(&client, &url, true).await,
            Err(Failure::Timeout)
        ));
    }
    fn sample(action: Action) -> Request {
        Request {
            id: Session::default().begin(),
            original: "apple".into(),
            language: Language::parse("en").unwrap(),
            action,
            access: Access::AllowConfigured,
        }
    }

    #[tokio::test]
    async fn b07_denies_before_lookup_and_pins_accent_and_media() {
        let mut r = sample(Action::British);
        assert!(matches!(recording(&r, false).await, Err(Failure::Denied)));
        r.access = Access::LocalOnly;
        assert!(matches!(recording(&r, true).await, Err(Failure::Denied)));
        for word in ["a test", "a/b", "foo?bar", "123", "苹果"] {
            let mut r = sample(Action::American);
            r.original = word.into();
            assert!(!eligible(&r, true));
        }
        assert!(!eligible(&sample(Action::Read), true));
        let j = json!([{"word":"apple","phonetics":[{"audio":"https://api.dictionaryapi.dev/media/pronunciations/en/apple-uk.mp3","sourceUrl":format!("{PAGE}12")}]}]);
        assert_eq!(source_id(&j, "apple", "uk"), Some(12));
        assert_eq!(source_id(&j, "apple", "us"), None);
        let mut data = json!({"query":{"pages":{"12":{"title":"File:En-uk-apple.ogg","videoinfo":[{"derivatives":[{"type":"audio/mpeg","src":format!("{MEDIA}c/c8/En-uk-apple.ogg/En-uk-apple.ogg.mp3")}],"extmetadata":{"Artist":{"value":"<a>Speaker</a>"},"LicenseShortName":{"value":"CC BY 3.0 us"}}}]}}}});
        assert_eq!(
            details(&data, 12, "apple", "uk").unwrap().1.author,
            "Speaker"
        );
        assert!(details(&data, 12, "apple", "us").is_none());
        data["query"]["pages"]["12"]["videoinfo"][0]["derivatives"][0]["src"] =
            json!("https://example.com/a.mp3");
        assert!(details(&data, 12, "apple", "uk").is_none());
    }

    #[tokio::test]
    #[ignore = "仅显式联网验证公开样词 apple 的两份 Commons 录音，不保存或播放"]
    async fn b07_live_apple_recordings() {
        let gb = recording(&sample(Action::British), true).await.unwrap();
        let us = recording(&sample(Action::American), true).await.unwrap();
        assert!(gb.mp3 != us.mp3 && gb.credit.source != us.credit.source);
        for r in [gb, us] {
            println!("bytes={} {:?}", r.mp3.len(), r.credit);
        }
    }
}
