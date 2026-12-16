# P0-2.3　经典 Win32 Edit 安全复制回退

2026-12-13 · Windows 11 x86_64，构建 26300 · Rust 1.100.1 · 本地公开样例

**本机自建经典 Edit 的受限回退通过。保持默认关闭，只在手动快捷键中按应用启用。** 真实窗口由[测试进程](../../../crates/glosel-platform/tests/native_selection.rs)创建，取词由另一进程调用 [Glosel 的 Windows 后端](../../../crates/glosel-platform/src/copy/native.rs)。系统 Edit 控件处理原始 WM_COPY，没有用测试代码代写选区。全程没有请求在线翻译。

## 发现与修复

在同一个输入框中立即改选时，窗口、焦点和 UIA 对象都可能不变。测试先选中英文，系统处理完 WM_COPY 后立即把选区从 0..5 改到 6..9。修复前，剪贴板已恢复且新选区保留，但取词仍返回 EditCopy 成功，回归断言失败。

现在，经典 Edit 在备份时记录选区边界，在发送前及条件恢复后通过 EM_GETSEL 复核。改选、选区消失、样式变为受保护或无法复核时丢弃结果。已发出的复制先完成来源检查和条件恢复。修复后该场景返回 Changed，新选区保留。未增加新的应用授权，也未改变 VS Code 的 F24 规则。

边界检查无法识别相同位置的内容替换、两次采样间改选后又选回，或第一次采样前已完成的改选。仍需注意[剪贴板恢复边界](../../safe-copy.md)，特别是历史记录、迟到写入、异常退出和其他应用抢写。

## 实测结果

### 不写入对照组

14 个子进程用例全部通过，控件累计收到 0 条 WM_COPY，每次取词前后剪贴板序号相同且非零。另验证同窗口切换焦点后旧目标被拒绝。

| 场景 | 结果 |
| --- | --- |
| 普通 Edit 有选区，默认禁用 / 授权给其他程序 | 均返回 Unsupported |
| 已授权 Edit，取消请求 / 折叠选区 | 分别返回 Changed / Empty |
| 两类密码控件，各测默认和授权 | 四次均为 Protected |
| RichEdit 英文、中文标点、再选英文、空白、折叠、授权时选英文 | 四次有效文本均来自焦点节点，两次返回空 |

### 真实复制与恢复

每项均精确核对剪贴板中的 18 个样例字符及终止符。测试控件只在已核验的非零序号下放行一次复制，发现变化即拦截。首次准备时样例检查未通过，在发送前停止。经用户确认重新从记事本复制后完成测试。下表为修复后单轮调试构建的跨进程测量，计时覆盖平台取词调用，不含进程启动、切换窗口和弹窗渲染。

| 场景 | 结果 | WM_COPY 次数 | 原样例 | 耗时 ms |
| --- | --- | ---: | --- | ---: |
| 英文 | EditCopy，逐字匹配 | 1 | 已恢复 | 349.36 |
| 中文及标点 | EditCopy，逐字匹配 | 1 | 已恢复 | 219.56 |
| 两行全选 | EditCopy，保留 CRLF，24 个 UTF-16 代码单元匹配 | 1 | 已恢复 | 265.13 |
| 只选一个空格 | Empty，不返回文本 | 1 | 已恢复 | 244.04 |
| 复制结束立即切到同窗口另一控件 | Changed，焦点留在新控件 | 1 | 已恢复 | 194.86 |
| 复制结束立即在同一控件改选 | Changed，保留新选区 | 1 | 已恢复 | 289.09 |

空选区在复制前可识别。纯空白有非零选区长度，在本机必须先复制才能判断内容。后者仍可能进入剪贴板历史。六次均验证序号变化、最终文本恢复和预期选区边界，未逐项核对其他格式。多格式验证另见[剪贴板专项](clipboard-safety.md)。

### 发布版快捷键

使用 Computer Use 在已选中两行的经典 Edit 中按 Alt+Q。修复前、后分别启动一次 release 版，都只收到一条 WM_COPY，日志出现 restored 和 EditCopy。按流式更新后的最终弹窗正文比对，两次均为 lines。测试窗口核对前台、焦点、选区和样例均符合预期，按 Esc 退出后分别在记事本新行粘贴得到 `GLOSEL-P02-TEST-42`。

两次工作线程取词耗时分别为 **1691 ms、1454 ms**，接近当前 2 秒请求期限。两次均为独立启动的首次查询，样本不足以推断改动的性能影响。需分别测量 UIA、窗口消息、快照与恢复各阶段的冷启动和连续查询耗时。尚未验证 Windows 10、其他厂商应用的自定义 Edit 行为和同一位置内容替换。

## 在交互桌面复测

后续[取词性能专项](selection-performance.md)保留了上述固定休眠的对照组。当前快捷键测试窗口已改为消息唤醒，复测时注意区分两种条件。

每次只运行一项，保留 `--exact`。若窗口未自动激活，60 秒内点击 Glosel UIA 标题栏。检查过程中不要再切换窗口或复制内容。

1. 先跑不写入组，并构建 release 版。

   ```powershell
   cargo test --locked -p glosel-platform --test native_selection -- --ignored --exact native_selection --nocapture
   cargo build --locked --release -p glosel
   ```

2. **另存重要剪贴板内容。** 后两项会实际替换剪贴板，样例可能进入历史或同步，异常退出可能留下临时选区。先准备命令，再从记事本只复制 `GLOSEL-P02-TEST-42`，不要带换行。执行下列命令，确认六项均有 `WM_COPY=1 restored=true selection_as_expected=true` 且测试成功。若样例、序号或恢复检查失败，停止并检查当前剪贴板。

   ```powershell
   cargo test --locked -p glosel-platform --test native_selection -- --ignored --exact classic_edit_copy --nocapture
   ```

3. 确认此前的 Glosel 已退出，剪贴板仍为样例。运行下方命令并等待 READY。

   ```powershell
   cargo test --locked -p glosel-platform --test native_selection -- --ignored --exact classic_edit_hotkey --nocapture
   ```

4. 在另一终端手动输入 `.\target\release\glosel.exe` 并接上 READY 后显示的 `--copy-edit 测试程序名.exe --check` 参数。文件名随构建变化，不要复制命令覆盖样例。点击测试窗口标题栏，确认底部两行仍高亮，按一次 Alt+Q。等待测试窗口自行结束，核对两边的结果，再按 Esc 退出并在记事本新行粘贴。样例窗口等待 120 秒，Glosel 验证模式约 90 秒自动退出。
