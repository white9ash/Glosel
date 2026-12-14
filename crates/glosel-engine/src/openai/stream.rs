//! 按 SSE 事件边界解析，HTTP 分块可能截断任意 UTF-8 字符或换行符。
use super::{MAX_REPLY, choice, content};
use glosel_core::Failure;
use reqwest::Response;
use serde_json::Value;

const MAX_STREAM: usize = 8 * 1024 * 1024;

pub(super) async fn read(
    mut response: Response,
    mut emit: impl FnMut(&str),
) -> Result<(), Failure> {
    let mut decoder = Decoder::default();
    let mut remaining = MAX_STREAM;
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            Failure::Timeout
        } else {
            Failure::Interrupted
        }
    })? {
        remaining = remaining
            .checked_sub(chunk.len())
            .ok_or(Failure::InvalidResponse)?;
        if decoder.push(&chunk, &mut emit)? {
            return Ok(());
        }
    }
    // 即使最后一个分片声明 stop，未收到完整的 [DONE] 事件也属于断流。
    Err(Failure::Interrupted)
}

#[derive(Default)]
pub(super) struct Decoder {
    line: Vec<u8>,
    data: String,
    started: bool,
    skip_lf: bool,
    has_text: bool,
    finish: Finish,
}

// 兼容完全省略 finish_reason 的服务。若已声明生成中，则必须收到 stop。
#[derive(Default, PartialEq)]
enum Finish {
    #[default]
    Unspecified,
    Pending,
    Stopped,
}

impl Decoder {
    /// 只有完整、非空的流才能返回 true。
    pub(super) fn push(
        &mut self,
        bytes: &[u8],
        emit: &mut impl FnMut(&str),
    ) -> Result<bool, Failure> {
        for &byte in bytes {
            if std::mem::take(&mut self.skip_lf) && byte == b'\n' {
                continue;
            }
            if matches!(byte, b'\r' | b'\n') {
                self.skip_lf = byte == b'\r';
                if self.finish_line(emit)? {
                    return Ok(true);
                }
                self.line.clear();
            } else if self.line.len() < MAX_REPLY {
                self.line.push(byte);
            } else {
                return Err(Failure::InvalidResponse);
            }
        }
        Ok(false)
    }

    fn finish_line(&mut self, emit: &mut impl FnMut(&str)) -> Result<bool, Failure> {
        let mut line = std::str::from_utf8(&self.line).map_err(|_| Failure::InvalidResponse)?;
        if !self.started {
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
            self.started = true;
        }
        if line.is_empty() {
            if self.data.is_empty() {
                return Ok(false);
            }
            self.data.pop(); // 去掉最后一个 data 字段附加的换行。
            let done = self.dispatch(emit)?;
            self.data.clear();
            return Ok(done);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => {
                if self.data.len() + value.len() + 1 > MAX_REPLY {
                    return Err(Failure::InvalidResponse);
                }
                self.data.push_str(value);
                self.data.push('\n');
            }
            "event" if value == "error" => return Err(Failure::InvalidResponse),
            _ => {} // 注释保活、id、retry 等不进入译文。
        }
        Ok(false)
    }

    fn dispatch(&mut self, emit: &mut impl FnMut(&str)) -> Result<bool, Failure> {
        if self.data.trim() == "[DONE]" {
            if self.finish == Finish::Pending {
                return Err(Failure::Interrupted);
            }
            return self
                .has_text
                .then_some(true)
                .ok_or(Failure::InvalidResponse);
        }
        let reply: Value =
            serde_json::from_str(&self.data).map_err(|_| Failure::InvalidResponse)?;
        let Some(choice) = choice(&reply)? else {
            return Ok(false);
        };
        if self.finish == Finish::Stopped {
            return Err(Failure::InvalidResponse);
        }
        if let Some(reason) = choice.get("finish_reason") {
            self.finish = if reason.is_null() {
                Finish::Pending
            } else {
                Finish::Stopped
            };
        }
        let text = content(&choice["delta"])?;
        if !text.is_empty() {
            // 单独的空格或换行也必须保留，整段是否为空在结束时判断。
            self.has_text |= !text.trim().is_empty();
            emit(text);
        }
        Ok(false)
    }
}
