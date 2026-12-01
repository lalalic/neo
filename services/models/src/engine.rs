use crate::{
    input, key, now_ms, reply::{expire_if_idle, REPLY_IDLE_TIMEOUT},
    store::{codex_id, Store},
    webhelm::Transport,
    Result,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
#[derive(Clone)]
pub struct Engine {
    pub store: Store,
    transport: Arc<dyn Transport>,
    creating: Arc<Mutex<HashSet<String>>>,
}
pub struct Admission {
    pub id: String,
    pub initial: Value,
}
struct Work {
    sid: String,
    id: String,
    latest: Value,
    thread: Option<String>,
    project: Option<String>,
    enforcement: Option<String>,
    thinking: Option<String>,
    attachments: Vec<PathBuf>,
}
#[derive(Clone, Copy)]
struct WaitPolicy {
    idle: Duration,
    observe: Duration,
    heartbeat: Duration,
    poll: Duration,
}
impl WaitPolicy {
    fn production() -> Self {
        Self {
            idle: REPLY_IDLE_TIMEOUT,
            observe: Duration::from_secs(120),
            heartbeat: Duration::from_secs(30),
            poll: Duration::from_millis(350),
        }
    }
}
impl Engine {
    pub fn new(store: Store, transport: Arc<dyn Transport>) -> Self {
        Self {
            store,
            transport,
            creating: Arc::new(Mutex::new(HashSet::new())),
        }
    }
    pub fn start(
        &self,
        body: Value,
        header: Option<&str>,
        attachments: Vec<PathBuf>,
    ) -> Result<Admission> {
        if attachments.len() > 4 || attachments.iter().any(|p| !p.is_absolute()) {
            return Err("invalid verified attachment paths".into());
        }
        let messages = input::messages(&body)?;
        let latest = messages
            .iter()
            .rev()
            .find(|m| m["role"] == "user")
            .cloned()
            .ok_or("a new user message is required for ChatGPT delivery")?;
        let hint = body["metadata"]["session_id"].as_str();
        let declared = body["metadata"]["codex_thread_id"].as_str();
        if let (Some(a), Some(b)) = (header, declared) {
            if a != b {
                return Err("Codex Thread ID conflicts with request metadata".into());
            }
        }
        let owner = header.or(declared);
        if owner.is_some_and(|s| !codex_id(s)) {
            return Err("invalid Codex Thread ID".into());
        }
        let raw_id = body["input"]
            .as_array()
            .and_then(|a| a.iter().rev().find(|v| v["role"] == "user"))
            .and_then(|v| v["id"].as_str())
            .filter(|s| {
                (8..=128).contains(&s.len())
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            });
        let enforcement = match body.get("enforcement_context") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            _ => return Err("invalid enforcement_context".into()),
        };
        // The provider may omit effort; only explicitly supported values are forwarded.
        let thinking = body
            .pointer("/reasoning/effort")
            .or_else(|| body.get("reasoning_effort"))
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "low" | "medium" | "high" | "xhigh" | "minimal" | "none"))
            .map(|s| {
                match s {
                    "xhigh" => "extra high",
                    "minimal" | "none" | "low" => "instant",
                    x => x,
                }
                .to_owned()
            });
        // Validate enforcement before reserving a process-local turn.
        let id = format!("resp_{}", key()?);
        input::prompt(&id, &latest, &[], enforcement.as_deref())?;
        // Serialize only the initial mapping establishment, never known-thread turns.
        // WebHelm owns browser leases, submission safety and thread concurrency.
        let mut creating = self.creating.lock().map_err(|_| "mapping lock poisoned")?;
        let tx = self.store.transaction()?;
        let session = match tx.resolve(body["previous_response_id"].as_str(), hint, owner)? {
            Some(s) => s,
            None => tx.create(hint, owner)?,
        };
        let sid = session["id"]
            .as_str()
            .ok_or("invalid session ID")?
            .to_owned();
        let needs_mapping = session["threadId"].is_null();
        // An exact user item is the same turn, including terminal failures.
        // A distinct user turn is never blocked by an old response failure.
        if let Some(item) = raw_id {
            if let Some(mut r) = tx.response_for_item(&sid, item)? {
                if needs_mapping && r["status"] == "completed" {
                    r["status"] = json!("in_progress");
                    r["output"][0]["status"] = json!("in_progress");
                }
                return Ok(Admission {
                    id: r["id"].as_str().ok_or("invalid response ID")?.to_owned(),
                    initial: r,
                });
            }
        }
        if needs_mapping && creating.contains(&sid) {
            return Err(
                "initial ChatGPT thread mapping is being established; retry after receipt".into(),
            );
        }
        if needs_mapping && !attachments.is_empty() {
            return Err("verified attachment delivery requires an existing ChatGPT thread".into());
        }
        let input_preview: String = latest["text"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(96)
            .collect();
        let response = json!({"mvpRun":body["_neoMvpRun"],"inputPreview":if body["_neoMvpRun"].is_string(){Some(input_preview)}else{None},"id":id,"object":"response","model":"neo","created_at":now_ms()/1000,"status":"in_progress","output":[],"sessionId":sid,"userItemId":raw_id,"requiresThreadMapping":needs_mapping,"usage":null,"metadata":body["metadata"]});
        let work = Work {
            sid: sid.clone(),
            id: id.clone(),
            latest,
            thread: session["threadId"].as_str().map(str::to_owned),
            project: session["projectId"].as_str().map(str::to_owned),
            enforcement,
            thinking,
            attachments,
        };
        tx.put_response(&response)?;
        if needs_mapping {
            creating.insert(sid.clone());
        }
        drop(tx);
        drop(creating);
        let engine = self.clone();
        let error_id = id.clone();
        let error_sid = sid.clone();
        if let Err(e) = thread::Builder::new()
            .name(format!("model-{}", &id[5..13]))
            .spawn(move || {
                if let Err(e) = engine.execute(&work) {
                    let _ = engine.fail(&work.sid, &work.id, &e);
                }
                if needs_mapping {
                    if let Ok(mut c) = engine.creating.lock() {
                        c.remove(&work.sid);
                    }
                }
            })
        {
            self.fail(&error_sid, &error_id, &e.to_string())?;
            if needs_mapping {
                self.creating
                    .lock()
                    .map_err(|_| "mapping lock poisoned")?
                    .remove(&error_sid);
            }
            return Err("cannot start native model worker".into());
        }
        Ok(Admission {
            id,
            initial: response,
        })
    }
    fn execute(&self, w: &Work) -> Result<()> {
        let files = input::materialize_latest(
            &w.latest,
            &self.store.base.join("attachments").join(&w.sid),
        )?;
        let (prompt, enforcement) =
            input::prompt(&w.id, &w.latest, &files, w.enforcement.as_deref())?;
        let all = files
            .into_iter()
            .chain(w.attachments.iter().cloned())
            .collect::<Vec<_>>();
        let submission = self.transport.submit(
            w.thread.as_deref(),
            w.project.as_deref(),
            &prompt,
            &enforcement,
            &all,
            &w.id,
            w.thinking.as_deref(),
        )?;
        if w.thread.is_none() {
            let tx = self.store.transaction()?;
            let mut mapping = tx.session(&w.sid)?.ok_or("thread mapping vanished")?;
            let r = submission.receipt();
            if !mapping["threadId"].is_null() {
                return Err("initial ChatGPT thread mapping changed during submission".into());
            }
            mapping["threadId"] = r["thread_id"].clone();
            mapping["threadUrl"] = r["thread_url"].clone();
            mapping["projectId"] = r["project_id"].clone();
            if mapping["threadId"].as_str().is_none() {
                return Err("missing verified thread receipt".into());
            }
            tx.put_session(&mapping)?;
        }
        self.await_terminal(&w.id, submission.as_ref(), WaitPolicy::production())
    }

    /// Expire atomically with reply acceptance. A reply arriving just before
    /// the deadline must not be overwritten by an older polling snapshot.
    fn pending_snapshot(&self, id: &str, idle: Duration, now: u64) -> Result<Value> {
        let tx = self.store.transaction()?;
        let mut r = tx.response(id)?.ok_or("response vanished")?;
        if expire_if_idle(&mut r, idle, now) {
            tx.put_response(&r)?;
        }
        Ok(r)
    }

    /// Only accepted reply events renew the deadline. Transport readiness,
    /// reminders and session heartbeats never manufacture reply activity.
    fn await_terminal(&self, id: &str, submission: &dyn crate::webhelm::Submission, policy: WaitPolicy) -> Result<()> {
        {
            let tx = self.store.transaction()?;
            let mut r = tx.response(id)?.ok_or("response vanished")?;
            if r["status"] == "in_progress" && r["reply_wait_started_at"].is_null() {
                r["reply_wait_started_at"] = json!(now_ms());
                tx.put_response(&r)?;
            }
        }
        let mut last_heartbeat = Instant::now();
        let mut last_observe = Instant::now();
        let mut recovery_count = 0usize;
        loop {
            let r = self.pending_snapshot(id, policy.idle, now_ms())?;
            match r["status"].as_str() {
                Some("completed") => return Ok(()),
                Some("failed") => return Err(r["error"]["message"].as_str().unwrap_or("model failed").to_owned()),
                _ => {}
            }
            if last_observe.elapsed() >= policy.observe {
                match submission.recovery_ready() {
                    Ok(true) => {
                        // Recheck terminal status and the sliding deadline after
                        // the transport call; replies may have arrived meanwhile.
                        let latest = self.pending_snapshot(id, policy.idle, now_ms())?;
                        if latest["status"] != "in_progress" {
                            continue;
                        }
                        let next_seq = latest["reports"].as_array().map_or(1, |a| a.len() + 1);
                        if submission.remind(id, next_seq, recovery_count + 1)? {
                            recovery_count += 1;
                            eprintln!("[models] recovery reminder {recovery_count} sent for {id}");
                        } else {
                            eprintln!("[models] continuation not accepted for {id}");
                        }
                    }
                    Ok(false) => eprintln!("[models] continuation not ready for {id}; keeping response active"),
                    Err(e) => eprintln!("[models] recovery readiness skipped for {id}: {e}"),
                }
                last_observe = Instant::now();
            }
            if last_heartbeat.elapsed() >= policy.heartbeat {
                submission.heartbeat()?;
                last_heartbeat = Instant::now();
            }
            thread::sleep(policy.poll);
        }
    }
    fn fail(&self, sid: &str, id: &str, error: &str) -> Result<()> {
        let tx = self.store.transaction()?;
        let mut r = tx.response(id)?.ok_or("response vanished")?;
        let mapping = tx.session(sid)?.ok_or("thread mapping vanished")?;
        // An early reply cannot establish the first thread without its receipt.
        if r["status"] == "completed" && mapping["threadId"].as_str().is_some() {
            return Ok(());
        }
        if r["status"] != "failed" {
            r["status"] = json!("failed");
            r["error"] = json!({"type":"transport_error","message":error});
            tx.put_response(&r)?;
        }
        Ok(())
    }
    pub fn snapshot(&self, id: &str) -> Result<Option<Value>> {
        let tx = self.store.transaction()?;
        let Some(mut r) = tx.response(id)? else {
            return Ok(None);
        };
        if r["status"] == "completed" && r["requiresThreadMapping"] == true {
            if let Some(s) = r["sessionId"]
                .as_str()
                .map(|s| tx.session(s))
                .transpose()?
                .flatten()
            {
                if s["threadId"].is_null() {
                    r["status"] = json!("in_progress");
                    r["output"][0]["status"] = json!("in_progress");
                }
            }
        }
        Ok(Some(r))
    }
    pub fn wait(&self, id: &str) -> Result<Value> {
        loop {
            let r = self.snapshot(id)?.ok_or("response vanished")?;
            match r["status"].as_str() {
                Some("completed") => return Ok(r),
                Some("failed") => {
                    return Err(r["error"]["message"]
                        .as_str()
                        .unwrap_or("model failed")
                        .into())
                }
                _ => thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

// Migrate only legacy mapping metadata. Responses are process-local and never
// restored, failed or replayed from the former disk journal.
pub fn migrate_thread_mappings(store: &Store) -> Result<()> {
    let tx = store.transaction()?;
    for mut mapping in tx.sessions()? {
        let fields = mapping.as_object_mut().ok_or("invalid thread mapping")?;
        let mut changed = false;
        for key in [
            "status",
            "lastResponseId",
            "lastUserItemId",
            "lastInput",
            "history",
        ] {
            changed |= fields.remove(key).is_some();
        }
        if changed {
            tx.put_session(&mapping)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod continuation_tests {
    use super::*;
    use crate::webhelm::{Submission, Transport};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct UnusedTransport;
    impl Transport for UnusedTransport {
        fn submit(&self, _: Option<&str>, _: Option<&str>, _: &str, _: &str,
                  _: &[PathBuf], _: &str, _: Option<&str>) -> Result<Box<dyn Submission>> {
            Err("unexpected submit".into())
        }
    }
    struct FixtureSubmission {
        store: Store,
        id: String,
        ready_after: usize,
        checks: AtomicUsize,
        reminders: AtomicUsize,
        receipt: Value,
    }
    impl Submission for FixtureSubmission {
        fn receipt(&self) -> &Value { &self.receipt }
        fn recovery_ready(&self) -> Result<bool> {
            Ok(self.checks.fetch_add(1, Ordering::SeqCst) >= self.ready_after)
        }
        fn remind(&self, response: &str, seq: usize, attempt: usize) -> Result<bool> {
            assert_eq!(response, self.id);
            assert_eq!(seq, 2);
            assert_eq!(attempt, 1);
            self.reminders.fetch_add(1, Ordering::SeqCst);
            let tx = self.store.transaction()?;
            let mut r = tx.response(response)?.unwrap();
            r["status"] = json!("completed");
            tx.put_response(&r)?;
            Ok(true)
        }
    }
    fn fixture(ready_after: usize) -> (tempfile::TempDir, Engine, FixtureSubmission) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let id = format!("resp_{}", "a".repeat(40));
        let tx = store.transaction().unwrap();
        tx.put_response(&json!({"id":id,"status":"in_progress","last_activity_at":1,"reports":["previous fragment"]})).unwrap();
        drop(tx);
        let engine = Engine::new(store.clone(), Arc::new(UnusedTransport));
        let submission = FixtureSubmission { store, id, ready_after, checks: AtomicUsize::new(0),
            reminders: AtomicUsize::new(0), receipt: json!({}) };
        (dir, engine, submission)
    }
    fn policy(max_ms: u64) -> WaitPolicy {
        WaitPolicy { idle: Duration::from_millis(max_ms), observe: Duration::from_millis(5),
            heartbeat: Duration::from_millis(7), poll: Duration::from_millis(1) }
    }
    #[test]
    fn silent_unfinished_turn_waits_then_continues_exact_response() {
        let (_dir, engine, submission) = fixture(4);
        engine.await_terminal(&submission.id, &submission, policy(1000)).unwrap();
        assert!(submission.checks.load(Ordering::SeqCst) >= 5);
        assert_eq!(submission.reminders.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn unconfirmed_turn_never_reminded_and_idle_limit_still_applies() {
        let (_dir, engine, submission) = fixture(usize::MAX);
        let e = engine.await_terminal(&submission.id, &submission, policy(60)).unwrap_err();
        assert!(e.contains("reply inactivity timeout"));
        assert!(submission.checks.load(Ordering::SeqCst) > 0);
        assert_eq!(submission.reminders.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn valid_replies_slide_deadline_and_terminal_timeout_is_atomic() {
        let (_dir, engine, submission) = fixture(usize::MAX);
        let id = &submission.id;
        let idle = WaitPolicy::production().idle;
        let window = idle.as_millis() as u64;
        assert_eq!(window, 30 * 60 * 1000);
        let start = now_ms().saturating_sub(window - 1000);
        {
            let tx = engine.store.transaction().unwrap();
            let mut r = tx.response(id).unwrap().unwrap();
            r["reply_wait_started_at"] = json!(start);
            tx.put_response(&r).unwrap();
        }
        let status = |time| engine.pending_snapshot(id, idle, time).unwrap()["status"].clone();
        assert_eq!(status(start + window - 1), "in_progress");
        // Use the real reply event handler; do not synthesize reply receipts.
        let send = |kind: &str, data: Value| {
            crate::reply::apply(&engine.store, &format!("neo.reply.models.{id}"), "neo.reply",
                &json!({"type":kind,"source":{"id":format!("reply/models/{id}")},"data":data})).unwrap()
        };
        send("reply.text", json!({"seq":2,"text":"new fragment"}));
        let text_at = engine.store.response(id).unwrap().unwrap()["last_activity_at"].as_u64().unwrap();
        assert!(text_at > start);
        assert_eq!(status(start + window), "in_progress");
        assert_eq!(status(text_at + window - 1), "in_progress");
        send("reply.heartbeat", json!({}));
        let heartbeat_at = engine.store.response(id).unwrap().unwrap()["last_activity_at"].as_u64().unwrap();
        assert!(heartbeat_at >= text_at);
        assert_eq!(status(heartbeat_at + window - 1), "in_progress");
        // A duplicate accepted text is idempotent; it is not new progress.
        assert_eq!(send("reply.text", json!({"seq":2,"text":"new fragment"}))["duplicate"], true);
        assert_eq!(engine.store.response(id).unwrap().unwrap()["last_activity_at"], heartbeat_at);
        assert_eq!(status(heartbeat_at + window), "failed");
        assert_eq!(engine.store.response(id).unwrap().unwrap()["status"], "failed");
    }

    #[test]
    fn every_new_reply_extends_beyond_the_old_absolute_limit() {
        let idle = WaitPolicy::production().idle;
        let window = idle.as_millis() as u64;
        let start = 10_000;
        let r = json!({"status":"in_progress","reply_wait_started_at":start});
        assert!(!expire_if_idle(&mut r.clone(), idle, start + window - 1));
        assert!(expire_if_idle(&mut r.clone(), idle, start + window));
        for i in 1..=3 {
            let activity = start + i * (window - 1);
            let mut r = r.clone();
            r["last_activity_at"] = json!(activity);
            assert!(!expire_if_idle(&mut r.clone(), idle, activity + window - 1));
            assert!(expire_if_idle(&mut r, idle, activity + window));
        }
    }

    #[test]
    fn late_replies_cannot_renew_expired_deadline_before_polling() {
        for (kind, data) in [
            ("reply.heartbeat", json!({})),
            ("reply.text", json!({"seq":2,"text":"late fragment"})),
            ("reply.completed", json!({})),
        ] {
            let (_dir, engine, submission) = fixture(usize::MAX);
            let id = &submission.id;
            let start = now_ms().saturating_sub(30 * 60 * 1000 + 1);
            let tx = engine.store.transaction().unwrap();
            let mut r = tx.response(id).unwrap().unwrap();
            r["reply_wait_started_at"] = json!(start);
            tx.put_response(&r).unwrap();
            drop(tx);
            let error = crate::reply::apply(&engine.store, &format!("neo.reply.models.{id}"), "neo.reply",
                &json!({"type":kind,"source":{"id":format!("reply/models/{id}")},"data":data})).unwrap_err();
            assert!(error.contains("inactivity timeout"));
            let result = engine.store.response(id).unwrap().unwrap();
            assert_eq!(result["status"], "failed");
            assert_eq!(result["last_activity_at"], 1);
            assert_eq!(result["reports"], json!(["previous fragment"]));
        }
    }

}
