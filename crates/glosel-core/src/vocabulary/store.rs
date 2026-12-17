//! 所有 SQL 和文件操作只在生词本工作线程执行。
#[cfg(test)]
mod tests;
use super::{Item, Order, PAGE_SIZE, Page};

use super::{
    EntryKind, ImportSummary, Record, SavedRecord, Source, Status, VocabularyError as Error,
    normalize,
};
use rusqlite::{
    Connection, ErrorCode, MAIN_DB, OpenFlags, OptionalExtension, TransactionBehavior, params,
};
use std::{collections::HashMap, fs, io, path::Path, time::Duration};

const APPLICATION_ID: i32 = 0x474C5642; // GLVB
const MIGRATIONS: &[&str] = &["
    CREATE TABLE favorites (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL CHECK(kind IN ('word','phrase')),
        original TEXT NOT NULL CHECK(length(original) > 0),
        normalized TEXT NOT NULL CHECK(length(normalized) > 0),
        definition TEXT NOT NULL CHECK(length(definition) > 0),
        source TEXT NOT NULL CHECK(source IN ('ecdict','user')),
        created_at_ms INTEGER NOT NULL CHECK(created_at_ms BETWEEN 0 AND 253402300799999),
        UNIQUE(kind, normalized)
    ) STRICT;
    CREATE INDEX favorites_created ON favorites(created_at_ms DESC, id DESC);
"];

const INSERT: &str = "INSERT INTO favorites
    (kind, original, normalized, definition, source, created_at_ms) VALUES (?,?,?,?,?,?)
    ON CONFLICT(kind, normalized) DO NOTHING";
const FIND: &str = "SELECT id, original, definition, source, created_at_ms, kind FROM favorites
    WHERE kind=? AND normalized=?";
const FIND_ID: &str = "SELECT id FROM favorites WHERE kind=? AND normalized=?";

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::ReadOnly | ErrorCode::PermissionDenied) => Self::ReadOnly,
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Self::Incompatible,
            _ => Self::Storage,
        }
    }
}

fn file_error(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Error::ReadOnly,
        _ => Error::Storage,
    }
}

fn connect(path: &Path, flags: OpenFlags) -> Result<Connection, Error> {
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_millis(250))?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    Ok(db)
}

pub(super) fn existing_id(
    directory: &Path,
    kind: EntryKind,
    original: &str,
) -> Result<Option<i64>, Error> {
    let path = directory.join("vocabulary.sqlite");
    match fs::symlink_metadata(&path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(file_error(err)),
        Ok(meta) if !meta.is_file() => return Err(Error::Incompatible),
        Ok(_) => {}
    }
    let mut db = connect(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    // 空文件仍可在首次主动收藏时初始化，未知版本不能当成未收藏。
    match version(&tx)? {
        0 => return Ok(None),
        v if v == MIGRATIONS.len() => validate(&tx)?,
        _ => return Err(Error::Incompatible),
    }
    let id = tx
        .query_row(
            FIND_ID,
            params![kind_name(kind), normalize(original)],
            |row| row.get(0),
        )
        .optional()?;
    tx.commit()?;
    Ok(id)
}

pub(super) fn open(directory: &Path) -> Result<Connection, Error> {
    fs::create_dir_all(directory).map_err(file_error)?;
    let path = directory.join("vocabulary.sqlite");
    let flags = match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() => return Err(Error::Incompatible),
        Ok(meta) if meta.permissions().readonly() => OpenFlags::SQLITE_OPEN_READ_ONLY,
        Ok(_) => OpenFlags::SQLITE_OPEN_READ_WRITE,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        }
        Err(err) => return Err(file_error(err)),
    };
    let mut db = connect(&path, flags)?;
    migrate(&mut db, MIGRATIONS)?;
    Ok(db)
}

fn version(db: &Connection) -> Result<usize, Error> {
    let app: i32 = db.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    let version: i32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if app == APPLICATION_ID && version > 0 {
        return Ok(version as usize);
    }
    // 仅接管空白库，防止将精简词库或未知 SQLite 文件当成初始版本。
    if app == 0
        && version == 0
        && !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |row| {
            row.get::<_, bool>(0)
        })?
    {
        return Ok(0);
    }
    Err(Error::Incompatible)
}

fn validate(db: &Connection) -> Result<(), Error> {
    // 同时验证必需字段和去重约束，不写入探测数据。
    for sql in [FIND, INSERT] {
        db.prepare(sql).map_err(|_| Error::Incompatible)?;
    }
    Ok(())
}

fn migrate(db: &mut Connection, migrations: &[&str]) -> Result<(), Error> {
    // 在同一个快照读取标识、版本和表结构，避免并发首次建库时混读。
    let snapshot = db.transaction()?;
    let current = version(&snapshot)?;
    if current > migrations.len() {
        return Err(Error::Incompatible);
    }
    if current == migrations.len() {
        validate(&snapshot)?;
        return Ok(snapshot.commit()?);
    }
    snapshot.commit()?;
    if db.is_readonly(MAIN_DB)? {
        return Err(Error::ReadOnly);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // 等待写锁时另一进程可能已经完成迁移。结构、标识和版本一次提交。
    let start = version(&tx)?;
    for sql in migrations.get(start..).ok_or(Error::Incompatible)? {
        tx.execute_batch(sql)?;
    }
    validate(&tx)?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", migrations.len() as i64)?;
    tx.commit()?;
    Ok(())
}

pub(super) fn status(db: &mut Connection) -> Result<Status, Error> {
    Ok(Status {
        version: version(db)? as u32,
        count: db.query_row("SELECT count(*) FROM favorites", [], |row| row.get(0))?,
        read_only: db.is_readonly(MAIN_DB)?,
    })
}

fn kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Word => "word",
        EntryKind::Phrase => "phrase",
    }
}

pub(super) fn add(db: &Connection, record: &Record) -> Result<bool, Error> {
    let key = record.validated_key()?;
    let source = match record.source {
        Source::Ecdict => "ecdict",
        Source::User => "user",
    };
    Ok(db.prepare_cached(INSERT)?.execute(params![
        kind_name(record.kind),
        record.original,
        key,
        record.definition,
        source,
        record.created_at_ms
    ])? == 1)
}

pub(super) fn save(db: &mut Connection, record: &Record) -> Result<(i64, bool), Error> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let inserted = add(&tx, record)?;
    let id = if inserted {
        tx.last_insert_rowid()
    } else {
        tx.query_row(
            FIND_ID,
            params![kind_name(record.kind), normalize(&record.original)],
            |row| row.get(0),
        )?
    };
    tx.commit()?;
    Ok((id, inserted))
}

pub(super) fn import(db: &mut Connection, records: Vec<Record>) -> Result<ImportSummary, Error> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut report = ImportSummary::default();
    for record in records {
        match add(&tx, &record) {
            Ok(true) => report.inserted += 1,
            Ok(false) => report.duplicates += 1,
            Err(Error::InvalidRecord) => report.invalid += 1,
            Err(error) => return Err(error),
        }
    }
    tx.commit()?;
    Ok(report)
}

pub(super) fn get(
    db: &Connection,
    kind: EntryKind,
    original: &str,
) -> Result<Option<SavedRecord>, Error> {
    let found = db
        .prepare_cached(FIND)?
        .query_row(params![kind_name(kind), normalize(original)], saved_record)
        .optional()?;
    Ok(found)
}

pub(super) fn saved_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedRecord> {
    let kind = match row.get::<_, String>(5)?.as_str() {
        "word" => EntryKind::Word,
        "phrase" => EntryKind::Phrase,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    let source = match row.get::<_, String>(3)?.as_str() {
        "ecdict" => Source::Ecdict,
        "user" => Source::User,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(SavedRecord {
        id: row.get(0)?,
        record: Record {
            kind,
            original: row.get(1)?,
            definition: row.get(2)?,
            source,
            created_at_ms: row.get(4)?,
        },
    })
}

pub(super) fn search(
    db: &mut Connection,
    query: &str,
    kind: Option<EntryKind>,
    order: Order,
    index: u64,
) -> Result<Page, Error> {
    let snapshot = db.transaction()?;
    let term = normalize(query);
    // 只拼接固定的排序方向。instr 把 %、_ 和引号都视为普通字符。
    let direction = match order {
        Order::Newest => "DESC",
        Order::Oldest => "ASC",
    };
    let kind = kind.map(kind_name);
    let filter = "FROM favorites WHERE (?3 IS NULL OR kind=?3)
        AND (?1='' OR instr(normalized,?1)>0 OR instr(lower(definition),?2)>0)";
    let meaning = query.trim().to_ascii_lowercase();
    // 只聚合日期和条数，避免将跨页的原文、释义加载进内存。
    let days = snapshot
        .prepare(&format!(
            "SELECT coalesce(date(created_at_ms / 1000, 'unixepoch', 'localtime'),
                             date(created_at_ms / 1000, 'unixepoch')), count(*)
             {filter} GROUP BY 1"
        ))?
        .query_map(params![term, meaning, kind], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let count: u64 = days.values().sum();
    let index = index.min(count.saturating_sub(1) / PAGE_SIZE);
    let sql = format!(
        "SELECT id,original,definition,source,created_at_ms,kind,
        datetime(created_at_ms / 1000, 'unixepoch'),
        datetime(created_at_ms / 1000, 'unixepoch', 'localtime'),
        CAST(julianday(date('now', 'localtime')) -
             julianday(date(created_at_ms / 1000, 'unixepoch', 'localtime')) AS INTEGER) {filter}
        ORDER BY created_at_ms {direction}, id {direction} LIMIT ?4 OFFSET ?5"
    );
    let items = snapshot
        .prepare(&sql)?
        .query_map(
            params![
                term,
                meaning,
                kind,
                PAGE_SIZE as i64,
                (index * PAGE_SIZE) as i64
            ],
            |row| {
                let utc: String = row.get(6)?;
                let local = row.get::<_, Option<String>>(7)?.zip(row.get(8)?);
                let timestamp = local.as_ref().map_or(&utc, |(date, _)| date);
                let day_count = days
                    .get(timestamp.get(..10).unwrap_or(timestamp))
                    .copied()
                    .unwrap_or(1);
                Ok(Item {
                    saved: saved_record(row)?,
                    day_count,
                    utc,
                    local,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    snapshot.commit()?;
    Ok(Page {
        count,
        index,
        items,
    })
}

pub(super) fn remove(db: &Connection, id: i64) -> Result<bool, Error> {
    Ok(db.execute("DELETE FROM favorites WHERE id=?", [id])? == 1)
}
