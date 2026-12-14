//! 只读查询可选的 P0-3 精简库。常驻模式在取词工作线程上执行。
use glosel_core::text::PreparedText;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::Path;

// 词库构建时将有歧义的原形置为 NULL。精确命中优先于原形。
const QUERIES: [&str; 2] = [
    "SELECT word, phonetic, translation FROM entries WHERE word=?",
    "SELECT word, phonetic, translation FROM entries WHERE word=(SELECT lemma FROM forms WHERE form=?)",
];

/// 只读本地词典，不创建、下载或更新数据库。
pub struct Dictionary(Connection);

impl Dictionary {
    /// 只读打开精简库并校验两条查询所需的表和字段。
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_millis(50))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        // SQLite 可能延迟到准备语句时才发现损坏。整句也不能把坏库当作未安装。
        for sql in QUERIES {
            db.prepare_cached(sql)?;
        }
        Ok(Self(db))
    }

    /// 只对英文单词尝试精确查询和无歧义的原形查询。未命中保留整个选区供后续翻译。
    pub fn lookup(&self, selection: &str) -> rusqlite::Result<Option<String>> {
        let Some(text) = PreparedText::new(selection) else {
            return Ok(None);
        };
        let literal = text.literal();
        if let Some(entry) = self.lookup_word(literal)? {
            return Ok(Some(entry));
        }
        let query = text.query();
        if query == literal {
            return Ok(None);
        }
        self.lookup_word(&query)
    }

    fn lookup_word(&self, word: &str) -> rusqlite::Result<Option<String>> {
        if !word
            .split(['-', '\''])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            return Ok(None);
        }
        for sql in QUERIES {
            let mut statement = self.0.prepare_cached(sql)?;
            let entry = statement
                .query_row([word], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .optional()?;
            if let Some((head, sound, meaning)) = entry
                && !meaning.trim().is_empty()
            {
                let phonetic = if sound.is_empty() {
                    String::new()
                } else {
                    format!("  /{sound}/")
                };
                return Ok(Some(format!("{head}{phonetic}\n{meaning}")));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要先在本地生成 P0-3 精简库"]
    fn verify_local_p03_dictionary() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p03/ecdict-p03.sqlite");
        let db = Dictionary::open(&path).unwrap();
        assert!(db.lookup("BILINGUAL").unwrap().unwrap().contains("双语"));
        assert!(
            db.lookup("actioned")
                .unwrap()
                .unwrap()
                .starts_with("action ")
        );
        assert!(db.lookup("Read at your own pace.").unwrap().is_none());
        assert!(db.lookup("GloselAlpha").unwrap().is_none());
    }

    #[test]
    fn single_words_prefer_dictionary_while_other_selections_pass_through() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, phonetic TEXT, translation TEXT);
            CREATE TABLE forms(form TEXT PRIMARY KEY COLLATE NOCASE, lemma TEXT);
            INSERT INTO entries VALUES ('run','rʌn','跑'),('running','','跑步'),('don''t','','不要');
            INSERT INTO forms VALUES ('running','run'),('ran','run'),('ambiguous',NULL);").unwrap();
        let dictionary = Dictionary(db);
        assert_eq!(
            dictionary.lookup(" “RUNNING” ").unwrap().as_deref(),
            Some("running\n跑步")
        );
        assert_eq!(
            dictionary.lookup("ran").unwrap().as_deref(),
            Some("run  /rʌn/\n跑")
        );
        assert_eq!(
            dictionary.lookup("don't").unwrap().as_deref(),
            Some("don't\n不要")
        );
        for miss in [
            "",
            "ambiguous",
            "run now",
            "run\nrun",
            "unknown",
            "中文",
            "run_1",
        ] {
            assert_eq!(dictionary.lookup(miss).unwrap(), None);
        }
    }
}
