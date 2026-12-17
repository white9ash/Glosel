use glosel_core::config::{Adapter, Config, Provider, Trigger::*};

#[test]
fn explicit_and_minimal_offline_configs_round_trip() {
    let example = r"version=1
icon.enabled=true
icon.excluded_apps=['example-reader.exe']
selection.copy_enabled=false
translation.provider='offline'
[[apps]]
path='C:\Example\Editor\Code.exe'
selection='uia'
copy='off'
allow_copy_upload=false";
    for sample in [example, "version = 1", "\u{feff}version=1"] {
        let config = Config::parse(sample).unwrap();
        assert_eq!(config.provider(), Provider::Offline);
        assert!(config.icon_enabled());
        let access = config
            .access(Hotkey, Some(r"C:\Example\Editor\Code.exe"))
            .unwrap();
        assert_eq!(access.copy, Adapter::Off);
        assert!(!access.allow_copy_upload);
        assert!(Config::parse(&config.encode().unwrap()).unwrap() == config);
    }
}

#[test]
fn invalid_data_never_appears_in_diagnostics() {
    for text in [
        "",
        "version=0",
        "version=2",
        "version=1\nversion=1",
        "version=1\nkey='PRIVATE'",
        "version=1\n[icon]\nunknown='PRIVATE'",
        "version=1\n[translation]\napi_key='PRIVATE'",
        "version=1\ntranslation.provider='PRIVATE'",
        "version=1\nicon.excluded_apps=['a.exe','A.EXE']",
        "version=1\nicon.excluded_apps=['a/b.exe']",
        "version=1\n[[apps]]\npath='C:/PRIVATE.exe'\nselection='all'",
        "version=1\n[[apps]]\npath='C:/a.exe'\n[[apps]]\npath='c:\\A.exe'",
    ] {
        let error = Config::parse(text).err().unwrap();
        assert!(!format!("{error:?} {error}").contains("PRIVATE"));
    }
    for path in [
        r"Code.exe",
        r"C:Code.exe",
        r"\\server\a.exe",
        r"C:\..\a.exe",
        r"C:\a\.\a.exe",
        r"C:\a\\b.exe",
        r"C:\*.exe",
        r"C:\a?.exe",
        r"C:\bad. \a.exe",
        r"C:\con.exe",
        r"C:\x:stream.exe",
        r"C:\.exe",
    ] {
        assert!(
            Config::parse(&format!("version=1\n[[apps]]\npath='{path}'")).is_err(),
            "{path}"
        );
    }
    for (global, rule) in [
        (false, "copy='edit'"),
        (true, "copy='edit'\nselection='deny'"),
        (true, "allow_copy_upload=true"),
        (true, "copy='edge-pdf'"),
        (true, "copy='vscode'"),
        (true, "copy='auto'"),
    ] {
        assert!(
            Config::parse(&format!(
                "version=1\nselection.copy_enabled={global}\n[[apps]]\npath='C:/app.exe'\n{rule}"
            ))
            .is_err()
        );
    }
}

#[test]
fn upload_requires_the_exact_rule_adapter_and_online_service() {
    for provider in ["offline", "google-web", "google-cloud"] {
        for allow in [false, true] {
            let config = Config::parse(&format!(
                r#"
version=1
translation.provider='{provider}'
selection.copy_enabled=true
[[apps]]
path='C:/Code.exe'
copy='vscode'
allow_copy_upload={allow}
[[apps]]
path='C:/Code - Insiders.exe'
copy='vscode'
allow_copy_upload=true
[[apps]]
path='C:/msedge.exe'
copy='edge-pdf'
allow_copy_upload={allow}
[[apps]]
path='C:/工具/编辑器.exe'
copy='edit'
allow_copy_upload={allow}
[[apps]]
path='D:/Code.exe'
copy='vscode'
"#
            ))
            .unwrap();
            assert_eq!(
                config.upload_rule_count(),
                if allow && provider != "offline" { 2 } else { 0 }
            );
            for (path, adapter) in [
                ("C:/msedge.exe", Adapter::EdgePdf),
                ("C:/工具/编辑器.exe", Adapter::Edit),
            ] {
                for source in [Adapter::EdgePdf, Adapter::Edit, Adapter::Off] {
                    assert_eq!(
                        config.allows_copy_upload(path, source),
                        provider != "offline" && allow && source == adapter
                    );
                }
            }
            for path in [
                "C:/Code - Insiders.exe",
                "D:/Code.exe",
                "E:/Code.exe",
                "Code.exe",
            ] {
                assert!(!config.allows_copy_upload(path, Adapter::Edit));
            }
        }
    }
}

#[test]
fn full_path_and_entry_both_constrain_access() {
    let config = Config::parse(
        r#"version=1
icon.excluded_apps=['blocked.EXE']
selection.copy_enabled=true
[[apps]]
path='C:\blocked.exe'
[[apps]]
path='C:\deny.exe'
selection='deny'
[[apps]]
path='C:\工具\Sample.exe'
copy='edit'
allow_copy_upload=true
"#,
    )
    .unwrap();
    for trigger in [Preview, Hotkey] {
        for path in [None, Some(""), Some("relative.exe"), Some("c:/DENY.EXE")] {
            assert!(config.access(trigger, path).is_none());
        }
        assert_eq!(
            config
                .access(trigger, Some("C:/Other/Code.exe"))
                .unwrap()
                .copy,
            Adapter::Off
        );
    }
    assert!(config.access(Preview, Some("C:/blocked.exe")).is_none());
    assert!(config.access(Hotkey, Some("C:/blocked.exe")).is_some());
    let path = Some("c:/工具/SAMPLE.exe");
    let preview = config.access(Preview, path).unwrap();
    assert_eq!(preview.copy, Adapter::Off);
    assert!(!preview.allow_copy_upload);
    let manual = config.access(Hotkey, path).unwrap();
    assert_eq!(manual.copy, Adapter::Edit);
    assert!(manual.allow_copy_upload);
    let disabled = Config::parse("version=1\nicon.enabled=false").unwrap();
    assert!(disabled.access(Preview, path).is_none());
    assert!(disabled.access(Hotkey, path).is_some());
}

#[test]
fn vscode_setting_is_independent_of_legacy_copy_and_preserves_deny() {
    let config = Config::parse(
        r#"version=1
selection.copy_enabled=true
[[apps]]
path='C:/Code.exe'
copy='vscode'
allow_copy_upload=true
[[apps]]
path='D:/Code.exe'
selection='deny'"#,
    )
    .unwrap();
    assert!(!config.vscode_enabled());
    assert_eq!(config.upload_rule_count(), 0);
    let mut draft = config.draft();
    assert!(!draft.vscode);
    assert_eq!(draft.apps[0].copy, Adapter::Off);
    assert!(!draft.apps[0].upload);
    draft.vscode = true;
    draft.copy = false;
    let encoded = draft.validate().unwrap().encode().unwrap();
    assert!(!encoded.contains("\"vscode\""));
    let saved = Config::parse(&encoded).unwrap();
    assert!(saved.vscode_enabled());
    assert!(saved.access(Hotkey, Some("D:/Code.exe")).is_none());
    assert_eq!(
        saved.access(Hotkey, Some("C:/Code.exe")).unwrap().copy,
        Adapter::Off
    );
    assert!(!Adapter::Edit.supports("C:/CODE - INSIDERS.EXE"));
}
