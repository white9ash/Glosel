# Glosel

[![Windows CI](https://github.com/white9ash/Glosel/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/white9ash/Glosel/actions/workflows/ci.yml)　Windows x64 · 开发预览 · [MIT](LICENSE)

**在原文旁查词，按 Esc 继续阅读。** Glosel 是一款用 Rust 和 GPUI 开发的 Windows 划词翻译工具。读网页、论文或代码时，选中文字，点击「T」或按 <kbd>Alt</kbd> + <kbd>Q</kbd> 查看结果。选中文字或出现图标时，Glosel 不会发起翻译请求。

[快速开始](#快速开始) · [安装与恢复](docs/user/installation.md) · [使用手册](docs/user/usage.md) · [配置与隐私](docs/user/privacy.md) · [故障排查](docs/user/troubleshooting.md) · [变更日志](CHANGELOG.md)

| 阅读场景 | 可以怎么用 |
| --- | --- |
| 遇到生词 | 用本地 ECDICT 查英文单词和短语，听原文发音，收藏到生词本。支持 CSV 和 JSON 导入导出 |
| 阅读代码 | 选中 `user_name` 时按 `user name` 查词。也支持驼峰拆分和词形还原 |
| 阅读长句 | 配置翻译服务后按需翻译整句。OpenAI 兼容服务支持流式显示，切窗或重新划词会取消旧查询 |

## 快速开始

**先体验弹窗，无需词库或 API Key。** 演示使用固定的中英样例，不请求在线翻译。实际划词请继续看[第一次查词](#第一次查词)。

### 已有 Windows 便携预览包

1. 退出已运行的 Glosel。[核对 ZIP 摘要](docs/user/installation.md#校验与首次启动)，完整解压到可写的空目录。当前预览包未签名。
2. 双击 `Glosel\Demo.cmd`，或在 `Glosel` 目录的 PowerShell 中运行 `.\glosel.exe --demo`。
3. 看到 **Read at your own pace.** 和「按自己的节奏阅读。」后，试着拖动标题、滚动或选中正文，按 <kbd>Esc</kbd> 退出。点击「复制」会覆盖系统剪贴板。

### 从源码运行

在 Windows x64 上安装 Git、Rustup、Python 3.10+（构建内嵌 VSIX）、Visual Studio 的「使用 C++ 的桌面开发」工作负载及 Windows SDK。使用 MSVC 工具链，在 PowerShell 中运行以下命令。首次构建会下载[指定的 Rust 工具链](rust-toolchain.toml)和依赖。

```powershell
git clone https://github.com/white9ash/Glosel.git
Set-Location Glosel
cargo build --locked --release -p glosel
.\target\release\glosel.exe --demo
```

也可以[自行构建便携预览包](docs/developer/phase-3-releases.md#开发预览包)。公开发行文件以 [GitHub Releases](https://github.com/white9ash/Glosel/releases) 为准。

### 第一次查词

1. **启动常驻模式。** 打开 `Glosel\glosel.exe`，源码版运行 `.\target\release\glosel.exe`。首次引导选择「仅本地词典」。
2. **安装离线词库。** 点「打开 ECDICT 页面」，按[准备步骤](docs/user/usage.md#准备离线词库)获取指定版本的 `ecdict.csv` 并保留许可。回到引导，选择该文件，点「安装并进入托盘」。也可选择已有词库包目录。程序不附词库，跳过且本机无库时无法离线查词，可在缺库弹窗点「安装词库」补装。
3. **验证结果。** 用记事本打开[样例](fixtures/Glosel-P13.txt)，也可以直接输入 `bilingual`。选中这个词，按 <kbd>Alt</kbd> + <kbd>Q</kbd>。使用示例词库应看到「双语的」。点击「收藏」后，左击托盘图标即可查看生词本。右击托盘图标可打开设置或退出。

> 源码版默认与安装版共用数据，已有在线配置会继续生效。新装时默认勾选登录启动，可在保存前关闭。想独立试用，可选用[便携模式](docs/user/installation.md#选择运行方式)。

## 联网与兼容性

- **默认离线。** 模拟复制默认关闭。整句翻译需要另选服务。点击「T」和按快捷键共用服务配置，允许按序转交后，同一原文可能发送给多个服务。启用在线录音后，点击口音按钮才会请求单词音频。详见[数据去向](docs/user/privacy.md#哪些动作会发送数据)。
- **翻译服务。** Google 网页翻译为实验选项，原文进入请求 URL，实测曾遇限流。选用 Google 服务时，译文由 Google Translate 自动生成。[Google Cloud](https://cloud.google.com/translate) 和 [OpenAI 兼容服务](docs/user/usage.md#多服务配置)需要自备凭据，可能计费，真实账户仍待验证。请将密钥保存在 [Windows 凭据管理器](docs/user/usage.md#独立服务凭据)。
- **系统与应用。** 已测 Windows 11 x64 单屏 125% 缩放，Windows 10 22H2 和多屏仍待验证。VS Code 取词默认关闭，可在「设置 → 取词与权限」开启并安装[原生扩展](integrations/vscode/README.md)，Edge PDF 末词和跨行选区未出现图标时，可按 Alt+Q 检查是否能[单次复制查词](docs/safe-copy.md#edge-pdf-单次授权)。详见[兼容性与排查办法](docs/user/troubleshooting.md#应用兼容性)。

## 反馈与贡献

Glosel 由个人维护。欢迎在 [Issues](https://github.com/white9ash/Glosel/issues/new/choose) 描述问题或建议，小改动可[直接提交 PR](CONTRIBUTING.md)。安全和隐私问题请[私下报告](SECURITY.md)。

[文档目录](docs/README.md) · [路线图](docs/roadmap.md) · [技术架构](docs/architecture.md) · [第三方声明](docs/third-party.md)

Glosel 自有代码和文档采用 [MIT 许可证](LICENSE)。分发版运行 `glosel.exe --licenses` 可离线查看许可文本。[词库、录音与在线服务](docs/source-acceptance.md#p3-31-来源与交付清单)各有使用条件。
