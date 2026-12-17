//! 仅供显式快捷键使用的模拟复制协议。自动取词不进入这条路径。
use crate::{SelectionError, SelectionSource};
use thiserror::Error;

mod native;
#[cfg(windows)]
pub(crate) use native::image_path;
mod snapshot;
pub(crate) use native::{copy_from, prepare_editor};

/// 指定当前手动请求允许使用的回退路径。每条路径都要求用户显式授权。
#[derive(Default, Clone)]
pub enum CopyMode {
    /// 仅使用 UIA，不接触剪贴板。
    #[default]
    Off,
    /// 仅向 VS Code 发送用户为有选区编辑器配置的 F24。
    VsCode,
    /// 仅向指定进程的经典 Edit 控件发送 WM_COPY。
    Edit(String),
    /// 仅对已确认的 Edge PDF 选区发送复制命令。
    EdgePdf {
        /// 验证模式只允许覆盖公开测试标记。
        check_sample: bool,
    },
    /// 用户在当前热键提示中同意一次本地复制，仅接受同一阅读区域再次报告零范围。
    EdgePdfOnce(Vec<i32>),
}

impl CopyMode {
    /// UIA 结果始终优先，复制结果必须来自本次获准的适配器。
    pub fn allows_source(&self, source: SelectionSource) -> bool {
        if matches!(self, Self::EdgePdfOnce(_)) {
            return source == SelectionSource::EdgePdfNoRangeCopy;
        }
        match source {
            SelectionSource::Focused
            | SelectionSource::ParentDocument
            | SelectionSource::WebTableRow
            | SelectionSource::WebListItem
            | SelectionSource::ZoteroPdf => true,
            SelectionSource::VsCodeCopy => matches!(self, Self::VsCode),
            SelectionSource::EditCopy => matches!(self, Self::Edit(_)),
            SelectionSource::EdgePdfCopy | SelectionSource::EdgePdfNoRangeCopy => {
                matches!(self, Self::EdgePdf { .. })
            }
        }
    }

    // VS Code 的空返回无法区分无选区和缺少可读范围，最终由有选区条件的 F24 绑定裁决。
    pub(crate) fn can_retry(&self, failure: &SelectionError) -> bool {
        match self {
            Self::Off => false,
            Self::VsCode => matches!(failure, SelectionError::Empty | SelectionError::Unsupported),
            Self::Edit(_) => matches!(failure, SelectionError::Unsupported),
            Self::EdgePdf { .. } => matches!(
                failure,
                SelectionError::PdfUnavailable | SelectionError::PdfNoRange(_)
            ),
            Self::EdgePdfOnce(expected) => matches!(failure,
                SelectionError::PdfNoRange(region) if !expected.is_empty() && expected == region),
        }
    }
}

/// 试验策略。默认拒绝，应用授权不能覆盖全局禁用。
#[derive(Default, Clone, Copy)]
pub struct CopyPolicy {
    /// 用户显式允许模拟复制。
    pub enabled: bool,
    /// 当前应用也允许复制。
    pub app_allowed: bool,
}

/// 取词失败时保留原因，不携带剪贴板数据。
#[derive(Debug, Error)]
pub enum CopyError {
    /// 没有权限或原失败类型不允许回退。
    #[error("未尝试模拟复制")]
    Skipped,
    /// 存在无法无损恢复的格式。
    #[error("剪贴板格式无法完整备份，已跳过复制")]
    UnsafeSnapshot,
    /// 复制没有产生新内容或结果为空。
    #[error("没有可用选区")]
    Empty,
    /// 来源不明、焦点变化或剪贴板发生并发更新。
    #[error("取词环境已改变")]
    Changed,
    /// 不能读取或恢复本次复制的数据。
    #[error("剪贴板操作失败")]
    Unavailable,
    /// 已发出请求，无法确认剪贴板是否已恢复。
    #[error("未能确认剪贴板恢复，请检查剪贴板")]
    RestoreFailed,
}

/// 只有确认来自本次复制的更新，才能交给恢复流程。
pub struct CopyResult {
    /// 在检查来源时获得的剪贴板序号。
    pub sequence: u32,
    /// 即使读取文本失败，也必须尝试按序号恢复。
    pub text: Result<String, CopyError>,
}

/// 单次取词绑定的剪贴板后端。
pub trait Clipboard {
    /// 原有格式的完整备份，不允许仅保存纯文本。
    type Snapshot;

    /// 请求是否仍有效且焦点未变。失效后不再触发复制，已发出的复制仍须有条件恢复。
    fn is_current(&self) -> bool;

    /// 在一次锁定内获取非零序号与完整快照，无法完整恢复时拒绝。
    fn snapshot(&mut self) -> Result<(u32, Self::Snapshot), CopyError>;

    /// 触发前再次检查焦点、密码属性和原序号，确认新内容来自目标后才可返回。
    /// 已确认发送但未观察到变化时返回 Empty。竞争写入返回 Changed，
    /// 消息超时且未确认写入或无法确认恢复时返回 RestoreFailed。
    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError>;

    /// 持锁检查本次复制的序号和所有者。竞争写入返回 Changed，无法确认恢复返回 RestoreFailed。
    fn restore_if_current(&mut self, copied: u32, saved: Self::Snapshot) -> Result<(), CopyError>;
}

impl CopyPolicy {
    /// 对已经核验目标应用与控件的后端执行一次专用回退。只在成功恢复后返回文本。
    pub fn fallback_for(
        self,
        mode: &CopyMode,
        failure: &SelectionError,
        clipboard: &mut impl Clipboard,
    ) -> Result<String, CopyError> {
        if !mode.can_retry(failure) {
            return Err(CopyError::Skipped);
        }
        self.transaction(clipboard)
    }

    /// 仅在明确不支持 UIA 且两级权限都允许时尝试一次。
    pub fn fallback(
        self,
        failure: &SelectionError,
        clipboard: &mut impl Clipboard,
    ) -> Result<String, CopyError> {
        if !self.enabled || !self.app_allowed || !matches!(failure, SelectionError::Unsupported) {
            return Err(CopyError::Skipped);
        }
        self.transaction(clipboard)
    }

    // 应用专用路径在平台层校验进程、焦点、保护属性和允许的失败类型。
    fn transaction(self, clipboard: &mut impl Clipboard) -> Result<String, CopyError> {
        if !self.enabled || !self.app_allowed {
            return Err(CopyError::Skipped);
        }
        let text = capture_and_restore(clipboard)?;
        // 只有清理成功，才考虑是否仍可向调用者交付本次选区。
        if !clipboard.is_current() {
            return Err(CopyError::Changed);
        }
        if text.trim().is_empty() {
            return Err(CopyError::Empty);
        }
        Ok(text)
    }
}

// 发出复制之前可以取消。取得可归属的序号后，关闭、改选和读取失败都不能跳过条件恢复。
fn capture_and_restore(clipboard: &mut impl Clipboard) -> Result<String, CopyError> {
    let (original, saved) = clipboard.snapshot().inspect_err(|error| {
        tracing::info!(stage = "snapshot", %error, "复制检查未通过");
    })?;
    if original == 0 {
        return Err(CopyError::UnsafeSnapshot);
    }
    if !clipboard.is_current() {
        return Err(CopyError::Changed);
    }
    let copied = clipboard.copy_selection(original).inspect_err(|error| {
        tracing::info!(stage = "copy", %error, "未取得复制结果");
    })?;
    if copied.sequence == 0 {
        return Err(CopyError::RestoreFailed);
    }
    if copied.sequence == original {
        return Err(CopyError::Changed);
    }
    match clipboard.restore_if_current(copied.sequence, saved) {
        Ok(()) => {}
        Err(CopyError::Changed) => {
            tracing::info!(stage = "restore", "保留其他写入，已放弃取词");
            return Err(CopyError::Changed);
        }
        Err(_) => return Err(CopyError::RestoreFailed),
    }
    tracing::info!(stage = "restored", "已恢复剪贴板");
    copied.text
}
