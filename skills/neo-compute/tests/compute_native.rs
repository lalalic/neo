use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Fixture {
    temp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    bin: PathBuf,
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let project = temp.path().join("sample");
        fs::create_dir_all(&project).unwrap();
        let bin = temp.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        Self {
            temp,
            home,
            project,
            bin,
            root,
        }
    }
    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        command
            .args(args)
            .env("HOME", &self.home)
            .env_remove("NEO_HOME")
            .env("NEO_COMPUTE_STATE_DIR", self.temp.path().join("leases"))
            .env(
                "NEO_COMPUTE_REGISTRY_FILE",
                self.temp.path().join("services.json"),
            )
            .env("NEO_HARNESS_ROOT", &self.root)
            .env(
                "PATH",
                format!("{}:/opt/homebrew/bin:/usr/bin:/bin", self.bin.display()),
            )
            .current_dir(&self.project)
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn fake(&self, name: &str, script: &str) {
        let path = self.bin.join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        #[cfg(unix)]
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn repo(&self) {
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .args(args)
                .current_dir(&self.project)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init", "--quiet"]);
        git(&["config", "user.email", "fixture@example.test"]);
        git(&["config", "user.name", "Fixture"]);
        fs::write(
            self.project.join("Dockerfile"),
            "FROM scratch\nCMD [\"/bin/true\"]\n",
        )
        .unwrap();
        git(&["add", "Dockerfile"]);
        git(&["commit", "--quiet", "-m", "fixture"]);
        git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/test-owner/sample.git",
        ]);
    }
}
#[test]
fn native_compute_read_only_services_matches_empty_registry_and_requires_no_node_on_path() {
    let f = Fixture::new();
    let native = f.json(&["compute", "services"]);
    assert_eq!(native, json!({"version":1,"services":{}}));
    let output = Command::new(env!("CARGO_BIN_EXE_neo-rs"))
        .args(["compute", "services"])
        .env("HOME", &f.home)
        .env_remove("NEO_HOME")
        .env("PATH", "/usr/bin:/bin")
        .env(
            "NEO_COMPUTE_REGISTRY_FILE",
            f.temp.path().join("services.json"),
        )
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        native
    );
}
#[test]
fn native_compute_run_dry_run_matches_provider_plan_and_performs_no_rental() {
    let f = Fixture::new();
    let output = f.temp.path().join("result.mp4");
    let output = output.to_str().unwrap();
    let args = [
        "compute",
        "run",
        "--image",
        "ghcr.io/test-owner/service:sha-abcdef012345",
        "--provider",
        "hf",
        "--output",
        output,
        "--dry-run",
    ];
    let a = f.json(&args);
    assert_eq!(a["mode"], "dry_run");
    assert_eq!(a["provider"], "hf");
    assert_eq!(a["allowSpend"], false);
    assert_eq!(a["image"], "ghcr.io/test-owner/service:sha-abcdef012345");
    assert!(!output.to_string().contains("SYNTHETIC_SECRET"));
    assert!(!f.temp.path().join("leases").exists());
}
#[test]
fn native_compute_rejects_removed_colab_provider_without_side_effects() {
    let f = Fixture::new();
    let output = f.temp.path().join("result.mp4");
    let result = f.run(&[
        "compute",
        "run",
        "--image",
        "ghcr.io/test-owner/demo:v1",
        "--provider",
        "colab",
        "--output",
        output.to_str().unwrap(),
        "--dry-run",
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Provider must be hf or vast"));
    assert!(!output.exists());
    assert!(!f.temp.path().join("leases").exists());
}
#[test]
fn native_compute_rejects_invalid_cost_and_remote_job_before_any_provider_action() {
    let f = Fixture::new();
    f.fake("hf", "echo CALLED > \"$HOME/provider-called\"; exit 0");
    let output = f.temp.path().join("result.mp4");
    let output = output.to_str().unwrap();
    for extra in [vec![], vec!["--budget", "99"], vec!["--max-seconds", "60"]] {
        let mut args = vec![
            "compute",
            "run",
            "--image",
            "ghcr.io/test-owner/demo:v1",
            "--output",
            output,
        ];
        args.extend(extra);
        let result = f.run(&args);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
    }
    assert!(!f.home.join("provider-called").exists());
}
#[test]
fn native_compute_build_plan_matches_canonical_image_identity_and_no_docker_invocation() {
    let f = Fixture::new();
    f.repo();
    f.fake(
        "docker",
        "echo DOCKER_CALLED > \"$HOME/docker-called\"; exit 0",
    );
    let args = [
        "compute",
        "build",
        "--project",
        f.project.to_str().unwrap(),
        "--builder",
        "local",
        "--dry-run",
    ];
    let native = f.json(&args);
    let commit = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&f.project)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    assert_eq!(native["name"], "sample");
    assert_eq!(native["commit"], commit);
    assert_eq!(native["dockerfile"], "Dockerfile");
    assert_eq!(native["builder"], "local");
    assert_eq!(native["mode"], "batch");
    assert_eq!(native["push"], true);
    assert!(native["image"]
        .as_str()
        .unwrap()
        .starts_with("ghcr.io/test-owner/sample-gpu:sha-"));
    assert_eq!(native["runtimeHash"].as_str().unwrap().len(), 64);
    assert!(native["buildId"].is_null());
    assert!(!f.home.join("docker-called").exists());
}
#[test]
fn native_compute_cleanup_rejects_untrusted_paths_and_does_not_call_providers() {
    let f = Fixture::new();
    f.fake("hf", "echo CALLED > \"$HOME/provider-called\"");
    for path in [
        "/tmp/not-a-lease.json",
        "relative/lease-0123456789abcdef00.json",
    ] {
        let status = f.run(&["compute", "cleanup", "--lease", path]);
        assert!(!status.status.success());
        assert!(status.stdout.is_empty());
    }
    assert!(!f.home.join("provider-called").exists());
}
#[test]
fn native_compute_cleanup_reconciles_hf_job_and_persists_a_private_destroyed_record() {
    let f = Fixture::new();
    let leases = f.temp.path().join("leases");
    fs::create_dir_all(&leases).unwrap();
    let file = leases.join("lease-0123456789abcdef00.json");
    fs::write(
        &file,
        json!({"provider":"hf","phase":"running","jobId":"abcdef012345abcdef012345"}).to_string(),
    )
    .unwrap();
    f.fake("hf","if [ \"$1\" = jobs ] && [ \"$2\" = inspect ]; then echo '{\"status\":{\"stage\":\"CANCELED\"}}'; fi");
    let result = f.json(&["compute", "cleanup", "--lease", file.to_str().unwrap()]);
    assert_eq!(result["phase"], "destroyed");
    assert_eq!(result["terminalStatus"], "CANCELED");
    let stored: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(stored["phase"], "destroyed");
    assert_eq!(
        f.json(&["compute", "cleanup", "--lease", file.to_str().unwrap()])["already"],
        true
    );
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
#[test]
fn legacy_gpu_cli_is_rejected_and_no_node_subprocess_is_started() {
    let f = Fixture::new();
    f.fake("node", "echo NODE_CALLED > \"$HOME/node-called\"");
    let result = f.run(&["gpu", "services"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("obsolete"));
    assert!(!f.home.join("node-called").exists());
}

#[test]
fn native_hf_rental_cost_gate_blocks_any_provider_create_or_lease() {
    let f = Fixture::new();
    f.fake("hf",r#"
if [ "$1" = jobs ] && [ "$2" = hardware ]; then echo '[{"name":"l4x1","cost/hour":"$30"}]'; exit 0; fi
if [ "$1" = jobs ] && [ "$2" = run ]; then echo 'WRONG_PAID_CREATE' > "$HOME/paid-created"; exit 0; fi
exit 4
"#);
    let output = f.temp.path().join("result.mp4");
    let reply = f.run(&[
        "compute",
        "run",
        "--image",
        "ghcr.io/test/demo:v1",
        "--output",
        output.to_str().unwrap(),
        "--allow-spend",
        "--budget",
        "2",
    ]);
    assert!(!reply.status.success());
    assert!(String::from_utf8_lossy(&reply.stderr).contains("exceeds budget"));
    assert!(!f.home.join("paid-created").exists());
    assert!(!f.temp.path().join("leases").exists());
}
#[test]
fn native_hf_ambiguous_create_preserves_unique_label_and_does_not_retry_or_claim_success() {
    let f = Fixture::new();
    f.fake("hf",r#"
if [ "$1" = jobs ] && [ "$2" = hardware ]; then echo '[{"name":"l4x1","cost/hour":"$0.50"}]'; exit 0; fi
if [ "$1" = jobs ] && [ "$2" = run ]; then
 echo invoked >> "$HOME/creation-attempts"
 exit 72
fi
exit 0
"#);
    let output = f.temp.path().join("result.mp4");
    let reply = f.run(&[
        "compute",
        "run",
        "--image",
        "ghcr.io/test/demo:v1",
        "--output",
        output.to_str().unwrap(),
        "--allow-spend",
        "--budget",
        "2",
    ]);
    assert!(!reply.status.success());
    assert!(reply.stdout.is_empty());
    assert_eq!(
        fs::read_to_string(f.home.join("creation-attempts"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let leases = fs::read_dir(f.temp.path().join("leases"))
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(leases.len(), 1);
    let lease: Value =
        serde_json::from_slice(&fs::read(leases[0].as_ref().unwrap().path()).unwrap()).unwrap();
    assert_eq!(lease["phase"], "unreconciled_create");
    assert!(lease["label"].as_str().unwrap().starts_with("neo-gpu-"));
    assert!(lease["jobId"].is_null());
    assert!(!output.exists());
}

fn web_fixture(f: &Fixture) {
    fs::write(
        f.temp.path().join("services.json"),
        json!({"version":1,"services":{
  "demo":{"image":"ghcr.io/test-owner/demo:sha-abcdef012345","repository":"test-owner/demo",
   "mode":"web","appPort":7860,"published":true}}})
        .to_string(),
    )
    .unwrap();
}
#[test]
fn native_web_compute_register_token_rotate_status_update_remove_lifecycle() {
    let f = Fixture::new();
    web_fixture(&f);
    let registered = f.json(&["compute", "web", "add", "demo"]);
    assert_eq!(registered["service"], "demo");
    assert_eq!(registered["provider"], "hf");
    let original = registered["token"].as_str().unwrap().to_owned();
    assert_eq!(original.len(), 43);
    let read = f.json(&["compute", "web", "token", "demo"]);
    assert_eq!(read["token"], original);
    let status = f.json(&["compute", "web", "status", "demo"]);
    assert_eq!(status["session"]["phase"], "stopped");
    assert_eq!(status["config"]["provider"], "hf");
    let rotated = f.json(&["compute", "web", "rotate", "demo"]);
    assert_eq!(rotated["rotated"], true);
    assert_ne!(rotated["token"], original);
    assert_eq!(
        f.json(&["compute", "web", "token", "demo"])["token"],
        rotated["token"]
    );
    let refresh = f.json(&["compute", "web", "update", "demo"]);
    assert_eq!(refresh["tokenPreserved"], true);
    assert_eq!(refresh["changed"], false);
    let removed = f.json(&["compute", "web", "remove", "demo"]);
    assert_eq!(removed["phase"], "removed");
    assert_eq!(f.json(&["compute", "web", "status"]), json!({}));
    #[cfg(unix)]
    {
        let dir = f.home.join(".config/neo/compute/web/tokens");
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
#[test]
fn native_web_compute_requires_spend_consent_and_blocks_over_budget_rental() {
    let f = Fixture::new();
    web_fixture(&f);
    f.json(&["compute", "web", "add", "demo"]);
    f.fake("hf",r#"
if [ "$1" = jobs ] && [ "$2" = hardware ]; then echo '[{"name":"l4x1","cost/hour":"$99"}]'; exit 0; fi
if [ "$1" = jobs ] && [ "$2" = run ]; then echo BILLABLE_JOB_CALLED > "$HOME/billable"; exit 0; fi
exit 10
"#);
    let denied = f.run(&["compute", "web", "start", "demo"]);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--allow-spend"));
    let expensive = f.run(&["compute", "web", "start", "demo", "--allow-spend"]);
    assert!(!expensive.status.success());
    assert!(String::from_utf8_lossy(&expensive.stderr).contains("exceeds budget"));
    assert!(!f.home.join("billable").exists());
    assert!(!f.temp.path().join("leases").exists());
    assert_eq!(
        f.json(&["compute", "web", "status", "demo"])["session"]["phase"],
        "stopped"
    );
}
#[test]
fn native_web_compute_kernel_lock_remains_usable_after_stale_filename() {
    let f = Fixture::new();
    web_fixture(&f);
    f.json(&["compute", "web", "add", "demo"]);
    let lock = f.home.join(".local/state/neo/compute/web/demo.json.lock");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "obsolete legacy lockfile").unwrap();
    let token = f.json(&["compute", "web", "rotate", "demo"]);
    assert_eq!(token["rotated"], true);
    assert!(
        lock.exists(),
        "flock must not depend on unlinking a filename"
    );
}
#[test]
fn native_web_compute_gateway_rejects_unsafe_public_origin_before_listening() {
    let f = Fixture::new();
    let result = f.run(&[
        "compute",
        "web",
        "serve",
        "--port",
        "8798",
        "--origin",
        "http://external.example.com",
    ]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("origin must use HTTPS"));
}

#[test]
fn native_web_compute_status_and_registered_config_are_deterministic() {
    let rust = Fixture::new();
    let peer = Fixture::new();
    web_fixture(&rust);
    web_fixture(&peer);
    let native = rust.json(&["compute", "web", "add", "demo"]);
    let second = peer.json(&["compute", "web", "add", "demo"]);
    for field in ["service", "url", "provider", "hardShutdownSeconds"] {
        assert_eq!(native[field], second[field], "Web add parity: {field}");
    }
    let ours = rust.json(&["compute", "web", "status", "demo"]);
    let reference = peer.json(&["compute", "web", "status", "demo"]);
    for field in ["service", "config", "session", "url"] {
        assert_eq!(ours[field], reference[field], "Web status parity: {field}");
    }
}

#[test]
fn native_hf_unknown_create_can_cancel_only_job_with_exact_persisted_label() {
    let f = Fixture::new();
    let leases = f.temp.path().join("leases");
    fs::create_dir_all(&leases).unwrap();
    let location = leases.join("lease-0123456789abcdef00.json");
    let label = "neo-gpu-test123456";
    fs::write(
        &location,
        json!({"provider":"hf","phase":"unreconciled_create","label":label}).to_string(),
    )
    .unwrap();
    f.fake("hf",r#"
if [ "$1" = jobs ] && [ "$2" = ls ]; then
 echo '[{"name":"neo-gpu-test123456","id":"abcdef012345abcdef012345","status":{"stage":"RUNNING"}},{"name":"another-tenant-job","id":"111111111111111111111111","status":{"stage":"RUNNING"}}]'
 exit 0
fi
if [ "$1" = jobs ] && [ "$2" = cancel ]; then echo "$3" >> "$HOME/hf-canceled"; exit 0; fi
if [ "$1" = jobs ] && [ "$2" = inspect ]; then echo '{"status":{"stage":"CANCELED"}}'; exit 0; fi
exit 12
"#);
    let response = f.json(&["compute", "cleanup", "--lease", location.to_str().unwrap()]);
    assert_eq!(response["phase"], "destroyed");
    assert_eq!(response["terminalStatus"], "reconciled_canceled");
    assert_eq!(
        fs::read_to_string(f.home.join("hf-canceled"))
            .unwrap()
            .trim(),
        "abcdef012345abcdef012345"
    );
    let state: Value = serde_json::from_slice(&fs::read(location).unwrap()).unwrap();
    assert_eq!(state["phase"], "destroyed");
}
#[test]
fn native_web_starting_session_recovers_to_stopped_after_watchdog_verifies_cleanup() {
    let f = Fixture::new();
    web_fixture(&f);
    f.json(&["compute", "web", "add", "demo"]);
    let leases = f.temp.path().join("leases");
    fs::create_dir_all(&leases).unwrap();
    let lease = leases.join("lease-0123456789abcdef00.json");
    fs::write(
        &lease,
        json!({"provider":"hf","phase":"destroyed","terminalStatus":"reconciled_canceled"})
            .to_string(),
    )
    .unwrap();
    let session = f.home.join(".local/state/neo/compute/web/demo.json");
    fs::create_dir_all(session.parent().unwrap()).unwrap();
    fs::write(
        &session,
        json!({"phase":"starting","provider":"hf","lease":lease}).to_string(),
    )
    .unwrap();
    let recovered = f.json(&["compute", "web", "status", "demo"]);
    assert_eq!(recovered["session"]["phase"], "stopped");
    assert_eq!(
        recovered["session"]["terminalStatus"],
        "reconciled_canceled"
    );
}

#[test]
fn native_local_docker_build_runs_exactly_two_builds_and_no_push_without_permission() {
    let f = Fixture::new();
    f.repo();
    f.fake(
        "docker",
        r#"
echo "$*" >> "$HOME/docker-commands"
if [ "$1" = image ] && [ "$2" = inspect ]; then
  echo '[{"Config":{"Entrypoint":null,"Cmd":["/bin/true"]}}]'
fi
exit 0
"#,
    );
    let project = f.project.to_str().unwrap();
    let request = [
        "compute",
        "build",
        "--project",
        project,
        "--builder",
        "local",
        "--no-push",
    ];
    let result = f.json(&request);
    assert_eq!(result["event"], "neo_gpu_service_built");
    assert_eq!(result["service"], "sample");
    assert_eq!(result["published"], false);
    let calls = fs::read_to_string(f.home.join("docker-commands")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|line| line.starts_with("build "))
            .count(),
        2
    );
    assert_eq!(
        calls
            .lines()
            .filter(|line| line.starts_with("image inspect "))
            .count(),
        1
    );
    assert_eq!(
        calls
            .lines()
            .filter(|line| line.starts_with("push "))
            .count(),
        0
    );
    let services = f.json(&["compute", "services"]);
    assert_eq!(services["services"]["sample"]["published"], false);
}
#[test]
fn native_github_builder_requires_explicit_push_and_uses_authoritative_workflow_status() {
    let f = Fixture::new();
    f.repo();
    let branch = Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(&f.project)
        .output()
        .unwrap();
    let branch = String::from_utf8(branch.stdout).unwrap();
    let branch = branch.trim();
    assert!(!branch.is_empty());
    let refname = format!("refs/remotes/origin/{branch}");
    assert!(Command::new("git")
        .args(["update-ref", &refname, "HEAD"])
        .current_dir(&f.project)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .args(["branch", "--set-upstream-to", &format!("origin/{branch}")])
        .current_dir(&f.project)
        .status()
        .unwrap()
        .success());
    f.fake("gh",r#"
echo "$*" >> "$HOME/gh-commands"
if [ "$1" = repo ] && [ "$2" = view ]; then echo '{"isPrivate":false}'; exit 0; fi
if [ "$1" = workflow ] && [ "$2" = run ]; then
  for arg in "$@"; do case "$arg" in build_id=*) echo "${arg#build_id=}" > "$HOME/gh-build-id" ;; esac; done
  exit 0
fi
if [ "$1" = run ] && [ "$2" = list ]; then
  name=$(cat "$HOME/gh-build-id")
  printf '[{"databaseId":99,"displayTitle":"synthetic %s","status":"completed","conclusion":"success"}]\n' "$name"
  exit 0
fi
exit 23
"#);
    let project = f.project.to_str().unwrap();
    let denied = f.run(&[
        "compute",
        "build",
        "--project",
        project,
        "--builder",
        "github",
    ]);
    assert!(!denied.status.success());
    assert!(
        !f.home.join("gh-commands").exists(),
        "no gh action without explicit --push"
    );
    let output = f.run(&[
        "compute",
        "build",
        "--project",
        project,
        "--builder",
        "github",
        "--push",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        events.len(),
        2,
        "Hosted builder must report dispatch and completion"
    );
    assert_eq!(events[0]["event"], "image_build_dispatched");
    let result = &events[1];
    assert_eq!(result["event"], "neo_gpu_service_built");
    assert_eq!(result["published"], true);
    let commands = fs::read_to_string(f.home.join("gh-commands")).unwrap();
    assert_eq!(
        commands
            .lines()
            .filter(|l| l.starts_with("workflow run "))
            .count(),
        1
    );
    assert_eq!(
        commands
            .lines()
            .filter(|l| l.starts_with("run list "))
            .count(),
        1
    );
    let registry = f.json(&["compute", "services"]);
    assert_eq!(registry["services"]["sample"]["published"], true);
}

#[test]
fn native_web_hf_session_paid_lifecycle_runs_once_and_verifies_cancellation() {
    let f = Fixture::new();
    web_fixture(&f);
    f.json(&["compute", "web", "add", "demo"]);
    f.fake("hf",r#"
if [ "$1" = jobs ] && [ "$2" = hardware ]; then echo '[{"name":"l4x1","cost/hour":"$0.50"}]'; exit 0; fi
if [ "$1" = jobs ] && [ "$2" = run ]; then
  echo "CREATE $*" >> "$HOME/hf-paid-events"
  echo 'abcdef012345abcdef012345'
  exit 0
fi
if [ "$1" = jobs ] && [ "$2" = cancel ]; then
  echo "CANCEL $3" >> "$HOME/hf-paid-events"
  exit 0
fi
if [ "$1" = jobs ] && [ "$2" = inspect ]; then
  echo '{"status":{"stage":"CANCELED"}}'
  exit 0
fi
exit 26
"#);
    let running = f.json(&["compute", "web", "start", "demo", "--allow-spend"]);
    assert_eq!(running["phase"], "running");
    let session = f.json(&["compute", "web", "status", "demo"]);
    assert_eq!(session["session"]["phase"], "running");
    assert_eq!(session["session"]["jobId"], "abcdef012345abcdef012345");
    let lease = Path::new(session["session"]["lease"].as_str().unwrap());
    let initial: Value = serde_json::from_slice(&fs::read(lease).unwrap()).unwrap();
    assert_eq!(initial["phase"], "running");
    assert!(initial["label"]
        .as_str()
        .unwrap()
        .starts_with("neo-gpu-web-"));
    let stopped = f.json(&["compute", "web", "stop", "demo"]);
    assert_eq!(stopped["phase"], "stopped");
    assert_eq!(stopped["terminalStatus"], "CANCELED");
    let final_record: Value = serde_json::from_slice(&fs::read(lease).unwrap()).unwrap();
    assert_eq!(final_record["phase"], "destroyed");
    let events = fs::read_to_string(f.home.join("hf-paid-events")).unwrap();
    assert_eq!(
        events.lines().filter(|s| s.starts_with("CREATE ")).count(),
        1
    );
    assert_eq!(
        events.lines().filter(|s| s.starts_with("CANCEL ")).count(),
        1
    );
    assert!(events.contains("CANCEL abcdef012345abcdef012345"));
}

#[test]
fn native_vast_offer_filter_blocks_unverified_gpu_before_paid_instance_creation() {
    let f = Fixture::new();
    f.fake("vastai",r#"
if [ "$1" = show ] && [ "$2" = instances ]; then echo '[]'; exit 0; fi
if [ "$1" = search ] && [ "$2" = offers ]; then
  echo '[{"id":12,"gpu_name":"RTX 4090","num_gpus":1,"rentable":true,"verification":"unverified","reliability2":0.99,"gpu_ram":24576,"cpu_ram":64000,"disk_space":120,"dph_total":0.5,"driver_version":"580.1","geolocation":"Chicago, US"}]'
  exit 0
fi
if [ "$1" = create ]; then echo 'UNSAFE_PAID_CREATE' > "$HOME/vast-created"; exit 0; fi
exit 25
"#);
    let output = f.temp.path().join("vast-output.mp4");
    let request = f.run(&[
        "compute",
        "run",
        "--image",
        "ghcr.io/test/demo:v1",
        "--provider",
        "vast",
        "--output",
        output.to_str().unwrap(),
        "--allow-spend",
    ]);
    assert!(!request.status.success());
    assert!(String::from_utf8_lossy(&request.stderr).contains("No verified Vast GPU offer"));
    assert!(!f.home.join("vast-created").exists());
    assert!(!f.temp.path().join("leases").exists());
}

#[test]
fn hf_batch_checks_hardware_queue_before_health_and_cleans_terminal_failure() {
    let f = Fixture::new();
    // Every provider command hits this local stub, never the real provider.
    f.fake(
        "hf",
        r#"set -eu
case "$1:$2" in
    jobs:hardware) echo '[{"name":"l4x1","cost/hour":0.8}]';;
    jobs:run)
        printf 'create\n' >> "$HOME/trace"
        echo '123456789012345678901234';;
    jobs:inspect)
        test "$3" = '123456789012345678901234'
        if test -f "$HOME/canceled"; then
            echo '[{"status":{"stage":"CANCELED"}}]'
        elif test -f "$HOME/scheduled"; then
            printf 'failed\n' >> "$HOME/trace"
            echo '[{"status":{"stage":"FAILED"}}]'
        else
            touch "$HOME/scheduled"
            printf 'scheduling\n' >> "$HOME/trace"
            echo '[{"status":{"stage":"SCHEDULING"}}]'
        fi;;
    jobs:cancel)
        test "$3" = '123456789012345678901234'
        touch "$HOME/canceled"
        printf 'cancel\n' >> "$HOME/trace";;
    *) exit 99;;
esac"#,
    );
    let output = f.temp.path().join("result.mp4");
    let result = f.run(&[
        "compute",
        "run",
        "--image",
        "ghcr.io/test-owner/demo:v1",
        "--provider",
        "hf",
        "--flavor",
        "l4x1",
        "--max-seconds",
        "1800",
        "--budget",
        "1",
        "--output",
        output.to_str().unwrap(),
        "--allow-spend",
    ]);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("HF Job became FAILED before service startup"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.home.join("trace")).unwrap(),
        "create\nscheduling\nfailed\ncancel\n"
    );
    assert!(!output.exists());
    let lease = fs::read_dir(f.temp.path().join("leases"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let data: Value = serde_json::from_slice(&fs::read(lease).unwrap()).unwrap();
    assert_eq!(data["phase"], "destroyed");
    assert_eq!(data["terminalStatus"], "CANCELED");
}

#[test]
fn lip_sync_shortcut_prepares_two_inputs_and_local_background_without_provider_calls() {
    let f = Fixture::new();
    fs::write(f.temp.path().join("services.json"), r#"{"version":1,"services":{"lip-sync":{"image":"ghcr.io/test-owner/lip:sha-abcdef012345"}}}"#).unwrap();
    for file in ["portrait.jpg", "voice.mp3", "shot.mp4", "background.png"] {
        fs::write(f.project.join(file), b"fixture").unwrap();
    }
    f.fake("ffprobe", r#"for last in "$@"; do :; done
case "$last" in
    *.jpg|*.png) echo '{"streams":[{"codec_type":"video"}],"format":{}}';;
    *.mp3|*.wav) echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"3.5"}}';;
    *.mp4) echo '{"streams":[{"codec_type":"video"},{"codec_type":"audio"}],"format":{"duration":"5"}}';;
    *) exit 1;;
esac"#);
    f.fake(
        "ffmpeg",
        r#"for last in "$@"; do :; done; printf normalized > "$last""#,
    );
    f.fake("hf", r#"touch "$HOME/provider-called"; exit 99"#);
    for background in [None, Some("background.png"), Some("shot.mp4")] {
        let mut args = vec![
            "compute",
            "lip-sync",
            "portrait.jpg",
            "voice.mp3",
            "talking.mp4",
            "--dry-run",
        ];
        if let Some(bg) = background {
            args.extend(["--background", bg]);
        }
        let j = f.json(&args);
        assert_eq!(j["image"], "ghcr.io/test-owner/lip:sha-abcdef012345");
        assert_eq!(j["maxSeconds"], 1800);
        assert_eq!(j["budget"], 1);
        assert_eq!(j["allowSpend"], false);
        assert_eq!(j["allowUpload"], false);
        assert_eq!(j["inputs"].as_array().unwrap().len(), 2);
        assert_eq!(j["inputs"][0]["name"], "portrait.png");
        assert_eq!(j["inputs"][1]["name"], "speech.wav");
        let scene = j["markcutScene"].as_str().unwrap();
        assert!(scene.contains("## SpeakingPortrait"));
        assert!(scene.contains("talking.mp4"));
        if let Some(bg) = background {
            assert!(scene.contains(bg));
            assert!(scene.contains("isBackground:true"));
            if bg.ends_with(".mp4") {
                assert!(scene.contains("volume:0"));
            }
        }
        assert!(!f.project.join("talking.mp4").exists());
    }
    assert!(!f.home.join("provider-called").exists());
    assert!(!f.temp.path().join("leases").exists());
    let denied = f.run(&[
        "compute",
        "lip-sync",
        "portrait.jpg",
        "voice.mp3",
        "talking.mp4",
        "--allow-spend",
    ]);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr)
        .contains("explicit --allow-spend and --allow-upload"));
    assert!(!f.home.join("provider-called").exists());
    fs::write(f.project.join("talking.mp4"), b"keep").unwrap();
    let denied = f.run(&[
        "compute",
        "lip-sync",
        "portrait.jpg",
        "voice.mp3",
        "talking.mp4",
        "--dry-run",
    ]);
    assert!(!denied.status.success());
    assert_eq!(fs::read(f.project.join("talking.mp4")).unwrap(), b"keep");
    assert!(!f.home.join("provider-called").exists());
}


#[test]
fn lip_sync_video_sources_auto_output_and_background_override_are_dry_by_default() {
    let f = Fixture::new();
    fs::write(f.temp.path().join("services.json"), r#"{"version":1,"services":{"lip-sync":{"image":"ghcr.io/test-owner/lip:sha-abcdef012345"},"lip-sync-video":{"image":"ghcr.io/test-owner/lip:sha-123456abcdef"}}}"#).unwrap();
    fs::create_dir(f.project.join("assets")).unwrap();
    for file in ["visual.mp4", "voice.mp4", "override.png"] {
        fs::write(f.project.join(file), b"fixture").unwrap();
    }
    f.fake("ffprobe", r#"for last in "$@"; do :; done
case "$last" in
  */background.mp4) echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"3.5"}}';;
  *.png) echo '{"streams":[{"codec_type":"video"}],"format":{}}';;
  *.wav) echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"3.5"}}';;
  *.mp4) echo '{"streams":[{"codec_type":"video"},{"codec_type":"audio"}],"format":{"duration":"3.5"}}';;
  *) exit 1;;
esac"#);
    f.fake("ffmpeg", r#"for last in "$@"; do :; done; printf normalized > "$last""#);
    f.fake("python3", "exit 0");
    f.fake("swift", "exit 0");
    f.fake("hf", r#"touch "$HOME/provider-called"; exit 99"#);
    let shot = f.json(&["compute", "lip-sync", "visual.mp4", "voice.mp4"]);
    assert_eq!(shot["mode"], "dry_run");
    assert_eq!(shot["service"], "lip-sync-video");
    assert_eq!(shot["image"], "ghcr.io/test-owner/lip:sha-123456abcdef");
    assert_eq!(shot["preserveShot"], true);
    assert_eq!(shot["backgroundDerived"], false);
    assert_eq!(shot["inputs"][0]["name"], "visual.mp4");
    assert_eq!(shot["inputs"][1]["name"], "speech.wav");
    assert_eq!(shot["inputs"].as_array().unwrap().len(), 2);
    let scene = shot["markcutScene"].as_str().unwrap();
    assert!(scene.contains("assets/talking-"));
    assert!(!scene.contains("background.mp4"));
    assert!(!scene.contains("isBackground"));
    let explicit = f.json(&["compute", "lip-sync", "visual.mp4", "voice.mp4", "talking.mp4", "--background", "override.png"]);
    assert_eq!(explicit["service"], "lip-sync-video");
    assert_eq!(explicit["localPreparation"]["visualVideo"]["backgroundReplacement"], true);
    assert_eq!(explicit["inputs"].as_array().unwrap().len(), 2);
    assert!(!explicit["markcutScene"].as_str().unwrap().contains("override.png"));
    assert!(explicit["backgroundLocalOnly"].as_str().unwrap().ends_with("override.png"));
    assert!(!f.project.join("talking.mp4").exists());
    assert_eq!(fs::read_dir(f.project.join("assets")).unwrap().count(),0);
    assert!(!f.home.join("provider-called").exists());
    // An unavailable video engine must not silently rent the still-portrait service.
    fs::write(f.temp.path().join("services.json"), r#"{"version":1,"services":{"lip-sync":{"image":"ghcr.io/test-owner/lip:sha-abcdef012345"}}}"#).unwrap();
    let missing = f.run(&["compute", "lip-sync", "visual.mp4", "voice.mp4", "--allow-spend", "--allow-upload"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Unknown Compute service lip-sync-video"));
    assert!(!f.home.join("provider-called").exists());
}

#[test]
fn lip_sync_accepts_long_reference_and_prepares_only_narration_frames() {
    let f = Fixture::new();
    fs::write(f.temp.path().join("services.json"), r#"{"version":1,"services":{"lip-sync-video":{"image":"ghcr.io/test-owner/lip:sha-123456abcdef"}}}"#).unwrap();
    for name in ["shot32.mp4", "shot180.mp4", "invalid.mp4", "speech.wav", "long-voice.wav"] {
        fs::write(f.project.join(name), b"fixture").unwrap();
    }
    f.fake("ffprobe", r#"for last in "$@"; do :; done
case "$last" in
  */shot32.mp4) echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"32.8"}}';;
  */shot180.mp4) echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"180"}}';;
  */invalid.mp4) echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"NaN"}}';;
  */long-voice.wav) echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"120.04"}}';;
  *.wav) echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"32.69375"}}';;
  *) exit 1;;
esac"#);
    f.fake("ffmpeg", r#"printf '%s\n' "$*" >> "$HOME/ffmpeg-args"; for last in "$@"; do :; done; printf normalized > "$last""#);
    f.fake("hf", r#"touch "$HOME/provider-called"; exit 99"#);
    for shot in ["shot32.mp4", "shot180.mp4"] {
        let plan = f.json(&["compute", "lip-sync", shot, "speech.wav", "result.mp4", "--dry-run"]);
        assert_eq!(plan["service"], "lip-sync-video");
        assert_eq!(plan["preserveShot"], true);
        assert_eq!(plan["localPreparation"]["durationSeconds"], 32.69375);
        assert_eq!(plan["localPreparation"]["visualVideo"]["maxPreparedSeconds"], 32.72);
        assert_eq!(plan["allowSpend"], false);
        assert_eq!(plan["allowUpload"], false);
    }
    let args = fs::read_to_string(f.home.join("ffmpeg-args")).unwrap();
    for shot in ["shot32.mp4", "shot180.mp4"] {
        assert!(args.lines().any(|line| line.contains(shot) && line.contains("-t 32.72000000")));
    }
    let rejected = f.run(&["compute", "lip-sync", "invalid.mp4", "speech.wav", "result.mp4", "--dry-run"]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("positive finite duration"));
    let too_long = f.run(&["compute", "lip-sync", "shot180.mp4", "long-voice.wav", "result.mp4", "--dry-run"]);
    assert!(!too_long.status.success());
    assert!(String::from_utf8_lossy(&too_long.stderr).contains("Voice must be 0–120 seconds"));
    assert!(!f.project.join("result.mp4").exists());
    assert!(!f.home.join("provider-called").exists());
}

#[test]
fn lip_sync_fits_default_hf_timeout_to_same_approved_budget_only() {
    let f = Fixture::new();
    fs::write(f.temp.path().join("services.json"), r#"{"version":1,"services":{"lip-sync-video":{"image":"ghcr.io/test-owner/lip:sha-123456abcdef"}}}"#).unwrap();
    fs::write(f.project.join("visual.mp4"), b"fixture").unwrap();
    fs::write(f.project.join("speech.wav"), b"fixture").unwrap();
    f.fake("ffprobe", r#"for last in "$@"; do :; done
case "$last" in
  *.mp4) echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"32.8"}}';;
  *.wav) echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"32.69375"}}';;
  *) exit 1;;
esac"#);
    f.fake("ffmpeg", r#"for last in "$@"; do :; done; printf normalized > "$last""#);
    f.fake("hf", r#"
if [ "$1" = jobs ] && [ "$2" = hardware ]; then
 echo '[{"name":"l4x1","cost/hour":"$0.80"}]'; exit 0
fi
if [ "$1" = jobs ] && [ "$2" = run ]; then
 printf '%s\n' "$*" >> "$HOME/create-args"; exit 72
fi
exit 0
"#);
    let dry = f.json(&["compute","lip-sync","visual.mp4","speech.wav","result.mp4","--budget","0.5","--dry-run"]);
    assert_eq!(dry["fitDeadlineToBudget"],true);
    assert_eq!(dry["maxSeconds"],1800);
    assert_eq!(dry["budget"],0.5);
    assert!(!f.home.join("create-args").exists());
    let explicit=f.run(&["compute","lip-sync","visual.mp4","speech.wav","result.mp4","--budget","0.5","--max-seconds","1800","--allow-spend","--allow-upload"]);
    assert!(!explicit.status.success());
    assert!(String::from_utf8_lossy(&explicit.stderr).contains("exceeds budget"));
    assert!(!f.home.join("create-args").exists());
    let too_small=f.run(&["compute","lip-sync","visual.mp4","speech.wav","result.mp4","--budget","0.26","--allow-spend","--allow-upload"]);
    assert!(!too_small.status.success());
    assert!(String::from_utf8_lossy(&too_small.stderr).contains("minimum 180-second"));
    assert!(!f.home.join("create-args").exists());
    // Only the fake provider is reached here. No real Job is allocated.
    let run=f.run(&["compute","lip-sync","visual.mp4","speech.wav","result.mp4","--budget","0.5","--allow-spend","--allow-upload"]);
    assert!(!run.status.success());
    let calls=fs::read_to_string(f.home.join("create-args")).unwrap();
    assert_eq!(calls.lines().count(),1);
    assert!(calls.contains("--timeout 1125s"));
    assert!(!f.project.join("result.mp4").exists());
}


fn kaggle_args<'a>(source: &'a str, output: &'a str) -> Vec<&'a str> {
    vec!["compute", "run", "--provider", "kaggle", "--notebook", source, "--owner", "fixture-user", "--accelerator", "t4", "--output", output, "--max-seconds", "180"]
}
#[test]
fn kaggle_dry_run_and_authorization_never_call_provider() {
    let f = Fixture::new();
    let source = f.project.join("experiment.py");
    fs::write(&source, "print('test')\n").unwrap();
    let output = f.project.join("result.json");
    let binding = format!("result.json={}", output.display());
    f.fake("kaggle", "touch \"$HOME/called\"; exit 3");
    let mut args = kaggle_args(source.to_str().unwrap(), &binding);
    args.push("--dry-run");
    let plan = f.json(&args);
    assert_eq!(plan["mode"], "dry_run");
    assert_eq!(plan["machineShape"], "NvidiaTeslaT4");
    assert_eq!(plan["private"], true);
    assert_eq!(plan["internet"], false);
    args.pop();
    assert!(!f.run(&args).status.success());
    args.extend(["--allow-run"]);
    assert!(!f.run(&args).status.success());
    assert!(!f.home.join("called").exists());
    assert!(!output.exists());
    assert!(!f.temp.path().join("leases").exists());
    // Container image and paid flags fail before any remote operation.
    assert!(!f.run(&["compute","run","--provider","kaggle","--image","ghcr.io/a/b:v1","--dry-run"]).status.success());
    assert!(!f.home.join("called").exists());
}

// This provider fixture validates the real Neo CLI transport lifecycle;
// it does not pretend to be an authenticated Kaggle GPU execution.
fn kaggle_fixture(f: &Fixture, variant: &str) {
    let script = r#"
set -eu
case "$1" in
  --version) echo 'Kaggle CLI 2.2.6'; exit 0 ;;
  quota) echo '[{"resource":"GPU","remaining":"5.00h"}]'; exit 0 ;;
esac
[ "$1" = kernels ]
case "$2" in
 init)
   [ "$3" = --path ]
   if [ '__VARIANT__' = wrong-owner ]; then echo '{"id":"wrong-user/INSERT_KERNEL_SLUG_HERE"}' > "$4/kernel-metadata.json"; else echo '{"id":"fixture-user/INSERT_KERNEL_SLUG_HERE"}' > "$4/kernel-metadata.json"; fi
   ;;
 push)
   [ "$3" = --path ]; [ "$5" = --timeout ]; [ "$6" = 180 ]; [ "$7" = --accelerator ]; [ "$8" = NvidiaTeslaT4 ]
   /usr/bin/python3 - "$4" "$HOME" <<'PYTHON'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); h=pathlib.Path(sys.argv[2]); m=json.loads((p/'kernel-metadata.json').read_text())
assert m['is_private'] is True and m['enable_gpu'] is True and m['enable_internet'] is False
assert m['dataset_sources']==[] and m['competition_sources']==[] and m['model_sources']==[]
assert m['kernel_type']=='script' and (p/m['code_file']).exists()
(h/'kernel').write_text(m['id']); (h/'push-count').write_text('1')
PYTHON
   kernel=$(cat "$HOME/kernel")
   if [ '__VARIANT__' = ambiguous ]; then echo 'unexpected response'; exit 0; fi
   echo "Kernel version 1 successfully pushed. Please check progress at https://www.kaggle.com/code/$kernel"
   ;;
 status)
   kernel=$(cat "$HOME/kernel"); [ "$3" = "$kernel/1" ]
   if [ '__VARIANT__' = failed ]; then echo "$3 has status \"KernelWorkerStatus.ERROR\""; elif [ '__VARIANT__' = canceled ]; then echo "$3 has status \"KernelWorkerStatus.CANCEL_ACKNOWLEDGED\""; else echo "$3 has status \"KernelWorkerStatus.COMPLETE\""; fi
   ;;
 files)
   kernel=$(cat "$HOME/kernel"); [ "$3" = "$kernel/1" ]; [ "$4" = --page-size ]; [ "$5" = 200 ]; [ "$6" = --format ]; [ "$7" = json ]
   if [ '__VARIANT__' = oversized ]; then echo '[{"name":"result.json","size":300000000}]'; else echo '[{"name":"result.json","size":14}]'; fi
   ;;
 output)
   kernel=$(cat "$HOME/kernel"); [ "$3" = "$kernel/1" ]; [ "$4" = --path ]; [ "$6" = --file-pattern ]
   touch "$HOME/downloaded"
   if [ '__VARIANT__' != missing ]; then echo '{"result":42}' > "$5/result.json"; fi
   ;;
 delete)
   kernel=$(cat "$HOME/kernel"); [ "$3" = "$kernel" ]; [ "$4" = --yes ]
   touch "$HOME/deleted"; echo "Kernel $kernel deleted successfully"
   ;;
 *) exit 3 ;;
esac
"#;
    f.fake("kaggle", &script.replace("__VARIANT__", variant));
}
#[test]
fn kaggle_fixture_executes_pinned_output_and_terminal_cleanup() {
    let f = Fixture::new();
    kaggle_fixture(&f, "pass");
    let source = f.project.join("experiment.py");
    fs::write(&source, "print('fixture')").unwrap();
    let output = f.project.join("result.json");
    let binding = format!("result.json={}",output.display());
    let mut args = kaggle_args(source.to_str().unwrap(), &binding);
    args.extend(["--allow-run", "--allow-upload"]);
    let result = f.json(&args);
    assert_eq!(result["event"], "NEO_COMPUTE_KAGGLE_PASS");
    assert_eq!(result["requestedAccelerator"], "t4");
    assert_eq!(result["version"], 1);
    assert_eq!(result["cleanup"], "released");
    assert_eq!(result["notebookRetained"], true);
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(output).unwrap()).unwrap(),json!({"result":42}));
    assert!(!f.home.join("deleted").exists());
    let lease = result["lease"].as_str().unwrap();
    assert_eq!(f.json(&["compute","kaggle-status","--lease",lease])["phase"], "released");
    assert_eq!(f.json(&["compute","cleanup","--lease",lease])["already"], true);
}
#[test]
fn kaggle_uncertain_or_failed_response_preserves_lease_and_never_deletes() {
    for variant in ["ambiguous", "failed", "missing", "canceled", "oversized"] {
        let f = Fixture::new();
        kaggle_fixture(&f, variant);
        let source = f.project.join("experiment.py");
        fs::write(&source,"print('fixture')").unwrap();
        let output = f.project.join("result.json");
        let binding = format!("result.json={}",output.display());
        let mut args = kaggle_args(source.to_str().unwrap(), &binding);
        args.extend(["--allow-run", "--allow-upload"]);
        let result = f.run(&args);
        assert!(!result.status.success(), "{variant}: {:?}",result);
        assert!(String::from_utf8_lossy(&result.stderr).contains("lease"));
        assert!(!f.home.join("deleted").exists());
        assert!(!output.exists());
        if variant == "oversized" { assert!(!f.home.join("downloaded").exists()); }
        assert_eq!(fs::read_dir(f.temp.path().join("leases")).unwrap().count(),1);
        assert_eq!(fs::read_to_string(f.home.join("push-count")).unwrap(),"1");
    }
}
#[test]
fn kaggle_insufficient_quota_never_submits() {
    let f=Fixture::new();
    f.fake("kaggle", "case \"$1\" in --version) echo 'Kaggle CLI 2.2.6';; quota) echo '[{\"resource\":\"GPU\",\"remaining\":\"0.00h\"}]';; *) touch \"$HOME/submitted\"; exit 4;; esac");
    let source=f.project.join("experiment.py"); fs::write(&source,"print('test')").unwrap();
    let output=f.project.join("result.json"); let binding=format!("result.json={}",output.display());
    let mut args=kaggle_args(source.to_str().unwrap(),&binding); args.extend(["--allow-run","--allow-upload"]);
    let r=f.run(&args); assert!(!r.status.success()); assert!(String::from_utf8_lossy(&r.stderr).contains("quota"));
    assert!(!f.home.join("submitted").exists()); assert!(!f.temp.path().join("leases").exists());
}

#[test]
fn kaggle_wrong_authenticated_owner_never_submits() {
    let f=Fixture::new(); kaggle_fixture(&f,"wrong-owner");
    let source=f.project.join("experiment.py"); fs::write(&source,"print('test')").unwrap();
    let output=f.project.join("result.json"); let binding=format!("result.json={}",output.display());
    let mut args=kaggle_args(source.to_str().unwrap(),&binding); args.extend(["--allow-run","--allow-upload"]);
    let r=f.run(&args); assert!(!r.status.success()); assert!(String::from_utf8_lossy(&r.stderr).contains("--owner"));
    assert!(!f.home.join("push-count").exists()); assert!(!f.temp.path().join("leases").exists());
}

#[test]
fn vast_batch_waits_for_actual_allocation_and_reuses_live_ssh_until_http_ready() {
    let f = Fixture::new();
    // The provider, SSH and remote HTTP service are all isolated stubs.
    // A real local TCP listener stands in for the SSH loopback forward.
    f.fake("vastai", r#"set -eu
case "$1:$2" in
show:instances)
  if ! test -f "$HOME/instance"; then echo '[]'; exit 0; fi
  if test -f "$HOME/reported-running"; then
    printf 'provider-running
' >> "$HOME/trace"
    echo '[{"id":19,"label":"neo-gpu-fixture","actual_status":"running","dph_total":0.41}]'
  elif test -f "$HOME/loading-once"; then
    touch "$HOME/reported-running"
    printf 'provider-loading
' >> "$HOME/trace"
    echo '[{"id":19,"label":"neo-gpu-fixture","actual_status":"loading","dph_total":0.41}]'
  else
    touch "$HOME/loading-once"
    printf 'provider-loading
' >> "$HOME/trace"
    echo '[{"id":19,"label":"neo-gpu-fixture","actual_status":"loading","dph_total":0.41}]'
  fi;;
search:offers)
  case "$*" in *'--storage 80 '*) ;; *) exit 91;; esac
  echo '[{"id":12,"gpu_name":"RTX 4090","num_gpus":1,"rentable":true,"verification":"verified","reliability2":0.99,"gpu_ram":24576,"cpu_ram":64000,"disk_space":120,"dph_total":0.40,"driver_version":"580.1","geolocation":"Chicago, US"}]';;
create:instance)
  test ! -f "$HOME/instance"
  touch "$HOME/instance"
  printf 'create
' >> "$HOME/trace"
  echo '{"new_contract":19}';;
ssh-url:19)
  test -f "$HOME/reported-running"
  printf 'ssh-url
' >> "$HOME/trace"
  echo 'ssh://root@127.0.0.1:2222';;
destroy:instance)
  test "$3" = '19'
  rm -f "$HOME/instance"
  printf 'destroy
' >> "$HOME/trace";;
*) exit 99;;
esac"#);
    f.fake("ssh", r#"set -eu
test -f "$HOME/reported-running"
printf 'ssh-start
' >> "$HOME/trace"
case "$*" in *ExitOnForwardFailure=yes*) ;; *) exit 92;; esac
port=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = -L ]; then
    shift
    port=$(printf '%s' "$1" | cut -d: -f2)
  fi
  shift
done
test -n "$port"
exec python3 - "$port" <<'PY'
from http.server import BaseHTTPRequestHandler, HTTPServer
import os,sys,json
trace=os.path.join(os.environ["HOME"],"trace")
checks=0
class H(BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def record(self,text):
        with open(trace,"a") as f: f.write(text+"\n")
    def send(self,code,obj,raw=False):
        b=obj if raw else json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Length",str(len(b)))
        self.send_header("Content-Type","application/octet-stream" if raw else "application/json")
        self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        global checks
        if self.path=="/health":
            checks+=1; self.record("health "+str(checks))
            # More than the old 3-check tunnel limit: only a retained SSH
            # child will reach successful health. Restarting resets checks.
            if checks < 5: self.send(503,{"loading":True})
            else: self.send(200,{"ok":True,"service":"neo-gpu-v1"})
        elif self.path=="/status": self.send(200,{"phase":"completed"})
        elif self.path=="/outputs/result.bin":
            self.record("download"); self.send(200,b"synthetic-result",True)
        else: self.send(404,{})
    def do_POST(self):
        data=self.rfile.read(int(self.headers.get("content-length","0")))
        if self.path=="/inputs/input.bin":
            assert data==b"authorized synthetic input"
            self.record("upload"); self.send(200,{"bytes":len(data)})
        elif self.path=="/start":
            self.record("workload-start"); self.send(200,{"ok":True})
        else: self.send(404,{})
HTTPServer(("127.0.0.1",int(sys.argv[1])),H).serve_forever()
PY"#);
    let key=f.home.join("fake-key");
    fs::write(&key,b"not-a-real-key").unwrap();
    let input=f.project.join("input.bin");
    fs::write(&input,b"authorized synthetic input").unwrap();
    let output=f.temp.path().join("result.bin");
    let input_binding=format!("input.bin={}",input.display());
    let output_binding=format!("result.bin={}",output.display());
    let result=f.run(&["compute","run","--image","ghcr.io/test/demo:v1","--provider","vast",
        "--disk","80","--max-hourly",".45","--max-seconds","180","--budget","1.25",
        "--ssh-key",key.to_str().unwrap(),"--input",&input_binding,"--output",&output_binding,
        "--allow-spend","--allow-upload"]);
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let receipt:Value=serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(receipt["event"],"NEO_GPU_RUN_PASS");
    assert_eq!(receipt["instanceId"],19);
    assert_eq!(fs::read(&output).unwrap(),b"synthetic-result");
    let trace=fs::read_to_string(f.home.join("trace")).unwrap();
    assert_eq!(trace.lines().filter(|line|*line=="create").count(),1);
    assert_eq!(trace.lines().filter(|line|*line=="ssh-start").count(),1);
    assert_eq!(trace.lines().filter(|line|*line=="workload-start").count(),1);
    assert_eq!(trace.lines().filter(|line|*line=="destroy").count(),1);
    assert!(trace.find("provider-loading").unwrap()<trace.find("provider-running").unwrap());
    assert!(trace.find("provider-running").unwrap()<trace.find("ssh-start").unwrap());
    assert!(trace.find("health 5").unwrap()<trace.find("upload").unwrap());
    let durable:Value=serde_json::from_slice(&fs::read(receipt["lease"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(durable["phase"],"destroyed");
    assert_eq!(durable["quotedRate"],0.40);
    assert_eq!(durable["rate"],0.41);
}

#[test]
fn vast_actual_quote_above_hourly_or_total_ceiling_destroys_before_ssh() {
    for (hourly,budget,quote,expected) in [
        (".45","1.25","0.488889","hourly limit"),
        (".85","1.20","0.488889","total budget"),
    ] {
        let f=Fixture::new();
        fs::write(f.home.join("rate"),quote).unwrap();
        f.fake("vastai",r#"set -eu
case "$1:$2" in
show:instances)
 if test -f "$HOME/instance"; then
   printf '[{"id":73,"actual_status":"loading","dph_total":%s}]\n' "$(cat "$HOME/rate")"
 else echo '[]'; fi;;
search:offers)
 case "$*" in *'--storage 80 '*) ;; *) exit 91;; esac
 echo '[{"id":12,"gpu_name":"RTX 4090","num_gpus":1,"rentable":true,"verification":"verified","reliability2":0.99,"gpu_ram":24576,"cpu_ram":64000,"disk_space":120,"dph_total":0.30,"driver_version":"580.1","geolocation":"Chicago, US"}]';;
create:instance)
 touch "$HOME/instance"; printf 'create\n' >> "$HOME/trace"; echo '{"new_contract":73}';;
destroy:instance)
 test "$3" = 73; rm "$HOME/instance"; printf 'destroy\n' >> "$HOME/trace";;
ssh-url:*) touch "$HOME/ssh-url"; exit 97;;
*) exit 99;;
esac"#);
        f.fake("ssh",r#"touch "$HOME/ssh"; exit 98"#);
        let key=f.home.join("fake-key");
        fs::write(&key,b"fake-only").unwrap();
        let output=f.temp.path().join("result.bin");
        let binding=format!("result.bin={}",output.display());
        let result=f.run(&["compute","run","--image","ghcr.io/test/demo:v1","--provider","vast",
            "--disk","80","--max-hourly",hourly,"--max-seconds","1800","--budget",budget,
            "--ssh-key",key.to_str().unwrap(),"--output",&binding,"--allow-spend"]);
        assert!(!result.status.success());
        let err=String::from_utf8_lossy(&result.stderr);
        assert!(err.contains(expected) && err.contains("0.4889"),"{err}");
        assert!(!f.home.join("ssh-url").exists());
        assert!(!f.home.join("ssh").exists());
        assert!(!output.exists());
        assert_eq!(fs::read_to_string(f.home.join("trace")).unwrap(),"create
destroy
");
        let lease=fs::read_dir(f.temp.path().join("leases")).unwrap().next().unwrap().unwrap().path();
        let data:Value=serde_json::from_slice(&fs::read(lease).unwrap()).unwrap();
        assert_eq!(data["phase"],"destroyed");
    }
}

#[test]
fn vast_ssh_auth_failure_is_classified_and_sanitized_before_upload() {
    let f=Fixture::new();
    f.fake("vastai",r#"set -eu
case "$1:$2" in
show:instances)
 if test -f "$HOME/instance"; then
   echo '[{"id":51,"actual_status":"running","dph_total":0.4}]'
 else echo '[]'; fi;;
search:offers)
 echo '[{"id":12,"gpu_name":"RTX 4090","num_gpus":1,"rentable":true,"verification":"verified","reliability2":0.99,"gpu_ram":24576,"cpu_ram":64000,"disk_space":120,"dph_total":0.4,"driver_version":"580.1","geolocation":"Chicago, US"}]';;
create:instance)
 touch "$HOME/instance"; printf 'create\n' >> "$HOME/trace"; echo '{"new_contract":51}';;
destroy:instance)
 test "$3" = 51; rm "$HOME/instance"; printf 'destroy\n' >> "$HOME/trace";;
ssh-url:51) echo 'ssh://root@127.0.0.1:2222';;
*) exit 99;;
esac"#);
    f.fake("ssh",r#"printf 'ssh\n' >> "$HOME/trace"
echo 'root@private-auth-host.test: Permission denied (publickey). SECRET /private/key' >&2
exit 255"#);
    let key=f.home.join("fake-key");
    fs::write(&key,b"fake-only").unwrap();
    let output=f.temp.path().join("result.bin");
    let binding=format!("result.bin={}",output.display());
    let result=f.run(&["compute","run","--image","ghcr.io/test/demo:v1","--provider","vast",
        "--max-seconds","180","--budget","1.25","--ssh-key",key.to_str().unwrap(),
        "--output",&binding,"--allow-spend"]);
    assert!(!result.status.success());
    let err=String::from_utf8_lossy(&result.stderr);
    assert!(err.contains("SSH authentication/key rejected"),"{err}");
    assert!(!err.contains("SECRET") && !err.contains("private-auth-host") && !err.contains("/private/key"));
    assert_eq!(fs::read_to_string(f.home.join("trace")).unwrap(),"create\nssh\ndestroy\n");
    assert!(!output.exists());
}

#[test]
fn vast_web_quote_mismatch_cleans_exact_contract_without_linking_browser() {
    let f=Fixture::new();
    web_fixture(&f);
    f.json(&["compute","web","add","demo","--provider","vast","--disk","80","--max-hourly",".45"]);
    f.fake("vastai",r#"set -eu
case "$1:$2" in
show:instances)
 if test -f "$HOME/instance"; then
   echo '[{"id":58,"actual_status":"loading","dph_total":0.48888889}]'
 else echo '[]'; fi;;
search:offers)
 case "$*" in *'--storage 80 '*) ;; *) exit 91;; esac
 echo '[{"id":12,"gpu_name":"RTX 4090","num_gpus":1,"rentable":true,"verification":"verified","reliability2":0.99,"gpu_ram":24576,"cpu_ram":64000,"disk_space":120,"dph_total":0.4,"driver_version":"580.1","geolocation":"Chicago, US"}]';;
create:instance)
 touch "$HOME/instance"; printf 'create\n' >> "$HOME/trace"; echo '{"new_contract":58}';;
destroy:instance)
 test "$3" = 58; rm "$HOME/instance"; printf 'destroy\n' >> "$HOME/trace";;
ssh-url:*) touch "$HOME/ssh-url"; exit 97;;
*) exit 99;;
esac"#);
    let result=f.run(&["compute","web","start","demo","--allow-spend"]);
    assert!(!result.status.success());
    let err=String::from_utf8_lossy(&result.stderr);
    assert!(err.contains("0.4889") && err.contains("hourly limit"),"{err}");
    assert_eq!(fs::read_to_string(f.home.join("trace")).unwrap(),"create\ndestroy\n");
    assert!(!f.home.join("ssh-url").exists());
    let session=f.json(&["compute","web","status","demo"]);
    assert_eq!(session["session"]["phase"],"failed");
    let lease:Value=serde_json::from_slice(&fs::read(session["session"]["lease"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(lease["phase"],"destroyed");
    assert_eq!(lease["instanceId"],58);
}
