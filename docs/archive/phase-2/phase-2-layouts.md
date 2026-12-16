# P2-1.6、P2-1.7 结果布局与词典联测

2026-12-15 · [六行公开样例](../../../fixtures/Glosel-B06.txt) · [任务矩阵](phase-2-tasks.md#验收矩阵) · [阶段移交](phase-2-acceptance.md)

**两项实施任务按已确认的本机范围完成。** B01–B05 沿用离线、本机与回环判定。B06 的窗口交互和内存复制核对已完成，完整桌面判定仍为部分通过。系统剪贴板未读写，物理鼠标拖动时焦点保持待验。

## 环境与范围

Windows 11 x86_64 Build 26300，单屏 125%，记事本 11.2609.11.0（文档 100%），Rust 1.100.1 MSVC。开发助手经授权使用 Computer Use。桌面测试使用[移交构建](phase-2-acceptance.md#构建和证据) `14e79ff`，Release 主程序 SHA-256 `F0ADEBEDEFE418D28D13C078AA1A6781CCD7715A6FA1A0EA0F9A746988ED3909`。本轮 `0d8ec0d` 仅增加测试、公开样例和检查脚本，未修改生产路径。

在独立 `APPDATA` 中运行 `--measure-phase2`，纯离线、禁用模拟复制，快捷键为 Alt + Q 和 Ctrl + Shift + 8。词库使用本机 [ECDICT 精简库](../../source-acceptance.md#ecdict-数据与分发)，上游 `39cfb967`，45,789,184 字节，SHA-256 `4AD2A79AF211272D71BAF0E1D267FD3BC3643C6AAC9FBDFA75A3FE73E9A6A05C`。独立词性列为空，仅有通用音标。释义自带的词性缩写按原样显示，未推断英美音标。未用真实 Collins 或公网翻译，词库公共分发和授权仍待核查。

## B06 桌面结果

在记事本逐行拖选，每行先左击「译」，再从记事本用翻译快捷键重查。两入口结果一致。表中单位为 ms，图标从松开鼠标起算，结束事件从点击或热键起算，不能代替可见首帧。

| 选区 | 图标显示 | 点击至结束 | 热键至结束 | 两入口实际结果 |
| --- | ---: | ---: | ---: | --- |
| “running” | 241.605 | 57.946 | 33.220 | 单词保留引号，有通用音标、两行释义和英美系统合成按钮 |
| take into account | 212.386 | 44.014 | 39.068 | 短语显示「重视, 考虑」，有朗读原文，无单词音标栏 |
| in the middle of nowhere | 209.274 | 41.971 | 18.975 | 五词短语显示「在偏僻的地方」 |
| right in the middle of nowhere | 204.039 | 42.346 | 17.433 | 仅本地，未命中、未发送选区 |
| It works. | 215.796 | 45.986 | 16.257 | 同上，无旧词条或复制按钮 |
| これはペンです。 | 214.822 | 42.060 | 16.843 | 同上，保留原应用选区 |

- 单词释义正向选字、短语释义反向选字后显示「复制选区」。拖动标题后高亮保留，再查时恢复「复制释义」。按 Esc 收起后未见自行重开。
- 普通译文由生词本中的本地流式样例驱动。20 段长文从第 1 段滚至第 7 段，在第 8 段跨行选字，标题和操作栏保持可见。拖动后高亮仍在。换成短句只剩 Read at your own pace. 和对应操作，按钮恢复「复制全文」。点击记事本后结果窗消失。
- 再点短语图标后显示本地词典来源，重开长文从第 1 段开始。三类布局沿用同一窗口。共 7 次图标复核成功、6 次热键查询和 3 次流式样例。7 次词典命中和 3 次流式完成计入 `completed=10`，另有 6 次离线未命中。退出验收后未见残留进程。
- 16 次窗口显示都记录 `focus_unchanged=true`。另行启动[拖动专项](../../../crates/glosel/src/desktop/popup_check.rs)，拖动后长文、四行和单行原点一致。长文视区 412.8 px、滚动范围 100 px，末轮短句视区 117.6 px、滚动范围归零。该专项只断言位置与尺寸。工具操作出现 `activated by_click=false`，拖动后 `popup_active=true`、`focus_unchanged=false`。与 [MVP 物理操作](../phase-1/phase-1-tasks.md#p1-63-弹窗内外事件关闭行为与焦点保持)不同，本轮不能确认拖动全程保持原焦点。

## B01–B06 离线与回环

| 编号 | 可复核的检查 |
| --- | --- |
| B01–B03 | [六行双入口联测](../../../crates/glosel/src/desktop/work/queries.rs)复用取词队列、SQLite、会话和弹窗状态。临时库预置包含干扰项的词条，覆盖引号原文、单词、三词、五词、六词、短句和日文。精确命中与无歧义原形另见[词条验证](phase-2-tasks.md#p2-13-结构化词条与-b03-离线验证) |
| B04 | [更新联测](../../../crates/glosel/src/desktop/dictionary_update/tests.rs)在回环端仅发送一半 V2 数据库，确认当前清单仍为 V1，原查询器返回 V1，再传完并校验、切换，下一次查询返回 V2。另测旧连接、锁冲突、下载中断、摘要及结构错误 |
| B05 | 缺库时纯本地给出不可用提示，允许的在线模式可走回环，坏库禁止转交。[模拟 Collins](../../../crates/glosel/src/desktop/work/queries/collins.rs)命中不启动翻译，未命中或失败按权限交给普通翻译，取消后无回退 |
| B06 | 两种配置各执行 6 行 × 2 个入口。18 次成功通过[内存写入器](../../../crates/glosel/src/popup/tests.rs)逐字比对完整正文和正反向选区，6 次失败禁止复制。核对来源、词头原选区、短语隐藏音标、普通译文保留朗读原文、关闭与替换时清空旧状态 |

回环模式前三行仅查临时库，后三行首次分别请求本机 HTTP 服务，快捷键复查命中缓存。实际桌面使用纯离线模式，回环联测使用模拟选区。未点击真实复制按钮，不以内存比对代替系统粘贴。

## 查询性能与复测

[词库探针](../../../crates/glosel-engine/examples/dictionary_probe.rs)使用 11 个公开样例，每轮 8 个精确命中、1 个原形和 2 个未命中。重开含打开只读连接，未清系统文件缓存。预热后复用连接。两组均排除 UIA、图标等待、网络、译文缓存与绘制。

| 方式 | 次数 | 中位数 ms | P95 ms |
| --- | ---: | ---: | ---: |
| 重开连接并查询 | 110 | 0.662800 | 1.101500 |
| 预热后复用 | 1,100 | 0.120850 | 0.457400 |

两组 P95 低于 30 ms。工作区 284 项测试、83 组代表用例通过。另以 Release 重跑 12 项词典、回环和布局测试，均通过。复测命令如下。

```powershell
./scripts/check-phase1.ps1
cargo test --offline --locked --release -p glosel --bin glosel -- b06_ b04_ missing_dictionary_allows_online_only_but_broken_files_and_query_errors_stop desktop::work::queries::collins::
cargo run --offline --locked --release -p glosel-engine --example dictionary_probe -- runtime
```

桌面复测按[隔离步骤](phase-2-desktop.md#离线复测)新建标签，改用本文六行样例和生词本内的长短样例。物理鼠标复核可单独运行下列命令，向右拖动标题后等待自动退出，同时检查原应用仍有键盘焦点。当前复制验证限于内存，系统剪贴板另验。

```powershell
cargo test --offline --locked -p glosel --bin glosel desktop::popup_check::drag_before_async_resize -- --ignored --exact --nocapture
```
