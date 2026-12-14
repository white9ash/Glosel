//! 仅按固定名称读取当前用户在 Windows 凭据管理器中添加的普通凭据。
use std::{ptr, slice};
use thiserror::Error;
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{CRED_TYPE_GENERIC, CredFree, CredReadW},
};

/// 对外只报告配置状态，不附带凭据内容。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CredentialError {
    /// 尚未添加个人密钥。
    #[error("请在 Windows 凭据管理器添加普通凭据 Glosel/GoogleTranslation/v2")]
    Missing,
    /// 读取被系统拒绝或凭据管理器不可用。
    #[error("无法读取 Windows 凭据管理器")]
    Unavailable,
    /// 密码为空或不是有效的密钥格式。
    #[error("请检查 Glosel/GoogleTranslation/v2 普通凭据中的密码")]
    Invalid,
}

/// 读取 Glosel 专用 Google 密钥。仅在配置或参数选中 Cloud 时由启动流程调用。
pub fn google_api_key() -> Result<String, CredentialError> {
    let target = windows_sys::w!("Glosel/GoogleTranslation/v2");
    let mut raw = ptr::null_mut();
    // SAFETY: 静态目标名以 NUL 结尾，raw 是本次调用独占的输出指针。
    if unsafe { CredReadW(target, CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        // SAFETY: 在失败的系统调用后立即读取同线程的错误码。
        return Err(if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            CredentialError::Missing
        } else {
            CredentialError::Unavailable
        });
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
