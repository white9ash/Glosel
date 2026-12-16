# P3-8.1　Windows 依赖与许可核对

2026-12-16 · [第三方声明](../third-party.md) · [依赖清单](../windows-dependencies.csv) · [来源与费用](../source-acceptance.md#p3-31-来源与交付清单) · [任务清单](phase-3-tasks.md)

**当前原型的声明已编制，C23 部分通过。** 两种分发方式都能离线导出项目 MIT 文本和第三方声明。下列记录覆盖本机构建、便携包和隔离安装。[用户指南核对](verification.md#p3-82-用户指南核对)列出当前支持范围和恢复演练。正式候选包、最终开放的服务和干净账户仍需复核。

## 交付边界

| 分类 | 内容 | 核对方法或限制 |
| --- | --- | --- |
| 两种包共有 | Glosel 四个工作区 crate、配置模板、依赖代码、Rust 标准库、SQLite、信任锚、Google 署名图形、内嵌许可 | 解包前后比对程序和许可输出。MIT 仅指 Glosel 自有代码和文档 |
| 仅 ZIP | 根目录的 `LICENSE.txt`、`THIRD-PARTY-NOTICES.txt`，`Glosel/` 下的程序、空标记和 `README.txt` | 五个文件按白名单逐项读取。升级后以新程序的 `--licenses` 为准 |
| 仅安装版 | NSIS 安装与卸载运行部分、System 插件、语言、默认图形和 zlib 模块 | 只安装主程序及卸载器，另建开始菜单快捷方式和卸载登记。许可嵌入主程序，未改变卸载器的文件归属规则 |
| 可选联网与下载 | Google 网页、Cloud Basic v2、用户配置的兼容端点、Free Dictionary API、Wikimedia Commons 和 GitHub Releases | 只提供调用代码。下载录音须展示该文件作者与许可，更新只在用户确认后打开发布页。未打包词条、音频、翻译响应或服务密钥 |
| 用户自备 | Windows 及系统语音、x64 VC++ 运行库、本机 ECDICT、Piper 环境及模型、服务账户 | 不附安装器、系统 DLL、CSV、词库、模型、收藏或本机设置。自备数据另核对使用和再分发条件 |
| 未开放 | 公开词库源、真实 Collins 接口、Google 在线语音合成 | 仅保留本地安装、回环模拟或评估记录。Google 网页翻译目前为实验选项，能访问服务不能证明已获得正式分发授权 |

## 依赖范围

[清单生成器](../../scripts/windows_notices.py)以 [Cargo.lock](../../Cargo.lock) 和 Windows x86_64 的实际 Release 构建为依据。包名和版本共同标识一个发布包。Cargo 报告 325 个包，扣除 4 个工作区成员后得到 **321 个第三方包，314 个不同名称**。其中 277 个产生目标侧产物，44 个只在主机侧构建。未把其他平台和仅用于测试的锁文件条目一并列入。链接器仍可裁剪未用代码。

四个 crate 直接使用 25 个不同的外部包。下表按主要用途列出，版本、原始许可表达式、来源与许可材料摘要均在 [CSV](../windows-dependencies.csv) 中。

| 用途 | 直接依赖 |
| --- | --- |
| 窗口与 Windows | gpui、gpui_platform、raw-window-handle、windows、windows-future、windows-registry、windows-sys |
| 异步与 HTTP | async-channel、tokio、reqwest、httpdate、percent-encoding、url |
| 数据与校验 | csv、regex、rusqlite、serde、serde_json、sha2、toml、semver |
| 错误与日志 | anyhow、thiserror、tracing、tracing-subscriber |

- **许可文本**　逐包读取本机锁定源码中的 LICENSE、COPYING、NOTICE、AUTHORS、COPYRIGHT 等材料，包含嵌套目录，排除顶层测试、示例和基准目录。保留原始组合表达式，尤其是 ring 的 `Apache-2.0 AND ISC` 和 unicode-ident 的 Unicode 条件。按组件和相对文件名标注正文编号，相同文本共用编号。CSV 最后一列摘要覆盖规范化后的相对路径与正文，包归档校验值另见 Cargo.lock。
- **缺少独立许可文件的 11 个归档**　AccessKit 三项、lyon 两项、profiling 两项、svg_fmt、zune-inflate 共九项采用清单允许的 Apache-2.0 文本，另保留 zune-inflate 文件头。[Taffy 0.16.1](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE) 按归档记录的源码提交核对两行版权声明。[SeaHash 4.1.0](https://docs.rs/crate/seahash/4.1.0/source/Cargo.toml.orig) 仅查到作者及 MIT 声明，附作者与标准条款，未核实独立版权原文。上述补充仅适用于列出的版本。
- **Rust 与原生代码**　读取固定 Rust 1.100.1 工具链的 `share/doc/rust/COPYRIGHT-library.html` 及许可证目录，保留跨平台标准库索引和正文，独立于 321 个包。GPUI 0.3.0 系列使用 Apache-2.0。rusqlite 0.44.0 启用 bundled，libsqlite3-sys 0.41.0 的 MIT 声明和[SQLite 本体](https://www.sqlite.org/copyright.html)分开处理，随附源码版本为 3.55.0。webpki-roots 1.0.12 使用 CDLA-Permissive-2.0。
- **安装组件**　[安装脚本](../../scripts/glosel.nsi)启用 Unicode 和 zlib，调用 System 插件。对照 [NSIS 许可](https://nsis.sourceforge.io/License)及本机 NSIS-Tool 3.13.0 归档，提取 [COPYING 的适用部分](../nsis-zlib.txt)。编译前核对归档 SHA-256 和声明文本。未使用 bzip2、LZMA、外部皮肤或第三方下载插件。Python、makensis、MSVC 和 SDK 属构建工具，不随包提供。
- **系统运行库**　`dumpbin /dependents` 确认主程序导入 VCRUNTIME140.dll、Universal CRT 接口、icuuc.dll 和 Windows 图形、辅助功能等组件。导入表不覆盖运行时动态加载。两种包均未带 VC++ 安装程序。干净账户复测要核对[微软 x64 运行库](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)与当前构建工具集的兼容性。
- **图形与服务**　[Google 标识](../../crates/glosel/assets/google-translate.png)按[已有来源记录](../archive/phase-0/google-translation.md)和[官方署名指引](https://docs.cloud.google.com/translate/attribution)核对，文件 SHA-256 为 `13ba2624dd65b0bd00b41cf775df73f5a1d6c898c78ea7675485dc8b10715380`，原始字节可在程序中找到。本轮未重新下载资源包。Cloud 标识规范不能替代网页翻译接口授权。

## 更新与复测

在 Windows x64 仓库根目录使用已缓存的工具链和锁定依赖。常规打包读取已审清单，复算许可摘要并将实际构建的 Cargo 产物与清单比对。缺少声明、来源变化或包集合不符会停止打包。开发版的 `--licenses` 仅含项目许可和第三方说明，打包时额外嵌入完整索引与正文。

```powershell
python -I -X utf8 scripts/test_windows_package.py
./scripts/check-phase1.ps1
python -I -X utf8 scripts/build-portable.py
python -I -X utf8 scripts/build-installer.py
```

只有依赖变更时才执行 `python -I -X utf8 scripts/windows_package.py --refresh-notices`，检查 CSV 差异及新增的嵌入数据、原生组件和许可证，再重新打包。生成清单本身不代表许可审核通过。安装后验收按[隔离测试说明](phase-3-distribution.md#构建与隔离复验)单独授权运行。

## 本机验收

Windows 11 x64，基于 `bc1f72d` 加本轮变更。两份未签名原型及程序版本均为 0.1.0。常规安装包只构建和校验，安装卸载使用同源隔离测试包。

| 文件或输出 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `glosel.exe` | 23,031,296 | `60b5fac43e145be678171dbadaa5eb84c3f95224bb42b199cdcbb3697b6e409d` |
| `Glosel-v0.1.0-windows-x86_64-portable-prototype.zip` | 8,918,319 | `7e06c2defcd1110185465c04ae7a48c054c41d57f3779760695ee6cac91ac9f3` |
| `Glosel-v0.1.0-windows-x86_64-installer-prototype.exe` | 8,942,927 | `9c7e087f366e3ef43e79363c4a37c1a06e9c51993e7053a97edd919120fcbc72` |
| `glosel.exe --licenses` 完整标准输出 | 694,391 | `466e29f4ecaed6233078884526591271b98bf1858af78b0d994b4095037fcd16` |

- **离线检查通过**　格式、Clippy、335 项工作区测试、145 组代表用例、8 项 Python 打包测试。30 项专项默认跳过。新增测试涵盖许可缺失、版本变化、目标与主机依赖区分、嵌套文本和去重。
- **便携包通过**　逐项复核五个归档文件、321 个包的索引及 239 个正文编号。项目许可加一个换行再拼接第三方文件，与程序标准输出逐字节相同。两种包的摘要均与校验文件一致。
- **隔离安装通过**　安装后导出与 ZIP 一致。首次重装后的异物测试直接写入刚退出的 EXE 遇到拒绝访问。改用已有的限时移动函数保留原件、放入异物并还原，重跑安装、重装、主动占用反例和卸载通过。两种模式各 130 次词库查询均无应用更新请求。
- **发布前待核**　补核 SeaHash 上游声明、网页翻译开放与标识使用范围，在干净环境按用户指南复测最终候选包，重查文件、动态依赖、许可和摘要。未在本轮签名或发布。
