//! 普通翻译适配器与离线模拟服务。
mod cache;
mod collins;
mod dictionary;
pub use collins::CollinsLoopback;
mod google;
mod http;
pub mod ipa;
mod openai;
pub use openai::{OpenAi, check_openai_connection};
pub mod package;
pub mod pronunciation;
pub mod update;
pub use dictionary::{
    Dictionary,
    import::{BuildError, build_ecdict},
};
use glosel_core::{Failure, Translator};
pub use google::{Google, WebCheck};
use std::time::Duration;

/// 可编排延迟、分段和中断的模拟服务。
pub struct Mock {
    /// 每个片段前的等待时间。
    pub delay: Duration,
    /// 依次发送的片段。
    pub chunks: Vec<String>,
    /// 发送结束后模拟断流。
    pub interrupt: bool,
}

impl Mock {
    /// 构造一个会原样返回选区的本地回显服务。
    pub fn echo() -> Self {
        Self {
            delay: Duration::from_millis(120),
            chunks: vec![],
            interrupt: false,
        }
    }
}

impl Translator for Mock {
    async fn translate(
        &self,
        text: &str,
        mut emit: impl FnMut(&str) + Send,
    ) -> Result<Option<glosel_core::speech::Language>, Failure> {
        if self.chunks.is_empty() {
            tokio::time::sleep(self.delay).await;
            emit(text);
        }
        for chunk in &self.chunks {
            tokio::time::sleep(self.delay).await;
            emit(chunk);
        }
        if self.interrupt {
            Err(Failure::Interrupted)
        } else {
            Ok(None)
        }
    }
}
