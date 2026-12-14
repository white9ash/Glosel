//! 词库发布包。当前只接受用户指定的本机目录和固定地址的回环服务。
use reqwest::{Client, redirect::Policy};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_MANIFEST: u64 = 4096;
const MAX_DATABASE: u64 = 128 * 1024 * 1024;

/// 错误不附带 URL、响应和本机路径。
#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    /// 未开放外部发布源。
    #[error("请指定本机词库目录或 http://127.0.0.1:端口")]
    Source,
    /// 传输失败或 HTTP 状态异常。
    #[error("回环词库下载失败或超时")]
    Download,
    /// 版本、大小或摘要格式无效。
    #[error("词库版本清单无效")]
    Manifest,
    /// 内容与声明不符。
    #[error("词库大小或 SHA-256 校验失败")]
    Integrity,
    /// 本机读写失败。
    #[error("无法读写词库文件")]
    File(#[from] io::Error),
}

type Result<T> = std::result::Result<T, PackageError>;

/// 发布源的目录或回环端口。不接受重定向、代理或清单内的任意地址。
pub struct PackageSource(Source);

enum Source {
    Local(PathBuf),
    Loopback(Client, u16),
}

/// 与本地激活记录共用的版本和完整性信息。
#[derive(Clone, PartialEq, Eq)]
pub struct Release {
    version: u64,
    bytes: u64,
    digest: String,
}

impl Release {
    /// 校验并读取已安装版本记录。
    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_MANIFEST + 1)
            .read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    fn parse(input: &[u8]) -> Result<Self> {
        use PackageError::Manifest;
        if input.len() as u64 > MAX_MANIFEST {
            return Err(Manifest);
        }
        let json: serde_json::Value = serde_json::from_slice(input).map_err(|_| Manifest)?;
        let version = json["version"]
            .as_u64()
            .filter(|v| *v > 0)
            .ok_or(Manifest)?;
        let bytes = json["bytes"]
            .as_u64()
            .filter(|b| (1..=MAX_DATABASE).contains(b))
            .ok_or(Manifest)?;
        let hash = json["sha256"]
            .as_str()
            .filter(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or(Manifest)?;
        Ok(Self {
            version,
            bytes,
            digest: hash.to_ascii_lowercase(),
        })
    }

    /// 只保存经过校验的字段。
    pub fn encode(&self) -> String {
        serde_json::json!({"version": self.version, "bytes": self.bytes, "sha256": self.digest})
            .to_string()
    }

    /// 单调递增的发布编号。
    pub fn version(&self) -> u64 {
        self.version
    }

    /// 只由数字和十六进制摘要生成文件名。
    pub fn filename(&self) -> String {
        format!("ecdict-{}-{}.sqlite", self.version, self.digest)
    }

    /// 从本机精简库构建清单，测试和安装共用字节计数与摘要算法。
    pub fn for_database(version: u64, path: &Path) -> Result<Self> {
        use std::fmt::Write as _;
        let file = File::open(path)?;
        let bytes = file.metadata()?.len();
        if version == 0 || !(1..=MAX_DATABASE).contains(&bytes) {
            return Err(PackageError::Manifest);
        }
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut input = file.take(bytes + 1);
        loop {
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if input.limit() != 1 {
            return Err(PackageError::Integrity);
        }
        let mut digest = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(&mut digest, "{byte:02x}").map_err(|_| PackageError::Integrity)?;
        }
        Ok(Self {
            version,
            bytes,
            digest,
        })
    }

    /// 发布前重新读取文件，避免用内存中的摘要代替磁盘内容校验。
    pub fn verify(&self, path: &Path) -> Result<()> {
        if Self::for_database(self.version, path)? != *self {
            return Err(PackageError::Integrity);
        }
        Ok(())
    }
}

impl PackageSource {
    /// 本地目录可用相对路径。只接受本机普通路径，禁用网络共享和设备路径。
    pub fn new(value: &str) -> Result<Self> {
        if let Some(port) = value.strip_prefix("http://127.0.0.1:") {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(PackageError::Source)?;
            let client = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| PackageError::Download)?;
            Ok(Self(Source::Loopback(client, port)))
        } else {
            let path = Path::new(value);
            if value.is_empty()
                || value.contains("://")
                || value.replace('\\', "/").starts_with("//")
                || !path.is_dir()
            {
                return Err(PackageError::Source);
            }
            Ok(Self(Source::Local(path.to_owned())))
        }
    }

    /// 检查更新只读清单，不读取选区，也不下载数据库。
    pub async fn check(&self) -> Result<Release> {
        let mut data = Vec::new();
        self.fetch("manifest.json", MAX_MANIFEST, &mut data).await?;
        Release::parse(&data)
    }

    /// 流式写入调用方提供的临时文件，调用方负责同步、重新校验和切换。
    pub async fn download(&self, release: &Release, file: &mut File) -> Result<()> {
        self.fetch("ecdict-p03.sqlite", release.bytes, file).await?;
        file.sync_all()?;
        Ok(())
    }

    async fn fetch(&self, name: &str, max: u64, writer: &mut impl Write) -> Result<()> {
        match &self.0 {
            Source::Local(directory) => {
                let mut file = File::open(directory.join(name))?.take(max + 1);
                if io::copy(&mut file, writer)? > max {
                    return Err(PackageError::Integrity);
                }
            }
            Source::Loopback(client, port) => {
                let mut response = client
                    .get(format!("http://127.0.0.1:{port}/{name}"))
                    .send()
                    .await
                    .map_err(|_| PackageError::Download)?;
                if response.status() != reqwest::StatusCode::OK {
                    return Err(PackageError::Download);
                }
                let mut left = max;
                while let Some(chunk) =
                    response.chunk().await.map_err(|_| PackageError::Download)?
                {
                    left = left
                        .checked_sub(chunk.len() as u64)
                        .ok_or(PackageError::Integrity)?;
                    writer.write_all(&chunk)?;
                }
            }
        }
        Ok(())
    }
}
