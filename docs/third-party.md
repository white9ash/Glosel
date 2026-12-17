# Glosel 第三方声明

Glosel 是个人自用的 Windows 划词翻译项目，项目源码采用 MIT 许可证。第三方代码、数据、图形、商标和服务各自适用其原有条件。

Windows x86_64 分发程序可在 PowerShell 中运行 `.\glosel.exe --licenses`，离线输出项目许可、本说明、安装组件声明、依赖索引和许可正文。直接用 Cargo 构建的开发版仅输出项目许可与本说明。详见[项目仓库](https://github.com/white9ash/Glosel)和[依赖清单](https://github.com/white9ash/Glosel/blob/main/docs/windows-dependencies.csv)。

## 随程序交付

- 界面使用 Zed 的 GPUI 0.3.0 系列（Apache-2.0）。网络使用 Tokio、reqwest、rustls、ring 等，包含 webpki-roots 提供的 Mozilla 信任锚数据（CDLA-Permissive-2.0）。ring 的 ISC、Apache-2.0 及源包内其他声明分别保留。
- 词库与生词本通过 rusqlite、libsqlite3-sys 使用内置的 SQLite 3.55.0。绑定代码和 SQLite 本身分别列示。[SQLite 来源声明](https://www.sqlite.org/copyright.html)将可交付的 SQLite 代码列为公有领域。
- 国际化与文本处理包含 ICU4X、Unicode 数据和相关实现。Rust 标准库声明另列，保留工具链提供的跨平台索引，其中包含其他平台的文件及例外。
- Google 翻译结果使用 Google Translate 的[官方署名图形](https://docs.cloud.google.com/translate/attribution)，来自官方资源包的 png/color-regular@2x.png。该标识仅用于说明翻译来源。选用 Google 翻译时，译文由 Google Translate 自动生成。[Cloud Translation API](https://cloud.google.com/translate) 由 Google 提供。
- 仅安装版包含 NSIS 3.13 的安装与卸载运行部分，使用 Unicode x86 桩、System 插件、简体中文语言文件、默认界面资源和 zlib 压缩。System 插件文档注明 Copyright © 2002 brainsucker (Nik Medved) 及 Copyright © 2002–2026 NSIS Contributors。下附 NSIS 发行包 COPYING 中适用的声明，详见 [NSIS 许可](https://nsis.sourceforge.io/License)。便携版不含安装组件。

## 可选联网与下载

- Google 网页翻译是实验选项，原文会进入请求 URL。Google Cloud Translation Basic v2 和 OpenAI 兼容服务可能计费。选择按序转交时，多个服务可能收到原文。服务端处理方式以用户所选服务的条款为准。
- 开启单词录音且允许联网时，点击口音按钮会向 Free Dictionary API 查询该单词，按来源请求 Wikimedia Commons 的录音。文件作者、原始页面和具体许可见词条中的署名链接。程序包不包含录音或录音索引。
- 点击「检查更新」后，程序匿名查询 GitHub Releases。用户自行打开核验过的发布页下载新版本。查词和更新词库均不触发应用更新。

## 用户自备

- Windows 提供 Direct3D、DirectWrite、UI Automation 和系统 ICU 等组件。当前 x64 程序还依赖 VCRUNTIME140.dll。若启动提示缺少此文件，请按[微软官方说明](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)安装或修复 x64 Visual C++ v14 运行库。两种分发包均不附带或自动安装运行库。
- 本机 ECDICT 精简库及清单由用户自行准备。上游 ECDICT 仓库标注 MIT，Copyright (c) 2025 Linwei。请保留上游声明，另行核对词条内容的使用权限。Glosel 不附带词库或用户收藏。
- Windows 提供系统组件和已安装的语音。可选的 Piper 1.9.1（GPL-3.0-or-later）、Python、ONNX Runtime、模型及配置均由用户另行安装。各模型和训练资料有独立的来源及使用条件。
- 在线服务的账户、端点和 API Key 由用户配置，密钥保存在 Windows 凭据管理器。程序包不含个人配置、密钥或模型。

## 未开放

暂无公共词库分发源。Collins 仅有本机回环模拟，不提供真实词条或音频。Google 在线语音合成未接入。Google 网页翻译的正式分发范围仍待确认。详见[服务和数据来源](https://github.com/white9ash/Glosel/blob/main/docs/source-acceptance.md)。

## 依赖索引说明

索引的 target 表示产生了 Windows 目标产物，host 表示只在主机构建阶段使用。索引覆盖直接及传递依赖，包含构建工具和过程宏，不表示每个包的全部代码都进入最终程序。每项保留包名、版本、原始许可表达式和来源。方括号中的编号对应附录正文。重复文本只列一次。

部分归档未附独立许可文件。AccessKit、lyon、profiling、svg_fmt 和 zune-inflate 所列版本按其声明收录 Apache-2.0 文本。[Taffy](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE) 使用上游版权行和 MIT 条款。[SeaHash](https://docs.rs/crate/seahash/4.1.0/source/Cargo.toml.orig) 按发布清单列出作者并附标准 MIT 条款，未推定版权年份。

## 设置页图标

Google 翻译使用 [Google 产品图标](https://www.gstatic.com/images/branding/product/2x/translate_48dp.png)。Google Cloud、DeepSeek 和 OpenAI 图标来自 [Lobe Icons](https://github.com/lobehub/lobe-icons/tree/master/packages/static-svg/icons)，调整了渲染尺寸。品牌图标仅用于区分服务，商标归各权利人所有。

MIT License

Copyright (c) 2023 LobeHub

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
