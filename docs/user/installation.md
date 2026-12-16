# 安装、升级与恢复

[项目首页](../../README.md) · [首次使用](usage.md#首次使用) · [配置与隐私](privacy.md) · [故障排查](troubleshooting.md) · [变更日志](../../CHANGELOG.md)

手头有 Windows x64 便携预览包时，可以免安装体验弹窗，无需 Rust、Python、词库或 API Key。当前预览包未签名，仅供试用。也可以[从源码运行](../../README.md#快速开始)。正式版以 [GitHub Releases](https://github.com/white9ash/Glosel/releases) 为准。

## 选择运行方式

| 方式 | 启动位置 | 设置、收藏和托管词库 |
| --- | --- | --- |
| 便携 ZIP | 解压后的 `Glosel\glosel.exe`，同级必须有空文件 `glosel.portable` | 程序旁的 `GloselData`，适合独立试用，不管理登录启动 |
| 当前用户安装包 | 开始菜单，程序位于 `%LOCALAPPDATA%\Programs\Glosel` | `%APPDATA%\Glosel`，卸载后保留 |
| 源码构建，无便携标记 | 仓库内的 `target\release\glosel.exe` | 与安装版共用 `%APPDATA%\Glosel`，已有配置会直接生效 |

同一用户会话只能运行一个托盘实例。切换前先右击托盘图标选择「退出」。两种数据目录不会自动互相迁移，同一 Windows 账户下匹配的服务仍可使用同一凭据。试用时若想隔离已有设置，先选用全新便携目录。

## 校验与首次启动

1. 取得对应架构的文件和同名 `.sha256` 文件，保留原文件名。先核对来源、版本和发布者列出的摘要。校验值只能帮助发现内容变化，无法证明发布者身份。
2. 在下载目录打开 PowerShell，换成手中 ZIP 或安装包的实际文件名。缺文件、摘要或文件名不符时请停止。

```powershell
$file = Get-Item -LiteralPath '.\Glosel-v0.1.0-windows-x86_64-portable-preview.zip' -ErrorAction Stop
$expected = (Get-Content -LiteralPath ($file.FullName + '.sha256') -Raw -Encoding ascii -ErrorAction Stop).TrimEnd()
$hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
if (($hash + '  ' + $file.Name) -cne $expected) { throw '文件校验失败' }
$hash
```

3. **便携版**完整解压到可信、可写的本地空目录，核对空标记。预览包可先双击 `Glosel\Demo.cmd`，看到中英样例后按 **Esc** 退出。再打开 `Glosel\glosel.exe` 进入正常使用。请勿直接在 ZIP 中启动。**安装版**运行安装包并确认安装，再从开始菜单打开。遇到系统拦截先停下核对来源。缺少 `VCRUNTIME140.dll` 时按[微软说明](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)安装或修复 x64 v14 运行库。
4. 没有配置时选择「仅本地词典」。包内没有词库，可用[本机 CSV 或词库包](usage.md#准备离线词库)安装。无库时跳过将无法离线查词，可在设置中补装。安装过程本身不开启登录启动。安装版和无标记源码版的首次引导默认勾选登录启动，临时试用请在保存前关闭。已有配置时先按下节核对权限。
5. 进入托盘后，用记事本选中 `bilingual`，按 **Alt + Q**。使用[示例词库](usage.md#准备离线词库)应看到「双语的」。没有词库时预期会提示缺库。按 **Esc** 收起。

## 升级前备份

1. 在「关于 Glosel」记录版本，点「检查更新」才会向 GitHub 查询。提示有新版时，可主动打开发布页查看变更并自行下载。应用不会自动安装，也不会一并更新词库。
2. 中键点击托盘图标确认数据目录。可在生词本另行[导出全部 JSON](usage.md#导入与导出)，记录条数。退出托盘并关闭独立窗口，再复制文件，避免遗漏 SQLite 的配套文件。
3. **便携版**备份完整解压目录，包括标记、程序、数据和可选手动词库。**安装版或源码版**备份整个 `%APPDATA%\Glosel`，另存手动放置的 `ecdict-p03.sqlite`，保留对应安装包或源码版本。不要把备份放进待替换的目录。
4. 核对备份中的 `config.toml`、已有的 `vocabulary.sqlite` 和整个 `dictionaries` 目录。请保留清单与各版本文件的相对位置。导出文件只含收藏，不含设置、词库和 Windows 凭据。备份和导出都应私下保管。

## 更换版本

- **便携版**在同一磁盘的另一个空目录完整解压已校验的新包。只用新的 `glosel.exe` 替换原主程序，保留原标记、数据及手动词库。保留新版的许可文件，当前程序的声明可用 `.\glosel.exe --licenses` 查看。
- **安装版**用已校验的更高版本安装包升级。当前原型允许同版本、相同程序重装，拒绝降级及同版本不同程序，包括不同构建的 `0.1.0`。不要手工替换安装版 EXE。若用过[初版卸载格式](../developer/phase-3-distribution.md#p3-64-安装升级与恢复)，备份后用原卸载器卸载，再安装新版。
- **源码版**按[构建步骤](../../README.md#快速开始)构建目标版本，保留原有的运行模式和数据目录。

在程序目录打开 PowerShell，先执行 `.\glosel.exe --version` 和 `.\glosel.exe --check-config`。已配置的便携版应显示 `portable=true`，安装版为 `false`。核对[服务顺序和外发权限](privacy.md)，尤其是跨机器恢复的程序路径。已有托管词库时运行 `.\glosel.exe --check-dictionary`。确认备份有效后，已有生词本的用户可运行 `.\glosel.exe --check-vocabulary` 核对条数，**这条命令可能创建或迁移数据库**。最后启动，检查收藏、快捷键、登录启动和公开样例。

## 失败后恢复

| 遇到的情况 | 处理顺序 |
| --- | --- |
| 解压中断或文件被占用 | 停止替换，退出程序，重新在空目录解压完整包。原便携目录已不完整时，把整份备份复制到另一个可写目录，核对标记和配置后再启动 |
| 安装提示升级未完成 | 用**上次的同一目标安装包**重试，版本和主程序摘要都要相同。完成前不能换包或卸载。若仍报归属冲突，保留现场并反馈，不手删登记、快捷方式或暂存文件 |
| 配置、收藏或托管词库损坏 | 退出后保留故障目录副本。便携版恢复整套备份。安装版先确认程序版本兼容且升级已完成，将原数据目录改名保留，再把对应备份完整复制回原位置。重复上节检查，勿让旧程序打开已迁移的数据库 |
| 仅剩收藏导出文件 | 先保留故障数据，在独立的新便携目录中导入 JSON 或 CSV，核对新增、重复和无效条数。需要重新配置服务和安装词库 |

## 卸载与移除

退出后，安装版在 Windows「已安装的应用」中选择 Glosel 卸载。卸载器只清理归属于本安装的项目，包括精确匹配的登录启动项。保留用户数据、独立便携目录和凭据。便携版移除前请把备份移到别处，移除整个目录会连同其中的收藏一起移除。清理共享数据或在凭据管理器删除密钥前，请确认其他副本不再依赖它们。

[Windows 10 虚拟机手测](../developer/phase-3-distribution.md#windows-10-虚拟机反馈)已确认同版重装后配置、收藏和词库仍可用，卸载后这些数据仍保留。[专项测试](../developer/phase-3-distribution.md#c19-登录项归属与便携数据隔离)确认卸载器移除本安装的登录项，保留其他路径的同名登录项和独立便携数据。两次正式发行间升级及新版浏览器跳转仍待验证。
