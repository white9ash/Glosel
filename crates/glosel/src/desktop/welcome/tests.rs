//! 只向临时目录写入，注册和凭据检查均由替身计数。
use super::{Availability, Choices, Format, Provider, RunMode, Settings, needed};
use crate::{
    desktop::{dictionary_update, query},
    sandbox::Sandbox,
};
use glosel_core::{
    Failure,
    config::{Adapter, Trigger},
};
use glosel_engine::package::Release;
use std::{fs, io};

#[test]
fn c18_portable_setup_never_registers_and_restart_preserves_settings() {
    let dir = Sandbox::new();
    let store = Settings::isolated_portable(dir.path());
    let done = Choices::default()
        .finish(&store, || panic!(), |_, _| panic!(), || panic!())
        .unwrap();
    assert!(!done.registration_failed);
    let restart = Settings::isolated_portable(dir.path());
    let loaded = restart.load().unwrap();
    assert!(!needed(&RunMode::Resident, loaded.as_ref()));
    assert!(loaded == Some(done.config));
}

#[test]
fn b17_to_b20_install_upgrade_edit_and_restart_keep_access_boundaries() {
    use glosel_core::config::{Shortcut, Theme};
    for upgraded in [false, true] {
        let dir = Sandbox::new();
        let settings = Settings::isolated(dir.path());
        let path = dir.path().join("config.toml");
        if upgraded {
            fs::write(&path,"version=1\ntranslation.provider='offline'\n[[apps]]\npath='C:/Private.exe'\nselection='deny'").unwrap();
        }
        let mut registrations = 0;
        if needed(&RunMode::Resident, settings.load().unwrap().as_ref()) {
            let done = Choices::default()
                .finish(
                    &settings,
                    || panic!(),
                    |_, _| panic!(),
                    || {
                        registrations += 1;
                        Err(io::ErrorKind::PermissionDenied.into())
                    },
                )
                .unwrap();
            assert!(done.registration_failed);
        }
        assert_eq!(registrations, usize::from(!upgraded));
        let old = settings.load().unwrap().unwrap();
        assert!(!needed(&RunMode::Resident, Some(&old)));
        assert!(old.hotkeys().vocabulary.is_none());
        let before = settings.source().unwrap().unwrap();
        let mut draft = old.draft();
        draft.appearance.theme = Theme::Dark;
        draft.appearance.font_size = 20;
        draft.hotkeys.vocabulary = Some(Shortcut::new(true, false, true, "8").unwrap());
        draft.icon = false;
        draft.excluded.push("Reader.exe".into());
        let edited = draft.validate().unwrap();
        let writable = fs::metadata(&path).unwrap().permissions();
        let mut denied = writable.clone();
        denied.set_readonly(true);
        fs::set_permissions(&path, denied).unwrap();
        let failed = settings.apply(Some(&before), &edited, |_| panic!());
        fs::set_permissions(&path, writable).unwrap();
        assert!(failed.is_err());
        assert_eq!(settings.source().unwrap().unwrap(), before);
        settings
            .apply(Some(&before), &edited, |_| panic!())
            .unwrap();
        let restart = Settings::isolated(dir.path());
        let loaded = restart.load().unwrap().unwrap();
        assert!(!needed(&RunMode::Resident, Some(&loaded)));
        assert!(loaded == edited && loaded.appearance().theme == Theme::Dark);
        assert_eq!(
            loaded.hotkeys().vocabulary.unwrap().to_string(),
            "Ctrl+Shift+8"
        );
        assert_eq!(loaded.upload_rule_count(), 0);
        assert_eq!(loaded.provider(), Provider::Offline);
        let plan = RunMode::Resident.plan(Some(loaded)).unwrap();
        assert!(!plan.allow_preview(Some("C:/Book.exe")));
        assert!(plan.copy_for(Some("C:/Reader.exe")).is_ok());
        assert_eq!(plan.copy_for(Some("C:/Private.exe")).is_err(), upgraded);
        restart.change_icon(true).unwrap();
        let plan = RunMode::Resident.plan(restart.load().unwrap()).unwrap();
        assert!(plan.allow_preview(Some("C:/Book.exe")));
        assert!(!plan.allow_preview(Some("C:/Reader.exe")));
        assert_eq!(plan.allow_preview(Some("C:/Private.exe")), !upgraded);
    }
}

#[test]
fn b17_first_run_skip_and_restart_without_registration() {
    for provider in [
        Provider::Offline,
        Provider::GoogleWeb,
        Provider::GoogleCloud,
    ] {
        let dir = Sandbox::new();
        let store = Settings::isolated(dir.path());
        assert!(needed(&RunMode::Resident, store.load().unwrap().as_ref()));
        for mode in [
            RunMode::Demo,
            RunMode::Service(provider),
            RunMode::CheckConfig,
            RunMode::OpenVocabulary,
        ] {
            assert!(!needed(&mode, None));
        }
        let choices = Choices {
            provider,
            autostart: false,
            ..Default::default()
        };
        let mut calls = 0;
        let done = choices
            .finish(
                &store,
                || {
                    calls += 1;
                    Ok(())
                },
                |_, _| panic!(),
                || panic!(),
            )
            .unwrap();
        assert!(!done.registration_failed);
        assert_eq!(calls, usize::from(provider == Provider::GoogleCloud));
        assert_eq!(done.config.provider(), provider);
        assert_eq!(done.config.upload_rule_count(), 0);
        let reload = store.load().unwrap().unwrap();
        assert!(!needed(&RunMode::Resident, Some(&reload)));
        assert!(reload == done.config);
        assert!(!dir.path().join("dictionaries").exists());
        assert!(!dir.path().join("vocabulary.sqlite").exists());
    }
}

#[test]
fn c07_skip_after_failed_install_keeps_offline_choices_on_restart() {
    let dir = Sandbox::new();
    let store = Settings::isolated(dir.path());
    let mut choices = Choices {
        package: Some((Format::Package, dir.path().join("公开词库 Sample"))),
        autostart: false,
        ..Choices::default()
    };
    let error = choices
        .finish(
            &store,
            || panic!(),
            |_, _| anyhow::bail!("清单无效"),
            || panic!(),
        )
        .err()
        .unwrap();
    assert!(error.to_string().contains("跳过"));
    assert!(store.source().unwrap().is_none());
    choices.package = None;
    let done = choices
        .finish(&store, || panic!(), |_, _| panic!(), || panic!())
        .unwrap();
    assert!(!done.registration_failed);
    let config = Settings::isolated(dir.path()).load().unwrap().unwrap();
    assert!(!needed(&RunMode::Resident, Some(&config)));
    assert_eq!(config.provider(), Provider::Offline);
    assert_eq!(config.upload_rule_count(), 0);
    assert!(config.hotkeys().vocabulary.is_none());
    let access = config
        .access(Trigger::Hotkey, Some("C:/Samples/Code.exe"))
        .unwrap();
    assert_eq!(access.copy, Adapter::Off);
    assert!(!access.allow_copy_upload);
}

#[test]
fn b17_upgrade_and_invalid_profiles_never_trigger_setup() {
    let dir = Sandbox::new();
    let store = Settings::isolated(dir.path());
    let path = dir.path().join("config.toml");
    let original = r#"version=1
translation.provider="google-web"
selection.copy_enabled=true
[[apps]]
path="C:/test/private.exe"
selection="deny"
[[apps]]
path="C:/test/code.exe"
copy="vscode"
"#;
    fs::write(&path, original).unwrap();
    let config = store.load().unwrap().unwrap();
    assert!(!needed(&RunMode::Resident, Some(&config)));
    assert_eq!(config.provider(), Provider::GoogleWeb);
    assert!(
        config
            .access(Trigger::Hotkey, Some("C:/test/private.exe"))
            .is_none()
    );
    let access = config
        .access(Trigger::Hotkey, Some("C:/test/code.exe"))
        .unwrap();
    assert_eq!(access.copy, Adapter::Vscode);
    assert!(!access.allow_copy_upload);
    for text in [original, "version=1\ninvalid='PRIVATE'"] {
        fs::write(&path, text).unwrap();
        let result = Choices::default().finish(&store, || panic!(), |_, _| panic!(), || panic!());
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    assert!(store.load().is_err());
}

#[test]
fn b17_install_local_package_and_handle_registration_failure() {
    let dir = Sandbox::new();
    let source = Sandbox::new();
    let db = source.path().join("ecdict-p03.sqlite");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(
            "CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT);
         CREATE TABLE forms(form TEXT PRIMARY KEY, lemma TEXT);
         INSERT INTO entries VALUES ('bilingual','双语的'),('action','行动');
         INSERT INTO forms VALUES ('actioned','action');",
        )
        .unwrap();
    let release = Release::for_database(1, &db).unwrap();
    fs::write(source.path().join("manifest.json"), release.encode()).unwrap();
    let store = Settings::isolated(dir.path());
    let choices = Choices {
        package: Some((Format::Package, source.path().to_owned())),
        ..Choices::default()
    };
    let destination = dir.path().join("dictionaries");
    assert!(choices.autostart);
    let done = choices
        .finish(
            &store,
            || panic!(),
            |format, path| format.install_in(path, destination.clone()),
            || {
                assert!(store.load().unwrap().is_some());
                Err(io::ErrorKind::PermissionDenied.into())
            },
        )
        .unwrap();
    assert!(done.registration_failed);
    assert_eq!(done.config.provider(), Provider::Offline);
    release
        .verify(&destination.join(release.filename()))
        .unwrap();
    assert!(destination.join("active.json").exists());
    assert!(!needed(&RunMode::Resident, store.load().unwrap().as_ref()));
    check_first_word(&dir);
}

fn check_first_word(dir: &Sandbox) {
    let loaded = Settings::isolated(dir.path()).load().unwrap();
    assert!(!needed(&RunMode::Resident, loaded.as_ref()));
    let plan = RunMode::Resident.plan(loaded).unwrap();
    assert_eq!(plan.service, Some(Provider::Offline));
    assert!(plan.ordered_config().is_none());
    let resolve = query::resolver_with_updates(
        &plan,
        || panic!(),
        || dictionary_update::active_database(&dir.path().join("dictionaries")),
    );
    let query::Lookup::Local(entry) = resolve("bilingual".into(), true) else {
        panic!("重启后未命中首次查词样例");
    };
    assert!(entry.senses.iter().any(|s| s.meaning.contains("双语的")));
}

#[test]
fn c07_guidance_distinguishes_missing_broken_and_installed() {
    let missing = Availability::detect(query::validate_samples(&Ok(None)));
    assert!(missing == Availability::Missing);
    assert!(missing.hint(Provider::Offline).contains("暂时无法查词"));
    assert!(missing.hint(Provider::GoogleWeb).contains("发送原文"));
    assert!(missing.hint(Provider::GoogleCloud).contains("发送原文"));
    let broken = Availability::detect(query::validate_samples(&Err(
        Failure::DictionaryUnavailable,
    )));
    assert!(broken == Availability::Broken);
    assert!(Availability::detect(Ok(())) == Availability::Ready);
}

#[test]
fn c07_invalid_csv_keeps_setup_retryable_and_existing_database_intact() {
    let dir = Sandbox::new();
    let store = Settings::isolated(dir.path());
    let destination = dir.path().join("dictionaries");
    let source = Sandbox::new();
    let csv = source.path().join("ecdict.csv");
    fs::write(&csv, b"invalid").unwrap();
    let choices = Choices {
        package: Some((Format::Csv, csv.clone())),
        ..Default::default()
    };
    let error = choices
        .finish(
            &store,
            || panic!(),
            |format, path| format.install_in(path, destination.clone()),
            || panic!(),
        )
        .err()
        .unwrap();
    assert!(error.to_string().contains("CSV"));
    assert!(store.load().unwrap().is_none());
    assert!(
        dictionary_update::active_database(&destination)
            .unwrap()
            .is_none()
    );
    assert!(
        fs::read_dir(&destination)
            .unwrap()
            .all(|item| item.unwrap().file_name() == "install.lock")
    );
    let release = dictionary_update::tests::package(source.path(), 2);
    Format::Package
        .install_in(source.path(), destination.clone())
        .unwrap();
    assert!(Format::Csv.install_in(&csv, destination.clone()).is_err());
    release
        .verify(&destination.join(release.filename()))
        .unwrap();
    assert!(Release::read(&destination.join("active.json")).unwrap() == release);
}

#[test]
#[ignore = "需要本机 target/p03/ecdict.csv，仅在隔离临时目录建库"]
fn c07_local_csv_first_word_and_restart() {
    let dir = Sandbox::new();
    let store = Settings::isolated(dir.path());
    let csv = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p03/ecdict.csv");
    let choices = Choices {
        package: Some((Format::Csv, csv)),
        autostart: false,
        ..Default::default()
    };
    assert!(needed(&RunMode::Resident, store.load().unwrap().as_ref()));
    let done = choices
        .finish(
            &store,
            || panic!(),
            |format, path| format.install_in(path, dir.path().join("dictionaries")),
            || panic!(),
        )
        .unwrap();
    assert_eq!(done.config.provider(), Provider::Offline);
    check_first_word(&dir);
}

#[test]
fn b17_failed_setup_does_not_register_or_overwrite_concurrent_configuration() {
    let dir = Sandbox::new();
    let store = Settings::isolated(dir.path());
    let choices = Choices {
        provider: Provider::GoogleCloud,
        package: Some((Format::Package, dir.path().to_owned())),
        ..Choices::default()
    };
    assert!(
        choices
            .finish(
                &store,
                || anyhow::bail!("缺少凭据"),
                |_, _| panic!(),
                || panic!()
            )
            .is_err()
    );
    assert!(
        choices
            .finish(
                &store,
                || Ok(()),
                |_, _| anyhow::bail!("词库无效"),
                || panic!()
            )
            .is_err()
    );
    assert!(store.load().unwrap().is_none());
    assert!(
        choices
            .finish(
                &store,
                || Ok(()),
                |_, _| {
                    store.initialize()?;
                    Ok(())
                },
                || panic!()
            )
            .is_err()
    );
    assert_eq!(store.load().unwrap().unwrap().provider(), Provider::Offline);
}
