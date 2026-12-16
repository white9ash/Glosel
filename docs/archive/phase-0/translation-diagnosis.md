# P0-3.5 翻译请求差异与 HTTP 429 定位

2026-12-13 · Windows x86_64 · [上轮同机对照](zotero-comparison.md) · [网页模式与 BYOK](google-translation.md)

**定位到 HTTP 响应阶段。** 将 Glosel 的诊断请求改为与 Zotero 面板相同的美式英语和简体中文后，Zotero 仍能显示中文，Glosel 收到 HTTP 429。此次状态来自实际网络响应，发生在译文解析之前。仅改变源语言不足以解决问题。服务端的具体计数对象、计数窗口和拒绝原因仍未确认。

## 实测记录

两端使用[项目公开样例第一行](../../../fixtures/Glosel-P032.txt)，包括句号，不含换行。两次操作的起始记录相隔约 18 秒，上轮约 7 分 39 秒。下表时间为北京时间，取自桌面点击和进程启动前的本机时钟。

| 时间 | 操作 | 观察结果 |
| --- | --- | --- |
| 21:53:07.337 | Zotero 10.0.10，Translate for Zotero 2.4.8，Google，English (United States) → Chinese (S) | 在空白面板先选服务，再输入样例并手动点翻译。结果框先为空，下一次观察时已有中文，包含阅读和节奏的含义。 |
| 21:53:25.276 | Glosel Release，`--check-google-web-en`，`en-US → zh-CN` | 一次 GET，HTTP 429，HTML 响应，未提供 `Retry-After`。适配器调用耗时 455 ms，进程退出码 1。未续发请求。 |

Glosel 的脱敏字段如下。`unspecified` 表示错误页没有命中诊断器能识别的有限提示语，不能据此断定服务器没有其他说明。

```text
source="en-US" target_language="zh-CN" http=429 media="html"
retry_header=false retry_after_ms=None category="unspecified" elapsed_ms=455
```

Zotero 的手动按钮跳过插件翻译任务缓存。这里只观察界面，未捕获其 HTTP 状态或网络耗时，不能把两端的显示时间直接比较。已清空临时样例，恢复 CNKI，核实面板及保存设置，折叠侧栏并关闭本轮打开的阅读器标签。未选取或发送文献内容，未读取密钥、Cookie 或自定义服务地址。

## 差异核查

| 检查项 | 已确定的事实 | 判断边界 |
| --- | --- | --- |
| 源语言、目标与模板 | 本机插件的 Google 默认实现与 Glosel 诊断均使用 `translate.google.com/translate_a/single` 和 GET。将语言占位符代入后，校验值之前的固定查询参数及顺序相同。 | 已核对已安装插件的代码和界面设置。插件可自定义地址，未核实实际发出的全部请求字段。 |
| 本地处理 | Glosel 新进程直接运行单句检查，不走 UIA、剪贴板、词典或译文缓存。冷却命中会在发送前返回，无法产生本轮记录中的 HTTP 响应字段。 | 可排除将本地冷却误报为实际响应、取词错误和译文解析异常造成这次 429。 |
| 网络路径 | Zotero 使用 Zotero.HTTP，Glosel 使用 reqwest + rustls。系统手动代理未启用，未见系统 PAC 地址、显式 Zotero 代理模式设置或命令环境的 HTTPS_PROXY、ALL_PROXY。 | 这些是配置层观察，不能证明实际出口、上游缓存或服务端看到的客户端上下文相同。 |
| 服务端等待提示 | 本轮没有 `Retry-After`。常驻实例在缺少有效等待值时采用本地 60 秒冷却，命令行检查完成即退出，不跨进程保存状态。 | [RFC 6585 第 4 节](https://www.rfc-editor.org/rfc/rfc6585#section-4) 没有规定服务端按什么对象计数。[Retry-After](https://www.rfc-editor.org/rfc/rfc9110#section-10.2.3) 可为秒数或 HTTP 日期。不能从本地默认值推断服务器何时恢复。 |

不将故障归因于某个 IP、请求头、网络库或服务端策略。若需确认具体触发条件，需要可核实的服务端证据。当前保留网页模式为实验选项，常驻模式继续自动识别语言，不自动切换 BYOK，也不把 Zotero 的成功作为 Glosel 的上线依据。

## 复现与检查

[诊断入口](../../../crates/glosel/src/desktop.rs)只用固定英文样例。[适配器](../../../crates/glosel-engine/src/google.rs)复用原有 HTTPS 客户端和请求构造，禁用自动重试、重定向。诊断使用固定分类，不记录 URL、原文、译文、响应头原值或错误页。常规测试不会请求外部翻译服务。

```powershell
cargo test --locked --offline -p glosel-engine --lib google::
cargo build --locked --release -p glosel
```

仅在允许发送公开样例且无需继续等待时手动运行 `.\target\release\glosel.exe --check-google-web-en` 一次。收到 429 即停止，不循环调用。已有 `--check-google-web` 仍为自动识别的英日双样例检查。

本轮实测 Glosel Release SHA-256 为 `24FA36FBEA9A888BBCA466C7382FBE9017024D8A4E9EF78D995782831B65157B`，插件 XPI 哈希与 [P0-3.4](zotero-comparison.md) 相同。[回环测试](../../../crates/glosel-engine/src/google/tests.rs)覆盖固定参数、成功结果、429 有无等待提示、冷却拦截及脱敏。未进行新的 Alt + Q 真实译文闭环或 Cloud 授权测试。
