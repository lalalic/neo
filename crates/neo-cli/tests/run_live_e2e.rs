//! Durable local E2E: canonical Run inputs and private Run Git are real, while
//! the external Relay CLI is a fixture preserving its JSON protocol/state.
use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const RELAY_STUB: &str = r#"#!/usr/bin/env python3
import json,os,sys,pathlib,time
args=sys.argv[1:]
root=pathlib.Path(os.environ['RELAY_FIXTURE_ROOT'])
state_path=root/'state.json'
state=json.loads(state_path.read_text()) if state_path.exists() else {'creates':0,'calls':[],'jobs':{},'revisionRequests':{}}
def val(flag):
    return args[args.index(flag)+1]
cmd=':'.join(args[:2]);state['calls'].append(cmd)
def persist():state_path.write_text(json.dumps(state))
if (root/('fail-'+cmd.replace(':','-'))).exists():
    persist();sys.exit(7)
if cmd=='job:create':
    if args.count('--preflight=true')!=1:
        persist();sys.stderr.write('JOB_PREFLIGHT_REQUIRED\n');sys.exit(2)
    if (root/'slow-create').exists():time.sleep(.25)
    project=val('--repo');jid=str(101+state['creates']);state['creates']+=1
    state['create_args']=args
    task={'id':'17','input':pathlib.Path(val('--coordinator-input-file')).read_text(),
      'agentGraph':pathlib.Path(val('--coordinator-graph-file')).read_text(),
      'output':{'kind':'file','path':val('--coordinator-output-path')}}
    if '--coordinator-engine' in args and val('--coordinator-engine')=='agent':
        main=os.path.realpath(val('--coordinator-graph-file'))
        task['agentGraph']='flowchart TD\n  %% Agent Coordinator walks '+main+'\n  run[agent:dag-coordinator]\n'
        task['input']=task['input'].rstrip()+'\n\nMain DAG: '+main+'\n'
    state['jobs'][jid]={'id':jid,'repository':project,'projectRoot':val('--project-root'),
       'state':'DRAFT','task':task,'interactiveReviewEnabled':'--interactive-review' in args,
       'reviewEnabled':'--no-review' not in args,
       'projectRun':{'reviewTarget':val('--coordinator-review-target') if '--coordinator-review-target' in args else None,
                     'initialHeadSha':val('--coordinator-initial-head-sha') if '--coordinator-initial-head-sha' in args else None}}
    prefs={k:val('--prefer-'+k) for k in ('adapter','provider','model','profile','reasoning') if '--prefer-'+k in args}
    if prefs:state['jobs'][jid]['routingPreferences']=prefs
    persist();print(json.dumps({'repository':project,'pr':0,'job':'old-id' if (root/'bad-job-id').exists() else jid,
        'state':'DRAFT','taskId':'coordinator' if (root/'bad-task-id').exists() else '17'}))
elif cmd=='job:show':
    job=state['jobs'].get(val('--id'))
    persist();print(json.dumps(job or {}))
elif cmd=='task:list':
    job=state['jobs'].get(val('--id'))
    persist();print(json.dumps({'tasks':([job['task']]+job.get('revisionTasks',[])) if job else []}))
elif cmd=='job:run':
    job=state['jobs'].get(val('--id'))
    if not job: sys.exit(4)
    job['state']='ACTIVE'
    persist()
    if '--foreground' in args:print('FOREGROUND_EVENT_JOB_'+job['id'])
    else:print(json.dumps({'scheduled':True,'state':'ACTIVE','jobId':job['id'],'taskId':'17'}))
elif cmd=='project:rerun':
    job=state['jobs'].get(val('--id'))
    request=val('--request-id')
    payload=(val('--from'), val('--input') if '--input' in args else None)
    prior=state['revisionRequests'].get(request)
    if prior:
        if prior['payload']!=list(payload):
            persist();sys.stderr.write('REQUEST_ID_CONFLICT\n');sys.exit(2)
        response=prior['response']
    elif not job or job['state']!='COMPLETED' or '--dry-run' not in args and job['state']!='COMPLETED':
        persist();sys.stderr.write('RERUN_REQUIRES_COMPLETED_JOB\n');sys.exit(2)
    else:
        state['rerun_args']=args
        response={'jobId':job['id'],'state':job['state'],'status':job['state']}
        if '--dry-run' not in args:
            response.update({'taskId':'18','state':'ACTIVE','status':'ACTIVE'})
            job['state']='ACTIVE'
            job['revisionTasks']=[{'id':'18','title':'Revision: writer'}]
            state['revisionRequests'][request]={'payload':list(payload),'response':response}
    persist();print(json.dumps(response))
else:
    persist();sys.stderr.write('unexpected Relay operation '+cmd+'\n');sys.exit(3)
"#;

fn put(path: &Path, s: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, s).unwrap();
}
struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    workspace: PathBuf,
    run: PathBuf,
    config: PathBuf,
    relay: PathBuf,
    state_root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        Self::new_named("sample")
    }
    fn new_named(name: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let workspace = tmp.path().join("workspace");
        let project = workspace.join(name);
        let run = project.join("runs/2026-11-03-episode");
        fs::create_dir_all(&run).unwrap();
        for file in ["AGENTS.md", "README.md"] {
            put(&project.join(file), "project contract\n");
        }
        put(
            &project.join("graph.mmd"),
            "flowchart TD\n  A[agent:writer]-->B\n",
        );
        put(
            &project.join("project.run.json"),
            r#"{"schemaVersion":1,"input":{"type":"path","path":{"base":"runs","datedRunDirectory":true}},"versioning":{"mode":"local-git","template":"run-template"}}"#,
        );
        put(
            &project.join("run-template/.gitignore"),
            ".neo-project-run.json\nsource-reference.json\nneo-project-run.*\nprivate-media/\n",
        );
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&project)
            .output()
            .unwrap()
            .status
            .success());
        fs::create_dir_all(home.join(".agents")).unwrap();
        let config = tmp.path().join("workspace.json");
        put(
            &config,
            &format!(
                "{{\"schemaVersion\":1,\"neoRoot\":\"{}\"}}",
                workspace.display()
            ),
        );
        let state_root = tmp.path().join("stub-state");
        fs::create_dir_all(&state_root).unwrap();
        let relay = tmp.path().join("agents-relay-stub");
        put(&relay, RELAY_STUB);
        #[cfg(unix)]
        fs::set_permissions(&relay, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            _tmp: tmp,
            home,
            workspace,
            run,
            config,
            relay,
            state_root,
        }
    }
    fn call(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        cmd.args(["project", "run"])
            .args(args)
            .env("HOME", &self.home)
            .env("NEO_WORKSPACE_CONFIG", &self.config)
            .env("NEO_ROOT", &self.workspace)
            .env("NEO_RELAY_EXECUTABLE", &self.relay)
            .env("RELAY_FIXTURE_ROOT", &self.state_root)
            .current_dir(&self.workspace)
            .output()
            .unwrap()
    }
    fn run(&self) -> Output {
        self.call(&["--project", "sample", "--path", self.run.to_str().unwrap()])
    }
    fn rerun(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        cmd.args(["project", "rerun"])
            .args(args)
            .env("HOME", &self.home)
            .env("NEO_WORKSPACE_CONFIG", &self.config)
            .env("NEO_ROOT", &self.workspace)
            .env("NEO_RELAY_EXECUTABLE", &self.relay)
            .env("RELAY_FIXTURE_ROOT", &self.state_root)
            .current_dir(&self.workspace)
            .output()
            .unwrap()
    }
    fn complete_job(&self) {
        self.assert_success(&self.run());
        let mut state = self.state();
        state["jobs"]["101"]["state"] = json!("COMPLETED");
        put(
            &self.state_root.join("state.json"),
            &serde_json::to_string(&state).unwrap(),
        );
    }
    fn state(&self) -> Value {
        serde_json::from_slice(&fs::read(self.state_root.join("state.json")).unwrap()).unwrap()
    }
    fn assert_success(&self, result: &Output) -> Value {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice(&result.stdout).unwrap()
    }
    fn git(&self, args: &[&str]) -> String {
        let result = Command::new("git")
            .arg("-C")
            .arg(&self.run)
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "git: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout).trim().to_string()
    }
}

#[test]
fn rust_creates_one_bound_run_that_node_reuses_without_new_job() {
    let f = Fixture::new();
    let first = f.assert_success(&f.run());
    assert_eq!(first["jobId"], "101");
    assert_eq!(first["taskId"], "17");
    assert_eq!(first["status"], "ACTIVE");
    assert_eq!(f.state()["creates"], 1);
    let before = f.git(&["rev-parse", "HEAD"]);
    let other = f.assert_success(&f.run());
    assert_eq!(first, other);
    assert_eq!(f.state()["creates"], 1);
    assert_eq!(before, f.git(&["rev-parse", "HEAD"]));
    let bind: Value =
        serde_json::from_slice(&fs::read(f.run.join(".neo-project-run.json")).unwrap()).unwrap();
    assert_eq!(bind["repository"], "sample");
    assert_eq!(bind["reviewTarget"], f.run.canonicalize().unwrap().to_string_lossy().as_ref());
    assert_eq!(bind["initialHeadSha"], before);
    assert_eq!(f.state()["jobs"]["101"]["projectRun"]["reviewTarget"], bind["reviewTarget"]);
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(f.run.join("source-reference.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}
#[test]
fn node_creates_bound_run_that_rust_reuses() {
    let f = Fixture::new();
    let reference = f.assert_success(&f.run());
    let native = f.assert_success(&f.run());
    assert_eq!(reference, native);
    assert_eq!(f.state()["creates"], 1);
}
#[test]
fn failure_during_activation_reuses_same_private_binding() {
    let f = Fixture::new();
    put(&f.state_root.join("fail-job-run"), "on");
    let failed = f.run();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("binding are preserved"));
    let binding: Value =
        serde_json::from_slice(&fs::read(f.run.join(".neo-project-run.json")).unwrap()).unwrap();
    assert_eq!(binding["jobId"], "101");
    assert_eq!(f.state()["jobs"]["101"]["state"], "DRAFT");
    fs::remove_file(f.state_root.join("fail-job-run")).unwrap();
    let recovered = f.assert_success(&f.run());
    assert_eq!(recovered["status"], "ACTIVE");
    assert_eq!(f.state()["creates"], 1);
}
#[test]
fn tampered_binding_and_git_remote_refuse_reuse() {
    let f = Fixture::new();
    f.assert_success(&f.run());
    let file = f.run.join(".neo-project-run.json");
    let mut binding: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    binding["taskInput"] = json!("/tmp/unsafe.md");
    put(&file, &serde_json::to_string(&binding).unwrap());
    let result = f.run();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("binding does not match"));
    assert_eq!(f.state()["creates"], 1);
    let other = Fixture::new();
    other.assert_success(&other.run());
    let origin = Command::new("git")
        .arg("-C")
        .arg(&other.run)
        .args(["remote", "add", "origin", "https://example.org/unsafe.git"])
        .output()
        .unwrap();
    assert!(origin.status.success());
    let failed = other.run();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("no remotes"));
    assert_eq!(other.state()["creates"], 1);
}

#[test]
fn run_review_target_rejects_parent_and_legacy_resume() {
    let f = Fixture::new();
    f.assert_success(&f.run());
    let state_path = f.state_root.join("state.json");
    let mut state = f.state();
    state["jobs"]["101"]["projectRun"]["reviewTarget"] = json!(f.workspace.join("sample"));
    put(&state_path, &serde_json::to_string(&state).unwrap());
    let rejected = f.run();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("Run-local Final Review target"));
    state["jobs"]["101"]["projectRun"]["reviewTarget"] = json!(f.run.canonicalize().unwrap());
    put(&state_path, &serde_json::to_string(&state).unwrap());
    let binding_path = f.run.join(".neo-project-run.json");
    let mut binding: Value = serde_json::from_slice(&fs::read(&binding_path).unwrap()).unwrap();
    binding["reviewTarget"] = json!(f.workspace.join("sample"));
    put(&binding_path, &serde_json::to_string(&binding).unwrap());
    let tampered = f.run();
    assert!(!tampered.status.success());
    assert!(String::from_utf8_lossy(&tampered.stderr).contains("Run-local Final Review target"));
    binding["reviewTarget"] = json!(f.run.canonicalize().unwrap());
    put(&binding_path, &serde_json::to_string(&binding).unwrap());
    state["jobs"]["101"].as_object_mut().unwrap().remove("projectRun");
    put(&state_path, &serde_json::to_string(&state).unwrap());
    let legacy = f.run();
    assert!(!legacy.status.success());
    assert!(String::from_utf8_lossy(&legacy.stderr).contains("Run-local Final Review target"));
    assert_eq!(f.state()["creates"], 1);
}
#[test]
fn failed_create_stages_inputs_once_and_preserves_git_history() {
    let f = Fixture::new();
    put(&f.state_root.join("fail-job-create"), "on");
    let failed = f.run();
    assert!(!failed.status.success());
    assert!(!f.run.join(".neo-project-run.json").exists());
    let first = f.git(&["rev-parse", "HEAD"]);
    let staged = fs::read(f.run.join("neo-project-run.input.md")).unwrap();
    fs::remove_file(f.state_root.join("fail-job-create")).unwrap();
    let recovered = f.assert_success(&f.run());
    assert_eq!(recovered["status"], "ACTIVE");
    assert_eq!(first, f.git(&["rev-parse", "HEAD"]));
    assert_eq!(
        staged,
        fs::read(f.run.join("neo-project-run.input.md")).unwrap()
    );
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn coordinator_task_tampering_blocks_replay_without_reactivation() {
    let f = Fixture::new();
    f.assert_success(&f.run());
    let state_file = f.state_root.join("state.json");
    let mut state = f.state();
    state["jobs"]["101"]["task"]["agentGraph"] = json!("flowchart TD\n Wrong[agent:other]");
    put(&state_file, &serde_json::to_string(&state).unwrap());
    let old_calls = f.state()["calls"].as_array().unwrap().len();
    let rejected = f.run();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("does not match this canonical Run"));
    assert_eq!(f.state()["creates"], 1);
    assert_eq!(f.state()["calls"].as_array().unwrap().len(), old_calls + 3);
}

#[test]
fn completed_binding_returns_reused_without_running_again() {
    let f = Fixture::new();
    f.assert_success(&f.run());
    let state_file = f.state_root.join("state.json");
    let mut state = f.state();
    state["jobs"]["101"]["state"] = json!("COMPLETED");
    put(&state_file, &serde_json::to_string(&state).unwrap());
    let done = f.assert_success(&f.run());
    assert_eq!(done["status"], "COMPLETED");
    assert_eq!(done["reused"], true);
    assert_eq!(f.state()["creates"], 1);
    let runs = f.state()["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.as_str() == Some("job:run"))
        .count();
    assert_eq!(runs, 1);
}

#[test]
fn rerun_calls_relay_with_idempotency_key_and_preserves_initial_binding() {
    let f = Fixture::new();
    f.complete_job();
    let binding_path = f.run.join(".neo-project-run.json");
    let binding_before = fs::read(&binding_path).unwrap();
    let first = f.assert_success(&f.rerun(&[
        "--job",
        "101",
        "--from",
        "writer",
        "--input",
        "replace intro",
        "--request-id",
        "revision-781-a",
    ]));
    assert_eq!(first["jobId"], "101");
    assert_eq!(first["taskId"], "18");
    assert_eq!(first["requestId"], "revision-781-a");
    let call = f.state()["rerun_args"].as_array().unwrap().clone();
    let call: Vec<_> = call.iter().filter_map(Value::as_str).collect();
    assert!(call
        .windows(2)
        .any(|v| v == ["--request-id", "revision-781-a"]));
    assert!(call.windows(2).any(|v| v == ["--from", "writer"]));
    assert!(call.windows(2).any(|v| v == ["--input", "replace intro"]));
    let replay = f.assert_success(&f.rerun(&[
        "--job",
        "101",
        "--from",
        "writer",
        "--input",
        "replace intro",
        "--request-id",
        "revision-781-a",
    ]));
    assert_eq!(replay["taskId"], "18");
    assert_eq!(fs::read(&binding_path).unwrap(), binding_before);
    assert_eq!(f.state()["jobs"]["101"]["task"]["id"], "17");
    let normal_run = f.assert_success(&f.run());
    assert_eq!(normal_run["taskId"], "17");
    assert_eq!(normal_run["status"], "ACTIVE");
    assert_eq!(fs::read(&binding_path).unwrap(), binding_before);
}

#[test]
fn rerun_dry_run_is_read_only_and_omits_revision_task() {
    let f = Fixture::new();
    f.complete_job();
    let binding_path = f.run.join(".neo-project-run.json");
    let before_binding = fs::read(&binding_path).unwrap();
    let before_state = f.state();
    let result = f.assert_success(&f.rerun(&[
        "--job",
        "101",
        "--from",
        "writer",
        "--request-id",
        "preview-1",
        "--dry-run",
    ]));
    assert_eq!(result["jobId"], "101");
    assert_eq!(result["requestId"], "preview-1");
    assert!(result.get("taskId").is_none() || result["taskId"].is_null());
    let after_state = f.state();
    assert_eq!(after_state["jobs"], before_state["jobs"]);
    assert_eq!(
        after_state["revisionRequests"],
        before_state["revisionRequests"]
    );
    assert_eq!(fs::read(&binding_path).unwrap(), before_binding);
    let args = after_state["calls"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap();
    assert_eq!(args, "project:rerun");
}

#[test]
fn rerun_error_reports_generated_request_id_for_safe_replay() {
    let f = Fixture::new();
    f.complete_job();
    put(&f.state_root.join("fail-project-rerun"), "on");
    let result = f.rerun(&["--job", "101", "--from", "writer"]);
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    let request_id = error
        .split("request-id=")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert!(!request_id.is_empty());
    assert!(error.contains("retry with this same --request-id"));
}

#[test]
fn url_source_remains_private_and_never_reaches_relay_arguments() {
    let f = Fixture::new();
    put(
        &f.workspace.join("sample").join("project.run.json"),
        r#"{"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true},"versioning":{"mode":"local-git","template":"run-template"}}"#,
    );
    let result = f.call(&[
        "--project",
        "sample",
        "--url",
        "https://example.org/preview?token=hidden-secret",
    ]);
    let first = f.assert_success(&result);
    let run = PathBuf::from(first["runPath"].as_str().unwrap());
    let evidence = fs::read_to_string(run.join("source-reference.json")).unwrap();
    assert!(evidence.contains("hidden-secret"));
    assert!(!String::from_utf8_lossy(&result.stdout).contains("hidden-secret"));
    assert!(
        !fs::read_to_string(run.join("neo-project-run.objective.md"))
            .unwrap()
            .contains("hidden-secret")
    );
    assert!(!fs::read_to_string(run.join("neo-project-run.input.md"))
        .unwrap()
        .contains("hidden-secret"));
    assert!(!serde_json::to_string(&f.state())
        .unwrap()
        .contains("hidden-secret"));
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&run).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let resumed =
        f.assert_success(&f.call(&["--project", "sample", "--path", run.to_str().unwrap()]));
    assert_eq!(resumed["jobId"], first["jobId"]);
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn source_discovery_uses_declared_brief_with_correct_json_order() {
    let f = Fixture::new();
    put(
        &f.workspace.join("sample").join("graph-discovery.mmd"),
        "flowchart TD\n A[agent:writer]-->B\n",
    );
    put(
        &f.workspace.join("sample").join("config/brief.json"),
        "{\"schemaVersion\":1,\"zeta\":\"first\",\"alpha\":\"second\"}",
    );
    put(
        &f.workspace.join("sample").join("project.run.json"),
        r#"{"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true},"graphs":{"discovery":"graph-discovery.mmd"},"defaultDag":"discovery","dagInputs":{"discovery":{"type":"discovery","domain":"general"}},"sources":{"research":{"dag":"discovery","config":"config/brief.json","runFile":"source-brief.json"}},"versioning":{"mode":"local-git","template":"run-template"}}"#,
    );
    let first = f.assert_success(&f.call(&["--project", "sample", "--source", "research"]));
    assert_eq!(first["source"], "research");
    assert_eq!(first["dag"], "discovery");
    let run = PathBuf::from(first["runPath"].as_str().unwrap());
    let brief = fs::read_to_string(run.join("source-brief.json")).unwrap();
    assert!(brief.find("zeta").unwrap() < brief.find("alpha").unwrap());
    let evidence: Value =
        serde_json::from_slice(&fs::read(run.join("source-reference.json")).unwrap()).unwrap();
    assert_eq!(evidence["kind"], "discovery");
    assert_eq!(evidence["sourceBrief"], "source-brief.json");
    let second =
        f.assert_success(&f.call(&["--project", "sample", "--path", run.to_str().unwrap()]));
    assert_eq!(first, second);
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn concurrent_native_cli_calls_share_one_atomic_run_binding() {
    let f = Fixture::new();
    put(
        &f.state_root.join("slow-create"),
        "delay for collision test",
    );
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_neo-rs"))
            .args([
                "project",
                "run",
                "--project",
                "sample",
                "--path",
                f.run.to_str().unwrap(),
            ])
            .env("HOME", &f.home)
            .env("NEO_WORKSPACE_CONFIG", &f.config)
            .env("NEO_ROOT", &f.workspace)
            .env("NEO_RELAY_EXECUTABLE", &f.relay)
            .env("RELAY_FIXTURE_ROOT", &f.state_root)
            .current_dir(&f.workspace)
            .output()
    };
    // OS advisory lock serialization is exercised by two independent
    // executables, not a mutex shared inside the Rust test process.
    let (left, right) = std::thread::scope(|scope| {
        let first = scope.spawn(spawn);
        let second = scope.spawn(spawn);
        (
            first.join().unwrap().unwrap(),
            second.join().unwrap().unwrap(),
        )
    });
    let a = f.assert_success(&left);
    let b = f.assert_success(&right);
    assert_eq!(a, b);
    assert_eq!(f.state()["creates"], 1);
    assert!(f.run.join(".neo-project-run.json").is_file());
}

#[test]
fn rust_and_node_stage_exactly_equivalent_canonical_private_inputs() {
    let rust = Fixture::new();
    rust.assert_success(&rust.run());
    let peer = Fixture::new();
    peer.assert_success(&peer.run());
    for name in [
        "source-reference.json",
        "neo-project-run.objective.md",
        "neo-project-run.input.md",
        ".neo-project-run.json",
    ] {
        let rust_head = rust.git(&["rev-parse", "HEAD"]);
        let peer_head = peer.git(&["rev-parse", "HEAD"]);
        let native = fs::read_to_string(rust.run.join(name))
            .unwrap()
            .replace(rust.run.to_str().unwrap(), "<RUN>")
            .replace(rust.workspace.to_str().unwrap(), "<WORKSPACE>")
            .replace(&rust_head, "<INITIAL_HEAD>");
        let reference = fs::read_to_string(peer.run.join(name))
            .unwrap()
            .replace(peer.run.to_str().unwrap(), "<RUN>")
            .replace(peer.workspace.to_str().unwrap(), "<WORKSPACE>")
            .replace(&peer_head, "<INITIAL_HEAD>");
        assert_eq!(native, reference, "private Run input parity: {name}");
    }
}

#[test]
fn bound_source_evidence_tampering_is_rejected_without_second_job() {
    let f = Fixture::new();
    put(
        &f.workspace.join("sample").join("graph-discovery.mmd"),
        "flowchart TD\n A[agent:writer]-->B\n",
    );
    put(
        &f.workspace.join("sample").join("config/brief.json"),
        "{\"schemaVersion\":1,\"topic\":\"story\"}",
    );
    put(
        &f.workspace.join("sample").join("project.run.json"),
        r#"{"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true},"graphs":{"discovery":"graph-discovery.mmd"},"defaultDag":"discovery","dagInputs":{"discovery":{"type":"discovery","domain":"general"}},"sources":{"research":{"dag":"discovery","config":"config/brief.json","runFile":"source-brief.json"}},"versioning":{"mode":"local-git","template":"run-template"}}"#,
    );
    let created = f.assert_success(&f.call(&["--project", "sample", "--source", "research"]));
    let run = PathBuf::from(created["runPath"].as_str().unwrap());
    let evidence = run.join("source-reference.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&evidence).unwrap()).unwrap();
    data["source"] = json!("different");
    put(&evidence, &serde_json::to_string_pretty(&data).unwrap());
    let denied = f.call(&["--project", "sample", "--path", run.to_str().unwrap()]);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("source evidence does not match"));
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn interactive_switch_is_independent_of_final_review_and_bound_on_resume() {
    for project in ["sample", "alternate"] {
        for (flag, enabled) in [("--review", true), ("--no-review", false)] {
            let f = Fixture::new_named(project);
            put(
                &f.workspace.join(project).join("project.run.json"),
                r#"{"schemaVersion":1,"input":{"type":"path","path":{"base":"runs","datedRunDirectory":true}},"reviewEnabled":false,"versioning":{"mode":"local-git","template":"run-template"}}"#,
            );
            let args = [
                "--project",
                project,
                "--path",
                f.run.to_str().unwrap(),
                flag,
            ];
            let result = f.assert_success(&f.call(&args));
            assert_eq!(result["status"], "ACTIVE");
            let state = f.state();
            let argv = state["create_args"].as_array().unwrap();
            assert!(argv.iter().any(|v| v == "--no-review"));
            assert_eq!(argv.iter().any(|v| v == "--interactive-review"), enabled);
            assert_eq!(
                argv.iter().any(|v| v == "--no-interactive-review"),
                !enabled
            );
            for name in [
                "review-stages.json",
                "source-manifest.json",
                "review-mode.json",
            ] {
                assert!(!f.run.join(name).exists());
            }
            assert_eq!(f.assert_success(&f.call(&args))["jobId"], result["jobId"]);
            let opposite = if enabled { "--no-review" } else { "--review" };
            assert!(!f
                .call(&[
                    "--project",
                    project,
                    "--path",
                    f.run.to_str().unwrap(),
                    opposite
                ])
                .status
                .success());
            assert_eq!(f.state()["creates"], 1);
        }
    }
}

#[test]
fn interactive_review_default_override_and_mutual_exclusion() {
    for (default, flag, enabled) in [
        (true, None, true),
        (true, Some("--no-review"), false),
        (false, Some("--review"), true),
        (false, None, false),
    ] {
        let f = Fixture::new();
        put(&f.workspace.join("sample/project.run.json"),&json!({"schemaVersion":1,"input":{"type":"path","path":{"base":"runs","datedRunDirectory":true}},"interactiveReviewEnabled":default,"versioning":{"mode":"local-git","template":"run-template"}}).to_string());
        let mut args = vec!["--project", "sample", "--path", f.run.to_str().unwrap()];
        let mut conflict = args.clone();
        conflict.extend(["--review", "--no-review"]);
        assert!(!f.call(&conflict).status.success());
        if let Some(flag) = flag {
            args.push(flag);
        }
        f.assert_success(&f.call(&args));
        let state = f.state();
        let argv = state["create_args"].as_array().unwrap();
        assert_eq!(argv.iter().any(|v| v == "--interactive-review"), enabled);
        assert!(!argv.iter().any(|v| v == "--no-review"));
    }
}

#[test]
fn recovering_unbound_discovery_source_preserves_exact_source_and_graph() {
    let a = Fixture::new();
    let b = Fixture::new();
    for f in [&a, &b] {
        put(
            &f.workspace.join("sample/graph-growth.mmd"),
            "flowchart TD\n A[agent:writer]-->B\n",
        );
        put(
            &f.workspace.join("sample/config/topic.json"),
            r#"{"schemaVersion":1,"zeta":1,"alpha":2}"#,
        );
        put(
            &f.workspace.join("sample/project.run.json"),
            r#"{"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true,"preparedPath":true,"preparedPathRequiredFiles":["input/source.json","evidence/input.json"]},"graphs":{"growth":"graph-growth.mmd"},"defaultDag":"growth","dagInputs":{"growth":{"type":"discovery","domain":"general"}},"sources":{"topic":{"dag":"growth","config":"config/topic.json","runFile":"source-brief.json"}},"versioning":{"mode":"local-git","template":"run-template"}}"#,
        );
        put(&f.state_root.join("fail-job-create"), "test interruption");
    }
    let result_a = a.call(&["--project", "sample", "--source", "topic"]);
    let result_b = b.call(&["--project", "sample", "--source", "topic"]);
    assert!(!result_a.status.success() && !result_b.status.success());
    let discovered = |f: &Fixture| {
        fs::read_dir(f.workspace.join("sample/runs"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|row| row.path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains("discovery")
            })
            .unwrap()
    };
    let arun = discovered(&a);
    let brun = discovered(&b);
    fs::remove_file(a.state_root.join("fail-job-create")).unwrap();
    fs::remove_file(b.state_root.join("fail-job-create")).unwrap();
    let one = a.assert_success(&a.call(&["--project", "sample", "--path", arun.to_str().unwrap()]));
    let two = b.assert_success(&b.call(&["--project", "sample", "--path", brun.to_str().unwrap()]));
    assert_eq!(one["source"], "topic");
    assert_eq!(two["source"], "topic");
    assert_eq!(one["dag"], "growth");
    assert_eq!(a.state()["creates"], 1);
    for name in [
        "source-reference.json",
        "neo-project-run.objective.md",
        "neo-project-run.input.md",
        "source-brief.json",
    ] {
        let rust = fs::read_to_string(arun.join(name))
            .unwrap()
            .replace(arun.to_str().unwrap(), "<RUN>");
        let peer = fs::read_to_string(brun.join(name))
            .unwrap()
            .replace(brun.to_str().unwrap(), "<RUN>");
        assert_eq!(rust, peer, "Recovery file parity: {name}");
    }
}

#[test]
fn foreground_project_run_attaches_without_duplicate_scheduler_or_false_completion() {
    let f = Fixture::new();
    let args = [
        "--project",
        "sample",
        "--path",
        f.run.to_str().unwrap(),
        "--foreground",
    ];
    let result = f.call(&args);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = String::from_utf8_lossy(&result.stdout);
    let mut lines = output.lines();
    let attached: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(attached["foreground"], true);
    assert_eq!(attached["status"], "DRAFT");
    assert_eq!(lines.next(), Some("FOREGROUND_EVENT_JOB_101"));
    assert_eq!(lines.next(), None);
    assert_eq!(f.state()["creates"], 1);
    assert_eq!(
        f.state()["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x.as_str() == Some("job:run"))
            .count(),
        1
    );
    let second = f.call(&args);
    assert!(second.status.success());
    assert_eq!(f.state()["creates"], 1);
    assert_eq!(
        String::from_utf8_lossy(&second.stdout).lines().nth(1),
        Some("FOREGROUND_EVENT_JOB_101")
    );
}

#[test]
fn foreground_failure_preserves_original_binding_and_exit_failure() {
    let f = Fixture::new();
    put(&f.state_root.join("fail-job-run"), "test");
    let args = [
        "--project",
        "sample",
        "--path",
        f.run.to_str().unwrap(),
        "--foreground",
    ];
    let failed = f.call(&args);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("foreground"));
    let binding: Value =
        serde_json::from_slice(&fs::read(f.run.join(".neo-project-run.json")).unwrap()).unwrap();
    assert_eq!(binding["jobId"], "101");
    fs::remove_file(f.state_root.join("fail-job-run")).unwrap();
    let resumed = f.call(&args);
    assert!(resumed.status.success());
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn foreground_completed_job_returns_one_terminal_response_without_reinvoking_relay() {
    let f = Fixture::new();
    f.assert_success(&f.run());
    let state_file = f.state_root.join("state.json");
    let mut state = f.state();
    state["jobs"]["101"]["state"] = json!("COMPLETED");
    put(&state_file, &serde_json::to_string(&state).unwrap());
    let output = f.call(&[
        "--project",
        "sample",
        "--path",
        f.run.to_str().unwrap(),
        "--foreground",
    ]);
    assert!(output.status.success());
    let raw = String::from_utf8_lossy(&output.stdout);
    assert_eq!(raw.lines().count(), 1);
    let completed: Value = serde_json::from_str(raw.trim()).unwrap();
    assert_eq!(completed["status"], "COMPLETED");
    assert_eq!(completed["reused"], true);
    assert_eq!(f.state()["creates"], 1);
    assert_eq!(
        f.state()["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x.as_str() == Some("job:run"))
            .count(),
        1
    );
}

#[test]
fn human_title_and_flag_forms_match_contract_and_preserve_resume() {
    let a = Fixture::new_named("vlog");
    let b = Fixture::new_named("vlog");
    let args_a = [
        "--project=vlog",
        "--path",
        a.run.to_str().unwrap(),
        "--title=加拿大周末随拍",
    ];
    let args_b = [
        "--path",
        b.run.to_str().unwrap(),
        "--project=vlog",
        "--title",
        "加拿大周末随拍",
    ];
    let first = a.assert_success(&a.call(&args_a));
    let second = b.assert_success(&b.call(&args_b));
    assert_eq!(first["status"], second["status"]);
    let title = |f: &Fixture| {
        let state = f.state();
        let args = state["create_args"].as_array().unwrap();
        let i = args
            .iter()
            .position(|v| v.as_str() == Some("--title"))
            .unwrap();
        args[i + 1].as_str().unwrap().to_string()
    };
    assert_eq!(title(&a), "加拿大周末随拍");
    assert_eq!(title(&a), title(&b));
    let old = a.state()["creates"].clone();
    a.assert_success(&a.call(&[
        "--path",
        a.run.to_str().unwrap(),
        "--project=vlog",
        "--title",
        "different on replay",
    ]));
    assert_eq!(a.state()["creates"], old);
}

#[test]
fn coordinator_ids_must_be_numeric_for_new_runs() {
    for mode in ["bad-job-id", "bad-task-id"] {
        let f = Fixture::new();
        put(&f.state_root.join(mode), "invalid response");
        let result = f.run();
        assert!(!result.status.success());
        assert!(!f.run.join(".neo-project-run.json").exists());
        assert_eq!(f.state()["creates"], 1);
        assert_eq!(
            f.state()["calls"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v.as_str() == Some("job:run"))
                .count(),
            0
        );
    }
}

#[test]
fn bound_named_dag_cannot_be_changed_during_resume() {
    let f = Fixture::new();
    put(
        &f.workspace.join("sample/graph-growth.mmd"),
        "flowchart TD\n A[agent:writer]-->B\n",
    );
    put(
        &f.workspace.join("sample/project.run.json"),
        r#"{"schemaVersion":1,"input":{"type":"path","path":{"base":"runs","datedRunDirectory":true}},"graphs":{"growth":"graph-growth.mmd","promotion":"graph.mmd"},"defaultDag":"promotion","versioning":{"mode":"local-git","template":"run-template"}}"#,
    );
    let run = f.call(&[
        "--project",
        "sample",
        "--path",
        f.run.to_str().unwrap(),
        "--dag",
        "growth",
    ]);
    let first = f.assert_success(&run);
    assert_eq!(first["dag"], "growth");
    let rejected = f.call(&[
        "--project",
        "sample",
        "--path",
        f.run.to_str().unwrap(),
        "--dag",
        "promotion",
    ]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("different DAG"));
    assert_eq!(f.state()["creates"], 1);
    let resumed =
        f.assert_success(&f.call(&["--project", "sample", "--path", f.run.to_str().unwrap()]));
    assert_eq!(resumed["jobId"], first["jobId"]);
}

#[test]
fn prepared_url_project_run_reuses_original_private_evidence() {
    let rust = Fixture::new();
    let peer = Fixture::new();
    for f in [&rust, &peer] {
        put(
            &f.workspace.join("sample/project.run.json"),
            r#"{"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true,"preparedPath":true,"preparedPathRequiredFiles":["input/source.json","evidence/input.json"]},"versioning":{"mode":"local-git","template":"run-template"}}"#,
        );
        put(
            &f.run.join("input/source.json"),
            r#"{"schemaVersion":1,"intent":"review"}"#,
        );
        put(&f.run.join("evidence/input.json"), "{}");
    }
    let a = rust.assert_success(&rust.run());
    let b = peer.assert_success(&peer.run());
    assert_eq!(a["status"], b["status"]);
    for file in [
        "source-reference.json",
        "neo-project-run.objective.md",
        "neo-project-run.input.md",
    ] {
        let native = fs::read_to_string(rust.run.join(file))
            .unwrap()
            .replace(rust.run.to_str().unwrap(), "<RUN>");
        let refer = fs::read_to_string(peer.run.join(file))
            .unwrap()
            .replace(peer.run.to_str().unwrap(), "<RUN>");
        assert_eq!(native, refer, "prepared URL Run parity: {file}");
    }
}

#[test]
fn prepared_path_requires_project_declared_real_confined_evidence() {
    for invalid in ["missing", "partial", "symlink", "traversal"] {
        let f = Fixture::new();
        let files = if invalid == "traversal" {
            json!(["../outside.json"])
        } else {
            json!(["input/source.json", "evidence/input.json"])
        };
        let config = json!({"schemaVersion":1,"input":{"type":"url","schemes":["https"],"resumePath":true,"preparedPath":true,"preparedPathRequiredFiles":files}});
        put(
            &f.workspace.join("sample/project.run.json"),
            &config.to_string(),
        );
        if invalid == "partial" || invalid == "symlink" {
            put(&f.run.join("input/source.json"), "{}");
        }
        #[cfg(unix)]
        if invalid == "symlink" {
            let outside = f.workspace.join("outside.json");
            put(&outside, "{}");
            fs::create_dir_all(f.run.join("evidence")).unwrap();
            std::os::unix::fs::symlink(outside, f.run.join("evidence/input.json")).unwrap();
        }
        assert!(
            !f.run().status.success(),
            "accepted invalid evidence {invalid}"
        );
        assert!(!f.run.join(".neo-project-run.json").exists());
    }
}

#[test]
fn declared_dag_supplies_internal_preflight_and_rejects_caller_option() {
    let f = Fixture::new();
    let run_cli = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_neo-rs"));
        cmd.args(["project", "run"])
            .args(args)
            .env("HOME", &f.home)
            .env("NEO_WORKSPACE_CONFIG", &f.config)
            .env("NEO_ROOT", &f.workspace)
            .env("NEO_RELAY_EXECUTABLE", &f.relay)
            .env("RELAY_FIXTURE_ROOT", &f.state_root)
            .current_dir(&f.workspace)
            .output()
            .unwrap()
    };
    let options = ["--project", "sample", "--path", f.run.to_str().unwrap()];
    {
        for invalid in [
            vec!["--preflight=true"],
            vec!["--preflight=false"],
            vec!["--preflight"],
            vec!["--preflight=true", "--preflight=true"],
        ] {
            let mut args = options.to_vec();
            args.extend(invalid);
            let rejected = run_cli(&args);
            assert!(
                !rejected.status.success(),
                "caller preflight option must not create Job"
            );
            assert!(
                String::from_utf8_lossy(&rejected.stderr).contains("unknown project run option")
            );
            assert!(!f.run.join(".neo-project-run.json").exists());
            assert!(!f.state_root.join("state.json").exists());
        }
    }
    let first = f.assert_success(&run_cli(&options));
    assert_eq!(first["status"], "ACTIVE");
    assert_eq!(f.state()["creates"], 1);
    let resumed = f.assert_success(&run_cli(&options));
    assert_eq!(first, resumed);
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn project_run_passes_all_soft_routing_preferences_before_activation() {
    let f = Fixture::new();
    let base = ["--project", "sample", "--path", f.run.to_str().unwrap()];
    let mut bad = base.to_vec();
    bad.push("--prefer-adapter=script");
    assert!(!f.call(&bad).status.success());
    assert!(!f.state_root.join("state.json").exists());
    let mut args = base.to_vec();
    args.extend([
        "--prefer-adapter=codex",
        "--prefer-profile",
        "neo",
        "--prefer-provider=neo-local",
        "--prefer-model",
        "neo",
        "--prefer-reasoning=high",
    ]);
    assert_eq!(f.assert_success(&f.call(&args))["status"], "ACTIVE");
    let state = f.state();
    assert_eq!(
        state["jobs"]["101"]["routingPreferences"],
        json!({"adapter":"codex","profile":"neo","provider":"neo-local","model":"neo","reasoning":"high"})
    );
    assert_eq!(state["calls"][0], "job:create");
    assert_eq!(f.assert_success(&f.call(&args))["jobId"], "101");
    let mut other = base.to_vec();
    other.push("--prefer-profile=zai");
    assert!(!f.call(&other).status.success());
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn agent_coordinator_is_a_run_option_and_resumes_without_repeating_it() {
    let f = Fixture::new();
    let base = ["--project", "sample", "--path", f.run.to_str().unwrap()];
    let mut bad = base.to_vec();
    bad.extend(["--coordinator", "robot"]);
    assert!(!f.call(&bad).status.success());
    let mut agent = base.to_vec();
    agent.extend(["--coordinator", "agent"]);
    let created = f.assert_success(&f.call(&agent));
    let state = f.state();
    let argv = state["create_args"].as_array().unwrap();
    let at = argv.iter().position(|v| v == "--coordinator-engine").expect("engine passed to Relay");
    assert_eq!(argv[at + 1], "agent");
    assert!(state["jobs"]["101"]["task"]["agentGraph"].as_str().unwrap().contains("run[agent:dag-coordinator]"));
    // Resume binds the same Job with or without repeating the option, never with another engine.
    assert_eq!(f.assert_success(&f.call(&base))["jobId"], created["jobId"]);
    assert_eq!(f.assert_success(&f.call(&agent))["jobId"], created["jobId"]);
    let mut code = base.to_vec();
    code.extend(["--coordinator", "code"]);
    assert!(!f.call(&code).status.success());
    assert_eq!(f.state()["creates"], 1);
}

#[test]
fn no_review_unversioned_run_omits_optional_git_target_without_using_parent() {
    let f=Fixture::new();
    put(&f.workspace.join("sample/project.run.json"),
        r#"{"schemaVersion":1,"input":{"type":"path","path":{"base":"runs","datedRunDirectory":true}},"reviewEnabled":false}"#);
    let args=["--project","sample","--path",f.run.to_str().unwrap(),"--no-review"];
    let created=f.assert_success(&f.call(&args));
    assert_eq!(created["status"],"ACTIVE");
    assert!(!f.run.join(".git").exists());
    let state=f.state();
    let flags=state["create_args"].as_array().unwrap();
    assert!(!flags.iter().any(|v|v=="--coordinator-review-target"));
    assert!(!flags.iter().any(|v|v=="--coordinator-initial-head-sha"));
    let binding:Value=serde_json::from_slice(&fs::read(f.run.join(".neo-project-run.json")).unwrap()).unwrap();
    assert!(binding.get("reviewTarget").is_none());
    assert!(binding.get("initialHeadSha").is_none());
    assert!(state["jobs"]["101"]["projectRun"]["reviewTarget"].is_null());
    assert_eq!(f.assert_success(&f.call(&args))["jobId"],created["jobId"]);
    let attempted=f.call(&["--project","sample","--path",f.run.to_str().unwrap(),"--review"]);
    assert!(!attempted.status.success());
}
