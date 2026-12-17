//! 通过实际的两次排队验证取词、查询间的权限边界，不触碰桌面和剪贴板。
use super::*;
use crate::startup::RunMode;
use SelectionSource::*;
use glosel_core::{Failure, config::Config};

fn plan() -> LaunchPlan {
    let config = Config::parse(
        r#"
version=1
translation.provider='google-web'
selection.copy_enabled=true
icon.excluded_apps=['Sample.exe']
[[apps]]
path='C:/Sample.exe'
copy='edit'
allow_copy_upload=false
[[apps]]
path='C:/classic.exe'
copy='edit'
[[apps]]
path='D:/classic.exe'
copy='edit'
[[apps]]
path='C:/msedge.exe'
copy='edge-pdf'
[[apps]]
path='C:/private.exe'
selection='deny'
"#,
    )
    .unwrap();
    RunMode::Resident.plan(Some(config)).unwrap()
}

fn selected(source: SelectionSource) -> SelectionSnapshot {
    SelectionSnapshot {
        text: " bilingual\r\n".into(),
        source,
        bounds: vec![],
    }
}

#[test]
fn c02_unreadable_editor_selection_never_submits_or_reuses_previous_text() {
    let config = Config::parse("version=1\ntranslation.provider='google-web'").unwrap();
    let plan = RunMode::Resident.plan(Some(config)).unwrap();
    for path in [
        r"C:\Editor\SAMPLE.EXE",
        "D:/Sample2.exe",
        "D:/OtherSample.exe",
    ] {
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        flow.apply(Input::Hotkey(1, Instant::now()));
        let mut first = rx.try_recv().unwrap();
        let previous = execute(
            &mut first,
            &plan,
            Some(path),
            |_| Ok(selected(Focused)),
            |_, _| panic!(),
        );
        for error in [
            SelectionError::Empty,
            SelectionError::Unsupported,
            SelectionError::Protected,
        ] {
            let protected = matches!(error, SelectionError::Protected);
            flow.apply(Input::Hotkey(1, Instant::now()));
            let mut job = rx.try_recv().unwrap();
            let output = execute(
                &mut job,
                &plan,
                Some(path),
                |mode| {
                    assert!(matches!(mode, CopyMode::Off));
                    Err(error)
                },
                |_, _| panic!("取词失败不能查库"),
            );
            let Some(Delivery::Finished(_, _, Access::LocalOnly, Err(reason))) =
                flow.deliver((job, output), |_| true)
            else {
                panic!("应给出本地提示")
            };
            if protected {
                assert!(matches!(reason, SelectionError::Protected));
            } else {
                assert!(matches!(
                    reason,
                    SelectionError::Empty | SelectionError::Unsupported
                ));
            }
            assert!(rx.is_empty());
        }
        assert!(flow.deliver((first, previous), |_| true).is_none());
        assert!(rx.is_empty());
    }
}

#[test]
fn c04_icon_exclusion_and_application_denial_gate_reads_independently() {
    for exe in [
        "Notepad.exe",
        "chrome.exe",
        "WINWORD.EXE",
        "Sample.exe",
        "msedge.exe",
    ] {
        let path = format!(r"C:\Public Samples\{exe}");
        for (rule, allow_hotkey) in [
            (format!("icon.excluded_apps=['{exe}']"), true),
            (
                format!("[[apps]]\npath='C:/Public Samples/{exe}'\nselection='deny'"),
                false,
            ),
        ] {
            let config = Config::parse(&format!(
                "version=1\ntranslation.provider='offline'\n{rule}"
            ))
            .unwrap();
            let plan = RunMode::Resident.plan(Some(config)).unwrap();
            let (tx, rx) = async_channel::bounded(1);
            let mut flow = Coordinator::new(tx);
            let mut reads = 0;
            let at = Instant::now();
            for event in [
                Input::Release(1, Anchor { x: -1, y: 2 }, at),
                Input::Hotkey(1, at),
            ] {
                flow.apply(event);
                let mut job = rx.try_recv().unwrap();
                let output = execute(
                    &mut job,
                    &plan,
                    Some(&path),
                    |mode| {
                        reads += 1;
                        assert!(matches!(mode, CopyMode::Off));
                        Ok(selected(Focused))
                    },
                    |_, _| panic!("取词阶段不能查库"),
                );
                if allow_hotkey && matches!(event, Input::Hotkey(..)) {
                    assert!(matches!(
                        flow.deliver((job, output), |_| true),
                        Some(Delivery::Querying(_, None))
                    ));
                    assert!(matches!(
                        rx.try_recv().unwrap().work,
                        Work::Lookup {
                            from_icon: false,
                            ..
                        }
                    ));
                } else {
                    assert!(matches!(output, Err(SelectionError::Denied)));
                    assert!(!matches!(
                        flow.deliver((job, output), |_| true),
                        Some(Delivery::Querying(..))
                    ));
                }
                assert!(flow.icon_deadline().is_none());
                assert!(rx.is_empty());
            }
            assert_eq!(reads, usize::from(allow_hotkey));
        }
    }
}

#[test]
fn c04_blank_or_protected_selection_never_queues_lookup_on_either_entry() {
    let plan = RunMode::Resident
        .plan(Some(Config::parse("version=1").unwrap()))
        .unwrap();
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    for text in [Some(""), Some(" \r\n\t　"), None] {
        let at = Instant::now();
        for event in [
            Input::Release(1, Anchor { x: 0, y: 0 }, at),
            Input::Hotkey(1, at),
        ] {
            flow.apply(event);
            let mut job = rx.try_recv().unwrap();
            let output = execute(
                &mut job,
                &plan,
                Some("C:/Chrome.exe"),
                |mode| {
                    assert!(matches!(mode, CopyMode::Off));
                    let mut selection = selected(Focused);
                    selection.text = text.ok_or(SelectionError::Protected)?.into();
                    Ok(selection)
                },
                |_, _| panic!("空白和受保护选区不得查库"),
            );
            assert!(matches!(
                (&output, text),
                (Err(SelectionError::Protected), None) | (Err(SelectionError::Empty), Some(_))
            ));
            assert!(!matches!(
                flow.deliver((job, output), |_| true),
                Some(Delivery::Querying(..))
            ));
            assert!(flow.icon_deadline().is_none());
            assert!(rx.is_empty());
        }
    }
}

#[test]
fn resident_keeps_source_and_confines_only_copied_text_to_dictionary() {
    let plan = plan();
    for (path, copied) in [("C:/classic.exe", EditCopy), ("C:/msedge.exe", EdgePdfCopy)] {
        for source in [Focused, ParentDocument, copied] {
            let (tx, rx) = async_channel::bounded(1);
            let mut flow = Coordinator::new(tx);
            flow.apply(Input::Hotkey(1, Instant::now()));
            let mut read = rx.try_recv().unwrap();
            let result = execute(
                &mut read,
                &plan,
                Some(path),
                |mode| {
                    assert!(mode.allows_source(copied));
                    Ok(selected(source))
                },
                |_, _| panic!("取词时不能查库"),
            );
            assert!(matches!(
                flow.deliver((read, result), |_| true),
                Some(Delivery::Querying(_, None))
            ));
            let mut query = rx.try_recv().unwrap();
            assert!(
                matches!(&query.work, Work::Lookup { selection, .. } if selection.source == source)
            );
            let result = execute(
                &mut query,
                &plan,
                Some(path),
                |_| panic!("不能重复取词"),
                |text, local| {
                    assert_eq!(local, source == copied);
                    assert_eq!(text, " bilingual\r\n");
                    // 模拟未命中仍返回正文的引擎，检查能否进入在线提交分支。
                    Lookup::Text(text)
                },
            );
            let Some(Delivery::Finished(_, _, access, Ok(value))) =
                flow.deliver((query, result), |_| true)
            else {
                panic!("请求未完成")
            };
            if source == copied {
                assert_eq!(access, Access::LocalOnly);
                assert_eq!(value, Lookup::Failed(Failure::CopyLocalOnly));
            } else {
                assert_eq!(access, Access::AllowConfigured);
                assert_eq!(value, Lookup::Text(" bilingual\r\n".into()));
            }
            assert!(rx.is_empty());
        }
    }
}

#[test]
fn c02_document_owner_must_match_before_a_single_lookup() {
    let plan = plan();
    let path = Some("C:/msedge.exe");
    let point = Anchor { x: 12, y: 20 };
    for (preview, source, top, accept) in [
        (WebTableRow, Focused, 1., false),
        (WebTableRow, WebTableRow, 2., false),
        (WebTableRow, WebTableRow, 1., true),
        (WebListItem, WebTableRow, 1., false),
        (WebListItem, WebListItem, 2., false),
        (WebListItem, WebListItem, 1., true),
        (ZoteroPdf, Focused, 1., false),
        (ZoteroPdf, ZoteroPdf, 2., false),
        (ZoteroPdf, ZoteroPdf, 1., true),
    ] {
        let path = if preview == ZoteroPdf {
            Some("C:/Zotero.exe")
        } else {
            path
        };
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let Action::Preview(id, ..) = flow.apply(Input::Release(1, point, Instant::now())) else {
            panic!()
        };
        let read = |source, top| {
            let mut job = rx.try_recv().unwrap();
            let result = execute(
                &mut job,
                &plan,
                path,
                |mode| {
                    // 即使 Edge PDF 的复制已获准，网页预览和复核也只能只读。
                    assert!(matches!(mode, CopyMode::Off));
                    let mut snapshot = selected(source);
                    snapshot.bounds = vec![Some([top; 8])];
                    Ok(snapshot)
                },
                |_, _| panic!("复核前不能查库"),
            );
            (job, result)
        };
        assert!(flow.deliver(read(preview, 1.), |_| true).is_none());
        let when = flow.icon_deadline().unwrap().1;
        assert_eq!(flow.icon_target(id, when), Some((1, point)));
        flow.apply(Input::Click(id, Instant::now()));
        let next = flow.deliver(read(source, top), |_| true);
        if accept {
            assert!(matches!(next, Some(Delivery::Querying(current, Some(_))) if current == id));
            let mut query = rx.try_recv().unwrap();
            let result = execute(
                &mut query,
                &plan,
                path,
                |_| panic!(),
                |text, local| {
                    assert!(!local);
                    Lookup::Text(text)
                },
            );
            assert!(matches!(flow.deliver((query, result), |_| true),
                Some(Delivery::Finished(_, _, Access::AllowConfigured, Ok(Lookup::Text(text)))) if text == " bilingual\r\n"));
        } else {
            assert!(next.is_none());
        }
        assert!(rx.is_empty());
    }
}

#[test]
fn deny_before_read_and_reject_mismatched_source_or_changed_identity() {
    let plan = plan();
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    for path in [None, Some("C:/private.exe")] {
        flow.apply(Input::Hotkey(1, Instant::now()));
        let mut job = rx.try_recv().unwrap();
        let result = execute(
            &mut job,
            &plan,
            path,
            |_| panic!("无权取词"),
            |_, _| panic!(),
        );
        assert!(matches!(result, Err(SelectionError::Denied)));
    }
    for (path, source) in [("D:/Sample.exe", EditCopy), ("C:/Sample.exe", EdgePdfCopy)] {
        flow.apply(Input::Hotkey(1, Instant::now()));
        let mut job = rx.try_recv().unwrap();
        let result = execute(
            &mut job,
            &plan,
            Some(path),
            |_| Ok(selected(source)),
            |_, _| panic!(),
        );
        assert!(matches!(result, Err(SelectionError::Denied)));
    }
    flow.apply(Input::Hotkey(1, Instant::now()));
    let mut job = rx.try_recv().unwrap();
    let result = execute(
        &mut job,
        &plan,
        Some("C:/classic.exe"),
        |_| Ok(selected(EditCopy)),
        |_, _| panic!(),
    );
    assert!(matches!(
        flow.deliver((job, result), |_| true),
        Some(Delivery::Querying(_, None))
    ));
    let mut query = rx.try_recv().unwrap();
    let result = execute(
        &mut query,
        &plan,
        Some("D:/classic.exe"),
        |_| panic!(),
        |_, _| panic!("同名换路径不能查库"),
    );
    assert!(matches!(result, Err(SelectionError::Changed)));
}

#[test]
fn authorized_app_icon_is_read_only_and_hotkey_copy_can_hit_locally() {
    let plan = plan();
    let path = Some("C:/classic.exe");
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    let at = Instant::now();
    let point = Anchor { x: 12, y: 20 };
    let Action::Preview(id, ..) = flow.apply(Input::Release(1, point, at)) else {
        panic!()
    };
    let mut read = rx.try_recv().unwrap();
    let output = execute(
        &mut read,
        &plan,
        path,
        |mode| {
            assert!(matches!(mode, CopyMode::Off));
            Ok(selected(Focused))
        },
        |_, _| panic!(),
    );
    assert!(flow.deliver((read, output), |_| true).is_none());
    let when = flow.icon_deadline().unwrap().1;
    assert_eq!(flow.icon_target(id, when), Some((1, point)));
    flow.apply(Input::Click(id, Instant::now()));
    let mut verify = rx.try_recv().unwrap();
    let output = execute(
        &mut verify,
        &plan,
        path,
        |mode| {
            assert!(matches!(mode, CopyMode::Off));
            Ok(selected(EditCopy))
        },
        |_, _| panic!(),
    );
    assert!(matches!(output, Err(SelectionError::Denied)));
    assert!(flow.deliver((verify, output), |_| true).is_none());
    assert!(rx.is_empty());

    flow.apply(Input::Hotkey(1, Instant::now()));
    let mut manual = rx.try_recv().unwrap();
    let result = execute(
        &mut manual,
        &plan,
        path,
        |mode| {
            assert!(matches!(mode, CopyMode::Edit(exe) if exe == "classic.exe"));
            Ok(selected(EditCopy))
        },
        |_, _| panic!(),
    );
    assert!(matches!(
        flow.deliver((manual, result), |_| true),
        Some(Delivery::Querying(_, None))
    ));
    let mut query = rx.try_recv().unwrap();
    let output = execute(
        &mut query,
        &plan,
        path,
        |_| panic!(),
        |_, local| {
            assert!(local);
            Lookup::Local(crate::popup::sample_entry("双语的"))
        },
    );
    assert!(matches!(flow.deliver((query, output), |_| true),
        Some(Delivery::Finished(_, _, Access::LocalOnly, Ok(Lookup::Local(entry)))) if entry.senses[0].meaning == "双语的"));
}

#[test]
fn explicit_copy_still_echoes_locally_without_a_config() {
    let plan = RunMode::Copy(CopyMode::Edit("Sample.exe".into()), false)
        .plan(None)
        .unwrap();
    assert!(plan.service.is_none());
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    flow.apply(Input::Hotkey(1, Instant::now()));
    let mut job = rx.try_recv().unwrap();
    let result = execute(
        &mut job,
        &plan,
        None,
        |_| Ok(selected(EditCopy)),
        |_, _| panic!(),
    );
    assert!(matches!(
        flow.deliver((job, result), |_| true),
        Some(Delivery::Querying(_, None))
    ));
    let mut query = rx.try_recv().unwrap();
    let output = execute(
        &mut query,
        &plan,
        None,
        |_| panic!(),
        |text, _| Lookup::Text(text),
    );
    assert!(matches!(
        output,
        Ok(Output::Result(Lookup::Text(_), Access::LocalOnly))
    ));
}

#[test]
fn c02_vscode_only_native_resident_opt_in_can_read() {
    for path in ["C:/Code.exe", r"D:\Tools\CODE - INSIDERS.exe"] {
        for (mode, config) in [
            (RunMode::Resident, None),
            (RunMode::Resident, Some("version=1")),
            (
                RunMode::Service(glosel_core::config::Provider::Offline),
                Some("version=1\nselection.vscode_enabled=true"),
            ),
        ] {
            let plan = mode
                .plan(config.map(|c| Config::parse(c).unwrap()))
                .unwrap();
            let (tx, rx) = async_channel::bounded(1);
            let mut flow = Coordinator::new(tx);
            for event in [
                Input::Hotkey(1, Instant::now()),
                Input::Release(1, Anchor { x: 1, y: 2 }, Instant::now()),
            ] {
                flow.apply(event);
                let mut job = rx.try_recv().unwrap();
                assert!(matches!(
                    execute(
                        &mut job,
                        &plan,
                        Some(path),
                        |_| panic!("不能读取"),
                        |_, _| panic!()
                    ),
                    Err(SelectionError::Denied)
                ));
            }
        }
    }
    let config = Config::parse(
        "version=1\nselection.vscode_enabled=true\n[[apps]]\npath='D:/Code.exe'\nselection='deny'",
    )
    .unwrap();
    let plan = RunMode::Resident.plan(Some(config)).unwrap();
    let (tx, rx) = async_channel::bounded(1);
    let mut flow = Coordinator::new(tx);
    for (path, source, ok) in [
        ("D:/Code.exe", VsCode([1; 16]), false),
        ("C:/Code.exe", Focused, false),
        ("C:/Code.exe", EditCopy, false),
        ("C:/OtherCode.exe", VsCode([1; 16]), false),
        ("C:/Code.exe", VsCode([1; 16]), true),
    ] {
        flow.apply(Input::Hotkey(1, Instant::now()));
        let mut job = rx.try_recv().unwrap();
        let result = execute(
            &mut job,
            &plan,
            Some(path),
            |mode| {
                assert!(matches!(mode, CopyMode::Off));
                assert_ne!(path, "D:/Code.exe");
                Ok(selected(source))
            },
            |_, _| panic!(),
        );
        assert_eq!(result.is_ok(), ok);
    }
}

#[test]
fn c02_vscode_click_requires_the_same_revision_and_still_enabled() {
    let path = Some("C:/Code.exe");
    for (matches, disable) in [(true, false), (false, false), (true, true)] {
        let plan = RunMode::Resident
            .plan(Some(
                Config::parse(
                    "version=1\nselection.vscode_enabled=true\ntranslation.provider='offline'",
                )
                .unwrap(),
            ))
            .unwrap();
        let (tx, rx) = async_channel::bounded(1);
        let mut flow = Coordinator::new(tx);
        let point = Anchor { x: 1, y: 2 };
        let Action::Preview(id, ..) = flow.apply(Input::Release(1, point, Instant::now())) else {
            panic!()
        };
        let mut job = rx.try_recv().unwrap();
        let mut token = selected(VsCode([1; 16]));
        token.text.clear();
        let result = execute(&mut job, &plan, path, |_| Ok(token), |_, _| panic!());
        assert!(flow.deliver((job, result), |_| true).is_none());
        assert_eq!(
            flow.icon_target(id, flow.icon_deadline().unwrap().1),
            Some((1, point))
        );
        flow.apply(Input::Click(id, Instant::now()));
        let mut job = rx.try_recv().unwrap();
        let result = execute(
            &mut job,
            &plan,
            path,
            |_| Ok(selected(VsCode([u8::from(matches); 16]))),
            |_, _| panic!(),
        );
        assert_eq!(flow.deliver((job, result), |_| true).is_some(), matches);
        if matches {
            let mut job = rx.try_recv().unwrap();
            if disable {
                plan.vscode
                    .store(false, std::sync::atomic::Ordering::Release)
            }
            let result = execute(
                &mut job,
                &plan,
                path,
                |_| panic!(),
                |text, local| {
                    assert!(!disable && local);
                    assert_eq!(text, " bilingual\r\n");
                    Lookup::Text(text)
                },
            );
            assert_eq!(result.is_ok(), !disable);
        }
        assert!(rx.is_empty());
    }
}
