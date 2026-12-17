//! 只在启动或显式配置命令中访问磁盘，不向日志传递文件内容或绝对路径。
use anyhow::{Context as _, Result, bail};
use glosel_core::config::Config;
use glosel_platform::{CredentialBackup, CredentialTarget};
use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use zeroize::Zeroizing;

const TEMPLATE: &str = include_str!("config.template.toml");
const MAX_BYTES: u64 = 1024 * 1024;
/// 密钥与普通草稿分开保存，仅允许更新与校验时相同的目标。
#[derive(Clone)]
pub(crate) struct KeyChange {
    pub target: CredentialTarget,
    pub value: Option<Zeroizing<String>>,
}

pub(crate) type KeyChanges = std::collections::BTreeMap<String, KeyChange>;

/// 校验停用的服务时只在临时副本中选择它，不改变调用顺序或授权。
pub(crate) fn target_for(config: &Config, id: &str) -> Result<CredentialTarget> {
    let mut draft = config.draft();
    draft.order = vec![id.to_owned()];
    draft.fallback = false;
    let selected = draft.validate()?;
    selected
        .services()
        .next()
        .and_then(CredentialTarget::for_service)
        .context("该服务不需要密钥")
}

fn validate_keys(next: &Config, changes: &KeyChanges) -> Result<()> {
    for (id, change) in changes {
        anyhow::ensure!(
            target_for(next, id)? == change.target,
            "服务地址已更改，请重新配置密钥"
        );
        if let Some(key) = &change.value {
            anyhow::ensure!(CredentialTarget::valid_key(key), "请检查 API Key 格式");
        } else {
            anyhow::ensure!(
                !next.services().any(|s| s.id() == id),
                "清除密钥前请先停用服务"
            );
        }
    }
    Ok(())
}

// 系统凭据和文件不能原子提交。写入前持有配置锁，失败时逆序恢复每一条成功写入的记录。
fn commit_keys<B>(
    changes: &KeyChanges,
    mut replace: impl FnMut(&KeyChange) -> Result<B>,
    mut restore: impl FnMut(B) -> Result<()>,
    publish: impl FnOnce() -> Result<String>,
) -> Result<String> {
    let mut backups = Vec::new();
    let result = (|| {
        for change in changes.values() {
            backups.push(replace(change)?);
        }
        publish()
    })();
    if result.is_err() {
        let mut failed = false;
        for backup in backups.into_iter().rev() {
            failed |= restore(backup).is_err();
        }
        if failed {
            bail!("保存失败，部分凭据未能恢复。请核对 Windows 凭据管理器中的 Glosel 记录。");
        }
    }
    result
}

pub struct Settings {
    dir: PathBuf,
    portable: bool,
}

impl Settings {
    #[cfg(test)]
    pub(crate) fn isolated(dir: &std::path::Path) -> Self {
        Self {
            dir: dir.to_owned(),
            portable: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn isolated_portable(dir: &std::path::Path) -> Self {
        Self {
            dir: dir.to_owned(),
            portable: true,
        }
    }

    pub fn standard() -> Result<Self> {
        let profile = glosel_platform::DataProfile::current()?;
        Ok(Self {
            dir: profile.root().to_owned(),
            portable: profile.is_portable(),
        })
    }

    pub(crate) fn portable(&self) -> bool {
        self.portable
    }

    fn location(&self) -> &'static str {
        if self.portable {
            r"程序旁的 GloselData\config.toml"
        } else {
            r"%APPDATA%\Glosel\config.toml"
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    pub fn load(&self) -> Result<Option<Config>> {
        self.source()?
            .as_deref()
            .map(Config::parse)
            .transpose()
            .with_context(|| format!("config.toml 校验失败，未启动取词。请修正 {} 后重启，或运行 glosel --check-config 复查", self.location()))
    }

    pub(crate) fn source(&self) -> Result<Option<String>> {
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
        Ok(Some(input))
    }

    /// 跨设置窗口串行保存。外部编辑或另一个窗口已经保存时，保留磁盘版本。
    pub(crate) fn apply(
        &self,
        expected: Option<&str>,
        next: &Config,
        check: impl FnMut(&CredentialTarget) -> Result<()>,
    ) -> Result<String> {
        self.apply_with_keys(expected, next, &KeyChanges::new(), check)
    }

    pub(crate) fn apply_with_keys(
        &self,
        expected: Option<&str>,
        next: &Config,
        changes: &KeyChanges,
        mut check: impl FnMut(&CredentialTarget) -> Result<()>,
    ) -> Result<String> {
        validate_keys(next, changes)?;
        let previous = expected.map(Config::parse).transpose()?;
        let targets = previous
            .iter()
            .flat_map(Config::services)
            .filter_map(glosel_platform::CredentialTarget::for_service)
            .collect::<Vec<_>>();
        for target in next
            .services()
            .filter_map(glosel_platform::CredentialTarget::for_service)
        {
            if !targets.contains(&target)
                && !changes
                    .values()
                    .any(|change| change.target == target && change.value.is_some())
            {
                check(&target)?;
            }
        }
        let text = next.encode()?;
        fs::create_dir_all(&self.dir).context("无法创建配置目录，请检查写入权限")?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("config.lock"))
            .context("无法打开配置写锁")?;
        lock.try_lock().context("其他窗口正在保存，请稍后重试")?;
        if self.source()?.as_deref() != expected {
            bail!("配置已被其他窗口修改，请重新打开设置");
        }
        commit_keys(
            changes,
            |change| {
                change
                    .target
                    .replace(change.value.as_ref().map(|key| key.as_str()))
                    .context("无法更新系统凭据，配置未保存")
            },
            |backup: CredentialBackup| Ok(backup.restore()?),
            || {
                if let Some(original) = expected
                    && previous.as_ref() == Some(next)
                {
                    return Ok(original.to_owned());
                }
                self.save(&text, expected.is_some())?;
                Ok(text)
            },
        )
    }

    /// 托盘仅改变图标开关，沿用设置窗口的乐观并发检查。
    pub(crate) fn change_icon(&self, enabled: bool) -> Result<(String, String)> {
        let before = self.source()?.context("配置已移除")?;
        let mut draft = Config::parse(&before)?.draft();
        draft.icon = enabled;
        let next = draft.validate()?;
        let after = self.apply(Some(&before), &next, |_| bail!("切换图标不能新增服务"))?;
        Ok((before, after))
    }

    pub fn initialize(&self) -> Result<()> {
        self.save(TEMPLATE, false)?;
        tracing::info!("已生成离线模板 {}，重启后生效", self.location());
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
            portable = self.portable,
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
        fs::create_dir_all(&self.dir).context("无法创建配置目录，请检查写入权限")?;
        let dest = self.file();
        let (temp, mut file) = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = self
                .dir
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
        let settings = Settings::isolated(&dir.path().join("配置"));
        (dir, settings)
    }

    // 测试只使用内存替身，绝不读写开发机的 Windows 凭据。
    fn key_fixture() -> (Config, KeyChanges) {
        let config = Config::parse(
            "version=1\n[[translation.openai]]\nid='local'\nbase_url='http://127.0.0.1:8080/v1'\nmodel='fixture'",
        ).unwrap();
        let mut changes = KeyChanges::new();
        for (id, value) in [("google-cloud", Some("sample-value")), ("local", None)] {
            changes.insert(
                id.into(),
                KeyChange {
                    target: target_for(&config, id).unwrap(),
                    value: value.map(|v| Zeroizing::new(v.to_owned())),
                },
            );
        }
        (config, changes)
    }

    #[test]
    fn credential_edits_are_bound_to_address_and_never_encoded() {
        let (config, changes) = key_fixture();
        validate_keys(&config, &changes).unwrap();
        let mut operations = Vec::new();
        let text = commit_keys(
            &changes,
            |change| {
                operations.push(change.value.is_some());
                Ok(())
            },
            |_| panic!("成功后无需恢复"),
            || Ok(config.encode()?),
        )
        .unwrap();
        assert_eq!(operations, [true, false]);
        assert!(!text.contains("sample-value"));
        assert!(Config::parse(&text).unwrap() == config);
        let mut changed = config.draft();
        changed.engines[0].base_url = "http://127.0.0.1:8081/v1".into();
        assert!(validate_keys(&changed.validate().unwrap(), &changes).is_err());
        let mut enabled = config.draft();
        enabled.order = vec!["local".into()];
        assert!(validate_keys(&enabled.validate().unwrap(), &changes).is_err());
    }

    #[test]
    fn partial_credential_write_never_publishes_config() {
        let (_, changes) = key_fixture();
        let mut restored = Vec::new();
        let result = commit_keys(
            &changes,
            |change| {
                if change.value.is_none() {
                    bail!("模拟第二条写入失败");
                }
                Ok(change.target.name().to_owned())
            },
            |name| {
                restored.push(name);
                Ok(())
            },
            || panic!("凭据未写完不能发布"),
        );
        assert!(result.is_err());
        assert_eq!(restored, [changes["google-cloud"].target.name()]);
    }

    #[test]
    fn failed_publish_restores_in_reverse_and_reports_incomplete_recovery() {
        let (_, changes) = key_fixture();
        for fail_restore in [false, true] {
            let mut restored = Vec::new();
            let err = commit_keys(
                &changes,
                |change| Ok(change.value.is_some()),
                |was_write| {
                    restored.push(was_write);
                    if fail_restore && !was_write {
                        bail!("模拟恢复失败");
                    }
                    Ok(())
                },
                || bail!("配置写入失败"),
            )
            .unwrap_err();
            assert_eq!(restored, [false, true]);
            assert_eq!(err.to_string().contains("未能恢复"), fail_restore);
            assert!(!err.to_string().contains("sample-value"));
        }
    }

    #[test]
    fn b19_tray_toggle_preserves_exclusions_and_denials() {
        let (_dir, settings) = sandbox();
        let original = r#"version=1
[icon]
enabled=false
excluded_apps=["skip.exe"]
[[apps]]
path='C:\deny.exe'
selection="deny"
[hotkeys]
vocabulary="Ctrl+Alt+B"
"#;
        settings.save(original, false).unwrap();
        let (before, after) = settings.change_icon(true).unwrap();
        assert_eq!(before, original);
        let saved = Config::parse(&after).unwrap();
        assert!(saved.icon_enabled() && saved.hotkeys().vocabulary.is_some());
        let config = Config::parse(original).unwrap();
        assert!(config.preview_allowed(Some("C:/ok.exe"), true));
        assert!(!config.preview_allowed(Some("C:/skip.exe"), true));
        assert!(!config.preview_allowed(Some("C:/deny.exe"), true));
        assert!(!saved.preview_allowed(Some("C:/ok.exe"), false));
        settings.change_icon(false).unwrap();
        assert!(settings.load().unwrap().unwrap() == config);
    }

    #[test]
    fn b18_failed_credential_check_and_stale_editor_preserve_disk() {
        let (_dir, store) = sandbox();
        store.initialize().unwrap();
        let baseline = store.source().unwrap().unwrap();
        let next = Config::parse("version=1\ntranslation.provider='google-cloud'").unwrap();
        assert!(
            store
                .apply(Some(&baseline), &next, |_| bail!("缺少凭据"))
                .is_err()
        );
        assert_eq!(store.source().unwrap().unwrap(), baseline);
        let saved = store
            .apply(Some(&baseline), &next, |target| {
                assert_eq!(target.name(), "Glosel/GoogleTranslation/v2");
                Ok(())
            })
            .unwrap();
        assert_eq!(
            store.load().unwrap().unwrap().provider(),
            Provider::GoogleCloud
        );
        assert_eq!(
            store.apply(Some(&saved), &next, |_| panic!()).unwrap(),
            saved
        );
        let offline = Config::parse("version=1").unwrap();
        assert!(
            store
                .apply(Some(&baseline), &offline, |_| panic!())
                .is_err()
        );
        assert_eq!(store.source().unwrap().unwrap(), saved);
        let lock = fs::File::options()
            .write(true)
            .open(store.dir.join("config.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert!(store.apply(Some(&saved), &offline, |_| panic!()).is_err());
        assert_eq!(store.source().unwrap().unwrap(), saved);
    }

    #[test]
    fn b18_read_only_config_and_changed_ai_address_do_not_replace_the_original() {
        let (_dir, store) = sandbox();
        let text = "version=1\n[translation]\norder=['ai']\nallow_fallback=true\n[[translation.openai]]\nid='ai'\nbase_url='http://127.0.0.1:8080/v1'\nmodel='fixture'";
        let old = Config::parse(text).unwrap();
        let saved = store.apply(None, &old, |_| Ok(())).unwrap();
        let new = Config::parse(&text.replace("8080", "8081")).unwrap();
        assert!(
            store
                .apply(Some(&saved), &new, |_| bail!("地址已变化"))
                .is_err()
        );
        let permissions = fs::metadata(store.file()).unwrap().permissions();
        let mut ro = permissions.clone();
        ro.set_readonly(true);
        fs::set_permissions(store.file(), ro).unwrap();
        let result = store.apply(Some(&saved), &new, |_| Ok(()));
        fs::set_permissions(store.file(), permissions).unwrap();
        assert!(result.is_err());
        assert_eq!(store.source().unwrap().unwrap(), saved);
        assert!(store.load().unwrap().unwrap() == old);
    }

    #[test]
    fn missing_init_no_clobber_and_restart() {
        let (_dir, store) = sandbox();
        assert!(store.load().unwrap().is_none());
        assert!(!store.dir.exists());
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
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 1);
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
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 1);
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
                assert_eq!(path.parent(), Some(store.dir.as_path()));
                Err(io::ErrorKind::PermissionDenied.into())
            })
            .unwrap_err();
        assert!(error.to_string().contains("创建临时文件"));
        assert_eq!(fs::read_to_string(store.file()).unwrap(), TEMPLATE);
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 1);
    }

    #[test]
    fn read_only_and_unavailable_destinations() {
        let (_dir, store) = sandbox();
        fs::write(&store.dir, "occupied").unwrap();
        assert!(store.initialize().is_err());
        fs::remove_file(&store.dir).unwrap();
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
