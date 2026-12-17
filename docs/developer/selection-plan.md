# Windows 划词兼容性调研与验证计划

[路线图](../roadmap.md) · [验收矩阵](phase-3-tasks.md#验收矩阵) · [已有实测](verification.md#常用应用选区复测)

2026-12-17，Glosel 基线 `381aefd`。本次查阅公开源码、产品手册和问题记录，未在同机运行竞品。分支链接反映查阅时的实现。以下实验尚未执行，不据此推断产品间的成功率或速度差距。

**建议先扩大可验证的只读取词范围，保留快捷键的按应用授权回退。** 网页有高亮却读不到、编辑器空选区复制了整行、PDF 返回等长错词是三类问题。第一类可以试着找到真正持有选区的控件，后两类即使获得了文本也需要验证来源和范围。

## 同类产品如何获取选区

| 产品或组件 | 可核实的做法 | 对 Glosel 的启发 |
| --- | --- | --- |
| Pot Desktop | [划词入口](https://github.com/pot-app/pot-desktop/blob/master/src-tauri/src/window.rs#L226-L239)调用 [selection 1.2.0](https://github.com/pot-app/pot-desktop/blob/master/src-tauri/Cargo.lock#L5498-L5501)。其 [Windows 实现](https://github.com/pot-app/Selection/blob/master/src/windows.rs)先从焦点控件读取 UIA 选区，失败或为空时模拟 Ctrl+C，检查剪贴板序号，按文本、图片或清空分支恢复 | 主动查询时能利用应用自身的复制能力。序号变化不能单独证明内容来自当前选区，恢复单种格式也不保证保留全部格式 |
| Cherry Studio | [选词服务](https://github.com/CherryHQ/cherry-studio/blob/main/src/main/services/selection/SelectionService.ts#L485-L534)按触发方式应用过滤规则。[Windows 配置](https://github.com/CherryHQ/cherry-studio/blob/main/src/main/services/selection/selectionConfig.ts#L22-L61)预先排除部分截图工具等，并为 Acrobat、WPS 等单独设置剪贴板读取时机 | 按应用和控件选择策略。将兼容参数与用户授权分开，识别到程序名不等于允许复制 |
| Cherry Studio 依赖的 [selection-hook 2.1.2](https://github.com/CherryHQ/cherry-studio/blob/main/package.json#L181) | [Windows 引擎](https://github.com/0xfullex/selection-hook/blob/v2.1.2/src/windows/core/engine.cc#L456-L512)尝试焦点 TextPattern、旧式辅助功能接口与最多十层上级控件的选区。[读取流程](https://github.com/0xfullex/selection-hook/blob/v2.1.2/src/windows/core/engine.cc#L139-L196)还可按条件使用剪贴板 | 可借鉴有界查找。先验证明确的网页容器，避免遍历任意窗口。微软的 [IAccessible 说明](https://learn.microsoft.com/en-us/windows/win32/api/oleacc/nf-oleacc-iaccessible-get_accselection)指出它可返回选中的子对象，不能直接当作正文 |
| DeepL Windows | [官方快捷键说明](https://support.deepl.com/hc/en-us/articles/360020613059-Use-DeepL-shortcuts-for-desktop-apps)提供浮动图标和 Ctrl+C+C。普通复制不触发翻译 | 保持图标和手动入口各自可用。文档未披露图标底层如何取词，不能据此断定使用哪种系统接口 |
| VS Code Translator Helper | [选区事件处理](https://github.com/yanxiaodi/vscode-translator-helper/blob/master/src/selection.ts#L24-L52)筛选鼠标产生的单个非空选区，按编辑器给出的范围读取文本 | 宿主扩展能直接取得范围。Glosel 如需扩展，先试显式命令，仍由用户确认查询 |
| Zotero PDF Translate | [阅读器插件](https://github.com/windingwind/zotero-pdf-translate/blob/main/src/modules/reader.ts#L6-L15)从阅读器的选区弹窗事件取得批注文本 | 可用作论文阅读场景的对照。不能由插件成功推断外部 Windows 程序能读到同样的范围 |
| 划词翻译浏览器扩展 | [PDF 指南](https://www.hcfy.ai/docs/guides/pdf/)将浏览器自带阅读器的右键或复制入口与自带 PDF.js 阅读器区分开，也记录了空格和换行缺失问题 | 普通网页和内置 PDF 分开验收。先做跨阅读器对照，暂不自建 PDF 阅读器 |

### 最值得复现的两个案例

- **网页焦点落在容器。** [selection-hook #18](https://github.com/0xfullex/selection-hook/issues/18)报告给表格行添加 `tabindex="-1"` 后偶发取词失败。维护者定位到焦点在行上，选区由上级文档持有。[Glosel 当前实现](../../crates/glosel-platform/src/selection.rs#L129-L153)只有在焦点控件不支持文本模式且属于 Group 时，才尝试直接父级 Document。这个差异提供了可检验的假设，尚未证明本项目会复现。
- **没有选区时扩大读取范围。** [selection-hook 2.1.2 发布说明](https://github.com/0xfullex/selection-hook/releases/tag/v2.1.2)记录了探测整个文档导致 Chrome 和 Edge 卡顿，随后删除该路径。微软也明确[插入点可以返回空范围](https://learn.microsoft.com/windows/win32/api/uiautomationcore/nf-uiautomationcore-itextprovider-getselection)。只查选区，不用整篇正文、控件值或窗口标题猜词。

## 第一轮实验

### 1. 先做浏览器只读对照（C01、C02、C04、C12）

1. 在[本地网页样例](../../fixtures/Glosel-P02.html)中计划增加两组内容相同的表格，唯一变量是行上是否有 `tabindex="-1"`。保留普通正文、输入框、文本域和密码框。用 Chrome 和 Edge 普通网页分别双击、正反向拖选 `GloselAlpha` 与 `GloselBravo`，快速改选并切入空输入框。两词等长，逐字核对，未收录不算取词失败。
2. 先跑现有[只读探针](../../crates/glosel-platform/examples/selection_probe.rs)的 a、b、empty、protected 用例。探针直接读选区，不能验证手势。补充分段诊断，区分无文本模式、零范围、插入点、超时和焦点变化。仅当确认是容器无法提供文本模式时，才在探针内比较有限上溯。先试同一浏览器文档内最多三级，只接受可确认属于本次选区的 Document。层数是实验参数。
3. 遇到输入控件、受保护或属性未知、明确空选区、跨文档、焦点变化立即停止向上查找。先选正文再点输入框、同页另一栏或切换标签，确认不会取到残留高亮。实验关闭模拟复制和联网，保持 PDF 路径不变。
4. **采用条件**为相同操作下新增正确读取，原有成功场景保持通过，负例零误取，耗时无明显恶化。无法复现、只增加非空结果或无法核对归属时，保留原策略。探针有效后再接入预览、点击复核和快捷键，并补自动回归。

### 2. 按宿主拆分问题（C02–C06）

| 场景 | 已知证据 | 下一项对照及停止条件 |
| --- | --- | --- |
| Word | [双击能查，焦点调用耗时波动，普通拖选待实测](verification.md#常用应用选区复测) | 先分开测手势、焦点、读取、复核。仅当 UIA 持续成为瓶颈时，离线比较微软提供的 [Word 窗口对象](https://learn.microsoft.com/en-us/windows/desktop/api/Oleacc/nf-oleacc-accessibleobjectfromwindow)及 [Selection](https://learn.microsoft.com/en-us/office/vba/api/word.selection)。多窗口、插入点、表格或受保护内容无法确认时停止 |
| VS Code | 默认可能读不到，读屏优化下已有成功样本。[默认 Ctrl+C 在空选区会复制整行](https://code.visualstudio.com/docs/reference/default-keybindings) | 同文件比较默认、读屏优化、已授权的[有选区条件复制](../safe-copy.md#vs-code)。插入点、多选和改选不得误取整行。若仍不稳定，再评估可选扩展 |
| Edge PDF、Chrome PDF、Zotero | [Edge 曾把部分选区读成等长错词](verification.md#常用应用选区复测)，Zotero 本轮待测 | 用同一[单栏](../../fixtures/Glosel-P02.pdf)和[双栏](../../fixtures/Glosel-P02-columns.pdf)核对整词、末词、半词、跨行及反向拖选。分别记录拒绝、首尾偏移、串栏。无法证明正确时不提交，优先提供已验证的阅读器建议 |
| Windows 10 经典记事本 | [已有手测](../user/troubleshooting.md#应用兼容性)中默认读取失败，启用原生 Edit 复制后可查 | 先核对控件类型和系统构建，再与浏览器同词比较。[EM_GETSEL](https://learn.microsoft.com/en-us/windows/win32/controls/em-getsel)只给边界。另获授权后才测现有本地复制、竞争写入和恢复，不将复制成功计入默认成功 |

### 3. 常驻双入口验收（C01、C03、C06、C12、C15）

用同一 Windows x64 Release，记录提交、系统、应用版本和缩放。先在 Windows 11 记事本和 Chrome 正文打开[公开文本](../../fixtures/Glosel-P13.txt)。在隔离便携目录[准备指定 ECDICT](../user/usage.md#准备离线词库)，无参启动，启用默认图标，保持 200 ms 延迟、仅本地词典、模拟复制关闭。默认由用户实机操作，获授权后可用桌面工具辅助，无法完成的物理动作保留待测。

1. 双击 `bilingual`，停留，移至「T」并左击。核对释义含「双语的」，按 Esc，确认焦点和高亮仍在原应用。
2. 重新拖选同一词，按 Alt + Q。若没有图标，仍单独试快捷键。再交换手势与入口，覆盖双击和正反向拖选。
3. 保持首词弹窗打开，改选 `actioned`，应看到原形 `action`。快速往返改选，分别在等待期间按热键、滚动、切窗和按 Esc 关闭已显示的弹窗。旧结果不得重现。
4. 用同文件的 URL 验证图标过滤，用空白及[受保护输入框](../../fixtures/Glosel-P02.html)验证拒绝。URL 的快捷键仍遵守取词权限。拒绝场景不查库、不复制、不联网。

对无法定位的失败，优先补充现有 `GLOSEL_PERF` 可选诊断。自动预览保持安静。只记录阶段、请求编号、耗时和原因类别，手势尚无编号时只做分类计数。不要记录按键值、窗口标题、路径、选区、译文或剪贴板内容。

| 现象 | 优先检查的位置 | 需要区分的原因 |
| --- | --- | --- |
| 两个入口都没反应 | [平台监听](../../crates/glosel-platform/src/desktop/listener.rs)和[常驻事件处理](../../crates/glosel/src/desktop.rs) | 未识别手势、热键未注册、目标或焦点失效、事件丢弃 |
| 快捷键能查，图标没出现 | [后台读取](../../crates/glosel/src/desktop/work.rs)和[交互状态](../../crates/glosel-core/src/interaction.rs) | 图标开关、应用排除、权限拒绝、UIA 空范围、文本过滤、超时、移远取消 |
| 图标消失或点击后无结果 | [图标交互](../../crates/glosel/src/desktop/icon.rs)和[点击复核](../../crates/glosel/src/desktop/work.rs) | 未命中按钮、焦点变化、选区或来源变化、旧请求失效 |
| 已显示弹窗但没有释义 | [查询分流](../../crates/glosel/src/desktop/query.rs) | 缺库、坏库、未收录、整句未配置服务、服务失败 |

先处理错词、越权、抢焦点和剪贴板误写。其余按每个入口的失败次数排序，先修复影响最多的一类。每个修复带一个能复现原问题的自动化用例，再按原操作复测。保留点击复核、请求编号和取消检查。若主动查询失败且选区仍有效，提示原因和一个可执行动作。已改选或切窗时不弹提示打断阅读。

**建议验收样本**　记事本和 Chrome 各做 10 次图标查询、10 次热键查询，每组 5 次双击和 5 次拖选，拖选覆盖两个方向。两应用共 40 次，每次重新选词。各组目标 10/10 正确显示、每次确认只提交一次、焦点保持。图标未出现也计入该组失败，热键补查不能抵消。另测上面的改选和拒绝场景，要求旧结果重现、错词提交、未授权操作均为零。小样本只用于发现回归。

按应用、手势、入口记录尝试数、可信取词数、正确显示数、安全拒绝数、其他失败原因和焦点变化。分别计松开到图标可见、点击或热键到正文可见。没有屏幕证据时只报已有事件耗时。查库 30 ms 目标沿用[原口径](../roadmap.md#性能目标与测量建议)。

## 如何决定下一步

必须通过调整设置、授权复制或安装扩展才能成功的场景，列为受限并说明代价。只读图标路径不复制，快捷键跳过图标过滤，仍遵守应用权限。复制与复制结果外发保持独立授权。

复测结果写入[验证记录](verification.md)，同步更新[专项状态](phase-3-tasks.md)。在默认路径通过后，再用空目录验证首次查词（C07、C09）。用户自备词库的成功结果与无需手动找文件的体验分列。[词库来源](../source-acceptance.md#p3-31-来源与交付清单)和真实整句翻译（C10）分别验收，不影响先验证取词。
