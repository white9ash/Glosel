//! 只在启动或显式配置命令中访问磁盘，不向日志传递文件内容或绝对路径。
use anyhow::{Context as _, Result, bail};
use glosel_core::config::Config;
use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const TEMPLATE: &str = include_str!("config.template.toml");
const MAX_BYTES: u64 = 1024 * 1024;
const LOCATION: &str = r"%APPDATA%\Glosel\config.toml";

pub struct Settings(PathBuf);

impl Settings {
    #[cfg(test)]
    pub(crate) fn isolated(dir: &std::path::Path) -> Self {
        Self(dir.to_owned())
    }

    pub fn standard() -> Result<Self> {
        Ok(Self(glosel_platform::config_dir()?))
    }

    fn file(&self) -> PathBuf {
        self.0.join("config.toml")
    }

    pub fn load(&self) -> Result<Option<Config>> {
        let path = self.file();
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(err)
                if err.kind() == io::ErrorKind::NotFound
                    && fs::symlink_metadata(&path)
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
            {
                return Ok(None);
            }
            Err(err) => return Err(err).context("无法打开 config.toml，请检查权限"),
        };
        let mut input = String::new();
        file.take(MAX_BYTES + 1)
            .read_to_string(&mut input)
            .context("无法读取 config.toml，请检查权限和 UTF-8 编码")?;
        if input.len() as u64 > MAX_BYTES {
            bail!("config.toml 超过 1 MiB");
        }
        Config::parse(&input)
            .map(Some)
            .context("config.toml 校验失败，未启动取词")
    }

    pub fn initialize(&self) -> Result<()> {
        self.save(TEMPLATE, false)?;
        tracing::info!("已生成离线模板 {LOCATION}，重启后生效");
        Ok(())
    }

    /// 引导只创建新配置。有效的配置文件本身即完成标记，升级无需改写。
    pub(crate) fn create_profile(&self, provider: glosel_core::config::Provider) -> Result<Config> {
        use glosel_core::config::Provider;
        let name = match provider {
            Provider::Offline => "offline",
            Provider::GoogleWeb => "google-web",
            Provider::GoogleCloud => "google-cloud",
        };
        let text = TEMPLATE.replacen(
            "provider = \"offline\"",
            &format!("provider = \"{name}\""),
            1,
        );
        let config = Config::parse(&text)?;
        anyhow::ensure!(config.provider() == provider, "初始服务配置不匹配");
        self.save(&text, false)?;
        Ok(config)
    }

    pub fn check(&self) -> Result<()> {
        let config = self
            .load()?
            .context("未找到 config.toml，可用 --init-config 生成离线模板")?;
        let enabled_services = config.services().count();
        let pending_services = if config.allows_fallback() {
            0
        } else {
            enabled_services
                - usize::from(config.provider() != glosel_core::config::Provider::Offline)
        };
        tracing::info!(
            allow_fallback = config.allows_fallback(),
            enabled_services,
            pending_services,
            copy_upload_rules = config.upload_rule_count(),
            "配置校验通过，未连接服务"
        );
        if config.allows_fallback() {
            tracing::warn!("已授权按顺序运行。允许外发的原文可能提交给多个服务并产生费用");
        } else {
            tracing::info!(provider = ?config.provider(), "单服务模式");
        }
        if pending_services > 0 {
            tracing::warn!("当前仅运行首位 Google 服务，AI 首位时仅查本地词典，未启用自动回退");
        }
        Ok(())
    }

    // 初次生成与后续保存使用同一事务。仅显式保存已有设置才允许替换。
    fn save(&self, input: &str, replace: bool) -> Result<()> {
        self.save_with(input, replace, |path| fs::File::create_new(path))
    }

    fn save_with(
        &self,
        input: &str,
        replace: bool,
        create: impl Fn(&std::path::Path) -> io::Result<fs::File>,
    ) -> Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        if input.len() as u64 > MAX_BYTES {
            bail!("config.toml 超过 1 MiB");
        }
        Config::parse(input)?;
        fs::create_dir_all(&self.0).context("无法创建配置目录")?;
        let dest = self.file();
        let (temp, mut file) = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = self
                .0
                .join(format!(".config-{}-{id}.tmp", std::process::id()));
            match create(&path) {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("无法在配置目录创建临时文件"),
            }
        };
        let write = file
            .write_all(input.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = write.and_then(|()| glosel_platform::publish_config(&temp, &dest, replace));
        if let Err(err) = result {
            let _ = fs::remove_file(&temp);
            if !replace && err.kind() == io::ErrorKind::AlreadyExists {
                bail!("config.toml 已存在，未覆盖");
            }
            return Err(err).context("无法保存 config.toml，原配置未替换");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glosel_core::config::Provider;
    use std::os::windows::fs::OpenOptionsExt;

    use crate::sandbox::Sandbox;

    fn sandbox() -> (Sandbox, Settings) {
        let dir = Sandbox::new();
        let settings = Settings(dir.path().join("配置"));
        (dir, settings)
    }

    #[test]
    fn missing_init_no_clobber_and_restart() {
        let (_dir, store) = sandbox();
        assert!(store.load().unwrap().is_none());
        assert!(!store.0.exists());
        store.initialize().unwrap();
        store.check().unwrap();
        let old = store.load().unwrap().unwrap();
        assert_eq!(old.provider(), Provider::Offline);
        let next = "version=1\ntranslation.provider='google-web'";
        store.save(next, true).unwrap();
        assert!(store.initialize().is_err());
        assert_eq!(old.provider(), Provider::Offline);
        assert_eq!(fs::read_to_string(store.file()).unwrap(), next);
        assert_eq!(
            store.load().unwrap().unwrap().provider(),
            Provider::GoogleWeb
        );
        assert_eq!(fs::read_dir(&store.0).unwrap().count(), 1);
    }

    #[test]
    fn failed_replace_keeps_original_and_cleans_temp() {
        let (_dir, store) = sandbox();
        store.initialize().unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(store.file())
            .unwrap();
        assert!(store.load().is_err());
        assert!(store.save("version=1", true).is_err());
        drop(locked);
        assert_eq!(fs::read_to_string(store.file()).unwrap(), TEMPLATE);
        assert_eq!(fs::read_dir(&store.0).unwrap().count(), 1);
        assert!(store.save("version=0", true).is_err());
        assert_eq!(fs::read_to_string(store.file()).unwrap(), TEMPLATE);
    }

    #[test]
    fn invalid_file_is_never_echoed_or_repaired() {
        let (_dir, store) = sandbox();
        store.initialize().unwrap();
        for bad in [
            b"version=1\napi_key='PRIVATE'".as_slice(),
            b"\xffPRIVATE",
            b"version=1\n[PRIVATE",
        ] {
            fs::write(store.file(), bad).unwrap();
            let detail = format!("{:?}", store.check().unwrap_err());
            assert!(!detail.contains("PRIVATE"));
            assert!(store.initialize().is_err());
            assert_eq!(fs::read(store.file()).unwrap(), bad);
        }
    }

    #[test]
    fn directory_write_denied_does_not_modify_existing_settings() {
        let (_dir, store) = sandbox();
        store.initialize().unwrap();
        // Windows 目录的只读属性不阻止创建文件。仅在新建临时文件处模拟 ACL 拒绝。
        let error = store
            .save_with("version=1", true, |path| {
                assert_eq!(path.parent(), Some(store.0.as_path()));
                Err(io::ErrorKind::PermissionDenied.into())
            })
            .unwrap_err();
        assert!(error.to_string().contains("创建临时文件"));
        assert_eq!(fs::read_to_string(store.file()).unwrap(), TEMPLATE);
        assert_eq!(fs::read_dir(&store.0).unwrap().count(), 1);
    }

    #[test]
    fn read_only_and_unavailable_destinations() {
        let (_dir, store) = sandbox();
        fs::write(&store.0, "occupied").unwrap();
        assert!(store.initialize().is_err());
        fs::remove_file(&store.0).unwrap();
        store.initialize().unwrap();
        let original = fs::metadata(store.file()).unwrap().permissions();
        let mut ro = original.clone();
        ro.set_readonly(true);
        fs::set_permissions(store.file(), ro).unwrap();
        let result = store.save("version=1", true);
        fs::set_permissions(store.file(), original).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(store.file()).unwrap(), TEMPLATE);
    }
}
