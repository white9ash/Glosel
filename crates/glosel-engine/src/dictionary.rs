//! 只读查询可选的 P0-3 精简库。常驻模式在取词工作线程上执行。
pub(crate) mod import;
use glosel_core::{
    dictionary::{DictionaryEntry, DictionarySource, Phonetics, Sense},
    text::{PreparedText, TextClass},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row};
use std::path::Path;

/// 只读本地词典，不创建、下载或更新数据库。
pub struct Dictionary {
    db: Connection,
    queries: [String; 2],
}

impl Dictionary {
    /// 只读打开精简库。旧库缺少可选列时使用 NULL，必需表和字段仍须在首次查询前验证。
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::from_connection(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    }

    fn from_connection(db: Connection) -> rusqlite::Result<Self> {
        db.busy_timeout(std::time::Duration::from_millis(50))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        let columns = db.prepare("SELECT * FROM entries LIMIT 0")?;
        // 只拼接固定列名，不能把库内提供的字段名直接放入 SQL。
        let extra = ["phonetic", "phonetic_uk", "phonetic_us", "pos"]
            .map(|name| {
                if columns.column_index(name).is_ok() {
                    name
                } else {
                    "NULL"
                }
            })
            .join(",");
        drop(columns);
        let select = format!("SELECT word,translation,{extra} FROM entries WHERE word=");
        let queries = [
            format!("{select}?"),
            format!("{select}(SELECT lemma FROM forms WHERE form=?)"),
        ];
        for sql in &queries {
            db.prepare_cached(sql)?;
        }
        Ok(Self { db, queries })
    }

    /// 只查英语候选。精确匹配先于无歧义原形，正常未命中与读取错误分开返回。
    pub fn lookup(&self, selection: &str) -> rusqlite::Result<Option<Box<DictionaryEntry>>> {
        lookup_candidate(selection, |key| {
            for (index, sql) in self.queries.iter().enumerate() {
                let mut statement = self.db.prepare_cached(sql)?;
                let entry = statement
                    .query_row([key], |row| read_entry(row, selection, index != 0))
                    .optional()?;
                if let Some(entry) = entry
                    && !entry.senses.is_empty()
                {
                    return Ok(Some(Box::new(entry)));
                }
            }
            Ok(None)
        })
    }
}

fn read_entry(
    row: &Row<'_>,
    original: &str,
    lemmatized: bool,
) -> rusqlite::Result<DictionaryEntry> {
    let optional = |index: usize| -> rusqlite::Result<Option<String>> {
        Ok(row.get::<_, Option<String>>(index)?.and_then(|s| {
            let text = s.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }))
    };
    let translation: String = row.get(1)?;
    let senses = translation
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            // 只提取有明确分隔的词性。保留领域标签和义项内部的逗号。
            let (pos, meaning) = line
                .split_once(char::is_whitespace)
                .filter(|(prefix, _)| {
                    matches!(
                        *prefix,
                        "n." | "v."
                            | "vt."
                            | "vi."
                            | "a."
                            | "adj."
                            | "adv."
                            | "prep."
                            | "pron."
                            | "conj."
                            | "int."
                            | "num."
                            | "art."
                    )
                })
                .map_or((None, line), |(pos, text)| {
                    (Some(pos.to_owned()), text.trim())
                });
            Sense {
                part_of_speech: pos,
                meaning: meaning.to_owned(),
            }
        })
        .collect();
    Ok(DictionaryEntry {
        original: original.to_owned(),
        headword: row.get(0)?,
        lemmatized,
        phonetics: Phonetics {
            general: optional(2)?,
            british: optional(3)?,
            american: optional(4)?,
        },
        part_of_speech: optional(5)?,
        senses,
        source: DictionarySource::Ecdict,
    })
}

fn lookup_candidate<T>(
    selection: &str,
    mut lookup: impl FnMut(&str) -> rusqlite::Result<Option<T>>,
) -> rusqlite::Result<Option<T>> {
    let Some(text) = PreparedText::new(selection) else {
        return Ok(None);
    };
    let query = match text.classify() {
        TextClass::Translation => return Ok(None),
        TextClass::Word(key) | TextClass::Phrase(key) => key,
    };
    // 先分类再尝试原拼写，避免六词驼峰名按一个单词绕过上限。
    let literal = text.literal();
    if literal != query
        && !literal.contains(char::is_whitespace)
        && !literal.contains('_')
        && let Some(hit) = lookup(literal)?
    {
        return Ok(Some(hit));
    }
    lookup(&query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要先在本地生成 P0-3 精简库"]
    fn verify_local_p03_dictionary() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p03/ecdict-p03.sqlite");
        let db = Dictionary::open(&path).unwrap();
        assert!(
            db.lookup("BILINGUAL")
                .unwrap()
                .unwrap()
                .senses
                .iter()
                .any(|s| s.meaning.contains("双语"))
        );
        assert!(db.lookup("actioned").unwrap().unwrap().headword == "action");
        assert!(db.lookup("Read at your own pace.").unwrap().is_none());
        assert!(db.lookup("GloselAlpha").unwrap().is_none());
    }

    #[test]
    fn b02_only_candidates_reach_the_dictionary() {
        for (selection, expected_key) in [
            ("“running”", Some("running")),
            ("take into account", Some("take into account")),
            ("in the middle of nowhere", Some("in the middle of nowhere")),
            ("right in the middle of nowhere", None),
            ("It works.", None),
            ("これはペンです。", None),
            ("unknown phrase", Some("unknown phrase")),
            ("user_name", Some("user name")),
            ("rightInTheMiddleOfNowhere", None),
            ("right_in_the_middle_of_nowhere", None),
            ("　\r\n", None),
        ] {
            let mut calls = Vec::new();
            let hit = lookup_candidate(selection, |key| {
                calls.push(key.to_owned());
                Ok((key != "unknown phrase").then(|| "释义".to_owned()))
            })
            .unwrap();
            assert_eq!(
                calls,
                expected_key.into_iter().collect::<Vec<_>>(),
                "{selection}"
            );
            assert_eq!(
                hit.is_some(),
                expected_key.is_some() && selection != "unknown phrase"
            );
        }
    }

    #[test]
    fn structured_senses_preserve_optional_fields_and_reject_corrupt_rows() {
        use glosel_core::dictionary::EntryKind;
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE entries(word TEXT PRIMARY KEY, translation TEXT, phonetic_uk TEXT, phonetic_us TEXT, pos TEXT);
            CREATE TABLE forms(form TEXT PRIMARY KEY, lemma TEXT);
            INSERT INTO entries VALUES
            ('read','v. 读, 阅读
n. 读取

[计] 读取',' ri:d ','red',NULL),
            ('take into account','考虑到
顾及',NULL,'','phr.'),
            ('empty','   ',NULL,NULL,NULL),
            ('broken',x'ff',NULL,NULL,NULL);").unwrap();
        let dictionary = Dictionary::from_connection(db).unwrap();
        let word = dictionary.lookup("read").unwrap().unwrap();
        assert_eq!(word.kind(), EntryKind::Word);
        assert!(word.phonetics.general.is_none());
        assert_eq!(word.phonetics.british.as_deref(), Some("ri:d"));
        assert_eq!(word.phonetics.american.as_deref(), Some("red"));
        assert_eq!(word.senses.len(), 3);
        assert_eq!(word.senses[0].part_of_speech.as_deref(), Some("v."));
        assert_eq!(word.senses[0].meaning, "读, 阅读");
        assert_eq!(word.senses[2].meaning, "[计] 读取");
        assert!(word.senses[2].part_of_speech.is_none());
        let phrase = dictionary.lookup("take  into account").unwrap().unwrap();
        assert_eq!(phrase.kind(), EntryKind::Phrase);
        assert_eq!(phrase.original, "take  into account");
        assert_eq!(phrase.headword, "take into account");
        assert_eq!(phrase.part_of_speech.as_deref(), Some("phr."));
        assert_eq!(phrase.senses.len(), 2);
        assert!(phrase.phonetics.american.is_none());
        assert!(!format!("{phrase:?}").contains("take"));
        assert!(dictionary.lookup("empty").unwrap().is_none());
        assert!(dictionary.lookup("broken").is_err());
    }

    #[test]
    fn exact_words_and_unambiguous_forms_still_take_priority() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, phonetic TEXT, translation TEXT);
            CREATE TABLE forms(form TEXT PRIMARY KEY COLLATE NOCASE, lemma TEXT);
            INSERT INTO entries VALUES ('run','rʌn','跑'),('running','','跑步'),('don''t','','不要');
            INSERT INTO forms VALUES ('running','run'),('ran','run'),('ambiguous',NULL);").unwrap();
        let dictionary = Dictionary::from_connection(db).unwrap();
        let running = dictionary.lookup(" “RUNNING” ").unwrap().unwrap();
        assert_eq!(running.original, " “RUNNING” ");
        assert_eq!(running.headword, "running");
        assert!(!running.lemmatized);
        assert!(running.phonetics.general.is_none());
        assert_eq!(running.senses[0].meaning, "跑步");
        let ran = dictionary.lookup("ran").unwrap().unwrap();
        assert_eq!(ran.headword, "run");
        assert_eq!(ran.original, "ran");
        assert!(ran.lemmatized);
        assert_eq!(ran.phonetics.general.as_deref(), Some("rʌn"));
        assert!(ran.phonetics.british.is_none() && ran.phonetics.american.is_none());
        assert_eq!(
            dictionary.lookup("don't").unwrap().unwrap().senses[0].meaning,
            "不要"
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
