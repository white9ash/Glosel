# 参与 Glosel

Glosel 由个人维护。欢迎提交使用反馈、文档修正和小范围改进。用另一款阅读器试一次[公开样例](fixtures/Glosel-P13.txt)，也能帮助补齐[兼容性记录](docs/user/troubleshooting.md#应用兼容性)。

## 反馈问题或建议

在 [Issues](https://github.com/white9ash/Glosel/issues/new/choose) 说清想做什么、实际发生了什么。遇到取词问题时，尽量补充应用版本、Windows 缩放和触发方式。只使用公开文本，涉及隐私泄露或越权的情况请[私下报告](SECURITY.md)。

## 提交改动

小改动可直接从自己的分支向 `main` 提交 PR，说明原因、改动和验证结果即可。只改文字时，检查链接和示例即可。新增翻译服务、改变默认联网行为或调整数据格式前，建议先在 Issue 讨论范围。

修改代码时使用英文标识符、中文注释和文档，按[模块职责](docs/architecture.md)补充相关测试。网络场景用模拟响应，个人配置、真实密钥和私人样本请留在本地。

## 本地验证

按[源码构建说明](README.md#从源码运行)准备 Windows x64 和 Rust 工具链。首次准备依赖或锁文件变更后，运行 `cargo fetch --locked --target x86_64-pc-windows-msvc`。日常开发在仓库根目录用 PowerShell 7.2+ 运行一条命令。

```powershell
./scripts/check.ps1
```

[Windows CI](.github/workflows/ci.yml) 运行同一套离线检查，另用 Python 3.10+ 构建扩展和测试打包规则。修改 VS Code 功能时，请用 Node.js 20+ 运行 `node --test integrations/vscode/extension.test.js`。改动打包脚本或历史数据时，按[专项验证](docs/developer/verification.md)补测对应部分。修改取词或界面时，请写明实测应用、操作结果和未测环境。
