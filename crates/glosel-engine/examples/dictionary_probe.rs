//! P0-3 本地词库验收。只读固定来源的 CSV，产物在 target 下，不随程序分发。
use anyhow::{Context, Result, ensure};
use glosel_engine::build_ecdict;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::{fs, path::Path, time::Instant};

const DATABASE: &str = "target/p03/ecdict-p03.sqlite";
const CASES: &[(&str, &str)] = &[
    ("hello", "exact"),
    ("BILINGUAL", "exact"),
    ("running", "exact"),
    ("went", "exact"),
    ("state-of-the-art", "exact"),
    ("don't", "exact"),
    ("take into account", "exact"),
    ("user name", "exact"),
    ("actioned", "lemma"),
    ("get User Name", "miss"),
    ("GloselAlpha", "miss"),
];

fn build() -> Result<()> {
    let output = Path::new(DATABASE);
    ensure!(!output.exists(), "已有精简库，请直接运行 probe");
    let temp = output.with_extension(format!("{}.tmp", std::process::id()));
    fs::File::create_new(&temp)?;
    let rows = build_ecdict(Path::new("target/p03/ecdict.csv"), &temp)?;
    let db = Connection::open(&temp)?;
    let counts = db.query_row(
        "SELECT count(*),sum(phonetic<>''),sum(pos<>''),sum(exchange<>''),sum(instr(translation,char(10))>0),
          (SELECT count(*) FROM forms) FROM entries", [],
        |r| Ok([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]),
    )?;
    let [kept, phonetic, pos, exchange, multiline, forms] = counts;
    ensure!(kept == 769_031, "收录数量异常");
    drop(db);
    fs::rename(temp, output)?;
    println!(
        "rows={rows} kept={kept} phonetic={phonetic} pos={pos} exchange={exchange} multiline={multiline} forms={forms} bytes={}",
        output.metadata()?.len()
    );
    Ok(())
}

// 完整读出展示字段，输出仅保留路径和字段存在性。
#[derive(Debug)]
struct Hit {
    word: String,
    phonetic: String,
    translation: String,
    pos: String,
    exchange: String,
}

fn lookup(db: &Connection, word: &str) -> Result<(&'static str, Option<Hit>)> {
    for (route, sql) in [
        ("exact", "SELECT * FROM entries WHERE word=?"),
        (
            "lemma",
            "SELECT * FROM entries WHERE word=(SELECT lemma FROM forms WHERE form=?)",
        ),
    ] {
        let mut statement = db.prepare_cached(sql)?;
        let hit = statement
            .query_row([word], |r| {
                Ok(Hit {
                    word: r.get(0)?,
                    phonetic: r.get(1)?,
                    translation: r.get(2)?,
                    pos: r.get(3)?,
                    exchange: r.get(4)?,
                })
            })
            .optional()?;
        if hit.is_some() {
            return Ok((route, hit));
        }
    }
    Ok(("miss", None))
}

fn open() -> Result<Connection> {
    Ok(Connection::open_with_flags(
        DATABASE,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

fn probe() -> Result<()> {
    let mut out = csv::Writer::from_path("target/p03/timings.csv")?;
    out.write_record(["mode", "index", "sample", "route", "elapsed_ns"])?;
    println!("sqlite={}", rusqlite::version());
    for (mode, rounds) in [("reopen", 10), ("warm", 100)] {
        let shared = if mode == "warm" { Some(open()?) } else { None };
        if let Some(db) = &shared {
            for &(word, _) in CASES {
                lookup(db, word)?;
            }
        }
        for index in 0..rounds * CASES.len() {
            let (word, expected) = CASES[index % CASES.len()];
            let start = Instant::now();
            let fresh;
            let db = match &shared {
                Some(db) => db,
                None => {
                    fresh = open()?;
                    &fresh
                }
            };
            let (route, hit) = lookup(db, word)?;
            let ns = start.elapsed().as_nanos();
            ensure!(route == expected, "样例路径不匹配 {word} {route}");
            if let Some(hit) = hit {
                ensure!(!hit.translation.is_empty(), "缺少释义");
                if route == "exact" {
                    ensure!(hit.word.eq_ignore_ascii_case(word));
                }
                if word == "running" {
                    ensure!(hit.exchange.split('/').any(|s| s == "0:run"));
                }
                if word == "actioned" {
                    ensure!(hit.word == "action");
                }
                if word == "BILINGUAL" {
                    ensure!(hit.translation.contains("双语"));
                }
                if mode == "reopen" && index < CASES.len() {
                    println!(
                        "sample={word} phonetic={} pos={} exchange={}",
                        !hit.phonetic.is_empty(),
                        !hit.pos.is_empty(),
                        !hit.exchange.is_empty()
                    );
                }
            }
            out.serialize((mode, index, word, route, ns))?;
        }
    }
    out.flush()?;
    Ok(())
}

// Phase 2 直接测应用使用的预处理、分类和结构化查询，保留 Phase 0 的独立 SQL 与归档。
fn runtime() -> Result<()> {
    use glosel_engine::Dictionary;
    let path = Path::new(DATABASE);
    for (mode, rounds) in [("reopen", 10), ("warm", 100)] {
        let shared = if mode == "warm" {
            let db = Dictionary::open(path)?;
            for &(sample, _) in CASES {
                db.lookup(sample)?;
            }
            Some(db)
        } else {
            None
        };
        let mut times = Vec::with_capacity(rounds * CASES.len());
        for &(sample, expected) in CASES.iter().cycle().take(rounds * CASES.len()) {
            let start = Instant::now();
            let fresh;
            let db = match &shared {
                Some(db) => db,
                None => {
                    fresh = Dictionary::open(path)?;
                    &fresh
                }
            };
            let result = db.lookup(sample)?;
            times.push(start.elapsed().as_nanos());
            let valid = match (expected, result) {
                ("miss", None) => true,
                (_, Some(entry)) if entry.original == sample && !entry.senses.is_empty() => {
                    match expected {
                        "exact" => !entry.lemmatized && entry.headword.eq_ignore_ascii_case(sample),
                        "lemma" => entry.lemmatized && entry.headword == "action",
                        _ => false,
                    }
                }
                _ => false,
            };
            ensure!(valid, "样例路径不符 {sample}");
        }
        times.sort_unstable();
        let n = times.len();
        // 本探针每组固定为偶数次，中位数取中央两值均值，P95 取向上取整的秩。
        let median = (times[n / 2 - 1] + times[n / 2]) as f64 / 2.0;
        let p95 = times[(n * 95).div_ceil(100) - 1];
        println!(
            "{mode} n={n} median_ms={:.6} p95_ms={:.6}",
            median / 1e6,
            p95 as f64 / 1e6
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let cmd = std::env::args()
        .nth(1)
        .context("请选择 build、probe 或 runtime")?;
    match cmd.as_str() {
        "build" => build(),
        "probe" => probe(),
        "runtime" => runtime(),
        _ => anyhow::bail!("请选择 build、probe 或 runtime"),
    }
}
