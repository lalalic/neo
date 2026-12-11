//! Read-only native APNs source provenance, including already ACKed replies.
//! No real device registration or notification delivery occurs in this test.
use neo_models::{
    local_codex::ThreadRunner,
    orchestrator::Orchestrator,
    store::{self, Store},
    Result,
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

struct Offline;
impl ThreadRunner for Offline {
    fn available(&self) -> bool {
        true
    }
    fn run(
        &self,
        _: &str,
        _: Option<&str>,
        _: &[PathBuf],
        _: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        Err("offline intentionally; do not process requests".into())
    }
}
#[test]
fn only_accepted_apns_mobile_requests_appear_after_ack_and_reboot() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path().to_path_buf()).unwrap();
    let o = Orchestrator::open_local(store.clone(), Arc::new(Offline), None).unwrap();
    for (id, source) in [
        ("firstMobileAPNs", "neo_mobile"),
        ("secondNoAPNs", "neo_mobile"),
        ("privateSpriteAPNs", "sprite"),
        ("invalidAPNs", "neo_mobile"),
    ] {
        o.submit(&json!({"requestId":id,"source":source,"text":"test only"}))
            .unwrap();
    }
    drop(o);
    let path = temp.path().join("orchestrator/state.json");
    let mut state = store::read(&path).unwrap().unwrap();
    for (id, receipt) in [
        ("firstMobileAPNs", "acbd1234567890ef"),
        ("privateSpriteAPNs", "fedcba0987654321"),
        ("invalidAPNs", "not-valid"),
    ] {
        state["requests"][id]["notification"] = json!({"status":"delivered","deliveryId":receipt});
    }
    state["requests"]["firstMobileAPNs"]["ack"] = json!(true);
    store::write(&path, &state).unwrap();
    let resumed = Orchestrator::open_local(store, Arc::new(Offline), None).unwrap();
    let result = resumed.mobile_apns_request_ids().unwrap();
    assert_eq!(result["requestIds"], json!(["firstMobileAPNs"]));
    assert_eq!(
        result.as_object().unwrap().len(),
        1,
        "no message content or APNs token escapes"
    );
    assert!(
        result.to_string().len() < 150,
        "the response exposes only request IDs"
    );
}
