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
    Ok(())
}
