use neo_models::{
    local_codex::ThreadRunner,
    orchestrator::Orchestrator,
    store::{self, Store},
    Result,
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

const ID: &str = "01a2620a-a08c-74e3-9bde-375fcd1e0999";

#[derive(Default)]
struct LocalFixture {
    resumes: Mutex<Vec<Option<String>>>,
    prompts: Mutex<Vec<String>>,
    fail_after_start: bool,
}
impl ThreadRunner for LocalFixture {
    fn available(&self) -> bool {
        true
    }
    fn run(
        &self,
        prompt: &str,
        thread: Option<&str>,
        files: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        assert!(prompt.contains("Input channel: "));
        self.prompts.lock().unwrap().push(prompt.to_owned());
        assert!(files.is_empty());
        self.resumes.lock().unwrap().push(thread.map(str::to_owned));
        started(ID)?;
        if self.fail_after_start {
            return Err("connection interrupted after run started".into());
        }
        Ok(json!({"schema":"neo.orchestrator.reply.v1",
            "message":{"text":"Local Codex answer", "level":"info", "needs":"none", "jobId":null},
            "control":null})
        .to_string())
    }
}

#[test]
fn two_turns_resume_same_local_codex_thread_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(LocalFixture::default());
    let first = Orchestrator::open_local(store.clone(), runner.clone(), None).unwrap();
    assert_eq!(first.health()["ready"], true);
    assert_eq!(first.health()["mapping"], "local_codex");
    first
        .submit(&json!({"requestId":"z_sprite_first_1234","text":"hello","source":"sprite"}))
        .unwrap();
    assert!(first.process_one().unwrap());
    // Default Neo Mobile feed excludes Sprite replies, preventing mobile ACK races.
    assert_eq!(
        first.pending(None).unwrap()["pending"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let pending = first.pending(Some("z_sprite_first_1234")).unwrap();
    assert_eq!(pending["accepted"], true);
    assert_eq!(pending["pending"][0]["status"], "completed");
    assert_eq!(
        pending["pending"][0]["message"]["text"],
        "Local Codex answer"
    );
    drop(first);
    let next = Orchestrator::open_local(store, runner.clone(), None).unwrap();
    next.submit(&json!({"requestId":"a_mobile_second_4567","text":"next"}))
        .unwrap();
    assert!(next.process_one().unwrap());
    assert_eq!(*runner.resumes.lock().unwrap(), vec![None, Some(ID.into())]);
    let prompts = runner.prompts.lock().unwrap();
    assert!(prompts[0].contains("Input channel: sprite"));
    assert!(prompts[1].contains("Input channel: neo_mobile"));
    assert_eq!(next.health()["completed"], serde_json::Value::Null); // completed count is not a queue metric
}

#[test]
fn uncertain_local_turn_is_never_replayed_even_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(LocalFixture {
        fail_after_start: true,
        ..Default::default()
    });
    let first = Orchestrator::open_local(store.clone(), runner.clone(), None).unwrap();
    first
        .submit(&json!({"requestId":"sprite_uncertain_1234","text":"do action"}))
        .unwrap();
    assert!(first.process_one().unwrap());
    assert_eq!(first.health()["uncertain"], 1);
    assert!(!first.process_one().unwrap());
    drop(first);
    let second = Orchestrator::open_local(store, runner.clone(), None).unwrap();
    assert!(!second.process_one().unwrap());
    assert_eq!(runner.resumes.lock().unwrap().len(), 1);
    let state = store::read(&dir.path().join("orchestrator/state.json"))
        .unwrap()
        .unwrap();
    assert_eq!(state["localCodexThreadId"], ID);
}

#[test]
fn mixed_sprite_and_mobile_inputs_are_fifo_independent_of_request_id_sort_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(LocalFixture::default());
    let orchestrator = Orchestrator::open_local(store, runner.clone(), None).unwrap();
    orchestrator
        .submit(
            &json!({"requestId":"z_sprite_first_f1","text":"First, from sprite","source":"sprite"}),
        )
        .unwrap();
    orchestrator
        .submit(&json!({"requestId":"a_phone_second_f2","text":"Second, from phone"}))
        .unwrap();
    assert!(orchestrator.process_one().unwrap());
    assert!(orchestrator.process_one().unwrap());
    assert!(!orchestrator.process_one().unwrap());
    let prompts = runner.prompts.lock().unwrap();
    assert!(prompts[0].contains("First, from sprite"));
    assert!(prompts[1].contains("Second, from phone"));
    assert_eq!(*runner.resumes.lock().unwrap(), vec![None, Some(ID.into())]);
}

#[test]
fn sprite_replies_are_private_to_mac_delivery_but_sse_ids_remain_contiguous_for_mobile() {
    use neo_models::orchestrator::event_for_audience;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(LocalFixture::default());
    let o = Orchestrator::open_local(store, runner, None).unwrap();
    o.submit(&json!({"requestId":"z_sprite_reply_1111","text":"hello","source":"sprite"}))
        .unwrap();
    o.submit(&json!({"requestId":"a_mobile_reply_2222","text":"hello"}))
        .unwrap();
    assert!(o.process_one().unwrap());
    assert!(o.process_one().unwrap());
    let mobile = o.pending(None).unwrap();
    assert_eq!(mobile["pending"].as_array().unwrap().len(), 1);
    assert_eq!(mobile["pending"][0]["requestId"], "a_mobile_reply_2222");
    let observer = o.pending_for(None, true).unwrap();
    assert_eq!(observer["pending"].as_array().unwrap().len(), 2);
    assert!(observer["pending"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["message"].is_null()));
    let mac = o.pending(Some("z_sprite_reply_1111")).unwrap();
    assert_eq!(mac["accepted"], true);
    assert_eq!(mac["pending"][0]["message"]["text"], "Local Codex answer");
    let events = o.events_after(0).unwrap();
    assert_eq!(events.len(), 6);
    let mut previous = 0;
    let mut sprite_terminal_seen = false;
    for original in &events {
        let index = original["id"].as_u64().unwrap();
        assert_eq!(index, previous + 1);
        previous = index;
        let mobile_event = event_for_audience(original, false);
        let sprite_event = event_for_audience(original, true);
        assert_eq!(mobile_event["id"], original["id"]);
        assert_eq!(sprite_event["id"], original["id"]);
        assert!(
            sprite_event.get("text").is_none(),
            "Sprite only receives gesture state"
        );
        if original["source"] == "sprite" {
            assert_eq!(mobile_event["status"], "queued");
            assert!(mobile_event.get("deliveryId").is_none());
            assert!(mobile_event.get("text").is_none());
            if original["status"] == "completed" {
                sprite_terminal_seen = true;
            }
        } else if original["status"] == "completed" {
            assert_eq!(mobile_event["status"], "completed");
            assert!(mobile_event["text"].is_string());
        }
    }
    assert!(sprite_terminal_seen);
}

#[test]
fn retires_unmaterialized_prewarm_id_without_deleting_prior_mobile_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().to_path_buf()).unwrap();
    let runner = Arc::new(LocalFixture::default());
    let first = Orchestrator::open_local(store.clone(), runner.clone(), None).unwrap();
    let path = dir.path().join("orchestrator/state.json");
    drop(first);
    let mut state = store::read(&path).unwrap().unwrap();
    state["localCodexThreadId"] = json!(ID);
    // Legacy completed messages may exist before the new Codex backend, but
    // have never used or established this local Codex thread.
    state["requests"]["old_mobile_reply_1234"] = json!({
        "requestId":"old_mobile_reply_1234", "text":"earlier work",
        "status":"completed","ack":true,
        "message":{"text":"saved response","level":"info","needs":"none","jobId":null}
    });
    store::write(&path, &state).unwrap();
    let next = Orchestrator::open_local(store, runner, None).unwrap();
    let durable = store::read(&path).unwrap().unwrap();
    assert!(durable["localCodexThreadId"].is_null());
    assert_eq!(
        durable["requests"]["old_mobile_reply_1234"]["message"]["text"],
        "saved response"
    );
    assert_eq!(
        next.pending(None).unwrap()["pending"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
