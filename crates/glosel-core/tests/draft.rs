use glosel_core::config::{
    Adapter, Config, Provider, Trigger,
    draft::{Application, Engine},
};

#[test]
fn b18_draft_preserves_legacy_routes_and_inactive_engines() {
    for translation in [
        "provider='offline'",
        "provider='google-cloud'",
        "order=['google-web','local']\nallow_fallback=true",
    ] {
        let text = format!(
            r#"version=1
[icon]
enabled=false
excluded_apps=['Reader.exe']
[translation]
{translation}
collins_loopback_port=8765
[[translation.openai]]
id='local'
base_url='http://127.0.0.1:8080/v1'
model='sample'
system_prompt="第一行\n第二行"
stream=true
[[apps]]
path='C:/Reader.exe'
selection='deny'"#
        );
        let original = Config::parse(&text).unwrap();
        let draft = original.draft().map(Clone::clone);
        assert_eq!(draft.engines.len(), 1);
        let changed = draft.validate().unwrap();
        assert!(changed == original);
    }
}

#[test]
fn b18_exclusion_and_deny_are_distinct_and_invalid_copy_is_never_applied() {
    let base = Config::parse("version=1").unwrap();
    let mut draft = base.draft();
    draft.excluded.push("Reader.exe".into());
    draft.apps.push(Application {
        path: "C:/Other.exe".into(),
        deny: true,
        copy: Adapter::Off,
        upload: false,
    });
    let config = draft.validate().unwrap();
    assert!(
        config
            .access(Trigger::Preview, Some("C:/Reader.exe"))
            .is_none()
    );
    assert!(
        config
            .access(Trigger::Hotkey, Some("C:/Reader.exe"))
            .is_some()
    );
    for trigger in [Trigger::Preview, Trigger::Hotkey] {
        assert!(config.access(trigger, Some("C:/Other.exe")).is_none());
    }
    let mut invalid = config.draft();
    invalid.apps[0].upload = true;
    assert!(invalid.validate().is_err());
    let mut next = config.draft();
    next.copy = true;
    next.apps.push(Application {
        path: "C:/Sample.exe".into(),
        deny: false,
        copy: Adapter::Edit,
        upload: true,
    });
    next.order.push("google-web".into());
    let next = next.validate().unwrap();
    assert_eq!(next.provider(), Provider::GoogleWeb);
    assert!(next.allows_copy_upload("C:/Sample.exe", Adapter::Edit));
    assert!(!config.allows_copy_upload("C:/Sample.exe", Adapter::Edit));
}

#[test]
fn b18_engine_order_never_implies_permission_to_forward() {
    let mut draft = Config::parse("version=1\ntranslation.provider='offline'")
        .unwrap()
        .draft();
    draft.engines.push(Engine {
        id: "local".into(),
        base_url: "http://127.0.0.1:8080/v1".into(),
        model: "fixture".into(),
        stream: true,
        ..Engine::default()
    });
    draft.order = vec!["local".into(), "google-web".into()];
    let config = draft.validate().unwrap();
    assert!(!config.allows_fallback());
    assert_eq!(config.provider(), Provider::Offline);
    let mut next = config.draft();
    next.fallback = true;
    next.order.swap(0, 1);
    let reordered = next.validate().unwrap();
    assert_eq!(
        reordered.services().map(|s| s.id()).collect::<Vec<_>>(),
        ["google-web", "local"]
    );
    assert!(reordered.allows_fallback());
    let mut invalid = reordered.draft();
    invalid.engines[0].base_url = "https://example.invalid/api?private".into();
    assert!(invalid.validate().is_err());
}
