# Phase 3　便携版与安装版

2026-12-15 · [任务清单](phase-3-tasks.md#验收矩阵) · [平台入口](../crates/glosel-platform/src/startup.rs) · [配置读写](../crates/glosel/src/settings.rs)

**P3-6.1、P3-6.2 已完成，C18、C19 部分通过。** 使用同一程序区分两种布局。现有源码构建和未带标记的旧版目录继续使用安装版规则。便携 ZIP 已在本机验证。安装原型已通过隔离路径测试，干净账户、异常升级恢复及两版交替运行仍待 P3-6.3 至 P3-6.5 验证。

## 目录与实例

| 对象 | 安装版 | 便携版 |
| --- | --- | --- |
| EXE 所在目录 | 无便携标记和保留目录 | 有空的普通文件 `glosel.portable` |
| 数据根目录 | `%APPDATA%\Glosel`，要求绝对路径 | EXE 同级 `GloselData`，无需 APPDATA |
| 配置、收藏、托管库 | 根目录内 `config.toml`、`vocabulary.sqlite`、`dictionaries` | 同名文件，独立读写。锁与写入临时文件也跟随各自目录 |
| 登录启动 | 首次引导默认勾选。只认当前用户 Run 中完全匹配带引号当前 EXE 路径的 Glosel 项，同名冲突不覆盖、不删除 | 引导和设置页显示说明，不查、不增删注册项 |
| 常驻实例 | 同一用户的同一 Windows 会话共用一个托盘实例 | 与安装版及其他便携副本互斥。切换前先退出已有托盘 |

- 进程首次访问时只解析一次。引导、设置、托盘中键、收藏、命令行和后台查库沿用这一选择。当前工作目录中的标记无效。独立设置、生词本、导入导出和检查命令不占托盘实例锁，显式指定的相对导入导出路径仍相对工作目录。
- 便携标记非空、数据目录被文件占用、标记或数据根是重解析点、存在 `GloselData` 但标记丢失时，拒绝解析，防止误用安装版。读写失败保留原件，不跨目录重试。请使用自己信任的可写目录，不要在运行中替换目录、链接或标记。模式隔离不提供操作系统级访问控制。
- 查询优先使用当前数据根下的托管库。缺失时再查 EXE 旁的 `ecdict-p03.sqlite`，已发现的坏库不能当成未安装。仅无标记的 `target\debug`、`target\release` 布局保留 `target\p03` 开发回退。便携版不会探测父目录的词库。

## 配置兼容与移动

两版沿用 `version = 1`。已有合法配置直接启动，保留旧版单服务、应用拒绝与复制权限。不自动转换、合并或复制另一个目录的设置。只有配置确实不存在才显示首次引导。损坏或未知版本保留原文件，修复后用 `--check-config` 核对 `portable=true` 或 `portable=false`、服务数和复制外发规则数。

退出后整体移动 EXE、标记、数据目录及可选手动词库。跨机后复核应用绝对路径、词库、服务端点和权限。只迁移收藏可使用[生词本交换](vocabulary.md)。系统凭据不随文件移动。两种模式沿用同一 Windows 用户的凭据地址，Google Cloud 使用固定地址，兼容服务绑定服务 ID 与规范化端点。同用户下匹配的凭据可能可用，陌生配置可能启用联网或付费服务，勿直接启动来源不明的副本。

## C18 验收记录

### P3-6.1 目录与实例

Windows 11 x64、Rust 1.100.1，基于 `9ed3b71` 加本轮变更。使用临时路径、本机开发词库和公开样例。未读写真实登录项、剪贴板或 API Key，未访问外部服务。测试目录权限已恢复，临时副本已清理。

| 范围 | 预期和结果 |
| --- | --- |
| [隔离子进程](../crates/glosel/tests/config_cli.rs) | 从便携目录调用标准程序，旧配置仍为 GoogleWeb，校验未联网，文件字节不变。便携程序从其他中文含空格目录启动，首次不读取安装配置。生成离线模板，导入后两库分别为 1 条与 0 条。移动目录、移除子进程 APPDATA 后，配置、收藏、词库复查通过 |
| 词库与无效布局 | 便携程序放入模拟的 `target\release`，缺库时没有借用开发库。放入手动库后通过，再安装托管库并破坏手动库，仍能查词。无效标记、占用路径、非法密钥字段、丢失标记均报错，无安装版写入 |
| [引导](../crates/glosel/src/desktop/welcome/tests.rs)与登录边界 | 使用替身验证默认选择完成便携引导不会调用注册函数，重启不重复引导。平台用例验证便携登录命令返回不支持，安装版拒绝异路径同名值 |
| 授权桌面验证 | 中文含空格目录打开便携引导，可见离线默认值和数据位置，无登录开关。此时启动未标记程序并给它版本 99 的隔离配置，先报已有实例并退出。关闭引导未写配置。用命令生成模板再打开独立设置，快捷键页提示便携版不管理登录项。两个窗口均正常退出 |
| 只读实测 | 沙箱内首轮权限未生效，未计入验收。随后仅对临时数据目录拒绝新建文件和文件夹，先用写入探针确认。创建模板和生词本均明确报错。未产生目标文件，安装版对照文件数量和摘要不变。恢复权限和模板后，配置校验及生词本初始化通过 |
| 长路径修复与复验 | 首轮深层目录更新报找不到路径。修复文件切换后，SQLite 重开仍失败并在诊断带出本地路径。对长路径采用扩展路径，打开失败时只提示检查文件和权限。修复后用 283 个 UTF-16 单元的目标路径安装托管库，摘要与源库一致，重开精确、原形和整句未命中自检通过。回归测试强制构造超长版本文件路径 |
| Windows 离线检查 | `./scripts/check-phase1.ps1` 通过格式、Clippy、322 项测试和 132 组代表用例，30 项专项按清单跳过。已纳入 C18 自动化子集 |

桌面和只读验证程序为 22,218,240 字节，SHA-256 为 `4A340D32DDB39F28F5F1C167B8F6CD620F00FCA1282BE553D29104B56A729032`。长路径修复后 Release 为 22,204,416 字节，SHA-256 为 `5AA48D1C56EC09CAA9D8CB84103F43434410F18E7A6C8D6550D365B61E1C2868`。本机词库 SHA-256 为 `4AD2A79AF211272D71BAF0E1D267FD3BC3643C6AAC9FBDFA75A3FE73E9A6A05C`。未验证任意长度的 EXE、Shell 或 SQLite 路径。

### P3-6.2 便携版 ZIP 原型

2026-12-15，Windows 11 x64、Rust 1.100.1、Python 3.14.6，基于 `3dae6a2` 加本轮变更。仅供本机验收，未签名、未发布。备好 MSVC 工具链和已锁定的依赖缓存，在仓库根目录运行以下命令。

```powershell
python -I -X utf8 scripts/build-portable.py
Get-FileHash -Algorithm SHA256 -LiteralPath target/dist/Glosel-windows-x86_64-portable-prototype.zip
Get-Content -LiteralPath target/dist/Glosel-windows-x86_64-portable-prototype.zip.sha256
```

[打包脚本](../scripts/build-portable.py)只需 Python 3.10+ 标准库。使用独立构建目录和 `--locked --offline --release --target x86_64-pc-windows-msvc`，检查 PE 架构并重映射工作区、用户目录和指定的 Cargo、Rustup 根路径。检查这些路径的 UTF-8 与 UTF-16LE 字节，不据此推断已排除所有敏感信息。ZIP 只允许 `Glosel/glosel.exe`、空的 `Glosel/glosel.portable` 和 [`Glosel/README.txt`](portable-readme.txt)。逐项重读核对后在临时目录验收，通过后才替换输出。未打入配置、凭据、词库、生词本或运行日志。

| 本次产物 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `Glosel-windows-x86_64-portable-prototype.zip` | 8,749,681 | `284F8E29D1E3DE76DE7A44743A381E7ED4D85B0262147598036E32F60A5C83D3` |
| 包内 `glosel.exe` | 22,188,032 | `F6374B72F08F30A812321F67853289949CBC2EBE0252C6D179255AA9BECAC738` |

**脚本自动检查**　从独立中文含空格工作目录启动解压程序。模拟安装版配置为版本 99，便携端首次检查未生成数据。初始化后确认 `portable=true`，写入 v1 离线配置，导入一条公开收藏。缺库时报错，手动小库和移走手动库后的托管小库均通过查词自检。整体移动后复查，再用占位文件模拟待替换程序，解压覆盖并核对 EXE 字节、数据目录快照、手动库和导出内容。安装版文件快照未变，原路径和工作目录未出现便携数据。复用同一构建缓存再次打包，ZIP 摘要一致。

**旧版实包覆盖**　另用上节长路径修复后的 Release 和本机词库建立隔离便携目录。设置离线服务、禁止模拟复制、一条应用拒绝规则和生词本快捷键 Ctrl + Shift + 8。导入 `bilingual` 和 `take into account` 两条收藏。将 `原始 目录\Glosel` 移至 `移动 后\Glosel`，复查后用 PowerShell `Expand-Archive -Force` 把本轮 ZIP 解压到 `移动 后`。程序摘要从上节的 `5AA48D1C…` 变为表中的 `F6374B72…`。以下路径相对移动后的 EXE 所在目录，覆盖后及退出桌面验收后共 7 个文件的 SHA-256 均与移动前一致。

| 核对位置 | 结果 |
| --- | --- |
| `glosel.portable`、`GloselData\config.toml` | 标记仍为空，`--check-config` 确认便携、离线、无在线服务 |
| `GloselData\vocabulary.sqlite` | 仍为 2 条。覆盖前后导出的 JSON 逐字节相同，摘要为 `810F242AE2C9491564C329620F6192986C49C89F3F7CEE59F760BC561419935E` |
| `ecdict-p03.sqlite`、`GloselData\dictionaries\` 下的 `active.json`、`install.lock` 和 `ecdict-7-<sha256>.sqlite` | 手动库与托管库均为上节的本机词库，精确命中、原形和整句未命中自检通过 |

**授权离线桌面验证**　使用同一份覆盖后的 EXE、隔离的用户目录和 `GLOSEL_PERF=1` 下的 `--measure-phase2`。从记事本按已保存的快捷键打开生词本，看到两条收藏及带引号、换行的释义。离线验收栏的「数据目录」调用托盘中键共用的 `Command::OpenConfig`，资源管理器打开 `移动 后\Glosel\GloselData`，可见配置、生词本和词库目录。记事本双击 `actioned` 出现「译」，Alt + Q 显示本地词典原形 `action`，日志记录焦点未变和正常退出。未操作真实剪贴板、凭据或登录项，未调用外部翻译服务。

**剩余验证**　未直接按托盘中键。只读权限实测沿用 P3-6.1 的程序，仍需与真实安装版在同版候选上复测 C18。安装、卸载、真实登录项冲突和升级中断恢复按 C19、C20 单独记录。

## P3-6.3 当前用户安装原型

2026-12-15，Windows 11 x64，基于 `9773fca` 加本轮变更。**C19 部分通过。** 使用 [NSIS 3.13](https://nsis.sourceforge.io/Download) 的 Unicode 安装器和 zlib 压缩。比较过 [Inno Setup](https://jrsoftware.org/inno-setup/downloads)，本轮选择可按摘要解压到临时目录直接编译、可在编译时切换测试路径的方案。工具归档来自第三方打包的 [NSIS-Tool 3.13.0](https://www.nuget.org/packages/NSIS-Tool/3.13.0)。[NSIS 及压缩模块许可](https://nsis.sourceforge.io/License)、插件和图形资源仍需在 P3-8.1 按实际产物核对。构建机需要 Python 和 NSIS，用户不需要安装它们。

### 安装和卸载约定

- [安装脚本](../scripts/glosel.nsi)只面向 Windows x86_64 当前用户。安装前确认，不请求管理员权限。固定写入 `%LOCALAPPDATA%\Programs\Glosel\glosel.exe` 和同目录的 `Uninstall.exe`，创建当前用户开始菜单 `Glosel.lnk`。安装完成不自动启动，不写用户配置或登录项。
- 使用 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glosel` 登记位置、卸载命令、显示信息和三个文件的 SHA-256。同版重复安装逐项核对后直接成功，不替换文件。遇到便携标记、便携数据、同名外来文件、已有未知登记或不同版本时停止。此原型尚不执行跨版本升级。摘要用于识别变化，不提供签名或身份认证。
- 从托盘退出后通过「已安装的应用」或安装目录中的卸载器卸载。先核对登记、文件内容和删除权限。归属不符、文件被占用时先解除冲突。若自行移走了快捷方式，请恢复原件。只清除本次安装文件和自身登记值，仅删除空目录和空登记键。登录项仅删除当前用户 Run 下名为 `Glosel`、类型为普通字符串、完整内容严格等于带引号的本安装程序路径的值。其他路径、类型或附加参数保留。
- 保留 `%APPDATA%\Glosel`、手动词库、其他文件、便携版和凭据管理器中的凭据。重装会沿用已有设置及联网授权。转交设备前需自行核对数据和凭据，不要将卸载当作隐私清除。安装及卸载期间不要改动目录、快捷方式或注册表。中断和并发修改后的恢复仍属 C20。

### 构建与隔离复验

沿用 ZIP 的工具链和依赖缓存。首次准备编译器时将以下文件保存到仓库 `target`。本轮下载后已核对 NuGet 目录 SHA-512。[构建脚本](../scripts/build-installer.py)在解压前核对固定 SHA-256，使用 `/NOCONFIG /WX` 编译。默认构建只生成原型和校验文件，不运行安装包。

```powershell
New-Item -ItemType Directory -Force target | Out-Null
Invoke-WebRequest https://api.nuget.org/v3-flatcontainer/nsis-tool/3.13.0/nsis-tool.3.13.0.nupkg -OutFile target/nsis-tool.3.13.0.nupkg
python -I -X utf8 scripts/build-installer.py
Get-FileHash -LiteralPath target/dist/Glosel-windows-x86_64-prototype.exe
Get-Content -LiteralPath target/dist/Glosel-windows-x86_64-prototype.exe.sha256
```

本次常规安装包为 8,832,088 字节，SHA-256 为 `AFE45A4995C5FFFD2197A1677E6316729DDCF5C89BD80C7557C857D34198C1C2`。文件版本取自工作区 `0.1.0`。与上节 ZIP 复用[同一份主程序](../scripts/windows_package.py)，主程序摘要一致。安装原型未签名、未发布。不同构建的安装器摘要可能不同，使用同次生成的校验文件。

经授权运行 `python -I -X utf8 scripts/build-installer.py --verify-isolated`。[测试脚本](../scripts/verify_installer.py)另编译同源验收包，程序目录、开始菜单快捷方式和子进程 APPDATA 指向仓库中文含空格临时路径。卸载与登录项只用 `HKCU\Software\Glosel_C19_<随机标识>` 下的测试子键，结束后清理。没有运行常规安装包，没有写入系统安装列表、真实登录项或个人配置。

| 自动验收 | 本机结果 |
| --- | --- |
| 新装、重装 | 同名程序、便携标记、同名快捷方式、空登记冲突均停止。新装后核对三项摘要和登记路径。无预建配置，命令行离线初始化后为 `portable=false`。导入一条公开收藏，同版重装文件快照未变 |
| 文件归属与占用 | 换入外来程序，重装及卸载均拒绝。分别占用主程序和快捷方式，卸载拒绝，原文件摘要未变 |
| 卸载与再次安装 | 配置、收藏、手动文件和独立便携样例摘要未变。保留手动文件直接重装，复查仍有一条收藏 |
| 登记归属 | 首轮没有正确取得返回的字符串字节数，导致本安装登录项残留。修复后精确匹配项移除，异路径、同路径带参数和额外的卸载登记值均保留 |

### 干净账户待验

在可丢弃的 Windows x64 标准账户核对同次常规安装包摘要，记录原有安装列表、开始菜单、Run 和独立便携样例。分别取消和完成安装，核对当前用户路径及卸载项。从开始菜单首次启动，选离线、关闭登录启动，确认保存后可退出、重启不再引导。使用公开单词 `bilingual` 和独立收藏复测同版安装。分轮检查本程序登录项和同名异路径项，退出后从系统列表卸载，对照文件、登记、用户数据及便携样例。真实登录项试验需单独授权，结束后恢复环境。当前主机没有 Windows 沙盒入口，无法访问 Hyper-V，以上步骤没有计为通过。
