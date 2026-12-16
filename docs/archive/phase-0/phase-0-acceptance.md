# Glosel Phase 0 总体验收

2026-12-13 · Windows 11 x86_64 构建 26300 · [验收依据](../../roadmap.md) · [历次原型记录](phase-0.md)

**本机技术原型通过，可进入 Phase 1 MVP 开发。** 在记事本选中整句按 Alt + Q，Glosel 用只读 UIA 取词，经 Google Translate 网页接口翻译，再用 GPUI 弹窗显示结果。英、日两句均得到含义正确的中文。当前 Release 与这次桌面实测的文件哈希相同。Windows 10 兼容性、跨屏交互和网页服务持续可用性仍待验证。

按路线图，进入 MVP 需要确认可运行的取词、弹窗和翻译路径，并记录工具链及平台限制。Google 网页接口是本轮验证的免密钥路径，需要用户显式启用 `--google-web`。无参数仍为离线回显。未更改默认联网行为、模拟复制权限或 BYOK 设置。

## 四项原型判定

| 项目 | 通过依据 | 结论适用范围 |
| --- | --- | --- |
| [P0-1 窗口交互](window-acceptance.md) | 用户实测托盘、拖动、滚动、Esc、重开与退出。此前桌面验证覆盖选字、复制和焦点，真实翻译验收中五次触发均未改变焦点。当前长测复用一个弹窗 | Windows 11 单屏 125% 通过。96 组离线定位组合只验证坐标计算。Windows 10 22H2、其他实际缩放和异 DPI 双屏待测 |
| [P0-2 取词兼容性](selection-acceptance.md) | 本轮复核 5 份归档共 612 条。网页和 Word 的 UIA 样例 66/66，Chrome PDF 修复后 44/44。139 条只读回归与原对照一致，包含空选区、保护和取消 | 支持按应用选择路径。VS Code 受限模式的 UIA 为 0/22，配置 F24 后回退 22/22。Edge PDF 回退 12 次记录恢复，其中 1 次部分选区靠目视确认。各组不得合并计算全局成功率 |
| [P0-3 翻译闭环](translation-acceptance.md)与[数据源](../../source-acceptance.md) | P0-3.7 桌面实测英文 805 ms、日文 407 ms、重复日文 9 ms，从热键到界面收到结束事件。两次首查均有 Google 标识。本轮复测本机词库和中文合成 | 真实整句闭环限记事本、两条公开样例与专用验收入口。未重发在线请求。Cloud 无个人密钥，Collins、真人发音及在线 TTS 尚未通过授权验证 |
| [P0-4 请求与性能](scheduling-acceptance.md) | 工作区复测覆盖替换、关闭、超时、断流、乱序、回退与重复结束。当前 Release 完成 121/121 次本地模拟查询，进程正常退出 | 在途取消和超时采用虚拟时间及本机回环 HTTP。真实桌面在首句完成后才改选。未测数小时驻留或持续在线负载 |

**证据分工**　本轮重新构建、运行测试和项目探针、采集进程计数器并复算归档。托盘操作来自此前用户实测，跨应用选择、剪贴板恢复、实际译意与焦点来自此前 Computer Use 及原生专项。没有重做桌面输入、真实剪贴板写入或在线调用。网页入口曾多次返回 [HTTP 429](translation-diagnosis.md)，后续两句成功不能确定限流已解除。

## 本轮构建和检查

- 四个 Crate 均为 0.1.0。Rust 1.100.1、Cargo 1.100.1、`x86_64-pc-windows-msvc`、GPUI 0.3.0 和 Direct3D 11.1。[固定工具链](../../../rust-toolchain.toml)与 [Cargo.lock](../../../Cargo.lock) 对应本次构建。
- 格式、全工作区全目标 Clippy 零警告、Release 主程序和三个示例探针构建通过。常规测试 **76 通过，0 失败，12 默认跳过**。其中真实 ECDICT 专项另行运行通过，余下 11 项交互或剪贴板专项本轮未重跑。
- 主程序 `target/release/glosel.exe` 为 19,340,800 字节，SHA-256 为 `4266907CF20E465E2575399760AEA66B9F66D4AB59FA9919F4598609D3742ADD`。本机精简库的哈希与 P0-3 记录一致，未随 EXE 分发。
- [离线复核脚本](../../../scripts/check-phase0.ps1)覆盖窗口早期基线、取词归档、两轮词库计时、独立本地模型采样、11 项模拟 Google 响应和四组调度采样。已在本地运行，并验证重复时间戳会被拒绝。[Windows CI](../../../.github/workflows/ci.yml)已接入，未执行远程 GitHub Actions。

## 性能复测

在 Intel Core Ultra 7 258V、8 个逻辑处理器、Intel Arc 140V 上运行。指标按[路线图](../../roadmap.md#性能目标与测量建议)的建议口径报告。MB 采用十进制。

| 指标 | 本轮结果 | 判定及限制 |
| --- | --- | --- |
| 查询后空闲专用工作集 ≤ 50 MB | 三轮平均 34.34、34.34、34.20 MB | 本地回显负载通过。末轮专用字节末值为 52.42 MB，和专用工作集是不同计数器 |
| 空闲 CPU 接近 0% | 末轮 0.069% | Glosel 累计 CPU 时间增量按 8 个逻辑处理器折算。只描述该采样区间 |
| 主程序分发体积 ≤ 30 MB | 单个 EXE 为 19.34 MB | 单文件在目标内。尚无 ZIP 和安装包，分发体积待验 |
| 本地查询 ≤ 30 ms | 重开连接 110 次，中位 0.372 ms、P95 0.611 ms。复用连接 1,100 次，中位 0.060 ms、P95 0.167 ms | [本轮 1,210 条记录](phase-0-dictionary.csv)全部符合预期，最慢 2.285 ms。未清除系统文件缓存，未计 UI、队列、网络及应用启动 |

[本轮长测原始数据](phase-0-resources.csv)共 117 条。启动后空闲 10 秒，展示一次固定样例再收起。随后每轮 40 次、间隔 250 ms，收起后分别空闲 30、30、60 秒。每阶段去掉首条，末轮有效 37 条。日志确认 `created=1` 和 `completed=121`。测试期间另有开发探针编译，计数器只采集 Glosel 进程。该测试未加载 ECDICT 或调用翻译服务，不能据此估计在线模式长期内存。

[词库探针](../../../crates/glosel-engine/examples/dictionary_probe.rs)使用 11 个固定查询，覆盖精确、原形与未命中。另用主程序 `--check-dictionary` 验证精确、原形和整句未命中。[语音探针](../../../crates/glosel-platform/examples/speech_probe.rs)枚举到 3 个 zh-CN 音色，获 81,326 字节有效 WAV，未播放或保存。本机没有 en-US 或 en-GB 音色。

## 移交给 Phase 1

1. **先完成触发和配置。** 复用现有四个 Crate、会话编号和后台线程，补齐 TOML、应用策略和 200 ms 图标延迟。验收未点击不发送、快捷键与图标黑名单相互独立、过期选区不提交。
2. **保留明确的取词和联网边界。** 建议自动路径只用 UIA，模拟复制默认关闭。经典 Edit 曾在 1,300 ms 后发生[迟到写入](selection-stability.md)，不能承诺任何情况下都能恢复剪贴板。现有受限复制仅验证离线回显，未与在线参数组合。网页 GET 含原文，保留明确启用、缓存、[故障暂停与服务隔离](translation-availability.md)，缺少密钥或网页限流时不自动转交原文。
3. **MVP 验收前补实际交互。** 核对真实译文复制、外部点击和滚动关闭、切换应用、快速改选、断网后恢复及带词库的在线资源占用。声明兼容 Windows 10 和异 DPI 多屏前补齐对应实机验证。
4. **按后续里程碑处理。** 分发词库前确认许可和字段完备性。接入发音前补英语音色和真实音源验证。使用 Cloud 前另验用户提供的专属凭据与计费路径。公开发布前复核网页服务使用条件、安装包、长期运行和第三方声明。

## 复现

在已缓存依赖的 Windows 工程根目录使用 PowerShell 7.2 及以上运行。归档复核只检查历史样本，不会启动 GUI、访问剪贴板或发起在线翻译。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo build --release --locked --offline -p glosel
cargo build --workspace --release --locked --offline --examples
./scripts/check-phase0.ps1
```

已有[本机精简词库](../../source-acceptance.md)时可复跑下列专项。词库探针更新 `target/p03/timings.csv`，不会覆盖文档归档。

```powershell
cargo test --locked --offline -p glosel-engine --lib verify_local_p03_dictionary -- --ignored
./target/release/glosel.exe --check-dictionary
./target/release/examples/dictionary_probe.exe probe
./scripts/check-p03.ps1 -Path target/p03/timings.csv
./target/release/examples/speech_probe.exe
```

若需重新采样，在已登录的 Windows 桌面先退出其他 Glosel 实例，再运行 `./scripts/measure.ps1 -Long -RunLabel phase0`。约 3 分钟内会反复显示公开示例，结束后自动退出。输出位于 `target/measure-long-phase0.csv` 及同名日志。重新运行相同标签会覆盖该标签下的临时结果。
