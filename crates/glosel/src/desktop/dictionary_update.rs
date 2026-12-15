//! 独立命令行更新。版本文件只写一次，最后原子切换小清单，旧查询可继续使用原连接。
use super::query;
use anyhow::{Context, Result, ensure};
use glosel_engine::{
    Dictionary,
    package::{PackageSource, Release},
};
use glosel_platform::{config_dir, publish_config};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

const ACTIVE: &str = "active.json";

// Windows 普通路径可能装不下带完整摘要的文件名。SQLite 需要显式的扩展路径。
// 不把驱动错误中的本机绝对路径带到命令行和界面。
fn open_database(path: &Path) -> Result<Dictionary> {
    use std::os::windows::ffi::OsStrExt;
    let extended;
    let path = if path.as_os_str().encode_wide().count() >= 260 {
        extended = fs::canonicalize(path)?;
        extended.as_path()
    } else {
        path
    };
    Dictionary::open(path).map_err(|_| anyhow::anyhow!("无法打开托管词库，请检查文件和目录权限"))
}

fn directory() -> Result<PathBuf> {
    Ok(config_dir()?.join("dictionaries"))
}

fn current(dir: &Path) -> Result<Option<Release>> {
    let path = dir.join(ACTIVE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(_) => Ok(Some(Release::read(&path)?)),
    }
}

// 安装时的校验不能覆盖后续文件损坏。热查询比较清单与文件信息，首次打开或变化时才重算摘要。
#[derive(PartialEq, Eq)]
pub(super) struct Managed {
    path: PathBuf,
    release: Release,
    stamp: (u64, std::time::SystemTime),
}

impl Managed {
    fn stamp(path: &Path) -> Result<(u64, std::time::SystemTime)> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(meta.is_file(), "托管词库不是普通文件");
        Ok((meta.len(), meta.modified()?))
    }

    pub(super) fn unchanged(&self) -> bool {
        Self::stamp(&self.path).is_ok_and(|stamp| stamp == self.stamp)
    }

    pub(super) fn open(&self) -> Result<Dictionary> {
        let start = std::time::Instant::now();
        self.release.verify(&self.path)?;
        tracing::debug!(target: "glosel_perf", stage="database_verified", elapsed_us=start.elapsed().as_micros());
        let db = open_database(&self.path)?;
        ensure!(self.unchanged(), "校验期间托管词库发生变化");
        Ok(db)
    }
}

pub(super) fn installed() -> Result<Option<Managed>> {
    active_database(&directory()?)
}

pub(super) fn active_database(dir: &Path) -> Result<Option<Managed>> {
    let Some(release) = current(dir)? else {
        return Ok(None);
    };
    let path = dir.join(release.filename());
    let stamp = Managed::stamp(&path)?;
    Ok(Some(Managed {
        path,
        release,
        stamp,
    }))
}

pub(super) async fn run(location: &str, check: bool) -> Result<()> {
    run_at(location, check, directory()?).await
}

pub(super) async fn run_at(location: &str, check: bool, dir: PathBuf) -> Result<()> {
    let source = PackageSource::new(location)?;
    let release = source.check().await?;
    if check {
        let active = current(&dir)?.map_or(0, |r| r.version());
        println!("当前托管版本 {active}，可用版本 {}。", release.version());
    } else if install(&dir, &source, &release).await? {
        println!("已启用词库版本 {}。", release.version());
    } else {
        println!("已安装相同或更新版本。");
    }
    Ok(())
}

// 仅清理本次独占创建的临时文件。下载取消或校验失败不能改变当前版本。
struct Pending(PathBuf);

impl Pending {
    fn create(dir: &Path, name: &str) -> Result<(Self, File)> {
        let path = dir.join(format!(".{name}-{}.tmp", std::process::id()));
        let file = File::create_new(&path)?;
        Ok((Self(path), file))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn install(dir: &Path, source: &PackageSource, release: &Release) -> Result<bool> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("install.lock"))?;
    lock.try_lock().context("已有词库更新正在进行")?;
    if let Some(active) = current(dir)? {
        if active.version() > release.version() {
            return Ok(false);
        }
        if active.version() == release.version() {
            ensure!(active == *release, "同一版本的词库摘要或长度不同");
            release.verify(&dir.join(active.filename()))?;
            return Ok(false);
        }
    }
    let target = dir.join(release.filename());
    let (temp, mut file) = Pending::create(dir, "ecdict")?;
    source.download(release, &mut file).await?;
    drop(file);
    release.verify(&temp.0)?;
    query::validate_samples(&Ok(Some(open_database(&temp.0)?)))?;
    // 同一版本上次可能已完整写入，但在切换清单前中断。只复用校验通过的文件。
    if target.try_exists()? {
        release.verify(&target)?;
    } else {
        publish_config(&temp.0, &target, false)?;
    }
    query::validate_samples(&Ok(Some(open_database(&target)?)))?;
    let (manifest, mut file) = Pending::create(dir, "active")?;
    file.write_all(release.encode().as_bytes())?;
    file.sync_all()?;
    drop(file);
    publish_config(&manifest.0, &dir.join(ACTIVE), true)?;
    Ok(true)
}

#[cfg(test)]
pub(super) mod tests;
