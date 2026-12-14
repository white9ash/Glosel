//! 用户会话、配置目录和同卷文件发布。
use std::{
    env, fs, io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    Security::{GetLengthSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
    Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken},
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

/// 标准目录。无法定位用户配置时不能静默切换到当前工作目录。
pub fn config_dir() -> io::Result<PathBuf> {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|dir| dir.join("Glosel"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "无法定位 %APPDATA%"))
}

fn startup_command(path: &Path) -> io::Result<String> {
    let value = path
        .to_str()
        .filter(|s| path.is_absolute() && !s.contains(['"', '\0']))
        .ok_or(io::ErrorKind::InvalidInput)?;
    let command = format!("\"{value}\"");
    if command.encode_utf16().count() > 260 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(command)
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn owns_autostart(actual: Option<&str>, expected: &str) -> io::Result<bool> {
    match actual {
        None => Ok(false),
        Some(value) if value == expected => Ok(true),
        Some(_) => Err(io::ErrorKind::AlreadyExists.into()),
    }
}
fn registered(key: &windows_registry::Key, expected: &str) -> io::Result<bool> {
    match key.get_string("Glosel") {
        Ok(value) => owns_autostart(Some(&value), expected),
        Err(err) if err.code().0 == 0x80070002_u32 as i32 => Ok(false),
        Err(_) => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

/// 只读检查本程序的当前用户登录启动项，不创建键值。
pub fn autostart_enabled() -> io::Result<bool> {
    let expected = startup_command(&env::current_exe()?)?;
    match windows_registry::CURRENT_USER.open(RUN) {
        Ok(key) => registered(&key, &expected),
        Err(err) if err.code().0 == 0x80070002_u32 as i32 => Ok(false),
        Err(_) => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

/// 仅在用户明确要求时切换。遇到同名不同值时不覆盖、不删除。
pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let expected = startup_command(&env::current_exe()?)?;
    if autostart_enabled()? == enabled {
        return Ok(());
    }
    let key = if enabled {
        windows_registry::CURRENT_USER.create(RUN)
    } else {
        windows_registry::CURRENT_USER
            .options()
            .read()
            .write()
            .open(RUN)
    }
    .map_err(|_| io::ErrorKind::PermissionDenied)?;
    if registered(&key, &expected)? == enabled {
        return Ok(());
    }
    if enabled {
        key.set_string("Glosel", expected)
    } else {
        key.remove_value("Glosel")
    }
    .map_err(|_| io::ErrorKind::PermissionDenied.into())
}

/// 首次引导中用户保留勾选并保存后调用。
pub fn enable_autostart() -> io::Result<()> {
    set_autostart(true)
}

#[test]
fn b19_unknown_startup_values_are_never_owned() {
    assert!(!owns_autostart(None, "ours").unwrap());
    assert!(owns_autostart(Some("ours"), "ours").unwrap());
    for actual in ["other", "ours --extra", ""] {
        assert!(owns_autostart(Some(actual), "ours").is_err());
    }
}

#[test]
fn startup_command_quotes_only_the_executable_without_registering() {
    assert_eq!(
        startup_command(Path::new(r"C:\Program Files\Glosel\glosel.exe")).unwrap(),
        r#""C:\Program Files\Glosel\glosel.exe""#
    );
    assert!(startup_command(Path::new("glosel.exe")).is_err());
    assert!(startup_command(Path::new(r#"C:\app.exe" --other"#)).is_err());
}

fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut value: Vec<_> = path.as_os_str().encode_wide().collect();
    if value.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    value.push(0);
    Ok(value)
}

/// 只打开当前用户的配置目录，不经过命令解释器。
pub fn open_config_dir() -> io::Result<()> {
    let dir = config_dir()?;
    fs::create_dir_all(&dir)?;
    let path = wide(&dir)?;
    // SAFETY: 输入为存在的目录，字符串在调用期间保持有效，返回值仅作状态判断。
    let status = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            windows_sys::w!("open"),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if status as isize <= 32 {
        return Err(io::Error::other("无法打开配置目录"));
    }
    Ok(())
}

/// 同目录移动已同步的临时文件。创建模板时由系统原子拒绝覆盖。
pub fn publish_config(temp: &Path, dest: &Path, replace: bool) -> io::Result<()> {
    if temp.parent() != dest.parent() || temp == dest {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let from = wide(temp)?;
    let to = wide(dest)?;
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // SAFETY: 两个路径以 NUL 结尾，在调用期间有效，不允许跨卷复制。
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// 只取当前进程的用户 SID，避免同一会话中以不同用户运行时互相阻塞。
fn instance_name() -> io::Result<String> {
    let mut token = ptr::null_mut();
    let mut len = 0;
    // TOKEN_USER 及其内嵌 SID 的存储按指针对齐。
    let mut buffer = [0usize; 64];
    // SAFETY: 只查询自身令牌，成功后立即移交给 OwnedHandle。成功获取的
    // TokenUser 指向本地缓冲区内的有效 SID，复制名称后不保留任何指针。
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let _token = OwnedHandle::from_raw_handle(token);
        if GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut len,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize);
        Ok(format!(r"Local\Glosel.Desktop.{bytes:02x?}"))
    }
}

/// 只在当前交互会话和用户内排他。最后一个句柄关闭后系统回收标识。
pub struct Instance {
    _handle: OwnedHandle,
}

impl Instance {
    /// 已有实例时返回 None，其他系统错误不得当作首次启动处理。
    pub fn acquire() -> io::Result<Option<Self>> {
        Self::named(&instance_name()?)
    }

    fn named(name: &str) -> io::Result<Option<Self>> {
        let name = wide(Path::new(name))?;
        // SAFETY: 名称以 NUL 结束，默认安全属性，不获取互斥体所有权。
        // 新建和已存在两种成功路径均返回需要释放的独立句柄。
        unsafe {
            let raw = CreateMutexW(ptr::null(), 0, name.as_ptr());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let handle = OwnedHandle::from_raw_handle(raw);
            Ok((!exists).then_some(Self { _handle: handle }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_and_failed_startup_release_instance_handles() {
        let name = format!("{}.test.{}", instance_name().unwrap(), std::process::id());
        let fail = || -> io::Result<()> {
            let _first = Instance::named(&name)?.unwrap();
            assert!(Instance::named(&name)?.is_none());
            Err(io::Error::other("模拟初始化失败"))
        };
        assert!(fail().is_err());
        assert!(Instance::named(&name).unwrap().is_some());
    }
}
