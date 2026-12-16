# P3-1.4　取词环境与权限矩阵

2026-12-15 · [C04 验收矩阵](../../developer/phase-3-tasks.md#验收矩阵) · [五类应用基线](phase-3-baseline.md#五类应用对照) · [权限回归](../../../crates/glosel/src/desktop/work/permissions.rs)

**C04 部分通过，P3-1.4 仍在进行。** Windows 11 单屏 125% 下，五类应用仅排除图标时均可用 Alt + Q 查询。按完整路径拒绝取词后，五类应用都先于选区读取停止。更换系统、显示器或缩放后仍需复测。

## Windows 11 单屏 125%

Windows 11 26H2 x86_64，Build 26300.10251，120 DPI。源码 `03d7f20`，Release SHA-256 为 `AC38F776A21452FB049BB7657C615591F1CF50B583EBFCA213778DA8105F7F9F`。沿用[离线验收配置及精简词库](phase-3-baseline.md#构建和隔离)，按组隔离 APPDATA。经授权使用 Computer Use，未操作真实剪贴板、登录项或在线翻译。以下是桌面验证，未包含用户手测。

先双击公开样例，等待至少 640 ms，再按 Alt + Q。排除组仅把程序文件名放进 `icon.excluded_apps`。拒绝组移除图标排除，按当前进程完整路径分别设置 `[[apps]]` 的 `selection='deny'`。记事本安装路径含包版本，升级后复测需重新核对。VS Code 保持受限模式、禁用扩展，临时开启[读屏优化](phase-3-selection.md#vs-code-同配置对照)。

| 应用 | 排除组 / 拒绝组选区 | 图标排除时的热键来源 | 排除组热键结果及结束耗时 | 拒绝组 | 两组提示或结果焦点 |
| --- | --- | --- | --- | --- | --- |
| 记事本 11.2609.11.0 | [bilingual / actioned](../../../fixtures/Glosel-P13.txt) | Focused | 命中，58.309 ms | 已拒绝 | 保持 |
| Word 16.0.20326.20440，文档 100% | [bilingual / actioned](../../../fixtures/Glosel-P13.txt) | Focused | 命中，50.795 ms | 已拒绝 | 保持 |
| Chrome 158.0.8127.108 | [正文第二词 / 首词](../../../fixtures/Glosel-P02.html) | Focused | 未命中，27.539 ms | 已拒绝 | 保持 |
| VS Code 1.150.0 | [第二词 / 首词](../../../fixtures/Glosel-P02.txt) | Focused | 未命中，66.864 ms | 已拒绝 | 保持 |
| Edge 159.0.4402.55，内置 PDF | [首词 / 首词](../../../fixtures/Glosel-P02.pdf) | ParentDocument | 未命中，68.898 ms | 已拒绝 | 保持 |

两组都无图标。排除组仅有 5 次热键读取及 5 次本地解析。未命中的三个样例使用构造词。拒绝组 5 次热键均提示应用禁用或无法确认身份，未出现预览或热键计时，也未进入解析。普通配置下图标点击和快捷键的结果见[基线记录](phase-3-baseline.csv)、[编辑器与 PDF 对照](phase-3-selection.md)和 [Word 复测](phase-3-word.md)，各自使用的版本单列。

### 普通、空白和受保护控件

Chrome 独立临时配置打开[本地 HTML](../../../fixtures/Glosel-P02.html)。在未配置排除或拒绝的情况下，依次操作预置控件，未修改样例文件。

| 操作 | 图标 | Alt + Q | 本地解析次数 |
| --- | --- | --- | ---: |
| 双击 Text 的预置首词，左击图标，再按热键 | 未命中，73.430 ms | 未命中，19.636 ms | 2 |
| 双击 Masked sample 中的预置遮罩样例 | 未出现 | 受保护的输入框或权限未知 | 0 |
| 重新双击 Text，再按空格替换，双击选中该空格 | 编辑时旧图标消失，空格无图标 | 未选中文字 | 0 |

用 `GLOSEL_PERF=1` 对照 `preview_timing`、`timing`、`resolve`、`terminal`、`window` 事件。普通组依次有 5、3、2、2、4 条，预览计时含一次图标点击复核。普通组和两种规则组共 14 次 `window` 均为 `focus_unchanged=true`。仅核对 Glosel 事件，未抓取系统流量。

离线回归用 `cargo test --offline --locked --workspace c04_`，模拟五个程序名和包含空格的完整路径，分别检查两入口的读取次数、图标截止时间和查询队列。空串、混合空白及保护错误均不入队。格式、Clippy、工作区 301 项测试通过，25 项专项默认跳过。

## 缺测组合

| 环境 | 五类应用的双入口、权限与焦点 | 复测条件 |
| --- | --- | --- |
| Windows 11 单屏 125% | 上表范围已测，受保护控件仅测 Chrome 样例 | 其余可用的受保护控件和物理鼠标交互另记 |
| Windows 11 单屏其他缩放 | 未测 | 建议先补 100%、150% |
| Windows 10 22H2 单屏 | 未测 | 建议先补 100%、125%、150% |
| Windows 10 22H2、Windows 11 异 DPI 双屏 | 均未测 | 两屏各做一次，再把源窗口移至另一屏重试 |

复测沿用相同公开样例，分开记录普通、仅排除图标、拒绝取词三种规则。每组记录应用版本、系统缩放、取词来源、图标和热键结果、焦点及构建摘要。文档缩放不能代替系统缩放。

## P3-1.5 受限复制离线对照

2026-12-15，C05 部分通过。同一 Windows 11 环境，基于 `1452f1b` 加本轮测试。使用内存剪贴板、公开构造词及仅监听本机的[模拟服务](../../../crates/glosel/src/desktop/loopback.rs)。未操作系统剪贴板，未访问真实翻译服务。按[复测约定](../../safe-copy.md)使用可丢弃多格式剪贴板的桌面验证仍待单独授权。

[应用层计数测试](../../../crates/glosel/src/desktop/work/upload.rs)对 VS Code、经典 Edit、Edge PDF 分别模拟 UIA 回退条件。复制与外发权限都开启，网页和 Cloud 各用本地替身。每组先确认正常未命中能触发一次回环请求，再注入四种错误。下表为每种情况在六组中的单次期望和实测值。

| 模拟结果 | 尝试复制 | 尝试恢复 | 查询入队 | 回环请求 | 反馈 |
| --- | ---: | ---: | ---: | ---: | --- |
| 有效选区、恢复成功、未命中 | 1 | 1 | 1 | 1 | 收到模拟译文 |
| 超时且未观察到写入 | 1 | 0 | 0 | 0 | 空选区 |
| 返回旧文本且序号未变 | 1 | 0 | 0 | 0 | 取词失败 |
| 可归属的新写入，文本读取失败 | 1 | 1 | 0 | 0 | 取词失败 |
| 可归属的新写入，文本仅含空白 | 1 | 1 | 0 | 0 | 空选区 |

6 个成功对照与 24 个异常组合符合预期。未观察到写入和已发出但无法确认恢复分开处理。后者丢弃结果并提示检查剪贴板。[清理测试](../../../crates/glosel/src/desktop/work/cleanup.rs)覆盖关闭、切窗、改选和请求超时后的恢复告警。[平台策略测试](../../../crates/glosel-platform/tests/copy_policy.rs)核对文本、HTML、图像的内存快照及竞争写入，确认不覆盖新值。已有权限用例覆盖图标不复制、授权本地复制但禁止外发、未授权路径及无范围 PDF。

下列专项分别通过 7 项和 14 项。工作区共 302 项通过，25 项专项默认跳过。

```sh
cargo test --offline --locked -p glosel-platform --test copy_policy
cargo test --offline --locked -p glosel --bin glosel -- desktop::work::upload:: desktop::work::cleanup:: desktop::work::permissions::
```

| 专项测试程序 | SHA-256 |
| --- | --- |
| copy_policy | `08D45D38A4FC616C228B79695582C1F12CA59DAD24BBB9393C9B0FB84E284CAB` |
| glosel | `0E06DDF4310A775E1219D4C0F3AE70CAFFD61A2E15D113F8D1F0F42317076938` |
