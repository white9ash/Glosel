# v0.6 AI 翻译与多服务验收

2026-12-14 · P2-3.6 · [任务与验收矩阵](phase-2-tasks.md#验收矩阵) · [多服务配置](../../user/usage.md#多服务配置)

**B10–B13 的离线与本机回环部分通过。** 保留旧配置或只填写服务顺序，不会把失败的查询自动送给其他服务。只有无参数常驻、非空 `translation.order` 和 `allow_fallback = true` 同时成立时才按顺序装配。按序模式会跳过缺少凭据的候选，原文可能直接交给下一项。只希望发送给某个 AI 时，列表仅保留该项。

## 测试范围与构建

- Windows x86_64，系统版本 10.0.26300，Rust 和 Cargo 1.100.1，目标 `x86_64-pc-windows-msvc`。代码提交 `1930398`。本机 Release 主程序 20,429,824 字节，SHA-256 为 `87D78974FD40FDC8BE87C279D2290B6F5179D64A3127E02D2ADE0ED7D5D0425A`。
- [Windows 离线回归](../../../scripts/check-phase1.ps1)通过格式、Clippy、232 项常规测试、46 组代表用例和历史归档核对。16 项专项默认跳过。另以单线程重跑 81 项相关测试，全部通过。这 81 项已包含在工作区总数内。
- 回环测试和常驻入口共用[启动装配](../../../crates/glosel/src/startup.rs)、取词队列、会话、HTTP 适配器及弹窗状态。使用临时配置、模拟凭据、本机 HTTP 服务和公开选区 `Read at your own pace.`、`Keep going.` 等。连接次数根据服务端实际收到的请求核对，另检查结束事件、可复制正文及来源。未运行真实桌面取词。

## 组合结果

| 配置和操作 | 观察结果 |
| --- | --- |
| 保留旧 `provider`，另存两个 AI 定义。Google 网页、Cloud 各返回 502 | 仅原服务收到一次请求，两个 AI 和另一 Google 模式均为零次。下次主动查询原服务可正常成功 |
| Google 首位，省略转交开关或显式关闭 | 图标查询遇 502 后直接结束。Alt + Q 再查仍只请求原服务 |
| 离线配置，或 AI 首位且未授权转交 | 缺词库时给出本地提示，所有服务零请求 |
| 配置允许两个 AI 按序运行，另用 `--google-web` 或 `--google` 启动 | 仅使用命令指定的 Google 服务，失败不转交 |
| Google 网页或 Cloud → AI，已授权 | 502 后第二项成功，只显示其完整译文，第三项零请求。重查首项返回 429，限流和暂停期间均不读取备用译文 |
| AI → Google 网页或 Cloud，已授权 | AI 半句后断流，清空旧片段和来源。随后只显示 Google 正文与标识，朗读选项使用本次原文 |
| AI → AI，或 Google 网页与 Cloud 之间插入 AI | 备用 AI 的成功缓存只属于自身。两种 Google 模式不能通过中间 AI 在同一轮互转 |
| 已启用多服务，受限复制未获外发授权 | AI 首位和 Cloud 首位两组均验证未命中、本地命中、坏库、恢复失败和切窗，所有在线服务零请求 |
| AI 首位，主动测试指定 Google 服务 | 仅被选中的端点收到一次固定公开样例。网页不读取凭据，Cloud 仅读取一次专属模拟凭据 |

主要证据见[组合回归](../../../crates/glosel/src/desktop/work/queries/combinations.rs)、[流式双入口](../../../crates/glosel/src/desktop/work/queries/streaming.rs)、[回退限制](../../../crates/glosel/src/desktop/loopback/routing.rs)、[复制外发边界](../../../crates/glosel/src/desktop/work/upload.rs)及[主动测试](../../../crates/glosel/src/desktop/loopback.rs)。

## B10–B13 验收

下列数量只统计名称带对应编号的测试。Google、调度及历史回归还有未按 B 编号命名的用例。

| 编号 | 通过 | 核对内容 |
| --- | --- | --- |
| B10 | 16 项 | [配置兼容性](../../../crates/glosel-core/tests/translation_config.rs)、[独立凭据与探针](../../../crates/glosel/src/desktop/services.rs)、缺失跳过、全部不可用、端点隔离、无额外请求及错误脱敏 |
| B11 | 7 项 | [整段和 SSE 回环](../../../crates/glosel-engine/src/openai/tests.rs)逐字节还原中文与 emoji，拒绝空白、坏响应和断流。慢流不延长时限。[弹窗队列](../../../crates/glosel/src/desktop/updates.rs)只合并同一请求和尝试的相邻片段 |
| B12 | 8 项 | [调度测试](../../../crates/glosel-engine/tests/scheduling.rs)和组合回归验证超时、断流、禁止转交、权限、配额、限流、暂停、去重和唯一结束事件。切换时不混合来源与正文 |
| B13 | 4 项 | 关闭、切窗和改选释放连接，迟到片段与结束事件失效。[按实例缓存](../../../crates/glosel-engine/src/openai/tests/cache.rs)复用完整成功结果，换端点、模型、提示词、服务或流式设置后重新请求，超限不留前缀 |

Release 在独立 `APPDATA` 下执行 8 组 `--check-config`。旧离线、网页和 Cloud 配置各一组，Cloud 首位与 AI 首位的默认顺序各一组，显式允许按序运行一组，以上 6 组均通过。单服务配置混用转交授权、列表重复两组均按预期拒绝。8 组配置文件均未改写，输出未出现测试端点、模型或提示词。

## 真实连接与桌面待验

| 项目 | 已有证据 | 本次状态 |
| --- | --- | --- |
| Google 网页 | [早期桌面成功记录](../phase-0/translation-acceptance.md)和[真实 429 记录](../phase-0/translation-diagnosis.md)均保留 | 本构建未请求公网，当前连通性未验证 |
| Google Cloud | 本机回环及模拟凭据 | 未使用真实密钥，API 权限、计费和译文质量未验证 |
| OpenAI 兼容服务 | 本机回环返回整段、SSE 和异常响应 | 真实端点、Windows 凭据读取、服务差异和费用未验证 |
| Windows 桌面 | 窗口状态、模拟输入和剪贴板写入替身 | 实际渲染、焦点、Esc、切窗及系统剪贴板待手测 |

桌面复测使用[公开样例和操作步骤](phase-2-tasks.md#p2-35-弹窗增量更新取消与缓存隔离)。真实连接需另行确认服务、端点和费用，再按[单服务检查](../../user/usage.md#主动测试单个服务)主动触发。遇到限流停止测试。连接测试只验证固定样例，流式翻译需另测。记录构建、系统、缩放、服务类别、结果和耗时，不附凭据、完整 URL 或个人内容。

## 离线复测

在 Windows 上准备好锁定依赖后，从仓库根目录执行。第一条覆盖完整工作区，第二条单独复测本专项。

```powershell
./scripts/check-phase1.ps1
cargo test --workspace --locked --offline -- b10_ b11_ b12_ b13_ google:: desktop::loopback:: desktop::work::queries:: --test-threads=1
cargo build --offline --locked --release -p glosel
Get-FileHash -Algorithm SHA256 -LiteralPath ./target/release/glosel.exe
```
