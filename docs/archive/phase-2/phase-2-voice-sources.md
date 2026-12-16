# Phase 2 发音与朗读验收

2026-12-15 · [设置说明](../../user/usage.md#windows-系统朗读) · [系统语音前次记录](phase-2-windows-speech.md) · [验收矩阵](phase-2-tasks.md#验收矩阵)

**P2-2.2、P2-2.3、P2-2.5 按本轮确认的音源完成。** 单词使用 Free Dictionary API 查找英美录音，英语短语和整句使用本机 Piper。两项独立选择，默认关闭，失败时尝试匹配的 Windows 音色。本轮不接入有道、Edge 在线服务或 Kokoro。三种布局均已验证实际播放回执，B07–B09 的设备实听仍保留。

## 使用与复现

Windows 11 x86_64 Build 26300，单屏 125%，Rust 1.100.1 MSVC。开发助手经授权使用 Computer Use，桌面专项不启动取词监听，不读取或写入系统剪贴板，不使用个人配置、密钥或用户选区。只有点击公开单词口音时才访问外部服务。未新增用户手测或录音。

1. 在「设置」的翻译页找到「发音与朗读」。词典录音与 Piper 可分别开启，保存后重启。使用配置文件时在独立的 `[speech]` 表中设置 `free_dictionary`、`piper`。旧配置保持系统语音，启用翻译服务不会自动打开词典录音。离线模式及禁止外发的复制选区均不会触发录音查询。
2. 在联网且允许外发的环境用本地词库查 `apple`，依次点击英式、美式。作者和许可名分别链接到 Commons 原文件页和许可条款。若 `bilingual` 没有音频，界面提示已回退系统合成。缺少匹配音色时显示语言标签。
3. 开启 Piper 前准备受信任的本地环境。验收机已在工程的 `target/piper` 内安装，启动时只需给当前进程设置下方环境变量。这个目录属于构建产物，执行 `cargo clean` 会移除。长期使用可在稳定的用户目录重新创建环境并指向该目录。不要指向共享或不受信任的目录，程序会执行其中的解释器。此路径不写入可导出的配置。
4. 查询 `take into account` 或在有译文原文语言的结果中点「朗读原文」。Piper 接收原文，不接收译文。未启用、路径缺失、模型异常、语种不符、超限或超时均走 Windows。停止、切换和关闭会取消当前工作，取消后不会改用另一个音源。

以下安装步骤仅供新环境使用，使用 Python 3.14 x64，需联网取得可选依赖。程序本身不会下载这些文件。

```powershell
python -m venv target/piper
.\target\piper\Scripts\python.exe -m pip install --only-binary=:all: piper-tts==1.9.1
.\target\piper\Scripts\python.exe -I -m piper_tts.download_voices --download-dir target/piper en_US-ljspeech-medium
Get-FileHash target/piper/en_US-ljspeech-medium.onnx
```

在工程根目录启动已有环境。使用已保存的配置，后续进程只继承当前 PowerShell 会话的环境变量。

```powershell
$env:GLOSEL_PIPER_DIR = (Resolve-Path target/piper).Path
.\target\release\glosel.exe --check-config
.\target\release\glosel.exe
```

[Piper 1.9.1](https://pypi.org/project/piper-tts/1.9.1/) 使用独立进程和 CPU 推理，本次使用 ONNX Runtime 1.32.0。[LJSpeech medium 模型卡](https://huggingface.co/rhasspy/piper-voices/blob/main/en/en_US/ljspeech/medium/MODEL_CARD)标注英文美国、单说话人、22,050 Hz，训练数据为公共领域。验收模型 63,531,379 字节，SHA-256 为 `6F52A751E2349ABE7A76735EB09DC1875298C77EA2342FFD2FEF79FF81B87F22`，与上游 LFS 摘要一致。另需同目录的 `en_US-ljspeech-medium.onnx.json`。引擎采用 [GPL-3.0](https://github.com/OHF-Voice/piper1-gpl)，引擎、模型和依赖均未入库或随包分发。将来如需打包须单独核对引擎、语音数据和各依赖许可。

## B07 单词录音

[Free Dictionary API](https://dictionaryapi.dev/) 的 `phonetics` 提供口音及来源线索。本轮发现 `bilingual` 没有录音，`hello` 缺美式，`test` 的两个音频链接返回 404，且英式条目来源是多了冠词的 [a test](https://commons.wikimedia.org/wiki/File:En-uk-a_test.ogg)。因此保留这些缺测或回退样例，另选两份来源完整的 `apple` 验证成功路径。

[适配器](../../../crates/glosel-engine/src/pronunciation.rs)只接收 1–64 个 ASCII 字母组成的单词。先查词，再将精确匹配的口音条目的来源编号交给 Commons。核对原文件名、口音、作者、支持的 CC 许可及音频地址，仅获取该录音的 MP3 转码。禁止重定向和跟随任意服务返回的链接。单响应最多 512 KiB，三步合计最长 9 秒。下表标注已测录音，未对上游转码再加工或保存。其他词依各自许可和可用性决定。

| 口音与来源 | 作者 | 许可 | MP3 字节 |
| --- | --- | --- | ---: |
| [英式 apple](https://commons.wikimedia.org/wiki/File:En-uk-apple.ogg) | Association Shtooka, Judith Franck | [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/) | 24,405 |
| [美式 apple](https://commons.wikimedia.org/wiki/File:En-us-apple.ogg) | Dvortygirl | [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/) | 15,597 |

## B08、B09 播放、回退与取消

- **系统回退**　WinRT 只枚举到三个中文音色。增加桌面 SAPI 后，Microsoft Zira Desktop 可合成美式单词、短语、英文句子。无声探针连续 20 轮均正常，三个英文样例各生成 70,134、80,932、67,044 字节，重放命中且非静音。子进程实际播放三例和两次中文均返回成功。仍无 en-GB，英式不会借用美式音色。
- **本地模型**　Piper 仅处理 `en`、`en-US` 的朗读请求。标准输入传送纯文本，标准输出为 16 位单声道 PCM。禁止空文、内嵌 NUL、音素控制序列和超过 8,192 字节的输入。合成时限 15 秒。样例 `Read at your own pace. Watch the trees by the lake and listen to the wind.` 一次生成 195,628 字节 WAV，耗时 1,683 ms。另一轮在 450 ms 触发取消，452 ms 时返回。
- **桌面交互**　[专项](../../../crates/glosel/src/desktop/popup_check.rs)直接注入公开词条例和固定译文，不调用任何翻译服务。两轮分别点击英式和美式，核对来源页编号 9014262、718877 及署名。再点击短语和隐藏原文 `It works.`，两次均显示 Piper 并完成。四步都校验实际音源和完成事件，回退不会计为主音源成功。最终一轮加载 Release 语音子进程，主程序 22,128,128 字节，SHA-256 为 `FAF9F18614562DB30EE1110265B1F582FEBC7EB148CC9FE8AFF58E19546E1860`。
- **异常与停止**　回环覆盖空响应、错误类型、损坏、超限和超时。模拟覆盖迟到录音、仅限本机、取消不回退及一次回退。实机向语音子进程输入损坏录音、移除当前进程的模型环境变量，两次都由 Windows 播放成功。长文请求开始后第 5 秒停止，5,254 ms 返回取消，未启动系统回退。该计时包含合成和进程回收，设备停声需实听。
- **缓存与退出**　下载录音不缓存。Piper、WinRT、SAPI 使用不同音色标识，复用 8 条、4 MiB 的进程内上限。上次[系统语音退出检查](phase-2-windows-speech.md)确认主进程及 11 个语音子进程已结束。Piper 使用独立 Windows 作业对象。此次没有重测整个 B22，模型运行期的峰值和长期驻留留到 Phase 3。

## 专项命令

`./scripts/check-phase1.ps1` 默认不启动桌面、联网或播放。296 项工作区测试、96 组代表用例、格式、Clippy 和历史归档复算通过，25 项专项默认跳过。以下命令需分别显式运行。`--offline` 只控制 Cargo 获取依赖，录音专项仍需联网。最后一项需要依次点击四个按钮，每步 150 秒内完成。

```powershell
cargo build --locked --offline --release -p glosel
cargo test --locked --offline -p glosel-engine --lib pronunciation::tests::b07_live_apple_recordings -- --ignored --exact --nocapture
cargo test --locked --offline --release -p glosel-platform --lib speech::tests::b08_ -- --ignored --nocapture
$env:GLOSEL_PIPER_DIR = $null
cargo test --locked --offline -p glosel --bin glosel speech_worker::tests::b08_missing_model_and_bad_recording_use_system -- --ignored --exact --nocapture
$env:GLOSEL_PIPER_DIR = (Resolve-Path target/piper).Path
cargo test --locked --offline --release -p glosel-platform --lib speech::piper::tests::b08_local_piper_returns_pcm_and_cancels -- --ignored --exact --nocapture
cargo test --locked --offline -p glosel --bin glosel speech_worker::tests::b09_stop_local_model_does_not_restart_with_system -- --ignored --exact --nocapture
cargo test --locked --offline -p glosel --bin glosel desktop::popup_check::b07_to_b09_public_playback -- --ignored --exact --nocapture
```

尚无用户实听记录。设备上需核对英美口音、朗读原文、音质、实际停声时机及物理鼠标点击时的焦点。真实服务并不保证每个词具有合格录音。当前交付不承诺全词覆盖，也没有将先前的内存数据外推到 Piper。
