# B19 系统快捷键占用与退出复测

以下两个测试需要 Windows 交互桌面，默认由 `#[ignore]` 跳过。测试仅注册本线程的组合，不注入按键，不读取剪贴板。测试期间避免使用临时组合。先按[离线验收说明](phase-2-desktop.md#离线复测)启动隔离实例。若 Alt + Q 或 Ctrl + Shift + 8 已被其他程序占用，先记录冲突，避免对正在使用的程序做修改。

## 保存冲突

1. 用 Ctrl + Shift + 8 打开生词本，进入设置的「快捷键与启动」，把生词本键录制为 Ctrl + Shift + 9。点击「校验并预览」，确认预览中译文查询仍为 Alt + Q。保留原配置文件的摘要。
2. 在项目根目录执行以下测试。它先在测试线程注册新组合，再用独立线程调用设置页的试注册逻辑。若组合已被其他应用占用，测试直接失败。出现「已占用」后有 60 秒验证时间。

```powershell
cargo test --locked --offline -p glosel-platform --lib desktop::tests::hotkey_conflict_on_desktop -- --ignored --exact --nocapture
```

3. 在占用期间点「确认保存」。应提示 Ctrl + Shift + 9 已被占用或系统不支持。关闭设置，比较隔离配置文件摘要，确认未变化。再按 Ctrl + Shift + 8，应仍可打开生词本。测试到期自动撤销临时组合并试注册，确认已恢复可用。不要在撤销后再次保存该草稿。

## 退出释放

退出本轮验收实例，等进程结束后执行以下测试。它逐一注册 Alt + Q 和 Ctrl + Shift + 8，成功后立即撤销。若其他程序抢先注册，需要在隔离环境复测。

```powershell
cargo test --locked --offline -p glosel-platform --lib desktop::tests::hotkeys_released_on_desktop -- --ignored --exact --nocapture
```

两条命令都应只运行一个测试。注册与释放结果不覆盖托盘菜单、登录启动和物理键盘输入。
