//! 应用版本和 GitHub 正式发布信息。纯解析和比较，不发起请求或打开浏览器。
use semver::Version;
use serde::Deserialize;
use std::cmp::Ordering;
use thiserror::Error;

/// 关于窗口、命令行和升级判定共用工作区版本。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 关于窗口和命令行共用的产品名称与版本。
pub const PRODUCT: &str = concat!("Glosel ", env!("CARGO_PKG_VERSION"));

/// 正式发布渠道，地址只来自构建时确认的仓库。
#[derive(Clone, Copy)]
pub struct Channel {
    repository: &'static str,
}

/// 官方 GitHub Releases 渠道。运行时配置和远程响应均不能切换仓库。
pub const OFFICIAL: Channel = Channel {
    repository: "white9ash/Glosel",
};

/// 发布信息不可信时只返回分类，不回显响应正文或服务器提供的 URL。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ReleaseError {
    /// 响应不是有效的 GitHub Release 对象。
    #[error("发布信息格式无效")]
    InvalidMetadata,
    /// 版本或标签不满足约定。
    #[error("版本号格式无效")]
    InvalidVersion,
    /// 正式渠道不展示草稿和预发布版。
    #[error("未获得正式发布版本")]
    NotStable,
    /// 地址不属于预先确认的仓库和版本。
    #[error("发布页地址与仓库或版本不一致")]
    UntrustedPage,
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    html_url: String,
}

/// 通过渠道与标签检查的正式版。页面地址始终在本地构造。
#[derive(Debug, Eq, PartialEq)]
pub struct Release {
    version: Version,
    page: String,
}

impl Release {
    /// 不带标签前缀的正式版本号。
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// 仅供用户主动选择后打开的发布页。
    pub fn page(&self) -> &str {
        &self.page
    }

    /// 远程版本相对于本地的优先级。构建元数据不参与排序。
    pub fn compare_to(&self, local: &str) -> Result<Ordering, ReleaseError> {
        let local = Version::parse(local).map_err(|_| ReleaseError::InvalidVersion)?;
        Ok(self.version.cmp_precedence(&local))
    }
}

impl Channel {
    /// 获取最新正式版的固定 API 地址。
    pub fn latest_url(self) -> String {
        format!(
            "https://api.github.com/repos/{}/releases/latest",
            self.repository
        )
    }

    /// 只接受稳定版标签及精确匹配的发布页。允许 GitHub 增加无关字段。
    pub fn parse(self, bytes: &[u8]) -> Result<Release, ReleaseError> {
        let data: Metadata =
            serde_json::from_slice(bytes).map_err(|_| ReleaseError::InvalidMetadata)?;
        if data.draft || data.prerelease {
            return Err(ReleaseError::NotStable);
        }
        let version = data
            .tag_name
            .strip_prefix('v')
            .and_then(|s| Version::parse(s).ok())
            .ok_or(ReleaseError::InvalidVersion)?;
        if !version.pre.is_empty() {
            return Err(ReleaseError::NotStable);
        }
        if !version.build.is_empty()
            || [version.major, version.minor, version.patch]
                .into_iter()
                .any(|part| part > u16::MAX.into())
        {
            return Err(ReleaseError::InvalidVersion);
        }
        let page = format!(
            "https://github.com/{}/releases/tag/v{version}",
            self.repository
        );
        if page != data.html_url {
            return Err(ReleaseError::UntrustedPage);
        }
        Ok(Release { version, page })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SAMPLE: Channel = Channel {
        repository: "example/Glosel",
    };

    fn metadata(tag: &str) -> Value {
        json!({
            "tag_name": tag, "prerelease": false, "draft": false,
            "html_url": format!("https://github.com/example/Glosel/releases/tag/{tag}"),
            "name": "v99.0.0", "body": "not a version"
        })
    }

    fn parse(value: Value) -> Result<Release, ReleaseError> {
        SAMPLE.parse(value.to_string().as_bytes())
    }

    #[test]
    fn c21_compares_numeric_components_and_precedence() {
        let release = parse(metadata("v1.10.0")).unwrap();
        for (local, expected) in [
            ("1.9.0", Ordering::Greater),
            ("0.99.99", Ordering::Greater),
            ("1.10.0-rc.10", Ordering::Greater),
            ("1.10.0", Ordering::Equal),
            ("1.10.0+build.2", Ordering::Equal),
            ("1.10.1", Ordering::Less),
            ("1.11.0-beta.1", Ordering::Less),
            ("2.0.0", Ordering::Less),
        ] {
            assert_eq!(release.compare_to(local), Ok(expected), "{local}");
        }
        assert_eq!(release.compare_to("1.9"), Err(ReleaseError::InvalidVersion));
        assert_eq!(release.version().to_string(), "1.10.0");
    }

    #[test]
    fn c21_rejects_drafts_preview_tags_and_invalid_versions() {
        for flag in ["draft", "prerelease"] {
            let mut data = metadata("v1.10.0");
            data[flag] = json!(true);
            assert_eq!(parse(data), Err(ReleaseError::NotStable));
        }
        assert_eq!(parse(metadata("v2.0.0-rc.1")), Err(ReleaseError::NotStable));
        for tag in [
            "1.2.3",
            "V1.2.3",
            "v01.0.0",
            "v1.2",
            "v1.0.0 ",
            "v1.0.0+1",
            "v65536.0.0",
        ] {
            assert_eq!(
                parse(metadata(tag)),
                Err(ReleaseError::InvalidVersion),
                "{tag}"
            );
        }
        assert!(parse(metadata("v65535.65535.65535")).is_ok());
        assert_eq!(
            parse(json!({"tag_name":"v1.2.3"})),
            Err(ReleaseError::InvalidMetadata)
        );
        assert_eq!(SAMPLE.parse(b"["), Err(ReleaseError::InvalidMetadata));
    }

    #[test]
    fn c21_pins_repository_and_tag_page() {
        assert_eq!(
            OFFICIAL.latest_url(),
            "https://api.github.com/repos/white9ash/Glosel/releases/latest"
        );
        assert_eq!(
            SAMPLE.latest_url(),
            "https://api.github.com/repos/example/Glosel/releases/latest"
        );
        let mut data = metadata("v1.0.0");
        let release = parse(data.clone()).unwrap();
        assert_eq!(
            release.page(),
            "https://github.com/example/Glosel/releases/tag/v1.0.0"
        );
        for wrong in [
            "http://github.com/example/Glosel/releases/tag/v1.0.0",
            "https://github.com/other/Glosel/releases/tag/v1.0.0",
            "https://github.com/example/Glosel/releases/tag/v2.0.0",
            "https://github.com.example.org/example/Glosel/releases/tag/v1.0.0",
            "https://github.com/example/Glosel/releases/tag/v1.0.0?redirect=elsewhere",
        ] {
            data["html_url"] = json!(wrong);
            assert_eq!(parse(data.clone()), Err(ReleaseError::UntrustedPage));
        }
    }
}
