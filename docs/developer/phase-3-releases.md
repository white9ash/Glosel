# P3-7　应用版本与 GitHub Releases

2026-12-15 · [任务清单](phase-3-tasks.md) · [分发与升级](phase-3-distribution.md) · [官方发布页](https://github.com/white9ash/Glosel/releases)

**C21 通过，C22 部分通过。** 已实现版本判定和[手动检查更新](#p3-72-手动检查更新)。[双模式复测](#p3-73-双模式验收)中，启动和查词均未发起应用更新请求。GitHub 最新正式版接口返回 404，实际新版跳转仍待验证。推送源码不会创建标签或发布 Release。

## 版本来源

唯一版本号位于[工作区 Cargo.toml](../../Cargo.toml) 的 `workspace.package.version`，四个 crate 均继承此值。当前为 `0.1.0`。路线图上的 v0.9、v1.0 表示里程碑，不能据此改动程序版本。修改版本时同步 Cargo.lock 中的工作区条目。已发布内容有变化时递增版本，避免同号不同程序。

[核心模块](../../crates/glosel-core/src/release.rs)用 Cargo 编译期版本生成产品标题。「关于 Glosel」、独立的 `glosel.exe --about` 和 `glosel.exe --version`（简写 `-V`）共用标题。独立入口不依赖现有配置，不注册热键，打开时不自动检查更新。

[两种打包脚本的共用检查](../../scripts/windows_package.py)读取 `cargo metadata --locked --offline --no-deps`，拒绝工作区版本不一致，并核对实际程序的 `--version` 输出。安装器的数字文件版本为 `X.Y.Z.0`，显示版本、产品版本和卸载登记使用 `X.Y.Z`。

| 对象 | 规则 | 以当前版本为例 |
| --- | --- | --- |
| 关于和命令行 | 产品名加版本号 | `Glosel 0.1.0` |
| Git 标签和 Release 标题 | 小写 v 加三段式版本，标题加产品名 | `v0.1.0`、`Glosel v0.1.0` |
| 正式便携包 | 标签、平台、架构和用途 | `Glosel-v0.1.0-windows-x86_64-portable.zip` |
| 正式安装包 | 标签、平台、架构和用途 | `Glosel-v0.1.0-windows-x86_64-installer.exe` |
| 本机原型 | 扩展名前加 `-prototype` | `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` |
| 开发预览包 | 仅限便携版，扩展名前加 `-preview` | `Glosel-v0.1.0-windows-x86_64-portable-preview.zip` |
| 摘要 | 完整文件名后加 `.sha256` | 每行包含小写摘要、两个空格和完整文件名 |

默认生成原型。两个脚本都支持显式传入 `--release-tag vX.Y.Z`，仅当标签与工作区严格相等时生成正式命名的本地文件。参数只负责校验和命名，不创建 Git 标签、不签名、不上传。发布前须另行检查标签指向已验收提交、许可和候选包摘要。当前两种 Windows 打包均只接受纯数字三段式正式版本，每段 0–65535，无前导零。预发布构建可从源码运行，不作为正式更新候选。

## 开发预览包

在 Windows x64 按[本地验证](../../CONTRIBUTING.md#本地验证)准备依赖，从仓库根目录运行以下命令。构建便携包无需 NSIS。

```powershell
python -I -X utf8 scripts/build-portable.py --preview
```

脚本在 `target/dist` 写入预览 ZIP 和同名 `.sha256`，会替换此前同名的预览文件。保留这两个文件一起[核验和试用](../user/installation.md#校验与首次启动)。除便携包原有的五个文件外，预览包只增加 `Glosel/Demo.cmd`，用于双击启动程序自身的离线演示。验证时仅在临时目录放入合成词库和配置，不运行图形界面。

`--preview` 与 `--release-tag` 互斥。预览后缀仅用于区分本地包，程序仍显示工作区版本。该命令不签名、不发布、不创建标签。[C24 候选核验](phase-3-candidate.md)仍只接受原有五项清单，预览包不能用于正式发布验收。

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
- 仅接受与本地构造的 `https://github.com/white9ash/Glosel/releases/tag/vX.Y.Z` 逐字匹配的 `html_url`。不采用响应中的下载地址或任意链接。启动、普通查询和词库更新不触发应用检查。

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

## P3-7.2 手动检查更新

从托盘打开「关于 Glosel」或运行 `glosel.exe --about`。点击「检查更新」后，[更新客户端](../../crates/glosel-engine/src/update.rs)向固定接口发起一次匿名 HTTPS GET，不携带选区、配置或翻译凭据。请求包含读取正文在内最多等待 10 秒，正文上限 256 KiB。不跟随重定向，不自动重试。

| 状态 | 关于窗口行为 |
| --- | --- |
| 检查中 | 可点「取消检查」。关闭窗口或切换到托盘操作反馈也会中止请求。重复打开关于窗口保留当前进度 |
| 远端版本更高 | 显示版本号。点「打开发布页」才调用系统浏览器，点击时再次核对当前检查结果。应用不下载或安装文件 |
| 版本相同或本机更高 | 分别提示已是最新正式版、当前版本高于正式版，均不显示发布页按钮 |
| 没有可用结果 | 区分未找到公开正式版、请求受限、连接失败、超时、服务异常和发布信息错误。可点「重试」，不沿用旧链接 |

### C22 验收记录

2026-12-15，Windows 11 x64，基于 `47c68ff` 加本轮变更。

- **本机回环**　[网络测试](../../crates/glosel-engine/src/update/tests.rs)核对请求路径和请求头，覆盖三种版本关系、重定向、403、404、429、503、错误地址、无效或过大的正文、读取超时、断连、取消与重新请求。
- **离线交互逻辑**　[窗口测试](../../crates/glosel/src/desktop/notice/tests.rs)覆盖重复点击、取消、窗口销毁、重试和迟到结果。用回调记录将交给浏览器的地址，确认重查时旧链接失效。未调用实际浏览器。
- **桌面与真实渠道**　从隔离便携包启动 `--about`，显示 `Glosel 0.1.0`。点击「检查更新」一次，看到「取消检查」，随后显示「GitHub 暂时拒绝请求，请稍后再试。」和「重试」。此提示对应 403 或 429，未区分具体状态码。未重试，未下载文件，关闭后未生成便携配置。实测程序 SHA-256 为 `6C6BDFEFAE968C42A1E42AB40C67FF34FD66EC418C9807E55A293D0C63D97AD1`。
- **最终构建**　桌面验证后提取了发布页点击回调并补充测试。下表为重新打包的原型，未重复联网或运行安装程序。`./scripts/check-phase1.ps1` 通过格式、Clippy、332 项测试及 142 组代表用例，其中 C22 占 6 组。30 项专项默认跳过。`python -I -X utf8 scripts/test_windows_package.py` 通过 3 组测试。两个包的 SHA-256 均与摘要文件一致，ZIP 内程序与打包输入一致。

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `glosel.exe` | 22,313,984 | `CF8C10BB2758DC2E9163CB1EF96360B89F78108058402DDE6E6C7026AF854546` |
| `Glosel-v0.1.0-windows-x86_64-portable-prototype.zip` | 8,786,566 | `F9B6B381AFB89BEA74236D834ED4D3220B5FF217909EAACE73307E7E31366E1E` |
| `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` | 8,870,485 | `CA30F9A7A366A12BA0BFDEA35459DC9C31E867B1776EEAC13ADDC746BA5BBB6C` |

## P3-7.3 双模式验收

2026-12-15 · C22 部分通过 · Windows 11 x64 · 基于 `aa485c9` 加本轮变更。以下两种布局使用同一份 Release 构建。应用更新次数按[更新客户端](../../crates/glosel-engine/src/update.rs)调用 HTTP 发送前的 `update_request` 事件统计，仅开启 `GLOSEL_PERF=1` 时记录。事件不含 URL、选区、凭据或响应正文。统计范围限于 Glosel 应用更新请求，未抓取系统流量。

### 构建与分发

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `glosel.exe` | 22,321,152 | `3755511AFE59D9DD2721D23B083369AA4F53B82E6FDBD10508D8BF90F9AA500A` |
| `Glosel-v0.1.0-windows-x86_64-portable-prototype.zip` | 8,787,552 | `D169C15D760C8DB3DD7F3A38B788DE5E671D365AB8750162F2970775270962CD` |
| `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` | 8,871,061 | `8AFF52AC44F0BDAE47C72542AE762B1C91D5D82D05879F1F66150234FDCD7134` |

两个原型的 SHA-256 均与摘要文件一致。常规安装包只构建和校验，安装后检查使用[同源隔离安装器](phase-3-distribution.md#构建与隔离复验)。在仓库根目录运行以下脚本，第三条涉及隔离安装卸载，须单独授权。

```powershell
python -I -X utf8 scripts/build-portable.py
python -I -X utf8 scripts/build-installer.py
python -I -X utf8 scripts/build-installer.py --verify-isolated
```

| 受测程序 | 版本与模式 | [词库和查询验证](../../scripts/windows_package.py) | 应用更新请求 |
| --- | --- | --- | ---: |
| ZIP 解压程序 | Glosel 0.1.0，`portable=true` | 用合成词库检查更新、安装、自检，30 次重开和 100 次热查询全通过 | 0 |
| 隔离安装后的程序 | Glosel 0.1.0，`portable=false` | 同一组词库操作及 130 次查询全通过，重复安装和卸载检查通过 | 0 |

### 桌面与真实渠道

经授权用 Computer Use 复测。安装版布局使用无标记的同摘要程序与临时 `APPDATA`，便携版使用 ZIP 解压目录。分别运行 `--about`，再按[时延验收配置](../archive/phase-3/phase-3-performance.md)运行 `--measure-latency`。该命令复用常驻取词流程，四次查询完成后正常退出。手动词库摘要与[五应用基线](../archive/phase-3/phase-3-baseline.md)一致。使用[记事本样例](../../fixtures/Glosel-P13.txt)，未使用真实剪贴板、翻译服务或登录项。

| 布局 | 操作 | 实际结果 | 应用更新请求 |
| --- | --- | --- | ---: |
| 安装版 | 打开关于窗口后直接关闭 | 显示 Glosel 0.1.0 和「检查更新」，正常退出 | 0 |
| 便携版 | 打开关于窗口，点击一次「检查更新」 | 显示 Glosel 0.1.0，检查中可取消，结束后提示未找到公开正式版，可重试 | 1 |
| 安装版 | 启动、选中 bilingual，按 Alt + Q 四次 | 4/4 精确命中，四次结束事件均成功 | 0 |
| 便携版 | 启动、选中 actioned，按 Alt + Q 四次 | 4/4 还原为 action，四次结束事件均成功 | 0 |

本轮唯一一次真实匿名检查触发 404 对应的「GitHub 上未找到公开正式版。」提示。未误报已是最新版，未显示发布页按钮，未重试。前次拒绝响应保留在上方记录。两次关于窗口均未创建用户配置。测试后关闭样例标签，清理隔离目录。

### 离线回归与剩余条件

在仓库根目录运行 `./scripts/check-phase1.ps1`，格式、Clippy、334 项测试和 144 组代表用例通过，其中 C22 共 8 组。30 项专项默认跳过。`python -I -X utf8 scripts/test_windows_package.py` 的 3 组打包测试通过。

- [双模式联测](../../crates/glosel/src/desktop/notice/tests/dual.rs)分别启动测试程序副本，按便携标记和隔离的 `APPDATA` 定位配置。每种模式在配置加载、服务装配、安装词库和首次查词阶段的应用检查次数均为 0。随后主动发起 7 次回环检查，覆盖取消、超时、读响应时断连、无法建立连接、地址异常、版本相同和发现新版。仅新版可通过点击回调交出对应的官方标签页。未修改系统网络设置。
- 应用检查等待响应时，`bilingual` 仍命中词库 V1。仅检查词库时版本不变，安装 V2 后原查询进程读到 V2。取消、失败和版本提示均未改写配置或当前词库清单。
- [普通翻译联测](../../crates/glosel/src/desktop/work/queries/submission.rs)在同一 Tokio 线程复用图标和快捷键流程。普通翻译与缓存命中没有启动应用检查。更新请求挂起期间，另一条未缓存的翻译成功返回，更新连接中断后仍能命中翻译缓存。
- **仍待验证**　需有高于受测程序的公开正式版后，按授权用两种模式检查新版，确认只在用户点击后打开浏览器，并核对实际仓库和版本标签。另在 P3-6.3 的干净账户补验常规安装版。未创建标签或发布测试版本，未把回环断连计为整机断网实测。
