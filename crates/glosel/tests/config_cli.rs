//! 只向子进程提供独立的 APPDATA 和临时便携目录，不改宿主环境或真实配置。
#![cfg(windows)]
#[path = "../src/sandbox.rs"]
mod sandbox;
use sandbox::Sandbox as Profile;
use std::{fs, process::Command};

impl Profile {
    fn run(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_glosel"));
        cmd.env("APPDATA", self.path());
        cmd
    }
}

#[test]
fn c23_licenses_are_embedded_and_do_not_initialize_a_profile() {
    let profile = Profile::new();
    let output = profile
        .run()
        .current_dir(profile.path())
        .arg("--licenses")
        .output()
        .unwrap();
    assert!(output.status.success() && output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with(include_str!("../../../LICENSE")));
    assert!(text.contains("第三方声明"));
    assert!(fs::read_dir(profile.path()).unwrap().next().is_none());
}

#[test]
fn c21_version_matches_about_and_never_initializes_a_profile() {
    let profile = Profile::new();
    assert_eq!(glosel_core::release::VERSION, env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let output = profile.run().arg(flag).output().unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim_end(),
            glosel_core::release::PRODUCT
        );
    }
    assert!(!profile.path().join("Glosel").exists());
}

#[test]
fn b09_worker_exits_on_eof_or_incomplete_frame_without_loading_profile() {
    use std::{io::Write, process::Stdio};
    let profile = Profile::new();
    for input in [&[][..], &[0, 2, 4, 0, 0, 0, b'e', b'n', b'a']] {
        let mut child = profile
            .run()
            .arg("--speech-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        assert!(!profile.path().join("Glosel").exists());
    }
}

fn dictionary_package(source: &Profile, version: u64) {
    let db = source.path().join("ecdict-p03.sqlite");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(
            "CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT);
         CREATE TABLE forms(form TEXT PRIMARY KEY, lemma TEXT);
         INSERT INTO entries VALUES ('bilingual','双语的'), ('action','行动');
         INSERT INTO forms VALUES ('actioned','action');",
        )
        .unwrap();
    let release = glosel_engine::package::Release::for_database(version, &db).unwrap();
    fs::write(source.path().join("manifest.json"), release.encode()).unwrap();
}

#[test]
fn c18_portable_and_installed_commands_use_separate_roots_across_moves() {
    let profile = Profile::new();
    let package = Profile::new();
    dictionary_package(&package, 7);
    // 让带 SHA-256 的版本文件名一定超过 260 个 UTF-16 单元。
    let pad = 166usize.saturating_sub(profile.path().to_str().unwrap().encode_utf16().count());
    let target = profile.path().join("a".repeat(pad)).join("target");
    let portable = target.join("release");
    let cwd = profile.path().join("中文 工作目录");
    let installed = profile.path().join("Glosel");
    let data = portable.join("GloselData");
    fs::create_dir_all(&portable).unwrap();
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(&installed).unwrap();
    let legacy = "version=1\ntranslation.provider='google-web'\n[[apps]]\npath='C:/Private.exe'\nselection='deny'";
    fs::write(installed.join("config.toml"), legacy).unwrap();
    let check = |mut cmd: Command, args: &[&str], ok: bool| {
        let output = cmd.args(args).output().unwrap();
        let log = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(!log.contains("Private") && !log.contains("中文 工作目录"));
        assert!(!log.contains(profile.path().to_str().unwrap()));
        assert_eq!(output.status.success(), ok, "{} {log}", args[0]);
        log
    };
    let standard = |args: &[&str]| {
        let mut cmd = profile.run();
        cmd.current_dir(&portable);
        check(cmd, args, true)
    };
    let run = |args: &[&str], ok| {
        let mut cmd = Command::new(portable.join("glosel.exe"));
        cmd.current_dir(&cwd).env("APPDATA", profile.path());
        check(cmd, args, ok)
    };
    fs::copy(env!("CARGO_BIN_EXE_glosel"), portable.join("glosel.exe")).unwrap();
    fs::write(portable.join("glosel.portable"), []).unwrap();
    let log = standard(&["--check-config"]);
    assert!(log.contains("portable=false") && log.contains("GoogleWeb"));
    run(&["--check-config"], false);
    assert!(!data.exists());
    run(&["--init-config"], true);
    let log = run(&["--check-config"], true);
    assert!(log.contains("portable=true") && log.contains("Offline"));
    fs::write(
        cwd.join("sample.csv"),
        "version,kind,original,definition,source,created_at_ms\n1,word,run,跑,user,1\n",
    )
    .unwrap();
    run(&["--import-vocabulary", "sample.csv"], true);
    assert!(run(&["--check-vocabulary"], true).contains("count=1"));
    assert!(!installed.join("vocabulary.sqlite").exists());
    assert!(standard(&["--check-vocabulary"]).contains("count=0"));

    // 即使便携目录名恰好是 target/release，也不能读取旁边的开发词库。
    let dev = target.join("p03");
    fs::create_dir(&dev).unwrap();
    let file = "ecdict-p03.sqlite";
    fs::copy(package.path().join(file), dev.join(file)).unwrap();
    run(&["--check-dictionary"], false);
    fs::copy(package.path().join(file), portable.join(file)).unwrap();
    run(&["--check-dictionary"], true);
    run(
        &["--update-dictionary", package.path().to_str().unwrap()],
        true,
    );
    assert!(data.join("dictionaries/active.json").is_file());
    assert!(!installed.join("dictionaries").exists());
    fs::write(portable.join(file), b"broken").unwrap();
    run(&["--check-dictionary"], true);
    assert_eq!(
        fs::read_to_string(installed.join("config.toml")).unwrap(),
        legacy
    );
    assert!(!cwd.join("GloselData").exists());

    let moved = profile.path().join("已移动 便携版");
    fs::rename(&portable, &moved).unwrap();
    for (flag, expected) in [
        ("--check-config", "portable=true"),
        ("--check-vocabulary", "count=1"),
        ("--check-dictionary", "本地词典检查通过"),
    ] {
        let mut cmd = Command::new(moved.join("glosel.exe"));
        cmd.env_remove("APPDATA").current_dir(&cwd);
        assert!(check(cmd, &[flag], true).contains(expected));
    }
}

#[test]
fn c18_invalid_portable_layout_never_falls_back_to_installed_data() {
    let profile = Profile::new();
    let folder = profile.path().join("便携 目录");
    fs::create_dir(&folder).unwrap();
    let exe = folder.join("glosel.exe");
    fs::copy(env!("CARGO_BIN_EXE_glosel"), &exe).unwrap();
    let marker = folder.join("glosel.portable");
    let root = folder.join("GloselData");
    let reject = |flag, message: &str| {
        let out = Command::new(&exe)
            .env("APPDATA", profile.path())
            .arg(flag)
            .output()
            .unwrap();
        assert!(!out.status.success());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains(message) && !error.contains("Private"));
        assert!(!profile.path().join("Glosel").exists());
    };
    fs::write(&marker, "Private").unwrap();
    reject("--init-config", "glosel.portable");
    fs::write(&marker, []).unwrap();
    fs::write(&root, "Private").unwrap();
    reject("--check-vocabulary", "GloselData");
    fs::remove_file(&root).unwrap();
    fs::create_dir(&root).unwrap();
    let config = root.join("config.toml");
    fs::write(&config, "version=1\napi_key='Private'").unwrap();
    reject("--check-config", r"GloselData\config.toml");
    fs::remove_file(marker).unwrap();
    reject("--init-config", "缺少 glosel.portable");
    assert_eq!(
        fs::read_to_string(config).unwrap(),
        "version=1\napi_key='Private'"
    );
}

#[test]
fn c16_restart_preserves_bad_profiles_and_retries_read_only_manifest() {
    let profile = Profile::new();
    let run = |arg| profile.run().arg(arg).output().unwrap().status.success();
    assert!(run("--init-config"));
    let dir = profile.path().join("Glosel");
    let config = dir.join("config.toml");
    let saved = fs::read(&config).unwrap();
    for invalid in ["version=99", "version=1\n[broken"] {
        fs::write(&config, invalid).unwrap();
        assert!(!run("--check-config"));
        assert!(!run("--init-config"));
        assert_eq!(fs::read_to_string(&config).unwrap(), invalid);
        fs::write(&config, &saved).unwrap();
        assert!(run("--check-config"));
    }

    let install = |source: &Profile| {
        profile
            .run()
            .arg("--update-dictionary")
            .arg(source.path())
            .output()
            .unwrap()
            .status
            .success()
    };
    let first = Profile::new();
    let second = Profile::new();
    dictionary_package(&first, 1);
    dictionary_package(&second, 2);
    assert!(install(&first));
    let active = dir.join("dictionaries/active.json");
    let manifest = fs::read(&active).unwrap();
    let original = fs::metadata(&active).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    fs::set_permissions(&active, locked).unwrap();
    let updated = install(&second);
    fs::set_permissions(&active, original).unwrap();
    assert!(!updated);
    assert_eq!(fs::read(&active).unwrap(), manifest);
    assert!(run("--check-dictionary"));
    assert!(install(&second));
    assert_eq!(
        glosel_engine::package::Release::read(&active)
            .unwrap()
            .version(),
        2
    );
    assert!(run("--check-dictionary"));
    assert_eq!(fs::read(config).unwrap(), saved);
}

#[test]
fn b04_commands_check_install_and_reopen_without_modifying_the_profile() {
    let profile = Profile::new();
    let source = Profile::new();
    dictionary_package(&source, 12);
    let dir = profile.path().join("Glosel");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("config.toml"), "invalid").unwrap();
    fs::write(dir.join("vocabulary.sqlite"), "unchanged").unwrap();
    let run = |flag| profile.run().arg(flag).arg(source.path()).output().unwrap();
    assert!(run("--check-dictionary-update").status.success());
    assert!(!dir.join("dictionaries").exists());
    assert!(run("--update-dictionary").status.success());
    assert!(
        profile
            .run()
            .arg("--check-dictionary")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(
        fs::read_to_string(dir.join("config.toml")).unwrap(),
        "invalid"
    );
    assert_eq!(
        fs::read_to_string(dir.join("vocabulary.sqlite")).unwrap(),
        "unchanged"
    );
}

#[test]
fn upload_check_counts_only_eligible_rules_without_exposing_paths() {
    let profile = Profile::new();
    let dir = profile.path().join("Glosel");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.toml");
    for (provider, expected) in [("offline", 0), ("google-cloud", 1), ("google-web", 1)] {
        fs::write(
            &file,
            format!(
                r#"
version=1
selection.copy_enabled=true
translation.provider='{provider}'
[[apps]]
path='C:/PRIVATE/Sample.exe'
copy='edit'
allow_copy_upload=true
[[apps]]
path='C:/PRIVATE/Code - Insiders.exe'
copy='vscode'
allow_copy_upload=true
"#
            ),
        )
        .unwrap();
        let output = profile.run().arg("--check-config").output().unwrap();
        assert!(output.status.success());
        let logs = [output.stderr, output.stdout].concat();
        let logs = String::from_utf8_lossy(&logs);
        assert!(logs.contains(&format!("copy_upload_rules={expected}")));
        assert!(!logs.contains("PRIVATE"));
    }
}

#[test]
fn b10_target_command_is_read_only_and_rejects_disabled_or_unknown_ids() {
    let profile = Profile::new();
    let dir = profile.path().join("Glosel");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.toml");
    let config = "version=1\ntranslation.order=['local-ai','google-web']\n[[translation.openai]]\nid='local-ai'\nbase_url='http://127.0.0.1:8080/v1'\nmodel='PRIVATE'";
    fs::write(&file, config).unwrap();
    let run = |args: &[&str]| profile.run().args(args).output().unwrap();
    let target = run(&["--credential-target", "local-ai"]);
    assert!(target.status.success());
    assert_eq!(
        String::from_utf8(target.stdout).unwrap().trim(),
        "Glosel/OpenAI/v1/79280e391d9c21999e1ba4e5c5642259656675aa21d41ee774dfcff1b81ad762"
    );
    for args in [
        &["--credential-target"][..],
        &["--credential-target", "google-cloud"],
        &["--credential-target", "PRIVATE"],
        &["--credential-target", "local-ai", "PRIVATE"],
        &["--check-credentials", "PRIVATE"],
        &["--check-service"],
        &["--check-service", "google-cloud"],
        &["--check-service", "PRIVATE"],
        &["--check-service", "local-ai", "PRIVATE"],
    ] {
        let output = run(args);
        assert!(!output.status.success());
        assert!(
            !String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).contains("PRIVATE")
        );
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), config);
    fs::write(&file, "version=1\ntranslation.provider='google-web'").unwrap();
    assert!(run(&["--check-credentials"]).status.success());
    fs::write(&file, "version=1").unwrap();
    assert!(!run(&["--check-credentials"]).status.success());
}

#[test]
fn b10_check_config_reports_counts_without_contacting_or_exposing_services() {
    let profile = Profile::new();
    let dir = profile.path().join("Glosel");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.toml");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for (order, provider, pending) in [
        ("'primary','google-cloud'", "Offline", 2),
        ("'google-web','primary'", "GoogleWeb", 1),
        ("'google-cloud','primary'", "GoogleCloud", 1),
        ("'primary','primary'", "", 0),
    ] {
        let text = format!(
            r#"version=1
translation.order=[{order}]
[[translation.openai]]
id='primary'
base_url='http://{}/PRIVATE-endpoint'
model='PRIVATE-model'
system_prompt='PRIVATE-prompt'
"#,
            listener.local_addr().unwrap()
        );
        fs::write(&file, &text).unwrap();
        let output = profile.run().arg("--check-config").output().unwrap();
        let logs = [output.stderr, output.stdout].concat();
        let logs = String::from_utf8_lossy(&logs);
        assert!(!logs.contains("PRIVATE") && !logs.contains("127.0.0.1"));
        if provider.is_empty() {
            assert!(!output.status.success());
            assert!(logs.contains("translation.order 第 2 项重复"));
        } else {
            assert!(output.status.success());
            assert!(logs.contains(&format!("provider={provider}")));
            assert!(logs.contains("enabled_services=2"));
            assert!(logs.contains(&format!("pending_services={pending}")));
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn config_commands_are_isolated_and_redacted() {
    let profile = Profile::new();
    let path = profile.path().join("Glosel/config.toml");
    let check = || profile.run().arg("--check-config").output().unwrap();
    let init = || profile.run().arg("--init-config").output().unwrap();
    assert!(!check().status.success());
    assert!(!path.exists());
    assert!(init().status.success());
    assert!(check().status.success());
    fs::write(&path, "version=1\ntranslation.provider='google-cloud'").unwrap();
    assert!(check().status.success());
    let invalid = "version=1\ntranslation.api_key='PRIVATE'\n";
    fs::write(&path, invalid).unwrap();
    let result = check();
    assert!(!result.status.success());
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(diagnostic.contains("第 2 行"));
    assert!(diagnostic.contains(r"%APPDATA%\Glosel\config.toml"));
    assert!(diagnostic.contains("glosel --check-config"));
    assert!(!diagnostic.contains("PRIVATE"));
    assert!(!init().status.success());
    assert_eq!(fs::read_to_string(path).unwrap(), invalid);
    assert!(
        !profile
            .run()
            .env_remove("APPDATA")
            .arg("--check-config")
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
#[ignore = "A01 交互验收。临时注册 Alt+Q，需用户在桌面检查托盘并退出两次"]
fn a01_desktop() {
    use glosel_platform::{Instance, Tray};
    let profile = Profile::new();
    let instance = Instance::acquire().unwrap().expect("请先退出已有 Glosel");
    let duplicate = profile.run().output().unwrap();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("已在当前会话运行"));
    drop(instance);
    let (tx, _rx) = async_channel::unbounded();
    let tray = Tray::launch(tx, "临时占用热键").unwrap();
    let conflict = profile.run().arg("--dictionary").output().unwrap();
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("翻译快捷键注册失败"));
    drop(tray);
    assert!(Instance::acquire().unwrap().is_some());
    eprintln!(
        "第一轮请选择仅本地词典、跳过安装、关闭登录启动后保存。按 Alt+Q 测试公开选区，Esc 收起，右击托盘退出。"
    );
    assert!(profile.run().status().unwrap().success());
    let path = profile.path().join("Glosel/config.toml");
    let template = fs::read(&path).unwrap();
    let invalid = "version=1\nunknown='PRIVATE'";
    fs::write(&path, invalid).unwrap();
    let rejected = profile.run().output().unwrap();
    assert!(!rejected.status.success());
    let message = String::from_utf8_lossy(&rejected.stderr);
    assert!(message.contains("第 2 行") && !message.contains("PRIVATE"));
    assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    fs::write(&path, template).unwrap();
    eprintln!("第二轮请核对“本地词典”，中键打开目录确认 config.toml，关闭目录，右击托盘退出。");
    assert!(profile.run().status().unwrap().success());
    assert!(Instance::acquire().unwrap().is_some());
    let (tx, _rx) = async_channel::unbounded();
    drop(Tray::launch(tx, "复核热键释放").unwrap());
}
