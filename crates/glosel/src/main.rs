#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod popup;
#[cfg(all(windows, test))]
mod sandbox;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod startup;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use tracing_subscriber::prelude::*;
    // 仅打开自有计时事件，不能把 HTTP 客户端的调试日志一并打开。
    let mut filter = tracing_subscriber::filter::Targets::new().with_default(tracing::Level::INFO);
    if std::env::var_os("GLOSEL_PERF").as_deref() == Some("1".as_ref()) {
        filter = filter.with_target("glosel_perf", tracing::Level::DEBUG);
    }
    tracing_subscriber::fmt()
        .with_target(false)
        .without_time()
        .with_ansi(false)
        .finish()
        .with(filter)
        .init();
    desktop::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Glosel 原型需要 Windows x86_64。");
}
