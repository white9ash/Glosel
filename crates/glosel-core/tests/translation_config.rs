//! B10 只检查配置，不读凭据、不连接真实服务。
use glosel_core::config::{Config, Provider, TranslationService::*};

const AI: &str = r#"
[[translation.openai]]
id = "local"
base_url = "http://127.0.0.1:8080/v1/"
model = "example"
"#;

fn parse(input: &str) -> Config {
    let config = Config::parse(input).unwrap();
    let encoded = config.encode().unwrap();
    assert!(Config::parse(&encoded).unwrap() == config);
    config
}

fn invalid(input: &str, field: &str) {
    let error = Config::parse(input).err().unwrap();
    let text = format!("{error} {error:?}");
    assert!(text.contains(field), "{text}");
    assert!(!text.contains("PRIVATE"));
}

#[test]
fn b10_documented_example_keeps_ai_first_and_does_not_enable_google_implicitly() {
    let example = include_str!("../../../docs/user/usage.md")
        .split("### 多服务配置")
        .nth(1)
        .unwrap()
        .split("```toml")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let config = parse(example);
    let enabled: Vec<_> = config.services().collect();
    assert!(
        matches!(enabled.as_slice(), [OpenAi(service), GoogleWeb] if service.stream() && service.id() == "local-ai")
    );
    assert_eq!(config.provider(), Provider::Offline);
}

#[test]
fn b12_fallback_requires_nonempty_order_and_preserves_copy_permissions() {
    for selection in ["", "order=[]", "provider='google-cloud'"] {
        invalid(
            &format!("version=1\n[translation]\n{selection}\nallow_fallback=true"),
            "allow_fallback",
        );
    }
    let original = parse(&format!(
        "version=1\ntranslation.order=['local','google-web']\n{AI}"
    ));
    assert!(!original.allows_fallback());
    let config = parse(&format!(
        r#"version=1
selection.copy_enabled=true
translation.order=['local','google-web']
translation.allow_fallback=true
{AI}
[[apps]]
path="C:/Editor.exe"
copy="edit"
allow_copy_upload=true
[[apps]]
path="C:/Other.exe"
copy="edit"
"#
    ));
    use glosel_core::config::Adapter;
    assert!(config.allows_fallback());
    assert_eq!(config.upload_rule_count(), 1);
    assert!(config.allows_copy_upload("C:/Editor.exe", Adapter::Edit));
    assert!(!config.allows_copy_upload("C:/Other.exe", Adapter::Edit));
    assert!(!config.allows_copy_upload("C:/Editor.exe", Adapter::EdgePdf));
}

#[test]
fn b10_legacy_provider_never_enables_saved_services_or_fallbacks() {
    for (name, provider) in [
        ("offline", Provider::Offline),
        ("google-cloud", Provider::GoogleCloud),
        ("google-web", Provider::GoogleWeb),
    ] {
        let config = parse(&format!("version=1\ntranslation.provider='{name}'\n{AI}"));
        assert_eq!(config.provider(), provider);
        assert!(!config.encode().unwrap().contains("order ="));
        assert!(match provider {
            Provider::GoogleWeb => config.services().eq([GoogleWeb]),
            Provider::GoogleCloud => config.services().eq([GoogleCloud]),
            Provider::Offline => config.services().next().is_none(),
        });
    }
    for selection in ["", "translation.order=[]"] {
        let config = parse(&format!("version=1\n{selection}\n{AI}"));
        assert_eq!(config.provider(), Provider::Offline);
        assert_eq!(config.services().count(), 0);
    }
}

#[test]
fn b10_order_is_explicit_and_round_trips_without_secrets() {
    let config = parse(&format!(
        r#"version=1
[translation]
order = ["remote","google-cloud","local","google-web"]
collins_loopback_port = 8178
{AI}
[[translation.openai]]
id = "remote"
base_url = "https://EXAMPLE.invalid:443/team/v1/"
model = "org/model:1"
system_prompt = "第一行\n  第二行"
stream = true
[[translation.openai]]
id = "inactive"
base_url = "https://example.invalid/team/v1"
model = "other"
"#
    ));
    let enabled: Vec<_> = config.services().collect();
    let [OpenAi(remote), GoogleCloud, OpenAi(local), GoogleWeb] = enabled.as_slice() else {
        panic!("服务顺序错误");
    };
    assert_eq!(remote.id(), "remote");
    assert_eq!(remote.base_url(), "https://example.invalid/team/v1");
    assert_eq!(remote.model(), "org/model:1");
    assert_eq!(remote.system_prompt(), "第一行\n  第二行");
    assert!(remote.stream());
    assert_eq!(local.id(), "local");
    assert!(!local.stream());
    assert!(local.system_prompt().contains("简体中文"));
    assert_eq!(config.collins_loopback_port().unwrap().get(), 8178);
    assert_eq!(config.provider(), Provider::Offline);
    let saved = config.encode().unwrap();
    assert!(saved.contains("inactive"));
    for absent in ["api_key", "credential", "provider ="] {
        assert!(!saved.contains(absent));
    }
}

#[test]
fn b10_rejects_conflicts_unknown_services_and_repeated_targets() {
    for (settings, field) in [
        ("provider='offline'\norder=[]", "provider"),
        ("order=['google-cloud','google-cloud']", "第 2 项重复"),
        ("order=['local','google-web','local']", "第 3 项重复"),
        ("order=['offline']", "第 1 项"),
        ("order=['google-web','PRIVATE']", "第 2 项"),
    ] {
        invalid(
            &format!("version=1\n[translation]\n{settings}\n{AI}"),
            field,
        );
    }
    let config = format!("version=1\n{AI}");
    invalid(&format!("{config}{AI}"), "id 重复");
    let alias = AI
        .replace("id = \"local\"", "id = \"another\"")
        .replace("/v1/", "/v1");
    invalid(&format!("{config}{alias}"), "组合重复");
    for name in [
        "",
        "offline",
        "google-web",
        "google-cloud",
        "PRIVATE",
        "ai service",
        "a/b",
    ] {
        invalid(&config.replace("\"local\"", &format!("\"{name}\"")), "id");
    }
    for (extra, field) in [
        ("system_prompt='   '", "system_prompt"),
        ("api_key='PRIVATE'", "行"),
        ("stream='PRIVATE'", "行"),
        ("enabled=true", "行"),
    ] {
        invalid(&format!("{config}{extra}"), field);
    }
    invalid(&config.replace("example", "   "), "model");
    invalid(&config.replace("model = \"example\"", ""), "model");
    invalid("version=1\n[[translation.openai]]\nid='abc'", "base_url");
}

#[test]
fn b10_validates_urls_without_network_or_echoing_values() {
    let with_url = |value: &str| {
        format!(
            "version=1\n{}",
            AI.replace("http://127.0.0.1:8080/v1/", value)
        )
    };
    for url in [
        "https://example.invalid",
        "http://localhost:8000/v1",
        "http://[::1]:8080/v1",
    ] {
        parse(&with_url(url));
    }
    for url in [
        "",
        "relative/v1",
        "file:///PRIVATE",
        "https:example.invalid",
        "https:example.invalid/path://v1",
        "https:///v1",
        "http://example.invalid/v1",
        "http://localhost.example.invalid",
        "http://[::2]",
        "https://name:PRIVATE@example.invalid",
        "https://@example.invalid",
        "https://example.invalid/?token=PRIVATE",
        "https://example.invalid/#PRIVATE",
        "https://example.invalid:0/v1",
        "https://example.invalid:99999",
        "https://example.invalid/v 1",
        "https://example.invalid/v\\n1",
    ] {
        invalid(&with_url(url), "base_url");
    }
}
