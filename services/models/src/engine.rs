use crate::{
    input, key, now_ms,
    store::{codex_id, Store},
    webhelm::{Handoff, Submission, ThreadState, Transport},
    Result,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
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
    recovering: Arc<Mutex<HashSet<String>>>,
    // Latest managed resume invocation per session; never persisted.
    resume_tokens: Arc<Mutex<HashMap<String, (String, bool)>>>,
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
    single_envelope: bool,
    resume_takeover: bool,
    resume_token: Option<String>,
}
#[derive(Clone, Copy)]
struct RecoveryContext<'a> {
    sid: &'a str,
    enforcement: &'a str,
    thinking: Option<&'a str>,
    single_envelope: bool,
}
struct RecoveryLease<'a> {
    set: &'a Mutex<HashSet<String>>,
    sid: String,
}
impl Drop for RecoveryLease<'_> {
    fn drop(&mut self) {
        if let Ok(mut set) = self.set.lock() {
            set.remove(&self.sid);
        }
    }
}
#[derive(Clone, Copy)]
struct WaitPolicy {
    observe: Duration,
    heartbeat: Duration,
    poll: Duration,
}
impl WaitPolicy {
    fn production() -> Self {
        Self {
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
            recovering: Arc::new(Mutex::new(HashSet::new())),
            resume_tokens: Arc::new(Mutex::new(HashMap::new())),
        }
    }
    pub fn start(
        &self,
        body: Value,
        header: Option<&str>,
        attachments: Vec<PathBuf>,
    ) -> Result<Admission> {
        self.start_for(body, header, attachments, false)
    }

    pub(crate) fn start_for(
        &self,
        body: Value,
        header: Option<&str>,
        attachments: Vec<PathBuf>,
        single_envelope: bool,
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
        input::prompt_for(&id, &latest, &[], enforcement.as_deref(), single_envelope)?;
        // Serialize only the initial mapping establishment, never known-thread turns.
        // WebHelm owns browser leases, submission safety and thread concurrency.
        let mut recovering = self
            .recovering
            .lock()
            .map_err(|_| "recovery lock poisoned")?;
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
                if (needs_mapping || recovering.contains(&sid)) && r["status"] == "completed" {
                    r["status"] = json!("in_progress");
                    r["output"][0]["status"] = json!("in_progress");
                }
                return Ok(Admission {
                    id: r["id"].as_str().ok_or("invalid response ID")?.to_owned(),
                    initial: r,
                });
            }
        }
        if recovering.contains(&sid) {
            return Err("same-thread recovery in progress; retry after receipt".into());
        }
        if needs_mapping && creating.contains(&sid) {
            return Err(
                "initial ChatGPT thread mapping is being established; retry after receipt".into(),
            );
        }
        if needs_mapping && !attachments.is_empty() {
            return Err("verified attachment delivery requires an existing ChatGPT thread".into());
        }
        let prior_responses = tx.responses()?;
        let mut tokens = self.resume_tokens.lock().map_err(|_| "resume token lock poisoned")?;
        let resume_token = body["_neoResumeToken"].as_str().filter(|token|
            token.split_once(':').is_some_and(|(thread, nonce)|
                owner == Some(thread) && codex_id(thread) && codex_id(nonce)));
        let new_resume = match resume_token {
            Some(token) => match tokens.get(&sid) {
                Some((used, false)) if used == token =>
                    return Err("previous resume submission unverified; no resend".into()),
                Some((used, true)) if used == token => None,
                _ => Some(token.to_owned()),
            },
            None => None,
        };
        let resume_takeover = !needs_mapping && new_resume.is_some();
        // A fenced resume may supersede an abandoned generation, not an
        // initial submission whose receipt is still unresolved.
        if resume_takeover && prior_responses.iter().any(|r| r["sessionId"] == sid &&
            r["submissionPending"] == true) {
            return Err("previous same-thread submission still awaiting receipt".into());
        }
        let input_preview: String = latest["text"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(96)
            .collect();
        let response = json!({"mvpRun":body["_neoMvpRun"],"inputPreview":if body["_neoMvpRun"].is_string(){Some(input_preview)}else{None},"id":id,"object":"response","model":"neo","created_at":now_ms()/1000,"status":"in_progress","output":[],"sessionId":sid,"userItemId":raw_id,"requiresThreadMapping":needs_mapping,"submissionPending":true,"usage":null,"metadata":body["metadata"]});
        let work = Work {
            sid: sid.clone(),
            id: id.clone(),
            latest,
            thread: session["threadId"].as_str().map(str::to_owned),
            project: session["projectId"].as_str().map(str::to_owned),
            enforcement,
            thinking,
            attachments,
            single_envelope,
            resume_takeover,
            resume_token: new_resume.clone(),
        };
        tx.put_response(&response)?;
        // A later admitted turn owns the conversation's recovery decision.
        // Older responses may still report, but must never recover the new turn.
        for mut older in prior_responses {
            if older["sessionId"] == sid && older["id"] != id && older["status"] == "in_progress" {
                older["recoverySuperseded"] = json!(true);
                tx.put_response(&older)?;
            }
        }
        if needs_mapping {
            creating.insert(sid.clone());
        }
        if let Some(token) = new_resume {
            tokens.insert(sid.clone(), (token, false));
        }
        if resume_takeover {
            recovering.insert(sid.clone());
        }
        drop(tokens);
        drop(tx);
        drop(creating);
        drop(recovering);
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
            if resume_takeover {
                self.recovering.lock().map_err(|_| "recovery lock poisoned")?.remove(&error_sid);
            }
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
        let takeover_lease = w.resume_takeover.then(|| RecoveryLease {
            set: &self.recovering, sid: w.sid.clone(),
        });
        let files = input::materialize_latest(
            &w.latest,
            &self.store.base.join("attachments").join(&w.sid),
        )?;
        let (prompt, enforcement) = input::prompt_for(
            &w.id,
            &w.latest,
            &files,
            w.enforcement.as_deref(),
            w.single_envelope,
        )?;
        let all = files
            .into_iter()
            .chain(w.attachments.iter().cloned())
            .collect::<Vec<_>>();
        let mut submission = self.transport.submit(
            w.thread.as_deref(),
            w.project.as_deref(),
            &prompt,
            &enforcement,
            &all,
            &w.id,
            w.thinking.as_deref(),
            w.resume_takeover,
        )?;
        {
            let tx = self.store.transaction()?;
            let mut response = tx.response(&w.id)?.ok_or("response vanished after submit")?;
            response["submissionPending"] = json!(false);
            tx.put_response(&response)?;
        }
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
        if let Some(token) = &w.resume_token {
            let mut tokens = self.resume_tokens.lock().map_err(|_| "resume token lock poisoned")?;
            if let Some((current, verified)) = tokens.get_mut(&w.sid) {
                if current == token {
                    *verified = true;
                }
            }
        }
        drop(takeover_lease);
        self.await_terminal(
            &w.id,
            submission.as_mut(),
            WaitPolicy::production(),
            RecoveryContext {
                sid: &w.sid,
                enforcement: &enforcement,
                thinking: w.thinking.as_deref(),
                single_envelope: w.single_envelope,
            },
        )
    }

    /// Client owns its stream timeout. Only Events Bus can complete a response.
    /// Keep read-only observations separate from actions that send a new turn.
    fn await_terminal(
        &self,
        id: &str,
        submission: &mut dyn Submission,
        policy: WaitPolicy,
        context: RecoveryContext<'_>,
    ) -> Result<()> {
        let mut last_heartbeat = Instant::now();
        let mut last_observe = Instant::now();
        let mut recovery_count = 0usize;
        loop {
            let r = self.store.response(id)?.ok_or("response vanished")?;
            match r["status"].as_str() {
                Some("completed") => return Ok(()),
                Some("failed") => {
                    return Err(r["error"]["message"]
                        .as_str()
                        .unwrap_or("model failed")
                        .to_owned())
                }
                _ => {}
            }
            if r["recoverySuperseded"] != true && last_observe.elapsed() >= policy.observe {
                match submission.get_thread_state() {
                    Ok(state) => {
                        eprintln!("[models] thread state {state:?} for {id}");
                        if !matches!(
                            state,
                            ThreadState::Running | ThreadState::RateLimit | ThreadState::Unexpected
                        ) {
                            // The observation can race a reply or another admitted turn.
                            // Reserve the session only for the side effect, never for waiting.
                            if let Some((_lease, latest, mapping)) =
                                self.reserve_recovery(context.sid, id, &r, submission.receipt())?
                            {
                                let next_seq =
                                    latest["reports"].as_array().map_or(1, |a| a.len() + 1);
                                let attempt = recovery_count + 1;
                                let accepted = match state {
                                    ThreadState::Completed => submission.remind(
                                        id,
                                        next_seq,
                                        attempt,
                                        context.single_envelope,
                                    )?,
                                    ThreadState::Timeout => {
                                        submission.continue_turn(id, attempt)?
                                    }
                                    ThreadState::Maximum => {
                                        let previous = mapping["threadId"]
                                            .as_str()
                                            .ok_or("missing handoff predecessor")?;
                                        let project = mapping["projectId"].as_str();
                                        submission.handoff(&Handoff {
                                            previous,
                                            project,
                                            response: id,
                                            next_seq,
                                            enforcement: context.enforcement,
                                            thinking: context.thinking,
                                            single_envelope: context.single_envelope,
                                        })?;
                                        self.commit_handoff(
                                            context.sid,
                                            previous,
                                            project,
                                            submission.receipt(),
                                        )?;
                                        true
                                    }
                                    ThreadState::Running
                                    | ThreadState::RateLimit
                                    | ThreadState::Unexpected => unreachable!(),
                                };
                                if accepted {
                                    recovery_count += 1;
                                    eprintln!("[models] recovery {state:?} #{recovery_count} accepted for {id}");
                                } else {
                                    eprintln!("[models] recovery not accepted for {id}");
                                }
                            }
                        }
                    }
                    Err(e) => eprintln!("[models] thread observation skipped for {id}: {e}"),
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

    fn reserve_recovery<'a>(
        &'a self,
        sid: &str,
        id: &str,
        before: &Value,
        receipt: &Value,
    ) -> Result<Option<(RecoveryLease<'a>, Value, Value)>> {
        let mut recovering = self
            .recovering
            .lock()
            .map_err(|_| "recovery lock poisoned")?;
        if recovering.contains(sid) {
            return Ok(None);
        }
        let tx = self.store.transaction()?;
        let latest = tx.response(id)?.ok_or("response vanished")?;
        if latest["status"] != "in_progress"
            || latest["recoverySuperseded"] == true
            || latest["reports"] != before["reports"]
        {
            return Ok(None);
        }
        let mapping = tx.session(sid)?.ok_or("thread mapping vanished")?;
        if mapping["threadId"].as_str().is_none()
            || mapping["threadId"] != receipt["thread_id"]
            || tx.responses()?.iter().any(|r| {
                r["sessionId"] == sid
                    && r["id"] != id
                    && r["status"] == "in_progress"
                    && r["recoverySuperseded"] != true
            })
        {
            return Ok(None);
        }
        recovering.insert(sid.to_owned());
        drop(tx);
        drop(recovering);
        Ok(Some((
            RecoveryLease {
                set: &self.recovering,
                sid: sid.to_owned(),
            },
            latest,
            mapping,
        )))
    }

    fn commit_handoff(
        &self,
        sid: &str,
        previous: &str,
        project: Option<&str>,
        receipt: &Value,
    ) -> Result<()> {
        self.store
            .transaction()?
            .replace_thread(sid, previous, project, receipt)
    }
    fn fail(&self, sid: &str, id: &str, error: &str) -> Result<()> {
        let tx = self.store.transaction()?;
        let mut r = tx.response(id)?.ok_or("response vanished")?;
        let mapping = tx.session(sid)?.ok_or("thread mapping vanished")?;
        if r["submissionPending"] == true {
            r["submissionPending"] = json!(false);
            tx.put_response(&r)?;
        }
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
        let recovering = self
            .recovering
            .lock()
            .map_err(|_| "recovery lock poisoned")?;
        let tx = self.store.transaction()?;
        let Some(mut r) = tx.response(id)? else {
            return Ok(None);
        };
        if r["status"] == "completed"
            && r["sessionId"]
                .as_str()
                .is_some_and(|sid| recovering.contains(sid))
        {
            r["status"] = json!("in_progress");
            r["output"][0]["status"] = json!("in_progress");
            return Ok(Some(r));
        }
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
        fn submit(
            &self,
            _: Option<&str>,
            _: Option<&str>,
            _: &str,
            _: &str,
            _: &[PathBuf],
            _: &str,
            _: Option<&str>,
            _: bool,
        ) -> Result<Box<dyn Submission>> {
            Err("unexpected submit".into())
        }
    }
    struct FixtureSubmission {
        store: Store,
        id: String,
        sid: String,
        ready_after: usize,
        waiting: ThreadState,
        decisive: ThreadState,
        actions: Vec<&'static str>,
        checks: Arc<AtomicUsize>,
        reminders: Arc<AtomicUsize>,
        receipt: Value,
    }
    impl Submission for FixtureSubmission {
        fn receipt(&self) -> &Value {
            &self.receipt
        }
        fn get_thread_state(&self) -> Result<ThreadState> {
            Ok(
                if self.checks.fetch_add(1, Ordering::SeqCst) >= self.ready_after {
                    self.decisive
                } else {
                    self.waiting
                },
            )
        }
        fn continue_turn(&self, response: &str, attempt: usize) -> Result<bool> {
            assert_eq!(response, self.id);
            assert_eq!(attempt, 1);
            let tx = self.store.transaction()?;
            let mut r = tx.response(response)?.unwrap();
            r["status"] = json!("completed");
            tx.put_response(&r)?;
            Ok(true)
        }
        fn handoff(&mut self, context: &Handoff<'_>) -> Result<()> {
            assert_eq!(context.previous, "fixture_thread_123");
            assert_eq!(context.response, self.id);
            assert_eq!(context.next_seq, 2);
            let url = match context.project {
                Some(p) => format!("https://chatgpt.com/g/{p}/c/fixture_successor_456"),
                None => "https://chatgpt.com/c/fixture_successor_456".to_owned(),
            };
            self.receipt = json!({"status":"submitted","thread_id":"fixture_successor_456","thread_url":url,
                "project_id":context.project,"verified_by":"send-clicked"});
            self.actions.push("handoff");
            // A reply can arrive before the verified successor mapping is committed.
            let tx = self.store.transaction()?;
            let mut r = tx.response(context.response)?.unwrap();
            r["status"] = json!("completed");
            tx.put_response(&r)
        }
        fn remind(
            &self,
            response: &str,
            seq: usize,
            attempt: usize,
            _single_envelope: bool,
        ) -> Result<bool> {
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
        let mut mapping = tx.create(None, None).unwrap();
        let sid = mapping["id"].as_str().unwrap().to_owned();
        mapping["threadId"] = json!("fixture_thread_123");
        tx.put_session(&mapping).unwrap();
        tx.put_response(&json!({"id":id,"sessionId":sid,"status":"in_progress","last_activity_at":1,"reports":["previous fragment"]})).unwrap();
        drop(tx);
        let engine = Engine::new(store.clone(), Arc::new(UnusedTransport));
        let submission = FixtureSubmission {
            store,
            id,
            sid,
            ready_after,
            waiting: ThreadState::Running,
            decisive: ThreadState::Completed,
            actions: vec![],
            checks: Arc::new(AtomicUsize::new(0)),
            reminders: Arc::new(AtomicUsize::new(0)),
            receipt: json!({"thread_id":"fixture_thread_123"}),
        };
        (dir, engine, submission)
    }
    fn context(sid: &str) -> RecoveryContext<'_> {
        RecoveryContext {
            sid,
            enforcement: "",
            thinking: None,
            single_envelope: false,
        }
    }
    fn policy() -> WaitPolicy {
        WaitPolicy {
            observe: Duration::from_millis(5),
            heartbeat: Duration::from_millis(7),
            poll: Duration::from_millis(1),
        }
    }
    #[test]
    fn silent_unfinished_turn_waits_then_continues_exact_response() {
        let (_dir, engine, mut submission) = fixture(4);
        let (id, sid) = (submission.id.clone(), submission.sid.clone());
        engine
            .await_terminal(&id, &mut submission, policy(), context(&sid))
            .unwrap();
        assert!(submission.checks.load(Ordering::SeqCst) >= 5);
        assert_eq!(submission.reminders.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn arbitrarily_old_unconfirmed_turn_waits_for_explicit_reply() {
        let (_dir, engine, mut submission) = fixture(usize::MAX);
        let id = submission.id.clone();
        let sid = submission.sid.clone();
        let checks = submission.checks.clone();
        let reminders = submission.reminders.clone();
        // Represent silence older than the removed deadline. This must not
        // expire during readiness checks or when the producer finally reports.
        {
            let tx = engine.store.transaction().unwrap();
            let mut r = tx.response(&id).unwrap().unwrap();
            r["reply_wait_started_at"] = json!(1);
            r["output"] = json!([{"id":"msg_fixture","type":"message","status":"in_progress","role":"assistant","content":[{"type":"output_text","text":"previous fragment","annotations":[]}]}]);
            tx.put_response(&r).unwrap();
        }
        std::thread::scope(|scope| {
            let handle = scope
                .spawn(|| engine.await_terminal(&id, &mut submission, policy(), context(&sid)));
            let start = Instant::now();
            while checks.load(Ordering::SeqCst) < 4 && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(
                engine.store.response(&id).unwrap().unwrap()["status"],
                "in_progress"
            );
            assert_eq!(reminders.load(Ordering::SeqCst), 0);
            let send = |kind: &str, data: Value| {
                crate::reply::apply(
                    &engine.store,
                    &format!("neo.reply.models.{id}"),
                    "neo.reply",
                    &json!({"type":kind,"source":{"id":format!("reply/models/{id}")},"data":data}),
                )
                .unwrap()
            };
            // Real reply handler accepts a late report, not a synthetic keepalive.
            send("reply.text", json!({"seq":2,"text":"late actual progress"}));
            let r = engine.store.response(&id).unwrap().unwrap();
            assert_eq!(r["status"], "in_progress");
            assert_eq!(
                r["reports"],
                json!(["previous fragment", "late actual progress"])
            );
            assert_eq!(
                send("reply.text", json!({"seq":2,"text":"late actual progress"}))["duplicate"],
                true
            );
            send("reply.completed", json!({}));
            handle.join().unwrap().unwrap();
        });
        assert!(submission.checks.load(Ordering::SeqCst) >= 4);
        assert_eq!(
            engine.store.response(&id).unwrap().unwrap()["status"],
            "completed"
        );
    }

    #[test]
    fn explicit_failure_still_terminates_old_response() {
        let (_dir, engine, mut submission) = fixture(usize::MAX);
        let id = submission.id.clone();
        let sid = submission.sid.clone();
        crate::reply::apply(&engine.store, &format!("neo.reply.models.{id}"), "neo.reply",
            &json!({"type":"reply.failed","source":{"id":format!("reply/models/{id}")},"data":{"error":"actual failure"}})).unwrap();
        assert_eq!(
            engine
                .await_terminal(&id, &mut submission, policy(), context(&sid))
                .unwrap_err(),
            "actual failure"
        );
        assert_eq!(submission.reminders.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn all_wait_states_evolve_without_sending_reminders() {
        for waiting in [
            ThreadState::Running,
            ThreadState::RateLimit,
            ThreadState::Unexpected,
        ] {
            let (_dir, engine, mut s) = fixture(3);
            s.waiting = waiting;
            s.decisive = ThreadState::Timeout;
            let (id, sid) = (s.id.clone(), s.sid.clone());
            engine
                .await_terminal(&id, &mut s, policy(), context(&sid))
                .unwrap();
            assert_eq!(s.checks.load(Ordering::SeqCst), 4);
            assert_eq!(s.reminders.load(Ordering::SeqCst), 0);
            assert!(s.actions.is_empty());
        }
    }

    #[test]
    fn maximum_rollover_uses_same_policy_for_generic_and_mobile() {
        for mobile in [false, true] {
            let (_dir, engine, mut s) = fixture(0);
            s.decisive = ThreadState::Maximum;
            let (id, sid) = (s.id.clone(), s.sid.clone());
            if mobile {
                let tx = engine.store.transaction().unwrap();
                let mut m = tx.session(&sid).unwrap().unwrap();
                m["projectId"] = json!("g-p-fixtureproject");
                tx.put_session(&m).unwrap();
            }
            let ctx = RecoveryContext {
                single_envelope: mobile,
                ..context(&sid)
            };
            engine.await_terminal(&id, &mut s, policy(), ctx).unwrap();
            assert_eq!(s.actions, vec!["handoff"]);
            let tx = engine.store.transaction().unwrap();
            let m = tx.session(&sid).unwrap().unwrap();
            assert_eq!(m["threadId"], "fixture_successor_456");
            assert_eq!(m["id"], sid);
            assert_eq!(tx.response(&id).unwrap().unwrap()["id"], id);
            assert_eq!(
                tx.response(&id).unwrap().unwrap()["reports"],
                json!(["previous fragment"])
            );
            assert!(tx
                .replace_thread(
                    &sid,
                    "fixture_thread_123",
                    m["projectId"].as_str(),
                    s.receipt()
                )
                .is_err());
        }
    }

    #[test]
    fn newest_turn_can_recover_when_an_older_response_is_superseded() {
        let (_dir, engine, submission) = fixture(0);
        let newer_id = format!("resp_{}", "b".repeat(40));
        {
            let tx = engine.store.transaction().unwrap();
            let mut old = tx.response(&submission.id).unwrap().unwrap();
            old["recoverySuperseded"] = json!(true);
            tx.put_response(&old).unwrap();
            tx.put_response(&json!({
                "id":newer_id,"sessionId":submission.sid,"status":"in_progress",
                "reports":["newer fragment"]
            }))
            .unwrap();
        }
        let latest = engine.store.response(&newer_id).unwrap().unwrap();
        let held = engine
            .reserve_recovery(&submission.sid, &newer_id, &latest, submission.receipt())
            .unwrap();
        assert!(
            held.is_some(),
            "superseded older response must not block newest recovery"
        );
    }
    #[test]
    fn recovery_rechecks_progress_and_hides_early_completion() {
        let (_dir, engine, s) = fixture(0);
        let old = engine.store.response(&s.id).unwrap().unwrap();
        {
            let tx = engine.store.transaction().unwrap();
            let mut latest = old.clone();
            latest["reports"] = json!(["previous fragment", "new fragment"]);
            tx.put_response(&latest).unwrap();
        }
        assert!(engine
            .reserve_recovery(&s.sid, &s.id, &old, s.receipt())
            .unwrap()
            .is_none());
        {
            let tx = engine.store.transaction().unwrap();
            let mut latest = tx.response(&s.id).unwrap().unwrap();
            latest["recoverySuperseded"] = json!(true);
            tx.put_response(&latest).unwrap();
        }
        let superseded = engine.store.response(&s.id).unwrap().unwrap();
        assert!(engine
            .reserve_recovery(&s.sid, &s.id, &superseded, s.receipt())
            .unwrap()
            .is_none());
        {
            let tx = engine.store.transaction().unwrap();
            let mut latest = superseded;
            latest.as_object_mut().unwrap().remove("recoverySuperseded");
            tx.put_response(&latest).unwrap();
        }

        let latest = engine.store.response(&s.id).unwrap().unwrap();
        let (lease, _, _) = engine
            .reserve_recovery(&s.sid, &s.id, &latest, s.receipt())
            .unwrap()
            .unwrap();
        {
            let tx = engine.store.transaction().unwrap();
            let mut r = latest;
            r["status"] = json!("completed");
            r["output"] = json!([{"status":"completed"}]);
            tx.put_response(&r).unwrap();
        }
        assert_eq!(
            engine.snapshot(&s.id).unwrap().unwrap()["status"],
            "in_progress"
        );
        drop(lease);
        assert_eq!(
            engine.snapshot(&s.id).unwrap().unwrap()["status"],
            "completed"
        );
    }
}
