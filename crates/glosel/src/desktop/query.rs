//! 常驻模式后台预开托管库。显式查询在取词线程复核版本，界面核对请求编号后才可提交给服务。
use super::dictionary_update::Managed;
use crate::startup::{LaunchPlan, Service, routing::Candidate};
use anyhow::{Result, bail};
use glosel_core::{
    Event, Failure, RequestId, Update,
    dictionary::{DictionaryEntry, EntryKind},
};
use glosel_engine::{Dictionary, Mock, ipa::IpaDictionary};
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
        Err(reason @ SelectionError::EditorUnavailable { can_launch: true }) => {
            Update::OfferEditorWindow(reason.to_string())
        }
        Err(SelectionError::PdfNoRange(_)) => Update::OfferPdfCopy,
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

fn local_ipa() -> Option<IpaDictionary> {
    let profile = glosel_platform::DataProfile::current().ok()?;
    let managed = profile.root().join("dictionaries");
    let exe = profile.executable_dir().ok()?;
    open_ipa(&managed, exe)
}

fn open_ipa(managed: &Path, exe: &Path) -> Option<IpaDictionary> {
    for dir in [managed, exe] {
        let path = dir.join(super::dictionary_update::IPA_FILE);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Ok(info) if info.is_file() => {
                if let Ok(db) = IpaDictionary::open(&path) {
                    return Some(db);
                }
            }
            _ => {}
        }
        tracing::warn!("离线音标库不可用，继续使用 ECDICT 自带音标");
        break;
    }
    None
}

// 音标库只在词典命中后按需打开。连接跨 ECDICT 更新复用，失败不改变查询结果或外发权限。
pub(super) fn desktop_resolver(plan: &LaunchPlan) -> impl Fn(String, bool) -> Lookup {
    let resolve =
        resolver_with_updates(plan, local_dictionary, super::dictionary_update::installed);
    with_ipa(resolve, local_ipa)
}

fn with_ipa(
    resolve: impl Fn(String, bool) -> Lookup,
    open: impl FnOnce() -> Option<IpaDictionary>,
) -> impl Fn(String, bool) -> Lookup {
    let ipa = LazyCell::new(open);
    move |text, only_local| {
        let mut result = resolve(text, only_local);
        if let Lookup::Local(entry) = &mut result
            && entry.kind() == EntryKind::Word
            && let Some(db) = ipa.as_ref()
            && db.supplement(entry).is_err()
        {
            tracing::warn!("音标查询失败，继续使用 ECDICT 自带音标");
        }
        result
    }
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
    let enabled = plan.service.is_some();
    let resolve = local_resolver(enabled && plan.configured(), open, installed);
    move |text, only_local| {
        if !enabled || text.trim().is_empty() {
            return Lookup::Text(text);
        }
        resolve(text, only_local)
    }
}

// 生词本没有翻译服务或后台预开需求。连接在首个单词到达时打开，后续复用并检查托管版本。
pub(super) fn saved_words() -> impl Fn(String) -> Option<Box<DictionaryEntry>> {
    let local = local_resolver(false, local_dictionary, super::dictionary_update::installed);
    let resolve = with_ipa(local, local_ipa);
    move |original| match resolve(original, true) {
        Lookup::Local(entry) if entry.kind() == EntryKind::Word => Some(entry),
        _ => None,
    }
}

fn local_resolver(
    preload: bool,
    open: impl FnOnce() -> LocalDb,
    installed: impl Fn() -> Result<Option<Managed>>,
) -> impl Fn(String, bool) -> Lookup {
    let seen_manifest = std::cell::Cell::new(false);
    let pending = if preload {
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
    if let Some(ipa) = local_ipa()
        && let Lookup::Local(mut entry) = lookup(&db, true, "bilingual".into())
    {
        let both = ipa.supplement(&mut entry).is_ok()
            && entry.phonetics.british.is_some()
            && entry.phonetics.american.is_some();
        tracing::info!(both, "离线英美音标样例检查");
    }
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

    #[test]
    fn ipa_uses_the_ecdict_headword_and_cannot_turn_a_miss_into_a_hit() -> Result<()> {
        let dir = Sandbox::new();
        let exe = dir.path();
        let managed = exe.join("dictionaries");
        fs::create_dir(&managed)?;
        rusqlite::Connection::open(exe.join("ecdict-p03.sqlite"))?.execute_batch(
            "CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT, phonetic TEXT);
             CREATE TABLE forms(form TEXT PRIMARY KEY COLLATE NOCASE, lemma TEXT);
             INSERT INTO entries VALUES('action','行动','通用');
             INSERT INTO forms VALUES('actioned','action');",
        )?;
        let file = super::super::dictionary_update::IPA_FILE;
        assert!(open_ipa(&managed, exe).is_none());
        let install = |dir: &Path, sound: &str| -> Result<()> {
            let db = rusqlite::Connection::open(dir.join(file))?;
            db.execute_batch(
                "CREATE TABLE ipa(word TEXT PRIMARY KEY COLLATE NOCASE, uk TEXT, us TEXT);
                 INSERT INTO ipa VALUES('actioned','变体','变体'),('onlyipa','缺词','缺词');",
            )?;
            db.execute("INSERT INTO ipa VALUES('ACTION',?,'美')", [sound])?;
            Ok(())
        };
        install(exe, "随附")?;
        let plan = RunMode::CheckDictionary.plan(None)?;
        let resolve = || with_ipa(resolver(&plan, || open_in(exe)), || open_ipa(&managed, exe));
        let check = |uk: Option<&str>| {
            let resolve = resolve();
            assert_eq!(
                resolve("onlyipa".into(), true),
                Lookup::Failed(Failure::DictionaryMiss)
            );
            let Lookup::Local(entry) = resolve("actioned".into(), true) else {
                panic!("应保留原形命中");
            };
            assert_eq!(entry.original, "actioned");
            assert_eq!(entry.headword, "action");
            assert_eq!(entry.definitions(), "行动");
            assert_eq!(entry.phonetics.general.as_deref(), Some("通用"));
            assert_eq!(entry.phonetics.british.as_deref(), uk);
            assert_eq!(entry.phonetics.american.as_deref(), uk.map(|_| "美"));
        };
        check(Some("随附"));
        install(&managed, "托管")?;
        check(Some("托管"));
        fs::write(managed.join(file), b"broken")?;
        check(None);
        Ok(())
    }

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
                Err(SelectionError::EditorUnavailable { can_launch: true }),
                Update::OfferEditorWindow(
                    SelectionError::EditorUnavailable { can_launch: true }.to_string(),
                ),
            ),
            (
                Err(SelectionError::EditorUnavailable { can_launch: false }),
                Update::SelectionFailed(
                    SelectionError::EditorUnavailable { can_launch: false }.to_string(),
                ),
            ),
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
