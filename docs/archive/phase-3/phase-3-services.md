# P3-3　词典、翻译与发音验收

2026-12-15 · Windows 11 x86_64 · [任务清单](../../developer/phase-3-tasks.md#p3-3词典翻译与发音) · [来源与交付清单](../../source-acceptance.md#p3-31-来源与交付清单)

## P3-3.2 本机词库与分流

**C09 在本机与回环范围通过。** 基于 `e4a1d25` 加本轮修复，release 程序 SHA-256 为 `83E9746CC63997A09ACB63AA2E2BFCBF360789E734F6BF9679F964B1338E2758`。未启用公共词库源和真实 Collins。无授权时使用受信任的本机包，英文词典模拟只允许指定回环端口。

### 安装后被改写的数据库

此前托管词库只在安装时校验。复现时先命中 running，再删除临时库内的词条并新增空表，SQLite 仍能打开。旧代码把这次未命中提交给翻译服务，回环用例的「未提交」断言失败。实验全程仅绑定本机端口。

[托管库](../../../crates/glosel/src/desktop/dictionary_update.rs)现在在首次打开、清单或文件信息改变时重算库文件摘要，`--check-dictionary` 同样校验。[查询端](../../../crates/glosel/src/desktop/query.rs)在未命中转交前再核对文件信息。观察到托管库异常或消失后，当前取词线程拒绝把它降为普通缺库，随后安装有效版本可恢复。

热查询复用连接，用文件长度、修改时间及清单识别变化。未覆盖同时伪造时间和长度、替换清单与数据等情形。摘要不能证明发布者身份。手动库没有版本清单。首次打开的校验成本需在 P3-4.2 单独记录。

### 复现与结果

1. 将程序放在 EXE 旁无手动库、父目录不名为 `target` 的目录，给进程指定空的 `APPDATA`。第一次试验在 `target` 的直接子目录命中了开发库，未计入缺库验证。改用深一层目录后，`--check-dictionary` 确认缺库。
2. 按[本地更新步骤](../../user/usage.md#手动检查和更新本地词库)准备 V1。版本检查为 0 → 1，安装本机 45,789,184 字节精简库后精确词、原形和整句检查通过。分别注入全零摘要和摘要正确但仅三字节的无效 V2。均失败，`active.json` 摘要未变，V1 两次复查均通过。
3. 换用 20,480 字节合成样例库安装 V2。修改临时数据库的 SQLite 版本字段，文件大小不变。自检报摘要错误。安装有效 V3 后自检通过，未遗留临时文件。
4. [更新回归](../../../crates/glosel/src/desktop/dictionary_update/tests.rs)在 V2 只收到一半时仍查到 V1，切换后新查询命中 V2，旧连接仍能读 V1。另测取消、锁冲突、坏表、坏样例、等长改写和恢复。[双入口回归](../../../crates/glosel/src/desktop/work/queries.rs)验证改写后热查询与冷重开均不提交，图标和热键均返回词库不可用。
5. [Collins 回环](../../../crates/glosel/src/desktop/work/queries/collins.rs)四项通过。命中不缓存或转交，允许的未命中、错误和超时仅转交一次，取消断开且不回退。离线、受限选区和未配置状态不调用。公开词库地址与非回环路径的拒绝由更新测试覆盖。尚无真实英汉产品、音频或分发授权。

格式、Clippy 和 Windows CI 共用脚本通过，309 项常规测试通过，27 项专项默认跳过。两个新增损坏场景已纳入代表用例检查。

## P3-3.3 网页限流与翻译回环

**C10 部分通过，C15 仅覆盖回环子集。** 2026-12-15 17:57:41（UTC+8）在隔离配置下运行一次 `--check-google-web`。使用[此前桌面基线](phase-3-ui.md)的 release 程序（SHA-256 前缀 `E7C890F4B3CE`）。仅发送[公开英文样例](../../../fixtures/Glosel-P032.txt)，首条返回 HTTP 429，显示还需等待 60 秒，退出码 1。进程总用时约 662 ms。提示值不能证明服务端给出了等待时间。按约定停止，未发日文，未做第二时段复测。

基于 `f21bd0d` 加本轮改动，以下检查未访问线上翻译服务。

- [固定样例检查](../../../crates/glosel/src/desktop.rs)在请求失败时增加样例语言、耗时和错误类别，不输出 URL、原文、译文或响应体。[回环](../../../crates/glosel/src/desktop/loopback.rs)注入无等待头的 429，确认显示网页暂停 60 秒，错误未包含模拟正文，未读凭据，两个端口均无后续请求。正常网页和 Cloud 检查各只发内置英日样例。设置里的连接测试仅向所选服务发一次，并提示个人密钥服务可能计费。
- 复跑[转交和取消回归](../phase-2/phase-2-ai-acceptance.md)。授权的临时故障可转交，限流不转交。流中切换清空旧片段，取消释放连接，迟到片段无效。后续日志、诊断和配置标记扫描见 [P3-5.1](phase-3-stability.md)。
- [弹窗](../../../crates/glosel/src/popup.rs)把“机器翻译”和白底 Google 标识放在标题栏，复制仍只取正文。本地注入 Google 长文，连同原有三类内容，在 125% 单屏四角以浅色 16、深色 20 复跑窗口专项，32/32 通过，80 次定位未发现越界或尺寸偏差，焦点保持。该项检查几何和焦点，未逐像素核验标识。测试程序 SHA-256 前缀 `F09AD2B18961`。

未使用真实选区、密钥、Cloud 或兼容服务。网页成功路径、分时稳定性与其他端点的连接、常驻查询、流式显示、改选和切窗取消仍需分开验收。不得以回环结果推断公开服务可用。

## P3-3.4 发音与设备实听

**C11 本机公开样例实听通过。** 用户确认两次 `apple` 口音可辨，短语和整句正确，长句中途停止。用户另行确认 Windows 回退的 `apple` 和 `It works.` 均能听到，内容正确。测试后只读核对到 Windows 默认输出为耳机，未记录设备标识，未改音量或录制系统音频。听感只对应本轮设备和样例。

**桌面播放**　基于 `4e79c3d`，release 语音子进程 SHA-256 为 `57E86FCF176651F82A1040FC91AE62D2D9BDD69783347E939669CF2A0E1707B4`，专项程序摘要前缀为 `43A1324BA223`。[弹窗专项](../../../crates/glosel/src/desktop/popup_check.rs)注入公开词条和译文，通过按钮共用的请求校验及播放队列逐步触发。沿用[此前桌面点击验证](../phase-2/phase-2-voice-sources.md)，本轮没有模拟鼠标点击。只为两个单词口音访问 Free Dictionary 和 Wikimedia。

| 样例 | 已核对的来源和行为 | 提交至收到完成回执 |
| --- | --- | ---: |
| [英式 apple](https://commons.wikimedia.org/wiki/File:En-uk-apple.ogg) | 9014262，Association Shtooka、Judith Franck，CC BY 3.0 US | 4,379 ms |
| [美式 apple](https://commons.wikimedia.org/wiki/File:En-us-apple.ogg) | 718877，Dvortygirl，CC BY-SA 3.0 | 2,313 ms |
| take into account | Piper，核对原短语，权限仅限本机 | 2,860 ms |
| It works. | Piper，正文仅显示中文，核对送入队列的英文原句，权限仅限本机 | 2,398 ms |

耗时含下载或合成、播放和状态轮询，不能据此推算开始出声的延迟。自动验证文件编号、作者关键字、许可及播放成功。回退或错误均不能代替主音源通过。

**回退与停止**　向 [Release 子进程](../../../crates/glosel/src/speech_worker.rs)提供无效 MP3，另在测试进程内取消模型目录设置，两项都收到 Windows 回退成功回执。未删除模型。Piper 长句请求在第 5 秒触发取消，5,231 ms 时返回，未回退系统音色。三项有声专项结束 500 ms 后，未发现 Glosel 或 Piper 进程。该计时包含进程回收，未量化设备停声延迟。

**静音合成与回归**　WinRT 的 Huihui、Yaoyao、Kangkang 三个中文音色通过缓存隔离检查。桌面 SAPI 有 Zira 美式音色，英语原文合成、取消和缓存复用通过。本机缺少 en-GB 系统音色，英式录音可用，缺失时不得用美式替代。Piper 的 `en_US-ljspeech-medium` 模型生成 186,412 字节音频，用时 1,493 ms，另一次取消用时 451 ms。[队列测试](../../../crates/glosel/src/popup/speech.rs)模拟在朗读中改选或销毁弹窗，确认旧请求取消、迟到事件无效。未在其他应用中边播放边改选或强退常驻进程。

**复现**　按[音源准备和专项命令](../phase-2/phase-2-voice-sources.md#专项命令)构建 Release 并配置本机 Piper。经授权后，可用下列命令替代最后的四次手动点击。该命令会联网并播放声音，`--offline` 仅约束 Cargo。CI 默认跳过。

```powershell
cargo test --locked --offline -p glosel --bin glosel desktop::popup_check::c11_public_playback_from_popup -- --ignored --exact --nocapture
```
