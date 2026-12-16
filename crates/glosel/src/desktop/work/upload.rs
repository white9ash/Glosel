//! 内存剪贴板和仅监听 IPv4 回环的 HTTP 服务验证外发边界。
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
const CODE: &str = "C:/Code.exe";
const EDGE: &str = "C:/msedge.exe";
const EDIT: &str = "C:/classic.exe";
const INSIDERS: &str = "C:/Code - Insiders.exe";

fn plan(provider: &str, allow: bool) -> LaunchPlan {
    let mut file = format!(
        "version=1\ntranslation.provider='{provider}'\nselection.copy_enabled=true\nicon.excluded_apps=['Code.exe']\n"
    );
    for (path, adapter) in [
        (CODE, "vscode"),
        (INSIDERS, "vscode"),
        (EDGE, "edge-pdf"),
        (EDIT, "edit"),
    ] {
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
            _ => Ok(TEXT.into()),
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
            CopyMode::VsCode => (SelectionError::Empty, VsCodeCopy),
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

pub(super) async fn check_restricted_copy(servers: &Endpoints, plan: &LaunchPlan) {
    for case in [
        Case::Miss,
        Case::Hit,
        Case::BrokenDb,
        Case::RestoreFailed,
        Case::Switch,
    ] {
        assert_eq!(servers.count(plan, CODE, case).await, (1, 1, 0));
    }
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
                "order=[{order}]\nallow_fallback=true\n[selection]\ncopy_enabled=true\n[[apps]]\npath='{CODE}'\ncopy='vscode'\nallow_copy_upload=false"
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
            for path in [CODE, EDIT, EDGE] {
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
            assert_eq!(servers.count(&plan, INSIDERS, Miss).await, (1, 1, 0));
        }
    }
}

#[tokio::test]
async fn c05_unusable_copy_never_reaches_lookup_or_service_even_with_upload_enabled() {
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        let plan = plan(provider, true);
        for path in [CODE, EDIT, EDGE] {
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
            for path in ["D:/Code.exe", "C:/private.exe"] {
                assert_eq!(servers.count(&plan, path, Miss).await, (0, 0, 0));
            }
            assert_eq!(servers.count(&plan, "C:/private.exe", Uia).await, (0, 0, 0));
            for path in [CODE, EDIT, EDGE] {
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
            config.push_str("selection.copy_enabled=true\n[[apps]]\npath='C:/Code.exe'\ncopy='vscode'\nallow_copy_upload=true\n");
        }
        config.push_str("[[apps]]\npath='C:/private.exe'\nselection='deny'");
        let plan = mode.plan(Some(Config::parse(&config).unwrap())).unwrap();
        assert_eq!(servers.count(&plan, CODE, Case::Miss).await, (0, 0, 0));
        assert_eq!(servers.count(&plan, CODE, Case::Uia).await, (0, 0, 1));
        assert_eq!(
            servers.count(&plan, "C:/private.exe", Case::Uia).await,
            (0, 0, 0)
        );
    }
}
