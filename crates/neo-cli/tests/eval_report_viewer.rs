use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
    time::Instant,
};

struct Fixture {
    _temp: tempfile::TempDir,
    home: std::path::PathBuf,
    workspace: std::path::PathBuf,
    project: std::path::PathBuf,
    relay: std::path::PathBuf,
    job_file: std::path::PathBuf,
    events_file: std::path::PathBuf,
    codex_home: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let workspace = temp.path().join("workspace");
        let project = workspace.join("fixture-project");
        let relay = temp.path().join("agents-relay");
        let job_file = temp.path().join("job.json");
        let events_file = temp.path().join("events.json");
        let codex_home = temp.path().join("codex");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir_all(&codex_home.join("sessions/2026/11/28")).unwrap();
        fs::write(project.join("AGENTS.md"), "# fixture").unwrap();
        fs::write(project.join("README.md"), "fixture").unwrap();
        fs::write(project.join("graph.mmd"), "flowchart TD").unwrap();
        fs::write(project.join("src/a.rs"), "fn sample() {}").unwrap();
        assert!(Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&project)
            .status()
            .unwrap()
            .success());

        let execution = "11111111-1111-4111-8111-111111111111";
        let thread = "22222222-2222-4222-8222-222222222222";
        let binding = format!("job/1/task/2/execution/{execution}");
        let task = json!({
            "jobId":"1","id":"2","title":"Inspect the fixture","input":"Read src/a.rs and search for sample.","state":"SUCCEEDED",
            "agentName":"fixture-worker","adapter":"codex","attempt":1,"executionId":execution,"threadId":thread,
            "executionHistory":[
                {"id":execution,"attempt":1,"startedAt":"2026-11-28T10:00:00Z","threadId":thread,"adapter":"codex"},
                {"id":execution,"attempt":1,"startedAt":"2026-11-28T10:00:00Z","threadId":thread,"adapter":"codex"}
            ],
            "routing":{"provider":"local","model":"fixture","reasoning":"low"},"dependencies":[],"createdAt":"2026-11-28T09:59:00Z","updatedAt":"2026-11-28T10:01:00Z",
            "result":{"summary":"fixture completed"}
        });
        fs::write(
            &job_file,
            json!({"id":"1","repository":"fixture","projectRoot":project,"title":"Fixture Job","state":"COMPLETED","createdAt":"2026-11-28T09:59:00Z","updatedAt":"2026-11-28T10:01:00Z","tasks":[task]}).to_string(),
        )
        .unwrap();
        fs::write(
            &events_file,
            json!({"jobId":"1","taskId":"2","morePossible":false,"events":[
                {"event_id":"start","type":"task.started","timestamp":"2026-11-28T10:00:00Z","source":{"id":binding}},
                {"event_id":"end","type":"task.completed","timestamp":"2026-11-28T10:01:00Z","source":{"id":binding}}
            ]}).to_string(),
        )
        .unwrap();
        fs::write(
            &relay,
            "#!/bin/sh\ncase \"$1\" in\n  job) cat \"$REPORT_FIXTURE_JOB\" ;;\n  task) cat \"$REPORT_FIXTURE_EVENTS\" ;;\n  *) exit 2 ;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&relay, fs::Permissions::from_mode(0o755)).unwrap();

        let records = [
            json!({"type":"session_meta","payload":{"id":thread,"cwd":project}}),
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":binding}]}}),
            json!({"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"c1","arguments":json!({"cmd":"cat src/a.rs && rg sample src/a.rs","workdir":project}).to_string()}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"Process exited with code 0\nOutput: fn sample() {}"}}),
            json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"output_tokens":20,"cached_input_tokens":40}}}}),
        ];
        let trace = codex_home
            .join("sessions/2026/11/28/rollout-fixture-22222222-2222-4222-8222-222222222222.jsonl");
        fs::write(
            trace,
            records
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
        Self {
            _temp: temp,
            home,
            workspace,
            project,
            relay,
            job_file,
            events_file,
            codex_home,
        }
    }

    fn run(&self, task_scope: bool, latest: bool) -> (Value, u128) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        cmd.args(["eval", "report", "--job-id", "1", "--repo", "fixture"]);
        if task_scope {
            cmd.args(["--task-id", "2"]);
        }
        cmd.args([
            "--mode",
            if latest { "latest" } else { "generate" },
            "--format",
            "viewer",
        ])
        .env("HOME", &self.home)
        .env("NEO_ROOT", &self.workspace)
        .env(
            "NEO_HARNESS_ROOT",
            env!("CARGO_MANIFEST_DIR").replace("/crates/neo-cli", ""),
        )
        .env("NEO_RELAY_EXECUTABLE", &self.relay)
        .env("REPORT_FIXTURE_JOB", &self.job_file)
        .env("REPORT_FIXTURE_EVENTS", &self.events_file)
        .env("CODEX_HOME", &self.codex_home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&self.project);
        let started = Instant::now();
        let output: Output = cmd.output().unwrap();
        let elapsed = started.elapsed().as_millis();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        (serde_json::from_slice(&output.stdout).unwrap(), elapsed)
    }
}

#[test]
fn cli_viewer_generates_job_and_task_reports_from_fixture_trace_and_refreshes_cache() {
    let fixture = Fixture::new();
    let (job, job_ms) = fixture.run(false, false);
    let job_html = job["html"].as_str().unwrap();
    assert!(job_html.contains("Job performance report"));
    assert!(job_html.contains("Job elapsed"));
    assert!(job_html.contains("N/A"));
    assert!(job_html.contains("Job-level execution start and terminal timestamps"));
    assert!(job_html.contains("Input / output / cached tokens"));
    assert_eq!(job["jobId"], "1");
    assert_eq!(job["repository"], "fixture");
    assert!(job["selection"]["taskId"].is_null());
    assert!(job["selection"]["executionId"].is_null());
    assert!(job["capturedAt"].is_string());
    assert!(job["html"].is_string());
    assert_eq!(job["taskCount"], 1);
    let job_data: Value =
        serde_json::from_slice(&fs::read(job["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(job_data["reportTemplateVersion"], 4);
    let jm = &job_data["tasks"][0]["metrics"];
    assert_eq!(jm["toolCalls"], 1);
    assert_eq!(jm["reads"], 1);
    assert_eq!(jm["uniqueFiles"], 1);
    assert_eq!(jm["searches"], 1);
    assert_eq!(jm["inputTokens"], 100);
    assert_eq!(jm["outputTokens"], 20);
    assert_eq!(jm["cachedInputTokens"], 40);
    assert_eq!(jm["cachedInputPercent"], 40.0);
    assert_eq!(jm["durationMs"], 60_000);
    assert_eq!(jm["traceCoverage"], "observed");
    assert_eq!(jm["fileCoverage"], "partial");
    assert_eq!(jm["searchCoverage"], "recognized commands/tools only");
    assert_eq!(
        job_data["tasks"][0]["attempts"].as_array().unwrap().len(),
        1
    );
    assert!(job_data["job"]["wallClockMs"].is_null());
    assert_eq!(
        job_data["job"]["wallClockCoverage"],
        "N/A/Relay Job execution timestamps unavailable"
    );
    assert!(job_data["job"]["metrics"]["durationMs"].is_null());
    assert_eq!(job_data["job"]["metrics"]["toolCalls"], 1);
    assert_eq!(job_data["job"]["metrics"]["reads"], 1);
    assert_eq!(job_data["job"]["metrics"]["searches"], 1);
    assert_eq!(job_data["job"]["metrics"]["cachedInputTokens"], 40);
    assert!(job_html.contains("40.0%"));

    let (task, task_ms) = fixture.run(true, false);
    let task_html = task["html"].as_str().unwrap();
    assert_eq!(task["jobId"], "1");
    assert_eq!(task["repository"], "fixture");
    assert_eq!(task["selection"]["taskId"], "2");
    assert!(task["selection"]["executionId"].is_null());
    assert!(task["capturedAt"].is_string());
    assert!(task["html"].is_string());
    assert!(task_html.contains("Task performance report"));
    assert!(task_html.contains("Read operations"));
    assert!(task_html.contains("/src/a.rs"));
    assert!(task_html.contains("rg sample src/a.rs"));
    assert!(task_html.contains("100 / 20 / 40"));
    let task_data: Value =
        serde_json::from_slice(&fs::read(task["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(&task_data["tasks"][0]["metrics"], jm);

    let (latest, _) = fixture.run(true, true);
    assert_eq!(latest["jobId"], "1");
    assert_eq!(latest["repository"], "fixture");
    assert_eq!(latest["selection"]["taskId"], "2");
    assert!(latest["selection"]["executionId"].is_null());
    assert!(latest["html"].is_string());
    assert!(latest["html"]
        .as_str()
        .unwrap()
        .contains("Task performance report"));
    assert!(latest["html"].as_str().unwrap().contains("/src/a.rs"));
    println!("fixture viewer generation: Job {job_ms} ms, Task {task_ms} ms");
}

#[test]
fn cli_viewer_uses_relay_job_execution_endpoints_when_present() {
    let fixture = Fixture::new();
    let mut input: Value = serde_json::from_slice(&fs::read(&fixture.job_file).unwrap()).unwrap();
    input["executionStartedAt"] = json!("2026-11-28T09:59:30Z");
    input["executionEndedAt"] = json!("2026-11-28T10:01:00Z");
    fs::write(&fixture.job_file, input.to_string()).unwrap();
    let (receipt, _) = fixture.run(false, false);
    let data: Value =
        serde_json::from_slice(&fs::read(receipt["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(data["job"]["wallClockMs"], 90000);
    assert_eq!(data["job"]["metrics"]["durationMs"], 90000);
    assert!(receipt["html"].as_str().unwrap().contains("1m 30s"));
}
