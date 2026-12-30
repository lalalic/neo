use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture {
    tmp: tempfile::TempDir,
    home: PathBuf,
    neo_home: PathBuf,
    first: PathBuf,
    second: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let neo_home = tmp.path().join("isolated");
        let first = home.join("first");
        let second = home.join("second");
        fs::create_dir_all(home.join(".config/neo")).unwrap();
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let first = first.canonicalize().unwrap();
        let second = second.canonicalize().unwrap();
        fs::write(
            home.join(".config/neo/workspace.json"),
            serde_json::json!({"schemaVersion":1,"neoRoot":first}).to_string(),
        )
        .unwrap();
        Self {
            tmp,
            home,
            neo_home,
            first,
            second,
        }
    }
    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        c.env("HOME", &self.home)
            .env("NEO_HOME", &self.neo_home)
            .env("NEO_HARNESS_ROOT", self.tmp.path())
            .env_remove("NEO_ROOT")
            .env_remove("NEO_WORKSPACE_CONFIG");
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }
    fn config(&self) -> PathBuf {
        self.neo_home.join("config.toml")
    }
}

#[test]
fn migration_is_explicit_atomic_idempotent_and_canonical() {
    let f = Fixture::new();
    let show: Value = serde_json::from_str(&f.ok(&["workspace", "show"])).unwrap();
    assert_eq!(show["neoRoot"], f.first.to_str().unwrap());
    assert!(
        !f.neo_home.exists(),
        "read-only command created configuration"
    );
    f.ok(&["config", "migrate"]);
    assert_eq!(
        fs::metadata(f.config()).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let original = fs::read_to_string(f.config()).unwrap();
    let decorated =
        format!("# owner comment\n{original}\n[deployment]\nmcpPort = 6767 # preserve\n");
    fs::write(f.config(), &decorated).unwrap();
    f.ok(&["config", "migrate"]);
    assert_eq!(fs::read_to_string(f.config()).unwrap(), decorated);
    let saved: Value = serde_json::from_str(&f.ok(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]))
    .unwrap();
    assert_eq!(saved["neoRoot"], f.second.to_str().unwrap());
    let actual = fs::read_to_string(f.config()).unwrap();
    assert!(actual.contains("# owner comment") && actual.contains("mcpPort = 6767 # preserve"));
    let show: Value = serde_json::from_str(&f.ok(&["workspace", "show"])).unwrap();
    assert_eq!(show["neoRoot"], f.second.to_str().unwrap());
    assert!(
        fs::read_to_string(f.home.join(".config/neo/workspace.json"))
            .unwrap()
            .contains(f.first.to_str().unwrap())
    );
    f.ok(&["config", "validate"]);
}

#[test]
fn invalid_canonical_config_fails_closed_without_overwriting() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let malformed = "schemaVersion = 99\n[workspace]\nneoRoot = \"/unknown\"\n";
    fs::write(f.config(), malformed).unwrap();
    for args in [
        &["workspace", "show"][..],
        &["config", "migrate"][..],
        &["config", "validate"][..],
        &[
            "config",
            "set",
            "workspace.neoRoot",
            f.second.to_str().unwrap(),
        ][..],
    ] {
        assert!(!f.run(args).status.success());
        assert_eq!(fs::read_to_string(f.config()).unwrap(), malformed);
    }
}

#[test]
fn simultaneous_processes_cannot_truncate_config_or_other_sections() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let existing = fs::read_to_string(f.config()).unwrap();
    fs::write(
        f.config(),
        format!("{existing}\n[models]\nenabled = true\n"),
    )
    .unwrap();
    let mut children = Vec::new();
    for i in 0..12 {
        let root = if i % 2 == 0 { &f.first } else { &f.second };
        children.push(
            f.cmd()
                .args(["config", "set", "workspace.neoRoot", root.to_str().unwrap()])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    f.ok(&["config", "validate"]);
    assert!(
        fs::read_to_string(f.config())
            .unwrap()
            .contains("enabled = true")
    );
}

#[test]
fn missing_workspace_can_be_repaired_and_effective_override_still_works() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    fs::remove_dir(&f.first).unwrap();
    assert!(!f.run(&["config", "validate"]).status.success());
    assert!(!f.run(&["workspace", "show"]).status.success());
    let output = f
        .cmd()
        .env("NEO_ROOT", &f.second)
        .args(["workspace", "show"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let saved = f.ok(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]);
    assert_eq!(
        serde_json::from_str::<Value>(&saved).unwrap()["neoRoot"],
        f.second.to_str().unwrap()
    );
    f.ok(&["config", "validate"]);
}

#[test]
fn legacy_override_cannot_shadow_canonical_configuration() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    f.ok(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]);
    let o = f
        .cmd()
        .env(
            "NEO_WORKSPACE_CONFIG",
            f.home.join(".config/neo/workspace.json"),
        )
        .args(["workspace", "show"])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["neoRoot"],
        f.second.to_str().unwrap()
    );
}

#[test]
fn unsafe_config_and_lock_paths_never_modify_the_target_or_fall_back() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let saved = fs::read_to_string(f.config()).unwrap();
    let target = f.neo_home.join("target.toml");
    fs::rename(f.config(), &target).unwrap();
    symlink(&target, f.config()).unwrap();
    assert!(!f.run(&["workspace", "show"]).status.success());
    assert!(
        !f.run(&[
            "config",
            "set",
            "workspace.neoRoot",
            f.second.to_str().unwrap()
        ])
        .status
        .success()
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), saved);
    fs::remove_file(f.config()).unwrap();
    symlink(f.neo_home.join("not-present"), f.config()).unwrap();
    assert!(
        !f.run(&["workspace", "show"]).status.success(),
        "dangling link must not select legacy config"
    );
    fs::remove_file(f.config()).unwrap();
    fs::rename(&target, f.config()).unwrap();
    let lock = f.neo_home.join("config.lock");
    fs::remove_file(&lock).unwrap();
    symlink(&f.config(), &lock).unwrap();
    assert!(
        !f.run(&[
            "config",
            "set",
            "workspace.neoRoot",
            f.second.to_str().unwrap()
        ])
        .status
        .success()
    );
    assert_eq!(fs::read_to_string(f.config()).unwrap(), saved);
}

#[test]
fn oversized_and_nonregular_configuration_is_rejected() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    fs::write(f.config(), vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(!f.run(&["config", "validate"]).status.success());
    fs::remove_file(f.config()).unwrap();
    fs::create_dir(f.config()).unwrap();
    assert!(!f.run(&["workspace", "show"]).status.success());
}

#[test]
fn edit_preserves_workspace_value_comment_and_inline_table() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    for original in [
        format!(
            "schemaVersion = 1\n[workspace]\nneoRoot = {:?} # root note\n",
            f.first.to_str().unwrap()
        ),
        format!(
            "schemaVersion = 1\nworkspace = {{ neoRoot = {:?} }} # root note\n",
            f.first.to_str().unwrap()
        ),
    ] {
        fs::write(f.config(), &original).unwrap();
        f.ok(&[
            "config",
            "set",
            "workspace.neoRoot",
            f.second.to_str().unwrap(),
        ]);
        assert_eq!(
            fs::read_to_string(f.config()).unwrap(),
            original.replace(f.first.to_str().unwrap(), f.second.to_str().unwrap())
        );
        f.ok(&["config", "validate"]);
    }
}

#[test]
fn oversized_result_is_rejected_without_replacing_readable_config() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let long = f.home.join("longer-workspace-directory");
    fs::create_dir(&long).unwrap();
    let long = long.canonicalize().unwrap();
    let mut original = format!(
        "schemaVersion = 1\n[workspace]\nneoRoot = {:?}\n#",
        f.first.to_str().unwrap()
    );
    original.push_str(&"x".repeat(1024 * 1024 - original.len()));
    fs::write(f.config(), &original).unwrap();
    f.ok(&["config", "validate"]);
    assert!(
        !f.run(&["config", "set", "workspace.neoRoot", long.to_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(f.config()).unwrap(), original);
    f.ok(&["config", "validate"]);
}

#[test]
fn busy_writer_times_out_without_mutating_configuration() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let original = fs::read_to_string(f.config()).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(f.neo_home.join("config.lock"))
        .unwrap();
    lock.lock().unwrap();
    let start = std::time::Instant::now();
    let output = f.run(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("configuration is busy"));
    assert!(start.elapsed() < std::time::Duration::from_secs(15));
    assert_eq!(fs::read_to_string(f.config()).unwrap(), original);
    drop(lock);
    f.ok(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]);
}

#[test]
fn config_help_is_read_only_and_lists_all_supported_commands() {
    let f = Fixture::new();
    for args in [
        &["config"][..],
        &["config", "--help"][..],
        &["config", "-h"][..],
        &["config", "help"][..],
    ] {
        let help = f.ok(args);
        for command in [
            "neo config path",
            "neo config paths",
            "neo config validate",
            "neo config get workspace.neoRoot",
            "neo config set workspace.neoRoot",
            "neo config workspace",
            "neo config migrate",
            "NEO_HOME",
            "NEO_ROOT",
        ] {
            assert!(help.contains(command), "missing help: {command}");
        }
        assert!(help.contains("oauth-callbacks get"));
    }
    assert!(!f.neo_home.exists());
    assert!(f.ok(&["--help"]).contains("neo config --help"));
    assert!(!f.run(&["config", "unknown"]).status.success());
    assert!(!f.neo_home.exists());
}

#[test]
fn oauth_callbacks_compare_and_set_preserves_workspace_and_unrelated_tables() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let original = fs::read_to_string(f.config()).unwrap();
    fs::write(f.config(), format!("# owner comment\n{original}\n[mcp]\nport = 6767 # keep\n[mcp.oauth]\nother = true # keep\n[models]\nenabled = true\n")).unwrap();
    let get =
        || serde_json::from_str::<Value>(&f.ok(&["config", "oauth-callbacks", "get"])).unwrap();
    assert!(get().is_null());
    let input = f.tmp.path().join("change.json");
    let change = |old: Value, new: Value| {
        fs::write(
            &input,
            serde_json::json!({"expected":old, "replacement":new}).to_string(),
        )
        .unwrap();
        f.run(&[
            "config",
            "oauth-callbacks",
            "replace",
            input.to_str().unwrap(),
        ])
    };
    let rules = serde_json::json!([
        {"id":"chatgpt","url":"https://chatgpt.com/connector_platform_oauth_redirect","setup_provider":"chatgpt"},
        {"id":"loopback","origin":"http://127.0.0.1","path_pattern":"/neo/oauth/callback","port_range":[1024,65535]},
        {"id":"relay","origin":"https://relay.example","path_pattern":"/r/[a-z]{24}","get_navigation":true}
    ]);
    assert!(change(Value::Null, rules.clone()).status.success());
    assert_eq!(get(), rules);
    let written = fs::read_to_string(f.config()).unwrap();
    assert!(written.contains("[[mcp.oauth.callbacks]]") && written.contains("other = true # keep"));
    assert!(written.contains("# owner comment") && written.contains("port = 6767 # keep"));
    assert!(!change(Value::Null, serde_json::json!([])).status.success());
    assert_eq!(fs::read_to_string(f.config()).unwrap(), written);
    f.ok(&[
        "config",
        "set",
        "workspace.neoRoot",
        f.second.to_str().unwrap(),
    ]);
    assert_eq!(get(), rules);
    assert!(change(rules, serde_json::json!([])).status.success());
    assert_eq!(get(), serde_json::json!([]));
    assert_eq!(
        fs::metadata(f.config()).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn layered_callback_policy_migrates_atomically_and_preserves_unrelated_settings() {
    let f = Fixture::new();
    f.ok(&["config", "migrate"]);
    let original = fs::read_to_string(f.config()).unwrap();
    let policy =
        || serde_json::from_str::<Value>(&f.ok(&["config", "oauth-callbacks", "policy"])).unwrap();
    let fresh = policy();
    assert_eq!(fresh["defaults"].as_array().unwrap().len(), 8);
    assert!(
        fresh["legacy"].is_null() && fresh["overrides"].is_null() && fresh["disabled"].is_null()
    );
    assert_eq!(fs::read_to_string(f.config()).unwrap(), original);
    let input = f.tmp.path().join("policy.json");
    let change = |expected: Value, overrides: Value, disabled: Value| {
        fs::write(
            &input,
            serde_json::json!({"expected":expected,"overrides":overrides,"disabled":disabled})
                .to_string(),
        )
        .unwrap();
        f.run(&[
            "config",
            "oauth-callbacks",
            "policy-replace",
            input.to_str().unwrap(),
        ])
    };
    let custom = serde_json::json!([{"id":"custom","url":"https://custom.example/callback"}]);
    fs::write(
        f.config(),
        format!("{original}\n[mcp.oauth]\ncallbacks = []\nother = true # keep\n"),
    )
    .unwrap();
    let legacy = policy();
    assert_eq!(legacy["legacy"], serde_json::json!([]));
    let disabled = serde_json::json!(["chatgpt", "claude"]);
    assert!(
        change(legacy.clone(), custom.clone(), disabled.clone())
            .status
            .success()
    );
    let current = policy();
    assert!(current["legacy"].is_null());
    assert_eq!(current["overrides"], custom);
    assert_eq!(current["disabled"], disabled);
    let text = fs::read_to_string(f.config()).unwrap();
    assert!(
        text.contains("[[mcp.oauth.callback_overrides]]") && text.contains("other = true # keep")
    );
    assert!(!text.contains("chatgpt.com") && !text.contains("callbacks = []"));
    assert!(
        !change(legacy, serde_json::json!([]), serde_json::json!([]))
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(f.config()).unwrap(), text);
    assert!(
        change(current, serde_json::json!([]), serde_json::json!([]))
            .status
            .success()
    );
    assert!(policy()["overrides"].is_null());
    assert!(policy()["disabled"].is_null());
    assert!(
        fs::read_to_string(f.config())
            .unwrap()
            .contains("other = true # keep")
    );
}
