//! 先按互斥入口合并配置，再按启动计划装配服务。装配阶段不提交翻译。
pub(crate) mod routing;
use anyhow::{Context as _, Result, bail};
use glosel_core::Failure;
use glosel_core::config::{Adapter, Config, Provider, Trigger, valid_executable};
use glosel_engine::{CollinsLoopback, Google};
use glosel_platform::{
    CredentialError, Listening, SelectionError, SelectionSource, copy::CopyMode,
};
use routing::Candidate;

pub enum RunMode {
    Resident,
    Service(Provider),
    Copy(CopyMode, bool),
    Demo,
    Measure(bool),
    CheckWindow,
    CheckUia,
    CheckDictionary,
    InstallIpa(std::path::PathBuf),
    OpenVocabulary,
    Exchange {
        path: std::path::PathBuf,
        import: bool,
    },
    CheckVocabulary,
    DictionaryUpdate {
        location: String,
        check: bool,
    },
    CheckGoogle(Provider),
    CheckEnglish,
    WebWindow,
    InitConfig,
    CheckConfig,
    Preferences,
    CredentialTarget(String),
    CheckCredentials,
    CheckService(String),
}

impl RunMode {
    pub fn parse(args: &[String]) -> Result<Self> {
        use Provider::*;
        use RunMode::*;
        let words: Vec<_> = args.iter().map(String::as_str).collect();
        Ok(match words.as_slice() {
            [] => Resident,
            ["--demo"] => Demo,
            ["--measure"] => Measure(false),
            ["--measure-long"] => Measure(true),
            ["--check-window"] => CheckWindow,
            ["--check-uia"] => CheckUia,
            ["--dictionary"] => Service(Offline),
            ["--check-dictionary"] => CheckDictionary,
            ["--install-ipa", path] if !path.is_empty() && !path.starts_with("--") => {
                InstallIpa(path.into())
            }
            [flag @ ("--import-vocabulary" | "--export-vocabulary"), path]
                if !path.is_empty() && !path.starts_with("--") =>
            {
                Exchange {
                    path: path.into(),
                    import: *flag == "--import-vocabulary",
                }
            }
            ["--vocabulary"] => OpenVocabulary,
            ["--check-vocabulary"] => CheckVocabulary,
            [
                flag @ ("--check-dictionary-update" | "--update-dictionary"),
                location,
            ] if !location.is_empty() && !location.starts_with("--") => DictionaryUpdate {
                location: (*location).to_owned(),
                check: *flag == "--check-dictionary-update",
            },
            ["--google"] => Service(GoogleCloud),
            ["--google-web"] => Service(GoogleWeb),
            ["--check-google"] => CheckGoogle(GoogleCloud),
            ["--check-google-web"] => CheckGoogle(GoogleWeb),
            ["--check-google-web-en"] => CheckEnglish,
            ["--check-google-web-window"] => WebWindow,
            ["--init-config"] => InitConfig,
            ["--settings"] => Preferences,
            ["--check-config"] => CheckConfig,
            ["--credential-target", id] if !id.is_empty() && !id.starts_with("--") => {
                CredentialTarget((*id).into())
            }
            ["--check-credentials"] => CheckCredentials,
            ["--check-service", id] if !id.is_empty() && !id.starts_with("--") => {
                CheckService((*id).into())
            }
            ["--copy-vscode", tail @ ..] if matches!(tail, [] | ["--check"]) => {
                Copy(CopyMode::VsCode, !tail.is_empty())
            }
            ["--copy-edge-pdf", tail @ ..] if matches!(tail, [] | ["--check"]) => Copy(
                CopyMode::EdgePdf {
                    check_sample: !tail.is_empty(),
                },
                !tail.is_empty(),
            ),
            ["--copy-edit", exe, tail @ ..]
                if matches!(tail, [] | ["--check"]) && valid_executable(exe) =>
            {
                Copy(CopyMode::Edit((*exe).into()), !tail.is_empty())
            }
            _ => bail!(
                "用法 glosel [--version | --licenses | --about | --vscode [--isolated 新目录 样例文件] | --init-config | --check-config | --settings | --credential-target 服务ID | --check-credentials | --check-service 服务ID | --dictionary | --check-dictionary | --install-ipa 目录 | --vocabulary | --import-vocabulary 文件 | --export-vocabulary 文件 | --check-vocabulary | --check-dictionary-update 来源 | --update-dictionary 来源 | --google-web | --check-google-web | --check-google-web-en | --check-google-web-window | --google | --check-google | --demo | --measure | --measure-long | --check-uia | --check-window | --copy-edge-pdf [--check] | --copy-vscode [--check] | --copy-edit 应用.exe [--check]]"
            ),
        })
    }

    pub fn uses_tray(&self) -> bool {
        !matches!(
            self,
            Self::InitConfig
                | Self::CheckConfig
                | Self::Preferences
                | Self::CredentialTarget(_)
                | Self::CheckCredentials
                | Self::CheckService(_)
                | Self::CheckDictionary
                | Self::InstallIpa(_)
                | Self::Exchange { .. }
                | Self::OpenVocabulary
                | Self::CheckVocabulary
                | Self::DictionaryUpdate { .. }
                | Self::CheckGoogle(_)
                | Self::CheckEnglish
        )
    }

    pub fn plan(&self, config: Option<Config>) -> Result<LaunchPlan> {
        let service = match self {
            Self::Resident => config.as_ref().map(Config::provider),
            Self::Service(p) | Self::CheckGoogle(p) => Some(*p),
            Self::CheckDictionary => Some(Provider::Offline),
            Self::CheckEnglish | Self::WebWindow => Some(Provider::GoogleWeb),
            _ => None,
        };
        let copy = match self {
            Self::Resident if config.is_some() => CopyScope::ByApplication,
            Self::Copy(mode, _) => {
                if let Some(config) = &config
                    && let Some((adapter, name)) = adapter(mode)
                    && !config.permits_adapter(adapter, name)
                {
                    bail!(
                        "复制参数与 config.toml 冲突，请检查 selection.copy_enabled 和 apps 的应用授权"
                    );
                }
                CopyScope::Fixed(mode.clone())
            }
            _ => CopyScope::Fixed(CopyMode::Off),
        };
        Ok(LaunchPlan {
            icon: matches!(self, Self::Resident).then(|| {
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                    config.as_ref().is_some_and(Config::icon_enabled),
                ))
            }),
            listening: match self {
                Self::Resident if config.as_ref().is_some_and(Config::icon_enabled) => {
                    Listening::Preview
                }
                Self::Resident | Self::Service(_) | Self::CheckWindow => Listening::Popup,
                _ => Listening::Off,
            },
            config,
            service,
            copy,
        })
    }
}

fn adapter(mode: &CopyMode) -> Option<(Adapter, Option<&str>)> {
    match mode {
        CopyMode::VsCode => Some((Adapter::Vscode, None)),
        CopyMode::EdgePdf { .. } => Some((Adapter::EdgePdf, None)),
        CopyMode::Edit(name) => Some((Adapter::Edit, Some(name))),
        CopyMode::Off | CopyMode::EdgePdfOnce(_) => None,
    }
}

// 只有配置常驻入口可以按应用选择适配器。显式命令的权限上限在启动时固定。
enum CopyScope {
    ByApplication,
    Fixed(CopyMode),
}

pub struct LaunchPlan {
    pub(crate) icon: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub listening: Listening,
    config: Option<Config>,
    pub service: Option<Provider>,
    copy: CopyScope,
}

/// 界面持有的实际服务。取词线程只接收启动计划，不接收凭据或客户端。
pub enum Service {
    /// 无配置或只做专项回显。
    Echo { restricted_copy: bool },
    /// 只允许本地词典查询。
    Dictionary,
    /// 仅持有选定的一个在线适配器。
    Google(Google, Option<CollinsLoopback>),
    /// 常驻入口显式授权的有序服务。
    Ordered(Vec<Candidate>, Option<CollinsLoopback>),
}

impl Service {
    /// 托盘展示实际装配的模式。
    pub fn status(&self) -> &'static str {
        match self {
            Self::Echo {
                restricted_copy: true,
            } => "本地回显 · 受限复制",
            Self::Echo { .. } => "本地回显",
            Self::Dictionary => "本地词典",
            Self::Ordered(..) => "按顺序翻译",
            Self::Google(engine, _) if engine.is_web() => "Google 网页翻译",
            Self::Google(..) => "Google Cloud · BYOK",
        }
    }
}

impl LaunchPlan {
    // 仅通过常驻版热键提示获得一次性授权。命令行专项和已有应用规则不参与。
    pub(crate) fn can_offer_pdf_copy(&self, path: &str) -> bool {
        matches!(self.copy, CopyScope::ByApplication)
            && self.service.is_some()
            && self
                .config
                .as_ref()
                .is_some_and(|config| config.can_offer_pdf_copy(path))
    }

    pub fn allow_preview(&self, path: Option<&str>) -> bool {
        self.icon.as_ref().is_some_and(|switch| {
            self.config.as_ref().is_some_and(|c| {
                c.preview_allowed(path, switch.load(std::sync::atomic::Ordering::Acquire))
            })
        })
    }

    // 完整路径授权通过后，才把进程名交给平台核对经典 Edit 控件。
    pub fn copy_for(&self, path: Option<&str>) -> Result<CopyMode, SelectionError> {
        if let (None, CopyScope::Fixed(mode)) = (&self.config, &self.copy) {
            return Ok(mode.clone());
        }
        let access = self
            .config
            .as_ref()
            .and_then(|config| config.access(Trigger::Hotkey, path))
            .ok_or(SelectionError::Denied)?;
        let exe = path
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .ok_or(SelectionError::Denied)?;
        match &self.copy {
            CopyScope::ByApplication => Ok(match access.copy {
                Adapter::Off => CopyMode::Off,
                Adapter::Vscode => CopyMode::VsCode,
                Adapter::EdgePdf => CopyMode::EdgePdf {
                    check_sample: false,
                },
                Adapter::Edit => CopyMode::Edit(exe.to_owned()),
            }),
            CopyScope::Fixed(mode) => {
                let allowed = adapter(mode).is_some_and(|(kind, name)| {
                    access.copy == kind && name.is_none_or(|name| name.eq_ignore_ascii_case(exe))
                });
                Ok(if allowed { mode.clone() } else { CopyMode::Off })
            }
        }
    }

    pub fn configured(&self) -> bool {
        self.config.is_some()
    }

    // 仅在应用身份、入口和实际取词来源复核通过后调用。专项始终本地回显。
    pub fn copy_local_only(&self, path: Option<&str>, source: SelectionSource) -> bool {
        if self.service.is_none() {
            return false;
        }
        let adapter = match source {
            SelectionSource::Focused
            | SelectionSource::ParentDocument
            | SelectionSource::WebTableRow
            | SelectionSource::WebListItem
            | SelectionSource::ZoteroPdf => return false,
            SelectionSource::VsCodeCopy => Adapter::Vscode,
            SelectionSource::EditCopy => Adapter::Edit,
            SelectionSource::EdgePdfCopy => Adapter::EdgePdf,
            SelectionSource::EdgePdfNoRangeCopy => return true,
        };
        match (&self.copy, &self.config, path) {
            (CopyScope::ByApplication, Some(config), Some(path)) => {
                !config.allows_copy_upload(path, adapter)
            }
            _ => true,
        }
    }

    /// 只有按应用授权的无参常驻入口允许多服务，显式命令仍绑定单服务。
    pub fn ordered_config(&self) -> Option<&Config> {
        self.config.as_ref().filter(|config| {
            matches!(self.copy, CopyScope::ByApplication) && config.allows_fallback()
        })
    }

    /// 多服务按目标读取专用凭据。单服务沿用原 Cloud 读取入口。
    pub fn assemble(
        &self,
        read_key: impl FnOnce() -> Result<String, CredentialError>,
    ) -> Result<Service> {
        self.assemble_with(
            read_key,
            glosel_platform::CredentialTarget::read,
            Google::web,
            Google::new,
        )
    }

    /// 回环测试仅替换凭据读取与 Google 构造器，沿用正式入口的服务选择和转交授权。
    pub(crate) fn assemble_with(
        &self,
        read_key: impl FnOnce() -> Result<String, CredentialError>,
        read_target: impl FnMut(&glosel_platform::CredentialTarget) -> Result<String, CredentialError>,
        mut web: impl FnMut() -> Result<Google, Failure>,
        mut cloud: impl FnMut(&str) -> Result<Google, Failure>,
    ) -> Result<Service> {
        if let Some(config) = self.ordered_config() {
            return routing::ordered(config, read_target, web, cloud);
        }
        // 仅无参常驻可从配置额外启用模拟词典，专项入口始终保持单一服务。
        let dictionary = || {
            if matches!(self.copy, CopyScope::ByApplication) {
                self.config
                    .as_ref()
                    .and_then(Config::collins_loopback_port)
                    .map(CollinsLoopback::new)
                    .transpose()
            } else {
                Ok(None)
            }
        };
        match self.service {
            None => Ok(Service::Echo {
                restricted_copy: !matches!(self.copy, CopyScope::Fixed(CopyMode::Off)),
            }),
            Some(Provider::Offline) => Ok(Service::Dictionary),
            Some(Provider::GoogleWeb) => Ok(Service::Google(web()?, dictionary()?)),
            Some(Provider::GoogleCloud) => {
                let key = read_key().context(
                    "Google Cloud 需要 Windows 凭据管理器中的普通凭据 Glosel/GoogleTranslation/v2。仅查本地词典可用 --dictionary"
                )?;
                let engine = cloud(&key).map_err(|error| match error {
                    Failure::Denied => anyhow::Error::new(CredentialError::Invalid)
                        .context("请检查 Glosel/GoogleTranslation/v2 普通凭据"),
                    other => anyhow::Error::new(other),
                })?;
                Ok(Service::Google(engine, dictionary()?))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn online(service: Service) -> Option<Google> {
        match service {
            Service::Google(engine, _) => Some(engine),
            Service::Dictionary | Service::Echo { .. } | Service::Ordered(..) => None,
        }
    }

    #[test]
    fn preview_requires_resident_config_and_authorized_target() {
        let config = || {
            Some(Config::parse("version=1\nicon.excluded_apps=['Skip.exe']\n[[apps]]\npath='C:/deny.exe'\nselection='deny'").unwrap())
        };
        let plan = RunMode::Resident.plan(config()).unwrap();
        assert!(plan.allow_preview(Some("C:/ok.exe")));
        assert!(!plan.allow_preview(None));
        assert!(!plan.allow_preview(Some("C:/skip.exe")));
        assert!(plan.copy_for(Some("C:/skip.exe")).is_ok());
        assert!(!plan.allow_preview(Some("C:/deny.exe")));
        for config in [
            None,
            Some(Config::parse("version=1\nicon.enabled=false").unwrap()),
        ] {
            let manual = RunMode::Resident.plan(config).unwrap();
            assert!(manual.listening == Listening::Popup);
            assert!(!manual.allow_preview(Some("C:/ok.exe")));
        }
        for mode in [
            RunMode::Service(Provider::GoogleWeb),
            RunMode::WebWindow,
            RunMode::Measure(false),
            RunMode::CheckUia,
            RunMode::Demo,
        ] {
            assert!(
                !mode
                    .plan(config())
                    .unwrap()
                    .allow_preview(Some("C:/ok.exe"))
            );
        }
    }

    #[test]
    fn resident_hotkey_matches_full_path_even_if_icons_are_disabled() {
        let plan = RunMode::Resident
            .plan(Some(
                Config::parse(
                    r#"
version=1
icon.enabled=false
selection.copy_enabled=true
[[apps]]
path='C:/Tools/Code - Insiders.exe'
copy='vscode'
[[apps]]
path='C:/Tools/msedge.exe'
copy='edge-pdf'
[[apps]]
path='C:/Tools/编辑.exe'
copy='edit'
[[apps]]
path='C:/Private/编辑.exe'
selection='deny'
"#,
                )
                .unwrap(),
            ))
            .unwrap();
        assert!(!plan.allow_preview(Some("C:/Tools/msedge.exe")));
        assert!(matches!(
            plan.copy_for(Some("c:/TOOLS/Code - Insiders.exe")),
            Ok(CopyMode::VsCode)
        ));
        assert!(matches!(
            plan.copy_for(Some(r"C:\Tools\MSEdge.exe")),
            Ok(CopyMode::EdgePdf {
                check_sample: false
            })
        ));
        assert!(
            matches!(plan.copy_for(Some("C:/Tools/编辑.exe")), Ok(CopyMode::Edit(exe)) if exe == "编辑.exe")
        );
        for path in [
            "D:/Tools/编辑.exe",
            "C:/Tools/Code.exe",
            "C:/Other/msedge.exe",
        ] {
            assert!(matches!(plan.copy_for(Some(path)), Ok(CopyMode::Off)));
        }
        for path in [None, Some("编辑.exe"), Some("C:/Private/编辑.exe")] {
            assert!(matches!(plan.copy_for(path), Err(SelectionError::Denied)));
        }
    }

    #[test]
    fn edit_switch_only_allows_the_named_application() {
        let config = Config::parse("version=1\nselection.copy_enabled=true\n[[apps]]\npath='C:/A.exe'\ncopy='edit'\n[[apps]]\npath='C:/B.exe'\ncopy='edit'").unwrap();
        let plan = RunMode::parse(&["--copy-edit".into(), "a.exe".into()])
            .unwrap()
            .plan(Some(config))
            .unwrap();
        assert!(matches!(
            plan.copy_for(Some("C:/A.exe")),
            Ok(CopyMode::Edit(_))
        ));
        assert!(matches!(plan.copy_for(Some("C:/B.exe")), Ok(CopyMode::Off)));
        assert!(matches!(plan.copy_for(Some("D:/A.exe")), Ok(CopyMode::Off)));
    }

    #[test]
    fn b10_only_the_first_supported_position_can_start_and_overrides_stay_isolated() {
        use Provider::*;
        let settings = |order: &str| {
            Some(
                Config::parse(&format!(
                    r#"version=1
selection.copy_enabled=true
translation.order=[{order}]
[[translation.openai]]
id="local"
base_url="http://127.0.0.1:8080/v1"
model="example"
[[apps]]
path="C:/Editor.exe"
copy="edit"
allow_copy_upload=true
"#
                ))
                .unwrap(),
            )
        };
        for (order, expected) in [
            ("'local','google-cloud'", Offline),
            ("'google-web','local','google-cloud'", GoogleWeb),
            ("'google-cloud','google-web'", GoogleCloud),
            ("", Offline),
        ] {
            let config = settings(order);
            assert_eq!(
                config.as_ref().unwrap().upload_rule_count(),
                usize::from(expected != Offline)
            );
            let plan = RunMode::Resident.plan(config).unwrap();
            assert_eq!(plan.service, Some(expected));
            let service = plan
                .assemble(|| {
                    assert_eq!(expected, GoogleCloud);
                    Ok("fixture".into())
                })
                .unwrap();
            assert!(match service {
                Service::Dictionary => expected == Offline,
                Service::Google(engine, None) =>
                    expected != Offline && engine.is_web() == (expected == GoogleWeb),
                _ => false,
            });
        }
        for provider in [Offline, GoogleWeb] {
            let plan = RunMode::Service(provider)
                .plan(settings("'google-cloud','local'"))
                .unwrap();
            assert_eq!(plan.service, Some(provider));
            assert!(
                plan.assemble(|| panic!("显式入口不得读取 Cloud 凭据"))
                    .is_ok()
            );
        }
    }

    #[test]
    fn config_never_expands_explicit_modes() {
        fn settings() -> Option<Config> {
            Some(
                Config::parse(
                    r#"version=1
translation.provider='google-cloud'
selection.copy_enabled=true
[[apps]]
path='C:/tools/Code.exe'
copy='vscode'
allow_copy_upload=true
[[apps]]
path='D:/denied.exe'
selection='deny'
"#,
                )
                .unwrap(),
            )
        }
        let local = RunMode::Resident.plan(None).unwrap();
        assert_eq!(local.service, None);
        assert_eq!(
            RunMode::Resident.plan(settings()).unwrap().service,
            Some(Provider::GoogleCloud)
        );
        for flag in [
            "--dictionary",
            "--google-web",
            "--check-uia",
            "--check-window",
            "--demo",
            "--measure",
            "--copy-vscode",
        ] {
            let plan = RunMode::parse(&[flag.into()])
                .unwrap()
                .plan(settings())
                .unwrap();
            assert!(plan.copy_for(None).is_err());
            assert!(plan.copy_for(Some("D:/denied.exe")).is_err());
            assert!(matches!(
                plan.copy_for(Some("D:/tools/Code.exe")),
                Ok(CopyMode::Off)
            ));
            assert_eq!(
                matches!(
                    plan.copy_for(Some("C:/tools/Code.exe")),
                    Ok(CopyMode::VsCode)
                ),
                flag == "--copy-vscode"
            );
            let engine = online(plan.assemble(|| panic!("不得继承 Cloud")).unwrap());
            assert_eq!(engine.is_some(), flag == "--google-web");
        }
        assert!(
            RunMode::parse(&["--copy-edge-pdf".into()])
                .unwrap()
                .plan(settings())
                .is_err()
        );
        for cmd in [
            "--init-config",
            "--check-config",
            "--settings",
            "--vocabulary",
            "--check-vocabulary",
        ] {
            assert!(!RunMode::parse(&[cmd.into()]).unwrap().uses_tray());
            assert!(RunMode::parse(&[cmd.into(), "--google".into()]).is_err());
        }
    }

    fn copy_mode(args: &[String]) -> Result<CopyMode> {
        Ok(RunMode::parse(args)?.plan(None)?.copy_for(None)?)
    }

    fn google_engine(
        flag: Option<&str>,
        read: impl FnOnce() -> Result<String, CredentialError>,
    ) -> Result<Option<Google>> {
        let args: Vec<_> = flag.into_iter().map(String::from).collect();
        RunMode::parse(&args)?
            .plan(None)?
            .assemble(read)
            .map(online)
    }

    #[test]
    fn only_cloud_mode_reads_its_own_key_and_never_switches_on_failure() {
        let unused = || panic!("网页和离线模式不应读取凭据");
        for flag in [
            "--google-web",
            "--check-google-web",
            "--check-google-web-en",
            "--check-google-web-window",
        ] {
            assert!(google_engine(Some(flag), unused).unwrap().unwrap().is_web());
        }
        for flag in [
            None,
            Some("--dictionary"),
            Some("--check-dictionary"),
            Some("--demo"),
            Some("--check-uia"),
        ] {
            assert!(google_engine(flag, unused).unwrap().is_none());
        }
        for flag in ["--google", "--check-google"] {
            assert!(
                google_engine(Some(flag), || Err(
                    glosel_platform::CredentialError::Missing
                ))
                .is_err()
            );
            assert!(
                !google_engine(Some(flag), || Ok("fixture".into()))
                    .unwrap()
                    .unwrap()
                    .is_web()
            );
        }
        assert!(copy_mode(&["--google-web".into(), "--google".into()]).is_err());
    }

    #[test]
    fn client_initialization_error_does_not_change_the_provider() {
        let web = RunMode::Service(Provider::GoogleWeb).plan(None).unwrap();
        let error = web
            .assemble_with(
                || panic!("网页模式不能读凭据"),
                |_| panic!("显式入口不能读取候选凭据"),
                || Err(Failure::Unavailable),
                |_| panic!("网页失败不能改用 Cloud"),
            )
            .err()
            .unwrap();
        assert_eq!(error.downcast_ref::<Failure>(), Some(&Failure::Unavailable));

        let cloud = RunMode::Service(Provider::GoogleCloud).plan(None).unwrap();
        let error = cloud
            .assemble_with(
                || Ok("fixture".into()),
                |_| panic!("显式入口不能读取候选凭据"),
                || panic!("Cloud 失败不能改用网页服务"),
                |_| Err(Failure::Unavailable),
            )
            .err()
            .unwrap();
        assert_eq!(error.downcast_ref::<Failure>(), Some(&Failure::Unavailable));
    }

    #[test]
    fn legacy_entry_capabilities() {
        for (line, service, copies) in [
            ("", "echo", false),
            ("--demo", "echo", false),
            ("--measure", "echo", false),
            ("--measure-long", "echo", false),
            ("--check-window", "echo", false),
            ("--check-uia", "echo", false),
            ("--dictionary", "dictionary", false),
            ("--check-dictionary", "dictionary", false),
            ("--google-web", "web", false),
            ("--check-google-web", "web", false),
            ("--check-google-web-en", "web", false),
            ("--check-google-web-window", "web", false),
            ("--google", "cloud", false),
            ("--check-google", "cloud", false),
            ("--copy-vscode", "echo", true),
            ("--copy-vscode --check", "echo", true),
            ("--copy-edge-pdf", "echo", true),
            ("--copy-edge-pdf --check", "echo", true),
            ("--copy-edit app.exe", "echo", true),
            ("--copy-edit app.exe --check", "echo", true),
        ] {
            let args: Vec<_> = line.split_whitespace().map(String::from).collect();
            assert_eq!(!matches!(copy_mode(&args).unwrap(), CopyMode::Off), copies);
            let plan = RunMode::parse(&args).unwrap().plan(None).unwrap();
            assert_eq!(
                plan.service == Some(Provider::Offline),
                service == "dictionary"
            );
            let engine = plan
                .assemble(|| {
                    assert_eq!(service, "cloud");
                    Ok("fixture".into())
                })
                .unwrap();
            assert_eq!(
                online(engine).map(|e| e.is_web()),
                match service {
                    "cloud" => Some(false),
                    "web" => Some(true),
                    _ => None,
                },
                "{line}"
            );
        }
    }

    #[test]
    fn copy_requires_one_explicit_target() {
        for flag in [
            "--dictionary",
            "--check-dictionary",
            "--google",
            "--check-google",
            "--google-web",
            "--check-google-web",
            "--check-google-web-en",
            "--check-google-web-window",
        ] {
            assert!(matches!(copy_mode(&[flag.into()]), Ok(CopyMode::Off)));
            for extra in [
                "--copy-vscode",
                "--google-web",
                "--google",
                "--demo",
                "--check",
                "extra",
            ] {
                assert!(copy_mode(&[flag.into(), extra.into()]).is_err());
            }
        }
        assert!(matches!(
            copy_mode(&["--check-uia".into()]),
            Ok(CopyMode::Off)
        ));
        assert!(copy_mode(&["--check-uia".into(), "--copy-vscode".into()]).is_err());
        assert!(copy_mode(&["--check-window".into(), "--copy-vscode".into()]).is_err());
        for args in [
            vec![],
            vec!["--demo".into()],
            vec!["--measure".into()],
            vec!["--measure-long".into()],
            vec!["--check-window".into()],
        ] {
            assert!(matches!(copy_mode(&args), Ok(CopyMode::Off)));
        }
        assert!(matches!(
            copy_mode(&["--copy-vscode".into()]),
            Ok(CopyMode::VsCode)
        ));
        assert!(matches!(
            copy_mode(&["--copy-vscode".into(), "--check".into()]),
            Ok(CopyMode::VsCode)
        ));
        assert!(copy_mode(&["--check".into()]).is_err());
        assert!(matches!(
            copy_mode(&["--copy-edge-pdf".into()]),
            Ok(CopyMode::EdgePdf {
                check_sample: false
            })
        ));
        assert!(matches!(
            copy_mode(&["--copy-edge-pdf".into(), "--check".into()]),
            Ok(CopyMode::EdgePdf { check_sample: true })
        ));
        assert!(copy_mode(&["--copy-edge-pdf".into(), "--copy-vscode".into()]).is_err());
        assert!(
            matches!(copy_mode(&["--copy-edit".into(), "app.exe".into()]),
            Ok(CopyMode::Edit(name)) if name == "app.exe")
        );
        for target in ["*.exe", "a/b.exe", "app", ".exe", "--copy-vscode"] {
            assert!(copy_mode(&["--copy-edit".into(), target.into()]).is_err());
        }
        assert!(copy_mode(&["--copy-vscode".into(), "--demo".into()]).is_err());
        assert!(matches!(
            copy_mode(&["--copy-edit".into(), "app.exe".into(), "--check".into()]),
            Ok(CopyMode::Edit(name)) if name == "app.exe"
        ));
        for extra in ["--copy-vscode", "other.exe", "--demo"] {
            assert!(copy_mode(&["--copy-edit".into(), "app.exe".into(), extra.into()]).is_err());
        }
    }
}
