//! 生词本仅接收明确收藏的词条和导入记录。数据库连接只在独立工作线程中使用。
mod exchange;
mod store;
pub use exchange::Format;

use crate::{
    dictionary::{DictionaryEntry, DictionarySource, EntryKind},
    text::{PreparedText, TextClass},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, thread, time::SystemTime};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};

/// 已允许持久化的来源。回环词典和普通翻译没有对应的来源值。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// 本机 ECDICT 词条。
    Ecdict,
    /// 用户自行提供的导入记录。
    User,
}

/// 生词本交换字段。保留原文和释义，不在日志中打印内容。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// 词典命中的单词或短语类型。
    pub kind: EntryKind,
    /// 收藏时的原选区，不用原形或去重键覆盖。
    pub original: String,
    /// 当时显示的完整释义正文。
    pub definition: String,
    /// 来源类别。
    pub source: Source,
    /// 自 Unix 纪元开始的 UTC 毫秒数。
    pub created_at_ms: i64,
}

impl Record {
    /// 在用户主动收藏时固定正文和时间。调用方传入点击时刻，便于复测和处理排队延迟。
    pub fn from_entry(entry: &DictionaryEntry, at: SystemTime) -> Result<Self, VocabularyError> {
        if entry.source != DictionarySource::Ecdict {
            return Err(VocabularyError::SourceNotAllowed);
        }
        let record = Self {
            kind: entry.kind(),
            original: entry.original.clone(),
            definition: entry.definitions(),
            source: Source::Ecdict,
            created_at_ms: at
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()
                .and_then(|d| d.as_millis().try_into().ok())
                .ok_or(VocabularyError::InvalidRecord)?,
        };
        record.validated_key()?;
        Ok(record)
    }

    fn matches_kind(&self, original: &str) -> bool {
        // 允许缩写、词内连字符等与查词相同的形式。精确命中驼峰专名时按实际词头分型。
        let Some(text) = PreparedText::new(original) else {
            return false;
        };
        match text.classify() {
            TextClass::Word(_) => self.kind == EntryKind::Word,
            TextClass::Phrase(_) => {
                self.kind == EntryKind::Phrase
                    || (!text.literal().contains(char::is_whitespace)
                        && !text.literal().contains('_'))
            }
            TextClass::Translation => false,
        }
    }

    fn validated_key(&self) -> Result<String, VocabularyError> {
        if self.original.contains('\0')
            || self.definition.trim().is_empty()
            || self.definition.contains('\0')
            || !(0..=253_402_300_799_999).contains(&self.created_at_ms)
        {
            return Err(VocabularyError::InvalidRecord);
        }
        // 原文保留驼峰分词和断词信息。导入的词条还可能带缩进、换行或不规则大小写。
        let key = normalize(&self.original);
        if self.matches_kind(&self.original) || (key != self.original && self.matches_kind(&key)) {
            Ok(key)
        } else {
            Err(VocabularyError::InvalidRecord)
        }
    }
}

fn normalize(original: &str) -> String {
    let mut key = original.split_whitespace().collect::<Vec<_>>().join(" ");
    key.make_ascii_lowercase();
    key
}

/// 一条已收藏记录。内部编号只在当前库使用，不参与导入导出。
pub struct SavedRecord {
    /// 唯一编号，用于精确删除。
    pub id: i64,
    /// 收藏快照。
    pub record: Record,
}

/// 生词本每页最多加载的快照数。
pub const PAGE_SIZE: u64 = 40;

/// 时间相同时使用记录编号作第二排序键。
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// 后收藏的优先。
    #[default]
    Newest,
    /// 先收藏的优先。
    Oldest,
}

/// 列表和详情共用的快照，保留 UTC 和查询时的本地日期。
pub struct Item {
    /// 已保存的完整内容和编号。
    pub saved: SavedRecord,
    /// 当前筛选中同一收藏日期的匹配总数，包含其他页。
    pub day_count: u64,
    /// 供界面显示的 UTC 日期和时间。
    pub utc: String,
    /// 本机时区的日期时间和距查询当天的自然日数。超出日期范围时为空。
    pub local: Option<(String, i64)>,
}

/// 同一读事务内取得的检索结果。页号从零开始。
#[derive(Default)]
pub struct Page {
    /// 匹配的总条数。
    pub count: u64,
    /// 删除末页最后一项时自动退回有效页。
    pub index: u64,
    /// 当前页记录。
    pub items: Vec<Item>,
}

/// 只在事务提交成功后返回统计。重复记录不覆盖已有值。
#[derive(Default, Debug, PartialEq, Eq)]
pub struct ImportSummary {
    /// 新增记录数。
    pub inserted: usize,
    /// 与现有记录或本批前一条有效记录重复的数量。
    pub duplicates: usize,
    /// 未通过字段校验的记录数。
    pub invalid: usize,
}

/// 可公开显示的数据库状态，不包含词条内容。
#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    /// SQLite 结构版本。
    pub version: u32,
    /// 已收藏条数。
    pub count: i64,
    /// 当前连接是否仅能读取。
    pub read_only: bool,
}

/// 仅向界面返回固定类别，不带文件路径、原始 SQL 或记录内容。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VocabularyError {
    /// 词典未获得持久化许可。
    #[error("该来源不支持收藏")]
    SourceNotAllowed,
    /// 字段为空、时间越界或不符合英语词条形式。
    #[error("生词记录无效")]
    InvalidRecord,
    /// 交换文件无法可靠划分记录或表头不符。
    #[error("生词文件结构无效，请检查 UTF-8 编码、表头和引号")]
    InvalidFile,
    /// 文件使用了未知的交换版本。
    #[error("不支持该生词文件版本")]
    UnsupportedVersion,
    /// 写入交换文件失败。
    #[error("无法写入生词文件，请检查权限和可用空间")]
    ExportFailed,
    /// 当前连接或存储位置不可写。
    #[error("生词本只读，请检查文件和目录权限")]
    ReadOnly,
    /// 其他写入尚未结束。
    #[error("生词本被占用，请稍后重试")]
    Busy,
    /// 已有文件不属于本应用、结构不符或版本过新。
    #[error("生词本格式不兼容，请核对数据库和应用版本")]
    Incompatible,
    /// 打开、读写或提交失败。
    #[error("无法读写生词本，请检查存储位置和可用空间")]
    Storage,
    /// 工作线程未能启动或已停止。
    #[error("生词本后台服务不可用")]
    Stopped,
}

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// 按需启动的生词本队列，独立于取词线程和网络运行时。
pub struct Vocabulary {
    jobs: mpsc::Sender<Job>,
    stopped: oneshot::Receiver<()>,
}

impl Vocabulary {
    /// 在后台只读核对已有收藏。查词时不创建目录、建库或迁移，也不加载释义。
    pub async fn existing_id(
        directory: PathBuf,
        kind: EntryKind,
        original: String,
    ) -> Result<Option<i64>, VocabularyError> {
        tokio::task::spawn_blocking(move || store::existing_id(&directory, kind, &original))
            .await
            .map_err(|_| VocabularyError::Stopped)?
    }

    /// 在指定应用数据目录打开独立的 vocabulary.sqlite，在后台建库或迁移。
    pub async fn open(directory: PathBuf) -> Result<Self, VocabularyError> {
        let (jobs, mut pending) = mpsc::channel::<Job>(16);
        let (ready, opened) = oneshot::channel();
        let (done, stopped) = oneshot::channel();
        thread::Builder::new()
            .name("vocabulary".into())
            .spawn(move || {
                let mut db = match store::open(&directory) {
                    Ok(db) => db,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                while let Some(job) = pending.blocking_recv() {
                    job(&mut db);
                }
                drop(db);
                let _ = done.send(());
            })
            .map_err(|_| VocabularyError::Stopped)?;
        opened.await.map_err(|_| VocabularyError::Stopped)??;
        Ok(Self { jobs, stopped })
    }

    async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Connection) -> Result<T, VocabularyError> + Send + 'static,
    ) -> Result<T, VocabularyError> {
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Box::new(move |db| {
                let _ = tx.send(job(db));
            }))
            .await
            .map_err(|_| VocabularyError::Stopped)?;
        rx.await.map_err(|_| VocabularyError::Stopped)?
    }

    /// 查询结构版本、条数与只读状态。
    pub async fn status(&self) -> Result<Status, VocabularyError> {
        self.run(store::status).await
    }

    /// 保存一条快照。返回 false 表示原记录已经存在且未更改。
    pub async fn add(&self, record: Record) -> Result<bool, VocabularyError> {
        self.run(move |db| store::add(db, &record)).await
    }

    /// 在同一事务内收藏并返回记录编号和是否新增，便于弹窗精确撤销收藏。
    pub async fn save(&self, record: Record) -> Result<(i64, bool), VocabularyError> {
        self.run(move |db| store::save(db, &record)).await
    }

    /// 在同一事务内导入已解码的记录。跳过无效项，数据库错误回滚全部新增项。
    pub async fn import(&self, records: Vec<Record>) -> Result<ImportSummary, VocabularyError> {
        self.run(move |db| store::import(db, records)).await
    }

    /// 按类型及规范化原文查找，返回初次保存的快照。
    pub async fn get(
        &self,
        kind: EntryKind,
        original: String,
    ) -> Result<Option<SavedRecord>, VocabularyError> {
        self.run(move |db| store::get(db, kind, &original)).await
    }

    /// 按原文或释义的字面片段检索，英文不区分大小写，空查询返回所有收藏。
    pub async fn search(
        &self,
        query: String,
        order: Order,
        index: u64,
    ) -> Result<Page, VocabularyError> {
        self.search_filtered(query, None, order, index).await
    }

    /// 先按收藏时的词条类型和搜索词筛选，再统计条数和分页。类型为空时查询全部类型。
    pub async fn search_filtered(
        &self,
        query: String,
        kind: Option<EntryKind>,
        order: Order,
        index: u64,
    ) -> Result<Page, VocabularyError> {
        self.run(move |db| store::search(db, &query, kind, order, index))
            .await
    }

    /// 按内部编号删除。旧编号不能删除后续重新收藏的记录。
    pub async fn remove(&self, id: i64) -> Result<bool, VocabularyError> {
        self.run(move |db| store::remove(db, id)).await
    }

    /// 等待已经入队的写入和连接释放。直接丢弃句柄也会关闭队列，不阻塞界面。
    pub async fn close(self) -> Result<(), VocabularyError> {
        drop(self.jobs);
        self.stopped.await.map_err(|_| VocabularyError::Stopped)
    }
}
