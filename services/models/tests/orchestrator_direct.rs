use neo_models::{
    local_codex::ThreadRunner,
    orchestrator::{parse_envelope, Orchestrator},
    store::{self, Store},
    Result,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
const THREAD: &str = "01a2620a-a08c-74e3-9bde-375fcd1e0999";
#[derive(Default)]
struct Runner(AtomicUsize);
impl ThreadRunner for Runner {
    fn available(&self) -> bool {
        true
    }
    fn run(
        &self,
        prompt: &str,
        _: Option<&str>,
        _: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        assert!(prompt.contains("Request ID (correlation only):"));
        self.0.fetch_add(1, Ordering::SeqCst);
        started(THREAD)?;
        Ok(json!({"schema":"neo.orchestrator.reply.v1","message":{"text":"Verified Job #777","level":"info","needs":"none","jobId":"777"},"control":null}).to_string())
    }
}
#[test]
fn direct_reply_is_delivered_without_dispatch_and_deduped() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::open(d.path().to_path_buf()).unwrap();
    let runner = Arc::new(Runner::default());
    let o = Orchestrator::open_local(store.clone(), runner.clone(), None).unwrap();
    let request = json!({"requestId":"direct_job_777","text":"create test job"});
    o.submit(&request).unwrap();
    assert!(o.process_one().unwrap());
    let pending = o.pending(Some("direct_job_777")).unwrap();
    let row = &pending["pending"][0];
    assert_eq!(row["status"], "completed");
    assert_eq!(row["message"]["jobId"], "777");
    o.ack(row["deliveryId"].as_str().unwrap()).unwrap();
    drop(o);
    let o = Orchestrator::open_local(store, runner.clone(), None).unwrap();
    o.submit(&request).unwrap();
    assert!(!o.process_one().unwrap());
    assert_eq!(runner.0.load(Ordering::SeqCst), 1);
}
#[test]
fn legacy_ready_and_attempted_are_retired_and_submitted_preserved() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::open(d.path().to_path_buf()).unwrap();
    let runner = Arc::new(Runner::default());
    let o = Orchestrator::open_local(store.clone(), runner.clone(), None).unwrap();
    for name in ["ready", "attempted", "submitted"] {
        o.submit(&json!({"requestId":format!("legacy_{name}"),"text":"old request"}))
            .unwrap();
    }
    drop(o);
    let path = d.path().join("orchestrator/state.json");
    let mut state = store::read(&path).unwrap().unwrap();
    for name in ["ready", "attempted", "submitted"] {
        let r = &mut state["requests"][format!("legacy_{name}")];
        r["status"] = json!("processing");
        r["delegation"] = json!({"state":name,"receipt":{"text":"existing Job #123","level":"info","needs":"none","jobId":"123"}});
    }
    store::write(&path, &state).unwrap();
    let o = Orchestrator::open_local(store, runner.clone(), None).unwrap();
    assert!(!o.process_one().unwrap());
    assert_eq!(runner.0.load(Ordering::SeqCst), 0);
    for name in ["ready", "attempted", "submitted"] {
        let p = o.pending(Some(&format!("legacy_{name}"))).unwrap();
        let r = &p["pending"][0];
        assert_eq!(r["status"], "completed");
        if name == "submitted" {
            assert_eq!(r["message"]["jobId"], "123")
        } else {
            assert_eq!(r["message"]["jobId"], Value::Null);
            assert_eq!(r["message"]["level"], "attention");
        }
    }
}
#[test]
fn old_control_and_invalid_ids_are_rejected() {
    let mut e = json!({"schema":"neo.orchestrator.reply.v1","message":{"text":"ok","level":"info","needs":"none","jobId":"777"},"control":null});
    assert!(parse_envelope(&e.to_string()).is_ok());
    e["control"] = json!({"type":"delegate","route":"relay_development"});
    assert!(parse_envelope(&e.to_string()).is_err());
    e["control"] = Value::Null;
    e["message"]["jobId"] = json!("fake-777");
    assert!(parse_envelope(&e.to_string()).is_err());
}
