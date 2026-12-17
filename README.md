# Glosel

[![Windows CI](https://github.com/white9ash/Glosel/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/white9ash/Glosel/actions/workflows/ci.yml)　Windows x64 · 开发预览 · [MIT](LICENSE)

Glosel 是一款用 Rust 和 GPUI 开发的 Windows 划词翻译工具。读网页、论文或代码时，选中文字，点击「T」或按 <kbd>Alt</kbd> + <kbd>Q</kbd>，就能在原文旁查看结果。按 <kbd>Esc</kbd> 收起弹窗，继续阅读。

**默认只查本地词典。** 仅选中文字或看到「T」时，Glosel 不查词、不模拟复制，也不发送翻译请求。

[快速开始](#快速开始) · [第一次查词](#第一次查词) · [应用兼容性](#应用兼容性) · [配置与隐私](docs/user/privacy.md) · [故障排查](docs/user/troubleshooting.md) · [变更日志](CHANGELOG.md)

- **查单词和短语**　用本地 ECDICT 查看释义，点击英式或美式按钮听发音。点星标收藏到[生词本](docs/user/usage.md#词典与生词本)，支持搜索和 CSV、JSON 导入导出。
- **读代码**　选中 `user_name` 时按 `user name` 查词。也支持驼峰拆分和词形还原。
- **译整句**　配置[翻译服务](docs/user/usage.md#多服务配置)后即可查询长句。OpenAI 兼容服务支持流式显示。重新划词、切换窗口或关闭弹窗会取消旧查询。

## 快速开始

下列两种方式都能启动离线演示，无需词库或 API Key。演示会显示 **Read at your own pace.** 和「按自己的节奏阅读。」按 <kbd>Esc</kbd> 退出演示后，启动[常驻模式](#第一次查词)即可在其他应用中划词。

### 已有 Windows 便携预览包

退出已运行的 Glosel，[核对 ZIP 摘要](docs/user/installation.md#校验与首次启动)，完整解压到可写的空目录，双击 `Glosel\Demo.cmd`。预览包未签名，运行时无需安装 Rust 或 Python。

公开发行文件以 [GitHub Releases](https://github.com/white9ash/Glosel/releases) 为准。也可以[自行构建便携预览包](docs/developer/phase-3-releases.md#开发预览包)。

### 从源码运行

在 Windows x64 上安装 Git、Rustup、Python 3.10+ 和 Visual Studio 的「使用 C++ 的桌面开发」工作负载（含 MSVC 和 Windows SDK）。确保 PowerShell 能运行 `python`，构建时会用它打包内嵌的 VS Code 扩展。

在 PowerShell 中运行以下命令。首次构建会下载[指定的 Rust 工具链](rust-toolchain.toml)和依赖。

```powershell
git clone https://github.com/white9ash/Glosel.git
Set-Location Glosel
cargo build --locked --release -p glosel
.\target\release\glosel.exe --demo
```

## 第一次查词

**程序不附带词库。** 首次离线查词需要准备 ECDICT，已有词库包也可以直接安装。

1. **启动常驻模式。** 便携版打开 `Glosel\glosel.exe`，源码版运行 `.\target\release\glosel.exe`，无需加 `--demo`。首次引导选择「仅本地词典」。
2. **安装词库。** 点「打开 ECDICT 页面」，按[词库准备步骤](docs/user/usage.md#准备离线词库)下载指定版本的原始 `ecdict.csv` 并保留许可。回到引导，点「选择 ecdict.csv」选中原文件，再点「安装并进入托盘」。
3. **查一个词。** 用记事本打开[样例文本](fixtures/Glosel-P13.txt)，或直接输入 `bilingual`。选中这个词，按 <kbd>Alt</kbd> + <kbd>Q</kbd>，释义应包含「双语的」。也可以重新选词，左击「T」查看结果。
4. **回看收藏。** 点击弹窗右上角的星标，再左击托盘图标打开生词本。右击托盘图标可进入设置或退出程序。

已有配置时，Glosel 会直接进入托盘。可在「设置 → 离线词库」补装词库，安装后重新选词即可。

> 源码版默认与安装版共用数据，已有在线配置会继续生效。两者首次引导默认勾选登录启动，可在保存前关闭。想独立试用，可选用[便携模式](docs/user/installation.md#选择运行方式)。

## 应用兼容性

**没有看到「T」时，先按 <kbd>Alt</kbd> + <kbd>Q</kbd>。** 快捷键跳过图标过滤，仍遵守应用取词权限。可在托盘「设置 → 快捷键」更换组合键。

| 应用 | 取词方法与限制 |
| --- | --- |
| Chrome、Edge 网页 | 可在正文中双击或拖选。表格和列表中，尽量只选一个单元格或一个列表项内的文字 |
| Word | 双击选词后图标有时出现较慢，可直接按快捷键 |
| Zotero 10 内置 PDF | 支持同页选词和单栏内跨行选择。先确认文字已高亮，跨页内容请分开查询 |
| Edge 内置 PDF | 行末单词或跨行选区没有图标时，按快捷键。若出现「仅本次复制查词」，先确认高亮首尾完整，再决定是否[授权本次复制](docs/safe-copy.md#edge-pdf-单次授权) |
| VS Code 桌面版 | 默认关闭。在「设置 → 取词与权限 → 应用兼容性」开启 Visual Studio Code，点「安装或更新扩展」并保存设置。[原生扩展](integrations/vscode/README.md)只读取文本编辑区的单个选区，不支持终端或多光标 |

桌面验证主要覆盖 Windows 11 x64 单屏 125% 缩放。Windows 10 22H2 是最低目标，已做部分虚拟机测试，多屏仍待验证。Windows 10 记事本取词失败时，可[用浏览器打开同一份文本对照](docs/user/troubleshooting.md#windows-10-记事本取词)。

## 剪贴板与联网

- **取词**　默认关闭按应用规则模拟复制。VS Code 扩展取词不使用剪贴板。Edge PDF 的单次授权只查本地词典，不改变设置。Glosel 会尝试恢复剪贴板，系统历史或同步工具仍可能保留选区。
- **复制结果**　点击弹窗的「复制」会覆盖剪贴板。有选区时只复制选中的部分，否则复制全文。
- **选中文本**　点击「T」和按快捷键共用服务配置。启用在线翻译后，词典未命中的词和整句原文可能发给所选服务。允许服务回退后，同一原文可能发给多个服务。阅读敏感内容时，建议[只用本地词典](docs/user/privacy.md#只想离线查词)。
- **翻译服务**　Google 网页翻译为实验选项，原文进入请求 URL，实测曾遇限流。选用 Google 服务时，译文由 Google Translate 自动生成。Google Cloud 和 OpenAI 兼容服务可能计费，真实账户仍待验证。通过设置填写的密钥保存在 [Windows 凭据管理器](docs/user/usage.md#独立服务凭据)。
- **发音**　默认使用 Windows 本机语音。启用在线录音且允许联网时，点击口音按钮才会请求该单词的音频。详见[数据去向与费用](docs/user/privacy.md#哪些动作会发送数据)。

## 反馈与贡献

Glosel 由个人维护。欢迎在 [Issues](https://github.com/white9ash/Glosel/issues/new/choose) 描述问题或建议，小改动可[直接提交 PR](CONTRIBUTING.md)。安全和隐私问题请[私下报告](SECURITY.md)。

[安装与恢复](docs/user/installation.md) · [使用手册](docs/user/usage.md) · [文档目录](docs/README.md) · [路线图](docs/roadmap.md) · [技术架构](docs/architecture.md) · [第三方声明](docs/third-party.md)

Glosel 自有代码和文档采用 [MIT 许可证](LICENSE)。分发版运行 `glosel.exe --licenses` 可离线查看许可文本。[词库、录音与在线服务](docs/source-acceptance.md#p3-31-来源与交付清单)各有使用条件。
