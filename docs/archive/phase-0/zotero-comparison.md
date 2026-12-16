# P0-3.4 同机 Zotero 与 Glosel 翻译对照

2026-12-13 · Windows x86_64 · [网页接口实现及前次验证](google-translation.md) · [Phase 0 记录](phase-0.md)

**复现了差异，未确定 429 的原因。** Zotero 原先使用 CNKI 翻译句子。临时改为插件的 Google 服务后，手动翻译同一句也得到中文。Glosel 的 Google 网页客户端收到 HTTP 429。仅凭日常服务不同，无法解释这次 Google 对照的差异。

## 同一台电脑上的实测

仅使用[公开样例第一行](../../../fixtures/Glosel-P032.txt) `Read at your own pace.`，保留句号，无换行。比较从相同文本到结果的过程。Glosel 使用固定样例命令，Zotero 使用独立翻译面板，排除了两边 PDF 选区边界和取词方式的影响。没有验证 Glosel 的 Alt + Q 桌面闭环。

| 客户端与触发方式 | 源语言 → 目标语言 | 结果与证据 |
| --- | --- | --- |
| Glosel Release，`--check-google-web` | 自动识别 → zh-CN | 21:37:18 启动。英文样例收到 HTTP 429，退出码 1，整个进程约 762 ms。未发送第二句，未重试或切换服务。 |
| Zotero 独立面板，保留 CNKI，点击翻译 | English (United States) → Chinese (S) | 结果框由空变为中文，含阅读与节奏含义。 |
| Zotero 切到 Google，保留原句 | 同上 | 切换后结果框先清空，随后显示中文。此步骤不单独计作无缓存验证。 |
| Zotero 保持 Google，手动点击翻译 | 同上 | 21:44:57 触发。结果再次清空后出现语义相符的中文，面板未显示错误。插件按钮路径传递 `noCache: true`，跳过插件的任务结果缓存。 |

时间均为北京时间。Zotero 通过 Computer Use 桌面观察，没有采集网络报文。按钮操作到下一次观察包含人工和工具等待，不能据此计算网络延迟或比较速度。两次 Google 测试相隔约 7 分 39 秒，服务端限流窗口可能不同。没有把界面成功记录为抓包确认的 HTTP 状态。

## 已核实的条件

- Zotero 10.0.10，已启用 Translate for Zotero 2.4.8。读取本机已安装的插件程序与非敏感偏好，面板确认初始服务为 CNKI。单词词典为 Bing，插件默认开启词典，本句有多个单词，不走单词词典。选用的是菜单中的 Google，未选择 Google(API)。
- 插件的 `setDefaultService` 负责区分词典和句子翻译。`customElements.js` 中手动按钮跳过任务缓存，`runTranslationTask` 在调用服务前清空结果。此结论只覆盖插件自身的任务缓存，无法排除其他层缓存。
- 本机插件的默认 Google 实现与 [Glosel 网页适配器](../../../crates/glosel-engine/src/google/web.rs)均使用 GET，默认主机为 `translate.google.com`，路径为 `/translate_a/single`。固定参数结构相符。插件按面板传入源语言，Glosel 固定 `sl=auto`。两者分别使用 Zotero.HTTP 和 reqwest + rustls。
- 未读取用户密钥或自定义服务地址，未采集 Cookie、代理地址或完整请求 URL。插件支持自定义地址，因此只能确认选择了同名服务和代码中的默认主机。实际请求主机、出口、服务端计数口径和限流原因均未确认。
- 本轮使用同一 P0-3.3 Release，SHA-256 为 `6399AF42313CC9582DE7FA308B3B55DBCF0189B5047CCB38682B1ABF588CAB8B`。本机插件 XPI 的 SHA-256 为 `8145E9972C507F6BAEE93B93D2C2E8E7FE24388C58F2CEBE0A37E29DB5DE26E6`。

## 复测与恢复

1. 记录插件版本、当前服务与语言设置。用空白独立翻译面板输入同一公开样例，禁止使用文献选区。切换服务前确认框内仅有样例，切换本身可能触发翻译。
2. 选 Google 后手动点击翻译，分别记录服务名、语义是否相符和错误类别。Glosel 以 `.\target\release\glosel.exe --check-google-web` 做对照。出现限流时停止该客户端测试，不自动重试。
3. 清空样例后恢复原服务，避免恢复设置时再次翻译。**本轮已完成恢复**。独立面板与阅读器均确认 CNKI，已收起侧栏，关闭本轮打开的面板和阅读器标签，返回原文库。未选取或发送文献正文，未新增条目、笔记或附件。

后续 [P0-3.5](translation-diagnosis.md) 已统一源语言和目标语言，缩短对照时间，补充了实际状态码与等待提示检查。当前结论不足以改变默认源、取消冷却或判定 Glosel 在线翻译通过。
