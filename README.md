# Glosel

Windows 划词翻译工具。选中文字后左击「译」或按翻译快捷键（默认 **Alt + Q**）查询，按 **Esc** 收起。支持本地英文词典、免密钥 Google 网页翻译、自备密钥的 Google Cloud Basic v2 和 [OpenAI 兼容服务](#多服务配置)。

**[Phase 2 阶段验收与移交](docs/phase-2-acceptance.md)**　按确认范围完成 32/32 项实施任务。已完成[三种布局与词典联测](docs/phase-2-layouts.md)和[英美录音、Piper 本地朗读及系统回退](docs/phase-2-voice-sources.md)。当前可在已验证的 Windows 11 环境试用源码构建，发布验收仍待完成。

生词本、设置、托盘、Windows 系统语音和多服务翻译已接入。离线回归覆盖 B01–B21 的自动化部分，B22 已记录本地词库和回环事件耗时。[同版桌面回归](docs/phase-2-focus.md)覆盖五类应用和六组空闲，7 次图标点击均通过复核。VS Code 受限模式和 Edge PDF 部分选区仍无法取词。短句播放后空闲平均 49.04 MB，此前[长文混合操作后](docs/phase-2-speech.md) 50.43 MB，分别满足[Phase 2 常规 50 MB、长文 55 MB 的空闲目标](docs/roadmap.md#性能目标与测量建议)。[长文驻留和图标复核](docs/phase-2-retention.md)已记录，登录启动项、物理鼠标点击和设备实听仍待验证。可按[任务清单](docs/phase-2-tasks.md)复测。

Phase 3 的[同进程空闲与长期实测](docs/phase-3-performance.md#空闲内存分级判定)保留常规空闲 50 MB 优化目标，常规和长文后的平均专用工作集验收上限均为 55 MB。设置关闭后测得 51.47 MB，仍需跟踪。

**MVP 已完成 Windows 11 x64 单屏 125% 本机验收，可在已验证范围内试用。** 记事本双入口真实翻译通过。Chrome、Edge、Word 和 PDF 的结果见[应用矩阵](docs/phase-1-tasks.md#p1-72-跨应用桌面验收矩阵)。VS Code 受限模式下两次读取均为空，Edge PDF 有部分选区无法确认。Windows 10、不同 DPI 多屏和真实 Cloud 仍待验证。[移交报告](docs/phase-1-acceptance.md)汇总 A01–A14、构建哈希和复测条件。

**首次使用**　无参数启动且没有配置时显示首次引导。选择仅本地词典、Google 网页翻译或 Google Cloud。默认离线，模拟复制关闭。可选本机 ECDICT 包目录，或跳过安装。仓库不附带词库。在线服务的原文发送范围和费用见[本地配置](#本地配置)。

选用 Google 网页或 [Cloud Translation API](https://cloud.google.com/translate) 时，译文由 Google Translate 自动生成。词库、翻译、录音和本地语音的费用、署名及分发限制见[来源与交付清单](docs/source-acceptance.md#p3-31-来源与交付清单)。

保存前不会监听划词或快捷键。点「取消」或关闭引导可直接退出。选择词库后，点「保存并进入托盘」才会校验并安装。若校验失败，可重新选择目录或跳过安装。

**登录启动**　安装版首次引导默认开启「登录 Windows 时自动启动」。如不需要，请点「已开启」切换为「已关闭」再保存。保留开启状态会尝试为当前 Windows 用户注册当前程序。已有有效配置启动时直接进入托盘，不弹引导，不新增登录启动项。损坏配置会阻止启动并保留原文件，修正后可运行 `glosel --check-config` 复查。显式命令不会触发引导。

**升级提醒**　无参数常驻时，左击「译」并复核通过后，与 Alt + Q 共用所选服务。**已有在线配置也会生效**，未命中词典和缓存的选区可能发给 Google 或已授权的兼容服务。网页请求 URL 含原文，Cloud 与兼容服务可能计费。请先核对[服务顺序和转交授权](#多服务配置)。只需本地查词时选用 `offline`。仅划词或看到图标时不会查库、模拟复制或联网。见[双入口联测](docs/phase-1-tasks.md#p1-54-图标与-alt--q-统一提交)。

## 运行

需要 Windows x86_64、Rustup、Visual Studio 的 MSVC C++ 工具和 Windows SDK。在工作区根目录执行以下命令。

```powershell
cargo run --locked --release -p glosel -- --demo
```

在示例中拖动标题、滚动正文、选中部分文字并点击复制。按 Esc 退出示例。复制会主动写入系统剪贴板。

弹窗高度随内容变化，最高 420 逻辑像素，长文在正文区滚动。拖动标题后，后续结果会在当前位置展开，靠近工作区底部时优先缩短正文区。鼠标移远、长时间停留、内部选字和滚动都不会关闭结果窗。常驻模式下，外部点击、外部滚动、切换窗口、重新划词或按 Esc 会收起结果窗。

结果完整返回后才显示复制按钮。有选区时复制选中部分，否则复制全文，均不含来源标识。取词中、查询中、空选区和错误提示都不能复制。点击复制会覆盖系统剪贴板，原内容不会自动恢复。见[双入口实测与复制验证](docs/phase-1-tasks.md#p1-64-翻译结果来源标识复制与连续查询联测)。

```powershell
cargo run --locked --release -p glosel
```

常驻模式下，在外部应用拖选或双击选词。启用图标且支持 UIA 的应用中，合格选区最早在松开鼠标 200 ms 后出现「译」。左击后重新核对选区，未变化才按配置发起查询。图标没有停留时限，移远、按键、滚动或切换窗口会取消。也可以直接按 **Alt + Q** 读取当前选区，跳过图标过滤。按 **Esc** 收起结果窗。

无参数常驻时，左击托盘打开生词本，右键菜单依次为「启用划词图标」「生词本」「设置」「关于 Glosel」「退出」。中键打开配置目录。托盘切换和常驻设置页保存后立即更新图标开关，其他取词权限和排除规则重启后生效。此进程内重复打开设置或生词本会激活已有窗口。翻译快捷键被占用时，托盘会提示不可用，仍可通过设置更换。专项命令保留左键示例、右键退出。

### 应用版本

从托盘右键菜单选择「关于 Glosel」，或运行 `glosel.exe --about` 查看版本。`glosel.exe --version` 和 `-V` 输出同一版本。正式发布渠道为 [GitHub Releases](https://github.com/white9ash/Glosel/releases)。

点击「检查更新」才会匿名查询最新正式版，检查中可以取消，失败后可重试。发现新版时点击「打开发布页」，在浏览器中自行选择下载。Glosel 不会自动下载或安装，也不会在检查时发送选区或翻译凭据。详见[手动检查更新](docs/phase-3-releases.md#p3-72-手动检查更新)。

### 安装版与便携版

**当前用户安装原型**　[构建与验收说明](docs/phase-3-distribution.md#p3-63-当前用户安装原型)给出 NSIS 工具包和校验步骤。程序固定安装到 `%LOCALAPPDATA%\Programs\Glosel`，通过开始菜单打开。安装过程不启用登录启动，首次引导中可关闭默认勾选的登录启动。退出托盘后从 Windows「已安装的应用」卸载，保留设置、收藏、词库和 Windows 凭据。当前仅通过隔离路径测试，未签名，尚待干净账户验证。

安装版升级前请先退出并备份用户数据。升级中断后请用同一目标包重试。最初的 P3-6.3 原型使用旧卸载格式，需要先卸载再安装，详见[安装升级与恢复](docs/phase-3-distribution.md#p3-64-安装升级与恢复)。

**便携版原型**

在 Windows x86_64 上备好上述构建工具、已缓存的 Cargo 依赖和 Python 3.10+，从仓库根目录运行 `python -I -X utf8 scripts/build-portable.py`。离线检查通过后，`target\dist` 下会生成 `Glosel-v0.1.0-windows-x86_64-portable-prototype.zip` 和对应的 `.zip.sha256`。这是[本机验收原型](docs/phase-3-distribution.md#p3-62-便携版-zip-原型)，运行它无需 Python。

将 ZIP 完整解压到可信、可写的本地目录，打开 `Glosel\glosel.exe`。包内不含词库，可在首次引导选择本机词库包。升级时先从托盘退出，备份完整便携目录。在同一磁盘的另一个空目录解压新包，核对完整性后只替换主程序，详见[便携升级与恢复](docs/phase-3-distribution.md#p3-64-便携升级与恢复)。请勿转发使用过的目录。

未带标记的程序沿用 `%APPDATA%\Glosel`。在独立可写目录中，将空文件 `glosel.portable` 与 `glosel.exe` 放在一起即可使用便携模式。配置、收藏和托管词库写入程序旁的 `GloselData`，不管理登录启动。移动时退出程序并整体移动目录。两种模式不会互相复制数据。检查配置时可通过 `portable=true` 确认便携模式。

同一用户会话内只能运行一个托盘实例。两种模式都使用当前 Windows 用户的凭据管理器，匹配的服务可能使用已有密钥。密钥不会写入便携目录。详见[目录与兼容规则](docs/phase-3-distribution.md)。

### 本地配置

右击托盘选择「设置」，或运行 `.\target\release\glosel.exe --settings` 单独打开设置。独立进程的配置变更需要重启常驻进程才能加载。在「取词与权限」中调整图标、排除的程序文件名和按完整路径匹配的规则。新增应用默认禁止取词。已有复制授权时须先关闭该应用的复制再改路径。切换复制适配器后要重新允许复制外发。关闭模拟复制总开关会清除所有应用的复制和外发授权。

在「翻译服务」填写服务 ID、调整顺序或编辑兼容服务。AI 定义和启用顺序分开管理。点击「校验并预览」，核对复制授权、外发范围和服务地址。需要密钥时，复制专用凭据地址，在 Windows 凭据管理器中添加普通凭据。点击「测试连接」只测试所选服务，可能计费。仅校验或保存配置不发送测试请求。

「快捷键与启动」可录制翻译键和生词本键，使用 Ctrl 或 Alt，可加 Shift，再按一个字母或数字。录制 Shift 加数字时，按当前键盘布局识别数字行组合。翻译默认 Alt + Q，生词本默认不绑定，可随时清除。文件中对应 `[hotkeys]` 下的 `translate` 和可选的 `vocabulary`，例如 `vocabulary = "Ctrl+Shift+8"`。保存会试注册新组合，被占用时不写配置。无参数常驻进程重启后正式注册，命令行专项模式仍用 Alt + Q。其他程序可能在两次注册间占用按键，请核对托盘提示。

安装版同页的登录启动开关点击后立即生效，只改当前用户指向本程序的 Glosel 项。不可读或同名项指向其他位置时保留原值。升级已有配置不会自动注册。

「外观」可切换跟随系统、浅色和深色，基础字号范围为 12–20，默认 16。输入本机字体族名后点「校验并预览」，留空或找不到字体时回退到系统字体。主题和字号在设置窗口内即时预览。划词图标保持固定大小。手动编辑时，在 `[appearance]` 下设置 `theme`（`system`、`light`、`dark`）、`font_family` 和 `font_size`。

点「确认保存」后退出并重启常驻进程。变更后的配置会统一格式化，原注释可能丢失。配置已被其他窗口修改时，请重新打开设置。词库页使用本机 ECDICT 包，校验安装后新查询即可使用，不必另存配置。

在项目根目录构建后，可按需生成[离线模板](crates/glosel/src/config.template.toml)。第一条命令不会覆盖已有文件，第二条只校验，不加载凭据、启动托盘或连接服务。

```powershell
.\target\release\glosel.exe --init-config
.\target\release\glosel.exe --check-config
```

配置位于当前数据目录的 `config.toml`。使用 UTF-8 保存，校验通过后退出并重启。文件必须含 `version = 1`。未知字段、重复应用、无效权限或读取失败都会阻止托盘启动，原文件保留。配置中禁止填写密钥。

**从 MVP 升级**　保留原 `provider` 或按下文改用 `order`，两者不能并存。无需添加新版字段。旧配置不会自动启用 AI、服务转交或生词本快捷键。`--init-config` 会创建有效配置，下一次无参启动会跳过引导。要体验首次引导，请在新的 Windows 测试账户中直接无参启动。

| 改动 | 生效时点 |
| --- | --- |
| 登录启动项 | 点击设置开关时独立生效，关闭草稿不会撤销 |
| 托管词库 | 校验并切换成功后的下一次查询 |
| 图标总开关 | 通过常驻进程的托盘或设置保存后立即生效 |
| 应用规则、服务、快捷键、其他窗口外观 | 保存后重启常驻进程。手改文件或独立设置进程保存的图标开关也需重启 |

| `translation.provider` | 无参数常驻时，左击「译」或按 Alt + Q 的查询行为 |
| --- | --- |
| `offline`（模板默认值） | 只查本地英文词典。需另备 ECDICT 数据库，缺库或未命中均提示，不联网 |
| `google-web` | 本地未命中时可请求 Google 网页翻译，原文进入 URL |
| `google-cloud` | 本地未命中时可使用个人 Cloud 凭据请求翻译，可能计费 |

使用 `provider` 时只装配一个普通翻译服务，不发送测试翻译。显式参数 `--dictionary`、`--google-web` 或 `--google` 只覆盖本次服务选择，仍遵守应用拒绝规则。离线与网页模式不读取凭据。Cloud 在启动时读取一次 Windows 普通凭据 `Glosel/GoogleTranslation/v2`，缺失或格式无效时提示[配置方法](docs/google-translation.md)并退出，不会切换到网页服务。

有配置且无参数启动时，`[icon]` 下的 `enabled` 默认开启。自动预览仅走 UIA，候选暂存在内存，不查词典、不模拟复制、不请求翻译。设为 `false` 或把程序文件名加入 `excluded_apps` 可禁用全部或指定程序的预览，重启后生效。显式指定 `--dictionary`、`--google-web`、`--google` 时也只按快捷键取词。上述常驻模式都支持外部点击、滚动或切窗收起弹窗。

`[[apps]]` 中填入真实的完整程序路径和 `selection = "deny"` 可同时禁止该应用的预览和快捷键取词。已配置时，无法核实应用身份也会停止取词。无参数常驻时，Alt + Q 优先读取 UIA。仅当 `selection.copy_enabled = true` 且完整路径对应的 `copy` 为 `vscode`、`edit` 或 `edge-pdf`，才可按[专用条件](docs/safe-copy.md)尝试一次回退。

**复制结果外发**　已有的 `allow_copy_upload = true` 在重启后会生效。选择在线服务时，符合[外发条件](docs/safe-copy.md#复制结果联网)的复制结果在词典未命中或未安装时可能发往所选服务。开启按序翻译后，多个服务都可能收到原文。网页服务的 URL 含原文，Cloud 与兼容服务可能计费。可先用 `--check-config` 查看符合条件的规则数。只允许复制、本地查词时保留 `false`，该字段不影响 UIA。详见[配置字段](docs/phase-1.md#toml-配置)。

### 多服务配置

[v0.6 验收报告](docs/phase-2-ai-acceptance.md)列出 Google 与 AI 各组合的请求顺序、旧配置兼容性、回环结果和真实服务待验项。

已有单服务配置可原样保留。使用多服务时，删除或注释 `[translation]` 里的 `provider`，用 `order` 从左到右指定启用顺序。下面是独立的最小示例，合并到现有文件时保留一份 `version` 和一个 `[translation]`。

```toml
version = 1

[translation]
order = ["local-ai", "google-web"]
allow_fallback = false

[[translation.openai]]
id = "local-ai"
base_url = "http://127.0.0.1:8080/v1"
model = "example-model"
system_prompt = "请将用户提供的原文翻译为简体中文，只输出译文。"
stream = true
```

**按顺序翻译需要明确授权。** `allow_fallback` 默认为 `false`。关闭时沿用原行为，首项为 Google 时只使用该服务，首项为 AI 时只查本地。单独的 Google、词典和连接测试命令始终只使用指定服务。

核对每个服务的地址、模型和费用后，若允许把同一原文交给列表中的服务，可设 `allow_fallback = true`，运行 `--check-config` 和 `--check-credentials` 后重启。此开关需要非空 `order`。**只想发给一个 AI 时请把列表缩为该服务一项，再开启此开关。** 弹窗中的“服务 2”对应配置列表第二项，即使前一项缺少凭据也不重新编号。

- 开启后，仅在用户触发查询且本地词典缺失或未命中时按顺序使用可用服务。缺少凭据的服务会被跳过。以上示例开启后，若本机 AI 没有凭据，原文可直接发到 Google 网页接口。网页请求 URL 含原文，个人密钥服务可能计费。受限复制仍需单独匹配应用和 `allow_copy_upload` 授权。
- 遇到超时、断流、网络故障或服务暂时不可用时才尝试下一项，每项最多一次。权限、配额、限流、暂停、无效输入或坏响应会停止本轮。Google 网页与 Cloud 不能在同一轮互转，遇到受限候选即停止。切换时清空前一项的片段，完整成功后才能复制。
- 流式正文到达后，标题栏显示来源和“翻译中…”。按 Esc、切换窗口或重新划词会取消旧查询。AI 服务各自保留最多 32 条完整译文，原文和译文合计超过 32 KiB 时仍显示全文，但不缓存。缓存只在当前实例内生效，退出即清空。命中备用服务缓存前，仍会先尝试排在它前面的服务。

- `order = []` 表示纯离线。只定义服务不会启用它，未列入顺序的服务保留配置。禁止重复名称、未定义引用和混用 `provider` 与 `order`。
- 每个兼容服务单独写一段 `[[translation.openai]]`。必填 `id`、`base_url` 和 `model`。标识使用小写英文字母、数字、短横线或下划线，避开三个内置名称。模型名不能含空白。省略 `system_prompt` 时使用示例中的中文提示词，省略 `stream` 时默认关闭。
- 地址使用 HTTPS，本机回环 IP 或 `localhost` 可用 HTTP。填写 API 根地址，保留必要的版本路径。地址不可包含用户信息、查询参数或片段。相同地址与模型的组合不可重复。不要把密钥放进任何字段。
- 用 `--check-config` 查看单服务模式下的 `provider`、已列入顺序的数量 `enabled_services` 和当前不会运行的数量 `pending_services`。该命令不测试连接、不检查密钥、不修改配置。

### 独立服务凭据

使用上面的示例时，先核对服务地址，再在工程根目录运行以下命令。将 `local-ai` 换成已启用的服务 ID。

```powershell
.\target\release\glosel.exe --credential-target local-ai
```

该命令只显示 Windows 普通凭据地址，不读取密码。打开控制面板 → 凭据管理器 → Windows 凭据 → 添加普通凭据，地址填命令输出的完整一行，用户名填 `Glosel`，密码填该服务的个人 API Key。修改或删除也在此处操作。不要把密钥写入配置、命令行或日志。

- AI 凭据按服务 ID 和规范化后的完整 Base URL 区分。切换 ID、主机、协议、端口或路径后，重新查询地址并单独配置。仅改模型、提示词、流式开关或顺序时沿用该服务原有凭据。程序不会迁移或删除旧凭据。
- `google-cloud` 沿用 `Glosel/GoogleTranslation/v2`，`google-web` 无需凭据。未启用的服务不能按 ID 查询。
- 主动运行 `.\target\release\glosel.exe --check-credentials` 按顺序检查本地凭据。缺少、无法读取或格式无效时按序号提示并跳过。输出的 `ready` 包含免密钥服务，全部不可用或纯离线时返回失败。该命令不会连接服务，不能证明密钥已获授权。

### 主动测试单个服务

**此命令会发送公开英文样例，使用个人密钥时可能计费。** 先核对 `config.toml` 中所选 ID 的目标地址和模型，再单独运行下列命令。测试本机兼容服务时，请确认监听回环端口的程序可信，并为它单独配置凭据。

```powershell
.\target\release\glosel.exe --check-service local-ai
```

可将 `local-ai` 替换为任一已启用的服务 ID，包括 `google-web` 和 `google-cloud`。测试只向指定服务发送一次 `Read at your own pace.`，不会读取选区或剪贴板。缺少对应凭据、请求失败或超时会停止，不重试、不切换服务。

AI 检查向配置的 Base URL 追加 `/chat/completions`，用配置的模型、固定的简体中文翻译指令和 `stream = false`，不发送自定义提示词。9 秒超时，响应最多 64 KiB，禁用代理和重定向。成功表示收到符合基本结构的非空回答，不能证明流式协议和实际翻译质量。Google 使用原有适配器检查英文识别和中文正文。输出只报告类别、服务序号、耗时和结果，不打印请求正文、回复、完整 URL 或密钥。

### 本地英文单词和短语

已有 [ECDICT 精简库](docs/source-acceptance.md)时，可先运行 `.\target\release\glosel.exe --check-dictionary` 检查词库，再运行 `.\target\release\glosel.exe --dictionary`。选中英文单词或短语按 **Alt + Q**。未命中或词库异常时显示提示，不联网、不读取密钥。此模式不提供整句翻译。

图标与快捷键共用[文本分类规则](docs/phase-2-tasks.md#p2-12-文本分类与-b02-离线验证)。英语单词和最多 5 词的短语候选查本地词典，先精确匹配，再尝试无歧义的原形。独立标识符按拆分后的词数判断，例如 `user_name` 可查 `user name`。命中才显示词典结果。明显短句、非英语字符组成的文本及超过 5 词的输入跳过词条查询。

已配置在线服务且允许联网时，进入普通翻译的查询先查所选服务的内存缓存，缓存未命中才发请求。翻译只去掉原文首尾空白，保留标点和换行。词库打不开、缺表或查询报错时仍会停止查询，不发送选区。手动替换独立词库文件后请重启 Glosel。托管更新见[本地词库更新](#手动检查和更新本地词库)。

### 收藏英语词条

本机 ECDICT 的单词或短语显示完整释义后，点击「收藏」即可保存。再次查词时点击「收藏」会核对已有记录，重复项保留首次释义和时间。看到收藏成功或重复提示后，可点「取消收藏」移除该记录。改选或关闭弹窗不撤销已提交的写入。普通翻译和回环词典不显示此入口。

运行 `.\target\release\glosel.exe --vocabulary` 打开独立生词本。输入英文片段或中文释义后按 Enter 或点「搜索」，按 Esc 清空搜索。点击「最新优先」切换时间顺序。选择词条查看详情，点「删除」后还需确认。在另一个进程收藏后，点「刷新」可更新当前页。

运行 `.\target\release\glosel.exe --check-vocabulary` 会创建或迁移当前数据目录的 `vocabulary.sqlite`，报告结构版本、条数和只读状态。该命令不联网，不读取配置或输出词条。普通查询不会创建生词本。详见[生词本数据约定](docs/vocabulary.md)。

### 导入与导出

在生词本窗口点「导入」选择 UTF-8 CSV 或 JSON 文件。点击「导出全部 CSV」或「导出全部 JSON」后选择新文件名，保存范围是全部收藏，文件格式由扩展名决定。导出不覆盖已有文件。也可使用命令行。

```powershell
.\target\release\glosel.exe --export-vocabulary .\glosel.json
.\target\release\glosel.exe --import-vocabulary .\glosel.json
.\target\release\glosel.exe --export-vocabulary .\glosel.csv
```

重复项保留原记录。可识别的坏记录会被跳过，导入结束后报告新增、重复和无效数量。无法识别文件结构或遇到不支持的版本时不导入，数据库写入失败时整批回滚。导出含原文和释义，请妥善保管。

### Windows 系统朗读

结果完整显示后，单词可点「英式」或「美式」，短语和已识别原文语言的普通翻译可点「朗读原文」。普通翻译朗读隐藏原文。仅展示时不下载或合成。点「停止」、切换口音或收起弹窗可中止播放。

在设置的翻译页「发音与朗读」分别开启词典录音或 Piper，保存后重启。也可在 `config.toml` 启用下列选项。两项默认关闭，失败时回退 Windows。

```toml
[speech]
free_dictionary = false
piper = false
```

- **单词录音**　仅在允许联网的翻译模式和选区下，点击对应口音才把英语单词放入 `api.dictionaryapi.dev` 的请求 URL。随后按来源编号访问 `commons.wikimedia.org`，从 `upload.wikimedia.org` 请求该词的录音。录音不缓存。点击作者和许可名可查看原文件页及许可。离线配置和受限选区不访问录音服务。
- **Piper**　支持 `en` 和 `en-US` 的短语、句子和长文。需在启动前将 `GLOSEL_PIPER_DIR` 设为可信的本地绝对路径。该目录包含虚拟环境的 `Scripts\python.exe`、Piper 1.9.1、`en_US-ljspeech-medium.onnx` 及同名 `.onnx.json`。不会自动安装模型。超过 8,192 字节或含音素控制标记的原文直接走系统语音。见[安装、验收与许可](docs/phase-2-voice-sources.md)。

系统合成优先使用 WinRT，英语缺音色时再检查 SAPI 桌面的 Hazel、Zira 和 David。单词需匹配 `en-GB` 或 `en-US`，缺音色时弹窗提示所需标签，程序不会改动系统设置。运行 `cargo run --offline --locked -p glosel-platform --example speech_probe -- --runtime` 可无声核对公开样例的系统合成及缓存复用。三个中文音色及取消记录见 [Windows 语音补测](docs/phase-2-windows-speech.md)。

点击朗读或口音按钮时，主程序按需启动同一 EXE 的本地语音子进程，通过匿名管道传递原文、语言和操作。成功播放的系统和 Piper 合成音频仅在该子进程内存中缓存，最多 8 条，合计最多 4 MiB 音频。重复朗读可复用缓存，收起弹窗、停止当前播放、播放失败或退出时释放子进程和缓存。原文超过 4,096 字节或单条音频超过容量时不缓存。取消或失败不写入缓存。

### 本机模拟 Collins

仅用于联测，默认关闭。无参常驻且选用在线翻译时，可在 `[translation]` 中设置 `collins_loopback_port = 8765`，改成受信任的本机服务端口并重启。只在明确查询、允许外发且 ECDICT 缺库或未命中时，将规范化后的英文单词或短语发给该端口。**词典失败、超时或未命中时，普通翻译仍可能向获准的在线服务发送原文。** 仅做离线联测请运行 `cargo test --locked --offline -p glosel collins`，测试中的翻译服务也在本机。

模拟协议使用 `POST http://127.0.0.1:8765/dictionary`，发送 `{"query":"unknown phrase"}`，示例答复为 `{"headword":"unknown phrase","senses":[{"pos":"n.","meaning":"示例义项"}]}`，可选字段 `uk` 和 `us` 表示音标。弹窗标注「Collins · 本机模拟」。未连接真实 Collins，也不缓存词条。删除端口设置并重启即可关闭。

### 手动检查和更新本地词库

开发版只接受可信的本机目录或 `http://127.0.0.1:端口` 回环源。准备独立目录，放入一个已有的 `ecdict-p03.sqlite` 精简库副本。在该目录首次制作 `manifest.json` 时，可用 PowerShell 7 执行下列命令。后续新版本需增大版本号。清单中的摘要用于核对文件完整性，不能证明来源可信。

```powershell
$db = Get-Item -LiteralPath .\ecdict-p03.sqlite
@{ version = 1; bytes = $db.Length; sha256 = (Get-FileHash -LiteralPath $db.FullName -Algorithm SHA256).Hash } |
    ConvertTo-Json | Set-Content -LiteralPath .\manifest.json -Encoding utf8NoBOM -NoClobber
```

在项目根目录执行以下命令，将示例目录换为实际来源。检查只读取清单，更新命令独立运行，无须启动托盘。

```powershell
.\target\release\glosel.exe --check-dictionary-update C:\Example\ECDICT
.\target\release\glosel.exe --update-dictionary C:\Example\ECDICT
.\target\release\glosel.exe --check-dictionary
```

托管词库位于当前数据目录的 `dictionaries` 子目录，优先于 EXE 旁的手动词库。按版本和摘要单独存放，校验及重开成功后才切换 `active.json`，下一次显式查询生效。旧版本文件保留，暂不自动清理。首次安装前，托管版本显示 0。此功能不会自动检查更新或访问公共发布站。

常驻启动时，Glosel 会在后台校验并预先打开已安装的托管库，以减少首次查词等待。预开不读取选区，不联网。首次打开托管库、切换版本或检测到文件大小或修改时间变化时，Glosel 会重新核对 SHA-256。`--check-dictionary` 也会核对托管库摘要。校验失败会阻止该次查询外发，请从可信来源安装经校验的更高版本。请勿手动修改托管文件。

### 可选的 Google 在线模式

在项目根目录执行 `cargo build --locked --release -p glosel` 后，选用下表中的一个命令。下表的在线命令行模式下 **Alt + Q 可能将当前选区发送给选定服务**，取词仅使用只读 UIA。检查模式仅发送固定英、日样例，首条失败即停止。两条路径互不切换。

| 服务 | 常驻翻译 | 固定样例检查 |
| --- | --- | --- |
| Google Translate 网页接口，免密钥 | `.\target\release\glosel.exe --google-web` | `.\target\release\glosel.exe --check-google-web` |
| [Google Cloud Basic v2](https://cloud.google.com/translate)，BYOK，可能计费 | `.\target\release\glosel.exe --google` | `.\target\release\glosel.exe --check-google` |

两种在线模式均优先使用本地词典命中结果和各自的内存缓存，未安装词库时可能直接联网。网页模式参考 Zotero PDF Translate 的默认 Google 服务。**网页请求使用 GET，选区原文会进入 URL**，请勿选中敏感内容。本机曾通过英、日整句桌面验证，[Phase 3 复测](docs/phase-3-services.md#p3-33-网页限流与翻译回环)首条即收到 HTTP 429，已停止。Cloud 需先完成[个人密钥配置](docs/google-translation.md)。AI 服务的启用方式见[多服务配置](#多服务配置)。

### VS Code 与 Edge PDF 取词

如果 VS Code 里文字已高亮，但没有「译」图标，按 Alt + Q 也提示未读到选区，可以在 VS Code 设置中搜索 `editor.accessibilitySupport`，将它设为 `on` 后重新划词。这会启用读屏优化，可随时恢复原设置。Glosel 不会修改编辑器设置。Windows 11 上的[同配置实测](docs/phase-3-selection.md)表明，保留受限模式和禁用模拟复制也能读取样例选区。

Edge 内置 PDF 的末词或跨行选区可能与屏幕高亮不一致。遇到「无法确认 PDF 选区」时，先试单行重新选择，或用 Chrome 打开同一文件。此时 Glosel 不提交查询。

### 离线取词实验

**默认关闭模拟复制。** Chrome 内置 PDF 的混合换行修复默认生效。Edge 内置 PDF 选区无法确认时，可用 `--copy-edge-pdf` 试验定向复制。VS Code 可先配置只在编辑器有选区时生效的 F24，再用 `--copy-vscode` 启动。经典 Edit 可单独用 `--copy-edit 应用.exe` 试验。这三个专项命令互斥，均不发送 Ctrl+C。请先阅读[配置、手动验证步骤和剪贴板风险](docs/safe-copy.md)，只用公开样例测试。

若看到「剪贴板恢复未确认」，请在粘贴前先检查剪贴板。目标应用可能在超时后才写入。即使已经关闭弹窗，也可悬停查看[托盘警告](docs/safe-copy.md#恢复边界)。

## 验证

**[工作区离线回归](docs/phase-2-tasks.md#p2-61-离线回归检查)**　在 Windows x64、PowerShell 7.2 及以上使用与 [GitHub Actions](.github/workflows/ci.yml) 相同的脚本。首次准备工具链和依赖需要联网，准备好后只需运行最后一行。

```powershell
rustup show active-toolchain
cargo fetch --locked --target x86_64-pc-windows-msvc
./scripts/check-phase1.ps1
```

脚本检查格式、Clippy 和工作区测试，逐项核对 A01–A13、B01–B21、C01–C12、C15–C16、C18、C21–C22 的离线代表用例，复算 Phase 0 至 Phase 3 的历史归档。网络测试仅使用本机回环服务和模拟凭据。桌面、系统剪贴板、外部词库及设备专项默认跳过。详见[稳定性与隐私回归](docs/phase-3-stability.md)。

只复核 MVP 数据可运行 `./scripts/check-mvp.ps1`。它读取 [55 条桌面记录](docs/phase-1-desktop.csv)和[性能归档](docs/phase-1-performance.md)，无需 Rust、联网或真实词库。A14 的三组查询后空闲平均专用工作集为 36.17–38.40 MB。分钟级采样未覆盖全天运行。

### 原型与专项记录

**[Phase 0 总体验收](docs/phase-0-acceptance.md)** 汇总四项原型的结果、版本、限制和 MVP 复测项。用 PowerShell 7.2 及以上运行 `./scripts/check-phase0.ps1`，可离线核对四项归档。该命令不启动桌面程序，不请求在线服务。

**[P0-3 翻译与数据源验收](docs/source-acceptance.md)** 已验证 ECDICT 本地建库、查询及本机中文语音合成。运行 `./scripts/check-p03.ps1` 可离线复算 1,210 次查询。英文单词查询已接入主程序，Windows 系统朗读已接入，探针可独立检查合成。

**[P0-3.1 默认翻译选型](docs/default-translation.md)** 记录 Cloud 选型及离线模型对照。`./scripts/test-google-translation.ps1` 默认仅测模拟响应，`./scripts/check-p031.ps1` 离线复算独立英译中模型的性能数据。

**[P0-3.2 Google 接入](docs/google-translation.md)** 已接入 Rust 客户端、Windows 普通凭据读取和弹窗。运行 `cargo test --locked --workspace` 离线验证。Cloud 真实授权待测。

**[P0-3.4 同机翻译对照](docs/zotero-comparison.md)** 同一公开句子在 Zotero 的 CNKI 和 Google 均得到中文，Glosel 网页模式返回 429。尚未确定限流原因。

**[P0-3.5 限流定位](docs/translation-diagnosis.md)** 固定美式英语后仍收到 HTTP 429，未提供等待时间。`.\target\release\glosel.exe --check-google-web-en` 仅发送一条公开英文样例并输出脱敏诊断。遇到 429 请停止测试。

**[P0-3.6 服务可用性与降级策略](docs/translation-availability.md)** 限流、拒绝访问或连续故障会暂停新请求。暂停时仍能查本地词典和已有缓存。提示显示本次查询时的剩余等待时间，到期不自动重试。

**[P0-3.7 真实翻译闭环](docs/translation-acceptance.md)** 记事本中英、日选区均成功显示中文。`--check-google-web-window` 仅允许两条公开样例逐条进入网页翻译，默认按 Esc 退出。开启 [A14 计时](docs/phase-1-performance.md#复核与复测)时，Esc 收起并停止查询，启动满 180 秒退出。

**[P0-4 请求调度与性能验收](docs/scheduling-acceptance.md)** 使用模拟引擎验证取消、乱序、超时和回退。运行 `cargo test --locked -p glosel-engine --test scheduling` 可离线复测。构建发布版并关闭其他 Glosel 实例后，运行 `./scripts/measure.ps1` 测量 40 次查询，或用 `./scripts/measure.ps1 -Long` 做约 3 分钟的分轮测量。两者均会在当前桌面显示公开示例并自动退出。

**[P0-1 窗口交互与兼容性验收](docs/window-acceptance.md)** 已覆盖 Windows 11 单屏 125% 下的焦点、拖动、滚动、选字复制和 Esc。Windows 10、其他缩放和异 DPI 双屏仍需实机验证。运行 `./target/release/glosel.exe --check-window` 可打开任务栏可见的交互样例，支持[弹窗交互检查](docs/phase-1-tasks.md#p1-63-弹窗内外事件关闭行为与焦点保持)。按 Esc、外部点击、外部滚动或切窗会退出，最长运行 5 分钟。只有点击复制按钮才会写入剪贴板。

**[P0-2 取词兼容性验收](docs/selection-acceptance.md)已通过 Windows 11 原型验证。** 报告包含应用矩阵、回退限制和[139 条只读回归记录](docs/selection-acceptance.csv)。运行 `./scripts/check-p02.ps1` 可离线核对归档数据。

[取词稳定性验证](docs/selection-stability.md)覆盖连续改选、取消、失焦、迟到结果及剪贴板竞争写入。使用 `--check-uia` 可只读复测 Alt+Q 弹窗。

[PDF 取词兼容性修复](docs/pdf-selection.md)记录了 Chrome 跨行、Edge 末词与跨行边界的实测结果及限制。

[真实应用性能验证](docs/real-app-performance.md)分别记录了 Chrome、Edge、Word、VS Code 和内置 PDF 阅读器的取词耗时、正确性及失败原因。

[取词性能专项](docs/selection-performance.md)记录了只读 UIA、经典 Edit 回退和 Alt+Q 的首次及连续取词耗时，并提供[逐次数据](docs/selection-timings.csv)。真实剪贴板测试需单独运行。

[取词兼容性记录](docs/selection-compatibility.md)包含逐应用实测结果和样例复测命令。[剪贴板安全性专项](docs/clipboard-safety.md)记录多格式恢复、跳过条件与跨进程复制测试。[原型记录](docs/phase-0.md)包含性能基线和未验证项。另见[需求](docs/requirements.md)、[架构](docs/architecture.md)和[路线图](docs/roadmap.md)。
