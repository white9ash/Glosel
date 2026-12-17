//! 独立的离线 IPA Dictionary。只为已命中的 ECDICT 单词补音标，不参与选词和服务回退。
use glosel_core::dictionary::{DictionaryEntry, DictionarySource, EntryKind};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs::File, io::Read, path::Path, time::Duration};

/// 两份音标文本的固定上游版本。保留原始 IPA 符号和多读音顺序。
pub const SOURCE: &str =
    "https://github.com/open-dict-data/ipa-dict/tree/972cd67dd5f96bc5660e28070cde26e3928abcd7/data";

/// 不在提示中显示本机路径、音标库内容或底层数据库错误。
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// 无法读取源文本。
    #[error("请在同一目录放入 en_UK.txt 和 en_US.txt 两个原文件。")]
    Read(#[from] std::io::Error),
    /// 文件不匹配支持的版本。
    #[error("音标文件不完整或版本不符，请从指定页面重新下载两个原文件。")]
    Version,
    /// 创建数据库失败。
    #[error("音标库写入或校验失败，请检查磁盘空间和目录权限。")]
    Database(#[from] rusqlite::Error),
    /// 完整性检查未通过。
    #[error("生成的音标库未通过完整性检查。")]
    Integrity,
}

/// 从固定版本的两份本地文本建库。调用方独占创建空的输出文件，在后台运行并负责发布和清理。
pub fn build(source: &Path, output: &Path) -> Result<(), ImportError> {
    let uk = verified(
        &source.join("en_UK.txt"),
        1_684_124,
        "221394caef0cf723b4f2df81a98ac33191293257b88aed5b1fb89466d3a0dc77",
    )?;
    let us = verified(
        &source.join("en_US.txt"),
        3_180_267,
        "2af6f154a5c363275f052d1f85acedef38ed185ca9745aa4314be77f6b70de67",
    )?;
    let mut db = Connection::open_with_flags(output, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    populate(&mut db, &uk, &us)?;
    let status: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if status != "ok" {
        return Err(ImportError::Integrity);
    }
    Ok(())
}

fn verified(path: &Path, size: u64, hash: &str) -> Result<String, ImportError> {
    // 摘要和导入使用同一份有界快照，不接受被编辑器改写过的文件。
    let mut bytes = Vec::with_capacity(size as usize + 1);
    File::open(path)?.take(size + 1).read_to_end(&mut bytes)?;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(&bytes) {
        write!(&mut digest, "{byte:02x}").map_err(|_| ImportError::Integrity)?;
    }
    if bytes.len() as u64 != size || digest != hash {
        return Err(ImportError::Version);
    }
    String::from_utf8(bytes).map_err(|_| ImportError::Version)
}

fn populate(db: &mut Connection, uk: &str, us: &str) -> Result<(), ImportError> {
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE ipa(
             word TEXT PRIMARY KEY COLLATE NOCASE, uk TEXT, us TEXT
         ) WITHOUT ROWID;",
    )?;
    for (data, sql) in [
        (uk, "INSERT INTO ipa(word,uk) VALUES(?,?)"),
        (
            us,
            "INSERT INTO ipa(word,us) VALUES(?,?) ON CONFLICT(word) DO UPDATE SET us=excluded.us",
        ),
    ] {
        let mut insert = tx.prepare(sql)?;
        for line in data.lines() {
            let (word, sounds) = line.split_once('\t').ok_or(ImportError::Version)?;
            // 弹窗负责加外层斜线。保留每个备选读音，不按词义猜读法。
            let ipa = sounds
                .strip_prefix('/')
                .and_then(|s| s.strip_suffix('/'))
                .ok_or(ImportError::Version)?
                .replace("/, /", ", ");
            insert.execute([word, &ipa])?;
        }
    }
    tx.commit()?;
    Ok(())
}

const LOOKUP: &str = "SELECT uk,us FROM ipa WHERE word=?";

/// 由查询工作线程持有的只读独立音标库。
pub struct IpaDictionary(Connection);

impl IpaDictionary {
    /// 统计词头数量，供后台资源检查使用。
    pub fn entry_count(&self) -> rusqlite::Result<i64> {
        self.0
            .query_row("SELECT count(*) FROM ipa", [], |row| row.get(0))
    }

    /// 只读打开并检查查询所需的字段，不创建缺失文件。
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::ZERO)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA cache_size=-256;",
        )?;
        db.prepare_cached(LOOKUP)?;
        Ok(Self(db))
    }

    /// 按实际词头补缺，任一读取错误都保留词条原状。
    pub fn supplement(&self, entry: &mut DictionaryEntry) -> rusqlite::Result<()> {
        if entry.source != DictionarySource::Ecdict || entry.kind() != EntryKind::Word {
            return Ok(());
        }
        let sounds = &mut entry.phonetics;
        if sounds.british.is_some() && sounds.american.is_some() {
            return Ok(());
        }
        let row = self
            .0
            .prepare_cached(LOOKUP)?
            .query_row([&entry.headword], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                ))
            })
            .optional()?;
        if let Some((uk, us)) = row {
            if sounds.british.is_none() {
                sounds.british = uk;
            }
            if sounds.american.is_none() {
                sounds.american = us;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::dictionary::Phonetics;

    fn sample(headword: &str) -> DictionaryEntry {
        DictionaryEntry {
            original: headword.into(),
            headword: headword.into(),
            lemmatized: false,
            source: DictionarySource::Ecdict,
            senses: Vec::new(),
            part_of_speech: None,
            phonetics: Phonetics {
                general: Some("通用".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn import_joins_accents_and_preserves_variants_and_existing_fields() -> anyhow::Result<()> {
        let mut db = Connection::open_in_memory()?;
        populate(
            &mut db,
            "read\t/riːd/\nleft\t/lɛft/\n",
            "read\t/riːd/, /rɛd/\nright\t/raɪt/\n",
        )?;
        let ipa = IpaDictionary(db);
        let mut entry = sample("READ");
        entry.phonetics.british = Some("已有".into());
        ipa.supplement(&mut entry)?;
        assert_eq!(entry.phonetics.british.as_deref(), Some("已有"));
        assert_eq!(entry.phonetics.american.as_deref(), Some("riːd, rɛd"));
        assert_eq!(entry.phonetics.general.as_deref(), Some("通用"));
        for (word, uk, us) in [
            ("left", Some("lɛft"), None),
            ("right", None, Some("raɪt")),
            ("missing", None, None),
        ] {
            let mut entry = sample(word);
            ipa.supplement(&mut entry)?;
            assert_eq!(entry.phonetics.british.as_deref(), uk);
            assert_eq!(entry.phonetics.american.as_deref(), us);
            assert_eq!(entry.phonetics.general.as_deref(), Some("通用"));
        }
        Ok(())
    }

    #[test]
    fn phrases_other_sources_and_broken_rows_never_replace_existing_data() -> anyhow::Result<()> {
        let mut db = Connection::open_in_memory()?;
        populate(&mut db, "word\t/wɜːd/\ntake off\t/teɪk ɒf/", "")?;
        db.execute("UPDATE ipa SET us=x'ff' WHERE word='word'", [])?;
        let ipa = IpaDictionary(db);
        let mut phrase = sample("take off");
        ipa.supplement(&mut phrase)?;
        assert!(phrase.phonetics.british.is_none());
        let mut entry = sample("word");
        entry.source = DictionarySource::CollinsLoopback;
        ipa.supplement(&mut entry)?;
        entry.source = DictionarySource::Ecdict;
        assert!(ipa.supplement(&mut entry).is_err());
        assert!(entry.phonetics.british.is_none());
        assert_eq!(entry.phonetics.general.as_deref(), Some("通用"));
        Ok(())
    }
}
