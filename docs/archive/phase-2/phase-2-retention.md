# P2-6.2 长文驻留与图标复核

2026-12-15，Windows 11 x86_64 Build 26300，Intel Arc 140V，单屏 125%，8 个逻辑处理器。开发助手经授权使用 Computer Use，在隔离 APPDATA 内使用记事本[公开样例](../../../fixtures/Glosel-P13.txt)、本机 ECDICT 和内置流式样例。两组均禁用模拟复制、无外部服务、无语音子进程。

## B22 长文驻留

按[路线图](../../roadmap.md#性能目标与测量建议)，常规空闲仍以 50 MB 为限。长文样例完整显示 20 段后，同一进程后续空闲组按 55 MB 验收，保留与 50 MB 基线的比较。长文后再显示短句也未回到初始占用，所以常规组应在长文前采集，或另启进程。仅调整空闲内存上限。反复执行后若持续增长，仍需单独排查。

[复用窗口组](phase-2-retention-default.csv)使用 `78d905d` 对应的 Release 程序，SHA-256 `6509DB35C2E82287A1434686C3CD5E0FF371D7389C89920014DF4D5E66741758`。先点击图标查两个词，再依次执行下表操作。取每组关闭弹窗和生词本后的连续样本，剔除首条，按十进制 MB 计算。有效区间至少 60 秒，事件数不变。末次私有提交量取 PrivateBytes，与平均专用工作集分开看。

| 操作 | 有效样本 | 秒 | 平均专用工作集 MB | 末次私有提交 MB | 整机 CPU | 末次句柄 / 线程 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 流式短句 | 42 | 60.165 | 45.82 | 63.92 | 0.052% | 473 / 22 |
| 首次长文，不滚动 | 42 | 60.628 | 48.30 | 66.49 | 0.042% | 471 / 21 |
| 再打开四次长文 | 42 | 61.031 | 48.48 | 66.69 | 0.038% | 471 / 22 |
| 第六次滚到末段并选字 | 43 | 61.919 | 48.76 | 66.95 | 0.044% | 473 / 22 |
| 再显示短句 | 42 | 60.538 | 48.75 | 66.89 | 0.061% | 471 / 21 |

首次长文后增加 2.48 MB，随后四次合计增加约 0.18 MB。单次增长在不朗读、不滚动时就能复现。恢复小窗口后仍比初始短句高 2.93 MB。观测次数有限，未见每次等量增长，无法排除更长时段的问题或确定具体分配来源。

[销毁窗口对照](phase-2-retention-release.csv)使用基于 `0f8e04a` 的临时诊断版，SHA-256 `44118DA4E38F32BD8D18ED80A9D9582D064510490277242834B57BFDD4AF279C`。同一进程短句后平均 46.10 MB，长文滚动选字并隐藏后 48.83 MB，隐藏 85 秒后调用 GPUI 的 `remove_window`，随后平均 48.44 MB。三个区间分别为 60.754、60.899、60.679 秒。销毁前后相差 0.39 MB，重开短句成功。保留正常版本的窗口复用策略。该组仅作诊断，不能与另一构建拼接成同版验收。

[上一轮语音补测](phase-2-speech.md)中短句播放后 47.73 MB，长文播放与取消后 50.43 MB，分别满足 50 和 55 MB 上限。后者比原目标高 0.43 MB。限值调整没有改变实测占用。活动期峰值、长期趋势和可见首帧仍须单独报告。

## B21 图标点击

- 诊断版双击 bilingual 后约 238 毫秒出现图标。自动化点击时图标已被激活，后台复核开始和隐藏图标后两次采样的前台均属于 Glosel，候选被丢弃。相同选区用 Alt + Q 查询成功。
- `78d905d` 先隐藏被激活的图标，由 Windows 选择下一前台窗口。记事本连续点击 bilingual、actioned 均记录等待、恢复及复核成功，分别显示「双语的」及原形 action，弹窗出现时焦点保持。另一次诊断运行中第二词曾等待后未完成，重试成功，日志不足以确认该次失败原因。
- 后续加入原窗口焦点暂空时的有限等待。离线用例覆盖恢复、超时、取消、切窗、进程变化和其他焦点控件。[后续同版桌面复测](phase-2-focus.md)中 7 次图标点击通过复核，包括 Word 两次暂空后恢复。物理鼠标仍待复核。中断的诊断轮未计入采样。

## 复算

按[桌面采样说明](phase-2-desktop.md#离线复测)操作。用 `-LongTextStage` 明确列出本轮已渲染长文的阶段，未标记的阶段沿用 50 MB 上限。

```powershell
./scripts/summarize-measure.ps1 -Path docs/archive/phase-2/phase-2-retention-default.csv -Phase2 -Phase2Stage short_idle,read_idle,repeat_idle,select_idle,restore_idle -LongTextStage read_idle,repeat_idle,select_idle,restore_idle
./scripts/summarize-measure.ps1 -Path docs/archive/phase-2/phase-2-retention-release.csv -Phase2 -Phase2Stage short_idle,hidden_idle,released_idle -LongTextStage hidden_idle,released_idle
```
