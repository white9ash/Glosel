# 翻译与数据源验收

## P3-3.1 来源与交付清单

2026-12-15 · [任务清单](developer/phase-3-tasks.md#p3-3词典翻译与发音) · 基线 `0db7882`。以下是源码试用与候选包的工程边界。价格为核查日公开档位，实际以项目、地区及合同为准。标记「待核」的资料不列入本次分发范围。当前原型见[第三方声明与分发核对](developer/phase-3-notices.md)。C23 仍要按最终 ZIP 和安装包逐文件复核。

### 词典

| 来源与费用 | 当前读写及署名 | 分发范围与缺口 |
| --- | --- | --- |
| [ECDICT 固定版本](https://github.com/skywind3000/ECDICT/tree/39cfb9672c0906b63569e0453c2e6abfb9ab182a)，本地查询无服务费 | [MIT](https://github.com/skywind3000/ECDICT/blob/39cfb9672c0906b63569e0453c2e6abfb9ab182a/LICENSE)，Copyright (c) 2025 Linwei。保留完整版权及许可声明。只读 SQLite，保留已安装版本。用户主动收藏本地命中后可按[交换约定](developer/vocabulary.md)导出快照，须有相应内容使用权 | 可交付 Glosel 读取器和本机安装功能。暂不携带 CSV、SQLite、词库清单或收藏。公开源关闭。发布数据前补齐第三方词表、释义、音标和派生字段的授权链及随附声明 |
| [Collins 英汉及词条发音](https://api.collinsdictionary.com/api/v1/documentation/html)，[双语档](https://www.collinsdictionary.com/collins-api)前 5,000 次/月免费，5,001–30,000 次为 £75/月另加 VAT | [API 条款](https://blog.collinsdictionary.com/terms-conditions-collins-api/)区分个人非商业用途与商业许可，按应用申请密钥，按授权显示来源及版权，禁止用存储替代后续请求。当前仅显示「Collins · 本机模拟」，不缓存、收藏或导出 | 仅保留回环模拟。无真实词条、音频、密钥或公共接口。待核英汉产品编码、展示与裁剪、音频重放、持久化及分发授权。可改用获准的本机词库 |

本轮重算本地 CSV、LICENSE 和 45,789,184 字节精简库的 SHA-256，与下方 P0-3 三项摘要一致。摘要只用于识别文件。用户导入的 CSV、JSON 及其中自报的来源也不能充当再分发许可。

### 翻译

Google 和兼容服务只在各自实例的[内存缓存](../crates/glosel-engine/src/cache.rs)内保存完整成功结果，最多 32 条，每条另有 32 KiB 预算。退出即失效，不写生词本，不提供译文文件导出。用户可主动复制已完成的译文正文。服务端保留、客户缓存权和输出使用权须按各自条款核对。候选包不含用户配置、凭据、请求或响应样本。

| 来源与费用 | 标识、许可依据与缺口 | 可交付范围 |
| --- | --- | --- |
| [Google Translate 网页](https://translate.google.com/)，免密钥实验选项，无已确认的 API 免费配额 | [通用条款](https://policies.google.com/terms?hl=en)限制违反机器可读指令的自动访问。原文进入 URL，未确认该网页路径的第三方客户端授权、缓存及服务保障 | 仅记录现有试用能力。正式发布前单独决定是否开放，不附会话材料或共享凭据。可退回离线或由用户另选已授权服务 |
| [Cloud Translation API](https://cloud.google.com/translate)，用户自备凭据和结算项目。[NMT 基础档](https://cloud.google.com/products/translate/pricing)按目标语及输入字符计，每月首 50 万字符以 10 美元抵扣覆盖，后续基础档 20 美元/百万字符 | [专项条款](https://cloud.google.com/terms/service-terms)及[归属要求](https://docs.cloud.google.com/translate/attribution)要求清楚说明机器翻译，结果旁提供官方标识，应用说明和帮助链接至服务。按[数据说明](https://docs.cloud.google.com/translate/data-usage)核对云端处理 | 可保留适配器、帮助链接和按规范展示的标识。待按实际合同及最终界面复核，未验个人密钥成功响应 |
| 用户指定的 OpenAI 兼容端点，按服务商、模型及输入输出计费，回环模拟无外部账单 | 界面标识 AI 服务序号，配置预览可查地址与模型。协议兼容不代表特定提供商的条款。实际端点未指定，费用、留存、训练、缓存、输出权及额外署名均待核 | 仅交付通用适配器和无密钥示例。无模型、第三方客户端或用户提示词随包。逐端点确认后才测真实请求 |

两条 Google 路径共用[结果栏](../crates/glosel/src/popup.rs)中的[官方图片](../crates/glosel/assets/google-translate.png)。来自[官方资源包](https://docs.cloud.google.com/static/translate/images/google-translate-attribution.zip)的 `png/color-regular@2x.png`，仓库文件 SHA-256 为 `13BA2624DD65B0BD00B41CF775DF73F5A1D6C898C78EA7675485DC8B10715380`。该图已嵌入程序，C23 需核对使用场景、背景对比度和尺寸，不能当作 Glosel 自有图标。

### 录音与合成

语音不进入收藏或 CSV、JSON。录音不缓存。Piper 和 Windows 已完成的合成音频只在语音子进程内复用，最多 8 条、合计 4 MiB，停止或关闭时释放。以下可选组件均不随包提供，仅保留 Glosel 的调用代码、来源说明及用户自备步骤。

| 来源与费用 | 署名、许可与实际处理 | 不随包提供及待核内容 |
| --- | --- | --- |
| [Free Dictionary API](https://dictionaryapi.dev/) 免费索引及 Wikimedia Commons 录音，无项目付费密钥 | 点击后按单词和口音核验文件、作者及许可，展示作者和许可链接。[英式 apple](https://commons.wikimedia.org/wiki/File:En-uk-apple.ogg) 为 Association Shtooka、Judith Franck，CC BY 3.0 US。[美式 apple](https://commons.wikimedia.org/wiki/File:En-us-apple.ogg) 为 Dvortygirl，采用 CC BY-SA 3.0 | 不含索引、原录音或 MP3 转码。其他文件逐一核对，改编须核对更改说明和相同方式共享要求。缺署名或不支持的许可走系统回退 |
| [Piper 1.9.1](https://pypi.org/project/piper-tts/1.9.1/) 与 [LJSpeech medium](https://huggingface.co/rhasspy/piper-voices/blob/main/en/en_US/ljspeech/medium/MODEL_CARD)，本机推理，无按次 API 费 | 界面标示 Piper。PyPI 标注 GPL-3.0-or-later。[模型文件](https://huggingface.co/rhasspy/piper-voices/blob/main/en/en_US/ljspeech/medium/en_US-ljspeech-medium.onnx)所在仓库标注 MIT，模型卡将训练集列为公共领域。分别审查引擎、权重和语料 | 不含 Python 环境、引擎、ONNX Runtime、模型及其 JSON。捆绑前逐项复核适用许可、声明、对应源码提供方式及依赖，记录具体版本 |
| [Windows 系统合成](https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.speechsynthesizer)及桌面 SAPI，使用已装音色，无在线请求费 | 标示系统语音或回退，按语言和口音匹配。具体使用条件取决于[系统许可](https://www.microsoft.com/en-us/useterms)及音色提供方 | 不复制系统组件、音色或合成样本，不自动安装。外部音色与音频再利用权待逐项核对 |

早期评估的 Google 在线 TTS 未接入，费用及限制见下方历史记录。当前功能与回退条件见[语音来源](archive/phase-2/phase-2-voice-sources.md)。

## P0-3 翻译与数据源收尾验收

2026-12-13 · Windows 11 x86_64 构建 26300 · Rust 1.100.1 MSVC · [路线图](roadmap.md) · [产品需求](requirements.md)

**本报告记录 P0-3 初次核查时的结果。** 当时主程序仅支持离线回显，独立探针已能构建和查询精简词库、用本机中文音色合成语音。本轮未使用账号、密钥或用户选区，未开通服务、修改系统音色或分发数据。后续已接入本地英文单词查询并完成[网页翻译闭环](archive/phase-0/translation-acceptance.md)，最新判定见[总体验收](archive/phase-0/phase-0-acceptance.md)。

## 可用性清单

| 能力 | 本轮证据 | 首次使用与后续条件 |
| --- | --- | --- |
| Google 普通翻译 | Basic v2 固定样例两次无凭据请求均为 HTTP 403，复核得到 JSON `PERMISSION_DENIED` | 官方路径需要认证和结算。未验证授权成功响应，不能承诺现有客户端免配置翻译。 |
| ECDICT 本地查询 | 生成 SQLite，1,210 次固定样例查询均符合预期 | 有库即可离线查词。当前库只在本机验收目录，尚无分发包。词性、双音标和数据来源需补证。 |
| Collins 英汉词典 | [公开英汉词条](https://www.collinsdictionary.com/dictionary/english-chinese/bilingual)有简体释义。接口词典列表两次均返回 403，复核为 HTML | 不能由 HTML 判定是鉴权、网关还是其他限制。需要确认英汉产品权限、编码及授权返回字段。 |
| 英美真人发音 | 官方提供词条发音资源接口 | 未取得获授权的英美两份录音。录音来源、口音标签、播放与缓存条件待核实。 |
| Google 在线 TTS | 固定样例两次无凭据请求均为 403，复核得到 JSON `PERMISSION_DENIED` | 需要认证和结算。未取得云端音频。 |
| Windows 系统 TTS | 本机 WinRT 枚举 3 个音色，全部为 zh-CN。中文合成成功 | 可用性取决于已安装音色。当前 en-US 和 en-GB 均缺失，无法验证英语朗读回退。 |

## 默认翻译的产品决策

**后续更新**　[P0-3.1](archive/phase-0/default-translation.md)已确认采用第二种方案，首版优先个人自配密钥。下表保留 P0-3 核查时的取舍。

Google Cloud Translation Basic v2 支持 API Key 或 OAuth。使用前需开启 Cloud Translation API 和结算。免费额度也需要项目承担用量。显示结果时还需遵守机器翻译来源标示规则。参见 [Google 认证](https://docs.cloud.google.com/translate/docs/authentication)、[项目设置](https://docs.cloud.google.com/translate/docs/setup)、[归属要求](https://docs.cloud.google.com/translate/attribution)与[数据使用说明](https://docs.cloud.google.com/translate/data-usage)。

| 方案 | 用户体验 | 项目承担的工作 |
| --- | --- | --- |
| 项目运营有授权的服务端 | 可保留无需个人密钥的目标 | 确认适用条款与预算，服务端持有凭据，实施额度控制、费用告警、故障处理，向用户说明文本经过的服务与保留策略。 |
| 用户配置自己的服务凭据 | 降低原型接入成本，首次在线翻译需要配置 | 需明确确认调整首次使用目标。凭据通过系统凭据管理器保存，配置文件只存引用。 |

后续[接入决策](archive/phase-0/google-translation.md)将 Google Translate 网页接口列为唯一免密钥选项。其余在线翻译服务由个人配置密钥，不在客户端内置共享凭据。

**通过默认翻译路径的复测条件。** 用公开句子从实际选区触发，核对显示中文、来源标示和旧请求取消，再验证断网、额度耗尽、超时和重试。配置缺失时应跳过相应引擎，全部不可用时给出明确提示。

## 在线接口与授权

价格只作接入评估，实际费用受地区、档位、税费和合同影响。以下样例都是显式的无凭据请求。仅保留状态和响应类型，未保存原始响应。在线拒绝不影响离线测试。

| 服务 | 公开样例、字段与失败条件 | 费用与使用限制 |
| --- | --- | --- |
| [Google Translation v2](https://docs.cloud.google.com/translate/docs/reference/rest/v2/translate) | POST `https://translation.googleapis.com/language/translate/v2`，JSON 为 `{"q":"Hello","target":"zh-CN","format":"text"}`。省略源语言，成功时查 `data.translations[].translatedText` 和 `detectedSourceLanguage`。拒绝、限额、超时或空结果均不可当成成功。 | [NMT 定价](https://cloud.google.com/products/translate/pricing)按目标语言和输入字符量计算，每月首 50 万字符由 10 美元抵扣覆盖，后续基础档每百万字符 20 美元。`zh-CN` 仅为本次[测试目标](https://docs.cloud.google.com/translate/docs/languages)，产品中文变体仍待定。 |
| [Collins 词典与发音](https://api.collinsdictionary.com/api/v1/documentation/html) | GET `https://api.collinsdictionary.com/api/v1/dictionaries`。授权后先确认 `dictCode`，检索 `bilingual` 取得 `entryId`，读取词条及其 `pronunciations` 资源。检查中文义项、词性、口音、音频格式和失效情况。仅看网页无法确认 API 结构。 | [双语档](https://www.collinsdictionary.com/collins-api)每月前 5,000 次免费，5,001 至 30,000 次每月 75 英镑另加 VAT。按调用数计，不等于可查单词数。需按用途申请密钥。 |
| [Google TTS](https://docs.cloud.google.com/text-to-speech/docs/reference/rest/v1/text/synthesize) | POST `https://texttospeech.googleapis.com/v1/text:synthesize`，JSON 为 `{"input":{"text":"Hello"},"voice":{"languageCode":"en-US"},"audioConfig":{"audioEncoding":"MP3"}}`。成功后核对 `audioContent` 的 Base64 解码及音频可用性。缺音、解码或播放失败时按原文语言查系统音色。 | 需[开启结算](https://docs.cloud.google.com/text-to-speech/docs/get-started)及[认证](https://docs.cloud.google.com/text-to-speech/docs/authentication)。[Standard 价格](https://cloud.google.com/text-to-speech/pricing)每月前 400 万字符免费，随后每百万字符 4 美元。测试未指定具体音色型号，计价只作示例。生成音频的使用受[云服务条款](https://docs.cloud.google.com/text-to-speech/docs/basics)约束。 |

[Collins API 条款](https://blog.collinsdictionary.com/terms-conditions-collins-api/)要求按应用或服务取得相应密钥、保留版权与来源标示，并限制通过缓存省去后续请求。个人非商业使用与商业许可条件有别。接入前需确认公开分发、中文义项展示、裁剪、音频重放和生词本持久化权限。未确认时建议将 Collins 释义与音频排除在通用结果缓存、持久化和导出之外。真人录音与合成语音应在界面上明确区分。

## 独立离线音标库

使用 [IPA Dictionary 固定版本 972cd67](https://github.com/open-dict-data/ipa-dict/tree/972cd67dd5f96bc5660e28070cde26e3928abcd7)。[上游来源说明](https://github.com/open-dict-data/ipa-dict/blob/972cd67dd5f96bc5660e28070cde26e3928abcd7/README.md#credits)列出英式数据来自 ipacards（GPL 3.0），美式数据基于 cmudict-ipa（MIT）并使用 syllabify。第三方数据保留原许可。仓库和发布包只提供导入器和读取器，不附带文本或派生数据库。重新分发前须核对各来源授权、署名及源码提供要求。

| 原始文件 | 字节 | SHA-256 |
|---|---:|---|
| en_UK.txt | 1,684,124 | `221394caef0cf723b4f2df81a98ac33191293257b88aed5b1fb89466d3a0dc77` |
| en_US.txt | 3,180,267 | `2af6f154a5c363275f052d1f85acedef38ed185ca9745aa4314be77f6b70de67` |

[安装与检查](user/usage.md#离线英美音标)。本机导入后共 147,488 个不同拼写，英式 65,119 个，美式 125,927 个，其中 43,558 个同时有两种口音。这是音标库自身的统计，实际可显示的词还取决于 ECDICT 命中情况。两份数据使用的重音和音素记法可能不同，保留来源符号，不从通用音标推测口音。

## ECDICT 数据与分发

固定上游 [39cfb967](https://github.com/skywind3000/ECDICT/tree/39cfb9672c0906b63569e0453c2e6abfb9ab182a) 的 `ecdict.csv`，不执行上游代码。[许可证](https://github.com/skywind3000/ECDICT/blob/39cfb9672c0906b63569e0453c2e6abfb9ab182a/LICENSE)为 MIT，版权声明为 Copyright (c) 2025 Linwei。已在本地数据旁保存许可证。复制或分发时应保留适用的版权及许可声明。[上游来源说明](https://github.com/skywind3000/ECDICT#readme)提到多种既有词表、资料和贡献，仓库许可没有逐条说明第三方内容的授权链。当前仅在本机验证，公开分发前仍需核对来源权利、准备许可清单及版本校验信息。

[Rust 构建与查询探针](../crates/glosel-engine/examples/dictionary_probe.rs)在导入前核对 SHA-256 和字段顺序。导入事务保留词头、音标、中文释义、词性和词形，将转义换行还原。生成独立临时库后压缩、检查行数和 SQLite 完整性，再发布至本地验收目录。目标已存在时拒绝覆盖。未接入用户生词本或自动更新。

| 指标 | 结果 |
| --- | ---: |
| CSV 大小 / 记录 | 66,009,548 字节 / 770,611 条 |
| 精简 SQLite 大小 / 词条 | 45,789,184 字节 / 769,031 条 |
| 缺少基本汉字的过滤记录 | 1,580 条 |
| 非空 phonetic / pos | 217,585 / 0 |
| 非空 exchange / 多行释义 | 96,235 / 52,835 |
| 排除精确词头、歧义和无效原形后的补充映射 | 301 条 |

过滤条件为释义中至少含一个 U+4E00 至 U+9FFF 字符。这个指标无法证明释义质量或语言识别准确率。部分释义内含词性缩写，独立 `pos` 列全空，单列 `phonetic` 也没有同时提供两种口音，不能直接满足完整词典卡片需求。建议只展示有依据的字段。精简库独立于主程序，按路线图不计入 30 MB 主程序体积目标。

| 文件 | SHA-256 |
| --- | --- |
| CSV | `D1ECBDF9EE2B920AFB6F430CA6B6BB9F559588CF0DFF86E04BD255F9390843CC` |
| LICENSE | `F8552DD246F61A4E064569EAE6194A01C6B3D63B03BF27C6CA863593C549ED0F` |
| 本机 SQLite | `4AD2A79AF211272D71BAF0E1D267FD3BC3643C6AAC9FBDFA75A3FE73E9A6A05C` |

### 查询实测

使用发布版探针、rusqlite 0.44.0 与内置 SQLite 3.55.0，设备为 Intel Core Ultra 7 258V。11 个公开样例每轮各查一次。8 个精确命中，1 个词形回退，2 个预期未命中。按词头做 ASCII 大小写不敏感匹配，`running` 优先命中自身，`exchange` 含原形 `run`。`actioned` 还原为 `action`。大写 `BILINGUAL` 返回含「双语」的释义。`state-of-the-art`、`don't`、`take into account` 和 `user name` 均命中。`get User Name` 与 `GloselAlpha` 未命中，需要后续引擎。这里输入已经拆分好的词组，未测试自动分类或完整翻译链。

| 连接方式 | 样本 | 中位数 ms | P95 ms | 最大 ms |
| --- | ---: | ---: | ---: | ---: |
| 每次重新打开只读库 | 110 | 0.38090 | 0.63060 | 1.1910 |
| 预热后复用连接 | 1,100 | 0.05905 | 0.15310 | 0.7930 |

[逐次计时](archive/phase-0/dictionary-timings.csv)覆盖 SQL 执行、词形回查和字段读取。第一组包含建连，首次为 1.191 ms。第二组先跑一轮预热，允许复用预编译语句。中位数取中间值，P95 取最近秩。未清空操作系统文件缓存，重开库只模拟连接冷启动。未计应用启动、后台排队、UI、网络或译文缓存。全部样例符合预期且低于 30 ms，不能外推到全库词条或其他设备。

## Windows 语音实测

[Rust 语音探针](../crates/glosel-platform/examples/speech_probe.rs)通过 [WinRT AllVoices](https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.speechsynthesizer.allvoices?view=winrt-26100)枚举音色，分别按 en-US、en-GB、zh-CN 匹配首个音色。使用 `SynthesizeTextToStreamAsync` 在内存合成固定公开原文，核对 RIFF/WAVE 标记及长度。当前用户与沙箱均未发现英美音色。Microsoft Huihui 合成中文得到 81,326 字节。没有播放或保存音频，未验证声音质量、播放设备、发音按钮或英语回退。缺少匹配语言时应提示安装所需音色，避免将中文音色误标为英美发音。

## 复现与工程边界

在工作区根目录执行。常规测试使用手写的内存词库，验证精确优先、歧义拒绝、无释义回查、换行、重复键、字段和哈希异常。新增 CSV、SHA-256、anyhow 和内置 SQLite 的 Rust 依赖仅供开发验证。语音探针仅扩展 Windows 开发依赖的 WinRT 功能。Release 主程序哈希与 P0-4 一致。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p glosel
./scripts/check-p03.ps1
cargo run --locked --release -p glosel-platform --example speech_probe
```

前四项本机通过，45 项常规测试通过，11 项专项测试跳过。已在 Windows CI 加入[离线归档复算](../scripts/check-p03.ps1)，未在 GitHub 远程执行。复算无需真实词库或密钥，故意改错词形路径的副本会被拒绝。在线样例不进入 CI。

### 生成本地 ECDICT 精简库

以下步骤显式下载上游公开数据并在本机生成验证库。已有文件时跳过下载和重复构建。首次构建会校验 CSV，LICENSE 可与上表哈希核对。复测仅写入 `target/p03`，不会改动归档。

```powershell
$ErrorActionPreference = 'Stop'
$source = 'https://raw.githubusercontent.com/skywind3000/ECDICT/39cfb9672c0906b63569e0453c2e6abfb9ab182a'
New-Item -ItemType Directory -Force target/p03 | Out-Null
foreach ($name in 'LICENSE', 'ecdict.csv') {
    if (-not (Test-Path -LiteralPath "target/p03/$name")) {
        Invoke-WebRequest "$source/$name" -OutFile "target/p03/$name"
    }
}
Get-FileHash target/p03/LICENSE, target/p03/ecdict.csv
cargo build --locked --release -p glosel-engine --example dictionary_probe
if ($LASTEXITCODE) { throw '编译失败' }
if (-not (Test-Path -LiteralPath target/p03/ecdict-p03.sqlite)) {
    ./target/release/examples/dictionary_probe.exe build
    if ($LASTEXITCODE) { throw '精简词库失败' }
}
./target/release/examples/dictionary_probe.exe probe
if ($LASTEXITCODE) { throw '查询样例不匹配' }
./scripts/check-p03.ps1 -Path target/p03/timings.csv
```
