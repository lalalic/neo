use neo_models::{
    delegation::{validate_control, Delegator, Receipt},
    local_codex::ThreadRunner,
    orchestrator::{parse_envelope, Orchestrator},
    store::{self, Store},
    Result,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

const THREAD: &str = "01a2620a-a08c-74e3-9bde-375fcd1e0999";
struct Proposal {
    reply: String,
}
impl ThreadRunner for Proposal {
    fn available(&self) -> bool {
        true
    }
    fn run(
        &self,
        _: &str,
        _: Option<&str>,
        _: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        started(THREAD)?;
        Ok(self.reply.clone())
    }
}
#[derive(Default)]
struct Fixture {
    called: Mutex<Vec<(String, String)>>,
}
impl Delegator for Fixture {
    fn dispatch(&self, request_id: &str, message: &str, control: &Value) -> Result<Receipt> {
        validate_control(control)?;
        self.called
            .lock()
            .unwrap()
            .push((request_id.to_owned(), message.to_owned()));
        Ok(Receipt {
            text: "Agents Relay accepted verified Job #777; not completed".into(),
            job_id: Some("777".into()),
        })
    }
}
fn proposal(route: &str, repo: Value) -> String {
    json!({"schema":"neo.orchestrator.reply.v1",
        "message":{"text":"checking delegation","level":"info","needs":"none","jobId":null},
        "control":{"type":"delegate","route":route,"repository":repo,"objective":if route.starts_with("relay_") {json!("Implement the confirmed feature; verify the result.")} else {Value::Null}}})
    .to_string()
}
#[test]
fn typed_control_requires_canonical_schema() {
    assert!(parse_envelope(&proposal("relay_development", json!("neox"))).is_ok());
    assert!(parse_envelope(&proposal("relay_mission", json!("neox"))).is_ok());
    assert!(parse_envelope(&proposal("relay_development", Value::Null)).is_err());
    assert!(parse_envelope(&proposal("webhelm_research", Value::Null)).is_ok());
    assert!(parse_envelope(&proposal("webhelm_hotfix", Value::Null)).is_ok());
    assert!(parse_envelope(&proposal("relay_development", json!("../../etc"))).is_err());
    assert!(parse_envelope(&proposal("webhelm_hotfix", json!("neo"))).is_err());
    assert!(parse_envelope(
        &json!({"schema":"neo.orchestrator.reply.v1",
        "message":{"text":"bad","level":"info","needs":"none","jobId":null},
        "control":{"type":"execute","route":"relay_development","repository":"neox"}})
        .to_string()
    )
    .is_err());
}
#[test]
fn verified_relay_receipt_overrides_model_claim_and_is_idempotent_after_ack() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let fake = Arc::new(Fixture::default());
    let runner = Arc::new(Proposal {
        reply: proposal("relay_development", json!("neox")),
    });
    let o =
        Orchestrator::open_local_with_delegator(store.clone(), runner, None, Some(fake.clone()))
            .unwrap();
    let msg =
        json!({"requestId":"mobile-dev-7788","text":"/dev 实现聊天任务派发","source":"neo_mobile"});
    o.submit(&msg).unwrap();
    assert!(o.process_one().unwrap());
    let queued = o.pending(Some("mobile-dev-7788")).unwrap();
    assert_eq!(queued["pending"][0]["status"], "processing");
    assert_eq!(
        fake.called.lock().unwrap().len(),
        0,
        "Codex must not block waiting for WebHelm/Relay"
    );
    assert!(o.dispatch_one().unwrap());
    let status = o.pending(Some("mobile-dev-7788")).unwrap();
    assert_eq!(status["pending"][0]["message"]["jobId"], "777");
    assert_eq!(status["pending"][0]["status"], "completed");
    assert_eq!(fake.called.lock().unwrap().len(), 1);
    let persisted = store::read(&dir.path().join("orchestrator/state.json"))
        .unwrap()
        .unwrap();
    assert_eq!(
        persisted["requests"]["mobile-dev-7788"]["delegation"]["state"],
        "submitted"
    );
    assert_eq!(
        persisted["requests"]["mobile-dev-7788"]["delegation"]["receipt"]["jobId"],
        "777"
    );
    let delivery = status["pending"][0]["deliveryId"].as_str().unwrap();
    o.ack(delivery).unwrap();
    let acked = store::read(&dir.path().join("orchestrator/state.json"))
        .unwrap()
        .unwrap();
    assert!(
        acked["requests"]["mobile-dev-7788"]["delegation"]["control"]
            .get("objective")
            .is_none()
    );
    o.submit(&msg).unwrap();
    assert!(!o.process_one().unwrap());
    assert_eq!(fake.called.lock().unwrap().len(), 1);
}
#[test]
fn unconfigured_adapter_never_invents_job() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(Proposal {
        reply: proposal("webhelm_research", Value::Null),
    });
    let o = Orchestrator::open_local(store.clone(), runner, None).unwrap();
    o.submit(&json!({"requestId":"research-11111","text":"/research X"}))
        .unwrap();
    assert!(o.process_one().unwrap());
    assert!(o.dispatch_one().unwrap());
    let r = o.pending(Some("research-11111")).unwrap();
    assert_eq!(r["pending"][0]["message"]["jobId"], Value::Null);
    assert_eq!(r["pending"][0]["message"]["level"], "attention");
    assert_eq!(r["pending"][0]["status"], "completed");
    let state = store::read(&dir.path().join("orchestrator/state.json"))
        .unwrap()
        .unwrap();
    assert_eq!(
        state["requests"]["research-11111"]["delegation"]["state"],
        "unverified"
    );
}

#[test]
fn interrupted_external_attempt_is_reconciled_without_replaying_provider_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let fake = Arc::new(Fixture::default());
    let runner = Arc::new(Proposal {
        reply: proposal("webhelm_research", Value::Null),
    });
    let first = Orchestrator::open_local_with_delegator(
        store.clone(),
        runner.clone(),
        None,
        Some(fake.clone()),
    )
    .unwrap();
    first
        .submit(&json!({"requestId":"crash_after_submit","text":"/research 核查 Swift"}))
        .unwrap();
    assert!(first.process_one().unwrap());
    drop(first);
    let path = dir.path().join("orchestrator/state.json");
    let mut state = store::read(&path).unwrap().unwrap();
    state["requests"]["crash_after_submit"]["delegation"]["state"] = json!("attempted");
    store::write(&path, &state).unwrap();
    let next =
        Orchestrator::open_local_with_delegator(store.clone(), runner, None, Some(fake.clone()))
            .unwrap();
    assert!(!next.dispatch_one().unwrap());
    assert_eq!(fake.called.lock().unwrap().len(), 0);
    let pending = next.pending(Some("crash_after_submit")).unwrap();
    assert_eq!(pending["pending"][0]["status"], "completed");
    assert_eq!(pending["pending"][0]["message"]["level"], "attention");
    assert!(pending["pending"][0]["message"]["jobId"].is_null());
    assert!(next
        .events_after(0)
        .unwrap()
        .iter()
        .any(|e| e["status"] == "completed"));
}
#[test]
fn ready_delegation_recovers_after_restart_and_executes_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let fake = Arc::new(Fixture::default());
    let runner = Arc::new(Proposal {
        reply: proposal("relay_development", json!("neox")),
    });
    let first = Orchestrator::open_local_with_delegator(
        store.clone(),
        runner.clone(),
        None,
        Some(fake.clone()),
    )
    .unwrap();
    first
        .submit(&json!({"requestId":"ready_restart_relay","text":"/dev 实现可靠聊天"}))
        .unwrap();
    assert!(first.process_one().unwrap());
    drop(first);
    let second =
        Orchestrator::open_local_with_delegator(store, runner, None, Some(fake.clone())).unwrap();
    assert!(second.dispatch_one().unwrap());
    assert!(!second.dispatch_one().unwrap());
    assert_eq!(fake.called.lock().unwrap().len(), 1);
    assert_eq!(
        second.pending(Some("ready_restart_relay")).unwrap()["pending"][0]["message"]["jobId"],
        "777"
    );
}
