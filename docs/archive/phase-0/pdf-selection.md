# P0-2.6　PDF 取词兼容性修复

2026-12-13 · Windows 11 x86_64 构建 26300 · Chrome 158.0.8127.108 · Edge 159.0.4402.55 · Rust 1.100.1

**Chrome 无需另开选项。Edge 需要显式授权才能处理不可靠的选区。** 默认只用 UIA，Edge 无法确认选区时提示重新选取或换阅读器。原型只在本地回显。以下为助手经授权操作真实桌面的结果，用户未另做独立复测。[修复前基线](real-app-performance.md)和[本轮逐次记录](pdf-selection-timings.csv)分开保存。

## 观察与处理

- Chrome 单栏跨行时仅返回一个范围，词间存在 `CR LF LF`，排除了多个范围拼接引入空行的可能。只在焦点文档属于 Chrome 框架且原始祖先依次符合嵌入对象、RootWebArea 和 plugin 时，将正文内部独立的这一组分隔符改为 `CR LF`。保留首尾、连续的普通空行和更长的换行序列。未按标题、扩展名或样例词匹配。其他 PDF 中若有意使用同一混合序列，仍可能被折叠。
- Edge 双击末词时，文档和页内两个文本节点都报告零个范围。首词仍可由直接上级文档读取。正向拖选还会出现末字母未高亮、UIA 却多读一字的问题。双栏反向拖选时，UIA 用单个空格连接两个词，选区矩形显示两行垂直分离。
- [平台层](../../../crates/glosel-platform/src/selection.rs)核对焦点分组、文档和嵌入对象的结构。对零范围、正文内部换行，或单个范围含空格且前两个矩形上下分离的 Edge PDF 选区，返回 `PdfUnavailable`。因此以前能读对的部分跨行选区在默认模式下也会被拒绝。只读探针按 `pdf_unavailable` 报告失败。不会读取选区外文字来补字，也不会把普通空格替换成换行。
- [定向复制](../../../crates/glosel-platform/src/copy/native.rs)仅在启用专用参数、失败类型匹配、前台进程为 msedge.exe 且窗口类匹配时执行。最多等待 600 ms 让组合键松开。发送前复核请求、焦点、保护属性、文档结构、范围及剪贴板序号。使用 WM_APPCOMMAND 和 APPCOMMAND_COPY，沿用原有备份、来源检查和条件恢复流程。恢复后复核请求和选区。不发送全局 Ctrl+C。仅扩展已有 windows-sys 的 Com 和 SystemServices 功能，用于读取矩形和取得命令常量。

## 桌面验证

Chrome 使用 release 只读探针。每组独立启动，首次后再读同一选区 10 次。耗时为本地取词时间，不含渲染。55 次前台焦点和剪贴板序号均稳定。

| 样例 | 匹配 | 首次 ms | 后 10 次中位数 ms |
| --- | ---: | ---: | ---: |
| 单栏跨行 | 11/11 | 23.39 | 4.27 |
| 双栏左侧跨行 | 11/11 | 24.37 | 4.71 |
| 双栏右侧跨行 | 11/11 | 22.45 | 4.31 |
| 双栏右侧末词 | 11/11 | 24.74 | 3.18 |
| HTML 正文跨行 | 11/11 | 29.71 | 3.61 |

Edge 使用 release 验证模式实际按 Alt+Q，按屏幕高亮核对弹窗。下表取单栏组、最终双栏组及网页对照。每行仅一次，不能推算成功率分布。

| 操作 | 结果 | 取词来源 | ms |
| --- | --- | --- | ---: |
| 单栏双击末词 | GloselBravo | EdgePdfCopy | 67.97 |
| 改选首词 | GloselAlpha | ParentDocument | 28.01 |
| 单击取消选区 | 未选中文字，未提交 | 无复制 | 15.71 |
| 正向拖选，末字母未高亮 | 第二行止于 GloselBrav | EdgePdfCopy | 80.67 |
| 反向完整拖选 | 两行完整 | EdgePdfCopy | 79.24 |
| 双栏右侧两行 | 两行完整 | EdgePdfCopy | 86.42 |
| 双击左栏末词 | GloselBravo | EdgePdfCopy | 84.67 |
| 右栏正向拖选，末字母未高亮 | 第二行止于 GloselDelt | EdgePdfCopy | 76.38 |
| 双栏左侧两行 | 两行完整 | EdgePdfCopy | 77.25 |
| 双击右栏末词 | GloselDelta | EdgePdfCopy | 83.41 |
| HTML 正文两行 | 两行完整 | Focused | 24.18 |
| HTML 多行框无选区 | 未选中文字，未提交 | 无复制 | 13.78 |

CSV 的 c26 前缀为 Chrome。Edge 的 single26 为单栏，columns26 为修正几何判断前的双栏，后两项 other 均因分隔符变成空格而失败。colfix26 记录修正后两栏复测及网页对照，final26 记录加强父节点复核和松键等待后的五项双栏复测。final26 的 right_missing_last 在弹窗预设分类中为 other，仅按高亮和弹窗目视核对。未将其记为完整词匹配。Edge 日志没有输出独立的焦点稳定布尔值，CSV 对应列留空。

四轮共 18 次快捷键操作，其中 12 次走 EdgePdfCopy，12 次有恢复记录。另有一次独立开发版单栏命令试验通过，未计入快捷键统计。最后退出后在记事本粘贴一次，仍为授权的 18 字符标记，临时粘贴与新增行已撤销。没有逐次人工粘贴或核对系统历史。相同右栏完整选区在只读模式下返回 pdf_unavailable，剪贴板序号未变。

## 复测

先另存重要剪贴板数据。测试样例可能进入系统历史和同步。使用[单栏 PDF](../../../fixtures/Glosel-P02.pdf)、[双栏 PDF](../../../fixtures/Glosel-P02-columns.pdf)和[普通网页](../../../fixtures/Glosel-P02.html)。

```powershell
cargo build --locked --release -p glosel-platform --example selection_probe
cargo build --locked --release -p glosel
.\target\release\examples\selection_probe.exe lines --series --wait
```

1. 运行探针后五秒内切回 Chrome 并拖选完整两行。左栏用 lines，右栏用 right，右栏末词用 d。默认只读探针要求字面匹配，忽略换行编码与尾部换行。
2. 在记事本单独复制 `GLOSEL-P02-TEST-42`，不含换行。运行 `.\target\release\glosel.exe --copy-edge-pdf --check`。用 Edge 逐次双击、拖选、取消选择，每次按 Alt+Q，核对上表与日志。按 Esc 退出，验证模式约 90 秒后也会自动退出。最后在记事本粘贴核对。
3. 无参数运行时复测 Edge。遇到无法确认的 PDF 选区应提示失败，不能显示旧数据或启动复制。详见[安全说明](../../safe-copy.md)。

## 限制

离线测试覆盖混合换行、Unicode、空白、行矩形判断、参数互斥及专用回退准入。两款浏览器的内部控件结构可能随版本变化。零范围不能证明选区未在同页变化，同进程并发复制也不能完全区分。矩形检查仅覆盖当前样例观察到的前两段位置。未验证 Windows 10、独立阅读器、扫描件、跨页、复杂排版、受限复制文档或自动断词修复。本轮 Edge 实测使用带样例检查的模式，未对任意剪贴板内容运行。
