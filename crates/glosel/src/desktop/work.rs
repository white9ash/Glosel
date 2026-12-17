//! 只读预览独立排队。下一步必须由界面核对编号、时限和焦点后提交。
use super::{Lookup, query};
use crate::startup::LaunchPlan;
use async_channel::{Receiver, Sender};
use glosel_core::{
    Failure, RequestId, Session,
    config::Provider,
    interaction::{Action, Anchor, Input, Interaction, READ_LIMIT},
    speech::Access,
};
use glosel_platform::{
    Foreground, PdfSelection, SelectionError, SelectionSnapshot,
    copy::{CopyError, CopyMode},
};
use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

enum Work {
    Preview(Anchor),
    Verify(glosel_platform::SelectionSource),
    Hotkey,
    Lookup {
        selection: SelectionSnapshot,
        from_icon: bool,
        submitted: Instant,
    },
}

pub(super) enum Output {
    Read(SelectionSnapshot),
    Result(Lookup, Access),
}

pub(super) struct Job<T> {
    work: Work,
    id: RequestId,
    target: T,
    identity: Option<String>,
    pdf_once: Option<PdfSelection>,
    triggered: Instant,
    ticket: Weak<()>,
}

impl<T> Job<T> {
    fn live(&self) -> bool {
        self.ticket.strong_count() != 0
            && (matches!(self.work, Work::Lookup { .. }) || self.triggered.elapsed() < READ_LIMIT)
    }

    // 工作线程结束到 UI 收取结果之间仍可能切换窗口、关闭或超时。
    // 只拦截旧成功结果，保留恢复失败等需要用户知道的错误。
    fn validate<R>(
        &self,
        result: Result<R, SelectionError>,
        focused: impl FnOnce() -> bool,
    ) -> Result<R, SelectionError> {
        if (result.is_ok() || matches!(result, Err(SelectionError::PdfConfirmation(_))))
            && (!self.live() || !focused())
        {
            return Err(SelectionError::Changed);
        }
        result
    }
}

pub(super) type Reply<T, R> = (Job<T>, Result<R, SelectionError>);

fn serve<T, R>(
    incoming: async_channel::Receiver<Job<T>>,
    results: async_channel::Sender<Reply<T, R>>,
    mut warn_clipboard: impl FnMut(),
    mut read: impl FnMut(&mut Job<T>) -> Result<R, SelectionError>,
) {
    while let Ok(mut job) = incoming.recv_blocking() {
        if job.ticket.strong_count() == 0 {
            continue;
        }
        let result = if job.live() {
            read(&mut job)
        } else {
            Err(SelectionError::Changed)
        };
        // 清理状态独立于会话。先发无载荷通知，再决定结果能否交付给原请求。
        if matches!(result, Err(SelectionError::Copy(CopyError::RestoreFailed))) {
            tracing::warn!(stage = "restore", "未能确认剪贴板恢复，请检查剪贴板");
            warn_clipboard();
        }
        if job.ticket.strong_count() != 0 && results.send_blocking((job, result)).is_err() {
            break;
        }
    }
}

fn execute<T>(
    job: &mut Job<T>,
    plan: &LaunchPlan,
    path: Option<&str>,
    read: impl FnOnce(&CopyMode) -> Result<SelectionSnapshot, SelectionError>,
    query: impl FnOnce(String, bool) -> Lookup,
) -> Result<Output, SelectionError> {
    // 复核、查库时重新解析的进程路径必须与取词时一致，即使两个路径都获准。
    if (job.pdf_once.is_some() || matches!(job.work, Work::Verify(_) | Work::Lookup { .. }))
        && job.identity.as_deref() != path
    {
        return Err(SelectionError::Changed);
    }
    let vscode = path.is_some_and(glosel_core::config::is_vscode);
    if vscode && !plan.vscode_allowed() {
        return Err(SelectionError::Denied);
    }
    let from_icon = matches!(
        job.work,
        Work::Preview(_)
            | Work::Verify(_)
            | Work::Lookup {
                from_icon: true,
                ..
            }
    );
    let mode = if let Some(region) = &job.pdf_once {
        if from_icon
            || !path.is_some_and(|p| plan.can_offer_pdf_copy(p))
            || !matches!(plan.copy_for(path)?, CopyMode::Off)
        {
            return Err(SelectionError::Denied);
        }
        CopyMode::EdgePdfOnce(region.clone())
    } else if from_icon {
        if !plan.allow_preview(path) {
            return Err(SelectionError::Denied);
        }
        CopyMode::Off
    } else {
        plan.copy_for(path)?
    };
    let allowed = |source| {
        mode.allows_source(source)
            && vscode == matches!(source, glosel_platform::SelectionSource::VsCode(_))
    };
    if let Work::Lookup { selection, .. } = &mut job.work {
        if !allowed(selection.source) {
            return Err(SelectionError::Denied);
        }
        // 图标和热键的 UIA 结果共用所选服务。复制结果仍需独立授权。
        let restricted = job.pdf_once.is_some() || plan.copy_local_only(path, selection.source);
        let local = restricted
            || (plan.service == Some(Provider::Offline) && plan.ordered_config().is_none());
        let result = query(std::mem::take(&mut selection.text), local);
        let access = if local || plan.service.is_none() {
            Access::LocalOnly
        } else {
            Access::AllowConfigured
        };
        return Ok(Output::Result(
            match result {
                Lookup::Text(_) | Lookup::Failed(Failure::DictionaryMiss) if restricted => {
                    Lookup::Failed(Failure::CopyLocalOnly)
                }
                Lookup::Text(_) if local => Lookup::Failed(Failure::DictionaryMiss),
                value => value,
            },
            access,
        ));
    }
    // 只调整只读热键失败时的提示。进程名不能用来授权复制，也不能覆盖保护或焦点错误。
    let selection = match read(&mode) {
        Err(SelectionError::PdfConfirmation(region)) => {
            if matches!(job.work, Work::Hotkey)
                && matches!(mode, CopyMode::Off)
                && path.is_some_and(|p| plan.can_offer_pdf_copy(p))
            {
                job.identity = path.map(str::to_owned);
                return Err(SelectionError::PdfConfirmation(region));
            }
            return Err(SelectionError::PdfUnavailable);
        }
        result => result?,
    };
    if !allowed(selection.source) {
        return Err(SelectionError::Denied);
    }
    if vscode && matches!(job.work, Work::Preview(_)) {
        // 扩展仅传随机版本，点击后才能获取正文。
        if !selection.text.is_empty() {
            return Err(SelectionError::Changed);
        }
        job.identity = path.map(str::to_owned);
        return Ok(Output::Read(selection));
    }
    if selection.text.trim().is_empty() {
        return Err(SelectionError::Empty);
    }
    if (matches!(job.work, Work::Preview(_)) || vscode && from_icon)
        && !glosel_core::filter::icon_allowed(&selection.text)
    {
        tracing::debug!(target:"glosel_perf",stage="icon_filtered",id=?job.id);
        return Err(SelectionError::Empty);
    }
    job.identity = path.map(str::to_owned);
    Ok(Output::Read(selection))
}

// Word 旧预览可能仍卡在系统调用里。只允许第一次只读预览走独立线程，
// 点击复核、手动取词、复制恢复和查库保持串行，不另开词库连接。
pub(super) fn preview_worker(
    incoming: Receiver<Job<Foreground>>,
    results: Sender<Reply<Foreground, Output>>,
    plan: &LaunchPlan,
    prepare: impl FnOnce(RequestId),
) {
    let mut first = Some(prepare);
    serve(
        incoming,
        results,
        || {},
        |job| {
            if !matches!(job.work, Work::Preview(_)) {
                return Err(SelectionError::Denied);
            }
            process(
                job,
                plan,
                false,
                |id| {
                    if let Some(prepare) = first.take() {
                        prepare(id);
                    }
                },
                |_, _| Lookup::Failed(Failure::Unavailable),
            )
        },
    )
}

pub(super) fn worker(
    incoming: Receiver<Job<Foreground>>,
    results: Sender<Reply<Foreground, Output>>,
    plan: &LaunchPlan,
    check: bool,
    warn_clipboard: impl FnMut(),
) {
    let resolve = query::desktop_resolver(plan);
    serve(incoming, results, warn_clipboard, |job| {
        process(job, plan, check, |_| {}, &resolve)
    });
}

// Word 双击后立即请求焦点容易阻塞。利用图标本身的等待时间，扣掉排队耗时。
// 每次短暂停留后重新检查取消信号，避免旧预览拖住下一次划词。
fn wait_for_word_preview(
    path: Option<&str>,
    mut elapsed: impl FnMut() -> Duration,
    mut live: impl FnMut() -> bool,
    mut pause: impl FnMut(Duration),
) -> Result<(), SelectionError> {
    if !path
        .and_then(|p| p.rsplit(['/', '\\']).next())
        .is_some_and(|name| name.eq_ignore_ascii_case("WINWORD.EXE"))
    {
        return Ok(());
    }
    let delay = Duration::from_millis(120);
    while live() {
        let remaining = delay.saturating_sub(elapsed());
        if remaining.is_zero() {
            return Ok(());
        }
        pause(remaining.min(Duration::from_millis(15)));
    }
    Err(SelectionError::Changed)
}

fn process(
    job: &mut Job<Foreground>,
    plan: &LaunchPlan,
    check: bool,
    prepare: impl FnOnce(RequestId),
    resolve: impl FnOnce(String, bool) -> Lookup,
) -> Result<Output, SelectionError> {
    let start = Instant::now();
    let target = job.target;
    let verify = matches!(job.work, Work::Verify(_));
    if verify && !target.wait_for_focus(|| job.live()) {
        tracing::debug!(target:"glosel_perf",stage="verify_focus_lost", focus_wait_us=start.elapsed().as_micros());
        return Err(SelectionError::Changed);
    }
    let focus_wait_us = if verify {
        start.elapsed().as_micros()
    } else {
        0
    };
    let path = target.app_path().ok_or(SelectionError::Denied)?;
    let identity = Some(path);
    let vscode = identity
        .as_deref()
        .is_some_and(glosel_core::config::is_vscode);
    use glosel_platform::vscode::Request;
    let native = match job.work {
        Work::Preview(_) => Request::Preview,
        Work::Verify(glosel_platform::SelectionSource::VsCode(id)) => Request::Verify(id),
        _ => Request::Hotkey,
    };
    let ticket = job.ticket.clone();
    let triggered = job.triggered;
    let current = || {
        ticket.strong_count() != 0
            && triggered.elapsed() < READ_LIMIT
            && (!vscode || plan.vscode_allowed())
            && target.app_path() == identity
    };
    if !job.live() || !target.is_current() {
        return Err(SelectionError::Changed);
    }
    let preview = matches!(job.work, Work::Preview(_) | Work::Verify(_));
    let id = job.id;
    let output = execute(
        job,
        plan,
        identity.as_deref(),
        |copy| {
            if vscode {
                if !verify && preview {
                    prepare(id);
                    // 鼠标释放通知可能早于扩展宿主收到编辑器选区变化。
                    let delay = Duration::from_millis(55).saturating_sub(triggered.elapsed());
                    std::thread::sleep(delay);
                }
                if !current() {
                    return Err(SelectionError::Changed);
                }
                return target.read_vscode(native);
            }
            if preview {
                // 只有 execute 核准应用身份和图标权限后才通知界面。
                if !verify {
                    prepare(id);
                    wait_for_word_preview(
                        identity.as_deref(),
                        || triggered.elapsed(),
                        || ticket.strong_count() != 0,
                        std::thread::sleep,
                    )?;
                    if !current() || !target.is_current() {
                        return Err(SelectionError::Changed);
                    }
                }
                if tracing::enabled!(target: "glosel_perf", tracing::Level::DEBUG) {
                    let since_trigger_us = triggered.elapsed().as_micros();
                    let (result, timing) = target.measure_preview(current);
                    tracing::debug!(target:"glosel_perf", stage="preview_timing", verify,
                            since_trigger_us,
                            focus_wait_us, ok=result.is_ok(), %timing);
                    return result;
                }
                return target.read_preview(current);
            }
            let (text, source) = if check
                || tracing::enabled!(target: "glosel_perf", tracing::Level::DEBUG)
            {
                let (result, timing) = target.measure_hotkey(copy, current);
                tracing::info!(stage = "timing", queue_us = start.duration_since(triggered).as_micros(), ok = result.is_ok(), %timing);
                result
            } else {
                target.read_for_hotkey(copy, current)
            }?;
            Ok(SelectionSnapshot {
                text,
                source,
                bounds: Vec::new(),
            })
        },
        |text, local| {
            let started = Instant::now();
            let result = resolve(text, local);
            tracing::debug!(target: "glosel_perf", stage = "resolve", ?id, hit=matches!(result, Lookup::Local(_)), elapsed_us = started.elapsed().as_micros());
            result
        },
    )?;
    if !job.live()
        || !target.is_current()
        || target.app_path() != identity
        || (vscode && !plan.vscode_allowed())
    {
        return Err(SelectionError::Changed);
    }
    if let Output::Read(selection) = &output {
        tracing::info!(
            source = ?selection.source,
            preview,
            verify = matches!(job.work, Work::Verify(_)),
            elapsed_ms = start.elapsed().as_millis(),
            "取词成功"
        );
    }
    Ok(output)
}

// 原文仅在当前预览存活期间留在内存。
struct Candidate<T> {
    id: RequestId,
    target: T,
    identity: Option<String>,
    point: Anchor,
    original: SelectionSnapshot,
}

struct PdfOffer<T> {
    id: RequestId,
    target: T,
    path: String,
    region: PdfSelection,
}

pub(super) enum Delivery {
    // 图标复核后才打开窗口，快捷键沿用取词中的窗口。
    Querying(RequestId, Option<Anchor>),
    Finished(RequestId, Instant, Access, Result<Lookup, SelectionError>),
}

pub(super) struct Coordinator<T> {
    pub session: Session,
    input: Interaction,
    ticket: Option<Arc<()>>,
    candidate: Option<Candidate<T>>,
    pdf_offer: Option<PdfOffer<T>>,
    pending_verify: Option<Job<T>>,
    previews: Sender<Job<T>>,
    jobs: Sender<Job<T>>,
}

impl<T: Copy + PartialEq> Coordinator<T> {
    #[cfg(test)]
    fn new(jobs: Sender<Job<T>>) -> Self {
        Self::with_queues(jobs.clone(), jobs)
    }

    pub fn with_queues(jobs: Sender<Job<T>>, previews: Sender<Job<T>>) -> Self {
        Self {
            session: Session::default(),
            input: Interaction::default(),
            ticket: None,
            candidate: None,
            pdf_offer: None,
            pending_verify: None,
            previews,
            jobs,
        }
    }

    pub fn apply(&mut self, event: Input<T>) -> Action<T> {
        self.apply_with_hide(event, || false)
    }

    pub fn apply_with_hide(
        &mut self,
        event: Input<T>,
        hide_icon: impl FnOnce() -> bool,
    ) -> Action<T> {
        self.apply_command(event, None, hide_icon)
    }

    // 只有弹窗上的明确点击才能签发一次新取词请求。重复热键、图标和迟到按钮均不继承授权。
    pub fn apply_command(
        &mut self,
        event: Input<T>,
        confirm: Option<RequestId>,
        hide_icon: impl FnOnce() -> bool,
    ) -> Action<T> {
        let consent = if let Some(id) = confirm {
            if self.popup_id() != Some(id) {
                return Action::Ignore;
            }
            let Some(offer) = self.pdf_offer.take() else {
                return Action::Ignore;
            };
            if offer.id != id
                || !matches!(event, Input::Hotkey(target, _) if target == offer.target)
            {
                return self.apply(Input::Close);
            }
            Some(offer)
        } else {
            None
        };
        let action = self.input.apply(&mut self.session, event);
        if matches!(action, Action::Ignore) {
            return action;
        }
        self.pending_verify = None;
        self.pdf_offer = None;
        self.ticket = None;
        if !matches!(action, Action::Verify(..)) {
            self.candidate = None;
        }
        let (id, target, triggered, work) = match action {
            Action::Preview(id, target, point, at) => (id, target, at, Work::Preview(point)),
            Action::Verify(id, at) => {
                let Some(original) = self.candidate.as_ref().filter(|c| c.id == id) else {
                    return self.apply(Input::Close);
                };
                (
                    id,
                    original.target,
                    at,
                    Work::Verify(original.original.source),
                )
            }
            Action::Query(id, target, at) => (id, target, at, Work::Hotkey),
            _ => return action,
        };
        let guard = Arc::new(());
        let job = Job {
            id,
            target,
            identity: consent
                .as_ref()
                .map(|o| o.path.clone())
                .or_else(|| self.candidate.as_ref().and_then(|c| c.identity.clone())),
            pdf_once: consent.map(|o| o.region),
            triggered,
            work,
            ticket: Arc::downgrade(&guard),
        };
        self.ticket = Some(guard);
        // 先确认点击属于当前图标，再收起图标。被激活时保留原点击时限，等待一次前台事件。
        if matches!(action, Action::Verify(..)) && hide_icon() {
            tracing::debug!(target:"glosel_perf", stage="verify_wait");
            self.pending_verify = Some(job);
        } else {
            let queue = if matches!(job.work, Work::Preview(_)) {
                &self.previews
            } else {
                &self.jobs
            };
            if queue.force_send(job).is_err() {
                return self.apply(Input::Close);
            }
        }
        action
    }

    pub fn popup_id(&self) -> Option<RequestId> {
        self.input.popup_id()
    }

    // 只有这一次匹配的回切能继续。其余切换仍走正常的取消路径。
    pub fn resume_verify(&mut self, matches: impl FnOnce(T) -> bool) -> bool {
        let Some(job) = self.pending_verify.take() else {
            return false;
        };
        if !job.live() || !matches(job.target) {
            return false;
        }
        tracing::debug!(target:"glosel_perf",stage="verify_foreground", since_click_us=job.triggered.elapsed().as_micros());
        self.jobs.force_send(job).is_ok()
    }

    pub fn icon_deadline(&self) -> Option<(RequestId, Instant)> {
        self.input.icon_deadline()
    }

    pub fn can_prepare_icon(&self, id: RequestId, now: Instant) -> bool {
        // 热键已有结果窗，点击复核已有候选。两者都不需要预建窗口。
        self.popup_id().is_none()
            && self.candidate.is_none()
            && self.session.accepts(id)
            && self.reading().is_some_and(|(current, start)| {
                id == current && now.saturating_duration_since(start) < READ_LIMIT
            })
    }

    pub fn icon_target(&mut self, id: RequestId, now: Instant) -> Option<(T, Anchor)> {
        let candidate = self.candidate.as_ref()?;
        if candidate.id != id || !self.session.accepts(id) || !self.input.show_icon(id, now) {
            return None;
        }
        Some((candidate.target, candidate.point))
    }

    pub fn reading(&self) -> Option<(RequestId, Instant)> {
        self.input.reading()
    }

    pub fn expire(&mut self, now: Instant) -> Option<RequestId> {
        let id = self.input.expire(&mut self.session, now)?;
        self.pending_verify = None;
        self.ticket = None;
        self.candidate = None;
        self.session.accepts(id).then_some(id)
    }

    // 常规选区完整比对，原生扩展只比对预览版本。任何不一致都静默放弃。
    pub fn deliver(
        &mut self,
        (mut job, result): Reply<T, Output>,
        focused: impl FnOnce(T) -> bool,
    ) -> Option<Delivery> {
        let id = job.id;
        let at = job.triggered;
        if !self.session.accepts(id) || job.ticket.strong_count() == 0 {
            return None;
        }
        if !matches!(job.work, Work::Lookup { .. }) && !self.input.finish_read(id, Instant::now()) {
            return None;
        }
        let result = job.validate(result, || focused(job.target));
        let outcome = match (&job.work, result) {
            (Work::Preview(point), Ok(Output::Read(original))) => {
                self.candidate = Some(Candidate {
                    id,
                    target: job.target,
                    identity: job.identity,
                    point: *point,
                    original,
                });
                self.ticket = None;
                return None;
            }
            (Work::Verify(_) | Work::Hotkey, Ok(Output::Read(current))) => {
                let (selection, anchor) = if matches!(job.work, Work::Verify(_)) {
                    let Some(candidate) = self.candidate.take().filter(|candidate| {
                        candidate.id == id
                            && candidate.target == job.target
                            && (candidate.original == current
                                || (matches!(
                                    current.source,
                                    glosel_platform::SelectionSource::VsCode(_)
                                ) && candidate.original.source == current.source
                                    && candidate.original.text.is_empty()))
                    }) else {
                        self.apply(Input::Close);
                        return None;
                    };
                    if !self.input.verified(id) {
                        self.apply(Input::Close);
                        return None;
                    }
                    (current, Some(candidate.point))
                } else {
                    (current, None)
                };
                // 两种入口沿用取词编号和票据。保留入口供工作线程再次核验应用权限。
                job.work = Work::Lookup {
                    selection,
                    from_icon: anchor.is_some(),
                    submitted: Instant::now(),
                };
                if self.jobs.force_send(job).is_ok() {
                    return Some(Delivery::Querying(id, anchor));
                }
                if anchor.is_some() {
                    self.apply(Input::Close);
                    return None;
                }
                Err(SelectionError::Changed)
            }
            (Work::Preview(_) | Work::Verify(_), _) => {
                self.apply(Input::Close);
                return None;
            }
            (Work::Lookup { submitted, .. }, Ok(Output::Result(value, access))) => {
                // 含入队、工作线程和界面收取时间。取词及后续联网均在区间外。
                tracing::debug!(target: "glosel_perf", stage = "lookup_return", ?id,
                    hit=matches!(value, Lookup::Local(_)), elapsed_us=submitted.elapsed().as_micros());
                self.ticket = None;
                return Some(Delivery::Finished(id, at, access, Ok(value)));
            }
            (Work::Hotkey, Err(SelectionError::PdfConfirmation(region)))
                if job.pdf_once.is_none() =>
            {
                let Some(path) = job.identity else {
                    return Some(Delivery::Finished(
                        id,
                        at,
                        Access::LocalOnly,
                        Err(SelectionError::Denied),
                    ));
                };
                self.pdf_offer = Some(PdfOffer {
                    id,
                    target: job.target,
                    path,
                    region: region.clone(),
                });
                Err(SelectionError::PdfConfirmation(region))
            }
            (_, Err(error)) => Err(error),
            _ => Err(SelectionError::Changed),
        };
        self.ticket = None;
        Some(Delivery::Finished(id, at, Access::LocalOnly, outcome))
    }
}

#[cfg(test)]
use glosel_platform::SelectionSource;

#[cfg(test)]
mod cleanup;

#[cfg(test)]
mod upload;

#[cfg(test)]
mod queries;

#[cfg(test)]
mod permissions;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    #[test]
    fn c03_word_preview_wait_counts_queue_time_and_stops_on_cancel() {
        use std::cell::Cell;
        let word = Some(r"C:\Office\WINWORD.EXE");
        let elapsed = Cell::new(Duration::from_millis(83));
        wait_for_word_preview(
            word,
            || elapsed.get(),
            || true,
            |d| {
                assert!(d <= Duration::from_millis(15));
                elapsed.set(elapsed.get() + d);
            },
        )
        .unwrap();
        assert_eq!(elapsed.get(), Duration::from_millis(120));
        for path in [None, Some("mywinword.exe"), Some("chrome.exe")] {
            wait_for_word_preview(path, || Duration::ZERO, || true, |_| panic!()).unwrap();
        }
        wait_for_word_preview(word, || Duration::from_millis(160), || true, |_| panic!()).unwrap();
        let live = Cell::new(true);
        let cancelled = wait_for_word_preview(
            Some("D:/winword.exe"),
            || Duration::ZERO,
            || live.get(),
            |_| live.set(false),
        );
        assert!(matches!(cancelled, Err(SelectionError::Changed)));
    }

    fn snapshot(text: &str) -> SelectionSnapshot {
        SelectionSnapshot {
            text: text.to_string(),
            source: SelectionSource::Focused,
            bounds: vec![Some([1.; 8])],
        }
    }

    const POINT: Anchor = Anchor { x: -20, y: 180 };

    fn online_plan() -> LaunchPlan {
        let config = glosel_core::config::Config::parse("version=1\ntranslation.provider='google-web'\nicon.excluded_apps=['skip.exe']\n[[apps]]\npath='C:/deny.exe'\nselection='deny'").unwrap();
        crate::startup::RunMode::Resident
            .plan(Some(config))
            .unwrap()
    }

    fn visible(plan: &LaunchPlan) -> (Coordinator<u8>, Receiver<Job<u8>>, RequestId) {
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let at = Instant::now();
        let Action::Preview(id, ..) = flow.apply(Input::Release(7, POINT, at)) else {
            panic!()
        };
        let mut job = rx.try_recv().unwrap();
        let output = execute(
            &mut job,
            plan,
            Some("C:/ok.exe"),
            |mode| {
                assert!(matches!(mode, CopyMode::Off));
                Ok(snapshot("GloselAlpha"))
            },
            |_, _| panic!("预览不能查库"),
        );
        assert!(flow.deliver((job, output), |_| true).is_none());
        assert_eq!(flow.icon_target(id, at + Duration::from_millis(199)), None);
        assert_eq!(
            flow.icon_target(id, at + Duration::from_millis(200)),
            Some((7, POINT))
        );
        assert!(flow.icon_deadline().is_none());
        assert!(rx.is_empty());
        (flow, rx, id)
    }

    #[test]
    fn c03_preparing_hidden_icon_cannot_display_or_revive_a_preview() {
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let at = Instant::now();
        let Action::Preview(first, ..) = flow.apply(Input::Release(7, POINT, at)) else {
            panic!()
        };
        let old = rx.try_recv().unwrap();
        let late = at + Duration::from_millis(300);
        assert!(flow.can_prepare_icon(first, at));
        assert!(!flow.can_prepare_icon(first, at + READ_LIMIT));
        assert!(flow.icon_target(first, late).is_none());
        let Action::Preview(second, ..) = flow.apply(Input::Release(8, POINT, late)) else {
            panic!()
        };
        assert!(!flow.can_prepare_icon(first, late));
        assert!(flow.can_prepare_icon(second, late));
        assert!(
            flow.deliver((old, Ok(Output::Read(snapshot("old")))), |_| true)
                .is_none()
        );
        flow.apply(Input::Key);
        assert!(!flow.can_prepare_icon(second, late));
        assert!(flow.icon_deadline().is_none());
        let Action::Query(hotkey, ..) = flow.apply(Input::Hotkey(8, late)) else {
            panic!()
        };
        assert!(!flow.can_prepare_icon(hotkey, late));
        let (mut flow, _rx, id) = visible(&online_plan());
        assert_eq!(flow.apply(Input::Click(id, late)), Action::Verify(id, late));
        assert!(!flow.can_prepare_icon(id, late));
    }

    #[test]
    fn activated_icon_waits_for_one_matching_return_before_rechecking() {
        let plan = online_plan();
        for activated in [false, true] {
            let (mut flow, rx, id) = visible(&plan);
            let at = Instant::now();
            let click = Input::Click(id, at);
            assert_eq!(
                flow.apply_with_hide(click, || {
                    assert!(rx.is_empty());
                    activated
                }),
                Action::Verify(id, at)
            );
            assert_eq!(flow.apply_with_hide(click, || panic!()), Action::Ignore);
            if activated {
                assert!(rx.is_empty());
                assert!(flow.resume_verify(|target| target == 7));
            }
            assert!(!flow.resume_verify(|_| panic!()));
            let job = rx.try_recv().unwrap();
            assert_eq!((job.id, job.triggered), (id, at));
            assert!(matches!(job.work, Work::Verify(_)));
            assert!(
                flow.deliver((job, Ok(Output::Read(snapshot("changed")))), |_| true)
                    .is_none()
            );
            assert!(rx.is_empty());
            assert!(flow.popup_id().is_none());
        }
    }

    #[test]
    fn c03_reselection_discards_blocked_preview_and_verification_before_hotkey() {
        for stop in [Input::Away, Input::Wheel, Input::Switch, Input::Press] {
            let (tx, rx) = async_channel::bounded(1);
            let mut flow = Coordinator::new(tx);
            let start = Instant::now();
            flow.apply(Input::Release(7, POINT, start));
            let old = rx.try_recv().unwrap();
            assert_eq!(flow.apply(stop), Action::Clear);
            assert!(!old.live());

            let Action::Preview(id, ..) = flow.apply(Input::Release(7, POINT, start)) else {
                panic!()
            };
            let new = rx.try_recv().unwrap();
            let read = |text| Ok(Output::Read(snapshot(text)));
            assert!(
                flow.deliver((old, read("GloselAlpha")), |_| panic!())
                    .is_none()
            );
            assert!(flow.icon_deadline().is_none());
            flow.deliver((new, read("GloselBravo")), |_| true);
            assert_eq!(
                flow.icon_target(id, start + Duration::from_millis(199)),
                None
            );
            assert_eq!(
                flow.icon_target(id, start + Duration::from_millis(200)),
                Some((7, POINT))
            );
            flow.apply(Input::Click(id, Instant::now()));
            let verify = rx.try_recv().unwrap();
            assert_eq!(flow.apply(Input::Press), Action::Clear);
            flow.apply(Input::Hotkey(7, Instant::now()));
            assert!(!verify.live());
            assert!(
                flow.deliver((verify, read("GloselBravo")), |_| panic!())
                    .is_none()
            );
            let hotkey = rx.try_recv().unwrap();
            assert!(matches!(hotkey.work, Work::Hotkey));
            assert!(matches!(
                flow.deliver((hotkey, read("bilingual")), |_| true),
                Some(Delivery::Querying(_, None))
            ));
            let Work::Lookup {
                selection,
                from_icon: false,
                ..
            } = rx.try_recv().unwrap().work
            else {
                panic!()
            };
            assert_eq!(selection.text, "bilingual");
            assert!(rx.is_empty());
        }
    }

    #[test]
    fn unrelated_switch_cancellation_and_timeout_discard_waiting_click() {
        let plan = online_plan();
        for stop in [
            Input::Key,
            Input::Press,
            Input::Overflow,
            Input::Close,
            Input::Switch,
        ] {
            let (mut flow, rx, id) = visible(&plan);
            flow.apply_with_hide(Input::Click(id, Instant::now()), || true);
            if stop == Input::Switch {
                assert!(!flow.resume_verify(|target| target == 8));
            }
            assert_eq!(flow.apply(stop), Action::Clear);
            assert!(!flow.resume_verify(|_| true));
            assert!(rx.is_empty());
        }
        let (mut flow, rx, id) = visible(&plan);
        let at = Instant::now();
        flow.apply_with_hide(Input::Click(id, at), || true);
        assert_eq!(flow.expire(at + READ_LIMIT), None);
        assert!(!flow.resume_verify(|_| true));
        assert!(rx.is_empty());
        assert!(!flow.session.accepts(id));
    }

    #[test]
    fn verified_click_queries_once_and_uses_the_selected_service_on_miss() {
        let plan = online_plan();
        for hit in [true, false] {
            let (mut flow, rx, id) = visible(&plan);
            let click = Input::Click(id, Instant::now());
            assert!(matches!(flow.apply(click), Action::Verify(..)));
            assert_eq!(flow.apply(click), Action::Ignore);
            let mut job = rx.try_recv().unwrap();
            let output = execute(
                &mut job,
                &plan,
                Some("C:/ok.exe"),
                |mode| {
                    assert!(matches!(mode, CopyMode::Off));
                    Ok(snapshot("GloselAlpha"))
                },
                |_, _| panic!("复核时不能查库"),
            );
            assert!(matches!(flow.deliver((job, output), |_| true),
                Some(Delivery::Querying(current, Some(POINT))) if current == id));
            assert!(flow.candidate.is_none());
            assert_eq!(flow.apply(click), Action::Ignore);
            let mut calls = 0;
            let mut job = rx.try_recv().unwrap();
            let output = execute(
                &mut job,
                &plan,
                Some("C:/ok.exe"),
                |_| panic!("无需第三次取词"),
                |text, local| {
                    calls += 1;
                    assert!(!local);
                    assert_eq!(text, "GloselAlpha");
                    if hit {
                        Lookup::Local(crate::popup::sample_entry("词条"))
                    } else {
                        Lookup::Text(text)
                    }
                },
            );
            let Some(Delivery::Finished(current, _, _, Ok(value))) =
                flow.deliver((job, output), |_| true)
            else {
                panic!()
            };
            assert_eq!(current, id);
            assert_eq!(
                value,
                if hit {
                    Lookup::Local(crate::popup::sample_entry("词条"))
                } else {
                    Lookup::Text("GloselAlpha".into())
                }
            );
            assert_eq!(calls, 1);
            assert!(rx.is_empty());
        }
    }

    #[test]
    fn recheck_rejects_changed_text_bounds_source_focus_policy_and_lost_selection() {
        let plan = online_plan();
        for reason in [
            "text",
            "bounds",
            "source",
            "web_row_source",
            "focus",
            "denied",
            "excluded",
            "empty",
            "timeout",
            "protected",
        ] {
            let (mut flow, rx, id) = visible(&plan);
            let click = Instant::now();
            flow.apply(Input::Click(id, click));
            let mut job = rx.try_recv().unwrap();
            let path = match reason {
                "denied" => "C:/deny.exe",
                "excluded" => "C:/skip.exe",
                _ => "C:/ok.exe",
            };
            let output = execute(
                &mut job,
                &plan,
                Some(path),
                |mode| {
                    assert!(matches!(mode, CopyMode::Off));
                    let mut current = snapshot("GloselAlpha");
                    match reason {
                        "text" => current.text = "GloselBravo".into(),
                        "bounds" => current.bounds = vec![Some([2.; 8])],
                        "source" => current.source = SelectionSource::ParentDocument,
                        "web_row_source" => current.source = SelectionSource::WebTableRow,
                        "empty" => current.text.clear(),
                        "denied" | "excluded" => panic!("无权限时不应读取"),
                        "protected" => return Err(SelectionError::Protected),
                        _ => {}
                    }
                    Ok(current)
                },
                |_, _| panic!(),
            );
            if reason == "timeout" {
                assert_eq!(flow.expire(click + READ_LIMIT), None);
            }
            assert!(
                flow.deliver((job, output), |_| reason != "focus").is_none(),
                "{reason}"
            );
            assert!(!flow.session.accepts(id));
            assert!(flow.candidate.is_none());
            assert!(rx.is_empty());
        }
    }

    #[test]
    fn hotkey_supersedes_icon_even_while_verifying_and_skips_all_text_filters() {
        let plan = online_plan();
        for text in [
            "中文",
            "123",
            "!",
            "https://example.com",
            "foo@bar.com",
            "C:/a.txt",
        ] {
            let (mut flow, rx, old) = visible(&plan);
            flow.apply(Input::Click(old, Instant::now()));
            let late = rx.try_recv().unwrap();
            let Action::Query(id, ..) = flow.apply(Input::Hotkey(2, Instant::now())) else {
                panic!()
            };
            assert_eq!(
                flow.apply(Input::Click(old, Instant::now())),
                Action::Ignore
            );
            assert!(
                flow.deliver((late, Ok(Output::Read(snapshot("GloselAlpha")))), |_| true)
                    .is_none()
            );
            let mut job = rx.try_recv().unwrap();
            assert_eq!(job.id, id);
            let result = execute(
                &mut job,
                &plan,
                Some("C:/skip.exe"),
                |_| Ok(snapshot(text)),
                |_, _| panic!(),
            );
            assert!(matches!(flow.deliver((job, result), |_| true),
                Some(Delivery::Querying(current, None)) if current == id));
            let mut lookup = rx.try_recv().unwrap();
            assert_eq!(lookup.id, id);
            let result = execute(
                &mut lookup,
                &plan,
                Some("C:/skip.exe"),
                |_| panic!(),
                |value, local| {
                    assert!(!local);
                    assert_eq!(value, text);
                    Lookup::Text(value)
                },
            );
            assert!(matches!(
                flow.deliver((lookup, result), |_| true),
                Some(Delivery::Finished(_, _, _, Ok(Lookup::Text(_))))
            ));
            assert!(rx.is_empty());
        }
    }

    fn job(session: &mut Session, target: usize) -> (Job<usize>, Arc<()>) {
        let guard = Arc::new(());
        (
            Job {
                work: Work::Preview(Anchor { x: 0, y: 0 }),
                id: session.begin(),
                target,
                identity: None,
                pdf_once: None,
                triggered: Instant::now(),
                ticket: Arc::downgrade(&guard),
            },
            guard,
        )
    }

    #[test]
    fn c03_hotkey_finishes_before_blocked_preview_returns() {
        let (preview, pending) = async_channel::bounded(1);
        let (jobs, incoming) = async_channel::bounded(1);
        let (results, replies) = async_channel::unbounded();
        let (started, ready) = std::sync::mpsc::channel();
        let (resume, blocked) = std::sync::mpsc::channel();
        let (done, completed) = std::sync::mpsc::channel();
        let timeout = Duration::from_secs(5);
        let mut flow = Coordinator::with_queues(jobs.clone(), preview.clone());
        let out = results.clone();
        let slow = thread::spawn(move || {
            serve(
                pending,
                out,
                || panic!(),
                |job| {
                    assert!(matches!(job.work, Work::Preview(_)));
                    assert_eq!(job.target, 1);
                    started.send(()).unwrap();
                    blocked.recv_timeout(timeout).unwrap();
                    assert!(!job.live());
                    Ok(Output::Read(snapshot("bilingual")))
                },
            );
        });
        let active = thread::spawn(move || {
            serve(
                incoming,
                results,
                || panic!(),
                |job| {
                    assert_eq!(job.target, 3);
                    let output = match &job.work {
                        Work::Hotkey => Output::Read(snapshot("actioned")),
                        Work::Lookup {
                            selection,
                            from_icon: false,
                            ..
                        } => {
                            assert_eq!(selection.text, "actioned");
                            Output::Result(Lookup::Text(selection.text.clone()), Access::LocalOnly)
                        }
                        _ => panic!("主动队列不应执行旧预览"),
                    };
                    done.send(()).unwrap();
                    Ok(output)
                },
            );
        });
        flow.apply(Input::Release(1, POINT, Instant::now()));
        ready.recv_timeout(timeout).unwrap();
        flow.apply(Input::Release(2, POINT, Instant::now()));
        let Action::Query(id, ..) = flow.apply(Input::Hotkey(3, Instant::now())) else {
            panic!()
        };
        for lookup in [false, true] {
            completed.recv_timeout(timeout).unwrap();
            let reply = replies.recv_blocking().unwrap();
            let delivery = flow.deliver(reply, |target| target == 3);
            if lookup {
                assert!(
                    matches!(delivery, Some(Delivery::Finished(current, _, _, Ok(_))) if current == id)
                );
            } else {
                assert!(
                    matches!(delivery, Some(Delivery::Querying(current, None)) if current == id)
                );
            }
        }
        // 直到新查询已经交付，才允许旧调用返回。排队的第二次预览也已作废。
        preview.close();
        jobs.close();
        resume.send(()).unwrap();
        slow.join().unwrap();
        active.join().unwrap();
        assert!(replies.is_empty());
        assert_eq!(flow.popup_id(), Some(id));
        assert!(flow.icon_deadline().is_none());
    }

    #[test]
    fn burst_while_worker_blocked_only_reads_first_and_last() {
        let (tx, rx) = async_channel::bounded::<Job<usize>>(1);
        let (out, replies) = async_channel::unbounded();
        let (started, ready) = std::sync::mpsc::channel();
        let (resume, blocked) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            serve(
                rx,
                out,
                || panic!(),
                |task| {
                    started.send(task.target).unwrap();
                    if task.target == 0 {
                        blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                    Ok(Output::Read(snapshot(&format!("word-{}", task.target))))
                },
            );
        });
        let mut flow = Coordinator::new(tx.clone());
        let select = |index| Input::Release(index, Anchor { x: -1, y: 20 }, Instant::now());
        flow.apply(select(0));
        assert_eq!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
        for index in 1..=1000 {
            flow.apply(select(index));
            assert_eq!(tx.len(), 1);
        }
        tx.close();
        resume.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(ready.try_iter().collect::<Vec<_>>(), [1000]);
        let reply = replies.try_recv().unwrap();
        let id = reply.0.id;
        assert!(flow.deliver(reply, |_| true).is_none());
        let last = flow.candidate.as_ref().unwrap();
        assert_eq!(
            (last.id, last.target, last.point),
            (id, 1000, Anchor { x: -1, y: 20 })
        );
        assert_eq!(last.original.text, "word-1000");
        assert!(replies.try_recv().is_err());
        flow.apply(Input::Close);
        assert!(flow.candidate.is_none());
        assert!(!flow.session.accepts(id));
    }

    #[test]
    fn preview_never_reaches_copy_dictionary_or_network_and_hotkey_reads_afresh() {
        use crate::startup::RunMode;
        use glosel_core::config::Config;
        let config = Config::parse("version=1\ntranslation.provider='google-web'\nselection.copy_enabled=true\nicon.excluded_apps=['skip.exe']\n[[apps]]\npath='C:/classic.exe'\ncopy='edit'").unwrap();
        let plan = RunMode::Resident.plan(Some(config)).unwrap();
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let (mut reads, mut copies, mut lookups, mut network) = (0, 0, 0, 0);
        let point = Anchor { x: -1, y: 20 };
        let mut step = |flow: &mut Coordinator<u8>, path, text: &str| {
            let mut job = rx.try_recv().unwrap();
            let output = execute(
                &mut job,
                &plan,
                Some(path),
                |mode| {
                    reads += 1;
                    copies += usize::from(!matches!(mode, CopyMode::Off));
                    Ok(snapshot(text))
                },
                |text, _| {
                    lookups += 1;
                    Lookup::Text(text)
                },
            );
            if let Some(Delivery::Finished(_, _, _, Ok(Lookup::Text(value)))) =
                flow.deliver((job, output), |_| true)
            {
                assert_eq!(value, "GloselBravo");
                network += 1;
            }
            (reads, copies, lookups, network)
        };
        flow.apply(Input::Release(1, point, Instant::now()));
        assert_eq!(step(&mut flow, "C:/skip.exe", "x"), (0, 0, 0, 0));
        assert!(flow.candidate.is_none());
        for (i, text) in ["  ", "GloselAlpha"].into_iter().enumerate() {
            flow.apply(Input::Release(1, point, Instant::now()));
            assert_eq!(step(&mut flow, "C:/classic.exe", text), (i + 1, 0, 0, 0));
            assert_eq!(flow.candidate.is_some(), i == 1);
            assert!(rx.is_empty());
        }
        flow.apply(Input::Hotkey(1, Instant::now()));
        assert!(flow.candidate.is_none());
        assert_eq!(step(&mut flow, "C:/skip.exe", "GloselBravo"), (3, 0, 0, 0));
        assert_eq!(step(&mut flow, "C:/skip.exe", ""), (3, 0, 1, 1));
        assert!(rx.is_empty());
    }

    #[test]
    fn stale_results_after_timeout_overflow_focus_change_or_shutdown_cannot_restart_work() {
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let point = Anchor { x: 0, y: 0 };
        let selected = || Ok(Output::Read(snapshot("GloselAlpha")));
        for reason in [
            Input::Overflow,
            Input::Switch,
            Input::Close,
            Input::Hotkey(2, Instant::now()),
        ] {
            flow.apply(Input::Release(1, point, Instant::now()));
            let old = rx.try_recv().unwrap();
            flow.apply(reason);
            assert!(!old.live());
            assert!(flow.deliver((old, selected()), |_| true).is_none());
            assert!(flow.candidate.is_none());
        }
        let manual = rx.try_recv().unwrap();
        let id = manual.id;
        assert_eq!(flow.expire(manual.triggered + READ_LIMIT), Some(id));
        assert!(flow.deliver((manual, selected()), |_| true).is_none());
        assert!(rx.is_empty());
        for focused in [false, true] {
            flow.apply(Input::Release(1, point, Instant::now()));
            assert!(
                flow.deliver((rx.try_recv().unwrap(), selected()), |_| focused)
                    .is_none()
            );
            assert_eq!(flow.candidate.is_some(), focused);
        }
        flow.apply(Input::Hotkey(2, Instant::now()));
        assert!(matches!(
            flow.deliver((rx.try_recv().unwrap(), selected()), |_| true),
            Some(Delivery::Querying(_, None))
        ));
        let queued = rx.try_recv().unwrap();
        flow.apply(Input::Close);
        assert!(!queued.live());
        assert!(
            flow.deliver(
                (
                    queued,
                    Ok(Output::Result(
                        Lookup::Text("late".into()),
                        Access::LocalOnly
                    ))
                ),
                |_| true
            )
            .is_none()
        );
        assert!(rx.is_empty());
    }

    #[test]
    fn reject_late_success_at_delivery_but_preserve_restore_warning() {
        let mut session = Session::default();
        let (mut task, ticket) = job(&mut session, 1);
        let ok = || Ok("sample".to_owned());
        assert!(matches!(
            task.validate(ok(), || false),
            Err(SelectionError::Changed)
        ));
        task.triggered -= READ_LIMIT;
        assert!(matches!(
            task.validate(ok(), || true),
            Err(SelectionError::Changed)
        ));
        task.triggered = Instant::now();
        drop(ticket);
        assert!(matches!(
            task.validate(ok(), || true),
            Err(SelectionError::Changed)
        ));
        assert!(matches!(
            task.validate::<String>(Err(CopyError::RestoreFailed.into()), || false),
            Err(SelectionError::Copy(CopyError::RestoreFailed))
        ));
    }

    #[test]
    fn expired_and_cancelled_jobs_never_start_a_read() {
        let (tx, rx) = async_channel::bounded(2);
        let (out, replies) = async_channel::unbounded();
        let mut session = Session::default();
        let (closed, guard) = job(&mut session, 1);
        tx.force_send(closed).unwrap();
        drop(guard);
        let (mut expired, _ticket) = job(&mut session, 2);
        expired.triggered -= READ_LIMIT;
        tx.force_send(expired).unwrap();
        tx.close();
        serve::<_, String>(rx, out, || panic!(), |_| panic!("过期任务不能发起取词"));
        let (expired, result) = replies.try_recv().unwrap();
        assert_eq!(expired.target, 2);
        assert!(matches!(result, Err(SelectionError::Changed)));
        assert!(replies.try_recv().is_err());
    }
}
