//! 本地开发只嵌入项目许可及分发说明，Windows 打包脚本另外提供已核对的完整文本。
fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-env-changed=GLOSEL_WINDOWS_NOTICES");
    let notices = std::env::var_os("GLOSEL_WINDOWS_NOTICES")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("../../docs/third-party.md"));
    println!("cargo::rerun-if-changed={}", notices.display());
    println!(
        "cargo::rustc-env=GLOSEL_NOTICES_FILE={}",
        std::path::absolute(notices)?.display()
    );
    // 使用和 CI 相同的标准库打包脚本，用户安装扩展时不需要 Python 或网络。
    for source in [
        "../../integrations/vscode",
        "../../scripts/build_vscode.py",
        "../../LICENSE",
    ] {
        println!("cargo::rerun-if-changed={source}");
    }
    let package =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").ok_or(std::io::ErrorKind::NotFound)?)
            .join("glosel-selection.vsix");
    let status = std::process::Command::new("python")
        .args(["-I", "-X", "utf8", "../../scripts/build_vscode.py"])
        .arg(&package)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var("PROFILE").as_deref() != Ok("release") =>
        {
            println!("cargo::warning=未安装 Python，调试版不能自动安装 VS Code 扩展");
            std::fs::write(&package, [])?;
        }
        _ => return Err(std::io::Error::other("请使用 Python 3 构建 VS Code 扩展")),
    }
    Ok(())
}
