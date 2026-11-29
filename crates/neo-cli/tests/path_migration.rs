use serde_json::Value;
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    neo: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let neo = home.join(".neo");
        fs::create_dir_all(&home).unwrap();
        Self {
            _tmp: tmp,
            home,
            neo,
        }
    }
    fn file(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let p = self.home.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        p
    }
    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_neo-rs"))
            .env("HOME", &self.home)
            .env("NEO_HOME", &self.neo)
            .env_remove("NEO_ROOT")
            .env_remove("NEO_WORKSPACE_CONFIG")
            .args(args)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.cmd(args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
}
fn assert_content(path: &Path, expected: &[u8]) {
    assert_eq!(fs::read(path).unwrap(), expected);
}

#[test]
fn migrates_all_owned_roots_and_flattens_logs_without_copying_or_moving_relay() {
    let f = Fixture::new();
    let app = f.file("Library/Application Support/NeoY/core-token", b"private");
    fs::set_permissions(&app, fs::Permissions::from_mode(0o600)).unwrap();
    let inode = fs::metadata(&app).unwrap().ino();
    let relay = f.file(".agents-relay/db.sqlite", b"relay");
    let project = f.file("Workspace/vlog/run", b"project");
    f.file("Library/Logs/NeoY/tool-calls.jsonl", b"audit");
    f.file("Library/Logs/NeoY/audit-rotated/tool-calls-1000-00000000-0000-0000-0000-000000000001.jsonl",b"rotation");
    f.file("Library/Logs/NeoY/archive/trace.log", b"history");
    f.file(
        "Library/Application Support/NeoY/logs/trace.log",
        b"app-trace",
    );
    f.file(".neoy/launchd.out.log", b"launch");
    f.file(".neoy/inbox/a.json", b"handoff");
    f.file(".local/share/neo-rust/versions/one/bin/neo", b"version");
    f.file(".local/share/neo/oauth/one.json", b"oauth");
    f.file(".local/state/neo/compute/job.json", b"state");
    f.file(".config/neo/workspace.json", b"legacy-config");
    f.file(".neo/execution-queue/queue.json", b"queue");
    f.file(".neo/package-service-updater.log", b"updater");
    let gateway = f.file(
        "Library/Logs/Neo/com.neo.models.gateway.stdout.log",
        b"gateway",
    );
    let shortcut = f.file(
        "Library/Application Support/NeoY/monitoring/shortcuts/repair.stderr.log",
        b"shortcut",
    );
    let provider = f.file(
        "Library/Logs/Neo/com.neo.models.provider.stdout.log",
        b"project-provider",
    );
    let before = f.ok(&["config", "paths"]);
    assert_eq!(before["migrated"], false);
    let plan = f.ok(&["package", "_install-layout", "--prepare"]);
    assert!(plan["moves"].as_array().unwrap().len() > 10);
    assert!(!f.neo.join("layout-v1").exists());
    assert!(!f.neo.join("state").exists());
    let out = f.ok(&["package", "_install-layout", "--offline"]);
    assert_eq!(out["migrated"], true);
    assert_content(&f.neo.join("data/app/core-token"), b"private");
    assert_eq!(
        fs::metadata(&f.neo.join("data/app/core-token"))
            .unwrap()
            .ino(),
        inode
    );
    assert_eq!(
        fs::metadata(&f.neo.join("data/app/core-token"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_content(&app, b"private");
    assert_content(&f.neo.join("logs/tool-calls.jsonl"), b"audit");
    assert_content(
        &f.neo
            .join("logs/tool-calls-1000-00000000-0000-0000-0000-000000000001.jsonl"),
        b"rotation",
    );
    assert_content(&f.neo.join("logs/archive--trace.log"), b"history");
    assert_content(&f.neo.join("logs/app--trace.log"), b"app-trace");
    assert_content(&f.neo.join("logs/launchd.out.log"), b"launch");
    assert_content(&f.neo.join("logs/package-service-updater.log"), b"updater");
    assert_content(&f.neo.join("state/app-handoff/inbox/a.json"), b"handoff");
    assert_content(
        &f.neo.join("versions/harness/versions/one/bin/neo"),
        b"version",
    );
    assert_content(
        &f.home.join(".local/share/neo-rust/versions/one/bin/neo"),
        b"version",
    );
    assert_content(&f.neo.join("data/harness/oauth/one.json"), b"oauth");
    assert_content(&f.neo.join("state/harness/compute/job.json"), b"state");
    assert_content(
        &f.neo.join("data/service-config/workspace.json"),
        b"legacy-config",
    );
    assert_content(&f.neo.join("state/execution-queue/queue.json"), b"queue");
    assert_content(&f.neo.join("logs/models-gateway.stdout.log"), b"gateway");
    assert_content(&f.neo.join("logs/shortcuts-repair.stderr.log"), b"shortcut");
    assert_content(&gateway, b"gateway");
    assert_content(&shortcut, b"shortcut");
    assert_content(&provider, b"project-provider");
    assert_content(&relay, b"relay");
    assert_content(&project, b"project");
    assert!(fs::read_dir(f.neo.join("logs")).unwrap().all(|e| e
        .unwrap()
        .file_type()
        .unwrap()
        .is_file()));
    assert_eq!(f.ok(&["package", "_install-layout", "--offline"]), out);
}

#[test]
fn collision_and_unsafe_log_tree_fail_before_any_data_move() {
    let f = Fixture::new();
    let old = f.file("Library/Logs/NeoY/tunnel.log", b"old");
    let new = f.file(".neo/logs/tunnel.log", b"new");
    assert!(!f
        .cmd(&["package", "_install-layout", "--prepare"])
        .status
        .success());
    assert!(!f
        .cmd(&["package", "_install-layout", "--offline"])
        .status
        .success());
    assert_content(&old, b"old");
    assert_content(&new, b"new");
    assert!(!f.neo.join("layout-v1").exists());
    fs::remove_file(new).unwrap();
    fs::create_dir(f.neo.join("logs/nested")).unwrap();
    assert!(!f
        .cmd(&["package", "_install-layout", "--offline"])
        .status
        .success());
    assert_content(&old, b"old");
}

#[test]
fn resume_after_rename_before_cursor_update() {
    let f = Fixture::new();
    let old = f.file("Library/Logs/NeoY/tool-calls.jsonl", b"audit");
    let plan = f.ok(&["package", "_install-layout", "--prepare"]);
    let target = f.neo.join("logs/tool-calls.jsonl");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::rename(&old, &target).unwrap();
    let journal = f.file(
        ".neo/state/layout-migration.json",
        &serde_json::to_vec(&plan).unwrap(),
    );
    assert!(journal.exists());
    assert_eq!(f.ok(&["config", "paths"])["migrationPending"], true);
    assert!(!f.cmd(&["config", "path"]).status.success());
    let out = f.ok(&["package", "_install-layout", "--offline"]);
    assert_eq!(out["migrated"], true);
    assert_content(&target, b"audit");
    assert_content(&old, b"audit");
}

#[test]
fn clean_install_and_invalid_marker() {
    let f = Fixture::new();
    assert!(!f.cmd(&["package", "_install-layout"]).status.success());
    assert!(!f.neo.exists());
    let out = f.ok(&["package", "_install-layout", "--offline"]);
    assert_eq!(out["migrated"], true);
    assert!(f.neo.join("logs").is_dir());
    fs::write(f.neo.join("layout-v1"), "bad").unwrap();
    assert!(!f.cmd(&["config", "paths"]).status.success());
}

#[test]
fn installer_refuses_open_files_before_mutation_and_public_paths_cli_is_gone() {
    let f = Fixture::new();
    let old = f.file("Library/Logs/NeoY/tunnel.log", b"running");
    assert!(!f.cmd(&["paths", "show"]).status.success());
    let holder = fs::File::open(&old).unwrap();
    let prepared = f.cmd(&["package", "_install-layout", "--prepare"]);
    assert!(!prepared.status.success(), "preflight allowed an open log");
    assert!(String::from_utf8_lossy(&prepared.stderr).contains("still in use"));
    let applied = f.cmd(&["package", "_install-layout", "--offline"]);
    assert!(!applied.status.success());
    assert_content(&old, b"running");
    assert!(!f.neo.exists());
    drop(holder);
    assert_eq!(
        f.ok(&["package", "_install-layout", "--offline"])["migrated"],
        true
    );
}
