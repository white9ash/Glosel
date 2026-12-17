//! VS Code 扩展只在收到已认证的本机请求后读取编辑器。每次请求使用独立连接。
use crate::{Foreground, SelectionError, SelectionSnapshot, SelectionSource, copy::image_path};
use glosel_core::config::is_vscode;
use std::{
    env, fs, io,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::ClientOptions,
};
use windows_sys::Win32::System::{Pipes::GetNamedPipeServerProcessId, Threading::CREATE_NO_WINDOW};
use zeroize::Zeroizing;

/// 预览只返回版本，点击必须提交原版本。快捷键直接读取当前有效选区。
#[derive(Clone, Copy)]
pub enum Request {
    /// 仅检查图标候选。
    Preview,
    /// 用户点击图标，复核选区。
    Verify([u8; 16]),
    /// 用户主动请求当前编辑器的选区。
    Hotkey,
}

const MAX_FRAME: usize = 16 + 65536;
fn bridge_path() -> io::Result<PathBuf> {
    let dir = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("Glosel").join("VSCode"))
}

// 端点文件只有两个进程号和 32 字节随机凭据。管道名始终由本机进程号构造。
fn exchange(target: Option<Foreground>, request: Option<Request>) -> io::Result<Vec<u8>> {
    let mut record = Zeroizing::new([0u8; 40]);
    let mut file = fs::File::open(bridge_path()?.join("active-v1"))?;
    io::Read::read_exact(&mut file, record.as_mut())?;
    let pid = u32::from_le_bytes(
        record[0..4]
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidData)?,
    );
    let main = u32::from_le_bytes(
        record[4..8]
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidData)?,
    );
    let path = image_path(pid)
        .filter(|p| is_vscode(p))
        .ok_or(io::ErrorKind::NotConnected)?;
    if let Some(target) = target
        && (main != target.process || target.app_path().as_ref() != Some(&path))
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    transact(pid, &path, target, &record[8..], request)
}

fn transact(
    pid: u32,
    path: &str,
    target: Option<Foreground>,
    secret: &[u8],
    request: Option<Request>,
) -> io::Result<Vec<u8>> {
    let mut message = Zeroizing::new([0u8; 49]);
    message[..32].copy_from_slice(secret);
    message[32] = match request {
        None => b'S',
        Some(Request::Hotkey) => b'H',
        Some(Request::Preview) => b'P',
        Some(Request::Verify(id)) => {
            message[33..].copy_from_slice(&id);
            b'V'
        }
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let mut pipe = ClientOptions::new().open(format!(r"\\.\pipe\glosel-vscode-{pid}"))?;
        let mut peer = 0;
        // SAFETY: 管道由当前局部变量独占持有，peer 是有效的可写进程号。
        if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut peer) } == 0
            || peer != pid
            || image_path(peer).as_deref() != Some(path)
            || target.is_some_and(|t| !t.is_current())
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        tokio::time::timeout(Duration::from_millis(450), async {
            pipe.write_all(&message[..]).await?;
            let size = pipe.read_u32_le().await? as usize;
            if size > MAX_FRAME {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut body = vec![0; size];
            pipe.read_exact(&mut body).await?;
            Ok(body)
        })
        .await
        .map_err(|_| io::ErrorKind::TimedOut)?
    })
}

fn decode(request: Request, body: &[u8]) -> Result<SelectionSnapshot, SelectionError> {
    if body.is_empty() {
        return Err(SelectionError::Empty);
    }
    let (id, bytes) = body
        .split_first_chunk::<16>()
        .ok_or(SelectionError::Changed)?;
    if body.len() > MAX_FRAME
        || matches!(request,Request::Verify(expected) if expected!=*id)
        || matches!(request, Request::Preview) != bytes.is_empty()
    {
        return Err(SelectionError::Changed);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| SelectionError::Changed)?;
    if !bytes.is_empty() && text.trim().is_empty() {
        return Err(SelectionError::Empty);
    }
    Ok(SelectionSnapshot {
        text: text.into(),
        source: SelectionSource::VsCode(*id),
        bounds: Vec::new(),
    })
}

impl Foreground {
    /// 只在后台线程调用。扩展断开、窗口改变均不会转入 UIA 或模拟复制。
    pub fn read_vscode(self, request: Request) -> Result<SelectionSnapshot, SelectionError> {
        let body =
            exchange(Some(self), Some(request)).map_err(|_| SelectionError::EditorUnavailable)?;
        if !self.is_current() {
            return Err(SelectionError::Changed);
        }
        decode(request, &body)
    }
}

/// 检查最近的本地扩展宿主。只发送探活请求，不读取任何选区。
pub fn connected() -> bool {
    exchange(None, None).is_ok_and(|body| body == b"OK")
}

// 新版 Windows 安装把资源放在版本目录。只从官方启动脚本取十六进制目录名，
// 不执行脚本，也不接受任意相对路径。
fn cli(root: &std::path::Path) -> Option<PathBuf> {
    const CLI: &str = "resources/app/out/cli.js";
    let direct = root.join(CLI);
    if direct.is_file() {
        return Some(direct);
    }
    let script = fs::read_to_string(root.join("bin/code.cmd")).ok()?;
    let version = version_folder(&script)?;
    let file = root.join(version).join(CLI);
    file.is_file().then_some(file)
}

fn version_folder(script: &str) -> Option<&str> {
    script
        .split(r"%~dp0..\")
        .filter_map(|tail| tail.split_once(r"\resources\app\out\cli.js"))
        .map(|(prefix, _)| prefix)
        .find(|value| {
            (7..=40).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// 使用稳定版自带的 CLI 安装随程序构建的 VSIX。仅在用户主动点击时执行。
pub fn install(package: &[u8]) -> io::Result<()> {
    if package.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let (root, script) = [
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Programs")),
        env::var_os("ProgramFiles").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_absolute())
    .map(|p| p.join("Microsoft VS Code"))
    .filter(|p| p.join("Code.exe").is_file())
    .find_map(|p| cli(&p).map(|script| (p, script)))
    .ok_or(io::ErrorKind::NotFound)?;
    let dir = bridge_path()?;
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("glosel-selection-{}.vsix", std::process::id()));
    let mut file = fs::File::create_new(&path)?;
    let result = (|| {
        io::Write::write_all(&mut file, package)?;
        drop(file);
        let status = Command::new(root.join("Code.exe"))
            .env("ELECTRON_RUN_AS_NODE", "1")
            .env_remove("VSCODE_DEV")
            .arg(script)
            .arg("--install-extension")
            .arg(&path)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("扩展安装失败"))
        }
    })();
    let _ = fs::remove_file(path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versioned_cli_only_accepts_a_build_id() {
        assert_eq!(
            version_folder(
                r#""%~dp0..\Code.exe" "%~dp0..\c1c08d4bc3\resources\app\out\cli.js" %*"#
            ),
            Some("c1c08d4bc3")
        );
        assert_eq!(
            version_folder(r"%~dp0..\..\outside\resources\app\out\cli.js"),
            None
        );
    }

    #[test]
    fn c02_vscode_local_pipe() {
        use tokio::net::windows::named_pipe::ServerOptions;
        let pid = std::process::id();
        let path = image_path(pid).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let server = rt.block_on(async {
            ServerOptions::new()
                .first_pipe_instance(true)
                .create(format!(r"\\.\pipe\glosel-vscode-{pid}"))
                .unwrap()
        });
        let worker = std::thread::spawn(move || {
            rt.block_on(async move {
                let mut server = server;
                server.connect().await.unwrap();
                let mut request = [0; 49];
                server.read_exact(&mut request).await.unwrap();
                assert_eq!(&request[..32], &[9; 32]);
                assert_eq!(request[32], b'V');
                assert_eq!(&request[33..], &[7; 16]);
                server.write_u32_le(18).await.unwrap();
                server.write_all(&[7; 16]).await.unwrap();
                server.write_all(b"ok").await.unwrap();
                let mut end = [0];
                let _ = server.read(&mut end).await;
            })
        });
        let request = Request::Verify([7; 16]);
        let body = transact(pid, &path, None, &[9; 32], Some(request)).unwrap();
        assert_eq!(decode(request, &body).unwrap().text, "ok");
        worker.join().unwrap();
    }

    #[test]
    fn c02_vscode_native_selection() {
        let id = [7; 16];
        let mut body = id.to_vec();
        assert!(decode(Request::Preview, &body).unwrap().text.is_empty());
        assert!(decode(Request::Hotkey, &body).is_err());
        body.extend_from_slice("  选区🦀\r\nsecond".as_bytes());
        assert_eq!(
            decode(Request::Verify(id), &body).unwrap().text,
            "  选区🦀\r\nsecond"
        );
        assert!(decode(Request::Preview, &body).is_err());
        assert!(decode(Request::Verify([8; 16]), &body).is_err());
        assert!(decode(Request::Hotkey, &[0xff; 17]).is_err());
        assert!(decode(Request::Hotkey, &[32; 17]).is_err());
        assert!(decode(Request::Hotkey, &[0; 10]).is_err());
        assert!(decode(Request::Hotkey, &vec![1; MAX_FRAME + 1]).is_err());
    }
}
