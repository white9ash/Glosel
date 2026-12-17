//! 用临时 SQLite 和真实 HTTP 适配器验证显式查询。仅模拟外部应用提供的选区。
use super::*;
use crate::{
    desktop::{
        finish_lookup,
        loopback::{Endpoints, Sample, routing},
    },
    popup::{Popup, Source},
    sandbox::Sandbox,
    startup::{RunMode, Service},
};
use glosel_core::{Event, Update, config::Config};
use rusqlite::Connection;
use std::{cell::Cell, fs, time::Duration};
use tokio::{
    runtime::Handle,
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::timeout,
};

mod collins;
mod combinations;
mod streaming;
mod submission;

const FILE: &str = "ecdict-p03.sqlite";
const PARAGRAPH: &str = "Read, please!\r\n第二行？";
const WRAPPED: &str = "“GloselUnknown!”";

pub(super) fn install(dir: &Sandbox) -> Connection {
    let db = Connection::open(dir.path().join(FILE)).unwrap();
    db.execute_batch("
        CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, phonetic TEXT, translation TEXT) WITHOUT ROWID;
        CREATE TABLE forms(form TEXT PRIMARY KEY COLLATE NOCASE, lemma TEXT) WITHOUT ROWID;
        INSERT INTO entries VALUES ('running','','跑步'), ('run','rʌn','跑');
        INSERT INTO forms VALUES ('running','run'), ('ran','run'), ('GloselUnknown',NULL);
    ").unwrap();
    db
}

fn plan(provider: &str) -> LaunchPlan {
    let config = Config::parse(&format!("version=1\ntranslation.provider='{provider}'")).unwrap();
    RunMode::Resident.plan(Some(config)).unwrap()
}

enum Expected {
    Entry(&'static str),
    Failed(Failure),
    Request(Sample, &'static str),
    Cached(&'static str),
    Paused(Failure),
}

// 同一轮连续请求共用工作队列、只读连接、会话和已装配的服务实例。
struct Queries<'a> {
    popup: Popup,
    plan: &'a LaunchPlan,
    service: Service,
    resolve: &'a dyn Fn(String, bool) -> Lookup,
    servers: &'a Endpoints,
    flow: Coordinator<u8>,
    jobs: Receiver<Job<u8>>,
}

impl<'a> Queries<'a> {
    fn new(
        plan: &'a LaunchPlan,
        servers: &'a Endpoints,
        resolve: &'a dyn Fn(String, bool) -> Lookup,
    ) -> Self {
        let (tx, jobs) = async_channel::bounded(1);
        let service = servers.assemble(plan, || Ok("fixture".into())).unwrap();
        Self {
            popup: Popup::default(),
            plan,
            service,
            resolve,
            servers,
            flow: Coordinator::new(tx),
            jobs,
        }
    }

    fn step(&mut self, text: &str) -> Option<Delivery> {
        let mut job = self.jobs.try_recv().unwrap();
        let result = execute(
            &mut job,
            self.plan,
            Some("C:/Editor.exe"),
            |mode| {
                assert!(matches!(mode, CopyMode::Off));
                Ok(SelectionSnapshot {
                    text: text.into(),
                    source: SelectionSource::Focused,
                    bounds: vec![],
                })
            },
            self.resolve,
        );
        self.flow.deliver((job, result), |_| true)
    }

    fn click(&mut self, text: &str) {
        let at = Instant::now();
        let point = Anchor { x: 3, y: 4 };
        let Action::Preview(id, ..) = self.flow.apply(Input::Release(1, point, at)) else {
            panic!()
        };
        self.popup.reset(None, Source::Echo);
        self.popup.assert_cleared();
        assert!(self.step(text).is_none());
        assert_eq!(
            self.flow.icon_target(id, at + Duration::from_millis(200)),
            Some((1, point))
        );
        let click = Input::Click(id, Instant::now());
        assert!(matches!(self.flow.apply(click), Action::Verify(..)));
        assert_eq!(self.flow.apply(click), Action::Ignore);
        assert!(
            matches!(self.step(text), Some(Delivery::Querying(current, Some(anchor))) if current == id && anchor == point)
        );
        assert_eq!(self.flow.apply(click), Action::Ignore);
        self.open_result();
    }

    fn read_hotkey(&mut self, text: &str) {
        self.flow.apply(Input::Hotkey(1, Instant::now()));
        self.open_result();
        assert!(matches!(self.step(text), Some(Delivery::Querying(_, None))));
    }

    fn open_result(&mut self) {
        let id = self.flow.popup_id().unwrap();
        self.popup.reset(Some(id), Source::from(&self.service));
        self.popup.assert_cleared();
    }

    // 和桌面循环一样，事件必须先通过会话编号检查才可改动复用的结果窗。
    fn consume(&mut self, event: Event, expected: Option<Update>) {
        let id = event.0;
        let attempt = event.attempt();
        let update = self.flow.session.take_update(event);
        assert_eq!(update, expected);
        if let Some(update) = update {
            assert_eq!(self.popup.id, Some(id));
            let end = match &update {
                Update::End(result) => Some(*result),
                _ => None,
            };
            self.popup.apply_service(&self.service, attempt, update);
            match end {
                Some(Err(error)) => self.popup.assert_failure(error),
                Some(Ok(())) => {}
                None => self.popup.assert_no_write(),
            }
        }
    }

    async fn hotkey(&mut self, text: &str, expected: Expected) {
        self.read_hotkey(text);
        self.finish(expected).await;
    }

    fn submit(&mut self) -> (RequestId, bool, UnboundedReceiver<Event>) {
        let Some(Delivery::Finished(id, _, access, result)) = self.step("") else {
            panic!("查询未完成")
        };
        self.consume(Event::local(id, Update::Reset), Some(Update::Reset));
        self.popup
            .remember_query(id, access, result.as_ref().ok().and_then(Lookup::original));
        assert!(self.jobs.is_empty());
        let (events, updates) = unbounded_channel();
        let submitted = finish_lookup(
            &mut self.flow.session,
            id,
            result,
            &self.service,
            &Handle::current(),
            &events,
        );
        // 界面还没消费首个事件时，重复的本地和在线回调都不能再取得该编号。
        for late in [
            Lookup::Text("stale".into()),
            Lookup::Local(crate::popup::sample_entry("旧词条")),
        ] {
            assert!(!finish_lookup(
                &mut self.flow.session,
                id,
                Ok(late),
                &self.service,
                &Handle::current(),
                &events
            ));
        }
        (id, submitted, updates)
    }

    async fn finish(&mut self, expected: Expected) {
        let (_, submitted, mut updates) = self.submit();
        assert_eq!(
            submitted,
            matches!(
                expected,
                Expected::Request(..) | Expected::Cached(_) | Expected::Paused(_)
            )
        );
        let visible = match &expected {
            Expected::Entry(text) => Some((Source::Dictionary, *text)),
            Expected::Request(_, text) | Expected::Cached(text) => {
                Some((Source::from(&self.service), *text))
            }
            Expected::Paused(_) | Expected::Failed(_) => None,
        };
        let check = async {
            let sequence = match expected {
                Expected::Entry(_) => {
                    let event = updates.recv().await.unwrap();
                    let Some(update @ Update::Dictionary(_)) = self.flow.session.take_update(event)
                    else {
                        panic!("应先交付结构化词条")
                    };
                    self.popup.apply(update);
                    self.popup.assert_no_write();
                    vec![Update::End(Ok(()))]
                }
                Expected::Failed(reason) => vec![Update::End(Err(reason))],
                Expected::Request(sample, translation) => {
                    assert_eq!(Some(self.servers.reply(sample).await), self.plan.service);
                    translated(translation)
                }
                Expected::Cached(translation) => translated(translation),
                Expected::Paused(reason) => vec![Update::Reset, Update::End(Err(reason))],
            };
            for update in sequence {
                let event = updates.recv().await.unwrap();
                self.consume(event, Some(update));
            }
        };
        timeout(Duration::from_secs(3), check).await.unwrap();
        assert!(updates.is_empty());
        if let Some((source, body)) = visible {
            self.popup.assert_result(source, body);
        }
        self.servers.assert_idle().await;
    }
}

fn translated(text: &str) -> Vec<Update> {
    let language = if text == "这是一支笔。" {
        "ja"
    } else {
        "en"
    };
    vec![
        Update::Reset,
        Update::Chunk(text.into()),
        Update::Language(glosel_core::speech::Language::parse(language).unwrap()),
        Update::End(Ok(())),
    ]
}

#[tokio::test]
async fn public_samples_reuse_one_popup_across_both_entries_dictionary_and_cache() {
    use Expected::*;
    let lines: Vec<_> = include_str!("../../../../../fixtures/Glosel-P032.txt")
        .lines()
        .collect();
    let [english, japanese] = lines.as_slice() else {
        panic!("公开样例应为两行")
    };
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        let dir = Sandbox::new();
        install(&dir);
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || query::open_in(dir.path()));
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.click(english);
        q.finish(Request(Sample::English, "按自己的节奏阅读。"))
            .await;
        q.popup
            .check_partial_copy("按".len(), "按自己的节奏".len(), "自己的节奏");
        q.hotkey(japanese, Request(Sample::Japanese, "这是一支笔。"))
            .await;
        q.popup
            .check_partial_copy("这是一支笔".len(), "这是".len(), "一支笔");
        q.click("running");
        q.finish(Entry("跑步")).await;
        q.hotkey(english, Cached("按自己的节奏阅读。")).await;
        q.click(japanese);
        q.finish(Cached("这是一支笔。")).await;

        let both = lines.join("\n");
        q.hotkey(
            &both,
            Request(Sample::Bilingual, "按自己的节奏阅读。📖\n这是一支笔。"),
        )
        .await;
        let start = "按自己的节奏阅读。".len();
        let end = start + "📖\n这是".len();
        for (from, to) in [(start, end), (end, start)] {
            q.popup.check_partial_copy(from, to, "📖\n这是");
        }
        let id = q.flow.popup_id().unwrap();
        assert_eq!(q.flow.apply(Input::Dismiss(id)), Action::Clear);
        q.popup.reset(None, Source::Echo);
        q.popup.assert_cleared();
        q.click(&both);
        q.finish(Cached("按自己的节奏阅读。📖\n这是一支笔。")).await;
    }
}

#[tokio::test]
async fn c07_missing_then_install_and_retry_both_entries_without_restart() {
    use crate::desktop::dictionary_update;
    let servers = Endpoints::bind().await;
    let dir = Sandbox::new();
    let source = Sandbox::new();
    let plan = plan("offline");
    let resolve = query::resolver_with_updates(
        &plan,
        || Ok(None),
        || dictionary_update::active_database(dir.path()),
    );
    let mut q = Queries::new(&plan, &servers, &resolve);
    q.hotkey("bilingual", Expected::Failed(Failure::DictionaryMissing))
        .await;
    dictionary_update::tests::package(source.path(), 1);
    dictionary_update::run_at(
        source.path().to_str().unwrap(),
        false,
        dir.path().to_owned(),
    )
    .await
    .unwrap();
    q.hotkey("bilingual", Expected::Entry("双语的1")).await;
    q.click("bilingual");
    q.finish(Expected::Entry("双语的1")).await;
}

#[tokio::test]
async fn only_explicit_queries_open_the_dictionary_and_local_hits_never_submit() {
    use Expected::*;
    let servers = Endpoints::bind().await;
    for provider in ["offline", "google-web", "google-cloud"] {
        let dir = Sandbox::new();
        install(&dir);
        let plan = plan(provider);
        let opened = Cell::new(0);
        let resolve = query::resolver(&plan, || {
            opened.set(opened.get() + 1);
            query::open_in(dir.path())
        });
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.click("running");
        assert_eq!(opened.get(), 0);
        q.finish(Entry("跑步")).await;
        q.hotkey(" “RUNNING!” ", Entry("跑步")).await;
        q.hotkey("RAN", Entry("跑")).await;
        if provider == "offline" {
            q.hotkey(PARAGRAPH, Failed(Failure::DictionaryMiss)).await;
            q.click(PARAGRAPH);
            q.finish(Failed(Failure::DictionaryMiss)).await;
        }
        assert_eq!(opened.get(), 1);
    }
}

#[tokio::test]
async fn prepared_words_use_local_spelling_and_misses_keep_the_original_selection() {
    use Expected::*;
    let servers = Endpoints::bind().await;
    let dir = Sandbox::new();
    install(&dir)
        .execute_batch(
            "INSERT INTO entries VALUES ('well-known','','知名的'), ('wellknown','','错误拼写')",
        )
        .unwrap();
    let plan = plan("google-web");
    let resolve = query::resolver(&plan, || query::open_in(dir.path()));
    let mut q = Queries::new(&plan, &servers, &resolve);
    q.click("【run-\r\nning】");
    q.finish(Entry("跑步")).await;
    q.hotkey("run\u{ad}ning", Entry("跑步")).await;
    q.hotkey("well-\nknown", Entry("知名的")).await;
    q.click(WRAPPED);
    q.finish(Request(Sample::Wrapped, "带标点")).await;
    q.hotkey(WRAPPED, Cached("带标点")).await;
}

#[tokio::test]
async fn phrase_candidates_require_a_hit_and_misses_keep_the_original_spacing() {
    use Expected::*;
    let servers = Endpoints::bind().await;
    let dir = Sandbox::new();
    // 放入不应查询的同名词条，防止把词库没有收录误判为分类正确。
    install(&dir)
        .execute_batch(
            "INSERT INTO entries VALUES
            ('take into account','','考虑到'),
            ('in the middle of nowhere','','偏远之地'),
            ('user name','','用户名'),
            ('get User Name','','获取用户名'),
            ('これはペンです。','','不应命中'),
            ('Read at your own pace.','','不应命中'),
            ('rightInTheMiddleOfNowhere','','不应命中')",
        )
        .unwrap();
    for provider in ["offline", "google-web", "google-cloud"] {
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || query::open_in(dir.path()));
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.click("take into\r\naccount");
        q.finish(Entry("考虑到")).await;
        q.hotkey("in the middle of nowhere", Entry("偏远之地"))
            .await;
        q.hotkey("user_name", Entry("用户名")).await;
        q.hotkey("getUserName", Entry("获取用户名")).await;
        q.click("unknown  phrase");
        if provider == "offline" {
            q.finish(Failed(Failure::DictionaryMiss)).await;
            q.hotkey("rightInTheMiddleOfNowhere", Failed(Failure::DictionaryMiss))
                .await;
        } else {
            q.finish(Request(Sample::UnknownPhrase, "未知短语")).await;
            q.hotkey(
                "Read at your own pace.",
                Request(Sample::English, "按自己的节奏阅读。"),
            )
            .await;
            q.hotkey(
                "これはペンです。",
                Request(Sample::Japanese, "这是一支笔。"),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn b06_six_selections_share_layout_and_copy_rules_on_both_paths() {
    use Expected::*;
    use glosel_core::dictionary::EntryKind;
    enum Layout {
        Dictionary(EntryKind),
        Translation(Sample),
    }
    use Layout::*;
    let dir = Sandbox::new();
    // 后三项故意收录，防止分类错误时仍因缺词而通过。
    install(&dir)
        .execute_batch(
            "INSERT INTO entries VALUES
            ('take into account','','考虑到'),
            ('in the middle of nowhere','','偏远之地'),
            ('right in the middle of nowhere','','错误命中'),
            ('It works','','错误命中'),
            ('これはペンです。','','错误命中')",
        )
        .unwrap();
    let lines: Vec<_> = include_str!("../../../../../fixtures/Glosel-B06.txt")
        .lines()
        .collect();
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "offline"] {
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || query::open_in(dir.path()));
        let mut q = Queries::new(&plan, &servers, &resolve);
        let cases = [
            (Dictionary(EntryKind::Word), "跑步", "跑"),
            (Dictionary(EntryKind::Phrase), "考虑到", "考虑"),
            (Dictionary(EntryKind::Phrase), "偏远之地", "之地"),
            (Translation(Sample::SixWords), "就在荒郊野外", "荒郊"),
            (Translation(Sample::ShortSentence), "它有效。", "有效"),
            (Translation(Sample::Japanese), "这是一支笔。", "一支笔"),
        ];
        assert_eq!(lines.len(), cases.len());
        for (text, (layout, body, part)) in lines.iter().zip(cases) {
            let (kind, first, second) = match layout {
                Dictionary(kind) => (Some(kind), Entry(body), Entry(body)),
                Translation(_) if provider == "offline" => (
                    None,
                    Failed(Failure::DictionaryMiss),
                    Failed(Failure::DictionaryMiss),
                ),
                Translation(sample) => (None, Request(sample, body), Cached(body)),
            };
            // finish 在成功时通过内存写入器核对完整正文，失败时禁止复制。
            let ready = !matches!(first, Failed(_));
            let start = body.find(part).unwrap();
            let end = start + part.len();
            q.click(text);
            q.finish(first).await;
            if ready {
                q.popup.assert_layout(text, kind);
                q.popup.check_partial_copy(start, end, part);
            }
            let id = q.flow.popup_id().unwrap();
            assert_eq!(q.flow.apply(Input::Dismiss(id)), Action::Clear);
            q.popup.reset(None, Source::Echo);
            q.popup.assert_cleared();
            q.hotkey(text, second).await;
            if ready {
                q.popup.assert_layout(text, kind);
                q.popup.check_partial_copy(end, start, part);
            }
        }
    }
}

#[tokio::test]
async fn online_misses_preserve_text_and_reuse_cache_only_after_dictionary_lookup() {
    use Expected::*;
    let servers = Endpoints::bind().await;
    for provider in ["google-web", "google-cloud"] {
        let dir = Sandbox::new();
        let writer = install(&dir);
        let plan = plan(provider);
        let resolve = query::resolver(&plan, || query::open_in(dir.path()));
        let mut q = Queries::new(&plan, &servers, &resolve);
        q.hotkey(WRAPPED, Request(Sample::Wrapped, "带标点")).await;
        q.hotkey("GloselUnknown", Request(Sample::Word, "词")).await;
        q.hotkey(
            &format!("　{PARAGRAPH}\t"),
            Request(Sample::Paragraph, "段落"),
        )
        .await;
        q.hotkey(PARAGRAPH, Cached("段落")).await;
        // 两个显式入口共用同一个服务实例和成功缓存。
        q.click(WRAPPED);
        q.finish(Cached("带标点")).await;
        q.hotkey(WRAPPED, Cached("带标点")).await;
        // 同一选区已有在线缓存。词条出现后必须优先返回词典，查询异常也不能退回缓存。
        writer
            .execute_batch("INSERT INTO entries VALUES ('GloselUnknown','','新词条')")
            .unwrap();
        q.hotkey(WRAPPED, Entry("新词条")).await;
        writer
            .execute_batch("UPDATE entries SET translation=x'ff' WHERE word='GloselUnknown'")
            .unwrap();
        q.hotkey(WRAPPED, Failed(Failure::DictionaryUnavailable))
            .await;
    }
}

#[tokio::test]
async fn c09_modified_managed_database_never_submits_a_false_miss() {
    use crate::desktop::dictionary_update::active_database;
    use Expected::*;
    use glosel_engine::package::Release;

    let servers = Endpoints::bind().await;
    let dir = Sandbox::new();
    let root = dir.path();
    drop(install(&dir));
    let release = Release::for_database(1, &root.join(FILE)).unwrap();
    let path = root.join(release.filename());
    fs::rename(root.join(FILE), &path).unwrap();
    fs::write(root.join("active.json"), release.encode()).unwrap();

    let plan = plan("google-web");
    let resolve = query::resolver_with_updates(&plan, || panic!(), || active_database(root));
    let mut q = Queries::new(&plan, &servers, &resolve);
    q.hotkey("running", Entry("跑步")).await;
    // 模拟安装后意外覆盖。数据库仍可读，只有内容和摘要已不符合激活清单。
    let writer = Connection::open(&path).unwrap();
    writer
        .execute_batch("DELETE FROM entries; CREATE TABLE extra(n INTEGER)")
        .unwrap();
    drop(writer);
    q.hotkey("running", Failed(Failure::DictionaryUnavailable))
        .await;
    q.click(PARAGRAPH);
    q.finish(Failed(Failure::DictionaryUnavailable)).await;
    let cold = query::resolver_with_updates(&plan, || panic!(), || active_database(root));
    let mut restarted = Queries::new(&plan, &servers, &cold);
    restarted
        .hotkey("running", Failed(Failure::DictionaryUnavailable))
        .await;
    servers.assert_idle().await;
}

#[tokio::test]
async fn missing_dictionary_allows_online_only_but_broken_files_and_query_errors_stop() {
    use Expected::*;
    let servers = Endpoints::bind().await;
    for provider in ["offline", "google-web", "google-cloud"] {
        let plan = plan(provider);
        for case in ["absent", "corrupt", "missing-table", "bad-row"] {
            let dir = Sandbox::new();
            let path = dir.path().join(FILE);
            match case {
                "absent" => {}
                "corrupt" => fs::write(&path, b"invalid sqlite").unwrap(),
                "missing-table" => install(&dir).execute_batch("DROP TABLE forms").unwrap(),
                "bad-row" => install(&dir)
                    .execute_batch("UPDATE entries SET phonetic=x'ff'")
                    .unwrap(),
                _ => unreachable!(),
            }
            let resolve = query::resolver(&plan, || query::open_in(dir.path()));
            let mut q = Queries::new(&plan, &servers, &resolve);
            if case == "absent" && provider != "offline" {
                q.click(PARAGRAPH);
                q.finish(Request(Sample::Paragraph, "段落")).await;
                q.hotkey(PARAGRAPH, Cached("段落")).await;
            } else {
                let text = if case == "bad-row" {
                    "running"
                } else {
                    PARAGRAPH
                };
                let failure = if case == "absent" {
                    Failure::DictionaryMissing
                } else {
                    Failure::DictionaryUnavailable
                };
                q.hotkey(text, Failed(failure)).await;
                q.click(text);
                q.finish(Failed(failure)).await;
            }
            assert_eq!(path.exists(), case != "absent");
        }
    }
}
