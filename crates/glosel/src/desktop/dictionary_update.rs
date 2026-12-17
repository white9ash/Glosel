//! 本机建库与词库更新。版本文件只写一次，最后原子切换小清单，旧查询可继续使用原连接。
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
pub(super) const IPA_FILE: &str = "ipa-dict.sqlite";

pub(super) const ECDICT_PAGE: &str =
    "https://github.com/skywind3000/ECDICT/tree/39cfb9672c0906b63569e0453c2e6abfb9ab182a";
pub(super) const CSV_HELP: &str = "没有词库？在浏览器打开 ECDICT 指定版本，下载 ecdict.csv 原文件并保留 LICENSE。选择 CSV 后在本机建库。";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Csv,
    Package,
    Ipa,
}

impl Format {
    pub(super) fn prompt(self) -> gpui::PathPromptOptions {
        gpui::PathPromptOptions {
            files: self == Self::Csv,
            directories: self != Self::Csv,
            multiple: false,
            prompt: Some(
                match self {
                    Self::Csv => "选择原始 ecdict.csv",
                    Self::Package => "选择包含 manifest.json 和 ecdict-p03.sqlite 的目录",
                    Self::Ipa => "选择包含 en_UK.txt 和 en_US.txt 的目录",
                }
                .into(),
            ),
        }
    }

    // 仅供引导和设置的后台任务使用。对界面只返回固定提示，不暴露路径或底层错误。
    pub(super) fn install(self, path: &Path) -> Result<()> {
        let dir = directory().context("无法访问词库目录，请检查数据目录权限。")?;
        self.install_in(path, dir)
    }

    pub(super) fn install_in(self, path: &Path, dir: PathBuf) -> Result<()> {
        let location = path.to_str().context("请使用本机目录。")?;
        ensure!(
            !location.contains("://") && !location.replace('\\', "/").starts_with("//"),
            "请选择本机文件或目录。"
        );
        match self {
            Self::Csv => build_local(path, &dir),
            Self::Ipa => build_ipa(path, &dir),
            Self::Package => tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .context("无法启动词库安装。")?
                .block_on(run_at(location, false, dir))
                .context("词库安装失败，请检查 manifest.json、ecdict-p03.sqlite 和目录权限。"),
        }
    }
}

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

fn install_lock(dir: &Path) -> Result<File> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("install.lock"))?;
    lock.try_lock().context("已有词库更新正在进行")?;
    Ok(lock)
}

fn build_ipa(input: &Path, dir: &Path) -> Result<()> {
    let _lock = install_lock(dir).context("无法写入词库目录，请检查权限或等待其他安装完成。")?;
    let (temp, file) = Pending::create(dir, "ipa").context("无法创建临时音标库。")?;
    drop(file);
    glosel_engine::ipa::build(input, &temp.0)?;
    // 与 ECDICT 的版本清单相互独立，校验失败时保留当前音标库。
    publish_config(&temp.0, &dir.join(IPA_FILE), true)
        .context("无法替换音标库，请退出 Glosel 常驻进程后重试。")
}

fn build_local(input: &Path, dir: &Path) -> Result<()> {
    let _lock = install_lock(dir).context("无法写入词库目录，请检查权限或等待其他安装完成。")?;
    // 固定 CSV 仅用于初始化。不能用自行生成的版本号覆盖已托管的更新。
    ensure!(
        current(dir)
            .context("现有词库清单无法读取，请先恢复备份。")?
            .is_none(),
        "已有托管词库。请使用现有词库或选择更高版本的词库包。"
    );
    let (temp, file) =
        Pending::create(dir, "ecdict").context("无法创建临时词库，请检查目录权限。")?;
    drop(file);
    glosel_engine::build_ecdict(input, &temp.0)?;
    let release = Release::for_database(1, &temp.0).context("无法校验新词库。")?;
    activate(dir, &release, &temp).context("无法启用词库，请检查磁盘空间和目录权限。")
}

async fn install(dir: &Path, source: &PackageSource, release: &Release) -> Result<bool> {
    let _lock = install_lock(dir)?;
    if let Some(active) = current(dir)?
        && active.version() >= release.version()
    {
        ensure!(
            active.version() > release.version() || active == *release,
            "同一版本的词库摘要或长度不同"
        );
        active.verify(&dir.join(active.filename()))?;
        return Ok(false);
    }
    let (temp, mut file) = Pending::create(dir, "ecdict")?;
    source.download(release, &mut file).await?;
    drop(file);
    activate(dir, release, &temp)?;
    Ok(true)
}

fn activate(dir: &Path, release: &Release, temp: &Pending) -> Result<()> {
    let target = dir.join(release.filename());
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
    Ok(())
}

// 状态检查和查询均在后台完成，失败只报告类别，避免展示数据库错误和本机路径。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Resource {
    Missing,
    Invalid,
    Ready {
        version: Option<u64>,
        entries: i64,
        bytes: u64,
    },
}

pub(super) fn inspect() -> [Resource; 2] {
    match directory() {
        Ok(dir) => inspect_in(&dir),
        Err(_) => [Resource::Invalid, Resource::Invalid],
    }
}

fn inspect_in(dir: &Path) -> [Resource; 2] {
    let ecdict = || -> Result<Resource> {
        let Some(managed) = active_database(dir)? else {
            return Ok(Resource::Missing);
        };
        let entries = managed.open()?.entry_count()?;
        ensure!(entries > 0, "词库为空");
        Ok(Resource::Ready {
            version: Some(managed.release.version()),
            entries,
            bytes: managed.stamp.0,
        })
    };
    let ipa = || -> Result<Resource> {
        let path = dir.join(IPA_FILE);
        let bytes = match fs::metadata(&path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Resource::Missing),
            Err(e) => return Err(e.into()),
        };
        let db = glosel_engine::ipa::IpaDictionary::open(&path)?;
        let entries = db.entry_count()?;
        ensure!(entries > 0, "音标库为空");
        Ok(Resource::Ready {
            version: None,
            entries,
            bytes,
        })
    };
    [
        ecdict().unwrap_or(Resource::Invalid),
        ipa().unwrap_or(Resource::Invalid),
    ]
}

pub(super) fn sample() -> Result<String> {
    let db = installed()?.context("尚未安装")?.open()?;
    let entry = db.lookup("bilingual")?.context("样例未命中")?;
    Ok(entry
        .senses
        .first()
        .context("无释义")?
        .meaning
        .chars()
        .take(80)
        .collect())
}

#[cfg(test)]
mod status_tests {
    use super::{ACTIVE, IPA_FILE, Resource, inspect_in};
    #[test]
    fn missing_and_invalid_resources_are_distinct_and_independent() {
        let dir = crate::sandbox::Sandbox::new();
        assert_eq!(
            inspect_in(dir.path()),
            [Resource::Missing, Resource::Missing]
        );
        std::fs::write(dir.path().join(ACTIVE), "{}").unwrap();
        assert_eq!(
            inspect_in(dir.path()),
            [Resource::Invalid, Resource::Missing]
        );
        std::fs::write(dir.path().join(IPA_FILE), "invalid").unwrap();
        assert_eq!(
            inspect_in(dir.path()),
            [Resource::Invalid, Resource::Invalid]
        );
    }
}

#[cfg(test)]
pub(super) mod tests;
