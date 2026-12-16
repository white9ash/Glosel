# P3-1.2　VS Code 与 Edge PDF 取词边界

2026-12-15 · [基线](phase-3-baseline.md) · [C02 验收矩阵](../../developer/phase-3-tasks.md#验收矩阵) · [使用说明](../../user/usage.md#vs-code-与-edge-pdf-取词)

**C02 部分通过。** VS Code 在受限模式下开启读屏优化后，两词均能逐字读取。默认配置仍可能读空。Edge PDF 单栏首词可读，末词及跨行选区无法可靠确认，继续拒绝提交。不能据此声称对所有 PDF 或编辑器版本兼容。

## VS Code 同配置对照

Windows 11 x86_64 单屏 125%，VS Code 1.150.0。使用同一临时用户目录和[两行文本](../../../fixtures/Glosel-P02.txt)，禁用扩展并保留受限模式。双击第一词，再改选等长的第二词。每次在保持同一选区时，分别用[只读探针](../../../crates/glosel-platform/examples/selection_probe.rs)的 `a --series` 或 `b --series` 比对 11 次。探针仅检查焦点和剪贴板序号是否变化，不读取剪贴板内容。

| 顺序 | 临时设置 | GloselAlpha 匹配 | GloselBravo 匹配 | 桌面结果 |
| --- | --- | ---: | ---: | --- |
| 首轮，英文界面 | `editor.accessibilitySupport = on` | 11/11 | 11/11 | 状态栏显示读屏优化，两词显示图标，首词左击、次词热键均进入查库 |
| 反向对照，中文界面 | 移除该项，使用默认值 | 0/11 | 0/11 | 两次高亮均为 11 字符，探针均返回空。无图标，热键分别给出设置建议，未提交 |
| 复开，中文界面 | 仅恢复该项为 `on` | 11/11 | 11/11 | 两词从焦点控件读取。左击首词、热键查询次词分别在 59.796、53.299 ms 收到本地未命中事件 |

最后两组使用相同 Glosel 进程和中文界面。在这台机器上，保持受限模式即可复现失败和成功。每组为两次独立选词后重复读，不能把 22 次读取解释成 22 个独立选区。公开样例是构造词，未命中词库与无法取词分别计数。

[热键入口](../../../crates/glosel/src/desktop/work.rs)仅在只读模式下，对 VS Code 和 Insiders 的空结果或不支持 UIA 给出设置建议。进程名只用于提示，不能授权复制。保护、拒绝、取消和其他应用保持原处理。Insiders 只做离线测试。Glosel 不修改 VS Code 设置。另见微软的[辅助功能说明](https://code.visualstudio.com/docs/configure/accessibility/accessibility)和[工作区信任说明](https://code.visualstudio.com/docs/editing/workspaces/workspace-trust)。

## Edge PDF

Edge 159.0.4402.55。按[原型记录](../phase-0/pdf-selection.md)核对屏幕高亮、热键反馈和提交事件。

| [单栏](../../../fixtures/Glosel-P02.pdf)与[双栏](../../../fixtures/Glosel-P02-columns.pdf)操作 | 观察与处理 |
| --- | --- |
| 单栏双击首词 | 父文档提供选区，探针 11/11 匹配。Alt + Q 查库未命中，结束事件 49.419 ms |
| 保留首词提示再双击末词 | 高亮存在，无法确认范围，无图标，热键未提交 |
| 单栏正向拖选至第二行倒数第二字母 | 屏幕末尾的 o 未高亮，辅助功能选区却包含 o。拒绝提交 |
| 双栏左侧正向拖选两行、右侧反向拖选部分两行 | 右侧两行在辅助功能选区中被空格连接。两次均未显示图标，热键均未提交 |

[平台层](../../../crates/glosel-platform/src/selection.rs)对已识别的 Edge PDF 单范围非空选区检查全部矩形的垂直交集，不依赖 ASCII 空格或前两块的排列。缺少有效矩形时停止。分行、零范围或正文内部换行仍按不可靠 PDF 处理，受限复制仍须单独授权。本轮关闭复制，未验证专用回退。矩形不能证明全部字符正确，例如同一水平线的跨栏仍需额外样例。

## 证据范围

基于 `bbeba60` 加本次改动。开发助手经授权使用 Computer Use，Glosel 使用隔离的离线交互验收入口，未更改个人配置、信任状态或登录项。两组主程序均已通过验收窗口退出。没有用户手测、真实剪贴板写入或在线翻译。

| Release 文件 | SHA-256 |
| --- | --- |
| 首轮 VS Code 和 Edge | `B9E6F6669AB685AD071AC9F091DC522E93A2823AC77A8DA4104A0F93842D7F7A` |
| 提示补入具体设置名后的中文对照 | `84596268737BBEDB42C8EF33A18EE787FAC1B3E470DBE4408D1CC5D7C986D79E` |
| 两轮共用的只读探针 | `39C08AC2064B9FE90235662105DBCF41EE7A88FB15D394686739424DA9048FBB` |

离线回归用 `cargo test --offline --locked --workspace c02_` 核对多矩形、反向顺序、无效坐标、编辑器空返回、保护错误与旧结果迟到。格式、Clippy、297 项工作区测试通过，25 项专项默认跳过。
