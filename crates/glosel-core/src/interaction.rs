//! 由界面线程驱动。输入事件与后台结果共用 Session 的请求编号。
use crate::{RequestId, Session};
use std::time::{Duration, Instant};

/// 鼠标松开时的屏幕物理坐标，可位于主屏左侧或上方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// 水平坐标。
    pub x: i32,
    /// 垂直坐标。
    pub y: i32,
}

/// 外部事件。T 由平台提供，标识触发时的前台和焦点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<T> {
    /// 外部拖选或双击结束。
    Release(T, Anchor, Instant),
    /// 在同一图标内按下并释放左键。
    Click(RequestId, Instant),
    /// 图标右击、拖出释放或原生关闭。
    CancelIcon(RequestId),
    /// 独立的手动请求。
    Hotkey(T, Instant),
    /// 托盘示例。
    Demo,
    /// 外部鼠标按下。
    Press,
    /// 外部滚动。
    Wheel,
    /// 前台切换。
    Switch,
    /// 按键活动，不含键值。
    Key,
    /// 越过候选保留范围。
    Away,
    /// 输入不完整，保守丢弃。
    Overflow,
    /// 只允许关闭对应代次的窗口。
    Dismiss(RequestId),
    /// 主动关闭或退出。
    Close,
}

/// 一次转换最多启动一个动作。复核沿用已有候选，其他新动作替换旧候选。
#[derive(Debug, PartialEq, Eq)]
pub enum Action<T> {
    /// 不影响现有工作。
    Ignore,
    /// 收起窗口并清理。
    Clear,
    /// 只读预览，不打开结果窗口。
    Preview(RequestId, T, Anchor, Instant),
    /// 隐藏图标，重新只读核对选区。
    Verify(RequestId, Instant),
    /// 打开结果窗口并手动取词。
    Query(RequestId, T, Instant),
    /// 打开本地样例。
    Demo(RequestId),
}

#[derive(Clone, Copy)]
enum Stage {
    Waiting(Instant),
    Visible,
    Verifying,
}

/// 取词完成后停止计时，预览和显示编号保留到失效，独立于翻译结束事件。
#[derive(Default)]
pub struct Interaction {
    preview: Option<(RequestId, Stage)>,
    popup: Option<RequestId>,
    reading: Option<(RequestId, Instant)>,
}

/// 单次后台取词的时限，从触发时计算。
pub const READ_LIMIT: Duration = Duration::from_secs(2);

/// 以鼠标松开时刻为起点，和后台读取并行。
pub const ICON_DELAY: Duration = Duration::from_millis(200);

impl Interaction {
    /// 读取完成后才需要唤醒界面。慢读取返回时可能已经超过最早显示时间。
    pub fn icon_deadline(&self) -> Option<(RequestId, Instant)> {
        match (self.preview, self.reading) {
            (Some((id, Stage::Waiting(deadline))), None) => Some((id, deadline)),
            _ => None,
        }
    }

    /// 一次性消费显示机会。先由调用方处理同刻到达的输入失效事件。
    pub fn show_icon(&mut self, id: RequestId, now: Instant) -> bool {
        if self
            .icon_deadline()
            .is_some_and(|(current, deadline)| current == id && deadline <= now)
        {
            self.preview = Some((id, Stage::Visible));
            return true;
        }
        false
    }

    /// 仅在复核完成且原文、来源、目标都匹配后，将同一编号交给结果窗口。
    pub fn verified(&mut self, id: RequestId) -> bool {
        if self.reading.is_some()
            || !matches!(self.preview, Some((current, Stage::Verifying)) if current == id)
        {
            return false;
        }
        self.preview = None;
        self.popup = Some(id);
        true
    }

    /// 弹窗代次在首个结束事件后仍有效，直到关闭或被下一次操作替换。
    pub fn popup_id(&self) -> Option<RequestId> {
        self.popup
    }

    /// 先判定事件归属，再决定是否取消当前请求。
    pub fn apply<T>(&mut self, session: &mut Session, input: Input<T>) -> Action<T> {
        use Input::*;
        match input {
            Click(id, at) => {
                if !matches!(self.preview, Some((current, Stage::Visible)) if current == id) {
                    return Action::Ignore;
                }
                self.preview = Some((id, Stage::Verifying));
                self.reading = Some((id, at));
                Action::Verify(id, at)
            }
            CancelIcon(id) if !matches!(self.preview, Some((current, Stage::Visible)) if current == id) => {
                Action::Ignore
            }
            Away if matches!(self.preview, Some((_, Stage::Verifying))) => Action::Ignore,
            Key | Away if self.preview.is_none() => Action::Ignore,
            Dismiss(id) if self.popup != Some(id) => Action::Ignore,
            Press | Wheel | Switch | Key | Away | Overflow | Dismiss(_) | CancelIcon(_) | Close => {
                if self.preview.is_none() && self.popup.is_none() {
                    return Action::Ignore;
                }
                *self = Self::default();
                session.close();
                Action::Clear
            }
            Release(target, point, at) => {
                let id = session.begin();
                self.preview = Some((id, Stage::Waiting(at + ICON_DELAY)));
                self.popup = None;
                self.reading = Some((id, at));
                Action::Preview(id, target, point, at)
            }
            Hotkey(target, at) => {
                let id = session.begin();
                self.popup = Some(id);
                self.preview = None;
                self.reading = Some((id, at));
                Action::Query(id, target, at)
            }
            Demo => {
                let id = session.begin();
                *self = Self {
                    popup: Some(id),
                    ..Default::default()
                };
                Action::Demo(id)
            }
        }
    }

    /// 仅在一次取词仍未返回时提供定时器参数。
    pub fn reading(&self) -> Option<(RequestId, Instant)> {
        self.reading
    }

    /// 拒绝迟到和重复回调。时限不约束后续的候选停留、词典或网络请求。
    pub fn finish_read(&mut self, id: RequestId, now: Instant) -> bool {
        let Some((current, start)) = self.reading else {
            return false;
        };
        if current != id || now.saturating_duration_since(start) >= READ_LIMIT {
            return false;
        }
        self.reading = None;
        true
    }

    /// 到期时放弃预览。手动请求保留窗口编号，供界面显示本地超时提示。
    pub fn expire(&mut self, session: &mut Session, now: Instant) -> Option<RequestId> {
        let (id, start) = self.reading?;
        if now.saturating_duration_since(start) < READ_LIMIT {
            return None;
        }
        self.reading = None;
        if self.preview.take().is_some() {
            session.close();
        }
        Some(id)
    }
}
