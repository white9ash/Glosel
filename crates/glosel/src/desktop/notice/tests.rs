use super::*;
use glosel_core::release::OFFICIAL;
use std::future::{pending, ready};

mod dual;

fn newer() -> Update {
    let release = OFFICIAL
        .parse(
            br#"{
        "tag_name":"v65535.0.0","draft":false,"prerelease":false,
        "html_url":"https://github.com/white9ash/Glosel/releases/tag/v65535.0.0"
    }"#,
        )
        .unwrap();
    Update::Available(release)
}

#[tokio::test]
async fn c22_cancel_retry_and_ignore_late_results() {
    let runtime = Handle::current();
    let mut check = Check::default();
    assert!(check.page().is_none());
    let first = check.start(&runtime, ready(Ok(newer()))).unwrap();
    let first_id = first.id();
    assert!(check.start(&runtime, pending()).is_none());
    let late = first.await.unwrap();
    // 旧请求已返回，但 GPUI 尚未消费，用户先取消再重试。
    check = Check::Cancelled;
    let next = check
        .start(&runtime, ready(Err(CheckError::Timeout)))
        .unwrap();
    let next_id = next.id();
    check.finish(first_id, late);
    assert!(matches!(check, Check::Running(_)) && check.page().is_none());
    check.finish(next_id, next.await.unwrap());
    assert!(check.status().contains("超时") && check.page().is_none());

    let retry = check.start(&runtime, ready(Ok(newer()))).unwrap();
    check.finish(retry.id(), retry.await.unwrap());
    assert_eq!(
        check.page(),
        Some("https://github.com/white9ash/Glosel/releases/tag/v65535.0.0")
    );
    let refresh = check.start(&runtime, ready(Ok(Update::Current))).unwrap();
    assert!(check.page().is_none());
    check.finish(refresh.id(), refresh.await.unwrap());
    assert!(check.status().contains("已是最新") && check.page().is_none());
}

#[tokio::test]
async fn c22_only_an_explicit_click_opens_the_current_release() {
    let mut opened = Vec::new();
    let mut check = Check::default();
    let task = check.start(&Handle::current(), ready(Ok(newer()))).unwrap();
    check.finish(task.id(), task.await.unwrap());
    assert!(check.status().contains("65535.0.0"));
    check.open_page(|page| opened.push(page.to_owned()));
    assert_eq!(
        opened,
        ["https://github.com/white9ash/Glosel/releases/tag/v65535.0.0"]
    );

    let task = check.start(&Handle::current(), pending()).unwrap();
    check.open_page(|_| panic!("重查时不应打开旧地址"));
    drop(check);
    assert!(task.await.unwrap_err().is_cancelled());
    for state in [
        Check::Idle,
        Check::Cancelled,
        Check::Finished(Ok(Update::Current)),
        Check::Finished(Ok(Update::Ahead)),
        Check::Finished(Err(CheckError::NotFound)),
        Check::Finished(Err(CheckError::Restricted)),
    ] {
        state.open_page(|_| panic!("没有新版时不应打开浏览器"));
    }
}

#[tokio::test]
async fn c22_cancel_and_window_drop_abort_pending_requests() {
    let runtime = Handle::current();
    let mut view = Notice {
        content: Content::About(runtime.clone()),
        check: Check::Idle,
    };
    let first = view.check.start(&runtime, pending()).unwrap();
    view.check = Check::Cancelled;
    assert!(first.await.unwrap_err().is_cancelled());
    assert!(view.check.page().is_none());
    let second = view.check.start(&runtime, pending()).unwrap();
    drop(view);
    assert!(second.await.unwrap_err().is_cancelled());
}
