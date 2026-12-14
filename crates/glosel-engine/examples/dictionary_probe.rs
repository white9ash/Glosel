//! P0-3 本地词库验收。只读固定来源的 CSV，产物在 target 下，不随程序分发。
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path, time::Instant};

const HASH: &str = "d1ecbdf9ee2b920afb6f430ca6b6bb9f559588cf0dff86e04bd255f9390843cc";
const FIELDS: &str =
    "word,phonetic,definition,translation,pos,collins,oxford,tag,bnc,frq,exchange,detail,audio";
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

fn import(db: &mut Connection, data: &[u8]) -> Result<usize> {
    let mut reader = csv::Reader::from_reader(data);
    ensure!(reader.headers()?.iter().eq(FIELDS.split(',')), "字段不匹配");
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE entries(
           word TEXT PRIMARY KEY COLLATE NOCASE, phonetic TEXT, translation TEXT, pos TEXT, exchange TEXT
         ) WITHOUT ROWID;
         CREATE TABLE forms(form TEXT PRIMARY KEY COLLATE NOCASE, lemma TEXT COLLATE NOCASE)
         WITHOUT ROWID;",
    )?;
    let mut total = 0;
    {
        let mut entry = tx.prepare("INSERT INTO entries VALUES(?,?,?,?,?)")?;
        // 同一变体对应多个原形时标记歧义，避免用导入顺序决定释义。
        let mut form = tx.prepare(
            "INSERT INTO forms VALUES(?,?) ON CONFLICT(form) DO UPDATE SET lemma=NULL
             WHERE forms.lemma<>excluded.lemma",
        )?;
        for row in reader.records() {
            let row = row?;
            total += 1;
            let word = row[0].trim();
            ensure!(!word.is_empty(), "空词头，记录 {total}");
            let text = row[3].trim();
            let usable = text.chars().any(|c| ('一'..='鿿').contains(&c));
            if usable {
                entry.execute([
                    word,
                    row[1].trim(),
                    &text.replace("\\n", "\n"),
                    row[4].trim(),
                    &row[10],
                ])?;
            }
            for part in row[10].split('/') {
                let Some((code, other)) = part.split_once(':') else {
                    continue;
                };
                let other = other.trim();
                if other.is_empty() || other.eq_ignore_ascii_case(word) {
                    continue;
                }
                match code {
                    "0" if !usable => {
                        form.execute([word, other])?;
                    }
                    "p" | "d" | "i" | "3" | "r" | "t" | "s" if usable => {
                        form.execute([other, word])?;
                    }
                    _ => {}
                }
            }
        }
    }
    tx.execute_batch(
        "DELETE FROM forms WHERE lemma IS NULL
           OR EXISTS(SELECT 1 FROM entries WHERE word=form)
           OR NOT EXISTS(SELECT 1 FROM entries WHERE word=lemma);",
    )?;
    tx.commit()?;
    Ok(total)
}

fn verify(data: &[u8]) -> Result<()> {
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(&mut hash, "{byte:02x}")?;
    }
    ensure!(hash == HASH, "CSV 校验失败");
    Ok(())
}

fn build() -> Result<()> {
    let data = fs::read("target/p03/ecdict.csv")?;
    verify(&data)?;
    let output = Path::new(DATABASE);
    ensure!(!output.exists(), "已有精简库，请直接运行 probe");
    let temp = output.with_extension(format!("{}.tmp", std::process::id()));
    fs::File::create_new(&temp)?;
    let mut db = Connection::open(&temp)?;
    let rows = import(&mut db, &data)?;
    db.execute_batch("VACUUM")?;
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(integrity == "ok" && rows == 770_611, "词库完整性检查失败");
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

#[cfg(test)]
mod tests {
    use super::*;

    // 仅使用手写记录，不依赖下载、真实词库或网络。
    fn fixture(rows: &[(&str, &str, &str)]) -> Result<Connection> {
        let mut data = format!("{FIELDS}\n");
        for (word, translation, exchange) in rows {
            writeln!(&mut data, "{word},,,{translation},,,,,,,{exchange},,")?;
        }
        let mut db = Connection::open_in_memory()?;
        import(&mut db, data.as_bytes())?;
        Ok(db)
    }

    #[test]
    fn prefer_exact_then_unambiguous_lemma() -> Result<()> {
        let db = fixture(&[
            ("walk", "行走", "i:walking/p:walked"),
            ("walking", "步行\\n散步", "0:walk"),
            ("walker", "行人", ""),
            ("walkers", "", "0:walker"),
        ])?;
        let (route, hit) = lookup(&db, "WALKING")?;
        assert_eq!(route, "exact");
        assert_eq!(hit.unwrap().translation, "步行\n散步");
        assert_eq!(lookup(&db, "walked")?.1.unwrap().word, "walk");
        assert_eq!(lookup(&db, "walkers")?.1.unwrap().word, "walker");
        Ok(())
    }

    #[test]
    fn ambiguous_and_missing_forms_are_misses() -> Result<()> {
        let db = fixture(&[
            ("a", "甲", "s:both"),
            ("b", "乙", "s:both"),
            ("missing", "no definition", "0:absent"),
        ])?;
        for key in ["both", "missing", "unknown", ""] {
            assert_eq!(lookup(&db, key)?.0, "miss");
        }
        Ok(())
    }

    #[test]
    fn reject_changed_source_schema_and_duplicate_keys() -> Result<()> {
        assert!(verify(b"changed").is_err());
        let mut db = Connection::open_in_memory()?;
        assert!(import(&mut db, b"changed,columns\n").is_err());
        assert!(fixture(&[("a", "甲", ""), ("A", "乙", "")]).is_err());
        Ok(())
    }
}
