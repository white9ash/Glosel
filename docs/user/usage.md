# Glosel 使用手册

[返回项目首页](../../README.md) · [首次使用](#首次使用) · [本地配置](#本地配置) · [翻译服务](#翻译服务) · [词典与生词本](#词典与生词本) · [朗读](#windows-系统朗读) · [取词排查](#vs-code-与-edge-pdf-取词)

首次试用请先选[运行方式](installation.md#选择运行方式)。升级前查看[变更日志](../../CHANGELOG.md)并[备份数据](installation.md#升级前备份)。启用在线服务前请核对[配置与隐私](privacy.md)。遇到问题可查[应用与服务的实测范围](troubleshooting.md)。

下文的 PowerShell 命令从仓库根目录执行。先按[快速开始](../../README.md#快速开始)构建程序。使用安装版或便携版时，将命令中的程序路径换成实际路径。

## 首次使用

无参数启动且没有配置时显示首次引导。默认仅查本地词典，模拟复制关闭。程序会检查现有词库。若提示可用，直接保存即可。没有词库时，请[选择本机 CSV 建库或安装已有词库包](#准备离线词库)。选择 Google 网页翻译或 Google Cloud 前请核对[原文发送范围和费用](#本地配置)。

选用 Google 网页或 [Cloud Translation API](https://cloud.google.com/translate) 时，译文由 Google Translate 自动生成。词库、翻译、录音和本地语音的费用、署名及分发限制见[来源与交付清单](../source-acceptance.md#p3-31-来源与交付清单)。

保存前不会监听划词或快捷键。点「取消」或关闭引导可直接退出。选择词库后，点「安装并进入托盘」才会校验并安装。校验失败可重新选择。**没有词库且跳过安装时，离线模式无法查词。** 之后可在常驻查词的缺库弹窗点「安装词库」，或右击托盘图标进入「设置 → 词库」。在线模式下缺库时，查询可能直接向所选服务发送原文。

**登录启动**　安装版和无便携标记的源码版首次引导默认开启「登录 Windows 时自动启动」。如不需要，请点「已开启」切换为「已关闭」再保存。保留开启状态会尝试为当前 Windows 用户注册当前程序。便携版不管理登录启动。已有有效配置启动时直接进入托盘，不弹引导，不新增登录启动项。损坏配置会阻止启动并保留原文件，修正后可在程序目录运行 `.\glosel.exe --check-config` 复查。显式命令不会触发引导。

**升级提醒**　无参数常驻时，左击「T」并复核通过后，与 Alt + Q 共用所选服务。**已有在线配置也会生效**，未命中词典和缓存的选区可能发给 Google 或已授权的兼容服务。网页请求 URL 含原文，Cloud 与兼容服务可能计费。请先核对[服务顺序和转交授权](#多服务配置)。只需本地查词时选用 `offline`。仅划词或看到图标时不会查库、模拟复制或联网。见[双入口联测](../archive/phase-1/phase-1-tasks.md#p1-54-图标与-alt--q-统一提交)。

## 运行

需要 Windows x86_64、Rustup、Visual Studio 的 MSVC C++ 工具和 Windows SDK。在工作区根目录执行以下命令。

```powershell
cargo run --locked --release -p glosel -- --demo
```

在示例中拖动标题、滚动正文、选中部分文字并点击复制。按 Esc 退出示例。复制会主动写入系统剪贴板。

弹窗顶部左侧显示来源，可按住这里拖动。右侧的星形按钮用于收藏，双页图标用于复制，悬停可查看操作名称。复制后图标变为对勾，约 1.5 秒后恢复。

单词下方的英、美两组按钮各自包含口音、对应音标和扬声器。每组默认显示第一个音标，`+1` 表示还有一个读音，`+2` 表示还有两个。将鼠标停在音标或标记上可查看其余读音，移开后收起。点组内任意位置即可播放该口音，当前按钮会高亮。没有对应音标时，按钮显示「英式」或「美式」。只有通用音标时单独显示一次。

词典提供义项词性时，词性与释义分列，仍可跨行选字。短语和支持朗读的译文在底部显示「朗读原文」。

弹窗高度随内容变化，最高 420 逻辑像素，长文在正文区滚动。拖动标题后，后续结果会在当前位置展开，靠近工作区底部时优先缩短正文区。鼠标移远、长时间停留、内部选字和滚动都不会关闭结果窗。常驻模式下，外部点击、外部滚动、切换窗口、重新划词或按 Esc 会收起结果窗。

结果完整返回后才显示复制按钮。有选区时复制选中部分，否则复制全文，均不含来源标识。取词中、查询中、空选区和错误提示都不能复制。点击复制会覆盖系统剪贴板，原内容不会自动恢复。见[双入口实测与复制验证](../archive/phase-1/phase-1-tasks.md#p1-64-翻译结果来源标识复制与连续查询联测)。

```powershell
cargo run --locked --release -p glosel
```

常驻模式下，在外部应用拖选或双击选词。启用图标且支持 UIA 的应用中，合格选区最早在松开鼠标 200 ms 后出现「T」。左击后重新核对选区，未变化才按配置发起查询。图标没有停留时限，移远、按键、滚动或切换窗口会取消。也可以直接按 **Alt + Q** 读取当前选区，跳过图标过滤。按 **Esc** 收起结果窗。

无参数常驻时，左击托盘打开生词本，右键菜单依次为「启用划词图标」「生词本」「设置」「启动 VS Code（读屏优化）」「关于 Glosel」「退出」。中键打开配置目录。托盘切换和常驻设置页保存后立即更新图标开关，其他取词权限和排除规则重启后生效。此进程内重复打开设置或生词本会激活已有窗口。翻译快捷键被占用时，托盘会提示不可用，仍可通过设置更换。专项命令保留左键示例、右键退出。

### 应用版本

从托盘右键菜单选择「关于 Glosel」，或运行 `glosel.exe --about` 查看版本。`glosel.exe --version` 和 `-V` 输出同一版本。正式发布渠道为 [GitHub Releases](https://github.com/white9ash/Glosel/releases)。

点击「检查更新」才会匿名查询最新正式版，检查中可以取消，失败后可重试。发现新版时点击「打开发布页」，在浏览器中自行选择下载。Glosel 不会自动下载或安装，也不会在检查时发送选区或翻译凭据。详见[手动检查更新](../developer/phase-3-releases.md#p3-72-手动检查更新)。

### 安装版与便携版

两个版本都需要 x64 Visual C++ 运行库。若提示缺少 `VCRUNTIME140.dll`，请按[微软说明](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)安装或修复 x64 v14 运行库。

便携 ZIP 根目录提供 `LICENSE.txt` 和 `THIRD-PARTY-NOTICES.txt`。要查看当前版本的声明，在程序目录运行 `.\glosel.exe --licenses`。分发版包含完整的依赖索引和许可文本，直接用 Cargo 编译的开发版仅含项目许可和[第三方声明摘要](../third-party.md)。这个命令不读取个人配置，也不会联网或启动托盘。

**当前用户安装原型**　[构建与验收说明](../developer/phase-3-distribution.md#p3-63-当前用户安装原型)给出 NSIS 工具包和校验步骤。程序固定安装到 `%LOCALAPPDATA%\Programs\Glosel`，通过开始菜单打开。安装过程不启用登录启动，首次引导中可关闭默认勾选的登录启动。退出托盘后从 Windows「已安装的应用」卸载，保留设置、收藏、词库和 Windows 凭据。安装包尚未签名。[Windows 10 虚拟机手测](../developer/phase-3-distribution.md#windows-10-虚拟机反馈)已通过重启、同版重装和卸载保留数据检查。

安装版升级前请先退出并备份用户数据。升级中断后请用同一目标包重试。最初的 P3-6.3 原型使用旧卸载格式，需要先卸载再安装，详见[安装升级与恢复](../developer/phase-3-distribution.md#p3-64-安装升级与恢复)。

**便携预览包**

已有预览包时，先[核对摘要并解压](installation.md#校验与首次启动)，双击 `Glosel\Demo.cmd` 可离线体验内置样例。它只运行同一目录的 `glosel.exe --demo`。单击「复制」会覆盖系统剪贴板。按 Esc 退出演示。实际查词需另备词库或选择在线服务。

要自己打包，请按[开发预览包](../developer/phase-3-releases.md#开发预览包)准备依赖。仅运行预览包无需 Python 或 Rust。

将 ZIP 完整解压到可信、可写的本地目录，打开 `Glosel\glosel.exe`。包内不含词库，可在首次引导选择本机词库包。升级时先从托盘退出，备份完整便携目录。在同一磁盘的另一个空目录解压新包，核对完整性后只替换主程序，详见[便携升级与恢复](../developer/phase-3-distribution.md#p3-64-便携升级与恢复)。请勿转发使用过的目录。

未带标记的程序沿用 `%APPDATA%\Glosel`。在独立可写目录中，将空文件 `glosel.portable` 与 `glosel.exe` 放在一起即可使用便携模式。配置、收藏和托管词库写入程序旁的 `GloselData`，不管理登录启动。移动时退出程序并整体移动目录。两种模式不会互相复制数据。检查配置时可通过 `portable=true` 确认便携模式。

同一用户会话内只能运行一个托盘实例。两种模式都使用当前 Windows 用户的凭据管理器，匹配的服务可能使用已有密钥。密钥不会写入便携目录。详见[目录与兼容规则](../developer/phase-3-distribution.md)。

## 本地配置

右击托盘选择「设置」，或运行 `.\target\release\glosel.exe --settings` 单独打开设置。独立进程的配置变更需要重启常驻进程才能加载。在「取词与权限」中调整图标、排除的程序文件名和按完整路径匹配的规则。新增应用默认禁止取词。已有复制授权时须先关闭该应用的复制再改路径。切换复制适配器后要重新允许复制外发。关闭模拟复制总开关会清除所有应用的复制和外发授权。

在「翻译服务」填写服务 ID，拖动左侧手柄或点「上移」调整顺序。展开各 AI 定义的「高级选项」可编辑系统提示词和流式输出，收起时保留修改。AI 定义和启用顺序分开管理。点击「校验并预览」，核对复制授权、外发范围和服务地址。需要密钥时，复制专用凭据地址，在 Windows 凭据管理器中添加普通凭据。点击「测试连接」只测试所选服务，可能计费。仅校验或保存配置不发送测试请求。

「快捷键与启动」可录制翻译键和生词本键，使用 Ctrl 或 Alt，可加 Shift，再按一个字母或数字。录制 Shift 加数字时，按当前键盘布局识别数字行组合。翻译默认 Alt + Q，生词本默认不绑定，可随时清除。文件中对应 `[hotkeys]` 下的 `translate` 和可选的 `vocabulary`，例如 `vocabulary = "Ctrl+Shift+8"`。保存会试注册新组合，被占用时不写配置。无参数常驻进程重启后正式注册，命令行专项模式仍用 Alt + Q。其他程序可能在两次注册间占用按键，请核对托盘提示。

安装版同页的登录启动开关点击后立即生效，只改当前用户指向本程序的 Glosel 项。不可读或同名项指向其他位置时保留原值。升级已有配置不会自动注册。

「外观」可点击缩略图切换跟随系统、浅色和深色。拖动滑块或点「减小」「增大」调整基础字号，范围为 12–20 px，默认 16 px。底栏「未保存」表示草稿有改动，关闭窗口会放弃这些修改。输入本机字体族名后点「校验并预览」，留空或找不到字体时回退到系统字体。主题和字号在设置窗口内即时预览。划词图标保持固定大小。手动编辑时，在 `[appearance]` 下设置 `theme`（`system`、`light`、`dark`）、`font_family` 和 `font_size`。

点「确认保存」后退出并重启常驻进程。变更后的配置会统一格式化，原注释可能丢失。配置已被其他窗口修改时，请重新打开设置。词库页使用本机 ECDICT 包，校验安装后新查询即可使用，不必另存配置。

在项目根目录构建后，可按需生成[离线模板](../../crates/glosel/src/config.template.toml)。第一条命令不会覆盖已有文件，第二条只校验，不加载凭据、启动托盘或连接服务。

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

| `translation.provider` | 无参数常驻时，左击「T」或按 Alt + Q 的查询行为 |
| --- | --- |
| `offline`（模板默认值） | 只查本地英文词典。需另备 ECDICT 数据库，缺库或未命中均提示，不联网 |
| `google-web` | 本地未命中时可请求 Google 网页翻译，原文进入 URL |
| `google-cloud` | 本地未命中时可使用个人 Cloud 凭据请求翻译，可能计费 |

使用 `provider` 时只装配一个普通翻译服务，不发送测试翻译。显式参数 `--dictionary`、`--google-web` 或 `--google` 只覆盖本次服务选择，仍遵守应用拒绝规则。离线与网页模式不读取凭据。Cloud 在启动时读取一次 Windows 普通凭据 `Glosel/GoogleTranslation/v2`，缺失或格式无效时提示[配置方法](../archive/phase-0/google-translation.md)并退出，不会切换到网页服务。

有配置且无参数启动时，`[icon]` 下的 `enabled` 默认开启。自动预览仅走 UIA，候选暂存在内存，不查词典、不模拟复制、不请求翻译。设为 `false` 或把程序文件名加入 `excluded_apps` 可禁用全部或指定程序的预览，重启后生效。显式指定 `--dictionary`、`--google-web`、`--google` 时也只按快捷键取词。上述常驻模式都支持外部点击、滚动或切窗收起弹窗。

`[[apps]]` 中填入真实的完整程序路径和 `selection = "deny"` 可同时禁止该应用的预览和快捷键取词。已配置时，无法核实应用身份也会停止取词。无参数常驻时，Alt + Q 优先读取 UIA。仅当 `selection.copy_enabled = true` 且完整路径对应的 `copy` 为 `vscode`、`edit` 或 `edge-pdf`，才可按[专用条件](../safe-copy.md)尝试一次回退。

**复制结果外发**　已有的 `allow_copy_upload = true` 在重启后会生效。选择在线服务时，符合[外发条件](../safe-copy.md#复制结果联网)的复制结果在词典未命中或未安装时可能发往所选服务。开启按序翻译后，多个服务都可能收到原文。网页服务的 URL 含原文，Cloud 与兼容服务可能计费。可先用 `--check-config` 查看符合条件的规则数。只允许复制、本地查词时保留 `false`，该字段不影响 UIA。详见[配置字段](../archive/phase-1/phase-1.md#toml-配置)。

## 翻译服务

### 多服务配置

[v0.6 验收报告](../archive/phase-2/phase-2-ai-acceptance.md)列出 Google 与 AI 各组合的请求顺序、旧配置兼容性、回环结果和真实服务待验项。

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

### 可选的 Google 在线模式

在项目根目录执行 `cargo build --locked --release -p glosel` 后，选用下表中的一个命令。下表的在线命令行模式下 **Alt + Q 可能将当前选区发送给选定服务**，取词仅使用只读 UIA。检查模式仅发送固定英、日样例，首条失败即停止。两条路径互不切换。

| 服务 | 常驻翻译 | 固定样例检查 |
| --- | --- | --- |
| Google Translate 网页接口，免密钥 | `.\target\release\glosel.exe --google-web` | `.\target\release\glosel.exe --check-google-web` |
| [Google Cloud Basic v2](https://cloud.google.com/translate)，BYOK，可能计费 | `.\target\release\glosel.exe --google` | `.\target\release\glosel.exe --check-google` |

两种在线模式均优先使用本地词典命中结果和各自的内存缓存，未安装词库时可能直接联网。网页模式参考 Zotero PDF Translate 的默认 Google 服务。**网页请求使用 GET，选区原文会进入 URL**，请勿选中敏感内容。[本机复测](../developer/verification.md#c10网页翻译)中，命令行英日样例通过后，记事本划词仍遇到 HTTP 429。遇到限流请暂停请求，等待期间仍可离线查词。Cloud 需先完成[个人密钥配置](../archive/phase-0/google-translation.md)。AI 服务的启用方式见[多服务配置](#多服务配置)。

## 词典与生词本

### 准备离线词库

**第一次安装**　仓库和预览包均不含词库。已有指定版本原始文件时可直接从第 2 步开始。

1. 在引导或「设置 → 词库」点「打开 ECDICT 页面」，浏览器将打开 [GitHub 上的指定版本](https://github.com/skywind3000/ECDICT/tree/39cfb9672c0906b63569e0453c2e6abfb9ab182a)。打开 `ecdict.csv`，下载原始文件（Download raw file），同时保留该版本的 `LICENSE`。请勿用表格软件重新保存。
2. 引导中点「选择 ecdict.csv」，选中原文件，再点「安装并进入托盘」。在设置中点「选择 ecdict.csv 并建库」，选定后立即开始，无需另存设置。Glosel 在本机校验文件、建库并试查，不需要 Rust 或手动生成清单。
3. 在记事本输入并选中 `bilingual`，按 **Alt + Q**，释义应含「双语的」。在设置中补装后无需重启，重新选词查询即可。安装不会重新提交先前选区。

**其他方式**

- **已有托管词库**　CSV 仅用于首次建库，生成托管版本 1。更新请使用版本号更高的词库包。
- **开发用词库**　也可按[命令行建库步骤](../source-acceptance.md#生成本地-ecdict-精简库)在本机生成 `target/p03/ecdict-p03.sqlite`。
- **已有词库包**　在首次引导或「设置 → 词库」选择包含 `manifest.json` 与 `ecdict-p03.sqlite` 的可信目录。仅有精简库时，可按[本地词库更新步骤](#手动检查和更新本地词库)制作清单。

使用默认的 `target/release` 或 `target/debug` 目录运行非便携版时，程序优先使用托管词库，其次查找程序旁的精简库，最后才会读取 `target/p03`。如果只生成了开发用词库，在引导中跳过词库包安装即可。便携版不会读取 `target/p03`。

### 离线英美音标

已有 ECDICT 时可以单独补装音标库。查词和建库都在本机完成，Glosel 不会自动下载数据。

1. 打开「设置 → 词库 → 打开 IPA Dictionary」，从[指定版本](https://github.com/open-dict-data/ipa-dict/tree/972cd67dd5f96bc5660e28070cde26e3928abcd7/data)分别下载 [en_UK.txt](https://raw.githubusercontent.com/open-dict-data/ipa-dict/972cd67dd5f96bc5660e28070cde26e3928abcd7/data/en_UK.txt) 和 [en_US.txt](https://raw.githubusercontent.com/open-dict-data/ipa-dict/972cd67dd5f96bc5660e28070cde26e3928abcd7/data/en_US.txt)。保留[来源和许可说明](../source-acceptance.md#独立离线音标库)，将两个原文件放在同一目录，不要重新保存。
2. 点击「选择音标文件目录」并选中该目录。也可运行 `.\target\release\glosel.exe --install-ipa "C:\Example\ipa"`。程序校验原文件后生成独立数据库，安装失败会保留旧库。
3. 从托盘退出并重新启动 Glosel。选中 `water` 按 **Alt + Q** 检查英、美两组音标。按 `--check-dictionary` 检查时，日志中的 `both=true` 表示样例 `bilingual` 两种音标均可用。

音标库优先使用当前数据目录下的 `dictionaries\ipa-dict.sqlite`，该文件不存在时读取程序旁的同名库。单独更新 ECDICT 不会覆盖音标库。音标以命中词头为准，例如 `actioned` 还原到 `action` 时显示原形音标。多个读音沿用词库顺序，不按上下文猜读法。仅有一种口音时只标注该口音，两者都缺少时保留原有通用音标。音标库不提供录音，播放设置沿用原配置。

### 本地英文单词和短语

已有 [ECDICT 精简库](../source-acceptance.md)时，可先运行 `.\target\release\glosel.exe --check-dictionary` 检查词库，再运行 `.\target\release\glosel.exe --dictionary`。选中英文单词或短语按 **Alt + Q**。未命中或词库异常时显示提示，不联网、不读取密钥。此模式不提供整句翻译。

图标与快捷键共用[文本分类规则](../archive/phase-2/phase-2-tasks.md#p2-12-文本分类与-b02-离线验证)。英语单词和最多 5 词的短语候选查本地词典，先精确匹配，再尝试无歧义的原形。独立标识符按拆分后的词数判断，例如 `user_name` 可查 `user name`。命中才显示词典结果。明显短句、非英语字符组成的文本及超过 5 词的输入跳过词条查询。

已配置在线服务且允许联网时，进入普通翻译的查询先查所选服务的内存缓存，缓存未命中才发请求。翻译只去掉原文首尾空白，保留标点和换行。词库打不开、缺表或查询报错时仍会停止查询，不发送选区。手动替换独立词库文件后请重启 Glosel。托管更新见[本地词库更新](#手动检查和更新本地词库)。

### 收藏英语词条

弹窗标题下的蓝线表示正在取词或查询。正文较长时可滚动鼠标滚轮，或拖动右侧的细滑块。

本机 ECDICT 的单词或短语显示完整释义后，点空心星收藏，点实心星取消收藏。重新查词时，弹窗自动核对生词本。收藏按原选区区分词形。例如收藏 `actioned` 后，再查 `actioned` 显示实心星，单独查 `action` 仍可收藏。

核对失败时可点「重试核对」。重复收藏保留首次释义和时间。改选或关闭弹窗不撤销已提交的写入。普通翻译和回环词典不显示此入口。

运行 `.\target\release\glosel.exe --vocabulary` 打开独立生词本。Windows 下可拖动标题或标题旁的空白处移动窗口，双击可在最大化和还原之间切换。窄窗口会隐藏 Glosel 字标，为词条数和操作按钮留出空间。

在左栏输入英文片段或中文释义，完成选字并短暂停顿后自动搜索。按 Enter 立即查询，搜索框中按 Esc 或点叉号清空。切换「全部」「单词」「短语」会保留搜索词，顶部显示匹配条数。点分类右侧的排序图标可切换收藏时间顺序。三条横线旁的箭头向下表示最新优先，向上表示最早优先。

列表按收藏日期分组，日期右侧的数字表示当天符合筛选条件的词条总数，包含其他页。浅色底和左侧色条标出当前词条。按 ↑、↓ 可逐条切换并跨页查看，也可以用左下角的箭头翻页。在另一个进程收藏后，点右上角的刷新图标可更新当前页。

按 Ctrl + F 可回到搜索框并选中已有搜索词。列表和详情会高亮匹配文字。若词头或释义摘要显示省略号，悬停可查看该行全文。拖动两栏之间的分隔线调整宽度，重开生词本会记住上次的宽度。双击分隔线恢复自动布局。

右栏显示词头和收藏时的释义，底部标明来源和时间。单词可从本机词库补充原形和音标。点英式或美式按钮发音，短语点「朗读原文」，再点一次可停止。生词本只使用本机语音，不查询在线录音。点右下角「复制释义」复制全文，在正文中拖选后点「复制选区」只复制选中部分。切换词条会清除选区并停止旧播放。

打开词头旁的「…」可单独复制单词或短语、复制完整释义，也可以一次复制原文和释义，两者之间换行。菜单里的「复制释义」始终复制完整内容。只想复制选中文字时，请使用右下角的「复制选区」。

点词头旁的实心星，或打开「…」选「删除词条」，再点「确认删除」移除收藏。按 Esc 可收起菜单并保留搜索条件。

运行 `.\target\release\glosel.exe --check-vocabulary` 会创建或迁移当前数据目录的 `vocabulary.sqlite`，报告结构版本、条数和只读状态。该命令不联网，不读取配置或输出词条。普通查询不会创建生词本。详见[生词本数据约定](../developer/vocabulary.md)。

### 导入与导出

在生词本窗口点「导入」选择 UTF-8 CSV 或 JSON 文件。展开「导出全部」，选 CSV 或 JSON 后选择新文件名，保存范围是全部收藏，文件格式由扩展名决定。导出不覆盖已有文件。也可使用命令行。

```powershell
.\target\release\glosel.exe --export-vocabulary .\glosel.json
.\target\release\glosel.exe --import-vocabulary .\glosel.json
.\target\release\glosel.exe --export-vocabulary .\glosel.csv
```

重复项保留原记录。可识别的坏记录会被跳过，导入结束后报告新增、重复和无效数量。无法识别文件结构或遇到不支持的版本时不导入，数据库写入失败时整批回滚。导出含原文和释义，请妥善保管。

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

## Windows 系统朗读

结果完整显示后，单词可点「英式」或「美式」，短语和已识别原文语言的普通翻译可点「朗读原文」。普通翻译朗读隐藏原文。仅展示时不下载或合成。

播放时，当前按钮高亮，喇叭上的声波从内向外依次亮起。再次点击同一按钮即可停止，点击另一种口音可直接切换。收起弹窗也会中止播放。

在设置的翻译页「发音与朗读」分别开启词典录音或 Piper，保存后重启。也可在 `config.toml` 启用下列选项。两项默认关闭，失败时回退 Windows。

```toml
[speech]
free_dictionary = false
piper = false
```

- **单词录音**　仅在允许联网的翻译模式和选区下，点击对应口音才把英语单词放入 `api.dictionaryapi.dev` 的请求 URL。随后按来源编号访问 `commons.wikimedia.org`，从 `upload.wikimedia.org` 请求该词的录音。录音不缓存。点击作者和许可名可查看原文件页及许可。离线配置和受限选区不访问录音服务。
- **Piper**　支持 `en` 和 `en-US` 的短语、句子和长文。需在启动前将 `GLOSEL_PIPER_DIR` 设为可信的本地绝对路径。该目录包含虚拟环境的 `Scripts\python.exe`、Piper 1.9.1、`en_US-ljspeech-medium.onnx` 及同名 `.onnx.json`。不会自动安装模型。超过 8,192 字节或含音素控制标记的原文直接走系统语音。见[安装、验收与许可](../archive/phase-2/phase-2-voice-sources.md)。

系统合成优先使用 WinRT，英语缺音色时再检查 SAPI 桌面的 Hazel、Zira 和 David。单词需匹配 `en-GB` 或 `en-US`，缺音色时弹窗提示所需标签，程序不会改动系统设置。运行 `cargo run --offline --locked -p glosel-platform --example speech_probe -- --runtime` 可无声核对公开样例的系统合成及缓存复用。三个中文音色及取消记录见 [Windows 语音补测](../archive/phase-2/phase-2-windows-speech.md)。

点击朗读或口音按钮时，主程序按需启动同一 EXE 的本地语音子进程，通过匿名管道传递原文、语言和操作。成功播放的系统和 Piper 合成音频仅在该子进程内存中缓存，最多 8 条，合计最多 4 MiB 音频。重复朗读可复用缓存，收起弹窗、停止当前播放、播放失败或退出时释放子进程和缓存。原文超过 4,096 字节或单条音频超过容量时不缓存。取消或失败不写入缓存。

## VS Code 与 Edge PDF 取词

VS Code 里文字已高亮却读不到时，先保存文件，退出所有 VS Code 窗口，再右击 Glosel 托盘图标，选择「启动 VS Code（读屏优化）」。也可运行 `glosel.exe --vscode`。看到状态栏显示读屏优化后，重新选词。这个入口适用于默认安装路径的稳定版，已有进程可能忽略新参数。Glosel 不会关闭窗口或写入编辑器设置。下次完全退出后按平常方式启动，即恢复原来的启动方式。

[读屏优化](https://code.visualstudio.com/docs/configure/accessibility/accessibility)可能影响代码折叠和缩略图等功能。如需每次启动都启用，或使用其他安装路径，可自行把 `editor.accessibilitySupport` 设为 `on`，之后可恢复原值。[本机实测](../developer/verification.md#c02默认编辑器与-pdf)无需解除受限模式或启用模拟复制。

Edge 内置 PDF 的选区有时会漏掉首字、读入末尾未选中的字，或整词高亮却没有可读范围。默认模式下，首尾与词边界不符、末词无范围或跨行无法核对时，Glosel 不提交查询。正确的半词也可能被拒绝。可以双击完整单词，仍读不到时用 Chrome 打开同一文件。

## 开发者实验

### 离线取词实验

**默认关闭模拟复制。** Chrome 内置 PDF 的混合换行修复默认生效。Edge 内置 PDF 选区无法确认时，可用 `--copy-edge-pdf` 试验定向复制。VS Code 可先配置只在编辑器有选区时生效的 F24，再用 `--copy-vscode` 启动。经典 Edit 可单独用 `--copy-edit 应用.exe` 试验。这三个专项命令互斥，均不发送 Ctrl+C。请先阅读[配置、手动验证步骤和剪贴板风险](../safe-copy.md)，只用公开样例测试。

若看到「剪贴板恢复未确认」，请在粘贴前先检查剪贴板。目标应用可能在超时后才写入。即使已经关闭弹窗，也可悬停查看[托盘警告](../safe-copy.md#恢复边界)。

### 本机模拟 Collins

仅用于联测，默认关闭。无参常驻且选用在线翻译时，可在 `[translation]` 中设置 `collins_loopback_port = 8765`，改成受信任的本机服务端口并重启。只在明确查询、允许外发且 ECDICT 缺库或未命中时，将规范化后的英文单词或短语发给该端口。**词典失败、超时或未命中时，普通翻译仍可能向获准的在线服务发送原文。** 仅做离线联测请运行 `cargo test --locked --offline -p glosel collins`，测试中的翻译服务也在本机。

模拟协议使用 `POST http://127.0.0.1:8765/dictionary`，发送 `{"query":"unknown phrase"}`，示例答复为 `{"headword":"unknown phrase","senses":[{"pos":"n.","meaning":"示例义项"}]}`，可选字段 `uk` 和 `us` 表示音标。弹窗标注「Collins · 本机模拟」。未连接真实 Collins，也不缓存词条。删除端口设置并重启即可关闭。
