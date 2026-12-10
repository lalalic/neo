//! Durable local Codex Orchestrator restart/ACK tests. The WebHelm reply
//! event protocol is tested separately by the generic Model Gateway tests.
use neo_models::{
    local_codex::ThreadRunner,
    orchestrator::{parse_envelope, Notifier, NotifyOutcome, Orchestrator},
    store::{self, Store},
    Result,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

const LOCAL_THREAD: &str = "01a2620a-a08c-74e3-9bde-375fcd1e0999";
struct Interrupted;
impl ThreadRunner for Interrupted {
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
        started(LOCAL_THREAD)?;
        Err("fixture Codex process disconnected after start".into())
    }
}
struct Reply;
impl ThreadRunner for Reply {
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
        started(LOCAL_THREAD)?;
        Ok(json!({"schema":"neo.orchestrator.reply.v1","message":{"text":"Native Codex reply","level":"info","needs":"none","jobId":null},"control":null}).to_string())
    }
}
struct Notice(Mutex<Vec<Value>>);
impl Notifier for Notice {
    fn send(&self, _: &str, payload: &Value) -> Result<NotifyOutcome> {
        self.0.lock().unwrap().push(payload.clone());
        Ok(NotifyOutcome::Accepted("fixture_notification".into()))
    }
}
fn fixture() -> (tempfile::TempDir, Store, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let store = Store::open(d.path().to_path_buf()).unwrap();
    let path = d.path().join("orchestrator/state.json");
    (d, store, path)
}
#[test]
fn uncertain_native_turn_survives_restart_and_is_never_replayed() {
    let (_d, store, path) = fixture();
    let o = Orchestrator::open_local(store.clone(), Arc::new(Interrupted), None).unwrap();
    o.submit(&json!({"requestId":"interrupted_request","text":"first"}))
        .unwrap();
    assert!(o.process_one().unwrap());
    assert_eq!(o.health()["uncertain"], 1);
    assert!(!o.process_one().unwrap());
    drop(o);
    let fresh = Orchestrator::open_local(store, Arc::new(Interrupted), None).unwrap();
    assert!(!fresh.process_one().unwrap());
    assert_eq!(fresh.health()["uncertain"], 1);
    let state = store::read(&path).unwrap().unwrap();
    assert_eq!(
        state["requests"]["interrupted_request"]["status"],
        "uncertain"
    );
    assert_eq!(state["localCodexThreadId"], LOCAL_THREAD);
}
#[test]
fn archived_webhelm_project_mapping_is_not_used_by_local_codex() {
    let (_d, store, path) = fixture();
    let o = Orchestrator::open_local(store.clone(), Arc::new(Reply), None).unwrap();
    drop(o);
    let mut state = store::read(&path).unwrap().unwrap();
    state["codexThreadId"] = json!("11234567-89ab-4def-8123-456789abcdef");
    state["projectId"] = json!("g-p-archived");
    state["threadId"] = json!("archived_webhelm_thread");
    state["pendingHandoff"] = json!({"historical":true});
    store::write(&path, &state).unwrap();
    let fresh = Orchestrator::open_local(store, Arc::new(Reply), None).unwrap();
    fresh
        .submit(&json!({"requestId":"new_native_request","text":"new","source":"sprite"}))
        .unwrap();
    assert!(fresh.process_one().unwrap());
    let data = store::read(&path).unwrap().unwrap();
    assert_eq!(
        data["requests"]["new_native_request"]["status"],
        "completed"
    );
    assert_eq!(data["localCodexThreadId"], LOCAL_THREAD);
    assert_eq!(data["threadId"], "archived_webhelm_thread");
    assert_eq!(data["projectId"], "g-p-archived");
}
#[test]
fn ack_retains_attention_notification_until_delivery() {
    let (_d, store, path) = fixture();
    let o = Orchestrator::open_local(store.clone(), Arc::new(Reply), None).unwrap();
    o.submit(&json!({"requestId":"attention_request","text":"private text"}))
        .unwrap();
    drop(o);
    let mut state = store::read(&path).unwrap().unwrap();
    let row = &mut state["requests"]["attention_request"];
    let delivery = row["deliveryId"].as_str().unwrap().to_owned();
    row["status"] = json!("completed");
    row["message"] = json!({"text":"attention","level":"attention","needs":"phone","jobId":null});
    row["notification"] = json!({"status":"pending","attempts":0,"nextAttemptAt":0,"payload":{"kind":"blocked","title":"Orchestrator report","body":"attention"}});
    store::write(&path, &state).unwrap();
    let notifier = Arc::new(Notice(Mutex::new(vec![])));
    let recovered =
        Orchestrator::open_local(store, Arc::new(Reply), Some(notifier.clone())).unwrap();
    recovered.ack(&delivery).unwrap();
    assert!(recovered.flush_one().unwrap());
    assert!(!recovered.flush_one().unwrap());
    assert_eq!(notifier.0.lock().unwrap().len(), 1);
    let state = store::read(&path).unwrap().unwrap();
    let row = &state["requests"]["attention_request"];
    assert!(row.get("text").is_none() && row.get("message").is_none());
    assert_eq!(row["notification"]["status"], "delivered");
}
#[test]
fn invalid_native_envelope_rejected_even_without_reply_bus() {
    assert!(parse_envelope(r#"{"schema":"neo.orchestrator.reply.v1","message":{"text":"bad","level":"info","needs":"arbitrary"}}"#).is_err());
    assert!(parse_envelope(r#"{"schema":"neo.orchestrator.reply.v1","message":{"text":"bad","level":"info","extra":true}}"#).is_err());
    assert!(parse_envelope(
        &json!({"schema":"neo.orchestrator.reply.v1","control":{"action":"replace-thread-id"}})
            .to_string()
    )
    .is_err());
}
#[test]
fn native_turn_does_not_require_events_bus_reply_events() {
    let (_d, store, _path) = fixture();
    let o = Orchestrator::open_local(store.clone(), Arc::new(Reply), None).unwrap();
    o.submit(&json!({"requestId":"native_turn_12345","text":"hello","source":"sprite"}))
        .unwrap();
    assert!(o.process_one().unwrap());
    assert_eq!(o.health()["mapping"], "local_codex");
    let statuses: Vec<_> = o
        .events_after(0)
        .unwrap()
        .iter()
        .map(|v| v["status"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(statuses, vec!["queued", "processing", "completed"]);
    assert!(o
        .events_after(0)
        .unwrap()
        .iter()
        .all(|e| e.get("type").is_none()));
    // There is no WebHelm `/v1` response identity or Events Bus publisher
    // involved in an Orchestrator turn.
    assert!(store.transaction().unwrap().responses().unwrap().is_empty());
    let own = o.pending(Some("native_turn_12345")).unwrap();
    assert_eq!(own["pending"][0]["message"]["text"], "Native Codex reply");
}
