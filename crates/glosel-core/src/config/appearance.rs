//! 只保存用户选择，不把当前系统解析出来的颜色写回配置。
use super::ConfigError;
use serde::{Deserialize, Serialize};

/// 窗口主题。
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// 使用当前系统配色。
    #[default]
    System,
    /// 固定浅色。
    Light,
    /// 固定深色。
    Dark,
}

/// 各窗口共用的外观偏好。字号使用逻辑像素。
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// 配色方式。
    pub theme: Theme,
    /// 字体族名称，空字符串表示系统界面字体。
    pub font_family: String,
    /// 正文基础字号。
    pub font_size: u8,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            font_family: String::new(),
            font_size: 16,
        }
    }
}

impl Appearance {
    pub(super) fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        if !(12..=20).contains(&self.font_size)
            || self.font_family.trim() != self.font_family
            || self.font_family.chars().any(char::is_control)
            || self.font_family.encode_utf16().count() > 128
        {
            Err(ConfigError::Appearance)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn b20_appearance_defaults_round_trip_and_invalid_values_are_rejected() {
        let original = Config::parse("version=1").unwrap();
        assert!(original.appearance().is_default());
        assert!(!original.encode().unwrap().contains("appearance"));
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            let mut draft = original.draft();
            draft.appearance = Appearance {
                theme,
                font_family: "微软雅黑".into(),
                font_size: 20,
            };
            let config = draft.validate().unwrap();
            let saved = Config::parse(&config.encode().unwrap()).unwrap();
            assert!(saved == config && saved.appearance().theme == theme);
        }
        for bad in [
            "font_size=11",
            "font_size=21",
            "theme='other'",
            "font_family=' '",
            "font_family=\"a\\nb\"",
        ] {
            assert!(Config::parse(&format!("version=1\n[appearance]\n{bad}")).is_err());
        }
    }
}
