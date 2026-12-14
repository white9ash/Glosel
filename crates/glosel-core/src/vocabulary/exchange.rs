//! 文件版本与 SQLite 版本分别管理。只交换 Record 中的五个字段。
use super::{
    EntryKind, ImportSummary, Record, Source, Vocabulary, VocabularyError as Error, store,
};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::io::Write;

const HEADER: [&str; 6] = [
    "version",
    "kind",
    "original",
    "definition",
    "source",
    "created_at_ms",
];
const VERSION: u32 = 1;

/// 生词本的 UTF-8 交换格式。
#[derive(Clone, Copy)]
pub enum Format {
    /// 首行为列名，每行带版本号。
    Csv,
    /// 带版本号和 items 数组的对象。
    Json,
}

impl Vocabulary {
    /// 在后台解码、校验及批量提交。无法分隔记录时放弃整份文件。
    pub async fn import_data(
        &self,
        format: Format,
        bytes: Vec<u8>,
    ) -> Result<ImportSummary, Error> {
        self.run(move |db| {
            let data = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            let batch = match format {
                Format::Csv => decode_csv(data)?,
                Format::Json => decode_json(data)?,
            };
            let mut summary = store::import(db, batch.valid)?;
            summary.invalid += batch.invalid;
            Ok(summary)
        })
        .await
    }

    /// 从单个查询快照按编号顺序导出，成功后返回已刷新的写入器及记录数。
    pub async fn export_to<W: Write + Send + 'static>(
        &self,
        format: Format,
        mut output: W,
    ) -> Result<(W, usize), Error> {
        self.run(move |db| {
            let count = encode(db, format, &mut output)?;
            output.flush().map_err(|_| Error::ExportFailed)?;
            Ok((output, count))
        })
        .await
    }
}

#[derive(Default)]
struct Batch {
    valid: Vec<Record>,
    invalid: usize,
}

fn decode_json(data: &[u8]) -> Result<Batch, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Document<'a> {
        version: u32,
        #[serde(borrow)]
        items: Vec<&'a RawValue>,
    }
    let document: Document = serde_json::from_slice(data).map_err(|_| Error::InvalidFile)?;
    if document.version != VERSION {
        return Err(Error::UnsupportedVersion);
    }
    let mut batch = Batch::default();
    for item in document.items {
        match serde_json::from_str(item.get()) {
            Ok(record) => batch.valid.push(record),
            Err(_) => batch.invalid += 1,
        }
    }
    Ok(batch)
}

// csv 读取器允许未闭合的引号并吞掉后面的行。独立检查每条原始记录的引号边界。
fn valid_quotes(row: &[u8]) -> Result<bool, Error> {
    let mut quoted = false;
    let mut start = true;
    let mut closed = false;
    let mut input = row.iter().copied().peekable();
    while let Some(ch) = input.next() {
        if quoted {
            if ch == b'"' && input.next_if_eq(&b'"').is_none() {
                quoted = false;
                closed = true;
            }
        } else if ch == b',' {
            start = true;
            closed = false;
        } else if !matches!(ch, b'\n' | b'\r') {
            if closed || (ch == b'"' && !start) {
                return Ok(false);
            }
            quoted = ch == b'"';
            start = false;
        }
    }
    if quoted {
        Err(Error::InvalidFile)
    } else {
        Ok(true)
    }
}

fn decode_csv(data: &[u8]) -> Result<Batch, Error> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .has_headers(false)
        .from_reader(data);
    let mut row = csv::ByteRecord::new();
    if !reader
        .read_byte_record(&mut row)
        .map_err(|_| Error::InvalidFile)?
        || !row.iter().eq(HEADER.map(str::as_bytes))
        || !valid_quotes(&data[..reader.position().byte() as usize])?
    {
        return Err(Error::InvalidFile);
    }
    let mut batch = Batch::default();
    loop {
        let start = reader.position().byte() as usize;
        if !reader
            .read_byte_record(&mut row)
            .map_err(|_| Error::InvalidFile)?
        {
            break;
        }
        let end = reader.position().byte() as usize;
        if !valid_quotes(&data[start..end])? || row.len() != HEADER.len() {
            batch.invalid += 1;
            continue;
        }
        if let Some(version) = row
            .get(0)
            .and_then(|v| std::str::from_utf8(v).ok())
            .and_then(|v| v.parse::<u32>().ok())
            && version != VERSION
        {
            return Err(Error::UnsupportedVersion);
        }
        type Fields = (u32, EntryKind, String, String, Source, i64);
        match row.deserialize::<Fields>(None) {
            Ok((VERSION, kind, original, definition, source, created_at_ms)) => {
                batch.valid.push(Record {
                    kind,
                    original,
                    definition,
                    source,
                    created_at_ms,
                });
            }
            _ => batch.invalid += 1,
        }
    }
    Ok(batch)
}

fn encode(db: &Connection, format: Format, output: &mut impl Write) -> Result<usize, Error> {
    let mut stmt = db.prepare(
        "SELECT id,original,definition,source,created_at_ms,kind FROM favorites ORDER BY id",
    )?;
    let records = stmt.query_map([], store::saved_record)?;
    let mut count = 0;
    let records = records.map(|item| {
        let record = item?.record;
        record.validated_key()?;
        Ok::<_, Error>(record)
    });
    match format {
        Format::Csv => {
            let mut writer = csv::WriterBuilder::new()
                .has_headers(false)
                .from_writer(output);
            writer
                .write_record(HEADER)
                .map_err(|_| Error::ExportFailed)?;
            for record in records {
                let r = record?;
                writer
                    .serialize((
                        VERSION,
                        r.kind,
                        r.original,
                        r.definition,
                        r.source,
                        r.created_at_ms,
                    ))
                    .map_err(|_| Error::ExportFailed)?;
                count += 1;
            }
            writer.flush().map_err(|_| Error::ExportFailed)?;
        }
        Format::Json => {
            write!(output, "{{\"version\":{VERSION},\"items\":[")
                .map_err(|_| Error::ExportFailed)?;
            for record in records {
                if count > 0 {
                    output.write_all(b",").map_err(|_| Error::ExportFailed)?;
                }
                serde_json::to_writer(&mut *output, &record?).map_err(|_| Error::ExportFailed)?;
                count += 1;
            }
            output.write_all(b"]}\n").map_err(|_| Error::ExportFailed)?;
        }
    }
    Ok(count)
}
