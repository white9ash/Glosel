//! 仅访问当前用户为 Glosel 配置的普通凭据，不接受配置直接指定 Windows 凭据名。
use glosel_core::config::TranslationService;
use sha2::{Digest, Sha256};
use std::{ptr, slice};
use thiserror::Error;
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
};

/// 对外只报告配置状态，不附带凭据内容。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CredentialError {
    /// 尚未添加个人密钥。
    #[error("请在 Windows 凭据管理器添加对应的普通凭据")]
    Missing,
    /// 读取被系统拒绝或凭据管理器不可用。
    #[error("无法读取 Windows 凭据管理器")]
    Unavailable,
    /// 密码为空或不是有效的密钥格式。
    #[error("请检查对应 Windows 普通凭据中的密码")]
    Invalid,
}

const GOOGLE: &str = "Glosel/GoogleTranslation/v2";

/// Windows 普通凭据的专用地址。生成或展示地址不读取凭据。
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialTarget(String);

impl CredentialTarget {
    /// 网页服务不需要凭据。每个 AI 服务独立绑定到规范化后的完整 API 根地址。
    pub fn for_service(service: TranslationService<'_>) -> Option<Self> {
        match service {
            TranslationService::GoogleWeb => None,
            TranslationService::GoogleCloud => Some(Self(GOOGLE.into())),
            TranslationService::OpenAi(ai) => {
                // ID 不含 NUL。十六进制摘要保留路径的大小写差异，避免系统名称比较折叠。
                let digest = Sha256::new()
                    .chain_update(ai.id().as_bytes())
                    .chain_update([0])
                    .chain_update(ai.base_url().as_bytes())
                    .finalize();
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let mut target = String::from("Glosel/OpenAI/v1/");
                for byte in digest {
                    target.push(char::from(HEX[usize::from(byte >> 4)]));
                    target.push(char::from(HEX[usize::from(byte & 15)]));
                }
                Some(Self(target))
            }
        }
    }

    /// 返回用户在 Windows 凭据管理器中填写的地址，不包含密钥和端点。
    pub fn name(&self) -> &str {
        &self.0
    }

    /// 仅为已选中的服务读取一次密码。错误不带凭据名或系统返回内容。
    pub fn read(&self) -> Result<String, CredentialError> {
        let target: Vec<u16> = self.0.encode_utf16().chain([0]).collect();
        let mut raw = ptr::null_mut();
        // SAFETY: 名称由本模块构造，以 NUL 结尾且在调用期间存活，raw 为独占输出指针。
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
            // SAFETY: 在失败的系统调用后立即读取同线程的错误码。
            return Err(if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                CredentialError::Missing
            } else {
                CredentialError::Unavailable
            });
        }
        if raw.is_null() {
            return Err(CredentialError::Unavailable);
        }
        // SAFETY: 成功返回的结构和凭据字节同属系统分配的缓冲区，在 CredFree 前有效。
        let credential = unsafe { &*raw };
        let key = if credential.CredentialBlob.is_null() {
            Err(CredentialError::Invalid)
        } else {
            // SAFETY: CredentialBlobSize 为可读字节数，按字节访问，无对齐假设。
            decode(unsafe {
                slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
            })
        };
        // SAFETY: 原始分配仅在此处释放一次，返回的密钥拥有独立存储。
        unsafe { CredFree(raw.cast()) };
        key
    }

    /// 与现有 Windows 普通凭据的 UTF-16 格式一致，仅接受可打印的非空 ASCII 密钥。
    pub fn valid_key(key: &str) -> bool {
        !key.is_empty()
            && key.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize / 2
            && key.bytes().all(|b| b.is_ascii_graphic())
    }

    /// 更新本程序绑定的当前用户普通凭据。返回只用于本次配置提交失败时恢复的旧记录。
    pub fn replace(&self, key: Option<&str>) -> Result<CredentialBackup, CredentialError> {
        if key.is_some_and(|value| !Self::valid_key(value)) {
            return Err(CredentialError::Invalid);
        }
        let mut target: Vec<u16> = self.0.encode_utf16().chain([0]).collect();
        let mut old = ptr::null_mut();
        // SAFETY: 地址由本模块生成，NUL 结尾，输出指针在调用期间可独占写入。
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut old) } == 0 {
            // SAFETY: 紧跟失败的同线程系统调用。
            if unsafe { GetLastError() } != ERROR_NOT_FOUND {
                return Err(CredentialError::Unavailable);
            }
            old = ptr::null_mut();
        } else if old.is_null() {
            return Err(CredentialError::Unavailable);
        }
        let backup = CredentialBackup {
            old,
            target: key.map(|_| self.clone()),
        };
        if let Some(value) = key {
            let mut bytes = zeroize::Zeroizing::new(value.encode_utf16().collect::<Vec<_>>());
            let mut username: Vec<u16> = "Glosel".encode_utf16().chain([0]).collect();
            let record = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                CredentialBlobSize: (bytes.len() * 2) as u32,
                CredentialBlob: bytes.as_mut_ptr().cast(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: username.as_mut_ptr(),
                ..Default::default()
            };
            // SAFETY: 名称、用户名和 UTF-16 密钥缓冲区在同步调用期间有效，长度为已验证的字节数。
            if unsafe { CredWriteW(&record, 0) } == 0 {
                return Err(CredentialError::Unavailable);
            }
        } else if !old.is_null() {
            self.remove()?;
        }
        Ok(backup)
    }

    fn remove(&self) -> Result<(), CredentialError> {
        let target: Vec<u16> = self.0.encode_utf16().chain([0]).collect();
        // SAFETY: 名称固定为当前服务的普通凭据地址，以 NUL 结尾且在调用期间有效。
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            // SAFETY: 仅在删除失败后立即获取同线程错误。
            if unsafe { GetLastError() } != ERROR_NOT_FOUND {
                return Err(CredentialError::Unavailable);
            }
        }
        Ok(())
    }
}

/// 仅由持有配置写锁的工作线程短暂持有，不向界面暴露密码和凭据内容。
pub struct CredentialBackup {
    old: *mut CREDENTIALW,
    // 清除原本不存在的凭据时不应在回滚中删除其他进程新建的记录。
    target: Option<CredentialTarget>,
}
impl CredentialBackup {
    /// 恢复变更前的记录。原记录不存在时删除刚新增的凭据。
    pub fn restore(self) -> Result<(), CredentialError> {
        if self.old.is_null() {
            return self
                .target
                .as_ref()
                .map_or(Ok(()), CredentialTarget::remove);
        }
        // SAFETY: 记录及所有内部指针由 CredReadW 分配，直到本次调用结束后才释放。
        if unsafe { CredWriteW(self.old, 0) } == 0 {
            return Err(CredentialError::Unavailable);
        }
        Ok(())
    }
}
impl Drop for CredentialBackup {
    fn drop(&mut self) {
        if !self.old.is_null() {
            // SAFETY: 只释放本对象独占的、CredReadW 成功返回的系统缓冲区。
            unsafe {
                CredFree(self.old.cast());
            }
        }
    }
}

/// 读取 Glosel 专用 Google 密钥。仅在配置或参数选中 Cloud 时由启动流程调用。
pub fn google_api_key() -> Result<String, CredentialError> {
    CredentialTarget(GOOGLE.into()).read()
}

fn decode(bytes: &[u8]) -> Result<String, CredentialError> {
    // 控制面板按 UTF-16LE 保存密码，长度不包含终止符。兼容末尾一个 NUL。
    let bytes = bytes.strip_suffix(&[0, 0]).unwrap_or(bytes);
    let (units, remainder) = bytes.as_chunks::<2>();
    if units.is_empty() || !remainder.is_empty() {
        return Err(CredentialError::Invalid);
    }
    units
        .iter()
        .map(|pair| {
            if pair[1] == 0 && pair[0].is_ascii_graphic() {
                Ok(char::from(pair[0]))
            } else {
                Err(CredentialError::Invalid)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_validation_matches_generic_credential_format() {
        for bad in ["", " ", "invalid key", "中文", "line\n", "\0"] {
            assert!(!CredentialTarget::valid_key(bad));
        }
        assert!(CredentialTarget::valid_key(&"x".repeat(1280)));
        assert!(!CredentialTarget::valid_key(&"x".repeat(1281)));
    }

    #[test]
    fn b10_target_binds_service_and_normalized_endpoint_only() {
        let target = |id: &str, url: &str, model: &str| {
            let config = glosel_core::config::Config::parse(&format!(
                "version=1\ntranslation.order=['{id}']\n[[translation.openai]]\nid='{id}'\nbase_url='{url}'\nmodel='{model}'"
            )).unwrap();
            CredentialTarget::for_service(config.services().next().unwrap()).unwrap()
        };
        let url = "http://127.0.0.1:8080/v1";
        let original = target("local-ai", url, "sample");
        assert_eq!(
            original.name(),
            "Glosel/OpenAI/v1/79280e391d9c21999e1ba4e5c5642259656675aa21d41ee774dfcff1b81ad762"
        );
        assert!(original == target("local-ai", &format!("{url}/"), "other"));
        assert!(original != target("other", url, "sample"));
        for changed in [
            "https://127.0.0.1:8080/v1",
            "http://localhost:8080/v1",
            "http://127.0.0.1:8181/v1",
            "http://127.0.0.1:8080/V1",
        ] {
            assert!(original != target("local-ai", changed, "sample"));
        }
        assert!(CredentialTarget::for_service(TranslationService::GoogleWeb).is_none());
        assert_eq!(
            CredentialTarget::for_service(TranslationService::GoogleCloud)
                .unwrap()
                .name(),
            GOOGLE
        );
    }

    #[test]
    fn decode_only_nonempty_printable_windows_passwords() {
        assert_eq!(decode(b"a\0-\0_\0").unwrap(), "a-_");
        assert_eq!(decode(b"x\0\0\0").unwrap(), "x");
        for bad in [
            &b""[..],
            b"x",
            b"\0\0",
            b" \0",
            b"x\0\n\0",
            b"x\x01",
            b"\0\0x\0",
        ] {
            assert_eq!(decode(bad), Err(CredentialError::Invalid));
        }
    }
}
