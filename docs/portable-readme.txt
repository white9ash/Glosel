Glosel  ·  Windows x64 便携版

当前构建未签名，尚未完成发布验收。请核对来源和摘要，解压到可写的本地空目录。
运行 glosel.exe 前确认同级有空文件 glosel.portable。不要从压缩包内直接启动。
若提示缺少 VCRUNTIME140.dll，请按微软说明安装或修复 x64 Visual C++ v14 运行库。
https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist

先试离线演示

  退出正在运行的 Glosel。开发预览包可双击同目录的 Demo.cmd。
  也可在 glosel.exe 所在目录打开 PowerShell，运行 .\glosel.exe --demo
  看到「Read at your own pace.」和「按自己的节奏阅读。」后，可拖动标题、
  滚动正文或选中文字。按 Esc 退出。点击「复制」会覆盖系统剪贴板。
  演示使用内置文本，不需要词库或 API Key，不会请求在线翻译。

第一次查词

  双击 glosel.exe，首次引导默认仅查本地词典。点「打开 ECDICT 页面」，
  下载指定版本的 ecdict.csv 原文件并保留 LICENSE。回到引导选择 CSV，
  点「安装并进入托盘」。也可选择已有的本机词库包目录。
  有词库时，在记事本输入 bilingual，选中后按 Alt + Q，示例库会显示「双语的」。
  无库时跳过安装将无法离线查词。可在缺库提示中点「安装词库」补装。详见
  https://github.com/white9ash/Glosel/blob/main/docs/user/usage.md
  本包不含词库、个人配置或密钥。选择在线服务前请核对外发权限和费用。
  选中文字后左击划词图标或按 Alt + Q，按 Esc 收起。左击托盘图标打开生词本，
  中键打开数据目录，右键进入设置或退出。便携版不管理登录启动项。

保存与移动

  设置、收藏、托管词库都在程序旁的 GloselData。目录只读时请移到可写位置。
  手动词库 ecdict-p03.sqlite 放在程序旁。安装托管库后优先使用托管库。
  切换版本前从托盘退出。移动时保留整个目录，包含空标记和可选手动词库。
  升级前备份整个原目录，把新包解压到同一磁盘的另一个空目录并核对完整性。
  只替换旧目录中的 glosel.exe，保留原标记、GloselData 和手动词库。
  遇到占用或中断时停止操作，退出旧程序，核对备份后从完整的新包重试。
  若启动报配置或数据库损坏，请保留故障副本，另从备份恢复整套程序和数据。
  从本目录运行 .\glosel.exe --check-config 可在保存配置后核对 portable=true。

隐私

  收藏和设置可能含个人内容，请妥善保管，不要将使用过的目录转发给他人。
  密钥保存在 Windows 凭据管理器。同一账户下匹配的服务可能使用已有凭据。
  换机后请复核服务端点、应用路径、模拟复制和外发权限，再开始查询。

许可与第三方声明

  ZIP 根目录的 LICENSE.txt 和 THIRD-PARTY-NOTICES.txt 对应该次归档。
  升级或移动后，以当前程序内嵌的声明为准。在程序所在目录打开 PowerShell，
  运行 .\glosel.exe --licenses 即可离线查看，或用以下命令保存为 UTF-8 文本。
  .\glosel.exe --licenses | Out-File -Encoding utf8 -NoClobber .\Glosel-licenses.txt
