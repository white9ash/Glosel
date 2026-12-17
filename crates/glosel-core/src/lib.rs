//! 取词和翻译共用一次请求的生命周期。由界面线程持有会话。
pub mod config;
pub mod dictionary;
pub mod filter;
pub mod interaction;
pub mod release;
pub mod speech;
pub mod text;
pub mod vocabulary;
use std::{future::Future, time::Duration};
use thiserror::Error;
use tokio::sync::mpsc::UnboundedSender;
use tokio::{runtime::Handle, task::JoinHandle, time::timeout};

/// 触发暂停的原因。仅含本地分类，冷却期内也能说明上次失败原因。
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum PauseReason {
    /// 网页请求收到 HTTP 429。
    #[error("网页翻译已限流（429）")]
    WebLimit,
    /// 网页拒绝访问。
    #[error("网页翻译拒绝访问")]
    WebDenied,
    /// BYOK 服务限流或配额用尽。
    #[error("请检查翻译配额和请求频率")]
    Quota,
    /// BYOK 服务拒绝访问。
    #[error("请检查密钥、API 权限和结算")]
    Denied,
    /// 服务端明确要求稍后再试。
    #[error("翻译服务暂不可用")]
    Busy,
    /// 同一服务连续出现传输或响应异常。
    #[error("翻译连续失败，请检查网络")]
    Repeated,
}

/// 不含原文、服务响应或凭据的失败原因。
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum Failure {
    /// 服务不可用或流提前中断。
    #[error("服务中断")]
    Interrupted,
    /// 一次尝试超过时限。
    #[error("请求超时")]
    Timeout,
    /// 受限复制后无法确认原内容已恢复，禁止提交选区。
    #[error("未能确认剪贴板恢复，请先检查剪贴板再粘贴。")]
    ClipboardRestore,
    /// 本地未命中，当前复制来源没有外发许可。
    #[error("本地词典未命中。此选区由受限复制取得，仅可在本地查询，未发送。")]
    CopyLocalOnly,
    /// 无可用引擎。
    #[error("没有可用服务")]
    Unavailable,
    /// 用户指定了只查本地的模式，当前选区没有对应词条。
    #[error("本地词典仅查英文单词和短语，未找到词条。未发送选区。")]
    DictionaryMiss,
    /// 当前只能在本机查询，尚未找到已安装的词库。
    #[error(
        "尚未安装离线词库。请在「设置 → 离线词库」选择 ecdict.csv 或词库包，安装后重新查词。未发送选区。"
    )]
    DictionaryMissing,
    /// 无法打开或查询词库。
    #[error("无法查询本地词典，请检查 ecdict-p03.sqlite。未发送选区。")]
    DictionaryUnavailable,
    /// 连接或传输失败。
    #[error("无法连接翻译服务，请检查网络")]
    Network,
    /// 服务端拒绝身份或项目权限。
    #[error("翻译服务拒绝访问，请检查密钥、API 权限和结算")]
    Denied,
    /// 服务端限制用量或速率。
    #[error("翻译配额或请求频率已达上限")]
    Quota,
    /// 无凭据的网页接口暂时拒绝请求，不引导用户为此接口配置密钥。
    #[error("网页翻译暂不可用，请稍后再试或手动选择已配置的翻译服务")]
    WebUnavailable,
    /// 网页接口限流，不能自动切换至可能产生费用的服务。
    #[error("网页翻译已限流（429），请稍后再试")]
    WebRateLimited,
    /// 当前操作时的剩余暂停秒数，向上取整。到期不会自动重发。
    #[error("{reason}。本次查询时还需等待 {seconds} 秒")]
    Paused {
        /// 暂停的触发条件。
        reason: PauseReason,
        /// 本地等待时间，不代表服务端保证恢复。
        seconds: u64,
    },
    /// 单次请求超出引擎限制。
    #[error("选区过长，请缩短后重试")]
    TooLong,
    /// 请求参数未被接受。
    #[error("翻译请求无效，请检查所选内容")]
    InvalidRequest,
    /// 结构错误、数据不完整或空白译文。
    #[error("翻译服务返回了无效结果")]
    InvalidResponse,
}

/// 引擎逐段输出，只有成功返回才表示流完整结束。
pub trait Translator: Send + Sync + 'static {
    /// 判定同一服务的重复候选。没有持久身份的模拟引擎按各自位置区分。
    fn same_service(&self, _other: &Self) -> bool {
        false
    }

    /// 调用方只传入已获授权的候选项。已尝试的引擎均可否决跨服务转交。
    fn allows_fallback(&self, _next: &Self) -> bool {
        true
    }

    /// 输入已去除首尾空白。成功后可返回识别到的原文语言。取消时丢弃整个 Future。
    fn translate(
        &self,
        text: &str,
        emit: impl FnMut(&str) + Send,
    ) -> impl Future<Output = Result<Option<speech::Language>, Failure>> + Send;
}

/// 每次取词（含模拟样例）获得独立编号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(u64);

/// 同一请求内按引擎尝试顺序产生增量事件。
#[derive(Debug, PartialEq, Eq)]
pub enum Update {
    /// 开始查询或切换服务，丢弃上一轮的所有片段。
    Reset,
    /// 追加一段译文。
    Chunk(String),
    /// 成功的翻译尝试识别出的原文语言，不据此自动朗读。
    Language(speech::Language),
    /// 单词或短语命中词典，替换正文并标明来源。
    Dictionary(Box<dictionary::DictionaryEntry>),
    /// 取词结束，没有有效选区。
    EmptySelection,
    /// 取词或样例校验失败。仅传入不含选区的本地提示。
    SelectionFailed(String),
    /// 当前编辑器未提供选区，可由用户主动新开窗口。只携带本地提示。
    OfferEditorWindow(String),
    /// Edge PDF 零范围时仅显示单次授权入口，等待用户操作，不含选区。
    OfferPdfCopy,
    /// 词条或译文完整交付，或发生查询错误。
    End(Result<(), Failure>),
}

impl Update {
    fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::EmptySelection
                | Self::SelectionFailed(_)
                | Self::OfferEditorWindow(_)
                | Self::OfferPdfCopy
                | Self::End(_)
        )
    }
}

/// 当前请求中尝试的候选位置。与请求编号一起区分不同来源的片段。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AttemptId(usize);

impl AttemptId {
    /// 在提交的候选列表中的下标，从零开始。列表不包含缺少凭据的服务。
    pub fn index(self) -> usize {
        self.0
    }
}

/// 跨线程事件。消费前必须向当前会话核对请求和尝试编号。
pub struct Event(pub RequestId, pub Update, Option<AttemptId>);

impl Event {
    /// 取词、词典及直接交付的本地结果不属于翻译尝试。
    pub fn local(id: RequestId, update: Update) -> Self {
        Self(id, update, None)
    }

    /// 翻译事件所属的候选。只在会话接受事件后使用。
    pub fn attempt(&self) -> Option<AttemptId> {
        self.2
    }
}

// 本地事件排队后到界面消费前也要占用编号，防止同一选区再走在线路径。
enum Submission {
    Pending,
    Local,
    Running(JoinHandle<()>),
}

/// 只有当前请求可以启动服务或更新界面。
#[derive(Default)]
pub struct Session {
    serial: u64,
    active: Option<(RequestId, Submission)>,
    attempt: Option<AttemptId>,
}

impl Session {
    /// 在提交后台取词前使上一轮失效。
    pub fn begin(&mut self) -> RequestId {
        self.close();
        self.serial += 1;
        let id = RequestId(self.serial);
        self.active = Some((id, Submission::Pending));
        id
    }

    /// 判断取词回调或翻译事件是否仍属于当前选区。
    pub fn accepts(&self, id: RequestId) -> bool {
        self.active
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
    }

    fn pending(&self, id: RequestId) -> bool {
        matches!(&self.active, Some((current, Submission::Pending)) if *current == id)
    }

    /// 为当前编号交付一次本地词条或终态。与异步提交互斥，词条自动补发成功事件。
    pub fn submit_local(
        &mut self,
        id: RequestId,
        update: Update,
        tx: &UnboundedSender<Event>,
    ) -> bool {
        let entry = matches!(update, Update::Dictionary(_));
        if !self.pending(id) || !(entry || update.is_terminal()) {
            return false;
        }
        self.active = Some((id, Submission::Local));
        if tx.send(Event::local(id, update)).is_err()
            || (entry && tx.send(Event::local(id, Update::End(Ok(())))).is_err())
        {
            self.close();
            return false;
        }
        true
    }

    /// 在界面消费事件时校验一次请求编号。首个结束事件同时封存结果，
    /// 避免排队的重复结束、错误或流片段再改写已完成的界面。
    pub fn take_update(&mut self, Event(id, update, attempt): Event) -> Option<Update> {
        if !self.accepts(id) {
            return None;
        }
        // 只有更靠后的 Reset 能切换来源。旧尝试的片段和结束事件不能重开或封存新结果。
        if attempt.is_some() && matches!(update, Update::Reset) {
            if attempt <= self.attempt {
                return None;
            }
            self.attempt = attempt;
        } else if attempt != self.attempt {
            return None;
        }
        if update.is_terminal() {
            self.close();
        }
        Some(update)
    }

    /// 关闭时立即拒绝已经排队的旧结果，并主动取消后台工作。
    pub fn close(&mut self) {
        self.attempt = None;
        if let Some((_, Submission::Running(task))) = self.active.take() {
            task.abort();
        }
    }

    /// 按优先级尝试，每个引擎有独立超时。不提交空白、重复或迟到的取词结果。
    pub fn submit(
        &mut self,
        id: RequestId,
        source: &str,
        engines: Vec<impl Translator>,
        limit: Duration,
        runtime: &Handle,
        tx: UnboundedSender<Event>,
    ) -> bool {
        self.submit_query(
            id,
            source,
            std::future::ready(None),
            (engines, limit),
            runtime,
            tx,
        )
    }

    /// 同一个编号和取消句柄覆盖可选的在线词典和普通翻译。词典任务由适配器限制时长。
    pub fn submit_query(
        &mut self,
        id: RequestId,
        source: &str,
        dictionary: impl Future<Output = Option<Box<dictionary::DictionaryEntry>>> + Send + 'static,
        translation: (Vec<impl Translator>, Duration),
        runtime: &Handle,
        tx: UnboundedSender<Event>,
    ) -> bool {
        let (engines, limit) = translation;
        let text = source.trim();
        if !self.pending(id) || text.is_empty() {
            return false;
        }
        let text = text.to_owned();
        let task = runtime.spawn(async move {
            let hit = tokio::select! {
                biased;
                _ = tx.closed() => return,
                hit = dictionary => hit,
            };
            if let Some(entry) = hit {
                if tx.send(Event::local(id, Update::Dictionary(entry))).is_ok() {
                    let _ = tx.send(Event::local(id, Update::End(Ok(()))));
                }
                return;
            }
            let mut result = Err(Failure::Unavailable);
            let mut current = None;
            for (index, engine) in engines.iter().enumerate() {
                let previous = &engines[..index];
                // 不跨越禁止转交的边界，也不能通过中间服务绕过先前的限制。
                if previous
                    .iter()
                    .any(|prior| prior.same_service(engine) || !prior.allows_fallback(engine))
                {
                    break;
                }
                // 把切换前的调度点留给取消或替换请求。
                tokio::task::yield_now().await;
                current = Some(AttemptId(index));
                let send = |update| tx.send(Event(id, update, current));
                if send(Update::Reset).is_err() {
                    return;
                }
                let mut received = false;
                let attempt = engine.translate(&text, |chunk| {
                    received |= !chunk.trim().is_empty();
                    let _ = send(Update::Chunk(chunk.to_owned()));
                });
                let outcome = tokio::select! {
                    biased;
                    _ = tx.closed() => return,
                    outcome = timeout(limit, attempt) => outcome.unwrap_or(Err(Failure::Timeout)),
                };
                result = match outcome {
                    Ok(language) if received => {
                        if let Some(language) = language {
                            let _ = send(Update::Language(language));
                        }
                        Ok(())
                    }
                    Ok(_) => Err(Failure::Interrupted),
                    Err(error) => Err(error),
                };
                if !matches!(
                    result,
                    Err(Failure::Timeout
                        | Failure::Interrupted
                        | Failure::Network
                        | Failure::Unavailable
                        | Failure::WebUnavailable)
                ) {
                    break;
                }
            }
            let _ = tx.send(Event(id, Update::End(result), current));
        });
        self.active = Some((id, Submission::Running(task)));
        true
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_and_replace_invalidate_selection() {
        let mut session = Session::default();
        let a = session.begin();
        let b = session.begin();
        assert!(!session.accepts(a));
        assert!(session.accepts(b));
        session.close();
        assert!(!session.accepts(b));
    }

    #[test]
    fn local_delivery_is_exclusive_even_while_its_events_are_queued() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut session = Session::default();
        let old = session.begin();
        let id = session.begin();
        let notice = || Update::SelectionFailed("本地提示".into());
        assert!(!session.submit_local(old, notice(), &tx));
        assert!(!session.submit_local(id, Update::Reset, &tx));
        assert!(!session.submit_local(id, Update::Chunk("片段".into()), &tx));
        assert!(session.submit_local(id, notice(), &tx));
        assert!(!session.submit_local(id, notice(), &tx));
        assert_eq!(session.take_update(rx.try_recv().unwrap()), Some(notice()));
        assert!(!session.accepts(id));
        assert!(rx.is_empty());

        let next = session.begin();
        drop(rx);
        assert!(!session.submit_local(next, Update::End(Ok(())), &tx));
        assert!(!session.accepts(next));
    }

    #[test]
    fn stale_or_duplicate_end_cannot_finish_or_change_another_result() {
        let mut session = Session::default();
        for result in [Ok(()), Err(Failure::Timeout)] {
            let old = session.begin();
            let current = session.begin();
            for update in [
                Update::Reset,
                Update::Chunk("旧".into()),
                Update::End(result),
            ] {
                assert_eq!(session.take_update(Event::local(old, update)), None);
            }
            assert_eq!(
                session.take_update(Event::local(current, Update::Reset)),
                Some(Update::Reset)
            );
            assert_eq!(
                session.take_update(Event::local(current, Update::End(result))),
                Some(Update::End(result))
            );
            for update in [
                Update::Chunk("迟到".into()),
                Update::Reset,
                Update::End(Ok(())),
                Update::End(Err(Failure::Interrupted)),
            ] {
                assert_eq!(session.take_update(Event::local(current, update)), None);
            }
        }
    }
}
