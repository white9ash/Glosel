//! 版本化配置。只公开校验后的配置，解析错误不保留原始 TOML 或用户值。
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

mod appearance;
mod hotkeys;
pub use hotkeys::{Hotkeys, Shortcut};
pub mod draft;
pub use appearance::{Appearance, Theme};
mod translation;
use translation::Translation;
pub use translation::{OpenAiService, TranslationService};

/// 无参数启动时选用的查询服务。
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    /// 只查本地词典。
    #[default]
    Offline,
    /// 网页翻译，原文进入请求 URL。
    GoogleWeb,
    /// 使用用户凭据的 Cloud Basic。
    GoogleCloud,
}

/// 允许平台在只读取词失败后尝试的特定适配器。
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Adapter {
    /// 禁止模拟复制。
    #[default]
    Off,
    /// Edge 内置 PDF。
    EdgePdf,
    /// 经典 Win32 Edit 控件。
    Edit,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Selection {
    Deny,
    #[default]
    Uia,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
struct Icon {
    enabled: bool,
    excluded_apps: Vec<String>,
}

impl Default for Icon {
    fn default() -> Self {
        Self {
            enabled: true,
            excluded_apps: Vec::new(),
        }
    }
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
struct Capture {
    copy_enabled: bool,
    vscode_enabled: bool,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Rule {
    path: String,
    #[serde(default)]
    selection: Selection,
    #[serde(default)]
    copy: Adapter,
    #[serde(default)]
    allow_copy_upload: bool,
}

/// 各发音来源均需单独开启。用户启用词典录音也不改变选区的外发权限。
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Speech {
    /// 英语单词优先查询 Free Dictionary API 的对应口音。
    pub free_dictionary: bool,
    /// 英语短语和普通翻译优先调用本机 Piper。
    pub piper: bool,
}

impl Speech {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    #[serde(default, skip_serializing_if = "Speech::is_default")]
    speech: Speech,
    #[serde(default, skip_serializing_if = "Appearance::is_default")]
    appearance: Appearance,
    #[serde(default, skip_serializing_if = "Hotkeys::is_default")]
    hotkeys: Hotkeys,
    #[serde(default)]
    icon: Icon,
    #[serde(default)]
    selection: Capture,
    #[serde(default)]
    translation: Translation,
    #[serde(default)]
    apps: Vec<Rule>,
}

/// 通过结构及跨字段校验的只读配置。
#[derive(PartialEq, Eq)]
pub struct Config {
    file: File,
    // 保留用户路径原样用于保存。查找索引只在启动时构建一次。
    paths: HashMap<String, usize>,
    excluded: HashSet<String>,
}

/// 固定的字段提示与序号，不引用反序列化错误链。
#[derive(Debug, Error)]
pub enum ConfigError {
    /// 字体或字号超出界面可用范围。
    #[error("appearance.font_family 需填写字体名或留空，font_size 应为 12 到 20 的整数")]
    Appearance,
    /// 快捷键无法用支持的修饰键和主键表示。
    #[error("快捷键需包含 Ctrl 或 Alt，可加 Shift，主键为一个英文字母或数字")]
    Shortcut,
    /// 两个入口不能占用同一按键。
    #[error("翻译和生词本快捷键不能相同")]
    DuplicateShortcut,
    /// 解析失败。仅使用字节位置计算行号。
    #[error("配置第 {0} 行附近存在语法、未知字段、缺失字段或值类型错误，请检查 version 和各项取值")]
    Parse(usize),
    /// 当前仅支持第一版。
    #[error("配置 version 必须为 1")]
    Version,
    /// 无效或重复的进程文件名。
    #[error("icon.excluded_apps 第 {0} 项需为不重复的 .exe 文件名")]
    Exclusion(usize),
    /// 新旧两种服务选择方式不能同时指定。
    #[error("translation.provider 和 translation.order 只能设置一项")]
    TranslationConflict,
    /// 转交授权必须绑定明确的启用列表。
    #[error("translation.allow_fallback = true 需要非空的 translation.order")]
    FallbackOrder,
    /// 顺序中只允许已定义的服务或内置的 Google 服务。
    #[error("translation.order 第 {0} 项没有对应的服务，请检查名称，纯离线请使用空列表")]
    UnknownService(usize),
    /// 不允许对同一服务重复请求。
    #[error("translation.order 第 {0} 项重复，每个服务只能启用一次")]
    DuplicateService(usize),
    /// 仅保留服务定义的序号和固定字段说明。
    #[error("translation.openai 第 {0} 项的 {1}")]
    OpenAi(usize, &'static str),
    /// 无效的本地绝对路径或冲突规则。
    #[error("apps 第 {0} 项 path 需为不重复的盘符绝对路径，且以 .exe 结尾")]
    Path(usize),
    /// 授权相互矛盾。
    #[error("apps 第 {0} 项的 copy 与应用、selection、copy_enabled 或 allow_copy_upload 冲突")]
    Permission(usize),
    /// 编码失败。
    #[error("无法编码配置")]
    Encode,
}

fn valid_component(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !part.is_empty()
        && !part.ends_with([' ', '.'])
        && !part.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
        )
}

/// 正式版和预览版都只能通过原生扩展取词。名称匹配不能授权读取。
pub fn is_vscode(path: &str) -> bool {
    path.rsplit(['/', '\\']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("Code.exe") || name.eq_ignore_ascii_case("Code - Insiders.exe")
    })
}

impl Adapter {
    /// 按可执行文件名限制专用复制方式。实际取词仍要验证完整路径、窗口和焦点。
    pub fn supports(self, path: &str) -> bool {
        let name = path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match self {
            Self::EdgePdf => name == "msedge.exe",
            Self::Edit => !is_vscode(path),
            Self::Off => true,
        }
    }
}

/// 判断单个进程文件名是否合法，不接受路径、设备名和通配符。
pub fn valid_executable(name: &str) -> bool {
    valid_component(name) && name.len() > 4 && name.to_ascii_lowercase().ends_with(".exe")
}

// 按 Windows 盘符路径做词法比较，不访问文件系统或展开环境变量。
fn normalized(path: &str) -> Option<String> {
    let path = path.replace('/', "\\").to_lowercase();
    let [b'a'..=b'z', b':', b'\\', ..] = path.as_bytes() else {
        return None;
    };
    let mut parts = path[3..].rsplit('\\');
    (valid_executable(parts.next()?) && parts.all(valid_component)).then_some(path)
}

/// 通过应用规则后仍需平台校验窗口、控件和密码状态。
#[derive(Debug, PartialEq, Eq)]
pub struct Access {
    /// 只允许在手动入口尝试此适配器。
    pub copy: Adapter,
    /// 仅表示用户授权，不能代替适配器联测或在线服务选择。
    pub allow_copy_upload: bool,
}

/// 图标过滤仅应用于自动入口。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// 只读选区预览。
    Preview,
    /// 用户按下快捷键。
    Hotkey,
}

impl Config {
    /// 用户明确允许本地 VS Code 扩展提供编辑器选区。
    pub fn vscode_enabled(&self) -> bool {
        self.file.selection.vscode_enabled
    }

    /// 已确认的语音来源，实际使用还要检查当前请求权限。
    pub fn speech(&self) -> Speech {
        self.file.speech
    }

    /// 解析 UTF-8 配置，任何无效项均使整份配置失效。
    pub fn parse(input: &str) -> Result<Self, ConfigError> {
        let input = input.strip_prefix('\u{feff}').unwrap_or(input);
        let mut file: File = toml::from_str(input)
            .or_else(|original| {
                // 只迁移旧版合法的 VS Code 规则，撤销复制与外发，保留显式禁止取词。
                let mut table: toml::Table = toml::from_str(input)?;
                let Some(apps) = table.get_mut("apps").and_then(toml::Value::as_array_mut) else {
                    return Err(original);
                };
                let mut changed = false;
                for app in apps.iter_mut().filter_map(toml::Value::as_table_mut) {
                    if app
                        .get("path")
                        .and_then(toml::Value::as_str)
                        .is_some_and(is_vscode)
                        && app.get("copy").and_then(toml::Value::as_str) == Some("vscode")
                    {
                        app.remove("copy");
                        app.remove("allow_copy_upload");
                        changed = true;
                    }
                }
                if !changed {
                    return Err(original);
                }
                table.try_into()
            })
            .map_err(|err| {
                let offset = err.span().map_or(0, |span| span.start.min(input.len()));
                ConfigError::Parse(
                    1 + input.as_bytes()[..offset]
                        .iter()
                        .filter(|&&b| b == b'\n')
                        .count(),
                )
            })?;
        if file.version != 1 {
            return Err(ConfigError::Version);
        }
        file.appearance.validate()?;
        file.hotkeys.validate()?;
        file.translation.validate()?;
        let mut excluded = HashSet::new();
        for (i, name) in file.icon.excluded_apps.iter().enumerate() {
            if !valid_executable(name) || !excluded.insert(name.to_lowercase()) {
                return Err(ConfigError::Exclusion(i + 1));
            }
        }
        let mut paths = HashMap::new();
        for (i, rule) in file.apps.iter().enumerate() {
            let key = normalized(&rule.path).ok_or(ConfigError::Path(i + 1))?;
            let name = key.rsplit('\\').next().unwrap_or_default();
            let compatible = rule.copy.supports(name);
            if paths.insert(key, i).is_some() {
                return Err(ConfigError::Path(i + 1));
            }
            if !compatible
                || (rule.copy == Adapter::Off && rule.allow_copy_upload)
                || (rule.copy != Adapter::Off
                    && (!file.selection.copy_enabled || rule.selection == Selection::Deny))
            {
                return Err(ConfigError::Permission(i + 1));
            }
        }
        Ok(Self {
            file,
            paths,
            excluded,
        })
    }

    /// 所有窗口共用的外观偏好。
    pub fn appearance(&self) -> &Appearance {
        &self.file.appearance
    }
    /// 常驻进程的全局快捷键。
    pub fn hotkeys(&self) -> Hotkeys {
        self.file.hotkeys
    }

    /// 序列化已校验的配置。不会产生凭据字段。
    pub fn encode(&self) -> Result<String, ConfigError> {
        toml::to_string_pretty(&self.file).map_err(|_| ConfigError::Encode)
    }

    /// 按配置顺序列出显式启用的普通翻译候选，不检查凭据或发出请求。
    pub fn services(&self) -> impl Iterator<Item = TranslationService<'_>> {
        self.file.translation.services()
    }

    /// 仅在用户显式授权时，常驻入口才按完整顺序装配服务。
    pub fn allows_fallback(&self) -> bool {
        self.file.translation.allow_fallback
    }

    /// 保留旧版单服务入口的权限。多服务入口另行检查转交授权和候选列表。
    pub fn provider(&self) -> Provider {
        match self.services().next() {
            Some(TranslationService::GoogleWeb) => Provider::GoogleWeb,
            Some(TranslationService::GoogleCloud) => Provider::GoogleCloud,
            Some(TranslationService::OpenAi(_)) | None => Provider::Offline,
        }
    }

    /// 仅用于明确启用的本机模拟词典，不配置时不增加任何请求。
    pub fn collins_loopback_port(&self) -> Option<std::num::NonZeroU16> {
        self.file.translation.collins_loopback_port
    }

    /// 配置是否请求自动图标。
    pub fn icon_enabled(&self) -> bool {
        self.file.icon.enabled
    }

    /// 只在已确认本次复制来源和恢复成功后调用。完整路径授权与通过回环验证的组合缺一不可。
    pub fn allows_copy_upload(&self, path: &str, source: Adapter) -> bool {
        let Some(access) = self.access(Trigger::Hotkey, Some(path)) else {
            return false;
        };
        if !access.allow_copy_upload || access.copy != source {
            return false;
        }
        // Edge PDF 只有可复核范围的结果才可作为 EdgePdf 传入。
        if !self.allows_fallback() && self.provider() == Provider::Offline {
            return false;
        }
        match source {
            Adapter::Edit | Adapter::EdgePdf => true,
            Adapter::Off => false,
        }
    }

    /// 可参与常驻复制结果外发的规则数。仅用于提示，运行时仍须逐次核验来源和恢复状态。
    pub fn upload_rule_count(&self) -> usize {
        self.file
            .apps
            .iter()
            .filter(|rule| rule.allow_copy_upload && self.allows_copy_upload(&rule.path, rule.copy))
            .count()
    }

    /// 判断显式复制命令是否至少有一条兼容的授权，实际触发仍需完整路径匹配。
    pub fn permits_adapter(&self, adapter: Adapter, executable: Option<&str>) -> bool {
        adapter != Adapter::Off
            && self.file.selection.copy_enabled
            && self.file.apps.iter().any(|rule| {
                rule.copy == adapter
                    && executable.is_none_or(|name| {
                        rule.path
                            .rsplit(['/', '\\'])
                            .next()
                            .is_some_and(|exe| exe.eq_ignore_ascii_case(name))
                    })
            })
    }

    /// 未知身份、拒绝规则或预览黑名单返回空。未列出的已知进程只允许 UIA。
    pub fn access(&self, trigger: Trigger, path: Option<&str>) -> Option<Access> {
        self.access_with_icon(trigger, path, self.icon_enabled())
    }

    /// 仅允许未配置专用规则的 Edge 在只读热键失败后询问一次。已有规则优先，包括禁止复制。
    pub fn can_offer_pdf_copy(&self, path: &str) -> bool {
        Adapter::EdgePdf.supports(path)
            && normalized(path).is_some_and(|key| !self.paths.contains_key(&key))
    }

    /// 托盘修改后的图标开关只替代启动时的开关，不改变应用排除或拒绝规则。
    pub fn preview_allowed(&self, path: Option<&str>, enabled: bool) -> bool {
        self.access_with_icon(Trigger::Preview, path, enabled)
            .is_some()
    }

    fn access_with_icon(
        &self,
        trigger: Trigger,
        path: Option<&str>,
        enabled: bool,
    ) -> Option<Access> {
        let key = normalized(path?)?;
        let preview = trigger == Trigger::Preview;
        if preview && (!enabled || self.excluded.contains(key.rsplit('\\').next()?)) {
            return None;
        }
        let rule = self.paths.get(&key).map(|&index| &self.file.apps[index]);
        if rule.is_some_and(|r| r.selection == Selection::Deny) {
            return None;
        }
        if !preview
            && self.file.selection.copy_enabled
            && let Some(rule) = rule
        {
            return Some(Access {
                copy: rule.copy,
                allow_copy_upload: rule.allow_copy_upload,
            });
        }
        Some(Access {
            copy: Adapter::Off,
            allow_copy_upload: false,
        })
    }
}
