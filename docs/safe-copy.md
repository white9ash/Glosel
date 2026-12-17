# P0-2　手动验证受限复制

默认只用 UIA。P1-4.2 起，配置常驻模式的 **Alt + Q** 支持按应用回退。UIA 已返回可信文本或明确的纯空白时不会复制。图标预览和左击复核、显式服务参数、示例和只读测量始终关闭复制。

P1-1 起，若存在 [config.toml](archive/phase-1/phase-1.md#toml-配置)，启动专项还需 `selection.copy_enabled = true`，并在 `[[apps]]` 填写程序完整路径、`selection = "uia"` 以及匹配的 `copy` 值（`edge-pdf` 或 `edit`）。默认模板禁止复制。没有兼容授权时启动报错，同名不同路径不会取得复制权限。所有复制专项只在本地回显，即使已选在线服务和 `allow_copy_upload = true` 也不会上传。未创建配置时，原有专项命令仍按下文使用。

**只用公开样例和可丢弃的剪贴板内容。** 先另存重要数据。即使成功恢复，系统历史、同步服务和其他剪贴板工具也可能看到临时选区。Glosel 不记录原文、剪贴板数据或窗口标题。

## Edge PDF 单次授权

在已配置的常驻版中，若 Edge 没有对应的应用规则，热键取词确认内置 PDF 阅读区域但重读仍无范围，或末词错位、跨行等选区边界不可靠且能复核范围特征时，弹窗会提供「仅本次复制查词」。**只有点击按钮才临时授权**，不修改全局开关或应用规则。按 Esc 可放弃。要始终不显示这项选择，可为 Edge 的完整路径配置 `copy = "off"`。已有的禁止取词规则继续生效。

请先确认高亮首尾和换行。Glosel 不会猜测缺失字符。点击后重新核对前台进程、焦点、程序路径、阅读区域和范围状态，再使用下方的定向复制与条件恢复流程。零范围必须仍为零，无法证明高亮内容未变，也可能实际未选择文字。有范围时还要比对文本和各范围首尾矩形的特征，无法取得有效特征时不提供单次授权。操作对象是点击时的当前选区。只查本地词典，不向翻译服务或回环服务发送文本。检测到选区变化、剪贴板竞争或恢复失败时不交付结果。历史和同步工具仍可能保留临时内容。

## 复制结果联网

P1-4.4 起，无参数常驻的 Alt + Q 会读取对应应用的 `allow_copy_upload`，默认值为 `false`。**已有的 true 也会在重启后生效。** 如果只想允许本地查词，请保持该项关闭。它不限制 UIA 正常取词，所有查询都需离线时应选择 `offline`。

仅当完整路径和复制策略匹配、应用单独允许外发、来源通过下表复核、剪贴板已成功恢复且请求仍有效时，复制结果才可使用所选在线服务。词典命中或读取异常均不发送。正常未命中或未安装词典时，`google-web` 会在 URL 中携带原文，`google-cloud` 可能计费。启用[按顺序翻译](user/usage.md#多服务配置)后，获准外发的复制结果可能依次发送给多个服务。开启前请逐项核对服务和已授权的应用。未经外发授权的复制结果在未命中时提示「仅本地查询」。

| 来源 | 外发适用范围 |
| --- | --- |
| 经典 Edit | 指定完整路径的程序，平台必须确认原生 Edit 控件、选区及写入归属。联测使用模拟控件，第三方程序兼容性须另测 |
| Edge 内置 PDF | `msedge.exe`，UIA 提供至少一个范围且通过复核。零范围的 `EdgePdfNoRangeCopy` 和所有单次确认结果仅限本地 |

执行 `.\target\release\glosel.exe --check-config` 查看 `copy_upload_rules`。该数字仅统计当前服务下符合配置条件的规则，不读取选区、不联网，也无法确认控件是否兼容。运行 `cargo test --locked --offline -p glosel desktop::work::upload` 可用内存剪贴板和本机回环服务[复核请求计数](archive/phase-1/phase-1-tasks.md#p1-44-复制结果外发权限与联测)。

## 常驻模式验证

先核对下文对应的专用条件。下面是仅授权一个应用的离线示例，需将路径换成实际程序完整路径。测试其他应用时一次仅启用一个策略，经典 Edit 使用 `copy = "edit"`，Edge 内置 PDF 使用 `copy = "edge-pdf"`。

```toml
version = 1
selection.copy_enabled = true
translation.provider = "offline"

[[apps]]
path = 'C:\Example\Editor\classic.exe'
selection = "uia"
copy = "edit"
allow_copy_upload = false
```

1. 用单独的测试配置先将 `copy` 设为 `"off"`、`selection.copy_enabled` 设为 `false`。执行 `.\target\release\glosel.exe --check-config`，通过后无参数启动。选中公开样例 `bilingual`，按 Alt + Q，确认没有受限复制。退出后再按上例启用并复测。
2. 启用后，划词和点击图标都不复制。Alt + Q 触发专用回退成功时，日志分别显示 `EditCopy`、`EdgePdfCopy` 或 `EdgePdfNoRangeCopy`。UIA 正常时应见 `Focused` 或 `ParentDocument`。对照下文检查剪贴板恢复。上述离线配置使用本地词典，未命中时显示本地提示。显式 `--copy-*` 专项仍回显原文。
3. 将单条应用规则改为 `selection = "deny"`、`copy = "off"` 后重启，两种入口都应拒绝取词。结束后恢复原配置。关闭全局开关时要同时将各应用的 `copy` 改为 `"off"` 并关闭 `allow_copy_upload`，避免授权冲突。

## 经典 Edit

无配置时 `--copy-edit 应用.exe` 只按进程文件名授权，同名程序无法区分，不能使用路径、通配符或与 Edge PDF 参数组合。仅在 UIA 不支持且焦点对应经典 Edit 时检查密码样式、选区起止位置，再向该控件发送 [WM_COPY](https://learn.microsoft.com/en-us/windows/win32/dataxchg/wm-copy)。空选区、位置无法确认、权限未知或样式不安全时跳过。RichEdit、现代记事本和普通网页不走这条路径。

经典 Edit 每次读取选区边界后都会复核请求和前台焦点。等待控件响应期间取消或超时，尚未发送的复制命令会被拦截。已确认属于本次请求的写入仍须按序号尝试恢复。恢复后若请求已失效、窗口或焦点变化、同一控件改选或无法确认边界，则丢弃结果。只选空格时可能实际复制一次，再恢复并返回空。用 `--copy-edit 应用.exe --check` 可额外比对公开样例的弹窗正文，按 Esc 退出验证模式。详见[受限测试方法和实测结果](archive/phase-0/classic-edit.md)。

## Edge 内置 PDF

`--copy-edge-pdf` 只允许前台 msedge.exe 的指定窗口类和已识别的 PDF 文档分组。UIA 返回零个范围、非空多范围、跨行或单行首尾与词边界不符时，向该窗口发送一次 WM_APPCOMMAND 复制命令。能核对边界的单词、明确空光标和纯空白选区不需要复制。未识别的控件或 UIA 异常不放行。没有选区时阅读器也可能返回零个范围，此时可能发出命令，但必须观察到属于目标进程的新写入才能取词。

建议先用 `--copy-edge-pdf --check` 按[公开样例步骤](archive/phase-0/pdf-selection.md#复测)验证。检查模式会额外核对待备份的 Unicode 文本为 `GLOSEL-P02-TEST-42`。去掉 `--check` 后不再要求此标记，仍执行格式、焦点、序号和来源检查。不要在私人文档或重要剪贴板内容上试用。浏览器多个标签页可能共享进程，零范围时 UIA 无法识别同一页内的所有改选。

## 恢复边界

[P0-2.7 桌面实测](archive/phase-0/selection-stability.md)确认经典 Edit 在消息超时并结束观察后仍可能写入。出现“未能确认剪贴板恢复”时请先核对剪贴板，避免立即粘贴到其他应用。即使未返回译文，仍可能留下选区。

P1-4.3 起，未确认恢复时会发出静音托盘通知。若系统屏蔽通知，可悬停查看「剪贴板恢复未确认」。左击或中击托盘后恢复原提示。当前查询会显示不可复制的警告。若已关闭或改选，旧请求只通知托盘，不重开窗口。应用退出后仅保留无正文日志。

**无需改动剪贴板的提示复测**　退出已有 Glosel 后，在项目根目录运行以下命令。测试会暂时注册 Alt + Q，直接模拟一次警告，不读取选区，不发送复制命令。观察通知和托盘悬停提示，左击后应恢复「恢复提示测试」模式文字，右击退出。测试最长保留 60 秒，需人工核对显示效果。

```powershell
cargo test --locked --offline -p glosel-platform --lib clipboard_warning_on_desktop -- --ignored --nocapture
```

- 复制前在持锁状态下预先备份全部支持的格式。允许 Unicode、ANSI、OEM 文本、区域设置和部分已知的 HTML、RTF、浏览器数据及剪贴板标记。合计上限 16 MiB，最多 32 项。图片、文件、未知格式或备份失败会阻止操作。完整列表见[快照代码](../crates/glosel-platform/src/copy/snapshot.rs)。
- Chromium 网页复制可能同时携带[来源标识和网址](https://chromium.googlesource.com/chromium/src.git/+/refs/heads/main/content/public/browser/clipboard_types.cc)、[链接和网页自定义格式](https://github.com/chromium/chromium/blob/main/ui/base/clipboard/clipboard_format_type_win.cc)。Glosel 只接受白名单中的注册格式名，按原顺序和字节在内存中备份，不解析来源或发送这些数据。`Web Custom Format` 仅支持映射表和编号 0 至 31 的规范名称。空句柄、无法读取的块和混入的未知格式都会阻止复制。见[多格式恢复实测](developer/verification.md#edge-pdf-多格式剪贴板恢复)。
- 对记事本的 Unicode 纯文本，只恢复标准文本和区域设置，不重放 `DataObject` 和 `Ole Private Data` 中的[原所有者对象引用](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-oleflushclipboard)。遇到 `EnterpriseDataProtectionId` 时，仅在记事本纯文本、[Windows 报告未启用 WIP](https://learn.microsoft.com/en-us/uwp/api/windows.security.enterprisedata.protectionpolicymanager.isprotectionenabled)、系统返回空句柄且无错误时允许省略这条声明。有实际载荷、其他来源、策略未知或包含额外格式时均拒绝。该检查不代表已识别所有数据保护策略。
- 触发前复核请求、前台、焦点、密码属性和剪贴板序号。UIA 明确读到纯空白时直接结束。
- 触发后最多轮询约 650 ms。只处理新序号且[所有者](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardowner)符合目标的内容。读取失败、纯空白、用户关闭或请求被替代时，仍对已确认的写入尝试恢复。从读取新文本到恢复完成保持[同一次锁定](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openclipboard)，写回前复核所有者和序号，发现变化就保留新内容。
- 恢复的是已备份的格式和数据，无法恢复原所有者、序号、历史或延迟渲染行为。发出按键和目标写入之间无法一直持锁。同进程在首次观察前的其他复制、迟到写入、失去所有者、进程异常退出和[写回失败](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setclipboarddata)仍可能导致误判或恢复不完整。遇到异常先检查剪贴板，停止在重要数据上使用。
- 目标仍在发布数据时继续等待。采集到候选序号后，拿到锁时若序号又变化，即使还是同一进程也拒绝本次读取和恢复。详见[剪贴板安全性实测与复测命令](archive/phase-0/clipboard-safety.md)。常规测试不接触当前剪贴板。
