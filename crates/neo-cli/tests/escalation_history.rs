mod contracts;
use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Fixture {
    _tmp: tempfile::TempDir,
    cases: PathBuf,
    challenges: PathBuf,
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let cases = tmp.path().join("private/cases");
        let challenges = tmp.path().join("private/challenges");
        for dir in [&cases, &challenges] {
            fs::create_dir_all(dir).unwrap();
            #[cfg(unix)]
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        Self {
            _tmp: tmp,
            cases,
            challenges,
            root,
        }
    }
    fn invoke(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        cmd.args(["escalation"])
            .args(args)
            .env("NEO_ESCALATION_CASES_DIR", &self.cases)
            .env("NEO_ESCALATION_CHALLENGES_DIR", &self.challenges)
            .env("NEO_HARNESS_ROOT", &self.root)
            .output()
            .unwrap()
    }
    fn write(path: &Path, doc: &Value) {
        fs::write(path, serde_json::to_string_pretty(doc).unwrap() + "\n").unwrap();
    }
    fn seed(&self) {
        let id1 = "a".repeat(64);
        let id2 = "b".repeat(64);
        Self::write(
            &self.cases.join(format!("{id1}.json")),
            &json!({"version":1,"id":id1,
    "captured_at":"2026-11-23T12:00:00.000Z","outcome":"resolved",
    "scenario":{"key":"printer_no_network","category":"network","symptom":"printer offline"},
    "strategy":{"key":"wireless_setup","steps":["configure SSID"],"lesson":"Print when online"},
    "observation":{"tools":["computer-use"],"calls":1,"failures":0}}),
        );
        Self::write(
            &self.cases.join(format!("{id2}.json")),
            &json!({"version":1,"id":id2,
    "captured_at":"2026-11-23T13:00:00.000Z","outcome":"taught",
    "scenario":{"key":"local_voice","category":"tooling","symptom":"offline sound"},
    "strategy":{"key":"voice_setup","steps":["set default"],"lesson":"Check codec"},
    "observation":{"tools":[],"calls":0,"failures":0}}),
        );
        fs::write(self.cases.join("ignored.json"), "{}").unwrap();
        let cid = "c".repeat(64);
        let folder = self.challenges.join(&cid);
        fs::create_dir(&folder).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        Self::write(
            &folder.join("challenge.json"),
            &json!({"version":1,"id":cid,"created_at":"2026-11-23T13:00:00.000Z",
    "goal":"Check test-only work","blocker":"missing local configuration", "handoff":"Goal: Check test-only work"}),
        );
        let aid = "11111111-1111-1111-1111-111111111111";
        Self::write(
            &folder.join(format!("{aid}.started.json")),
            &json!({"version":1,"challenge_id":cid,"attempt_id":aid,"event":"started","at":"2026-11-23T13:01:00.000Z"}),
        );
        Self::write(
            &folder.join(format!("{aid}.checkpoint.json")),
            &json!({"challenge_id":cid,"attempt_id":aid,"event":"checkpoint","at":"2026-11-23T13:02:00.000Z","stage":"resource_lock"}),
        );
        Self::write(
            &folder.join(format!("{aid}.finished.json")),
            &json!({"version":1,"challenge_id":cid,"attempt_id":aid,"event":"finished","at":"2026-11-23T13:03:00.000Z","outcome":"resolved","summary":"test fixture verified"}),
        );
    }
}
#[test]
fn native_history_lists_and_filters_private_cases_exactly_like_reference() {
    let f = Fixture::new();
    f.seed();
    for args in [
        vec!["cases"],
        vec!["cases", "--limit", "1"],
        vec!["cases", "--search", "WIRELESS"],
        vec!["cases", "--search", "not-found"],
    ] {
        let rust = f.invoke(&args);
        contracts::assert_output("history", &args, &rust, &[]);
    }
}
#[test]
fn native_history_preserves_challenge_attempt_order_and_omits_stale_checkpoints() {
    let f = Fixture::new();
    f.seed();
    for args in [
        vec!["challenges"],
        vec!["challenges", "--search", "CONFIGURATION"],
        vec!["challenges", "--limit", "1"],
        vec!["challenges", "--search", "no-match"],
    ] {
        let rust = f.invoke(&args);
        contracts::assert_output("history", &args, &rust, &[]);
        let b: Value = serde_json::from_slice(&rust.stdout).unwrap();
        if args.len() == 1 {
            assert_eq!(b[0]["attempts"].as_array().unwrap().len(), 2);
        }
    }
}
#[test]
fn native_history_missing_roots_are_read_only_and_return_empty_array() {
    let f = Fixture::new();
    fs::remove_dir_all(&f.cases).unwrap();
    fs::remove_dir_all(&f.challenges).unwrap();
    for cmd in ["cases", "challenges"] {
        let native = f.invoke(&[cmd]);
        assert!(native.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&native.stdout).unwrap(),
            json!([])
        );
    }
    assert!(!f.cases.exists());
    assert!(!f.challenges.exists());
}
#[test]
fn native_history_rejects_unknown_flags_limits_and_invalid_root() {
    let f = Fixture::new();
    for args in [
        vec!["cases", "--limit", "0"],
        vec!["challenges", "--limit", "201"],
        vec!["cases", "--limit", "x"],
        vec!["challenges", "--unknown", "x"],
        vec!["cases", "--search"],
    ] {
        let native = f.invoke(&args);
        assert!(!native.status.success());
        assert!(native.stdout.is_empty());
    }
    let native = Command::new(env!("CARGO_BIN_EXE_neo-rs"))
        .args(["escalation", "cases"])
        .env("NEO_ESCALATION_CASES_DIR", "relative/bad")
        .output()
        .unwrap();
    assert!(!native.status.success());
}
#[cfg(unix)]
#[test]
fn private_history_rejects_symlinked_challenge_root_and_does_not_follow_events() {
    let f = Fixture::new();
    f.seed();
    let real = f.challenges.with_extension("original");
    fs::rename(&f.challenges, &real).unwrap();
    symlink(&real, &f.challenges).unwrap();
    let result = f.invoke(&["challenges"]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(real.exists());
}

#[test]
fn failed_attempt_view_joins_exact_retry_input_and_omits_successes() {
    use neo_harness_cli::escalation_ledger as ledger;
    let f = Fixture::new();
    let first_input = "Goal: first synthetic request\n  Preserve whitespace.\n";
    let retry_input = "Goal: second synthetic request\n\n  精确原文\n";
    let failed = json!({"status":"failed","summary":"fixture failed"});
    let first = ledger::begin(
        first_input,
        Path::new("/tmp/first"),
        Some("fixture/input"),
        &f.challenges,
        "2026-12-01T00:00:00.000Z",
        "11111111-1111-1111-1111-111111111111",
    )
    .unwrap();
    ledger::finish(
        &first,
        &failed,
        "result_parsing",
        Some("Invalid local notification report"),
        "2026-12-01T00:01:00.000Z",
        None,
        None,
    )
    .unwrap();
    let second = ledger::begin(
        retry_input,
        Path::new("/tmp/second"),
        Some("fixture/input"),
        &f.challenges,
        "2026-12-01T00:02:00.000Z",
        "22222222-2222-2222-2222-222222222222",
    )
    .unwrap();
    ledger::finish(
        &second,
        &failed,
        "agent_execution",
        Some("Local agent reached the maximum tool-calling turns"),
        "2026-12-01T00:03:00.000Z",
        None,
        None,
    )
    .unwrap();
    let third = ledger::begin(
        first_input,
        Path::new("/tmp/first"),
        Some("fixture/input"),
        &f.challenges,
        "2026-12-01T00:04:00.000Z",
        "33333333-3333-3333-3333-333333333333",
    )
    .unwrap();
    ledger::finish(
        &third,
        &json!({"status":"resolved","evidence":["fixture"]}),
        "completed",
        None,
        "2026-12-01T00:05:00.000Z",
        None,
        None,
    )
    .unwrap();
    let response = f.invoke(&["failures"]);
    assert!(response.status.success(), "{:?}", response.stderr);
    let rows: Value = serde_json::from_slice(&response.stdout).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["raw_input"]["handoff"], retry_input);
    assert_eq!(rows[0]["raw_input"]["cwd"], "/tmp/second");
    assert_eq!(rows[0]["raw_input"]["correlation_id"], "fixture/input");
    assert_eq!(rows[1]["raw_input"]["handoff"], first_input);
    assert_eq!(rows[1]["raw_input"]["cwd"], "/tmp/first");
    assert_eq!(rows[1]["failure"]["code"], "invalid_notification_report");
    let filtered = f.invoke(&["failures", "--search", "精确原文"]);
    assert!(filtered.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&filtered.stdout)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[cfg(unix)]
#[test]
fn local_html_report_is_private_and_raw_input_is_opt_in_and_escaped() {
    use neo_harness_cli::escalation_ledger as ledger;
    let f = Fixture::new();
    f.seed();
    let raw = "PRIVATE_RAW_FIXTURE\n<script>alert(1)</script>\n  & exact whitespace\n";
    let token = ledger::begin(
        raw,
        Path::new("/tmp/private"),
        None,
        &f.challenges,
        "2026-12-08T00:00:00.000Z",
        "44444444-4444-4444-4444-444444444444",
    )
    .unwrap();
    ledger::finish(
        &token,
        &json!({"status":"failed"}),
        "result_parsing",
        Some("Invalid local notification report"),
        "2026-12-08T00:01:00.000Z",
        None,
        None,
    )
    .unwrap();
    for include_raw in [false, true] {
        let mut args = vec!["report", "--no-open"];
        if include_raw {
            args.push("--include-raw");
        }
        let out = f.invoke(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let path = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
        assert!(path.starts_with(f.challenges.parent().unwrap().join("reports")));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        let html = fs::read_to_string(path).unwrap();
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("invalid_notification_report"));
        assert!(html.contains("Experience library"));
        assert!(!html.contains("<script>"));
        if include_raw {
            assert!(html.contains("PRIVATE_RAW_FIXTURE\n&lt;script&gt;alert(1)&lt;/script&gt;\n  &amp; exact whitespace\n"));
        } else {
            assert!(!html.contains("PRIVATE_RAW_FIXTURE"));
            assert!(!html.contains("&lt;script&gt;alert(1)"));
        }
    }
    assert!(!f.invoke(&["report", "--invalid"]).status.success());
}
