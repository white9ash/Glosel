//! 常驻模式后台预开托管库。显式查询在取词线程复核版本，界面核对请求编号后才可提交给服务。
use super::dictionary_update::Managed;
use crate::startup::{LaunchPlan, Service, routing::Candidate};
use anyhow::{Result, bail};
use glosel_core::{Event, Failure, RequestId, Update};
use glosel_engine::{Dictionary, Mock};
use glosel_platform::{SelectionError, copy::CopyError};
use std::{
    cell::{LazyCell, RefCell},
    fs, io,
    path::Path,
    sync::mpsc,
    time::Duration,
};

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Lookup {
    Local(Box<glosel_core::dictionary::DictionaryEntry>),
    Text(String),
    Failed(Failure),
}

impl Lookup {
    // 词条自带原选区，只有普通翻译需要额外保留隐藏原文。
    pub(super) fn original(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

pub(super) type LocalDb = Result<Option<Dictionary>, Failure>;

// 查询结束后唯一的提交入口。词典命中、权限限制和取词失败均不创建网络任务。
pub(super) fn finish_lookup(
    session: &mut glosel_core::Session,
    id: RequestId,
    result: Result<Lookup, SelectionError>,
    service: &Service,
    handle: &tokio::runtime::Handle,
    events: &tokio::sync::mpsc::UnboundedSender<Event>,
) -> bool {
    let update = match result {
        Ok(Lookup::Failed(error)) => Update::End(Err(error)),
        Ok(Lookup::Local(entry)) => Update::Dictionary(entry),
        Ok(Lookup::Text(text)) if text.trim().is_empty() => Update::EmptySelection,
        Ok(Lookup::Text(text)) => {
            let mut online =
                |engines: Vec<Candidate>, dictionary: &Option<glosel_engine::CollinsLoopback>| {
                    let request = dictionary.clone().map(|client| (client, text.clone()));
                    session.submit_query(
                        id,
                        &text,
                        async move {
                            let (client, original) = request?;
                            client.lookup(original).await
                        },
                        (engines, Duration::from_secs(10)),
                        handle,
                        events.clone(),
                    )
                };
            match service {
                Service::Dictionary => Update::End(Err(Failure::DictionaryMiss)),
                Service::Google(engine, dictionary) => {
                    return online(vec![Candidate::Google(engine.clone())], dictionary);
                }
                Service::Ordered(candidates, dictionary) => {
                    return online(candidates.clone(), dictionary);
                }
                Service::Echo { .. } => {
                    return session.submit(
                        id,
                        &text,
                        vec![Mock::echo()],
                        Duration::from_secs(2),
                        handle,
                        events.clone(),
                    );
                }
            }
        }
        Err(SelectionError::Empty | SelectionError::Copy(CopyError::Empty)) => {
            Update::EmptySelection
        }
        Err(SelectionError::Copy(CopyError::RestoreFailed)) => {
            Update::End(Err(Failure::ClipboardRestore))
        }
        Err(reason) => {
            tracing::info!(%reason, "未提交翻译");
            Update::SelectionFailed(reason.to_string())
        }
    };
    session.submit_local(id, update, events);
    false
}

pub(super) fn local_dictionary() -> LocalDb {
    let profile =
        glosel_platform::DataProfile::current().map_err(|_| Failure::DictionaryUnavailable)?;
    let dir = profile
        .executable_dir()
        .map_err(|_| Failure::DictionaryUnavailable)?;
    open_manual(dir, !profile.is_portable())
}

#[cfg(test)]
pub(super) fn open_in(dir: &Path) -> LocalDb {
    open_manual(dir, true)
}

fn open_manual(dir: &Path, allow_development: bool) -> LocalDb {
    const FILE: &str = "ecdict-p03.sqlite";
    // 只有目录项确实不存在才当作未安装。损坏的链接和无权访问的文件也要阻止外发。
    let open = |path: &Path| match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Failure::DictionaryUnavailable),
        Ok(_) => Dictionary::open(path)
            .map(Some)
            .map_err(|_| Failure::DictionaryUnavailable),
    };
    let db = open(&dir.join(FILE))?;
    if allow_development
        && db.is_none()
        && (dir.ends_with("release") || dir.ends_with("debug"))
        && let Some(parent) = dir.parent().filter(|p| p.ends_with("target"))
    {
        return open(&parent.join("p03").join(FILE));
    }
    Ok(db)
}

#[cfg(test)]
pub(super) fn resolver(
    plan: &LaunchPlan,
    open: impl FnOnce() -> LocalDb,
) -> impl Fn(String, bool) -> Lookup {
    resolver_with_updates(plan, open, || Ok(None))
}

// 只传入本地版本信息。校验期间取词线程仍可处理预览和读取，连接只移交一次。
fn preopen(version: Managed) -> mpsc::Receiver<(Managed, LocalDb)> {
    let (tx, rx) = mpsc::channel();
    let opening = std::thread::Builder::new().name("dictionary".into()).spawn(move || {
        let start = std::time::Instant::now();
        let result = version.open();
        tracing::debug!(target: "glosel_perf", stage="database_preopen", ok=result.is_ok(), elapsed_us=start.elapsed().as_micros());
        if let Ok(db) = result {
            let _ = tx.send((version, Ok(Some(db))));
        }
    });
    if opening.is_err() {
        tracing::warn!("词库预开线程启动失败，将在查询时重试");
    }
    rx
}

pub(super) fn resolver_with_updates(
    plan: &LaunchPlan,
    open: impl FnOnce() -> LocalDb,
    installed: impl Fn() -> Result<Option<Managed>>,
) -> impl Fn(String, bool) -> Lookup {
    let seen_manifest = std::cell::Cell::new(false);
    let pending = if plan.configured() && plan.service.is_some() {
        match installed() {
            Ok(None) => None,
            result => {
                // 即使预开失败、清单随后消失，也不能降级为未安装并外发。
                seen_manifest.set(true);
                result.ok().flatten().map(preopen)
            }
        }
    } else {
        None
    };
    let managed = LazyCell::new(move || RefCell::new(pending.and_then(|rx| rx.recv().ok())));
    let db = LazyCell::new(|| {
        let db = open();
        tracing::info!(available = matches!(db, Ok(Some(_))), "本地 ECDICT");
        db
    });
    move |text, only_local| {
        if plan.service.is_none() || text.trim().is_empty() {
            return Lookup::Text(text);
        }
        // 抢在预开完成前的首查只等待同一次打开。等待后再读清单，避免采用旧版本。
        let managed = LazyCell::force(&managed);
        match installed() {
            Ok(Some(version)) => {
                seen_manifest.set(true);
                let mut slot = managed.borrow_mut();
                if !matches!(&*slot, Some((active, _)) if active == &version) {
                    *slot = None;
                    let Ok(dictionary) = version.open() else {
                        return Lookup::Failed(Failure::DictionaryUnavailable);
                    };
                    *slot = Some((version, Ok(Some(dictionary))));
                }
                let Some((version, active)) = &*slot else {
                    return Lookup::Failed(Failure::DictionaryUnavailable);
                };
                let result = lookup(active, only_local, text);
                // 查询期间文件被改写时，不能把异常造成的未命中提交给在线服务。
                if matches!(result, Lookup::Text(_)) && !version.unchanged() {
                    *slot = None;
                    return Lookup::Failed(Failure::DictionaryUnavailable);
                }
                result
            }
            Ok(None) if !seen_manifest.get() => lookup(&db, only_local, text),
            _ => {
                seen_manifest.set(true);
                *managed.borrow_mut() = None;
                Lookup::Failed(Failure::DictionaryUnavailable)
            }
        }
    }
}

// 只对词典候选去外围标点。未命中时保留原文，由会话统一去首尾空白后查服务缓存。
pub(super) fn lookup(db: &LocalDb, only_local: bool, text: String) -> Lookup {
    match db {
        Ok(Some(dictionary)) => match dictionary.lookup(&text) {
            Ok(Some(entry)) => return Lookup::Local(entry),
            Ok(None) if only_local => return Lookup::Failed(Failure::DictionaryMiss),
            Err(_) => return Lookup::Failed(Failure::DictionaryUnavailable),
            Ok(None) => {}
        },
        Ok(None) if only_local => return Lookup::Failed(Failure::DictionaryMissing),
        Ok(None) => {}
        Err(_) => return Lookup::Failed(Failure::DictionaryUnavailable),
    }
    Lookup::Text(text)
}

pub(super) fn check_dictionary() -> Result<()> {
    let db = match super::dictionary_update::installed()? {
        Some(version) => Ok(Some(version.open()?)),
        None => local_dictionary(),
    };
    validate_samples(&db)?;
    tracing::info!("本地词典检查通过，精确命中、原形和整句未命中均符合预期");
    Ok(())
}

pub(super) fn validate_samples(db: &LocalDb) -> Result<()> {
    for sample in ["BILINGUAL", "actioned", "Read at your own pace."] {
        match lookup(db, true, sample.into()) {
            Lookup::Local(entry)
                if sample == "BILINGUAL"
                    && !entry.lemmatized
                    && entry.senses.iter().any(|s| s.meaning.contains("双语")) => {}
            Lookup::Local(entry)
                if sample == "actioned" && entry.headword == "action" && entry.lemmatized => {}
            Lookup::Failed(Failure::DictionaryMiss) if sample == "Read at your own pace." => {}
            Lookup::Failed(
                error @ (Failure::DictionaryMissing | Failure::DictionaryUnavailable),
            ) => return Err(error.into()),
            _ => bail!("本地词典样例未通过"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sandbox::Sandbox, startup::RunMode};
    use glosel_core::config::Provider;

    #[tokio::test]
    async fn empty_and_failed_reads_end_the_session_without_submitting_text() {
        let mut session = glosel_core::Session::default();
        let (events, mut updates) = tokio::sync::mpsc::unbounded_channel();
        let service = Service::Echo {
            restricted_copy: false,
        };
        for (result, expected) in [
            (Ok(Lookup::Text("　\r\n".into())), Update::EmptySelection),
            (Err(SelectionError::Empty), Update::EmptySelection),
            (
                Err(SelectionError::Copy(CopyError::Empty)),
                Update::EmptySelection,
            ),
            (
                Err(SelectionError::Protected),
                Update::SelectionFailed(SelectionError::Protected.to_string()),
            ),
            (
                Err(SelectionError::Copy(CopyError::Changed)),
                Update::SelectionFailed(CopyError::Changed.to_string()),
            ),
            (
                Err(SelectionError::Copy(CopyError::RestoreFailed)),
                Update::End(Err(Failure::ClipboardRestore)),
            ),
        ] {
            let id = session.begin();
            assert!(!finish_lookup(
                &mut session,
                id,
                result,
                &service,
                &tokio::runtime::Handle::current(),
                &events
            ));
            assert_eq!(
                session.take_update(updates.try_recv().unwrap()),
                Some(expected)
            );
            assert!(!session.accepts(id));
            assert!(updates.is_empty());
            for late in [Update::Chunk("迟到".into()), Update::End(Ok(()))] {
                assert!(session.take_update(Event::local(id, late)).is_none());
            }
        }
    }

    #[test]
    fn empty_selections_and_echo_do_not_open_a_dictionary() {
        let echo = RunMode::Resident.plan(None).unwrap();
        let resolve = resolver(&echo, || panic!("回显不能读取词典"));
        assert!(matches!(resolve("running".into(), false), Lookup::Text(_)));
        let web = RunMode::Service(Provider::GoogleWeb).plan(None).unwrap();
        let resolve = resolver(&web, || panic!("空白选区不能读取词典"));
        assert!(matches!(resolve("　\r\n".into(), false), Lookup::Text(_)));
    }

    #[test]
    fn installed_but_unusable_dictionary_never_falls_through_to_the_development_path() {
        let dir = Sandbox::new();
        let release = dir.path().join("target/release");
        let dev = dir.path().join("target/p03");
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(&dev).unwrap();
        let installed = release.join("ecdict-p03.sqlite");
        assert!(matches!(open_in(&release), Ok(None)));
        rusqlite::Connection::open(dev.join("ecdict-p03.sqlite"))
            .unwrap()
            .execute_batch(
                "CREATE TABLE entries(word TEXT, phonetic TEXT, translation TEXT);
             CREATE TABLE forms(form TEXT, lemma TEXT);",
            )
            .unwrap();
        assert!(matches!(open_in(&release), Ok(Some(_))));
        fs::create_dir(installed).unwrap();
        assert!(matches!(
            open_in(&release),
            Err(Failure::DictionaryUnavailable)
        ));
    }

    #[test]
    fn absent_or_broken_dictionary_does_not_turn_offline_queries_into_uploads() {
        let unavailable = Lookup::Failed(Failure::DictionaryUnavailable);
        assert_eq!(
            lookup(&Ok(None), true, "word".into()),
            Lookup::Failed(Failure::DictionaryMissing)
        );
        assert_eq!(
            lookup(&Ok(None), false, "word".into()),
            Lookup::Text("word".into())
        );
        for local in [true, false] {
            assert_eq!(
                lookup(&Err(Failure::DictionaryUnavailable), local, "word".into()),
                unavailable
            );
        }
    }
}
