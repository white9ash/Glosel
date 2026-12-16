#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod logo;
#[cfg(windows)]
mod popup;
#[cfg(all(windows, test))]
mod sandbox;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod speech_worker;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod theme;

#[cfg(windows)]
fn subscriber(perf: bool) -> impl tracing::Subscriber + Send + Sync {
    subscriber_with_writer(perf, std::io::stdout)
}

#[cfg(windows)]
fn subscriber_with_writer(
    perf: bool,
    writer: impl for<'a> tracing_subscriber::fmt::MakeWriter<'a> + Send + Sync + 'static,
) -> impl tracing::Subscriber + Send + Sync {
    use tracing_subscriber::prelude::*;
    // 仅打开自有计时事件，不能把 HTTP 客户端的调试日志一并打开。
    let mut filter = tracing_subscriber::filter::Targets::new().with_default(tracing::Level::INFO);
    if perf {
        filter = filter.with_target("glosel_perf", tracing::Level::DEBUG);
    }
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_target(false)
                .without_time()
                .with_ansi(false),
        )
        .with(filter)
}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use tracing_subscriber::util::SubscriberInitExt;
    if std::env::args_os().skip(1).eq([speech_worker::ARG]) {
        // 子进程只处理匿名管道，不初始化 GUI、日志、配置或全局热键。
        return Ok(speech_worker::run()?);
    }
    subscriber(std::env::var_os("GLOSEL_PERF").as_deref() == Some("1".as_ref())).init();
    desktop::run()
}

// 只有一个订阅者时，tracing 会按首次触发日志点的线程缓存启用状态。
// 保持额外的空分发器存活，让并行测试按当前线程的订阅者判断，不设置全局输出。
#[cfg(all(windows, test))]
fn capture_test_logs(
    subscriber: impl tracing::Subscriber + Send + Sync + 'static,
) -> tracing::subscriber::DefaultGuard {
    static SILENT: std::sync::LazyLock<tracing::Dispatch> = std::sync::LazyLock::new(|| {
        tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default())
    });
    std::sync::LazyLock::force(&SILENT);
    tracing::subscriber::set_default(subscriber)
}

#[cfg(all(windows, test))]
#[test]
fn perf_is_opt_in_and_keeps_http_debug_disabled() {
    for perf in [false, true, false] {
        let _guard = capture_test_logs(subscriber(perf));
        assert_eq!(
            tracing::enabled!(target: "glosel_perf", tracing::Level::DEBUG),
            perf
        );
        assert!(!tracing::enabled!(target: "reqwest", tracing::Level::DEBUG));
        assert!(tracing::enabled!(tracing::Level::INFO));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Glosel 原型需要 Windows x86_64。");
}
