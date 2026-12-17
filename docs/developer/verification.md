# Glosel 验证与专项记录

[返回项目首页](../../README.md) · [使用手册](../user/usage.md) · [Windows CI](../../.github/workflows/ci.yml)

## 离线回归

按[本地验证](../../CONTRIBUTING.md#本地验证)准备依赖。在仓库根目录按改动范围选择命令。

| 改动范围 | 命令 | 检查内容 |
| --- | --- | --- |
| 日常开发 | `./scripts/check.ps1` | 格式、Clippy、专项跳过清单、工作区测试和代表用例 |
| 打包、版本、许可 | `python -I -X utf8 scripts/test_windows_package.py` | Python 3.10+ 离线单测，不构建安装器 |
| 历史数据、测量脚本 | `./scripts/check-archives.ps1` | 单独复算四阶段归档，无需编译 Rust |

推送和 PR 自动运行前两项。日常检查只用本机回环服务和模拟凭据，先确认桌面、系统剪贴板、外部词库及设备专项默认跳过，再执行测试。新增常规测试自动运行。如需关联验收编号，在[代表用例表](../../scripts/regression-cases.csv)中每个测试登记一行，编号用空格分隔，留空表示独立必跑项。

旧文档中的 `./scripts/check-phase1.ps1` 仍依次运行日常检查和历史复算。复算只能确认历史记录和计算一致。当前版本的性能需另测。

只复核 MVP 数据可运行 `./scripts/check-mvp.ps1`。它读取 [55 条桌面记录](../archive/phase-1/phase-1-desktop.csv)和[性能归档](../archive/phase-1/phase-1-performance.md)，无需 Rust、联网或真实词库。A14 的三组查询后空闲平均专用工作集为 36.17–38.40 MB。分钟级采样未覆盖全天运行。

## 划词图标悬停

在记事本选中 `bilingual`，将指针移入「T」，确认图标提亮。不按鼠标，分别移到阴影、透明圆角和图标外约 20 像素处，背景与阴影都应恢复默认，图标仍可见。再移入应重新提亮。移远使图标消失，重新划词，确认新图标没有沿用上一次高亮。浅色、深色各测一次。

## 设置与生词本外观

1. 在「设置 → 外观」切换浅色、深色与跟随系统，分别调到 12 和 20 px。检查字标保持原尺寸，当前分类高亮、主题勾选和输入框焦点下划线可辨。「bilingual」预览中的词头应大于释义。缩到最小窗口后，侧栏图标悬停显示分类名称，滚动正文仍能看到「保存」。有修改时关闭窗口应提示，「继续编辑」保留草稿，「撤销更改」还原主题。
2. 使用已有本机词库的离线测试目录，在记事本依次选中 `bilingual`、`actioned` 和 `take into account`，通过弹窗收藏，再打开生词本。核对日期分组、词头和释义排版，切换词条应同步移动左侧色条并更新详情。仅这三条时，「全部」「单词」「短语」应分别显示 3、2、1 条。搜「双语」后切换到「短语」应无结果，点「查看全部收藏」恢复 3 条。分别点实心星后按 Esc、点「… → 删除词条 → 取消」，收藏数量应不变。在隔离样例库删除中间一条，确认下一条补位并选中。
3. 将生词本缩至最小，检查导入导出、排序和底栏按钮是否可用。悬停刷新和清空图标应显示操作名称。深色 20 px 下搜索 `take into account`，按 Home、End 应分别看到开头、末尾和光标，按 Esc 应恢复完整提示。调整主题后如需跨窗口对照，请先在测试目录保存设置并重启。
4. 选中有多行释义的收藏，从词性拖到下一行末尾。点详情右下角「复制选区」后在记事本粘贴，预期只包含选中正文。切换词条再点「复制释义」，预期得到完整的收藏释义，不含词头、来源或时间。播放期间切换到另一条，旧发音应停止。
5. 在测试目录将两条服务换序，再用「… → 上移」恢复，核对底栏「未保存」随草稿差异出现和消失。复制 AI 配置应保留参数并留空 ID 和密钥，展开、收起高级选项应保留输入。空 ID 提交应在弹窗内报错，Esc 取消后列表和底栏应不变。用虚构字符串检查掩码，更改地址后输入框应清空。清除密钥应提示停用，点确定后核对页只列操作，不显示密钥，返回并撤销，不提交系统凭据。以上操作无需连接真实服务。
6. 选择已有 ID 的服务商预设，检查新 ID、模型、服务地址与留空的凭据输入框。取消后服务顺序不变。「添加规则 → 选择应用」用进程名搜索，核对图标和完整路径。逐层按 Esc 后原有规则不变。隐藏图标列表选择同一程序时只应写入文件名。
7. 从「外观」选择本机字体，输入 12、20 和越界值，检查单词、短语、长文本预览与错误提示，再恢复默认。离线词库页在空目录和含测试包的目录分别检查资源状态，重新校验后用 bilingual 测试查词，不应连接网络。
6. 在超过 40 条收藏的测试目录中按 ↑、↓ 跨页，确认选中项可见。输入法选字时保持原列表，确认后自动搜索，无匹配时点「查看全部收藏」。展开「导出全部」，按 Esc 只收起菜单。
7. 打开长文样例，在正文右侧拖动滑块，核对标题固定、正文不产生选区。拖选文字后再滚动，确认选区保留。新收藏写入成功时星标应有短暂反馈，重新查询已有收藏时应直接显示实心星。

**生词本双栏复测**　2026-12-17，Computer Use 在隔离便携版使用 45 条合成记录和本机样例词库。浅色 16 px 下，全部、单词、短语分别显示 45、44、1 条。短语中搜「双语」无结果，切换单词得到 `bilingual`，清空后从第二页首条用 ↑、↓ 往返第一页末条。切换排序回到第一页并保留当前词条。原调试版点击「…」时触发 GPUI 重复悬停样式断言。修复后复测「… → 删除词条 → 取消」及「实心星 → Esc」，仍有 45 条。跨行拖选后显示「复制选区」，展开导出菜单再按 Esc 保留选区。未实际删除、写入剪贴板或导出文件。

深色 20 px、最小窗口下原搜索框裁掉长短语末尾。调整后用同一批样例复测第 3 步，提示、光标和查询首尾均可见。搜索「第 35 行」后左栏显示命中的释义行，右栏拖动滑块到末尾可见第 35 行，词头与复制按钮位置不变。打开更多菜单再按 Esc 保留搜索和滚动位置，退出后数据库仍有 45 条。

**生词本视觉精修复测**　2026-12-17，Computer Use 在同一隔离目录复测。浅色 16 px 下，「今天」从全部的 3 条切换到单词的 2 条、短语的 1 条。单词第二页显示 4 行，日期旁显示当天共 39 条，按 ↑ 后上一页末项的圆角底和短色条完整可见。深色 20 px 缩至最小窗口，`bilingual` 英美音标同排，跨两行选中释义后按 Esc 收起更多菜单仍保留选区，切换到短语后 `take into account` 和朗读入口完整显示。

**生词本交互复测**　2026-12-17，Computer Use 使用隔离便携版、离线配置和 46 条公开样例。浅色 16 px 下搜索 `LiNG`、按 Ctrl + F 换成「语言」，双栏高亮且手动选区清晰。选中局部释义后，从更多菜单复制单词及释义，粘回搜索框可见原词和末行。缩窄列表后悬停 `environmental sustainability` 及过长摘要可见全文，完整显示的词头没有重复提示。将左栏拖至 351 px，重启后保留宽度，双击回到默认比例。

深色 20 px 下查询 `TAKE   into` 匹配 `take into account`，最小窗口下分别从菜单复制释义和短语，粘回搜索框核对，绿色反馈正常。临时独占样例库后刷新，初期保留旧画面，读取失败时隐藏旧详情，解除占用后刷新恢复筛选。退出后仍有 46 条。150 毫秒延迟的状态切换和过期回调由离线测试覆盖，未逐帧测时。

**生词本图标复测**　2026-12-17，Computer Use 在隔离便携版中使用 46 条离线样例。浅色 16 px 下核对导入、导出托盘箭头，切换为最早优先后首条从 `environmental sustainability` 变为 `north`，排序箭头随之向上。翻到末页后下一页图标变淡，切回最新优先后刷新仍保留选中项。深色 20 px 最小窗口下，展开导出菜单可见 CSV 和 JSON，按 Esc 收起后小箭头恢复向下。搜索 `z` 切至短语显示无匹配，点叉号恢复两条短语，切换排序后顺序颠倒。未实际导入、导出或删除文件和词条。

**生词本发音按钮**　2026-12-17，Computer Use 在同一隔离目录检查浅色 16 px 下的短语朗读、带音标的 `bilingual` 和无音标的 `subtle`，静止时均可见底色和边框。深色 20 px 最小窗口下，`bilingual` 两组音标同排。点击美式发音，仅该按钮高亮，播放结束后恢复悬停样式。未评测音质。

**生词本标题栏**　2026-12-17，Computer Use 在同一隔离目录检查 Windows 单行标题栏。浅色 16 px 下拖动标题栏，点击最大化、还原、最小化，重新激活后点击关闭。深色 20 px 下从上边缘和左边缘缩至最小，字标隐藏，切到单词后完整显示「匹配 44 个词条」。展开导出菜单，点击刷新仍保留筛选。双击标题空白处最大化后字标恢复，双击标题还原后仍选中 `bilingual`，Alt + F4 正常关闭。未验证跨屏贴靠及导入导出期间的关闭拦截。

**后续交互检查**　Computer Use 在独立便携目录将 16 px 拖至 20 px，切到深色，拖动第二项服务到首位，再用「上移」恢复，底栏「未保存」随之消失。拖动设置页滑块可见最后一项，展开高级选项并核对了空白定义的校验错误。未保存草稿或测试服务连接。生词本使用 3 条公开样例核对「今天」「昨天」和日期。中文输入法选字期间列表保持原状，确认 `b` 后仅余 1 条，Esc 收起导出菜单并保留筛选。清空和无结果页的「查看全部收藏」均恢复 3 条。增加到 45 条后用 ↑、↓ 在第一页末项和第二页首项间切换，左右两栏可独立滚动，拖动长释义滑块可见第 35 行。独立弹窗拖动滑块未误选正文，跨行选区在滚回顶部后仍保留。

**此前桌面检查**　Computer Use 在独立便携目录使用离线配置和公开样例。浅色下切换图标开关、检查快捷键和词条预览。深色 20 px 下核对输入框焦点、校验并返回编辑。生词本检查 `bilingual` 的词性分栏和美式按钮高亮、`actioned` 的原形和跨行选字、`take into account` 的朗读入口，搜索 `b` 后从 3 条变为 1 条，Esc 恢复 3 条。未实测真实剪贴板写入、音质、最小窗口和跨屏。

## 分组发音与弹窗

1. 分别在浅色、深色和较大字号下查 `advance` 或 `running`。有分口音数据时，英、美音标应各在自己的按钮里，宽度不足时整组换行。仅有通用音标时只显示一次。关闭在线录音后点击两组按钮，核对高亮切换、停止和缺少音色提示。
2. 选有多种词性的词条，从第一行释义拖到下一行，点击复制并在记事本中粘贴，核对词性、空格和换行。约 1.5 秒后对勾恢复。连续复制或改选新词时，旧提示不能干扰新结果。
3. 从标题左侧拖动弹窗，检查焦点仍在原窗口。内部滚动不收起，点击阴影或透明角落应如同点击外部。连续选择 `bilingual` 和 `actioned`，确认划词图标仍是「T」，词典弹窗左上角完整显示「Glosel」字标，查询中名称不重复，结果返回后来源与按钮均可见。核对原形和新释义，按 Esc 收起。

## 首次查词

**C07、C09**　常规回归使用临时目录和合成词库。另有一项本机专项，准备[指定版本](../source-acceptance.md#生成本地-ecdict-精简库)的 `target/p03/ecdict.csv` 后执行以下命令。它不联网、不打开桌面窗口，也不使用个人配置或已有精简库。

```powershell
cargo test --locked --offline -p glosel --bin glosel c07_local_csv_first_word_and_restart -- --ignored
```

专项从空配置执行首次引导的保存逻辑，校验源文件，生成 769,031 个词条，试查后激活。重新读取配置并创建查询实例，检查 `bilingual` 的释义包含「双语的」。这一步模拟重启，实际窗口与进程重启另测。

**桌面复测**　退出常驻程序，将便携预览包分别解压到两个可写的空目录。每次只运行一份，保持「仅本地词典」和默认关闭的模拟复制。

1. 第一份按[首次安装说明](../user/usage.md#准备离线词库)选择 CSV，取消一次文件选择后重选，安装并进入托盘。在记事本选中 `bilingual`，按 Alt + Q，核对「双语的」和原窗口焦点。按 Esc，退出托盘并重新启动，应直接进入托盘。再选 `actioned`，左击「T」应查到原形 `action`。
2. 第二份先确认跳过会导致无法离线查词，再跳过安装。查 `bilingual` 应提示缺库，点「安装词库」应打开设置的词库页。补装后不应自动重查。重新选词，分别用快捷键和图标确认结果，无需重启。

### 2026-12-16 首次查词桌面结果

**两条路径在本机通过。** 获授权使用 Computer Use，Windows 11 26H2（26300.10251），单屏 125%，记事本 11.2609.11.0 打开[公开样例](../../fixtures/Glosel-P13.txt)。源码 `f19a518`，Windows x64 便携预览程序 SHA-256 为 `3337B069A57A252B2AA7123E01F1B2B0A8839913D2955266B189E75EBD219785`。两份独立空目录均以默认离线方式启动，禁用模拟复制。两次本机建库均得到 45,789,184 字节的版本 1，SHA-256 均为 `4AD2A79AF211272D71BAF0E1D267FD3BC3643C6AAC9FBDFA75A3FE73E9A6A05C`。

| 场景 | 实测结果 |
| --- | --- |
| 无参首装 | 原生选择器取消后仍在引导，重选 CSV 显示待安装路径。安装后 Alt + Q 显示 bilingual 和「双语的」，Esc 后选区仍高亮。重启未再显示引导，配置摘要未变，Alt + Q 查 actioned 显示原形 action |
| 无参跳过 | 保存前可见离线无法查词的提示及补装路径。跳过后 Alt + Q 查 bilingual，显示缺库提示和「安装词库」按钮。两份初始配置逐字节相同 |
| 同版交互验收 | 首装目录重开后左击「译」查 actioned 命中 action。跳过目录重开后重现缺库，点击「安装词库」直达设置的词库页。选 CSV 补装后无自动查询，关闭设置不重启，重新选中 bilingual，图标与热键均命中「双语的」。日志共三次查询，依次为缺库、图标命中、热键命中，三次窗口显示均保持原焦点 |

无参模式的图标可见，Computer Use 两次拒绝跨窗口点击，且没有可定位的托盘入口。收起浮窗后按进程号与绝对路径核对并结束两份测试进程。点击验证沿用[基线的交互验收模式](../archive/phase-3/phase-3-baseline.md#构建和隔离)，只在测试配置中另启用生词本快捷键。无参物理点击、托盘退出和用户手测均未计入通过范围。

## 网页列表取词

2026-12-17，Computer Use 与只读探针，沿用下方的[本地网页](../../fixtures/Glosel-P02.html)。在表格右侧增加两个带 `tabindex="-1"` 的列表项。修复前 Chrome 双击第一项有高亮，探针返回 unsupported。结构检查确认焦点是 listitem，直接上级是 list，根文档提供选区，选区文本节点直接属于该焦点项。

修复后，Chrome 双击首项、反向拖选次项，Edge 双击首项，均逐字匹配并通过两次预览复核，来源 WebListItem。Edge 正向拖选次项也匹配，来源 Focused。Chrome 跨项拖选返回 changed，单击列表返回 empty，模拟密码框返回 protected，表格焦点行仍为 WebTableRow。上述探针调用均未改变焦点和剪贴板序号。

Edge 常驻版双击次项出现图标，Alt + Q 成功从 WebListItem 取词，离线测试词未收录，只查一次，Esc 后仍高亮。此结果不覆盖跨项、嵌套列表或 PDF。

## 网页表格取词

2026-12-17，Windows 11 x64（26300），Chrome 158.0.8127.108 和 Edge 159.0.4402.55。获授权用 Computer Use 操作[本地网页](../../fixtures/Glosel-P02.html)。只读探针关闭复制和联网，仅比对公开样例，核对焦点和剪贴板序号。桌面探针在交互用户环境运行。沙箱内普通行首次也返回不支持，换到交互用户环境对同一高亮重新核对才成功，分开记录。

**复现。** 基于 `ded64c5` 添加左右两张表。双击左侧 Control 表的首词，两个浏览器都从焦点文档得到 `GloselAlpha`。双击右侧 Focusable row 同词都有完整高亮，原路径均返回 `unsupported`。临时结构检查确认焦点为行，文档在表格上一级。Chrome 的整词末端与 UIA 行范围末端不一致。改用选区所属文本节点、单元格和焦点行的身份核对，不扩展正文范围。

**修复版对照。** Release 探针 SHA-256 前缀 `1373AF6856AE`。每种操作各做一次，正向从首词左端拖到右端，反向从次词右端拖到左端。正确返回时 `--compare` 再取两次预览快照，要求两次的文本、来源与手动读取一致，且两次快照的范围信息一致。

| 操作 | Chrome | Edge |
| --- | --- | --- |
| 右表双击、正向、反向 | 次词、首词、次词，3/3 匹配 | 首词、首词、次词，3/3 匹配 |
| 左表双击 | 首词匹配，来源 Focused | 次词匹配，来源 Focused |
| 右表首词拖到次词末尾 | changed，拒绝跨行 | changed，拒绝跨行 |
| 单击 Text 输入框、双击模拟密码框 | empty（caret）、protected | empty（caret）、protected |

右表单词均来自 WebTableRow。Chrome 单击右表首词另测到 empty（none）。以上读数焦点和剪贴板序号均稳定。

**最终复核。** 将归属检查和正文读取改为使用同一个范围对象，诊断只在必要时额外比较端点。Release 探针 SHA-256 前缀 `6AE9140734C3`。右表 Chrome 首词和 Edge 次词分别用 `--series --compare`，各 11/11 匹配，焦点和剪贴板序号稳定。首次手动路径分别为 30.64、27.27 ms，随后十次分别为 6.33–10.63、5.14–7.26 ms，不含两次预览。每组重复读同一高亮，不能作为独立选词成功率。Chrome 反向跨行、Edge 正向跨行均拒绝，Chrome 输入框插入点仍为空。未测试跨标签快速改选、实际快捷键注册、图标点击或译文弹窗。

在浏览器打开上述网页后分别运行下列命令，每次在 5 秒内切回样例并在右表选首词、选次词、跨行拖选、单击 Text 输入框、双击 Masked sample。再用左表核对来源。探针不触发实际翻译。

```powershell
cargo build --locked --offline --release -p glosel-platform --example selection_probe
./target/release/examples/selection_probe.exe a --wait --compare
./target/release/examples/selection_probe.exe b --wait --compare
./target/release/examples/selection_probe.exe changed --wait
./target/release/examples/selection_probe.exe empty --wait
./target/release/examples/selection_probe.exe protected --wait
```

## 常用应用选区复测

2026-12-16 使用 Computer Use，沿用上方首次查词的系统、构建和首装目录。运行交互验收模式，保留 200 ms 图标延迟，仅查本地 ECDICT，关闭模拟复制。按界面高亮核对选区，用日志区分触发快捷键、实际查库和词条命中。以下各次弹窗显示时均记录到 `focus_unchanged=true`。

### C01、C12　记事本键盘改选与常驻快捷键

2026-12-17，Windows x64、单屏 125%，使用独立便携目录、离线 ECDICT、默认图标延迟和[公开词典样例](../../fixtures/Glosel-P13.txt)，模拟复制关闭。Computer Use 在 `56c3a21` 的 Chrome 中双击 bilingual，Alt + Q 显示「双语的」，Esc 后仍保持高亮。反向拖选 actioned，Alt + Q 显示原形 action。保留弹窗双击第一行，旧弹窗收起并重新预览。

记事本中双击 bilingual、Alt + Q，再按 Down、Shift + Home，第二行已高亮，弹窗仍显示第一行。去掉仅监听 Word 窗口类的限制后，Alt + Q 查 actioned，再按 Shift + Right，弹窗收起。正向拖选第一行、Alt + Q 查 bilingual，再按 Down，旧弹窗也收起。改选没有新增查库。工具能看到「T」，未列出可独立操作的常驻浮窗，未计入图标点击或 40 次验收。

### C03　Word 预览时机

2026-12-17，Computer Use，Word 100% 打开 [Glosel-P02.txt](../../fixtures/Glosel-P02.txt) 的独立副本。保留同一 Word 进程，每组重启 Glosel 离线常驻版，交替双击两行各两次。下表为松开到图标事件的毫秒数，包含启动 UIA 前的等待。

| 方式 | 四次事件耗时 | 中位数 |
| --- | --- | --- |
| `84b19d8` 直接请求焦点 | 595.5、391.6、511.4、384.9 | 451.5 |
| 试验版在松开 120 ms 后请求 | 220.9、211.4、328.3、229.1 | 225.0 |

基线首次双击的焦点调用耗时 579.3 ms，该选区稳定后探针重复读取 11 次均匹配首词。正反向拖选只移动插入点，探针均为 caret，未验证有效拖选。最终版改为分段等待，另测双击两词分别为 216.1、324.3 ms。第二词 Alt + Q 取词用时 35.9 ms，测试词未收录，Ctrl + Home 收起弹窗。小样本有波动，未覆盖多窗口和复杂文档。取消和扣除排队时间另有离线测试。

### C03　Word 连续改选

Word 16.0.20326.20468 以 UTF-8 打开[双入口样例](../../fixtures/Glosel-P13.txt)，缩放 100%。双击首词，左击「译」，保留弹窗直接双击次词，旧弹窗收起。再次左击「译」，再按 Alt + Q。三次操作各查库一次，均得到当前词条。

| 选区 | 松开到图标事件 | 预览获取焦点控件 | 点击到结束事件 | 结果 |
| --- | ---: | ---: | ---: | --- |
| bilingual | 843.590 ms | 821.495 ms | 90.629 ms | 双语的 |
| actioned | 335.664 ms | 316.118 ms | 148.029 ms | 原形 action，热键复查 26.250 ms |

两次预览的主要耗时均在获取焦点控件。样本量不足以估计分位数，结束事件不代表屏幕完成绘制。

**修复前**　在第一行行首用 Shift + End 选中 bilingual，按 Alt + Q。保留结果，按向下键、Shift + Home，第二行已高亮，弹窗仍显示 bilingual。再次按 Alt + Q 才切换到 actioned。

**修复后**　同日用独立的离线目录和同一公开样例复测。按向下键时旧结果已收起，Shift + Home 后只有第二行高亮。再次按 Alt + Q 显示 actioned 和原形 action，Shift + Right 改变选区端点也收起弹窗。两次热键各查库一次，改选没有新增查询。离线测试另覆盖关闭图标、普通按键、其他窗口、重复通知及迟到关闭事件。

正向、反向鼠标拖选各一次，Word 仅移动插入点，均无图标，随后热键提示未选中文字且未查库。有效拖选、快速改选与慢调用重叠时的取消仍待验证。

#### C03　预览和热键排队对照

同日保留同一 Word 进程和文档。每版用独立的离线测试目录，先按上面的键盘步骤查两词，再依次双击 bilingual、actioned 并点击图标，重复两轮。各版 6 次均命中，焦点保持不变。表中单位为毫秒，图标和点击各列为 4 次的中位数及范围，热键列按先后列出两次查询结束耗时。

| 版本 | 松开至图标事件 | 点击至查询结束 | 热键至查询结束 |
| --- | ---: | ---: | ---: |
| 串行基线 `e7040d9` | 242.7（207.0–329.6） | 113.0（55.1–224.9） | 47.6、40.1 |
| 独立预览队列 | 306.2（206.7–395.0） | 61.2（49.7–167.9） | 56.2、35.5 |

样本少，单次焦点读取仍波动。独立预览组的图标事件更晚，点击至查询结束较短，无法据此认定单次取词普遍加快。曾试验按窗口句柄定位和合并 UIA 属性请求，未观察到稳定收益，均未保留。

**排队改进由离线并发测试验证。** `c03_hotkey_finishes_before_blocked_preview_returns` 阻塞第一次预览，排入第二次预览后触发热键。热键读取和查库均交付后才放行旧调用，两个旧预览均未返回结果。桌面操作没有精确覆盖慢调用与热键重叠的时间窗口。

#### C03　首次预览并行准备图标

两组都重新启动 Word 和 Glosel，依次双击 bilingual、actioned 两轮。用 `GLOSEL_PERF=1` 和 `--measure-phase2` 记录毫秒数。首词剩余耗时按图标事件 `elapsed_us` 减去预览的 `since_trigger_us` 和 `total_us` 估算，包含检查和调度开销。

| 版本 | 首词平台读取 | 首词剩余耗时 | 松开至图标事件，依次四次 | 中位数 |
| --- | ---: | ---: | --- | ---: |
| 基线 `d5ee096` | 517.5 | 47.3 | 565.1、207.7、235.8、269.3 | 252.5 |
| 并行预建 | 293.2 | 24.1 | 317.5、414.8、263.9、334.8 | 326.1 |

新版首词的 `icon_prepare` 为 40.2 ms，在平台读取结束前完成。另一次沿用原 Word 进程时，预建 36.8 ms，首词剩余耗时 10.4 ms。首次显示少等了窗口创建，首词总耗时差异主要来自 Word 焦点调用。各版只有一次新进程首选，四次中位数反而上升，无法认定连续取词普遍提速。单独复用 UIA 客户端试验有两次预览超过 400 ms，已撤掉。

末次点击查到 actioned，Ctrl + Home 收起结果，Ctrl + Shift + Right 后按 Alt + Q 查到 bilingual。再双击第二行后立即按右箭头，预览在焦点调用返回后中止，未获取文本接口，未显示图标或查库。此项覆盖取消，尚未验证慢调用中直接改选另一词。

#### C03　拖选、快速改选与热键重叠

基于 `809beab` 再用 Computer Use 操作同一公开样例。普通模式下拖过首词、拖过末行完整英文句子都只移动了插入点，未出现图标，后者热键提示未选中文字。以下两次借助 Word 的扩展选择形成了有效高亮，普通鼠标拖选仍待人工复核。

| 操作 | 松开至图标事件 | 点击至查询结束 | 结果 |
| --- | ---: | ---: | --- |
| Ctrl + Home 后按 F8，从首行开头拖至词尾 | 486.2 ms | 323.6 ms | bilingual，双语的 |
| Esc 退出扩展模式，移到第二行末按 F8，反向拖至行首 | 204.7 ms | 111.3 ms | actioned，原形 action |

- 双击首词后迅速按下箭头、Shift + Home、Alt + Q，次词高亮，命中 actioned。反向双击次词后先按左箭头，再按 Ctrl + Home、Shift + End、Alt + Q，首词高亮，命中 bilingual。两次旧预览均未显示图标，各只查库一次。另两次省略左箭头的试验中，Word 仍高亮次词，查询也为次词，未计为成功改选。
- 双击首词后立即按 Alt + Q，日志中热键的 `query_start` 和结果窗事件早于旧预览的返回。旧预览用时 152.1 ms，在获取焦点后中止，未读取正文或显示图标。热键排队 0.068 ms，47.1 ms 收到 bilingual 查询结束事件。两项分别从鼠标松开和热键触发计时，不能直接相减。此次只验证了启动重叠，旧预览返回前完成查库仍由离线并发测试覆盖。
- 此组共八次结果或提示窗，均记录到焦点未变。两次拖选的时长不能推算常规使用的性能分布。

### C02　双栏 PDF 对照与 Zotero

2026-12-17，Computer Use，Windows x64、125%，使用[同一双栏 PDF](../../fixtures/Glosel-P02-columns.pdf)，关闭模拟复制，Glosel 只查本地词典。Zotero 使用单独配置和空数据目录，跳过办公插件安装与自动元数据识别。结果限于能形成对应高亮的操作，未覆盖扫描件、跨页或其他阅读器版本。

| 阅读器 | 实际操作与结果 |
| --- | --- |
| Edge 159.0.4402.55 | 初测左上、左下、右下词均为 pdf_unavailable。修复后左上和右上整词通过，左下仍无范围。详见下方复测 |
| Chrome 158.0.8127.108 | 末词、左栏正向和右栏反向跨行、左下词的 Bravo 都匹配，来源 Focused。Alt + Q 查到 Bravo |
| Zotero 10.0.10 | 修复前双击左上词有高亮，返回 unsupported。适配后四个整词、Bravo、左右栏分别正向跨行均匹配，来源 ZoteroPdf。末词用反向拖选。最初两行被拼成一词，按行复核后恢复换行 |

探针 `selection_probe <用例> --compare` 在读对样例后另做两次预览复核。四个词依次为 a、b、c、d，左右两行用 lines、right，仅选 GloselBravo 中的 Bravo 用 bravo。上述匹配均通过复核，探针期间焦点和剪贴板序号稳定。Zotero 按 Esc 取消后及打开空搜索框时均返回 empty。曾双击右下位置但高亮在右上，探针返回实际高亮的 c，未计作末词通过。右栏反向跨行及关闭查找后的几次拖选未形成高亮，探针读空。重新打开文档后左栏跨行复测通过。

最终常驻版从 Zotero 用 Alt + Q 查 Bravo，命中 ECDICT 一次，焦点不变。保留结果双击左上词，旧弹窗收起，新图标出现。此处没有物理点击图标。离线测试另覆盖来源改变、区域改变、单次提交、换行与等长错词拒绝。

### C02　VS Code 原生扩展

当前实现默认忽略 Code.exe 和 Code - Insiders.exe。以下是 0.2.0 版扩展的验收方法。下方旧版读屏和 F24 记录只保留为历史对照，旧命令与绑定不再适用。

- **离线**　运行 `node --test integrations/vscode/extension.test.js`、`python -I -X utf8 scripts/build_vscode.py` 和 `./scripts/check.ps1`。覆盖预览不传正文、复核版本、等长改选、空白与多选、失焦、凭据不符、管道收发、默认关闭、开关保存和旧规则撤销。Windows 管道单测只用测试进程和合成数据。
- **桌面复验步骤**　使用独立配置的离线常驻版与独立 VS Code 用户、扩展目录，打开[纯文本样例](../../fixtures/Glosel-P02.txt)。关闭开关时，双击和 Alt+Q 都应无弹窗。开启并保存，未安装时检查连接应显示未连接。将 `target/glosel-selection.vsix` 安装到独立扩展目录，常规启动，保持默认读屏设置。选中 GloselAlpha 后点图标，再选中 GloselBravo 按 Alt+Q，分别核对本地词条、焦点和剪贴板。取消选区、多选、改选后点旧图标、停用扩展、关闭开关时均不得查询旧文本。

**2026-12-17 桌面验证**　VS Code 1.150.0 独立用户目录、独立扩展目录、受限模式，未修改读屏设置。通过 VS Code CLI 在隔离目录安装 0.2.0 VSIX。Glosel 使用便携离线配置和两条公开测试词条，关闭模拟复制，未调用在线翻译。

- `7d7a937` 默认关闭，即使扩展已运行，双击和 Alt+Q 均无弹窗。独立设置窗口只改 VS Code 开关，显示一项待保存、扩展已连接。保存后重启常驻进程，首次双击生成图标，快捷键命中本地词典。按右箭头取消后 Alt+Q 提示「未选中文字」，未查旧词。
- `7552f08` 使用 `--measure-phase2` 观察窗口。重新启动编辑器，扩展就绪后首次双击 GloselBravo 出现图标。改选 GloselAlpha 和 GloselBravo 分别按 Alt+Q，核对到「第一行完整选词匹配」和「第二行完整选词匹配」，两次焦点检查均通过。日志只显示 `source=VsCode`，不含选区版本。
- **用户实测**　Computer Use 点击前激活了图标窗口，该次复核未查库。用户重新双击 GloselAlpha 并用鼠标点击 T 图标，确认显示「第一行完整选词匹配」。同次日志显示图标入口复核通过、本地词典命中、焦点未改变。未通过设置安装到个人目录，未实测 Insiders。

### C02　默认编辑器与 PDF

2026-12-17 补测 VS Code 1.150.0。默认配置双击首词，状态栏显示选中 11 字符，探针返回 empty、ranges=caret，常驻热键提示读屏优化且未查库。使用下方隔离命令启动后，双击首词和反向拖选次词的 `--compare` 均通过，按右箭头取消后返回 empty。两组都保留受限模式、禁用扩展，未改个人设置或尝试复制。

| 环境与选区 | 取词与查库 | 安全拒绝 |
| --- | --- | --- |
| VS Code 1.150.0，普通启动、独立配置、禁用扩展、受限模式，读屏设置保持默认。依次双击[纯文本](../../fixtures/Glosel-P02.txt)两词 | 状态栏各选中 11 个字符。两次均无图标，热键均未读到选区 | 2/2 提示可将 `editor.accessibilitySupport` 设为 `on`，零查库 |
| 同版本全新配置，Glosel 加读屏优化参数启动，仍为默认设置、禁用扩展和受限模式 | 两词均出图标，首词点击、次词 Alt + Q 均进入本地词典，样例词均未收录 | 右箭头取消选区后 Alt + Q 提示未读到，未沿用旧词 |
| Edge 159.0.4402.55，[单栏](../../fixtures/Glosel-P02.pdf)双击 GloselAlpha | 出现图标。热键从父文档取词，查库一次，样例词未收录 | 无需拒绝 |
| 单栏双击 GloselBravo、正反向跨行局部拖选、再次正向拖选后按 Ctrl + A | 末词完整高亮。正向跨行缺末尾 o，反向缺开头 G，Ctrl + A 后仍未见末尾 o 高亮。均无图标 | 4/4 热键提示无法确认 PDF 选区，零查库 |
| [双栏](../../fixtures/Glosel-P02-columns.pdf)左栏正向拖选完整两行、右栏反向拖选部分两行 | 高亮各自在对应栏内，均无图标 | 2/2 热键提示无法确认 PDF 选区，零查库 |

VS Code 对照用 Computer Use 操作。普通启动时首词高亮，逐次核对 11 次均未匹配。执行 `glosel.exe --vscode --isolated <尚不存在的目录绝对路径> <Glosel-P02.txt 绝对路径>`，确认状态栏显示 Screen Reader Optimized。两词分别运行 `selection_probe a --series` 和 `selection_probe b --series`，各 11/11 逐字匹配，均来自 `Focused`，焦点和剪贴板序号稳定。同一次选区的重复读取不等于独立启动。未实际点击托盘菜单，菜单映射由单测覆盖。普通启动仍可能返回空范围。

完成 Word 复测后保持同一个 Glosel 验收进程，按上面的独立启动步骤改用 [Glosel-P13.txt](../../fixtures/Glosel-P13.txt)。首词点击图标显示 bilingual「双语的」，改选次词按 Alt + Q 显示 actioned 和原形 action。两次均命中本地词典并保持焦点。

另用[选区探针](../../crates/glosel-platform/examples/selection_probe.rs)的 `--series` 核对 Edge。单栏首词同一选区连续 11 次匹配，来源均为 `ParentDocument`。单栏末词、单栏按 Ctrl + A 后、双栏左侧两行各在首次读取时返回 `pdf_unavailable` 并退出，均未通过文本匹配。上述探针采样中焦点和剪贴板序号稳定，未测试多格式剪贴板恢复。安全拒绝通过的场景仍计为取词受限。

#### C02　VS Code 可选扩展冷启动（旧版 0.1）

2026-12-17 在 VS Code 1.150.0 保留受限模式。使用两组独立用户目录和扩展目录，普通启动，不加读屏参数，不预先调用取词接口，不重载。第一组只放入当时的适配清单，首窗双击首词匹配。第二组运行 `python -I -X utf8 scripts/build_vscode.py`，用 `code --user-data-dir <独立用户目录> --extensions-dir <独立扩展目录> --install-extension <VSIX 绝对路径>` 验证实际安装包。启动时沿用相同目录并打开[公开样例](../../fixtures/Glosel-P02.txt)。

Computer Use 确认首个窗口显示 Screen Reader Optimized，首次双击次词再改选首词，`selection_probe b --compare`、`selection_probe a --compare` 均逐字匹配，来源 Focused。按右箭头后读空。焦点和剪贴板序号稳定。未在个人配置中安装，未验证其他版本或显式覆盖设置。

#### C02　VS Code 默认设置下的新窗口和重载

2026-12-17 在 VS Code 1.150.0 使用两组独立目录、禁用扩展、保留受限模式和默认读屏设置，首次启动不传读屏参数。Computer Use 仅操作公开样例，关闭模拟复制和在线翻译。

- 第一组普通窗口双击首词，状态栏显示 11 字符，编辑框和上层文档均只返回插入点。只读查询后，在同一实例用 `--new-window` 打开另一份样例，首词匹配。原窗口仍然读空，执行 `Developer: Reload Window` 后首词匹配。
- 第二组在桌面工具查看窗口前先用无额外诊断的 `selection_probe empty` 查询一次，再在同一实例用 `--new-window` 打开另一份样例。新窗口显示 Screen Reader Optimized，次词匹配。原窗口双击首词并按 Alt+Q，离线常驻版显示「新开 VS Code 窗口」且未查库。关闭提示后用 F1 重载原窗口，首词、改选等长次词、反向拖选 Bravo、两行全选均经 `--compare` 逐字匹配，焦点和剪贴板序号稳定。右箭头取消后读空。次词显示图标，Bravo 热键查到本地词条。
- 另用新版 `--vscode --isolated` 启动全新目录，首词匹配。未点击会使用个人配置的弹窗按钮。命令路由、旧请求失效及启动参数由离线测试覆盖。未验证 Insiders、带扩展的个人环境或其他版本。普通首次启动的当前窗口仍可能需要手动重载。

#### C02　Edge PDF 行末整词

2026-12-17 用 Computer Use 在 Edge 默认阅读器复测双栏样例，关闭模拟复制。双击左上和右上词，UIA 均返回正确文本，但附带下一行宽 1 像素的矩形。只有选区与完整单词范围相等、恰好两个矩形、首框与单词吻合且尾框与折叠的末端吻合时才接受。只读取原选区的文字。

- 依次双击左上、右上，分别运行 `selection_probe a --compare`、`selection_probe c --compare`。两次逐字匹配且预览复核通过，来源 ParentDocument。
- 左上仅选后半段、左上拖到左下首字母仍返回 pdf_unavailable。双击左下时焦点上方的文档均无选区范围，仍拒绝提交。以上探针期间焦点和剪贴板序号保持稳定。
- 离线常驻版复测左上显示图标，热键查库一次，构造词未收录。PDF 工具栏放大一级，右上整词显示图标且 `--compare` 匹配，随后恢复原缩放。未验证跨页。

#### C02　Edge PDF 单行错位复测

同日使用 Edge 访客窗口，禁用扩展和同步。关闭模拟复制，在单栏样例第二行从 G 拖至 v，屏幕上高亮 `GloselBrav`，最后一个 o 未高亮。对同一次选择分别运行基线 `80ce184` 与修复版只读探针。基线报告 `b_missing_first`，对应 `loselBravo`，字数相同但两端都错。新版报告 `pdf_unavailable`，两次焦点和剪贴板序号均稳定。

- 新版只在已识别的 Edge PDF 中用 UIA 克隆范围核对首尾词矩形，扩展范围不取正文。单行半词可能被拒绝。校验只排除已知风险，不证明所有文档的选区都正确。
- 单栏双击首词后 `selection_probe a --series` 为 11/11，焦点和剪贴板序号稳定。点击图标查库一次，构造词未收录。双栏左下整词为 `pdf_unavailable`。
- 单栏上述部分选择按热键两次，整选末词、跨行部分选择各一次，双栏左侧两行、右侧反向部分两行、右下末词各一次。七次均提示未提交，未查库。含首词在内八次弹窗均保持焦点。真实受限复制另按 C05 验收。
- 单独启用读屏参数后，末词高亮时 UIA 仍为零范围，临时只读诊断也未得到可核实的 IA2 端点。未保留额外接口或启动参数。

### C05　受限复制

#### Edge PDF 默认配置单次查词

2026-12-17，`af5b97c` 对应的 Release 程序（SHA-256 前缀 `5CD33722E7E3`），Edge 159.0.4402.55 独立访客目录。隔离便携目录的 `GloselData/config.toml` 只有 `version=1`。无参数启动，`GLOSEL_PERF=1` 只用于记录阶段和耗时。默认离线、按规则复制关闭、无 Edge 规则。已备好合成 SQLite 词典，本次不覆盖首次安装词库的流程。

Computer Use 在公开样例中选词并按 Alt+Q。工具无法直接点击保留 Edge 焦点的独立弹窗，**用户手动点击「仅本次复制查词」并反馈显示结果**。下表按程序实际记录的复制次数统计，耗时从确认后的取词请求开始，不包括等待用户或弹窗显示。

| 选区 | 确认后的来源 | 本地测试词条与用户反馈 | 取词耗时 | 剪贴板恢复 |
| --- | --- | --- | --- | --- |
| [单栏](../../fixtures/Glosel-P02.pdf)双击末词，重读后仍为零范围 | `EdgePdfNoRangeCopy` | `GloselBravo`，第二行完整选词匹配 | 109 ms | 程序报告已恢复，探针错过点击 |
| 单栏从右向左拖选完整末词，有范围但边界不可靠 | `EdgePdfCopy` | `GloselBravo`，第二行完整选词匹配 | 41 ms | 8 项逐字节一致 |
| [短语样例](../../fixtures/Glosel-P02-phrase.pdf)从 account 末尾反向拖到 take 前，完整选择两行 | `EdgePdfCopy` | `take into account`，完整跨行短语匹配 | 44 ms | 8 项逐字节一致 |
| 再次双击单栏末词，仍为零范围 | `EdgePdfNoRangeCopy` | `GloselBravo`，第二行完整选词匹配 | 82 ms | 8 项逐字节一致 |

四次请求各有一次受限复制、一次恢复和一次本地命中。按下节[只读比对方法](#edge-pdf-多格式剪贴板恢复)，三种选区各有一次独立比对通过，均保留原 8 项格式的编号、顺序、大小和字节。未预先替换剪贴板。等待超时且未观察到序号改变的探针运行不计为通过。程序退出后配置文件哈希不变，`--check-config` 仍显示 `Offline` 和 `copy_upload_rules=0`。没有调用在线翻译。

**同一进程中的对照操作**

- 已确认的末词保持高亮，再按 Alt+Q 仍要求确认。此时双击首词，旧提示关闭，出现图标。再按 Alt+Q 通过 `ParentDocument` 查询 `GloselAlpha`，显示「第一行完整选词匹配」，没有新增复制。
- 正向跨行只选到 `accoun`，按 Alt+Q 出现确认提示，按 Esc 关闭，无复制或查库。这里只验证取消。反向完整选区的弹窗曾遮住第二行，需在按热键前检查高亮。
- 单击首词取消选择后按 Alt+Q，返回 `caret`，显示「未选中文字」，没有授权按钮、复制或查库。13 次弹窗焦点检查均为 `focus_unchanged=true`。
- 上述结果只覆盖公开样例和本机格式组合。零范围无法由 UIA 证明同一阅读区域内的选区始终没变。恢复比对不覆盖剪贴板历史、云同步和原所有者。

#### Edge PDF 多格式剪贴板恢复

2026-12-17，Edge 159.0.4402.55 独立访客目录，离线开发版 SHA-256 前缀 `5CD33722E7E3`。经授权用 Computer Use 在公开 PDF 上按 Alt+Q。保留原有剪贴板作基准，未预先写入标记。只读检查发现共 8 种格式，含 HTML、Unicode、Chromium 自定义 MIME 数据、来源 RFH 标识和来源 URL、区域设置、ANSI 和 OEM。之前的白名单缺少两种 Chromium 来源格式。

| 操作 | 实际结果 | 取词耗时 |
| --- | --- | ---: |
| [单栏](../../fixtures/Glosel-P02.pdf)双击末词 GloselBravo | 零范围，经 `EdgePdfNoRangeCopy` 命中本地词典「第二行完整选词匹配」 | 130 ms |
| 单栏从第二行末尾反向选到第一行开头 | 回显 GloselAlpha、GloselBravo，保留换行 | 102 ms |
| [双栏](../../fixtures/Glosel-P02-columns.pdf)右栏反向选两行 | 只回显 GloselCharlie、GloselDelta 两行 | 68 ms |
| 双栏左栏正向选到第二行倒数第二个字符 | 回显 GloselAlpha、GloselBrav 两行，未补末尾 o | 63 ms |

首项使用隔离常驻版的 Edge 专用规则，关闭复制外发。其余三项用 `--copy-edge-pdf` 离线回显，来源均为 `EdgePdfCopy`。四次均有恢复记录，独立探针每次都确认原 8 项格式编号、顺序、大小及所有字节一致。未联网翻译，未改个人规则。耗时取自各次取词日志，不包含弹窗展示。此组未验证历史记录、云同步或所有者还原。无应用规则时的结果见[默认配置单次查词](#edge-pdf-默认配置单次查词)。

**只读比对方法**　取得本轮授权后，在 Windows 项目根目录运行以下命令。默认只在内存中核对当前可备份格式，遇到不支持的内容停止，不写入剪贴板，不打印数据。

```powershell
cargo test --locked --offline -p glosel-platform --lib copy::snapshot::probe::compare_desktop_snapshot -- --ignored --exact --nocapture
```

如已获准验证一次真实取词，可先在独立 PowerShell 会话设置 `$env:GLOSEL_VERIFY_RESTORE='1'` 再运行上面的命令。看到 `READY` 后 60 秒内在公开样例触发一次已授权的受限复制。探针发现序号变化后等待 1.5 秒，再核对格式及字节。需同时检查结果窗口、恢复日志和 `PASS`。超时、数据不一致或发生其他复制时，不能据此认定恢复成功。测试后关闭该会话。

本轮非交互窗口站专项仍因系统错误 5 停在创建阶段，未在交互桌面执行替换剪贴板的合成写入测试。常规回归另以私有内存核对二进制数据，并模拟多格式发布中序号递增和加锁前竞争写入。

#### Edge PDF 末词与跨行单次授权

2026-12-17，Edge 159.0.4402.55 独立访客目录，离线便携版、无 Edge 规则、关闭按规则复制，使用 `--measure-phase2` 观察弹窗。以下是本轮开发版（SHA-256 前缀 `7F7BA3A9BAC0`）的实测。只读探针 `selection_probe no_range --compare` 和 `selection_probe ambiguous --compare` 各对同一高亮读取两次，核对区域及范围特征。双读一致不能证明 UIA 给出的文字正确。

| 公开样例与操作 | 只读结果 | Alt+Q |
| --- | --- | --- |
| [单栏](../../fixtures/Glosel-P02.pdf)双击首词 GloselAlpha | 显示图标，来源 ParentDocument | 本地词典显示「第一行完整选词匹配」 |
| 单栏双击末词 GloselBravo、[双栏](../../fixtures/Glosel-P02-columns.pdf)双击右下 GloselDelta | 两次均在短暂等待后仍无范围，区域一致 | 2 次提供单次确认 |
| 单栏反向拖选末词、正向及反向跨行 | 有范围但边界不可靠，特征一致。正向高亮缺末尾 o，反向缺首字母 G | 3 次提供单次确认 |
| 双栏左侧正向及右侧反向跨行 | 有范围但边界不可靠，特征一致。左侧高亮缺末尾 o，右侧两行完整 | 2 次提供单次确认 |

7 次异常选区都按 Esc 取消，无复制、无查库。8 次热键弹窗均保持焦点。剪贴板含不支持的格式，本轮未替换内容，首尾序号不变。**桌面只验证到提示、取消与可信首词命中**。稳定零范围无法仅靠 UIA 获得文本，未证明现场存在短暂零范围恢复。后续按规则复制见上方[多格式恢复](#edge-pdf-多格式剪贴板恢复)。后续已完成[默认配置单次查词](#edge-pdf-默认配置单次查词)。

补充重读前的受保护控件和取消检查后，使用 Release `445AFD077709` 复测。双击单栏末词仍返回零范围。将反向拖选扩大到第一行起点左侧后，两行完整高亮，探针返回 `ambiguous` 且两次特征一致。这两次热键都显示单次确认，按 Esc 取消。单击首词取消选区后，热键返回 `caret` 并显示「未选中文字」，没有授权按钮、复制或查库。

离线回归 `c05_pdf_once_requires_a_click_and_never_falls_through_to_translation` 使用内存剪贴板、临时 SQLite 和回环服务。覆盖零范围、错位末词和跨行短语，核对点击前不复制、重复点击不生效、原文保留、命中与未命中、竞争写入、拒绝不安全备份、恢复失败及零外发。`c05_once_checks_range_kind_text_and_geometry` 另核对同长度改选、坐标或范围状态变化均不能沿用上次确认。

#### Edge PDF 零范围的单次确认

2026-12-17 在 Edge 159.0.4402.55 用 Computer Use 验证[单栏样例](../../fixtures/Glosel-P02.pdf)，离线常驻版关闭按规则复制，无 Edge 应用规则。双击末词，预览没有复制。按 Alt+Q 后显示「仅本次复制查词」，焦点保留，未查库。`selection_probe no_range --compare` 以两次独立只读调用确认零范围及相同的区域标识，焦点和剪贴板序号稳定。按 Esc 取消，再双击首词显示图标，热键正常查询本地词典一次。反向拖选末词时也曾得到一个不可信范围，此情形仍拒绝单次授权。

同日获专项授权后，用 `1af7fb2` 的 release 程序复验。普通常驻模式验证到确认提示。为单独观察弹窗，后续在隔离便携配置中启用 `GLOSEL_PERF=1` 和 `--measure-phase2`，仍关闭按规则复制、无 Edge 规则、仅查本地。Computer Use 尝试点击时会先激活弹窗，导致提示关闭，未发出复制。实际确认由用户手动点击。

- **取词与焦点**　单栏末词 `GloselBravo` 高亮时，两次独立确认各触发一次定向复制、一次恢复和一次本地词典命中。日志均为 `mouse_activate activate=false`、`focus_unchanged=true` 和 `EdgePdfNoRangeCopy`，取词耗时分别为 55 ms 和 41 ms。用户与助手均看到「第二行完整选词匹配」。再次双击末词按 Alt+Q 仍需确认，按 Esc 后没有新增复制或查库。
- **剪贴板**　只读预检发现原剪贴板无法安全备份。经用户另行授权，先用记事本复制公开标记 `GLOSEL-P02-TEST-42`，恢复基准为此标记。首次确认时，独立只读探针在内存中比对复制前与序号变化 1.5 秒后的数据，四种受支持格式及其字节全部相同。第二次确认和取消复测后，退出 Glosel，再次只读核对仍有四种格式且文本等于标记。探针未输出剪贴板内容。本次只验证该纯文本样例，未验证其他格式、历史记录或云同步。

离线 `cargo test --workspace c05_` 覆盖点击后的一次性授权、重复或过期点击、换窗、路径或区域变化、显式禁止规则、剪贴板竞争、恢复失败和查库命中或未命中。内存剪贴板联测中，本地命中和未命中各复制并恢复一次，回环翻译请求为零。

离线回归 `c05_cancel_during_edit_bounds_prevents_dispatch` 模拟经典 Edit 返回相同的选区边界，但在等待期间取消请求。发送前取消时未执行复制，序号与原数据不变。恢复后的复核期间取消时已恢复一次，不再交付选区。此测试使用内存剪贴板，不验证实际 Windows 消息或格式恢复。

本机尝试 `cargo test --locked --offline -p glosel-platform --lib copy::snapshot::station::isolated_clipboard -- --ignored --exact --nocapture`。沙箱内和沙箱外均在新建非交互窗口站时收到系统错误 5，未访问剪贴板。该结果只说明未能建立隔离环境。交互桌面专项需按[受限复制约定](../safe-copy.md)另行授权，不能作为自动回退。

#### 2026-12-16　真实剪贴板与快捷键

**本机通过。** 获用户明确授权后，助手用 Computer Use 在上述 Windows 11 单屏 125% 环境操作。基于 `ea7da8c`，另加本节的联测。release 程序 SHA-256 为 `3FB10EE0755F71C25F0160E02F8187C4E40E485414DC3BA39CCA20516DD85E3D`。记事本先复制 18 字符公开标记。三份独立便携配置分别只允许一个应用的完整路径，`--check-config` 均为离线、外发规则 0。用 [--copy-* 专项](../safe-copy.md)加 `--check` 在本地回显，不查询在线翻译。

| Alt + Q 目标 | 触发 | 复制并恢复 | UIA 直接读取 | 空选区 | 成功取词的耗时，按操作顺序，单位 ms |
| --- | ---: | ---: | ---: | ---: | --- |
| Edge 159.0.4402.55 [单栏](../../fixtures/Glosel-P02.pdf) | 7 | 5 | 1 | 1 | 81.9、62.3、60.0、58.5、66.0、32.8 |
| 同版本 [双栏](../../fixtures/Glosel-P02-columns.pdf) | 5 | 4 | 0 | 1 | 85.4、62.4、64.4、53.7 |
| VS Code 1.150.0 [纯文本](../../fixtures/Glosel-P02.txt) | 5 | 4 | 0 | 1 | 123.2、90.9、84.7、85.3 |
| 自建经典 Edit 两行 | 1 | 1 | 0 | 0 | 42.6 |

耗时取平台 `total_us`，不含排队或界面绘制。18 次均记录到焦点未变，14 次复制均记录到 `restored`。PDF 两组结束后、VS Code 结束后、经典 Edit 结束后分别在记事本粘贴，均为原标记，随即撤销临时粘贴。该标记已替换实测前的剪贴板内容。

- Edge 使用关闭同步的访客窗口。单栏末词和双栏右下末词均为 `EdgePdfNoRangeCopy`，只允许本地使用。单栏首词为 `ParentDocument`。其余七次为 `EdgePdfCopy`。单栏第二行前十字符回显 GloselBrav，跨行部分选择也未补齐末字母。第一次反向拖选少高亮首字母，回显同样从小写 l 开始，扩大范围后两行完整。两次部分选区日志分类为 other，按屏幕高亮与回显核对。双栏左侧部分和完整两行、右侧完整两行均未串栏。两次清空选区未复用旧文。单栏退出标记后出现两条 GPUI 移动和缩放回调 `window not found`，见[既有记录](../archive/phase-3/phase-3-performance.md)，后续[退出复测](#c12查词后退出)已覆盖这一现象。
- VS Code 受限模式，使用独立用户目录和扩展目录，仅临时绑定有选区条件的 F24，未启用读屏优化。首词、次词、两行全选均匹配。单击后状态栏仍为 24 字符选中，再次返回两行。按左箭头确认为插入点后，热键未取得新内容，742.1 ms 提示空选区，没有返回整行。普通启动的默认只读限制仍见 C02。
- 经典 Edit 的 `classic_edit_hotkey` 只收到一次 WM_COPY，两行内容、选区、焦点和标记均通过断言。此项使用真实 Alt + Q，下方回环联测单独运行。

#### 平台专项与本机回环

按[剪贴板专项](../archive/phase-0/clipboard-safety.md)和[经典 Edit 专项](../archive/phase-0/classic-edit.md)运行调试构建。多格式、并发及超时分组验证，未逐应用注入所有故障。

| 专项 | 实测结果 |
| --- | --- |
| `guarded_desktop` | Unicode、HTML、RTF 同时恢复，文本和两种富文本有效字节匹配，8.287 ms。DIB、文件列表和未知格式均跳过且序号不变。同窗和另一窗口新写入均保留。锁占用 84 ms 后返回不可用，最终恢复标记 |
| `notepad_rewrite` | 记事本在临时写入后再次复制，测试进程拒绝过期恢复，保留新序号、所有者和内容 |
| `native_selection` | 14 项只读对照通过，含受保护控件、未授权程序和取消，均未发出 WM_COPY |
| `classic_edit_copy` | 首次等待 60 秒未获得前台，复制前退出。重跑 9 次均只复制一次且恢复。覆盖中英文、两行、空白、失焦、同框改选、发送后取消、300 ms 延迟及再次取词 |
| `classic_edit_late` | 故意延迟 1300 ms。返回恢复未确认错误并丢弃结果，随后控件写入同一标记，核对所有者证明未恢复。下一次取词及恢复正常。此项验证错误返回，未目视验证系统托盘通知 |

新增[桌面与回环联测](../../crates/glosel/src/desktop/work/upload.rs)。同一回环端点先接受一次获准的合成请求。真实 Edit 禁用复制的热键和开启复制后的图标预览均返回不支持，未排队查库。允许本地复制的热键取得两行 `EditCopy`，模拟未命中后返回 `CopyLocalOnly`，回环请求 0。平台窗口核实三步共一次 WM_COPY，选区与剪贴板均恢复。应用层直接投递触发事件，真实窗口、UIA 和剪贴板参与。VS Code 和 Edge 的服务请求计数由[内存与回环对照](../archive/phase-3/phase-3-compatibility.md#p3-15-受限复制离线对照)覆盖。

复测前先准备两个终端和命令，按[受限复制约定](../safe-copy.md)另存重要数据并获得授权。在记事本只复制 `GLOSEL-P02-TEST-42`，之后不要复制命令。在第一终端运行 `classic_edit_hotkey`，按需激活 Glosel UIA。看到 READY 后，将第二终端的 `GLOSEL_C05_EDIT` 设为本次 Cargo 输出的样例程序绝对路径。第二终端提示 READY 后 10 秒内切回 Glosel UIA，保留底部两行高亮，**不要再按 Alt + Q**。两边均须通过。

```powershell
# 第一终端
cargo test --locked --offline -p glosel-platform --test native_selection classic_edit_hotkey -- --ignored --exact --nocapture
# 第二终端，路径随构建变化
$env:GLOSEL_C05_EDIT = (Resolve-Path 'target/debug/build/glosel-platform/<构建编号>/out/native_selection-<构建编号>.exe').Path
cargo test --locked --offline -p glosel --bin glosel desktop::work::upload::c05_desktop_edit_local_only -- --ignored --exact --nocapture
```

## C06　弹窗交互

2026-12-16，Windows 11 单屏 125%，基于 `f394ac8`。前三项使用[窗口专项](../../crates/glosel/src/desktop/popup_check.rs)，测试程序 SHA-256 前缀为 `178581E19384`。最后两项使用下文 C12 修复版 Release。拖动、复制和滚动由 Computer Use 操作。

| 步骤 | 观察结果 |
| --- | --- |
| 四角复用同一窗口，浅色 16 和深色 20，分别显示单词、短语、长文和带 Google 标识的模拟长文 | 32/32 通过。窗口在工作区内，滚动范围与内容匹配，同进程参照窗口保持前台 |
| 将短句标题向右拖动，等正文依次变为长文、四行和短句 | 三次排版都保持拖动后的位置。滚动范围从 100 变为 0，最终短句无残留滚动范围 |
| 仅用本机 HTTP 回环生成两行译文，在正文内从首行末尾反向拖到首字，复制选区。单击第二行取消选区，再复制全文 | 两次均显示「已复制」。粘贴到空白记事本，第一次只有首行「按自己的节奏阅读。📖」，第二次另起一行包含「这是一支笔。」。均未带标题、机器翻译字样或 Google 标识 |
| 长文内下滚至末段，再上滚至首段，随后滚动记事本 | 标题和复制按钮固定，内部滚动不关闭。工具激活过弹窗，回到记事本时记录为 `switch`，不计为外部滚轮 |
| 独立重开，保持记事本前台，不操作弹窗，直接在窗外滚动 | 弹窗关闭，日志为 `reason="wheel"`、`focus_unchanged=true` |

Computer Use 操作弹窗时会激活目标窗口，拖动日志出现 `by_click=false` 和 `focus_unchanged=false`。物理鼠标拖动时的焦点、其他缩放和异 DPI 跨屏仍待复核。

### C06　拖入留白后松手

在 `--check-window` 的第二行从表情右侧向左拖，落在首字上可选中整行，落在左侧留白时两次都没有高亮，按钮显示「复制全文」。旧版只监听正文内的移动，松手时直接清除起点。现从正文内起选，在弹窗内跟踪拖动，并用松手位置重新计算终点。

同日用新版 Release（SHA-256 前缀 `D8EC7245B96C`）重复同一组操作，左侧留白 2/2 选中第二行，首字和右侧留白各 1/1。滚到底再返回，选区保留。对自动折行的第二行向左拖到留白，只高亮该视觉行。用下方回环专项（测试程序 SHA-256 前缀 `D4E8B1E57096`）复测，在左侧留白松手后粘贴仅含带表情的首行，单击取消后粘贴得到完整两行。

逐条运行。最后一条会在点击复制按钮后覆盖系统剪贴板，须先另存重要内容并获得授权。仅粘贴到临时空白文档，核对后撤销。

```powershell
cargo test --locked --offline -p glosel --bin glosel desktop::popup_check::c06_corners_reuse_one_popup_for_each_layout_and_font -- --ignored --exact --nocapture
cargo test --locked --offline -p glosel --bin glosel desktop::popup_check::drag_before_async_resize -- --ignored --exact --nocapture
./target/release/glosel.exe --check-window
cargo test --locked --offline -p glosel --bin glosel desktop::popup_check::copy_loopback_result_on_desktop -- --ignored --exact --nocapture
```

## C08　托盘菜单与退出

2026-12-16，Windows 11 单屏 125%，Release `2273204`（SHA-256 前缀 `D8EC7245B96C`）。在独立目录放置空的 `glosel.portable` 和离线配置，关闭划词图标、模拟复制和在线服务，生词本快捷键未绑定。`--check-config` 通过，开启 `GLOSEL_PERF=1` 后无参启动。用户操作系统托盘，Computer Use 核对应用窗口，另查测试配置、日志及进程结果。

| 操作 | 结果 |
| --- | --- |
| 再次无参启动同一程序 | 第二进程提示先从托盘退出并以 1 结束，原进程仍响应 |
| 两次左击，再从右键菜单选「生词本」 | 日志出现三次 `notebook`。用户确认仅一个生词本窗口，复查窗口编号相同 |
| 右键选「设置」「关于 Glosel」 | 用户确认菜单六项，三个窗口各一个。Computer Use 观察一致，未检查更新 |
| 右键切换「启用划词图标」两次 | 独立配置中 `icon.enabled` 依次为 false、true、false。模拟复制仍关闭，服务仍为离线 |
| 右键选「启动 VS Code（读屏优化）」 | 用户确认启动，编辑器窗口数从 0 变为 1。仅核实启动，选区兼容性见上方 C02 |
| 保持三个 Glosel 窗口打开，右键选「退出」 | 用户确认图标和三个窗口消失，复查无 Glosel 窗口。退出码 0，标准错误为空，退出标记后无窗口错误 |

退出后依次运行以下专项，均通过。第一项确认 Alt + Q、Ctrl + Shift + 8 当前可用。第二项另行创建和释放三次托盘，每轮验证两组热键占用与释放。主实例只绑定 Alt + Q。

```powershell
cargo test --locked --offline -p glosel-platform --lib desktop::tests::hotkeys_released_on_desktop -- --ignored --exact --nocapture
cargo test --locked --offline -p glosel-platform --lib desktop::tests::c08_tray_drop_releases_both_hotkeys_before_restart -- --ignored --exact --nocapture
```

便携版不管理登录项。本轮未修改登录项或注销账户。后续[Windows 10 用户手测](phase-3-distribution.md#c19-登录项归属与便携数据隔离)已验证非便携版登录开关、同名异路径冲突和环境恢复。仍需分别核对开启和关闭后重新登录 Windows 的启动行为。

## C10　网页翻译

2026-12-16，经授权用下文 C12 修复版 Release 执行一次 `./target/release/glosel.exe --check-google-web`。与[上次首条限流](../archive/phase-3/phase-3-services.md#p3-33-网页限流与翻译回环)分时复测。[固定样例入口](../../crates/glosel/src/desktop.rs)只依次发送[公开英日样例](../../fixtures/Glosel-P032.txt)，不读取选区或剪贴板。请求禁用重试和重定向，任一失败即停。

| 顺序 | 识别语种 | 译文包含中文 | 请求耗时 |
| --- | --- | --- | ---: |
| 1 | 英语 | 是 | 341 ms |
| 2 | 日语 | 是 | 558 ms |

进程退出码 0。仅验证网页服务固定样例的语种和中文字符检查，未评价译文质量或持续可用性。

同日另获桌面授权，用 `2273204` 对应的 Release（SHA-256 前缀 `D8EC7245B96C`）执行 `./target/release/glosel.exe --check-google-web-window`。Computer Use 在记事本选中第一行 22 个字符，排除换行，按一次 Alt + Q。焦点控件取词 21 ms，弹窗初次显示时原焦点保持。从触发到返回限流错误为 628 ms。弹窗显示「Google 网页翻译」、HTTP 429、等待 60 秒和可继续查本地词条及缓存的提示。提示时间不能证明服务端指定了等待时长。

按约定立即停止，未重试、未发桌面日文样例、未切换计费服务。Esc 关闭，进程退出码 0，成功翻译数为 0。本轮共发送三次公开样例请求。限流提示与关闭通过，真实译文弹窗及 Google 标识未验。上方 C06 的成功正文使用本机回环。后续真实常驻查询、Cloud、兼容服务连接和流中取消须另行授权验证。

## C12　查词后退出

2026-12-16，沿用 Windows 11 单屏 125% 环境及已安装的托管 ECDICT。Computer Use 操作记事本[双入口样例](../../fixtures/Glosel-P13.txt)。开启 `GLOSEL_PERF=1`，以 `--measure-latency` 启动隔离便携版，关闭复制和联网。每轮独立启动，四次查词并收到末次结果排版后自动退出。等进程结束后再检查退出码、标准错误和完整日志。

| 版本及操作 | 正常退出 | 选区匹配、命中、排版及焦点检查 | 退出标记后出现窗口错误的进程 |
| --- | ---: | ---: | ---: |
| 修复前，选中 bilingual 后连续按四次 Alt + Q | 5/5 | 20/20 | 3/5 |
| 修复后，同一选区与操作 | 8/8 | 32/32 | 0/8 |
| 修复后，首查或末查点击图标，其余用热键 | 2/2 | 8/8 | 0/2 |

基线为上方 C05 同一程序。首轮准备时 Shift + End 选了含换行的 10 字符，四次查库命中但样例不符，且退出后有两条错误。按 Shift + Left 缩短至 9 字符再开始表中对照。修复版基于 `ba486ab`，SHA-256 为 `23AC444C78B791F06A232F016BB19C412BBCEB6BACC6E759FCB5CEDD9483F736`。混合组先以图标查 actioned 再热键复查三次，下一轮先热键查 actioned 三次再用图标改查 bilingual。

Windows 原生窗口在 GPUI 移除句柄后仍可能触发移动和缩放回调。退出时先关闭会话、收起图标和弹窗、清空正文并停声，窗口由 GPUI 在消息循环退出后统一销毁。基线失败进程各记录两条 `window not found`，与[历史记录](../archive/phase-3/phase-3-performance.md)一致。修复后另跑 `./scripts/measure-phase2.ps1 -Scenario Probe -RunLabel exitverify01`，40 次离线演示复用同一弹窗，创建一次，正常退出。

复测时使用新的 RunLabel。Phase 3 采样现已启用[计时导出脚本](../../scripts/export-phase3-timing.ps1)的 `-RequireCleanExit`，检查唯一退出标记和包括末尾在内的错误日志。单独导出历史数据仍可保留异常样本。以上结果只覆盖进程退出和排版事件，未测屏幕首帧及真实托盘退出。

## 阶段报告

| 阶段 | 记录 |
| --- | --- |
| 发布准备 | [当前进度](phase-3-tasks.md) · [兼容性](../archive/phase-3/phase-3-compatibility.md) · [性能与长期运行](../archive/phase-3/phase-3-performance.md) · [分发](phase-3-distribution.md) · [手动更新](phase-3-releases.md) · [第三方声明核对](phase-3-notices.md) |
| 功能迭代 | [Phase 2 移交](../archive/phase-2/phase-2-acceptance.md) · [弹窗布局](../archive/phase-2/phase-2-layouts.md) · [焦点与取词](../archive/phase-2/phase-2-focus.md) · [发音与朗读](../archive/phase-2/phase-2-voice-sources.md) · [长文驻留](../archive/phase-2/phase-2-retention.md) |
| MVP | [Phase 1 移交](../archive/phase-1/phase-1-acceptance.md) · [应用矩阵](../archive/phase-1/phase-1-tasks.md#p1-72-跨应用桌面验收矩阵) · [查询与空闲资源](../archive/phase-1/phase-1-performance.md) |
| 技术原型 | [Phase 0 总体验收](../archive/phase-0/phase-0-acceptance.md) · [原型记录](../archive/phase-0/phase-0.md) |

准备发布时，按[候选包核验步骤](phase-3-candidate.md)手动启动工作流。它会复算历史数据，构建和检查两种包，仅保留校验报告。

## P3-8.2 用户指南核对

2026-12-16 · 基线 `1253b3c` · [C23](phase-3-tasks.md#验收矩阵) 部分通过。沿用 [P3-8.1 原型及摘要](phase-3-notices.md#本机验收)，本轮只更新仓库文档，未重新打包。

| 核对项 | 证据与范围 |
| --- | --- |
| [首页](../../README.md)、[手册](../user/usage.md)和[变更日志](../../CHANGELOG.md) | 核对开发版本 0.1.0、[分发目录](phase-3-distribution.md)、[手动更新](phase-3-releases.md)、随包声明和不随包提供的词库、音色、模型及凭据。变更条目归入未发布 |
| [安装与恢复](../user/installation.md) | 在 `target/dist` 分别用指南的 PowerShell 示例核对 ZIP 和安装包，两份均与校验文件及归档一致。内存中换成错误摘要时停止。未运行安装器 |
| [配置与隐私](../user/privacy.md) | 在临时目录解压已核对的 ZIP，隔离 `APPDATA`。无配置时检查失败。最小 TOML 在便携及无标记程序副本均显示离线、未授权转交、复制外发规则为零，`portable` 分别为真和假。按[数据源清单](../source-acceptance.md#p3-31-来源与交付清单)核对各操作的外发和费用说明 |
| 便携恢复 | 用[打包测试](../../scripts/build-portable.py)的合成词库和单条 CSV，安装词库、导入收藏并导出 JSON。备份后把测试配置版本改为 99，检查拒绝且原件未改。在另一目录恢复整份备份后，配置和查库通过，收藏仍为 1 条，两次 JSON 逐字节一致 |
| [应用与服务排查](../user/troubleshooting.md) | 对照[桌面矩阵](../archive/phase-3/phase-3-compatibility.md)、[本机与真实服务记录](../archive/phase-3/phase-3-services.md)及[回环测试](../archive/phase-2/phase-2-ai-acceptance.md)。分别标明 Google 网页限流、Cloud 和兼容服务真实账户待验、用户实听范围。本轮未操作桌面、访问公网或使用个人凭据 |

**离线回归**　格式、Clippy、335 项工作区测试、145 组代表用例及 8 项 Python 打包测试通过。30 项专项默认跳过。P3-6.5 和 P3-7.3 未完成的干净账户、双模式切换、真实升级和新版跳转保留原判定。发布前仍需对照最终包、许可和实际开放服务复核 C23。

## 原型与专项记录

以下结果对应各报告记录的历史构建。真实服务、桌面操作或系统剪贴板测试按各专项说明单独运行。

**[Phase 0 总体验收](../archive/phase-0/phase-0-acceptance.md)** 汇总四项原型的结果、版本、限制和 MVP 复测项。用 PowerShell 7.2 及以上运行 `./scripts/check-phase0.ps1`，可离线核对四项归档。该命令不启动桌面程序，不请求在线服务。

**[P0-3 翻译与数据源验收](../source-acceptance.md)** 已验证 ECDICT 本地建库、查询及本机中文语音合成。运行 `./scripts/check-p03.ps1` 可离线复算 1,210 次查询。英文单词查询已接入主程序，Windows 系统朗读已接入，探针可独立检查合成。

**[P0-3.1 默认翻译选型](../archive/phase-0/default-translation.md)** 记录 Cloud 选型及离线模型对照。`./scripts/test-google-translation.ps1` 默认仅测模拟响应，`./scripts/check-p031.ps1` 离线复算独立英译中模型的性能数据。

**[P0-3.2 Google 接入](../archive/phase-0/google-translation.md)** 已接入 Rust 客户端、Windows 普通凭据读取和弹窗。运行 `cargo test --locked --workspace` 离线验证。Cloud 真实授权待测。

**[P0-3.4 同机翻译对照](../archive/phase-0/zotero-comparison.md)** 同一公开句子在 Zotero 的 CNKI 和 Google 均得到中文，Glosel 网页模式返回 429。尚未确定限流原因。

**[P0-3.5 限流定位](../archive/phase-0/translation-diagnosis.md)** 固定美式英语后仍收到 HTTP 429，未提供等待时间。`.\target\release\glosel.exe --check-google-web-en` 仅发送一条公开英文样例并输出脱敏诊断。遇到 429 请停止测试。

**[P0-3.6 服务可用性与降级策略](../archive/phase-0/translation-availability.md)** 限流、拒绝访问或连续故障会暂停新请求。暂停时仍能查本地词典和已有缓存。提示显示本次查询时的剩余等待时间，到期不自动重试。

**[P0-3.7 真实翻译闭环](../archive/phase-0/translation-acceptance.md)** 记事本中英、日选区均成功显示中文。`--check-google-web-window` 仅允许两条公开样例逐条进入网页翻译，默认按 Esc 退出。开启 [A14 计时](../archive/phase-1/phase-1-performance.md#复核与复测)时，Esc 收起并停止查询，启动满 180 秒退出。

**[P0-4 请求调度与性能验收](../archive/phase-0/scheduling-acceptance.md)** 使用模拟引擎验证取消、乱序、超时和回退。运行 `cargo test --locked -p glosel-engine --test scheduling` 可离线复测。构建发布版并关闭其他 Glosel 实例后，运行 `./scripts/measure.ps1` 测量 40 次查询，或用 `./scripts/measure.ps1 -Long` 做约 3 分钟的分轮测量。两者均会在当前桌面显示公开示例并自动退出。

**[P0-1 窗口交互与兼容性验收](../archive/phase-0/window-acceptance.md)** 已覆盖 Windows 11 单屏 125% 下的焦点、拖动、滚动、选字复制和 Esc。Windows 10、其他缩放和异 DPI 双屏仍需实机验证。运行 `./target/release/glosel.exe --check-window` 可打开任务栏可见的交互样例，支持[弹窗交互检查](../archive/phase-1/phase-1-tasks.md#p1-63-弹窗内外事件关闭行为与焦点保持)。按 Esc、外部点击、外部滚动或切窗会退出，最长运行 5 分钟。只有点击复制按钮才会写入剪贴板。

**[P0-2 取词兼容性验收](../archive/phase-0/selection-acceptance.md)已通过 Windows 11 原型验证。** 报告包含应用矩阵、回退限制和[139 条只读回归记录](../archive/phase-0/selection-acceptance.csv)。运行 `./scripts/check-p02.ps1` 可离线核对归档数据。

[取词稳定性验证](../archive/phase-0/selection-stability.md)覆盖连续改选、取消、失焦、迟到结果及剪贴板竞争写入。使用 `--check-uia` 可只读复测 Alt+Q 弹窗。

[PDF 取词兼容性修复](../archive/phase-0/pdf-selection.md)记录了 Chrome 跨行、Edge 末词与跨行边界的实测结果及限制。

[真实应用性能验证](../archive/phase-0/real-app-performance.md)分别记录了 Chrome、Edge、Word、VS Code 和内置 PDF 阅读器的取词耗时、正确性及失败原因。

[取词性能专项](../archive/phase-0/selection-performance.md)记录了只读 UIA、经典 Edit 回退和 Alt+Q 的首次及连续取词耗时，并提供[逐次数据](../archive/phase-0/selection-timings.csv)。真实剪贴板测试需单独运行。

[取词兼容性记录](../archive/phase-0/selection-compatibility.md)包含逐应用实测结果和样例复测命令。[剪贴板安全性专项](../archive/phase-0/clipboard-safety.md)记录多格式恢复、跳过条件与跨进程复制测试。[原型记录](../archive/phase-0/phase-0.md)包含性能基线和未验证项。另见[需求](../requirements.md)、[架构](../architecture.md)和[路线图](../roadmap.md)。
