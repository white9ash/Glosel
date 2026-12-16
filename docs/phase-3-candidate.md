# P3-8.3 Windows 候选包构建与核验

[任务清单](phase-3-tasks.md#验收矩阵) · [候选工作流](../.github/workflows/candidate.yml) · [版本规则](phase-3-releases.md) · [许可核查](phase-3-notices.md)

## 触发与保留范围

[Windows candidate](https://github.com/white9ash/Glosel/actions/workflows/candidate.yml) 在 `main` 的构建输入或工作流变化后运行，也可在 Actions 页选择 `main` 手动启动。普通 [Windows CI](../.github/workflows/ci.yml) 继续检查推送和拉取请求，两个工作流分别判定。仓库权限为只读，不创建标签或 Release，不签名，不运行安装器。

**仅保留校验报告。** 成功后在任务摘要列出大小和哈希，[上传步骤](https://github.com/actions/upload-artifact)只选择 `target/dist/candidate.json`，构件名含提交和运行尝试次数，保留 7 天。两份候选包和校验文件留在临时运行器上，不随报告上传。需要复测实际分发文件时另行保留同次构建的原件。重新编译后须重新计算摘要，特别是带构建时间的安装器。

## 本机复现

在 Windows x64 和 PowerShell 7.2+ 中使用 Python 3.10+、MSVC、Windows SDK 与仓库固定的 Rust 工具链。先按[安装包工具准备步骤](phase-3-distribution.md#p3-63-当前用户安装原型)取得 `target/nsis-tool.3.13.0.nupkg`。首次准备 Cargo 依赖需要联网，后续构建离线运行。

```powershell
rustup show active-toolchain
cargo fetch --locked --target x86_64-pc-windows-msvc
python -I -X utf8 scripts/test_windows_package.py
./scripts/check-candidate.ps1
```

[构建脚本](../scripts/check-candidate.ps1)使用工作区版本推导 `vX.Y.Z`，调用两个现有脚本，更新 `target/dist` 中该版本的正式命名文件及各自的 `.sha256`。同名输出会被替换，须提前另存需要留档的文件。仅在整轮成功后读取本次报告。工作区有改动时本地报告标为 `dirty=true`，仅供演练。Actions 在构建前后均核对工作区干净且提交等于 `GITHUB_SHA`。

## C24 检查范围

1. Cargo 按 `Cargo.lock` 和固定目标构建，复核依赖角色、许可索引、路径重映射、主程序架构和版本。核对 NSIS 工具包的固定 SHA-256 和声明后才解压编译器。
2. 便携包只接受主程序、空标记、使用说明、项目许可和第三方声明五个文件。核对实际解压程序的 `--version` 与 `--licenses`。查询演练使用临时配置和合成词库，均不入包。
3. [内容检查](../scripts/windows_candidate.py)按当前 NSIS 3.13 非固实 zlib 布局检查 CRC、块边界、安装与卸载组件、登记版本和程序摘要。安装包、ZIP 和构建目录内的主程序逐字节相同。安装器版本资源与工作区匹配。变更压缩方式、插件或卸载图标后需重新核对布局及摘要。这项检查只适用于本项目当次生成的未签名文件。
4. PowerShell 用 `Get-FileHash` 独立复算两份文件和 ZIP 内主程序，核对校验文件中的摘要及文件名。报告记录提交、工具链、锁文件摘要、各文件大小、SHA-256 和超出 30,000,000 字节的偏差。当前未分发词库，`dictionary` 为 `null`，不虚填零字节或空文件哈希。

包内文件与已核对的构建输入逐项比较。此检查不能证明任意源码都不含隐私数据，也不替代干净账户安装、升级、卸载和发布前的许可复核。
