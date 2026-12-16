//! 从已核对版本的用户自备 CSV 生成本地精简库。引导、设置和开发探针共用。
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs::File, io::Read, path::Path};

/// 建库错误只区分可操作的类别，不显示路径、原始记录或 SQLite 语句。
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// 源文件无法读取。
    #[error("无法读取 ecdict.csv，请检查文件权限。")]
    Read(#[from] std::io::Error),
    /// 文件不属于支持的固定版本。
    #[error("CSV 不完整或版本不符。请从指定的 ECDICT 页面重新获取原始 ecdict.csv。")]
    Version,
    /// CSV 格式错误。
    #[error("ECDICT 数据格式错误。")]
    Csv(#[from] csv::Error),
    /// 本地数据库写入或校验失败。
    #[error("建库失败，请检查磁盘空间和写入权限。")]
    Database(#[from] rusqlite::Error),
    /// 词条数或完整性异常。
    #[error("生成的词库未通过完整性检查。")]
    Integrity,
}

type Result<T> = std::result::Result<T, BuildError>;

const HASH: &str = "d1ecbdf9ee2b920afb6f430ca6b6bb9f559588cf0dff86e04bd255f9390843cc";
const FIELDS: &str =
    "word,phonetic,definition,translation,pos,collins,oxford,tag,bnc,frq,exchange,detail,audio";

/// 读取固定版本的本地文件，在调用方独占创建的空临时文件中建库，返回源记录数。
/// 包含阻塞的文件与 SQLite 操作。调用方在后台执行，失败时负责清理临时文件。
pub fn build_ecdict(input: &Path, output: &Path) -> Result<usize> {
    const BYTES: u64 = 66_009_548;
    let file = File::open(input)?;
    if file.metadata()?.len() != BYTES {
        return Err(BuildError::Version);
    }
    // 校验和导入使用同一份有界快照，避免校验后文件被替换。
    let mut data = Vec::with_capacity(BYTES as usize + 1);
    file.take(BYTES + 1).read_to_end(&mut data)?;
    verify(&data)?;
    let mut db = Connection::open_with_flags(output, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let rows = import(&mut db, &data)?;
    drop(data);
    db.execute_batch("VACUUM")?;
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    let kept: i64 = db.query_row("SELECT count(*) FROM entries", [], |row| row.get(0))?;
    if integrity != "ok" || rows != 770_611 || kept != 769_031 {
        return Err(BuildError::Integrity);
    }
    Ok(rows)
}

fn import(db: &mut Connection, data: &[u8]) -> Result<usize> {
    let mut reader = csv::Reader::from_reader(data);
    if !reader.headers()?.iter().eq(FIELDS.split(',')) {
        return Err(BuildError::Version);
    }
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
            if word.is_empty() {
                return Err(BuildError::Version);
            }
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
        write!(&mut hash, "{byte:02x}").map_err(|_| BuildError::Integrity)?;
    }
    if hash != HASH {
        return Err(BuildError::Version);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Dictionary;
    use super::*;
    use anyhow::Result;

    // 仅使用手写记录，不依赖下载、真实词库或网络。
    fn fixture(rows: &[(&str, &str, &str)]) -> Result<Dictionary> {
        let mut data = format!("{FIELDS}\n");
        for (word, translation, exchange) in rows {
            writeln!(&mut data, "{word},,,{translation},,,,,,,{exchange},,")?;
        }
        let mut db = Connection::open_in_memory()?;
        import(&mut db, data.as_bytes())?;
        Ok(Dictionary::from_connection(db)?)
    }

    #[test]
    fn prefer_exact_then_unambiguous_lemma() -> Result<()> {
        let db = fixture(&[
            ("walk", "行走", "i:walking/p:walked"),
            ("walking", "步行\\n散步", "0:walk"),
            ("walker", "行人", ""),
            ("walkers", "", "0:walker"),
        ])?;
        let hit = db.lookup("WALKING")?.unwrap();
        assert!(!hit.lemmatized);
        assert_eq!(hit.senses[0].meaning, "步行");
        assert_eq!(hit.senses[1].meaning, "散步");
        assert_eq!(db.lookup("walked")?.unwrap().headword, "walk");
        assert_eq!(db.lookup("walkers")?.unwrap().headword, "walker");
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
            assert!(db.lookup(key)?.is_none());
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
