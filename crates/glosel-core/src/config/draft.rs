//! 设置窗口的可编辑草稿。所有更改都要重新经过配置校验，草稿不能直接用于查询。
use super::{
    Adapter, Capture, Config, ConfigError, File, Icon, OpenAiService, Provider, Rule, Selection,
    Translation, translation::default_prompt,
};

/// 单个应用的取词和外发授权。新增规则默认拒绝取词。
#[derive(PartialEq, Eq)]
pub struct Application<T> {
    /// 应用程序绝对路径。
    pub path: T,
    /// 同时禁止图标和快捷键取词。
    pub deny: bool,
    /// 允许的特定复制适配器。
    pub copy: Adapter,
    /// 是否允许把受限复制结果交给在线服务。
    pub upload: bool,
}

/// 单个兼容服务的非凭据字段。
#[derive(PartialEq, Eq)]
pub struct Engine<T> {
    /// 配置内的唯一名称。
    pub id: T,
    /// API 根地址。
    pub base_url: T,
    /// 模型名。
    pub model: T,
    /// 系统提示词。
    pub prompt: T,
    /// 是否启用流式响应。
    pub stream: bool,
}

impl Default for Engine<String> {
    fn default() -> Self {
        Self {
            id: String::new(),
            base_url: String::new(),
            model: String::new(),
            prompt: default_prompt(),
            stream: false,
        }
    }
}

/// 可编辑值可用普通字符串或界面输入框表示。不持有密钥或客户端。
#[derive(PartialEq, Eq)]
pub struct Draft<T> {
    /// 单独配置的录音和本地合成来源。
    pub speech: super::Speech,
    /// 主题、字体与字号。
    pub appearance: super::Appearance,
    /// 可录制的全局快捷键。
    pub hotkeys: super::Hotkeys,
    /// 自动划词图标开关。
    pub icon: bool,
    /// 只禁用图标的程序文件名。
    pub excluded: Vec<T>,
    /// 应用规则。
    pub apps: Vec<Application<T>>,
    /// 复制总开关。
    pub copy: bool,
    /// 仅从 VS Code 原生扩展读取选区。
    pub vscode: bool,
    /// 依次启用的服务标识，空列表表示离线。
    pub order: Vec<T>,
    /// 明确授权多服务转交。
    pub fallback: bool,
    /// 包括暂未启用的服务定义。
    pub engines: Vec<Engine<T>>,
    // 原配置的回环测试设置不能因编辑其他字段而丢失或扩大。
    loopback: Option<std::num::NonZeroU16>,
    legacy: Option<Provider>,
    // 未配置服务与显式空列表都表示离线，编辑无关字段时保留原表示。
    explicit_order: bool,
}

impl Config {
    /// 从已验证配置生成独立草稿，保留旧单服务格式和未启用的服务。
    pub fn draft(&self) -> Draft<String> {
        let file = &self.file;
        Draft {
            icon: file.icon.enabled,
            speech: file.speech,
            appearance: file.appearance.clone(),
            hotkeys: file.hotkeys,
            excluded: file.icon.excluded_apps.clone(),
            copy: file.selection.copy_enabled,
            vscode: file.selection.vscode_enabled,
            apps: file
                .apps
                .iter()
                .map(|rule| Application {
                    path: rule.path.clone(),
                    deny: rule.selection == Selection::Deny,
                    copy: rule.copy,
                    upload: rule.allow_copy_upload,
                })
                .collect(),
            order: self.services().map(|s| s.id().to_owned()).collect(),
            fallback: self.allows_fallback(),
            engines: file
                .translation
                .openai
                .iter()
                .map(|s| Engine {
                    id: s.id.clone(),
                    base_url: s.base_url.clone(),
                    model: s.model.clone(),
                    prompt: s.system_prompt.clone(),
                    stream: s.stream,
                })
                .collect(),
            loopback: file.translation.collins_loopback_port,
            legacy: file.translation.provider,
            explicit_order: file.translation.order.is_some(),
        }
    }
}

impl<T> Draft<T> {
    /// 将文本值转换为输入控件，或读取所有输入框的同一份快照。
    pub fn map<U>(&self, mut field: impl FnMut(&T) -> U) -> Draft<U> {
        Draft {
            icon: self.icon,
            speech: self.speech,
            appearance: self.appearance.clone(),
            hotkeys: self.hotkeys,
            copy: self.copy,
            vscode: self.vscode,
            fallback: self.fallback,
            loopback: self.loopback,
            legacy: self.legacy,
            explicit_order: self.explicit_order,
            excluded: self.excluded.iter().map(&mut field).collect(),
            order: self.order.iter().map(&mut field).collect(),
            apps: self
                .apps
                .iter()
                .map(|r| Application {
                    path: field(&r.path),
                    deny: r.deny,
                    copy: r.copy,
                    upload: r.upload,
                })
                .collect(),
            engines: self
                .engines
                .iter()
                .map(|s| Engine {
                    id: field(&s.id),
                    base_url: field(&s.base_url),
                    model: field(&s.model),
                    prompt: field(&s.prompt),
                    stream: s.stream,
                })
                .collect(),
        }
    }
}

impl Draft<String> {
    /// 用启动时的完整校验生成可保存配置。保持旧版单服务含义，不自动开启转交。
    pub fn validate(self) -> Result<Config, ConfigError> {
        let provider = if self.fallback {
            None
        } else {
            match self.order.as_slice() {
                [] => self.legacy.map(|_| Provider::Offline),
                [one] if one == "google-web" && self.legacy.is_some() => Some(Provider::GoogleWeb),
                [one] if one == "google-cloud" && self.legacy.is_some() => {
                    Some(Provider::GoogleCloud)
                }
                _ => None,
            }
        };
        let file = File {
            version: 1,
            speech: self.speech,
            appearance: self.appearance,
            hotkeys: self.hotkeys,
            icon: Icon {
                enabled: self.icon,
                excluded_apps: self.excluded,
            },
            selection: Capture {
                copy_enabled: self.copy,
                vscode_enabled: self.vscode,
            },
            apps: self
                .apps
                .into_iter()
                .map(|r| Rule {
                    path: r.path,
                    selection: if r.deny {
                        Selection::Deny
                    } else {
                        Selection::Uia
                    },
                    copy: r.copy,
                    allow_copy_upload: r.upload,
                })
                .collect(),
            translation: Translation {
                provider,
                order: (provider.is_none() && (self.explicit_order || !self.order.is_empty()))
                    .then_some(self.order),
                allow_fallback: self.fallback,
                collins_loopback_port: self.loopback,
                openai: self
                    .engines
                    .into_iter()
                    .map(|s| OpenAiService {
                        id: s.id,
                        base_url: s.base_url,
                        model: s.model,
                        system_prompt: s.prompt,
                        stream: s.stream,
                    })
                    .collect(),
                ..Default::default()
            },
        };
        Config::parse(&toml::to_string(&file).map_err(|_| ConfigError::Encode)?)
    }
}
