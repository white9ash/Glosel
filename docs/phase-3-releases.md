# P3-7.1　应用版本与 GitHub Releases

2026-12-15 · [任务清单](phase-3-tasks.md) · [分发与升级](phase-3-distribution.md) · [官方发布页](https://github.com/white9ash/Glosel/releases)

**C21 通过。** 本轮确定版本规则并验证离线判定和本机原型。推送源码不会创建标签或发布 Release。手动联网检查和浏览器跳转属于 P3-7.2、P3-7.3。

## 版本来源

唯一版本号位于[工作区 Cargo.toml](../Cargo.toml) 的 `workspace.package.version`，四个 crate 均继承此值。当前为 `0.1.0`。路线图上的 v0.9、v1.0 表示里程碑，不能据此改动程序版本。修改版本时同步 Cargo.lock 中的工作区条目。已发布内容有变化时递增版本，避免同号不同程序。

[核心模块](../crates/glosel-core/src/release.rs)用 Cargo 编译期版本生成产品标题。「关于 Glosel」、独立的 `glosel.exe --about` 和 `glosel.exe --version`（简写 `-V`）共用标题。独立入口不依赖现有配置，不注册热键，不发起更新请求。

[两种打包脚本的共用检查](../scripts/windows_package.py)读取 `cargo metadata --locked --offline --no-deps`，拒绝工作区版本不一致，并核对实际程序的 `--version` 输出。安装器的数字文件版本为 `X.Y.Z.0`，显示版本、产品版本和卸载登记使用 `X.Y.Z`。

| 对象 | 规则 | 以当前版本为例 |
| --- | --- | --- |
| 关于和命令行 | 产品名加版本号 | `Glosel 0.1.0` |
| Git 标签和 Release 标题 | 小写 v 加三段式版本，标题加产品名 | `v0.1.0`、`Glosel v0.1.0` |
| 正式便携包 | 标签、平台、架构和用途 | `Glosel-v0.1.0-windows-x86_64-portable.zip` |
| 正式安装包 | 标签、平台、架构和用途 | `Glosel-v0.1.0-windows-x86_64-installer.exe` |
| 本机原型 | 扩展名前加 `-prototype` | `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` |
| 摘要 | 完整文件名后加 `.sha256` | 每行包含小写摘要、两个空格和完整文件名 |

默认生成原型。两个脚本都支持显式传入 `--release-tag vX.Y.Z`，仅当标签与工作区严格相等时生成正式命名的本地文件。参数只负责校验和命名，不创建 Git 标签、不签名、不上传。发布前须另行检查标签指向已验收提交、许可和候选包摘要。当前两种 Windows 打包均只接受纯数字三段式正式版本，每段 0–65535，无前导零。预发布构建可从源码运行，不作为正式更新候选。

## 元数据与比较

正式渠道固定为 [white9ash/Glosel](https://github.com/white9ash/Glosel) 的 [GitHub Releases 最新正式发布接口](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)。使用 `GET https://api.github.com/repos/white9ash/Glosel/releases/latest`。公开接口无需翻译凭据。客户端不根据远程仓库地址、用户配置或响应正文切换渠道。

以下为离线格式样例，未表示该版本已发布。

```json
{
  "tag_name": "v1.10.0",
  "draft": false,
  "prerelease": false,
  "html_url": "https://github.com/white9ash/Glosel/releases/tag/v1.10.0"
}
```

- 四个字段均必填，允许其他 GitHub 字段。只从 `tag_name` 解析版本。草稿、预发布标记、预发布后缀、构建后缀、无效版本和错误地址均不能触发新版提示。缺少正式发布或检查失败时不得声称已是最新版。
- 按[语义化版本 2.0](https://semver.org/) 比较本地与远端。复用 Cargo.lock 已锁定的跨平台 `semver`，无新增系统组件。只在远端严格更高时提示。数字分段比较，`1.10.0` 高于 `1.9.0`。本地 `1.10.0-rc.10` 可以升级到 `1.10.0`，本地 `1.11.0-beta.1` 不回退到 `1.10.0`，本地 `1.10.0+build.2` 与 `1.10.0` 同优先级。
- 仅接受与本地构造的 `https://github.com/white9ash/Glosel/releases/tag/vX.Y.Z` 逐字匹配的 `html_url`。不采用响应中的下载地址或任意链接。P3-7.2 从关于窗口主动检查，单独处理超时、取消、失败和用户确认打开发布页。启动、普通查询和词库更新不触发应用检查。

## C21 验收记录

Windows 11 x64，Rust 1.100.1，基于 `6afd9ed` 加本轮变更。独立桌面验证使用本轮 ZIP 解压后的 `--about`。标题实际显示 `Glosel 0.1.0`，文字完整，关闭后退出，未生成便携配置。安装包的文件版本与产品版本均为 `0.1.0`。未运行常规安装程序。

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `glosel.exe` | 22,213,120 | `CCB23590D037C8072FD9965871C9387A4B75790A5FDE8950877DE897F7794D08` |
| `Glosel-v0.1.0-windows-x86_64-portable-prototype.zip` | 8,755,665 | `8FE474091CA6DF7798630FD4A9D4E759DB9DAD8C124885FF8E7FE607607B6FB8` |
| `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` | 8,839,377 | `17EE2B47F8C01D8AF9930D9709FB54BD2DE28C042D34A693934FEC2783A8D1BB` |

- `./scripts/check-phase1.ps1` 通过格式、Clippy、326 项测试和 136 组代表用例。30 项专项默认跳过。C21 覆盖版本优先级、正式渠道过滤、固定发布页和命令行输出。
- `python -I -X utf8 scripts/test_windows_package.py` 的 3 组测试通过，覆盖正式包与原型命名、四个 crate 应遵循的版本一致性、标签拒绝及 Windows 数字范围。
- 便携演练最初在子进程退出后移动目录或替换程序时遇到 WinError 5。仅在确认退出的正常路径对短暂占用最多重试两秒。主动占用的反向用例仍要求首次即拒绝。重跑 C18 便携移动、C19 隔离安装卸载和 C20 双模式升级恢复通过。未改变这些用例的真实环境待验范围。
