//! 仅按用户主动操作启动 VS Code，不修改编辑器设置或重启已有进程。
use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn executable(
    local: Option<PathBuf>,
    system: Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    [local.map(|dir| dir.join("Programs")), system]
        .into_iter()
        .flatten()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("Microsoft VS Code").join("Code.exe"))
        .find(|path| exists(path))
}

fn launch_command(exe: &Path, isolated: Option<(&Path, &Path)>) -> io::Result<Command> {
    let mut command = Command::new(exe);
    command
        .arg("--force-renderer-accessibility=complete")
        // 已有进程可能忽略启动参数。经 UIA 访问后，新窗口可重新检测辅助功能。
        .arg("--new-window")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some((dir, file)) = isolated {
        if !dir.is_absolute() || !file.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        command
            .arg("--user-data-dir")
            .arg(dir.join("profile"))
            .arg("--extensions-dir")
            .arg(dir.join("extensions"))
            .args([
                "--disable-extensions",
                "--skip-welcome",
                "--skip-release-notes",
            ])
            .arg(file);
    }
    Ok(command)
}

fn installed() -> Option<PathBuf> {
    executable(
        env::var_os("LOCALAPPDATA").map(PathBuf::from),
        env::var_os("ProgramFiles").map(PathBuf::from),
        Path::is_file,
    )
}

/// 仅当来源与托盘会启动的稳定版路径相同时，在取词提示中提供新窗口入口。
/// 启动始终重新查找默认安装位置，不执行选区来源提供的路径。
pub fn is_installed_vscode(path: &str) -> bool {
    installed().is_some_and(|exe| exe.as_os_str().eq_ignore_ascii_case(path))
}

/// 在默认安装位置新开稳定版窗口，并为新进程请求辅助功能支持。
/// 隔离验收可指定独立目录和公开样例文件，不继承个人扩展。
pub fn launch_vscode(isolated: Option<(&Path, &Path)>) -> io::Result<()> {
    let exe = installed().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "未在默认安装位置找到 VS Code 稳定版",
        )
    })?;
    launch_command(&exe, isolated)?.spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c02_vscode_uses_installed_executable_and_process_only_accessibility() {
        let system = PathBuf::from(r"C:\Program Files");
        let code = executable(Some(".".into()), Some(system.clone()), |_| true).unwrap();
        assert_eq!(code, system.join(r"Microsoft VS Code\Code.exe"));
        assert!(executable(None, None, |_| true).is_none());
        assert!(executable(None, Some(system), |_| false).is_none());
        let command = launch_command(&code, None).unwrap();
        assert_eq!(command.get_program(), code);
        assert!(
            command
                .get_args()
                .eq(["--force-renderer-accessibility=complete", "--new-window"])
        );
        let dir = Path::new(r"C:\Test Data");
        let file = dir.join("example text.txt");
        let isolated = launch_command(&code, Some((dir, &file))).unwrap();
        assert_eq!(isolated.get_args().last(), Some(file.as_os_str()));
        assert_eq!(
            isolated
                .get_args()
                .filter(|arg| *arg == "--new-window")
                .count(),
            1
        );
        assert!(isolated.get_args().any(|arg| arg == "--disable-extensions"));
        assert!(launch_command(&code, Some((dir, Path::new("--bad")))).is_err());
    }
}
