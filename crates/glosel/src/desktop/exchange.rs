//! 生词本窗口和命令行共用同一交换入口。日志只输出统计。
use anyhow::{Context as _, Result, bail};
use glosel_core::vocabulary::{Format, Vocabulary};
use std::{
    fs,
    io::{self, BufWriter},
    path::Path,
};

pub(super) fn run(path: &Path, import: bool) -> Result<()> {
    let directory = glosel_platform::config_dir()?;
    tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(async {
            let book = Vocabulary::open(directory).await?;
            let result = transfer(&book, path, import).await;
            book.close().await?;
            tracing::info!("{}", result?);
            Ok(())
        })
}

pub(super) async fn transfer(book: &Vocabulary, path: &Path, import: bool) -> Result<String> {
    let format = match path.extension().and_then(|s| s.to_str()) {
        Some(s) if s.eq_ignore_ascii_case("csv") => Format::Csv,
        Some(s) if s.eq_ignore_ascii_case("json") => Format::Json,
        _ => bail!("请指定 .csv 或 .json 文件"),
    };
    if import {
        read(book, path, format).await
    } else {
        export(book, path, format).await
    }
}

async fn read(book: &Vocabulary, path: &Path, format: Format) -> Result<String> {
    let data = fs::read(path).context("无法读取生词文件")?;
    let result = book
        .import_data(format, data)
        .await
        .context("导入失败，未添加记录")?;
    Ok(format!(
        "生词本导入完成，新增 {} 条，重复 {} 条，无效 {} 条",
        result.inserted, result.duplicates, result.invalid
    ))
}

async fn export(book: &Vocabulary, path: &Path, format: Format) -> Result<String> {
    let (temp, file) = {
        let mut id = 0_u64;
        loop {
            let temp =
                path.with_file_name(format!(".glosel-export-{}-{id}.tmp", std::process::id()));
            match fs::File::create_new(&temp) {
                Ok(file) => break (temp, file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => id += 1,
                Err(error) => return Err(error).context("无法在目标目录创建临时文件"),
            }
        }
    };
    let result = async {
        let (writer, count) = book.export_to(format, BufWriter::new(file)).await?;
        writer.get_ref().sync_all().context("无法保存生词文件")?;
        drop(writer);
        // 同目录移动时禁用覆盖，即使另一个进程在导出期间创建了目标也要保留。
        match glosel_platform::publish_config(&temp, path, false) {
            Ok(()) => Ok(format!("生词本导出完成，共 {count} 条")),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                bail!("目标文件已存在，请另选文件名")
            }
            Err(error) => Err(error).context("无法发布生词文件"),
        }
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
