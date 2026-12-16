# P3-8.3 Windows 候选包构建与核验

[任务清单](phase-3-tasks.md#验收矩阵) · [候选工作流](../../.github/workflows/candidate.yml) · [版本规则](phase-3-releases.md) · [许可核查](phase-3-notices.md)

## 触发与保留范围

准备发布或需要验证实际打包时，在 [Windows candidate](https://github.com/white9ash/Glosel/actions/workflows/candidate.yml) 选择 `main` 手动运行。工作流会先复算历史数据，再构建和核验 ZIP 与安装器。日常推送和拉取请求由 [Windows CI](../../.github/workflows/ci.yml) 检查，两个工作流分别判定。仓库权限为只读，不创建标签或 Release，不签名，不运行安装器。

**仅保留校验报告。** 成功后在任务摘要列出大小和哈希，[上传步骤](https://github.com/actions/upload-artifact)只选择 `target/dist/candidate.json`，构件名含提交和运行尝试次数，保留 7 天。两份候选包和校验文件留在临时运行器上，不随报告上传。需要复测实际分发文件时另行保留同次构建的原件。重新编译后须重新计算摘要，特别是带构建时间的安装器。

## 本机复现

在 Windows x64 和 PowerShell 7.2+ 中使用 Python 3.10+、MSVC、Windows SDK 与仓库固定的 Rust 工具链。先按[安装包工具准备步骤](phase-3-distribution.md#p3-63-当前用户安装原型)取得 `target/nsis-tool.3.13.0.nupkg`。首次准备 Cargo 依赖需要联网，后续构建离线运行。

```powershell
./scripts/check-archives.ps1
rustup show active-toolchain
cargo fetch --locked --target x86_64-pc-windows-msvc
python -I -X utf8 scripts/test_windows_package.py
./scripts/check-candidate.ps1
```

[构建脚本](../../scripts/check-candidate.ps1)使用工作区版本推导 `vX.Y.Z`，调用两个现有脚本，更新 `target/dist` 中该版本的正式命名文件及各自的 `.sha256`。同名输出会被替换，须提前另存需要留档的文件。仅在整轮成功后读取本次报告。工作区有改动时本地报告标为 `dirty=true`，仅供演练。Actions 在构建前后均核对工作区干净且提交等于 `GITHUB_SHA`。

## C24 检查范围

1. Cargo 按 `Cargo.lock` 和固定目标构建，复核依赖角色、许可索引、路径重映射、主程序架构和版本。核对 NSIS 工具包的固定 SHA-256 和声明后才解压编译器。
2. 便携包只接受主程序、空标记、使用说明、项目许可和第三方声明五个文件。核对实际解压程序的 `--version` 与 `--licenses`。查询演练使用临时配置和合成词库，均不入包。
3. [内容检查](../../scripts/windows_candidate.py)按当前 NSIS 3.13 非固实 zlib 布局检查 CRC、块边界、安装与卸载组件、登记版本和程序摘要。安装包、ZIP 和构建目录内的主程序逐字节相同。安装器版本资源与工作区匹配。变更压缩方式、插件或卸载图标后需重新核对布局及摘要。这项检查只适用于本项目当次生成的未签名文件。
4. PowerShell 用 `Get-FileHash` 独立复算两份文件和 ZIP 内主程序，核对校验文件中的摘要及文件名。报告记录提交、工具链、锁文件摘要、各文件大小、SHA-256 和超出 30,000,000 字节的偏差。当前未分发词库，`dictionary` 为 `null`，不虚填零字节或空文件哈希。

包内文件与已核对的构建输入逐项比较。此检查不能证明任意源码都不含隐私数据，也不替代干净账户安装、升级、卸载和发布前的许可复核。

## 2026-12-16 验收记录

工作区版本 `0.1.0`，提交 [`0b1e9c3`](https://github.com/white9ash/Glosel/commit/0b1e9c344e69dd6950f5e3ea4de7666ba7dc4a47)，目标 `x86_64-pc-windows-msvc`。`Cargo.lock` 的 SHA-256 为 `7bcab92a77bae727d30c01333b9e5ea6f44a76415c10c408111a39b8537f3c2f`。本轮只核对候选包，不发布版本。

### GitHub Actions

**C24 通过。** [Windows candidate 第 1 次运行](https://github.com/white9ash/Glosel/actions/runs/49698229244)耗时 7 分 20 秒。核对任务结果和三条摘要，均低于 30 MB。只生成一个报告构件 `C24-0b1e9c344e69dd6950f5e3ea4de7666ba7dc4a47-1`，归档 864 字节。工作流没有上传 ZIP 和安装器。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| `Glosel-v0.1.0-windows-x86_64-portable.zip` | 8,928,200 | `907d3265017854a53a3ba9fc4301a0ed317eca010ca6965b94e6bff89548ea4b` |
| `Glosel-v0.1.0-windows-x86_64-installer.exe` | 8,936,416 | `e97eb54917905673fe57aa5a27f5d4bdd3237843f41485815ac8ecd983dffeaa` |
| `Glosel/glosel.exe` | 23,020,032 | `89b6402eb80605278d30ee9b96296388c4f51b77c7849a53854fff7d33256bc4` |

同次构建两种分发格式内的主程序一致，云端和本机的主程序摘要不同。当前只验证各自的来源和包内一致性，未实现跨环境逐字节复现。该提交的普通 Windows CI 在 C15 出现[并行日志捕获问题](../archive/phase-3/phase-3-stability.md#c15-并行测试的日志捕获)，已在 `6f83826` 修复并通过本地 336 项工作区测试。首轮报告仅供 C24 追溯，不作为 C25 发版依据。

### Windows 11 本地构建

工作区干净，Rust 1.100.1、Cargo 1.100.1、Python 3.14.6、NSIS-Tool 3.13.0。三个文件均低于 30 MB，未附词库。ZIP 和安装包内的主程序相同。嵌入声明与许可合计 694,391 字节，覆盖 [321 个第三方包](phase-3-notices.md)。解压后的程序完成 130 次本地查询，应用更新请求为零。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| `Glosel-v0.1.0-windows-x86_64-portable.zip` | 8,918,319 | `7e06c2defcd1110185465c04ae7a48c054c41d57f3779760695ee6cac91ac9f3` |
| `Glosel-v0.1.0-windows-x86_64-installer.exe` | 8,942,925 | `84989c541232c80278981c0c5ab9c481aca980b16cb0379c9d9837f98f09fcc3` |
| `Glosel/glosel.exe` | 23,031,296 | `60b5fac43e145be678171dbadaa5eb84c3f95224bb42b199cdcbb3697b6e409d` |

本机首次在沙箱内调用 NSIS 编译器遇到 Windows 错误 623。在沙箱外复跑同一离线脚本通过。未运行安装器。对本次文件做内存反例，替换版本、截短主程序、截短安装包均被拒绝。另模拟检出提交不符，构建开始前已停止。

格式、Clippy、335 项工作区测试、145 组代表用例及 11 项 Python 测试通过，30 项专项默认跳过。[打包测试](../../scripts/test_windows_package.py)覆盖额外配置、声明变化、额外安装组件、测试登记路径、版本及大小偏差等情况。

## 修复后候选包复测

**2026-12-16，C24 本地通过，C25 暂缓发布。** Windows 11 x64，干净提交 `63c5ba18ec0a9831a513688a211f98395d8f4170`，版本 `0.1.0`。Rust 1.100.1、Cargo 1.100.1、Python 3.14.6、NSIS-Tool 3.13.0，目标与锁文件摘要同上。先保留旧候选文件、校验文件和报告，逐一核对摘要。离线运行 13 项打包测试及 `./scripts/check-candidate.ps1` 通过。未安装、签名或上传。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| `Glosel-v0.1.0-windows-x86_64-portable.zip` | 8,973,482 | `2dfefc1bec6b537d7da8d93bf8a3cc6dbece2d56885aeab50369f24ee6d54060` |
| `Glosel-v0.1.0-windows-x86_64-installer.exe` | 8,996,020 | `f2c86b782687b1df9f3ae6fbe91eeb009b827b91da59af6796fbdb229d5a64af` |
| `Glosel/glosel.exe` | 23,213,568 | `29c8e1ca973fb91e66d2f1423ebdfbb573cdbcfd53dfbe020f5178540563f605` |

三者均低于 30 MB。ZIP 五项清单与安装包组件检查通过，主程序逐字节一致，未附词库。以下操作只用候选文件副本和临时数据，未向外部服务发送请求。

| 用例 | 操作与结果 | 判定范围 |
| --- | --- | --- |
| C18 | 构建时验证中文含空格路径、移动与覆盖。另从本次 ZIP 取两份相同主程序，一份保留空标记，一份放在无标记目录。标准模式的子进程使用临时 APPDATA。两边使用不同图标开关、版本 1 和 2 的合成词库清单、各一条不同收藏。移动便携目录后，以另一程序所在目录为工作目录交替启动四次。配置模式、查库和导出均正确，两边数据文件摘要保持不变。移走标记和写入非空标记时均拒绝操作 | 命令行隔离通过。卸载隔离见下方 C19。待复核实际安装后的只读与重复启动 |
| C20 | 以本机旧候选 `dc68880` 的主程序为起点，先按原报告核对 SHA-256 为 `491b743bf3d60a81042bdff419c6c5f3911ff3916b62f0245fc00665604443ec`。将本次 ZIP 复制到空临时目录，用[升级脚本](../../scripts/verify_portable_upgrade.py)的 `verify_upgrade` 和合成库复测。中断、取消和占用未污染旧目录。替换后服务权限、两条收藏含时间及词库保留，四类损坏均能从备份恢复 | 同版本不同构建的便携升级通过。旧程序占用使用命令行进程，跨版本安装升级和托盘占用待验 |
| C21–C23 | [离线检查](../../scripts/windows_package.py)核对版本和许可导出。构建时便携模式 130 次，双模式对照时各 130 次，日志中应用更新请求均为零。两种模式导出的许可与声明共 694,391 字节，覆盖 321 个第三方包 | 版本、许可导出和被动请求检查通过。真实新版跳转和断网待验 |

**后续用户手测**　Windows 10 干净标准账户已通过 [C19 常规安装与卸载](phase-3-distribution.md#windows-10-虚拟机反馈)及[登录项归属与便携数据隔离](phase-3-distribution.md#c19-登录项归属与便携数据隔离)。结论对应本批候选 `63c5ba1`。

### 继续验收的条件

1. 在可丢弃的 Windows 标准账户中使用表中同一批文件，先复核两个原包的摘要，再按[分发验收](phase-3-distribution.md#p3-63-当前用户安装原型)补测 C18 和 C20 的剩余项目。安装、卸载、真实登录项与重新登录需事先授权。
2. 用同批次主程序重跑[候选验收清单](phase-3-tasks.md#验收矩阵)。[此前桌面记录](verification.md#c06弹窗交互)中的 Release 和测试程序摘要不同，不能计作本批次桌面通过。真实服务受限项、跨屏及首帧仍须独立记录。
3. 依据实测范围修订[未发布说明](../../CHANGELOG.md#未发布)。本次仅供验证，未执行发布或下载校验。
