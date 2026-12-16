# P0-3.1 默认翻译方案选型

2026-12-13 · Windows 11 x86_64 · [原型记录](phase-0.md) · [上一轮数据源核查](../../source-acceptance.md)

**更新后的接入策略**　保留 Google Translate 网页接口作为唯一免密钥的在线翻译选项。Google Cloud Translation Basic v2 是已接入的 BYOK 选项，其余在线翻译服务也需用户各自提供密钥。详见[最新验证记录](google-translation.md)。以下保留 P0-3.1 时的 Cloud 方案比较和成本测算。

**选型完成，实际翻译未验收。** 上轮两次 Google 无凭据请求均为 HTTP 403。本轮未开通服务、未读取个人凭据、未发送选区。云服务间未实测授权成功率、质量或延迟。选型后已新增 [P0-3.2 主程序接入及复测步骤](google-translation.md)，请优先用 Rust 客户端验证，下文保留独立脚本的核查方法。

## 取舍

按个人开通与接入工作量、自动识别多种外语并译为中文、持续费用和本机负担比较。原有主程序未实现任何云翻译适配器。

| 候选 | 开通、能力和限制 | 结论 |
| --- | --- | --- |
| Google Basic v2 | 需项目、结算、启用 API 和一把受限密钥。[支持密钥认证](https://docs.cloud.google.com/translate/docs/authentication)，[一次请求](https://docs.cloud.google.com/translate/docs/reference/rest/v2/translate)可自动识别源语言并翻译到[中文](https://docs.cloud.google.com/translate/docs/languages)。 | 首选。已有本机接口可达记录，沿用原需求和上轮请求格式，无需网关或单独检测语言。未证明比其他服务快。 |
| Azure Translator Text v3 | 需 Azure 订阅和 Translator 资源。按[资源类型](https://learn.microsoft.com/en-us/azure/ai-services/translator/text-translation/reference/authentication)配置密钥及所需区域。[省略 from、指定 to=zh-Hans](https://learn.microsoft.com/en-us/azure/ai-services/translator/text-translation/reference/v3/translate)。[F0 每月 200 万字符](https://azure.microsoft.com/en-us/pricing/details/translator/)，与自定义翻译训练合计。 | 如果用量超过 Google 抵扣且能开通 F0，费用更有利。先验证账户可用性和新协议，再由用户配置启用。 |
| DeepL API | 需[独立 API 密钥](https://developers.deepl.com/docs/getting-started/auth)，[支持自动检测](https://developers.deepl.com/api-reference/translate/request-translation)。[Developer 计划](https://support.deepl.com/hc/en-us/articles/360021200939-DeepL-API-plans)累计 100 万字符，用完不重置。 | 可用于质量对照，不按旧套餐估算长期免费用量。 |
| 本地 Argos 英译中 | 公开样例实测见下。只能覆盖一个方向，运行时和模型需要单独部署。 | 断网场景备选，暂不捆绑。 |

[LibreTranslate](https://docs.libretranslate.com/) 托管服务仍需密钥，自建增加运行维护成本。[MyMemory](https://mymemory.translated.net/doc/spec.php) 查询需提供语言对，单次限 500 字节，GET 会把文本放入 URL，另有[匿名额度](https://mymemory.translated.net/doc/usagelimits.php)。均不作为默认源。已有的 OpenAI 兼容服务规划保留，首轮不增加模型和提示词配置。

## 个人费用与控制

按 [Google 基础 NMT 公开定价](https://cloud.google.com/products/translate/pricing)，单一目标语种、当月 10 美元抵扣全部可用时，前 50 万输入字符由抵扣覆盖，之后按基础档每百万字符 20 美元估算。以下按 30 天、无其他用量、税前美元计算，含实际发出的空格等字符。实际费用以账户价格及剩余抵扣为准。

| 每日请求 × 平均输入字符 | 每月输入字符 | Google 估算 | 能否落在 Azure F0 额度内 |
| --- | ---: | ---: | --- |
| 100 × 100 | 300,000 | $0 | 能 |
| 300 × 100 | 900,000 | $8 | 能 |
| 500 × 150 | 2,250,000 | $35 | 超出，另评估付费计划 |

Google [每日字符默认不限量](https://docs.cloud.google.com/translate/quotas)。个人试用建议先检查项目是否可调低每日字符配额，例如每天 15,000 字符，31 天合计 465,000 字符。还需考虑其他项目用量和配额生效时间。[预算提醒不会自动停止收费](https://docs.cloud.google.com/billing/docs/how-to/budgets)。即使在本地取消，已经送达的请求仍可能计费。

## P0-3.2 授权验证步骤

1. 由账户所有者按[项目设置](https://docs.cloud.google.com/translate/docs/setup)确认结算、启用 Cloud Translation API，创建个人测试密钥，[限制到这一项 API](https://cloud.google.com/api-keys/docs/add-restrictions-api-keys)，确认配额和预算。不要把密钥发到聊天、写入文件或作为命令参数。
2. 在 Windows 上用 PowerShell 7.2 或更新版本打开交互终端，进入项目根目录。只有明确愿意发送公开样例并承担可能费用时才运行第二行。通过隐藏提示临时输入密钥，留空取消。无需启动 Glosel。

```powershell
./scripts/test-google-translation.ps1
./scripts/test-google-translation.ps1 -Live
```

3. [脚本](../../../scripts/test-google-translation.ps1)逐条 POST 到 `https://translation.googleapis.com/language/translate/v2`，使用 [X-Goog-Api-Key 请求头](https://docs.cloud.google.com/docs/authentication/api-keys-use)，禁用重定向，每条最多等待 10 秒，失败即停。`q` 固定为 `Read at your own pace.` 和 `これはペンです。`，指定 `target=zh-CN`、`format=text`，省略 `source`。中文变体仅作测试。密钥会短暂存在于进程内存，脚本不持久化。只输出预期源语言、目标、状态、分类和耗时。
4. 两条均需 HTTP 200，`data.translations` 各一项，`detectedSourceLanguage` 分别为 `en`、`ja`，`translatedText` 含汉字。`pass` 仅表示基本协议检查通过。`denied` 时核对 API、结算及密钥限制，`quota` 时检查配额，超时或网络错误后手动复测。默认离线模式只测响应判定，未实测传输或收费。
5. 随后在 glosel-engine 接入 reqwest + rustls，持久密钥经 Windows 凭据管理器访问。用同样的公开句子从记事本按 Alt+Q，人工确认中文句意和[来源标识](https://docs.cloud.google.com/translate/attribution)。弹窗按官方要求展示 Google 机器翻译标识，应用说明与帮助中注明来源并链接服务。发布前复核[使用条款](https://cloud.google.com/terms)和[数据使用说明](https://docs.cloud.google.com/translate/data-usage)，Basic 使用全球服务。仅主动触发后发送必要文本。
6. 复测改选、Esc、迟到、超时、断网、无配置和配额错误。配额错误用模拟响应，避免耗尽真实配额。无配置提示设置，取消后停止回退，失败仅按用户已配置的顺序重试其他服务。不得静默把同一选区转交候选供应商。确认日志和导出不含密钥、原文或译文后再评估 MVP 入口。

**本轮脚本核查**　11 项模拟响应通过。另在内存中替换 HTTP 处理器和输入提示，核对两条请求的方法、固定地址、认证头、正文和源语言省略，确认模拟首条 403 后请求数为 1。该检查未经过真实网络，不能验证服务端是否接受凭据。常规 CI 只执行离线响应检查和采样复算，尚未在 GitHub 运行。

## 本机离线对照

Windows 11 构建 26300，Intel Core Ultra 7 258V，Python 3.14.6 x64。[Argos 索引](https://github.com/argosopentech/argospm-index)的 [en→zh 1.9 包](https://argos-net.com/v1/translate-en_zh-1_9.argosmodel)为 70,743,021 字节，超过主程序 30 MB 目标。包内 README 标注 OPUS-MT 来源和 CC BY 4.0，分发前需另行核对模型和运行时许可。未加入安装包或 Cargo 依赖。

[独立探针](../../../scripts/probe-p031-local.py)以 SentencePiece 分词、CTranslate2 CPU int8 双线程、beam 4 执行固定短句，按目标词片复原空格，未运行完整 Argos 分句管线。单进程导入推理库和加载模型用时 427.37 ms，第一句另用 42.20 ms。初始化前后进程总工作集约 26.73 / 138.42 MB，全程峰值 176.21 MB。该口径包含 Python 及共享页，不能直接与 Glosel 空闲专用工作集比较。

第 0 轮 8 句预热，后 10 轮计入热测，包含分词、推理和还原，不含模型加载、UIA 或渲染。[88 行原始记录](default-translation-local.csv)均含汉字。80 次热测中位数 **65.2274 ms**，P95 **109.6452 ms**（排序第 76 项），最大值 117.5358 ms。只代表这组短句。

首轮人工复核中，否定、车次时间与价格、河岸语境基本保留。`in 30 seconds` 译为“在 30 秒内”，改变重试时点。`in memory` 译为“作为内存”，技术语义有误。修正目标词片的空格标记后仍可复现。样本不足以估计整体准确率。

### 复现

归档复算和模拟响应检查不联网，已加入 Windows CI。实测模型仅需在本地复现时准备。下方第二组命令会下载第三方二进制包及模型，仅写入已忽略的 `target/p031`。探针校验本轮固定 SHA-256 后只提取四个数据文件，`--review` 仅打印固定样例的译文。

```powershell
./scripts/check-p031.ps1
./scripts/test-google-translation.ps1
```

```powershell
New-Item -ItemType Directory -Force target/p031
Invoke-WebRequest https://argos-net.com/v1/translate-en_zh-1_9.argosmodel -OutFile target/p031/en_zh.argosmodel
python -I -X utf8 scripts/probe-p031-local.py --prepare
python -m pip --isolated install --index-url https://pypi.org/simple --disable-pip-version-check --only-binary=:all: --no-cache-dir --target target/p031/runtime ctranslate2==4.9.3 sentencepiece==0.2.3 psutil==7.2.2 numpy==2.5.5 pyyaml==6.0.4
python -I -X utf8 scripts/probe-p031-local.py --review
./scripts/check-p031.ps1 -Path target/p031/timings.csv
```
