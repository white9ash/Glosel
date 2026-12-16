# Glosel

[![Windows CI](https://github.com/white9ash/Glosel/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/white9ash/Glosel/actions/workflows/ci.yml)

Glosel 是我用 Rust 和 GPUI 开发的 Windows 划词翻译工具，主要供个人自用。读英文文档、网页或代码时，选中文字，点击「译」或按 **Alt + Q**，就能在原文旁查词或看译文。按 **Esc** 收起弹窗，继续阅读。

[快速开始](#快速开始) · [安装与恢复](docs/user/installation.md) · [使用手册](docs/user/usage.md) · [配置与隐私](docs/user/privacy.md) · [故障排查](docs/user/troubleshooting.md) · [变更日志](CHANGELOG.md)

> **开发预览**　目前可在 Windows 11 x64 上从源码试用。便携包和安装包仍是[未签名的测试原型](docs/developer/phase-3-distribution.md)。正式版本将通过 [GitHub Releases](https://github.com/white9ash/Glosel/releases) 发布。已有测试包请先[核对摘要并备份](docs/user/installation.md)。

## 功能

- **离线查词**　用本地 ECDICT 查询英文单词和短语，支持词形还原与标识符拆分。例如选中 `user_name` 可查 `user name`。
- **整句翻译**　Google 网页翻译为实验选项，实测曾遇限流。Google Cloud Translation 和 OpenAI 兼容服务已通过本机模拟测试，真实账户待验。兼容服务支持流式显示。详见[服务实测范围](docs/user/troubleshooting.md#词典翻译与发音)。
- **发音与朗读**　用 Windows 系统语音朗读原文，也可选用英美单词录音或本地 Piper 语音。
- **生词本**　收藏本地词典中的词条，按英文或中文释义搜索，支持 CSV 和 JSON 导入导出。

## 快速开始

在 Windows x64 上安装 Git、Rustup、Visual Studio 的「使用 C++ 的桌面开发」工作负载及 Windows SDK。使用 MSVC 工具链，在 PowerShell 中运行以下命令。仓库通过 [rust-toolchain.toml](rust-toolchain.toml) 固定 Rust 版本，首次构建需要联网获取依赖。

```powershell
git clone https://github.com/white9ash/Glosel.git
Set-Location Glosel
cargo build --locked --release -p glosel
.\target\release\glosel.exe --demo
```

演示使用内置样例，无需词库或 API Key。可以拖动弹窗、滚动正文，按 **Esc** 退出。点击「复制」会覆盖系统剪贴板。

### 第一次查词

1. **准备词库**　仓库不附带词库。按[本地建库步骤](docs/user/usage.md#准备离线词库)生成 ECDICT 精简库，或使用已有的本地词库包。
2. **启动 Glosel**　在仓库根目录运行 `.\target\release\glosel.exe`。首次引导中选择「仅本地词典」。自行建库后可跳过安装，已有词库包则选择对应目录。
3. **保存并进入托盘**　源码构建默认勾选「登录 Windows 时自动启动」。如果只想试用，请在保存前关闭该选项。
4. **查词和收藏**　用记事本打开[示例文本](fixtures/Glosel-P13.txt)，选中第一行的 `bilingual`，按 **Alt + Q**。使用上述词库时，应看到「双语的」。点击「收藏」后，左击托盘图标即可在生词本中查看。

右击托盘图标可以打开设置、更改快捷键或退出。**源码版默认与安装版共用数据**，已有配置会跳过引导，原有在线服务设置仍然生效。想独立试用可选[便携模式](docs/user/installation.md#选择运行方式)。

## 数据与隐私

默认仅查本地词典，模拟复制关闭。**选中文字或看到「译」图标时不会发起翻译请求。** 点击图标和按快捷键使用相同的翻译服务设置。

| 操作 | 数据去向 |
| --- | --- |
| 本地查词与收藏 | 在本机查词。主动收藏的词条保存在本地 SQLite 数据库，导出文件含原文和释义 |
| 启用在线翻译 | 需要在线翻译时，原文会发送给所选服务。Google 网页请求的 URL 含原文。启用按序转交后，多个服务可能收到同一段文字 |
| 启用在线单词录音 | 允许联网时，点击口音按钮才会向录音服务请求该单词的音频 |
| 检查应用更新 | 在「关于 Glosel」中点击「检查更新」才会匿名查询 GitHub，不携带选区或翻译凭据，不自动下载安装 |

Google 网页翻译是实验选项，可能遇到限流。选用 Google 服务时，译文由 Google Translate 自动生成。使用 [Google Cloud](https://cloud.google.com/translate) 或 [OpenAI 兼容服务](docs/user/usage.md#多服务配置)可能产生费用。请将 API Key 保存在 [Windows 凭据管理器](docs/user/usage.md#独立服务凭据)，不要写入配置文件或提交到仓库。

## 常见问题

- **VS Code 中选了文字却读不到？** 可尝试将 `editor.accessibilitySupport` 设为 `on`。这会开启读屏优化，[实测](docs/archive/phase-3/phase-3-selection.md)中保留受限模式也能取词。
- **Edge PDF 提示无法确认选区？** 尝试只选一行，或用 Chrome 打开同一文件。Glosel 无法确认选区时会停止查询。
- **支持哪些系统？** 已在 Windows 11 x64 单屏 125% 缩放环境验证。Windows 10 22H2 是最低目标，仍需实机验证。详见[应用兼容性记录](docs/archive/phase-3/phase-3-compatibility.md)。

## 参与贡献

欢迎查看[路线图](docs/roadmap.md)，或通过 [Issues](https://github.com/white9ash/Glosel/issues) 提交问题和建议。报告问题时可使用[反馈模板](docs/user/troubleshooting.md#反馈问题)，请勿附上密钥、私人文档或真实剪贴板内容。

提交 Pull Request 前，可先阅读[开发指南](AGENTS.md)与[技术架构](docs/architecture.md)，为改动补充测试并运行下方检查。

### 验证

在 Windows x64 和 PowerShell 7.2 及以上版本中运行与 [Windows CI](.github/workflows/ci.yml) 相同的检查。打包测试需要 Python 3.10 或更高版本。

```powershell
rustup show active-toolchain
cargo fetch --locked --target x86_64-pc-windows-msvc
python -I -X utf8 scripts/test_windows_package.py
./scripts/check-phase1.ps1
```

依赖就绪后，回归脚本离线运行格式检查、Clippy、工作区测试和历史数据复核，无需真实密钥。更多内容见[专项验证](docs/developer/verification.md)和[当前开发进度](docs/developer/phase-3-tasks.md)。

## 许可证

Glosel 源码采用 [MIT 许可证](LICENSE)。Windows 分发版可运行 `glosel.exe --licenses` 离线查看完整许可文本。详见[第三方声明](docs/third-party.md)、[依赖清单](docs/windows-dependencies.csv)和[词库、录音与服务的使用条件](docs/source-acceptance.md#p3-31-来源与交付清单)。
