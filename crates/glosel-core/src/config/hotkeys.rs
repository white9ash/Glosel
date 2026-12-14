//! 全局快捷键使用平台无关的组合，文件中保存为可读字符串。
use super::ConfigError;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
/// 可注册的字母或数字键组合，至少有 Ctrl 或 Alt 修饰。
pub struct Shortcut {
    control: bool,
    alt: bool,
    shift: bool,
    key: u8,
}

impl Shortcut {
    /// 录制与读取配置共用校验。排除系统专用组合与无修饰的普通输入。
    pub fn new(control: bool, alt: bool, shift: bool, key: &str) -> Result<Self, ConfigError> {
        let [key] = key.as_bytes() else {
            return Err(ConfigError::Shortcut);
        };
        if !key.is_ascii_alphanumeric() || !(control || alt) {
            return Err(ConfigError::Shortcut);
        }
        Ok(Self {
            control,
            alt,
            shift,
            key: key.to_ascii_uppercase(),
        })
    }

    /// 按 Ctrl、Alt、Shift 的顺序返回修饰键，主键为大写 ASCII 或数字。
    pub fn parts(self) -> (bool, bool, bool, u8) {
        (self.control, self.alt, self.shift, self.key)
    }
}

impl TryFrom<String> for Shortcut {
    type Error = ConfigError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let mut parts = value.split('+');
        let key = parts.next_back().ok_or(ConfigError::Shortcut)?;
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        for name in parts {
            match name.to_ascii_lowercase().as_str() {
                "ctrl" if !ctrl => ctrl = true,
                "alt" if !alt => alt = true,
                "shift" if !shift => shift = true,
                _ => return Err(ConfigError::Shortcut),
            }
        }
        Self::new(ctrl, alt, shift, key)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (set, prefix) in [
            (self.control, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if set {
                f.write_str(prefix)?;
            }
        }
        write!(f, "{}", char::from(self.key))
    }
}
impl From<Shortcut> for String {
    fn from(value: Shortcut) -> Self {
        value.to_string()
    }
}

/// 两个独立入口。已有配置不增加生词本绑定。
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    /// 取词翻译。
    pub translate: Shortcut,
    /// 打开生词本。
    pub vocabulary: Option<Shortcut>,
}
impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            translate: Shortcut {
                control: false,
                alt: true,
                shift: false,
                key: b'Q',
            },
            vocabulary: None,
        }
    }
}
impl Hotkeys {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn validate(self) -> Result<(), ConfigError> {
        if Some(self.translate) == self.vocabulary {
            Err(ConfigError::DuplicateShortcut)
        } else {
            Ok(())
        }
    }
    /// 已经使用的组合无须重新试注册。
    pub fn additions(self, old: Self) -> impl Iterator<Item = Shortcut> {
        std::iter::once(self.translate)
            .chain(self.vocabulary)
            .filter(move |&key| key != old.translate && Some(key) != old.vocabulary)
    }
}

#[cfg(test)]
mod tests {
    use crate::config::Config;
    #[test]
    fn b19_unbound_book_and_duplicate_or_invalid_combinations() {
        let old = Config::parse("version=1").unwrap();
        assert!(old.hotkeys().vocabulary.is_none());
        assert_eq!(old.hotkeys().translate.to_string(), "Alt+Q");
        for bad in [
            "alt+q",
            "Alt+Alt+A",
            "Shift+S",
            "Ctrl+",
            "Ctrl+中文",
            "Q",
            "Ctrl+Esc",
            "Win+1",
        ] {
            assert!(Config::parse(&format!("version=1\n[hotkeys]\nvocabulary='{bad}'")).is_err());
        }
        let next = Config::parse("version=1\n[hotkeys]\nvocabulary='shift+ctrl+8'").unwrap();
        assert_eq!(
            next.hotkeys()
                .additions(old.hotkeys())
                .next()
                .unwrap()
                .to_string(),
            "Ctrl+Shift+8"
        );
        assert!(Config::parse(&next.encode().unwrap()).unwrap() == next);
        let mut draft = next.draft();
        draft.hotkeys.vocabulary = None;
        assert!(draft.validate().unwrap() == old);
    }
}
