//! 仅用 IPv4 回环验证外发边界。常规测试用内存剪贴板，桌面专项需另行授权。
use super::*;
use crate::{
    desktop::{
        finish_lookup,
        loopback::{Endpoints, Sample},
        query::lookup as lookup_dictionary,
    },
    startup::RunMode,
};
use glosel_core::{Update, config::Config};
use glosel_platform::copy::{Clipboard, CopyPolicy, CopyResult};
use std::time::Duration;
use tokio::{runtime::Handle, sync::mpsc::unbounded_channel, time::timeout};

const TEXT: &str = " GloselAlpha\nGloselBravo ";
const EDGE: &str = "C:/msedge.exe";
const EDIT: &str = "C:/classic.exe";

fn plan(provider: &str, allow: bool) -> LaunchPlan {
    let mut file = format!(
        "version=1\ntranslation.provider='{provider}'\nselection.copy_enabled=true\nicon.excluded_apps=['classic.exe']\n"
    );
    for (path, adapter) in [(EDGE, "edge-pdf"), (EDIT, "edit")] {
        file.push_str(&format!(
            "[[apps]]\npath='{path}'\ncopy='{adapter}'\nallow_copy_upload={allow}\n"
        ));
    }
    file.push_str("[[apps]]\npath='C:/private.exe'\nselection='deny'");
    RunMode::Resident
        .plan(Some(Config::parse(&file).unwrap()))
        .unwrap()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Miss,
    Hit,
    MissingDb,
    BrokenDb,
    Uia,
    Protected,
    Blank,
    NoRange,
    Unsafe,
    CopyTimeout,
    UnchangedSequence,
    ReadFailed,
    CopiedBlank,
    Race,
    RestoreFailed,
    Late,
    Close,
    Replace,
    Timeout,
    Switch,
}

struct Memory {
    text: &'static str,
    case: Case,
    copies: usize,
    restores: usize,
}

impl Clipboard for Memory {
    type Snapshot = ();
    fn is_current(&self) -> bool {
        true
    }
    fn snapshot(&mut self) -> Result<(u32, ()), CopyError> {
        if self.case == Case::Unsafe {
            return Err(CopyError::UnsafeSnapshot);
        }
        Ok((10, ()))
    }
    fn copy_selection(&mut self, original: u32) -> Result<CopyResult, CopyError> {
        assert_eq!(original, 10);
        self.copies += 1;
        // 区分复制未观察到写入、误读旧值和已确认写入后取不到有效文本。
        // Timeout 则是在成功恢复后，让整个取词请求过期。
        let text = match self.case {
            Case::Late => return Err(CopyError::RestoreFailed),
            Case::CopyTimeout => return Err(CopyError::Empty),
            Case::UnchangedSequence => {
                return Ok(CopyResult {
                    sequence: original,
                    text: Ok("GloselOldSample".into()),
                });
            }
            Case::ReadFailed => Err(CopyError::Unavailable),
            Case::CopiedBlank => Ok("　\r\n".into()),
            _ => Ok(self.text.into()),
        };
        Ok(CopyResult { sequence: 11, text })
    }
    fn restore_if_current(&mut self, copied: u32, _: ()) -> Result<(), CopyError> {
        assert_eq!(copied, 11);
        self.restores += 1;
        match self.case {
            Case::Race => Err(CopyError::Changed),
            Case::RestoreFailed => Err(CopyError::RestoreFailed),
            _ => Ok(()),
        }
    }
}

impl Memory {
    fn read(&mut self, mode: &CopyMode) -> Result<SelectionSnapshot, SelectionError> {
        use SelectionSource::*;
        let snapshot = |text, source| SelectionSnapshot {
            text,
            source,
            bounds: vec![],
        };
        match self.case {
            Case::Uia => return Ok(snapshot(TEXT.into(), Focused)),
            Case::Protected => return Err(SelectionError::Protected),
            Case::Blank => return Ok(snapshot("　\r\n".into(), Focused)),
            _ => {}
        }
        let (failure, source) = match mode {
            CopyMode::EdgePdfOnce(region) => (
                SelectionError::PdfConfirmation(region.clone()),
                if region.has_ranges() {
                    EdgePdfCopy
                } else {
                    EdgePdfNoRangeCopy
                },
            ),
            CopyMode::EdgePdf { .. } => (
                SelectionError::PdfUnavailable,
                if self.case == Case::NoRange {
                    EdgePdfNoRangeCopy
                } else {
                    EdgePdfCopy
                },
            ),
            CopyMode::Edit(_) => (SelectionError::Unsupported, EditCopy),
            CopyMode::Off => return Err(SelectionError::Unsupported),
        };
        let text = CopyPolicy {
            enabled: true,
            app_allowed: true,
        }
        .fallback_for(mode, &failure, self)?;
        Ok(snapshot(text, source))
    }
}

impl Endpoints {
    async fn count(&self, plan: &LaunchPlan, path: &str, case: Case) -> (usize, usize, usize) {
        let mut memory = Memory {
            text: TEXT,
            case,
            copies: 0,
            restores: 0,
        };
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let at = Instant::now();
        flow.apply(Input::Hotkey(1, at));
        let mut job = rx.try_recv().unwrap();
        let result = execute(
            &mut job,
            plan,
            Some(path),
            |mode| memory.read(mode),
            |_, _| panic!(),
        );
        if case == Case::Timeout {
            flow.expire(at + READ_LIMIT);
        }
        let mut delivery = flow.deliver((job, result), |_| true);
        if matches!(
            case,
            Case::CopyTimeout | Case::UnchangedSequence | Case::ReadFailed | Case::CopiedBlank
        ) {
            assert!(rx.is_empty(), "{case:?} 不应排队查库");
            assert!(matches!(
                delivery,
                Some(Delivery::Finished(
                    _,
                    _,
                    Access::LocalOnly,
                    Err(SelectionError::Copy(_))
                ))
            ));
        }
        if let Ok(mut lookup) = rx.try_recv() {
            let result = execute(
                &mut lookup,
                plan,
                Some(path),
                |_| panic!(),
                |text, local| match case {
                    Case::Hit => Lookup::Local(crate::popup::sample_entry("词条")),
                    Case::MissingDb => lookup_dictionary(&Ok(None), local, text),
                    Case::BrokenDb => {
                        lookup_dictionary(&Err(Failure::DictionaryUnavailable), local, text)
                    }
                    _ if local => Lookup::Failed(Failure::DictionaryMiss),
                    _ => Lookup::Text(text),
                },
            );
            match case {
                Case::Close => {
                    flow.apply(Input::Close);
                }
                Case::Replace => {
                    flow.apply(Input::Hotkey(2, Instant::now()));
                }
                Case::Switch => {
                    flow.apply(Input::Switch);
                }
                _ => {}
            }
            delivery = flow.deliver((lookup, result), |_| true);
        }
        let service = self.assemble(plan, || Ok("fixture".into())).unwrap();
        let (events, mut updates) = unbounded_channel();
        let mut requests = 0;
        if let Some(Delivery::Finished(id, _, _, result)) = delivery {
            let submit = |session: &mut Session, value| {
                finish_lookup(session, id, value, &service, &Handle::current(), &events)
            };
            if submit(&mut flow.session, result) {
                assert!(!submit(&mut flow.session, Ok(Lookup::Text(TEXT.into()))));
                timeout(Duration::from_secs(3), async {
                    let actual = self.reply(Sample::Selection).await;
                    requests += 1;
                    assert_eq!(Some(actual), plan.service);
                    for expected in [
                        Update::Reset,
                        Update::Chunk("ok".into()),
                        Update::Language(glosel_core::speech::Language::parse("en").unwrap()),
                        Update::End(Ok(())),
                    ] {
                        let event = updates.recv().await.unwrap();
                        assert!(flow.session.take_update(event) == Some(expected));
                    }
                })
                .await
                .unwrap();
            } else {
                let update = flow.session.take_update(updates.try_recv().unwrap());
                match case {
                    Case::Hit => assert!(matches!(update, Some(Update::Dictionary(_)))),
                    Case::MissingDb => {
                        assert_eq!(update, Some(Update::End(Err(Failure::DictionaryMissing))))
                    }
                    Case::BrokenDb => {
                        assert_eq!(
                            update,
                            Some(Update::End(Err(Failure::DictionaryUnavailable)))
                        )
                    }
                    Case::Late | Case::RestoreFailed => {
                        assert_eq!(update, Some(Update::End(Err(Failure::ClipboardRestore))))
                    }
                    Case::CopyTimeout | Case::CopiedBlank => {
                        assert_eq!(update, Some(Update::EmptySelection))
                    }
                    Case::UnchangedSequence | Case::ReadFailed => {
                        assert!(matches!(update, Some(Update::SelectionFailed(_))))
                    }
                    Case::NoRange | Case::Miss if memory.copies == 1 => {
                        assert_eq!(update, Some(Update::End(Err(Failure::CopyLocalOnly))))
                    }
                    _ => {}
                }
            }
        }
        self.assert_idle().await;
        (memory.copies, memory.restores, requests)
    }
}

fn offer_pdf(
    flow: &mut Coordinator<u32>,
    rx: &Receiver<Job<u32>>,
    plan: &LaunchPlan,
) -> (RequestId, SelectionError) {
    offer_selection(
        flow,
        rx,
        plan,
        PdfSelection::new(vec![4, 2], &[], "").unwrap(),
    )
}

fn offer_selection(
    flow: &mut Coordinator<u32>,
    rx: &Receiver<Job<u32>>,
    plan: &LaunchPlan,
    selection: PdfSelection,
) -> (RequestId, SelectionError) {
    flow.apply(Input::Hotkey(1, Instant::now()));
    let mut job = rx.try_recv().unwrap();
    let result = execute(
        &mut job,
        plan,
        Some(EDGE),
        |mode| {
            assert!(matches!(mode, CopyMode::Off));
            Err(SelectionError::PdfConfirmation(selection))
        },
        |_, _| panic!("授权前不能查库"),
    );
    let Some(Delivery::Finished(id, _, Access::LocalOnly, Err(reason))) =
        flow.deliver((job, result), |_| true)
    else {
        panic!("应只显示本地提示")
    };
    assert!(rx.is_empty());
    (id, reason)
}

#[tokio::test]
async fn c05_pdf_once_requires_a_click_and_never_falls_through_to_translation() {
    let servers = Endpoints::bind().await;
    let plan = RunMode::Resident
        .plan(Some(
            Config::parse("version=1\ntranslation.provider='google-web'").unwrap(),
        ))
        .unwrap();
    let service = servers.assemble(&plan, || Ok("fixture".into())).unwrap();
    let (events, mut updates) = unbounded_channel();
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    // 只模拟 Edge 和剪贴板。用真实 SQLite 检查取词、断行处理和原文保留。
    let dir = crate::sandbox::Sandbox::new();
    queries::install(&dir).execute_batch(
        "INSERT INTO entries VALUES ('GloselBravo','','末词'), ('take into account','','考虑');"
    ).unwrap();
    let db = query::open_in(dir.path());
    for (selection, copied, headword) in [
        (
            PdfSelection::new(vec![4, 2], &[], "").unwrap(),
            "GloselBravo",
            "GloselBravo",
        ),
        (
            PdfSelection::new(vec![4, 2], &[(1, [1.; 8])], "unning").unwrap(),
            "running",
            "running",
        ),
        (
            PdfSelection::new(
                vec![4, 2],
                &[(2, [1., 1., 10., 8., 1., 11., 12., 8.])],
                "take into\r\naccoun",
            )
            .unwrap(),
            "take into\r\naccount",
            "take into account",
        ),
    ] {
        for case in [
            Case::Hit,
            Case::Miss,
            Case::Race,
            Case::Unsafe,
            Case::RestoreFailed,
        ] {
            let (id, reason) = offer_selection(&mut flow, &rx, &plan, selection.clone());
            assert!(!finish_lookup(
                &mut flow.session,
                id,
                Err(reason),
                &service,
                &Handle::current(),
                &events
            ));
            assert_eq!(
                flow.session.take_update(updates.try_recv().unwrap()),
                Some(Update::OfferPdfCopy)
            );
            let click = Input::Hotkey(1, Instant::now());
            assert!(matches!(
                flow.apply_command(click, Some(id), || false),
                Action::Query(..)
            ));
            assert!(matches!(
                flow.apply_command(click, Some(id), || false),
                Action::Ignore
            ));
            let mut job = rx.try_recv().unwrap();
            let mut memory = Memory {
                text: if case == Case::Hit { copied } else { TEXT },
                case,
                copies: 0,
                restores: 0,
            };
            let result = execute(
                &mut job,
                &plan,
                Some(EDGE),
                |mode| {
                    assert!(matches!(mode, CopyMode::EdgePdfOnce(region) if region == &selection));
                    memory.read(mode)
                },
                |_, _| panic!(),
            );
            let mut delivery = flow.deliver((job, result), |_| true);
            if matches!(case, Case::Miss | Case::Hit) {
                assert!(matches!(delivery, Some(Delivery::Querying(..))));
                let mut lookup = rx.try_recv().unwrap();
                let result = execute(
                    &mut lookup,
                    &plan,
                    Some(EDGE),
                    |_| panic!(),
                    |text, local| {
                        assert!(local);
                        assert_eq!(text, memory.text);
                        lookup_dictionary(&db, local, text)
                    },
                );
                delivery = flow.deliver((lookup, result), |_| true);
            }
            assert!(rx.is_empty());
            let Some(Delivery::Finished(next, _, Access::LocalOnly, result)) = delivery else {
                panic!()
            };
            assert_ne!(id, next);
            assert_eq!(
                (memory.copies, memory.restores),
                if case == Case::Unsafe { (0, 0) } else { (1, 1) }
            );
            assert!(!finish_lookup(
                &mut flow.session,
                next,
                result,
                &service,
                &Handle::current(),
                &events
            ));
            let update = flow
                .session
                .take_update(updates.try_recv().unwrap())
                .unwrap();
            match case {
                Case::Hit => {
                    assert!(matches!(update, Update::Dictionary(entry)
                        if entry.original == copied && entry.headword == headword));
                    assert_eq!(
                        flow.session.take_update(updates.try_recv().unwrap()),
                        Some(Update::End(Ok(())))
                    );
                }
                Case::Miss => assert_eq!(update, Update::End(Err(Failure::CopyLocalOnly))),
                Case::RestoreFailed => {
                    assert_eq!(update, Update::End(Err(Failure::ClipboardRestore)))
                }
                _ => assert!(matches!(update, Update::SelectionFailed(_))),
            }
            assert!(updates.is_empty());
        }
    }
    servers.assert_idle().await;
}

#[test]
fn c05_pdf_offer_cannot_override_a_rule_or_follow_a_different_target() {
    let config = |extra: &str| {
        RunMode::Resident
            .plan(Some(
                Config::parse(&format!(
                    "version=1\ntranslation.provider='offline'\n{extra}"
                ))
                .unwrap(),
            ))
            .unwrap()
    };
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    for rule in ["selection='deny'", "copy='off'"] {
        let plan = config(&format!("[[apps]]\npath='C:/MSEDGE.EXE'\n{rule}"));
        let (id, error) = offer_pdf(&mut flow, &rx, &plan);
        assert!(matches!(
            error,
            SelectionError::PdfUnavailable | SelectionError::Denied
        ));
        assert!(matches!(
            flow.apply_command(Input::Hotkey(1, Instant::now()), Some(id), || false),
            Action::Ignore
        ));
    }
    let plan = config("");
    let (id, _) = offer_pdf(&mut flow, &rx, &plan);
    assert!(matches!(
        flow.apply_command(Input::Hotkey(2, Instant::now()), Some(id), || false),
        Action::Clear
    ));
    let (id, _) = offer_pdf(&mut flow, &rx, &plan);
    flow.apply(Input::Close);
    assert!(matches!(
        flow.apply_command(Input::Hotkey(1, Instant::now()), Some(id), || false),
        Action::Ignore
    ));
    let (id, _) = offer_pdf(&mut flow, &rx, &plan);
    flow.apply_command(Input::Hotkey(1, Instant::now()), Some(id), || false);
    let mut job = rx.try_recv().unwrap();
    let result = execute(
        &mut job,
        &plan,
        Some("D:/msedge.exe"),
        |_| panic!(),
        |_, _| panic!(),
    );
    assert!(matches!(result, Err(SelectionError::Changed)));
}

pub(super) async fn check_restricted_copy(servers: &Endpoints, plan: &LaunchPlan) {
    for case in [
        Case::Miss,
        Case::Hit,
        Case::BrokenDb,
        Case::RestoreFailed,
        Case::Switch,
    ] {
        assert_eq!(servers.count(plan, EDIT, case).await, (1, 1, 0));
    }
}

// 与平台的 classic_edit_hotkey 配对。父进程核对公开标记、序号、复制次数及恢复后的选区。
#[tokio::test]
#[ignore = "需先授权覆盖剪贴板，启动 classic_edit_hotkey 并指定样例程序完整路径"]
async fn c05_desktop_edit_local_only() {
    let path = std::env::var("GLOSEL_C05_EDIT").expect("缺少测试程序完整路径");
    let file = std::path::Path::new(&path);
    assert!(file.is_absolute() && file.extension().is_some_and(|ext| ext == "exe"));
    let hash = file
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("native_selection-"))
        .expect("只允许平台测试程序");
    assert!(hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()));

    let servers = Endpoints::bind().await;
    // 用合成数据确认同一回环端点确实能收到请求，真实选区只允许本地使用。
    assert_eq!(
        servers
            .count(&plan("google-web", true), EDIT, Case::Miss)
            .await,
        (1, 1, 1)
    );
    let config = Config::parse(&format!(
        "version=1\ntranslation.provider='google-web'\nselection.copy_enabled=true\n\
         [[apps]]\npath={path:?}\nselection='uia'\ncopy='edit'\nallow_copy_upload=false"
    ))
    .unwrap();
    let enabled = RunMode::Resident.plan(Some(config)).unwrap();
    let disabled = RunMode::Resident
        .plan(Some(Config::parse("version=1").unwrap()))
        .unwrap();
    println!("READY 请在 10 秒内切回 Glosel UIA，保留底部两行选区");
    tokio::time::sleep(Duration::from_secs(10)).await;
    let target = Foreground::capture();
    assert!(
        target.app_path().as_deref() == Some(path.as_str()),
        "请激活测试窗口"
    );
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    let read = |plan: &LaunchPlan| {
        let mut job = rx.try_recv().unwrap();
        let result = process(&mut job, plan, false, |_| {}, |_, _| panic!("不应提前查库"));
        (job, result)
    };
    flow.apply(Input::Hotkey(target, Instant::now()));
    let off = read(&disabled);
    assert!(matches!(off.1, Err(SelectionError::Unsupported)));
    assert!(matches!(
        flow.deliver(off, Foreground::is_current),
        Some(Delivery::Finished(
            _,
            _,
            Access::LocalOnly,
            Err(SelectionError::Unsupported)
        ))
    ));
    assert!(rx.is_empty());
    flow.apply(Input::Release(
        target,
        Anchor { x: 0, y: 0 },
        Instant::now(),
    ));
    let preview = read(&enabled);
    assert!(matches!(preview.1, Err(SelectionError::Unsupported)));
    assert!(flow.deliver(preview, Foreground::is_current).is_none());
    assert!(rx.is_empty());

    flow.apply(Input::Hotkey(target, Instant::now()));
    let selected = read(&enabled);
    assert!(matches!(&selected.1, Ok(Output::Read(s))
        if s.source == SelectionSource::EditCopy && s.text == "GloselAlpha\r\nGloselBravo"));
    assert!(matches!(
        flow.deliver(selected, Foreground::is_current),
        Some(Delivery::Querying(..))
    ));
    let mut lookup = rx.try_recv().unwrap();
    let result = process(
        &mut lookup,
        &enabled,
        false,
        |_| {},
        |_, local| {
            assert!(local);
            Lookup::Failed(Failure::DictionaryMiss)
        },
    );
    let Some(Delivery::Finished(id, _, Access::LocalOnly, result)) =
        flow.deliver((lookup, result), Foreground::is_current)
    else {
        panic!("未获得仅本地结果");
    };
    let service = servers.assemble(&enabled, || panic!()).unwrap();
    let (tx, mut updates) = unbounded_channel();
    assert!(!finish_lookup(
        &mut flow.session,
        id,
        result,
        &service,
        &Handle::current(),
        &tx
    ));
    assert_eq!(
        flow.session.take_update(updates.try_recv().unwrap()),
        Some(Update::End(Err(Failure::CopyLocalOnly)))
    );
    servers.assert_idle().await;
    println!("PASS disabled=blocked preview=blocked source=EditCopy local_only=true requests=0");
}

#[tokio::test]
async fn b10_ordered_services_do_not_expand_copy_upload_permissions() {
    use crate::desktop::loopback::routing;
    let ai = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let servers = Endpoints::bind().await;
    for order in ["'a','google-web'", "'google-cloud','a'"] {
        let config = routing::settings(
            &ai,
            &format!(
                "order=[{order}]\nallow_fallback=true\n[selection]\ncopy_enabled=true\n[[apps]]\npath='{EDIT}'\ncopy='edit'\nallow_copy_upload=false"
            ),
        );
        let plan = RunMode::Resident.plan(Some(config)).unwrap();
        assert!(plan.ordered_config().is_some());
        check_restricted_copy(&servers, &plan).await;
        routing::idle(&ai).await;
    }
}

#[tokio::test]
async fn upload_counts_by_source_permission_and_provider() {
    use Case::*;
    let servers = Endpoints::bind().await;
    for provider in ["offline", "google-web", "google-cloud"] {
        for allow in [false, true] {
            let plan = plan(provider, allow);
            let online = provider != "offline";
            for path in [EDIT, EDGE] {
                assert_eq!(
                    servers.count(&plan, path, Miss).await,
                    (1, 1, usize::from(online && allow))
                );
                assert_eq!(servers.count(&plan, path, Hit).await, (1, 1, 0));
                assert_eq!(
                    servers.count(&plan, path, MissingDb).await,
                    (1, 1, usize::from(online && allow))
                );
                assert_eq!(servers.count(&plan, path, BrokenDb).await, (1, 1, 0));
                assert_eq!(
                    servers.count(&plan, path, Uia).await,
                    (0, 0, usize::from(online))
                );
            }
            assert_eq!(servers.count(&plan, EDGE, NoRange).await, (1, 1, 0));
        }
    }
}

#[tokio::test]
async fn c05_unusable_copy_never_reaches_lookup_or_service_even_with_upload_enabled() {
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        let plan = plan(provider, true);
        for path in [EDIT, EDGE] {
            // 同一授权和服务先验证成功对照，避免因服务不可用而误判零请求。
            assert_eq!(servers.count(&plan, path, Case::Miss).await, (1, 1, 1));
            for (case, restores) in [
                (Case::CopyTimeout, 0),
                (Case::UnchangedSequence, 0),
                (Case::ReadFailed, 1),
                (Case::CopiedBlank, 1),
            ] {
                assert_eq!(
                    servers.count(&plan, path, case).await,
                    (1, restores, 0),
                    "{provider} {path} {case:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn blocked_unsafe_or_stale_selection_never_reaches_either_service() {
    use Case::*;
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        for allow in [false, true] {
            let plan = plan(provider, allow);
            for path in ["D:/classic.exe", "C:/private.exe"] {
                assert_eq!(servers.count(&plan, path, Miss).await, (0, 0, 0));
            }
            assert_eq!(servers.count(&plan, "C:/private.exe", Uia).await, (0, 0, 0));
            for path in [EDIT, EDGE] {
                for case in [Protected, Blank, Unsafe] {
                    assert_eq!(servers.count(&plan, path, case).await, (0, 0, 0));
                }
                assert_eq!(servers.count(&plan, path, Late).await, (1, 0, 0));
                for case in [Race, RestoreFailed, Close, Replace, Timeout, Switch] {
                    assert_eq!(
                        servers.count(&plan, path, case).await,
                        (1, 1, 0),
                        "{case:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn disabling_copy_or_using_a_service_flag_never_disables_uia_or_grants_copy() {
    let servers = Endpoints::bind().await;
    for mode in [
        RunMode::Resident,
        RunMode::Service(Provider::GoogleWeb),
        RunMode::Service(Provider::GoogleCloud),
    ] {
        let mut config =
            "version=1\nicon.enabled=false\ntranslation.provider='google-web'\n".to_owned();
        if !matches!(mode, RunMode::Resident) {
            config.push_str("selection.copy_enabled=true\n[[apps]]\npath='C:/classic.exe'\ncopy='edit'\nallow_copy_upload=true\n");
        }
        config.push_str("[[apps]]\npath='C:/private.exe'\nselection='deny'");
        let plan = mode.plan(Some(Config::parse(&config).unwrap())).unwrap();
        assert_eq!(servers.count(&plan, EDIT, Case::Miss).await, (0, 0, 0));
        assert_eq!(servers.count(&plan, EDIT, Case::Uia).await, (0, 0, 1));
        assert_eq!(
            servers.count(&plan, "C:/private.exe", Case::Uia).await,
            (0, 0, 0)
        );
    }
}
