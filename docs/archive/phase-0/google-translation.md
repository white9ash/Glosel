# P0-3.2 / P0-3.3 Google 翻译接入和网页兼容性验证

2026-12-13 · Windows 11 x86_64 · [默认源选型](default-translation.md) · [原型记录](phase-0.md)

**[网页真实翻译闭环通过](translation-acceptance.md)，Cloud 授权待验。** [Google Translate 网页接口](https://translate.google.com/) 是唯一免密钥的在线翻译选项。[Google Cloud Basic v2](https://cloud.google.com/translate) 和其余在线翻译服务采用 BYOK，由用户为每项服务提供自己的密钥。当前只实现这两条 Google 路径，其他服务仍在规划中。

## 模式和数据流

| 启动方式 | 凭据与网络行为 |
| --- | --- |
| 无参数且没有配置、示例、测量、取词专项 | 保持本地回显，不读取 Google 凭据，不调用翻译 API |
| 无参数且有有效配置 | 按 `translation.provider` 选择服务。仅 Cloud 读取一次凭据，启动时不预发请求。Alt + Q 的复制结果另需[按应用授权](../../safe-copy.md#复制结果联网) |
| `--dictionary`、`--check-dictionary` | 仅查本机 ECDICT，后者用固定样例核验后退出。均不联网、不读凭据 |
| `--check-google-web` | 免密钥网页接口，按顺序发送固定英、日样例，失败即停 |
| `--check-google-web-window` | 仅允许两条公开样例逐行通过 Alt + Q 提交网页翻译。Esc 或 180 秒退出。详见[桌面复测](translation-acceptance.md#复测) |
| `--check-google-web-en` | 仅发送一条美式英语样例，记录 HTTP 状态、响应分类、等待提示和耗时，见[限流定位](translation-diagnosis.md) |
| `--google-web` | Alt + Q 先查本地英文单词和内存缓存，未命中才向网页接口发送选区，不读取 Windows 凭据 |
| `--check-google` | 从 Windows 读取一次个人密钥。先后向 Google 提交两条固定公开样例，失败即停，不注册快捷键、不接触选区 |
| `--google` | 启动时读取同一凭据。按 Alt + Q 后先查本地单词和该实例缓存，未命中才提交通过校验的非空 UIA 选区。托盘左击仍只展示本地示例 |

在线参数互斥，不能附加密钥、模拟复制或其他参数。Cloud 凭据缺失或格式错误时向控制台提示并退出。每次只启用显式选择的服务，失败不回显原文，不自动改送其他接口。固定在线检查只发送内置样例，桌面专项 `--check-google-web-window` 的取词限制见上表。配置优先级和本机回环验证见 [P1-5.1](../phase-1/phase-1-tasks.md#p1-51-翻译服务装配与配置统一)。

## 网页接口验证

**后续对照**　[P0-3.4 同机验证](zotero-comparison.md)补充了本机安装版本、运行时服务和手动翻译结果。Zotero 选 Google 后可显示中文，Glosel 仍返回 429。以下保留前两轮记录。

2026-12-13 仅用已获授权的[公开样例](../../../fixtures/Glosel-P032.txt)验证。两轮均在第一条英文样例后停止，未发送第二条日文样例，未读取个人密钥、选区或剪贴板。

| 版本 | 请求 | 结果 |
| --- | --- | --- |
| P0-3.2 独立 PowerShell 探针 | POST 到 `translate.googleapis.com`，表单正文 | HTTP 429 |
| P0-3.3 Glosel Release，`--check-google-web` | GET 到 `translate.google.com`，对齐 Zotero PDF Translate 默认 Google 服务 | HTTP 429 |

参考插件的[服务说明](https://github.com/windingwind/zotero-pdf-translate/blob/main/README.md)与[默认 Google 实现](https://github.com/windingwind/zotero-pdf-translate/blob/main/src/modules/services/google.ts)。[网页适配器](../../../crates/glosel-engine/src/google/web.rs)沿用默认域名、参数、UTF-8 查询编码、文本校验值和嵌套数组解析。源语言保持自动识别，目标为简体中文。按序拼接译文，跳过仅含读音的行。网络客户端仍为 Rust reqwest，不使用 Zotero 账户、浏览器 Cookie 或其他会话信息。未核实用户安装的插件版本、所选服务及网络条件，不能据此判断两者实际限流差异的原因。

**隐私与限制**　GET 的 `q` 在请求 URL 内，服务端和能看到完整 URL 的网络组件可能记录原文。Glosel 不主动记录 URL、选区或译文。单次限制 5,000 个 Unicode 标量值，HTTP 414 提示缩短选区。不自动拆分、跟随重定向、轮换域名、重试或改用 BYOK。网页接口不具备 Cloud v2 的稳定性承诺。发布前需复核 [Google 服务条款](https://policies.google.com/terms)和[站点自动访问规则](https://translate.google.com/robots.txt)。仅用于主动触发的个人实验，不做后台抓取或批量请求。

### 常驻模式的请求顺序（P0-3.6 更新）

1. 两种在线模式与纯词典模式只读打开[本地 ECDICT](../../../crates/glosel-engine/src/dictionary.rs)。先找 EXE 同目录的 `ecdict-p03.sqlite`，项目标准构建目录还会查找 `target/p03/ecdict-p03.sqlite`。可按[词库核查记录](../../source-acceptance.md)准备本地库。不会自动下载或分发。英文单词先精确匹配，再尝试无歧义原形。已安装库打开或查询异常时终止本次查询。纯词典模式在此结束。词组、完整词典卡片和 Collins 留待后续实现。
2. 未安装词库或正常未命中时，在线模式查询本实例的内存缓存。每个实例最多保存 32 条完整成功结果，按最近使用顺序淘汰，单条结果超过 32 KiB 不缓存。退出清空。
3. 缓存未命中再检查暂停状态。HTTP 429 按有效的正数 [Retry-After](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Retry-After) 秒数或未来 HTTP 日期等待，其余情况采用 60 秒。详见[拒绝、配额及连续故障处理](translation-availability.md)。到期后仅响应用户的新操作。

如需后续复测，先运行 `.\target\release\glosel.exe --check-google-web`。确认两条样例均通过后再运行 `.\target\release\glosel.exe --google-web`，按下文第 4 至 6 步验证桌面交互。遇到 429 则停止测试。

## Cloud BYOK 与共用处理

- [平台层](../../../crates/glosel-platform/src/credentials.rs)仅使用 `CredReadW` 读取固定名称的普通凭据，按控制面板的 UTF-16LE 密码解码，释放系统分配。密钥在进程内用于认证，未写入 TOML、命令行、样例或日志。
- [Google 适配器](../../../crates/glosel-engine/src/google.rs)使用 reqwest 0.12、rustls 和 WebPKI 根证书，serde_json 负责 JSON。仅允许固定 HTTPS 端点，通过[敏感请求头](https://docs.cloud.google.com/docs/authentication/api-keys-use)认证。禁用重定向和自动重试。暂未验证企业代理、专有根证书或其他平台。
- [Basic v2 请求](https://docs.cloud.google.com/translate/docs/reference/rest/v2/translate)仅包含 `q`、`target=zh-CN` 和 `format=text`，省略源语言。简体中文为本轮验证目标。按[请求限制](https://docs.cloud.google.com/translate/quotas)将序列化正文保守限制为 100,000 字节，不截断或拆分。响应最多读取 1 MiB。仅处理单条非空译文及检测语种，错误正文不转发给界面或日志。
- [应用入口](../../../crates/glosel/src/desktop.rs)在单线程 Tokio 运行时启用网络和计时。取词时限 2 秒，翻译时限 10 秒。改选后重新按快捷键、关闭或退出会取消旧任务。界面再校验请求 ID。已送达服务端的请求仍可能计费。
- [弹窗](../../../crates/glosel/src/popup.rs)区分取词、翻译等待、成功、失败与本地示例。译文使用[官方标识](https://docs.cloud.google.com/translate/attribution)，从[官方资源包](https://docs.cloud.google.com/static/translate/images/google-translate-attribution.zip)原样嵌入 `png/color-regular@2x.png`。仅复制译文正文或其中的选区，在线错误和等待状态无复制按钮。

## 已完成的离线检查

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p glosel
```

常规测试 64 项通过，12 项专项默认跳过。其中真实词库专项已另行运行通过，核对 `BILINGUAL`、`actioned`、完整句子和未收录词。复测命令为 `cargo test --locked -p glosel-engine --lib verify_local_p03_dictionary -- --ignored`。Release EXE 为 19,285,504 字节，不含词库。Windows CI 的工作区测试会覆盖常规用例，本轮未执行远程 CI。

依赖变化包括跨平台的 percent-encoding（查询组件编码）和 httpdate（HTTP 日期解析）。原探针所用 rusqlite 和内置 SQLite 进入运行时，用于只读查词，无需系统单独安装 SQLite。本轮只验证 Windows x86_64。

| 验证层次 | 结果与边界 |
| --- | --- |
| [HTTP 和调度](../../../crates/glosel-engine/src/google/tests.rs) | 使用 127.0.0.1 随机端口，检查 Cloud 认证头与 JSON、网页 GET 查询参数、无密钥和 Cookie、分段还原、UTF-8、换行、拒绝重定向、取消、超时和模拟回退。另测缓存复用、淘汰、限流与恢复。 |
| [会话回归](../../../crates/glosel-engine/tests/scheduling.rs) | 复测乱序、迟到、关闭和失败后的回退。只在测试时配置第二个引擎。 |
| 凭据、入口和弹窗状态 | 用合成字节验证密码解码。注入不可调用的凭据读取器，验证网页及离线模式不会读取密钥。验证 Cloud 缺少密钥时不切换网页接口、参数互斥、模拟译文、来源状态、错误不可复制、旧事件丢弃和复用清空。未测试真实凭据读取、屏幕绘制或系统复制。 |

后续 [P1-6.4 联测](../phase-1/phase-1-tasks.md#p1-64-翻译结果来源标识复制与连续查询联测)在无参数常驻版验证了 Google 网页翻译的英、日选区与来源标识，并用本机回环译文核对系统剪贴板。Cloud 仅使用模拟响应。

## Cloud 个人密钥配置及桌面验收

1. 按 [Google 项目设置](https://docs.cloud.google.com/translate/docs/setup)确认结算和 Cloud Translation API 已启用，检查[费用与配额](default-translation.md#个人费用与控制)，将个人密钥限制到此 API。调用可能收费。不要在聊天中发送密钥。
2. 打开 Windows 控制面板 → 凭据管理器 → Windows 凭据 → 添加普通凭据。地址填 `Glosel/GoogleTranslation/v2`，用户名填 `Glosel`，密码填个人 API Key。更换密钥后重新启动程序。停止使用时可在同一位置删除该条凭据。
3. 在项目根目录执行下列第一行。两次均应输出“Google 样例通过”，源语言分别是 en 和 ja，并记录毫秒耗时。该检查验证语言代码及译文含汉字，不能判断语义。若失败先核对配置、网络、结算或配额，避免连续重试。通过后再执行第二行。

```powershell
.\target\release\glosel.exe --check-google
.\target\release\glosel.exe --google
```

4. 在记事本打开[公开样例](../../../fixtures/Glosel-P032.txt)。每次只选一行按 Alt + Q。第一行应表达“按自己的节奏阅读”，第二行应表达“这是一支笔”。确认标识完整、窗口出现不夺焦点。仅在已保存重要剪贴板内容后才测试按钮复制，粘贴内容应只有译文。按 Esc 收起。
5. 单击取消选区再触发，应提示未选中文字。快速依次查询两行，最终只显示第二行。等待时按 Esc，晚到结果不得重开。左击托盘打开本地示例，不应残留 Google 标识。右击托盘退出。
6. 在可控网络环境补测断网、超时和恢复后重试，保留脱敏状态及耗时。配额错误用模拟结果验证，避免人为消耗额度。记录实测设备、版本、成功和失败项，再更新 [Phase 0](phase-0.md) 结论。
