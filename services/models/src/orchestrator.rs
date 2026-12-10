//! Durable Neo Mobile Orchestrator outbox. The generic Models service remains
//! the sole model execution and reply owner.
use crate::{
    attachments::{id, Attachments},
    local_codex::ThreadRunner,
    now_ms,
    orchestrator_client::ModelClient,
    store::{self, codex_id, project_id, thread_id, Store},
    Result,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| format!("missing {k}"))
}
fn exact(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.keys().all(|k| keys.contains(&k.as_str())))
}
fn digest(s: &[u8]) -> String {
    format!("{:x}", Sha256::digest(s))
}
fn fingerprint(text: &str, refs: &Value) -> String {
    digest(
        json!({"text":text,"attachments":refs})
            .to_string()
            .as_bytes(),
    )
}
fn identity(prefix: &str, id: &str) -> String {
    format!(
        "{prefix}_{}",
        &digest(format!("neo.orchestrator.{prefix}:{id}").as_bytes())[..40]
    )
}
fn uuid() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
fn requests(s: &Value) -> Result<&serde_json::Map<String, Value>> {
    s["requests"]
        .as_object()
        .ok_or("invalid Orchestrator requests".into())
}
fn req_mut<'a>(s: &'a mut Value, id: &str) -> Result<&'a mut Value> {
    s["requests"]
        .as_object_mut()
        .and_then(|r| r.get_mut(id))
        .ok_or("unknown request".into())
}
fn sanitize(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}
pub fn parse_envelope(raw: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(raw).map_err(|_| "invalid orchestrator reply envelope")?;
    if !exact(&v, &["schema", "message", "control"])
        || v["schema"] != "neo.orchestrator.reply.v1"
        || (v["message"].is_null() && v["control"].is_null())
    {
        return Err("invalid orchestrator reply envelope".into());
    }
    let mut message = v["message"].clone();
    let control = v["control"].clone();
    if !message.is_null() {
        let t = message["text"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 20000);
        if !exact(&message, &["text", "level", "needs", "jobId"])
            || t.is_none()
            || !matches!(message["level"].as_str(), Some("info" | "attention"))
            || (message.get("needs").is_some()
                && !matches!(
                    message["needs"].as_str(),
                    Some("none" | "phone" | "work_node" | "retry")
                ))
            || (!message["jobId"].is_null()
                && !message["jobId"].as_str().is_some_and(|s| {
                    (1..=64).contains(&s.len())
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                }))
        {
            return Err("invalid orchestrator message".into());
        }
        if message.get("needs").is_none() {
            message["needs"] = json!("none")
        }
        if message.get("jobId").is_none() {
            message["jobId"] = Value::Null
        }
    }
    if !control.is_null() {
        return Err("Thread lifecycle is owned by Models; Orchestrator control is retired".into());
    }
    Ok(json!({"schema":"neo.orchestrator.reply.v1","message":message,"control":null}))
}
/// Preserve the contiguous monotonic cursor for older Neo Mobile clients.
/// A Sprite-origin record becomes a cursor-only no-op instead of a terminal
/// event that the phone could ACK before the Mac plays the voice reply.
/// Sprite's observer feed only needs state; it never consumes phone speech.
pub fn event_for_audience(event: &Value, sprite_observer: bool) -> Value {
    if sprite_observer {
        return json!({"id":event["id"], "requestId":event["requestId"], "status":event["status"]});
    }
    if event["source"] == "sprite" {
        return json!({"id":event["id"], "requestId":event["requestId"], "status":"queued"});
    }
    event.clone()
}

pub trait Notifier: Send + Sync {
    fn send(&self, request: &str, payload: &Value) -> Result<NotifyOutcome>;
}
pub enum NotifyOutcome {
    Accepted(String),
    Suppressed,
}
fn valid_mapping(mapping: &Value) -> bool {
    mapping["projectId"].as_str().is_some_and(project_id)
        && mapping["threadId"].as_str().is_some_and(thread_id)
}
pub struct Orchestrator {
    store: Store,
    dir: PathBuf,
    state: Mutex<Option<Value>>,
    client: Option<Arc<dyn ModelClient>>,
    local: Option<Arc<dyn ThreadRunner>>,
    notifier: Option<Arc<dyn Notifier>>,
    busy: AtomicBool,
    notifying: AtomicBool,
}
impl Orchestrator {
    pub fn open(
        store: Store,
        client: Arc<dyn ModelClient>,
        notifier: Option<Arc<dyn Notifier>>,
    ) -> Result<Arc<Self>> {
        Self::open_with(store, Some(client), None, notifier)
    }
    pub fn open_local(
        store: Store,
        runner: Arc<dyn ThreadRunner>,
        notifier: Option<Arc<dyn Notifier>>,
    ) -> Result<Arc<Self>> {
        Self::open_with(store, None, Some(runner), notifier)
    }
    fn open_with(
        store: Store,
        client: Option<Arc<dyn ModelClient>>,
        local: Option<Arc<dyn ThreadRunner>>,
        notifier: Option<Arc<dyn Notifier>>,
    ) -> Result<Arc<Self>> {
        let dir = store.base.join("orchestrator");
        crate::input::private_dir(&dir)?;
        let path = dir.join("state.json");
        let mut state = store::read(&path)?;
        if state.is_none() && local.is_some() {
            state = Some(json!({"codexThreadId":uuid()?,"sequence":0,"requests":{},"events":[]}));
            store::write(&path, state.as_ref().unwrap())?;
        }
        if state.is_none() {
            if let Some(head) = store::read(&dir.join("bootstrap-head.json"))? {
                if !head["threadId"].as_str().is_some_and(thread_id)
                    || !head["projectId"].as_str().is_some_and(project_id)
                {
                    return Err("Existing Orchestrator Project/head not verified".into());
                }
                state = Some(
                    json!({"codexThreadId":uuid()?,"threadId":head["threadId"],"projectId":head["projectId"],"generation":0,"sequence":0,"requests":{},"events":[]}),
                );
            }
        }
        if let Some(s) = state.as_mut() {
            let owner = text(s, "codexThreadId")?.to_owned();
            if !codex_id(&owner) || s["sequence"].as_u64().is_none() || !s["events"].is_array() {
                return Err("invalid Orchestrator state".into());
            }
            if local.is_some() && s["localCodexThreadId"].as_str().is_some() {
                // One-time migration from eager prewarming: thread/start can
                // return a valid UUID without a durable rollout. If no modern
                // Orchestrator turn has ever been accepted, this UUID has no
                // user conversation to preserve and can safely be retired.
                // Do NOT touch IDs once any new-path request exists, including
                // acked/uncertain ones: never discard potentially real work.
                let ever_submitted = requests(s)?
                    .values()
                    .any(|r| r["queueIndex"].as_u64().is_some());
                if !ever_submitted {
                    s.as_object_mut().unwrap().remove("localCodexThreadId");
                }
            }
            if local.is_none() {
                let tx = store.transaction()?;
                // Existing durable Models mapping wins, including a successor
                // committed before a legacy adapter state write or restart.
                match tx.resolve(None, None, Some(&owner))? {
                    None => {
                        if !requests(s)?.is_empty() || !s["pendingHandoff"].is_null() {
                            return Err(
                                "Orchestrator mapping missing; manual reconciliation required"
                                    .into(),
                            );
                        }
                        let project = text(s, "projectId")?;
                        let head = text(s, "threadId")?;
                        if !project_id(project) || !thread_id(head) {
                            return Err("Existing Orchestrator Project/head not verified".into());
                        }
                        let mut mapped = tx.create(None, Some(&owner))?;
                        mapped["threadId"] = json!(head);
                        mapped["threadUrl"] =
                            json!(format!("https://chatgpt.com/g/{project}/c/{head}"));
                        mapped["projectId"] = json!(project);
                        tx.put_session(&mapped)?;
                    }
                    Some(mut mapped) => {
                        if !valid_mapping(&mapped)
                            || s["projectId"]
                                .as_str()
                                .is_some_and(|p| mapped["projectId"] != p)
                        {
                            return Err("Conflicting persisted Orchestrator Project mapping".into());
                        }
                        if mapped
                            .as_object_mut()
                            .unwrap()
                            .remove("orchestratorGeneration")
                            .is_some()
                        {
                            tx.put_session(&mapped)?;
                        }
                    }
                }
                // Migration is restart-safe: mapping is written first, then
                // retire legacy duplicate ownership fields from adapter state.
                for field in [
                    "threadId",
                    "projectId",
                    "generation",
                    "pendingHandoff",
                    "lastCommittedHandoff",
                ] {
                    s.as_object_mut().unwrap().remove(field);
                }
                drop(tx);
            }
            for r in s["requests"]
                .as_object_mut()
                .ok_or("invalid Orchestrator requests")?
                .values_mut()
            {
                let req = text(r, "requestId")?.to_owned();
                if !id(&req) {
                    return Err("invalid persisted Orchestrator request".into());
                }
                if r["dedupeHash"].is_null() {
                    if let Some(t) = r["text"].as_str() {
                        r["dedupeHash"] = json!(fingerprint(
                            t,
                            &r.get("attachments").cloned().unwrap_or(json!([]))
                        ))
                    }
                }
                if r["deliveryId"].is_null() {
                    r["deliveryId"] = json!(identity("delivery", &req))
                }
                if r["status"] == "processing" {
                    r["status"] = json!("uncertain")
                }
            }
            store::write(&path, s)?;
        }
        Ok(Arc::new(Self {
            store,
            dir,
            state: Mutex::new(state),
            client,
            local,
            notifier,
            busy: AtomicBool::new(false),
            notifying: AtomicBool::new(false),
        }))
    }
    fn with_state<T>(&self, f: impl FnOnce(&Value) -> Result<T>) -> Result<T> {
        let g = self
            .state
            .lock()
            .map_err(|_| "Orchestrator state lock poisoned")?;
        f(g.as_ref()
            .ok_or("Existing Orchestrator Project/head not verified; unavailable")?)
    }
    fn mutate<T>(&self, f: impl FnOnce(&mut Value) -> Result<T>) -> Result<T> {
        let mut g = self
            .state
            .lock()
            .map_err(|_| "Orchestrator state lock poisoned")?;
        let mut next = g
            .as_ref()
            .ok_or("Existing Orchestrator Project/head not verified; unavailable")?
            .clone();
        let result = f(&mut next)?;
        store::write(&self.dir.join("state.json"), &next)?;
        *g = Some(next);
        Ok(result)
    }
    fn emit(s: &mut Value, req: &str, status: &str, message: Option<&Value>) -> Result<()> {
        let seq = s["sequence"]
            .as_u64()
            .ok_or("invalid event sequence")?
            .checked_add(1)
            .ok_or("event sequence overflow")?;
        s["sequence"] = json!(seq);
        let origin = s["requests"][req]["source"]
            .as_str()
            .unwrap_or("neo_mobile");
        let mut event = json!({"id":seq,"requestId":req,
            "deliveryId":identity("delivery",req),"source":origin,"status":status});
        if let Some(m) = message.filter(|v| !v.is_null()) {
            event["messageId"] = json!(identity("message", req));
            for k in ["text", "level", "needs", "jobId"] {
                event[k] = m[k].clone()
            }
        }
        let events = s["events"].as_array_mut().ok_or("invalid events")?;
        events.push(event);
        if events.len() > 1000 {
            events.drain(..events.len() - 1000);
        }
        Ok(())
    }
    pub fn health(&self) -> Value {
        self.with_state(|s|{
            let ready = if let Some(local) = &self.local {
                local.available() && s["sequence"].as_u64().is_some()
            } else {
                let tx=self.store.transaction()?;
                tx.resolve(None,None,Some(text(s,"codexThreadId")?))?.is_some_and(|m|valid_mapping(&m))
            };
            let all=requests(s)?;
            let count=|status:&str|all.values().filter(|r|r["status"]==status).count();
            Ok(json!({"ready":ready,"mapping":if self.local.is_some(){"local_codex"}else if ready{"verified"}else{"conflict"},"queued":count("queued"),"processing":count("processing"),"uncertain":count("uncertain"),"unacknowledged":all.values().filter(|r|r["ack"]!=true).count(),"apnsPending":all.values().filter(|r|r["notification"]["status"]=="pending").count(),"retentionAvailable":10000usize.saturating_sub(all.len())}))
        }).unwrap_or(json!({"ready":false,"mapping":"unavailable"}))
    }
    pub fn upload(&self, v: &Value) -> Result<Value> {
        self.with_state(|s| {
            let req = text(v, "requestId")?;
            if requests(s)?.contains_key(req) {
                return Err("Attachment upload after request acceptance refused".into());
            }
            Attachments::new(self.dir.clone()).upload(v)
        })
    }
    pub fn submit(&self, v: &Value) -> Result<Value> {
        let request = text(v, "requestId")?;
        let message = text(v, "text")?;
        if !id(request) || message.trim().is_empty() || message.len() > 24000 {
            return Err("invalid orchestrator message".into());
        }
        // Old Neo Mobile clients do not send a source; preserve their protocol.
        let origin = v
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("neo_mobile");
        if !matches!(origin, "neo_mobile" | "sprite") {
            return Err("invalid Orchestrator client source".into());
        }
        let refs = v.get("attachments").cloned().unwrap_or(json!([]));
        let list = refs
            .as_array()
            .filter(|a| a.len() <= 4)
            .ok_or("too many attachments")?;
        let hash = fingerprint(message, &refs);
        self.mutate(|s|{
            if let Some(old)=requests(s)?.get(request){
                if old["dedupeHash"]!=hash{return Err("requestId conflict".into())}
                return Ok(json!({"requestId":request,"state":"accepted","status":old["status"]}))
            }
            if requests(s)?.len()>=10000{return Err("Orchestrator request retention capacity exceeded; manual reconciliation required".into())}
            let files=Attachments::new(self.dir.clone()).resolve(request,list)?;
            let queue_index = s["sequence"].as_u64().ok_or("invalid Orchestrator sequence")? + 1;
            s["requests"][request]=json!({"requestId":request,"text":message,"source":origin,"queueIndex":queue_index,"deliveryId":identity("delivery",request),"dedupeHash":hash,"status":"queued","attachments":refs,"files":files,"ack":false,"createdAt":now_ms()});
            Self::emit(s,request,"queued",None)?;
            Ok(json!({"requestId":request,"state":"accepted","status":"queued"}))
        })
    }
    pub fn pending(&self, request: Option<&str>) -> Result<Value> {
        self.pending_for(request, false)
    }
    /// Default unfiltered pending is Neo Mobile-only for backwards
    /// compatibility. A targeted request ID always resolves its own delivery.
    /// The sprite observer may query all sources, without reply contents.
    pub fn pending_for(&self, request: Option<&str>, sprite_observer: bool) -> Result<Value> {
        self.with_state(|s| {
            let all = requests(s)?;
            if request.is_some_and(|name| !id(name)) { return Err("Invalid request ID".into()); }
            let pending = all.values().filter(|r| {
                r["ack"] != true && match request {
                    Some(name) => r["requestId"] == name,
                    None if sprite_observer => true,
                    None => r["source"] != "sprite",
                }
            }).map(|r| json!({
                "requestId":r["requestId"], "deliveryId":r["deliveryId"],
                "status":r["status"],
                "message":if sprite_observer && request.is_none() { Value::Null } else { r["message"].clone() },
                "createdAt":r["createdAt"]
            })).collect::<Vec<_>>();
            let mut result=json!({"pending":pending,"cursor":s["sequence"]});
            if let Some(idstr)=request { result["accepted"]=json!(all.contains_key(idstr)); }
            Ok(result)
        })
    }
    pub fn events_after(&self, cursor: u64) -> Result<Vec<Value>> {
        self.with_state(|s| {
            let seq = s["sequence"].as_u64().ok_or("invalid event sequence")?;
            if cursor > seq {
                return Err("future event cursor".into());
            }
            let events = s["events"].as_array().ok_or("invalid events")?;
            let oldest = events.first().and_then(|e| e["id"].as_u64()).unwrap_or(seq);
            if cursor < oldest.saturating_sub(1) {
                return Err("event cursor expired; recover via pending".into());
            }
            Ok(events
                .iter()
                .filter(|e| e["id"].as_u64().unwrap_or(0) > cursor)
                .cloned()
                .collect())
        })
    }
    pub fn ack(&self, delivery: &str) -> Result<Value> {
        let (idstr, v1, owner) = self.mutate(|s| {
            let request = requests(s)?
                .iter()
                .find(|(_, r)| r["deliveryId"] == delivery)
                .map(|(k, _)| k.clone())
                .ok_or("unknown delivery")?;
            let r = req_mut(s, &request)?;
            if !matches!(r["status"].as_str(), Some("completed" | "failed")) {
                return Err("delivery not terminal".into());
            }
            let v1 = r["v1ResponseId"].as_str().map(str::to_owned);
            r["ack"] = json!(true);
            for k in ["text", "message", "files", "attachments"] {
                r.as_object_mut().unwrap().remove(k);
            }
            for e in s["events"].as_array_mut().ok_or("invalid events")? {
                if e["requestId"] == request {
                    for k in ["message", "text", "level", "needs", "jobId"] {
                        e.as_object_mut().unwrap().remove(k);
                    }
                }
            }
            Ok((request, v1, text(s, "codexThreadId")?.to_owned()))
        })?;
        if let Some(id) = v1 {
            let tx = self.store.transaction()?;
            if let (Some(mut response), Some(session)) =
                (tx.response(&id)?, tx.resolve(None, None, Some(&owner))?)
            {
                if response["sessionId"] == session["id"] {
                    response.as_object_mut().unwrap().remove("reports");
                    response.as_object_mut().unwrap().remove("metadata");
                    response.as_object_mut().unwrap().remove("inputPreview");
                    response["output"] = json!([]);
                    response["scrubbed"] = json!(true);
                    tx.put_response(&response)?;
                }
            }
        }
        Attachments::new(self.dir.clone()).scrub(&idstr)?;
        Ok(json!({"deliveryId":delivery,"acked":true}))
    }
    fn queue_notice(r: &mut Value) {
        let m = &r["message"];
        let failed = r["status"] == "failed";
        if !failed && m["level"] != "attention" && m["needs"].as_str().is_none_or(|s| s == "none") {
            return;
        }
        if r["notification"].is_null() {
            r["notification"] = json!({"status":"pending","attempts":0,"nextAttemptAt":0,"payload":{"kind":if failed{"failure"}else{"blocked"},"title":if failed{"Orchestrator error"}else{"Orchestrator report"},"body":sanitize(m["text"].as_str().unwrap_or("Orchestrator needs attention"),170)}})
        }
    }
    fn settle(&self, request: &str, status: &str, message: Value) -> Result<()> {
        self.mutate(|s| {
            let r = req_mut(s, request)?;
            r["status"] = json!(status);
            r["message"] = message.clone();
            Self::queue_notice(r);
            Self::emit(s, request, status, Some(&message))
        })
    }
    fn fail_verified(&self, request: &str, error: &str) -> Result<()> {
        self.settle(request,"failed",json!({"text":format!("Orchestrator request failed: {}",error.chars().take(240).collect::<String>()),"level":"attention","needs":"retry","jobId":null}))
    }
    fn finish_model(&self, request: &str, response: &Value) -> Result<()> {
        let result = (|| {
            let id = self.with_state(|s| {
                Ok(
                    requests(s)?.get(request).ok_or("unknown request")?["v1ResponseId"]
                        .as_str()
                        .ok_or("missing internal response identity")?
                        .to_owned(),
                )
            })?;
            let recorded = self
                .store
                .response(&id)?
                .ok_or("missing internal response")?;
            if recorded["reports"].as_array().is_none_or(|a| a.len() != 1)
                || response["id"] != id
                || recorded["status"] != "completed"
            {
                return Err("Orchestrator reply must be exactly one complete reply.text".into());
            }
            let raw = recorded["reports"][0]
                .as_str()
                .ok_or("missing reply text")?;
            let envelope = parse_envelope(raw)?;
            self.settle(request, "completed", envelope["message"].clone())
        })();
        if let Err(error) = result {
            self.fail_verified(request, &error)?;
        }
        Ok(())
    }
    pub fn process_one(&self) -> Result<bool> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Ok(false);
        }
        struct Flag<'a>(&'a AtomicBool);
        impl Drop for Flag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = Flag(&self.busy);
        let selected = self.with_state(|s| {
            let all = requests(s)?;
            // Local Codex work can be uncertain after an interruption and must
            // never be replayed. It also must not block newer accepted turns.
            if self.local.is_none() {
                if let Some((id, r)) = all.iter().find(|(_, r)| r["status"] == "uncertain") {
                    return Ok(Some((id.clone(), r.clone(), s.clone())));
                }
            }
            Ok(all
                .iter()
                .filter(|(_, r)| r["status"] == "queued")
                .min_by_key(|(id, r)| {
                    (
                        r["queueIndex"].as_u64().unwrap_or(u64::MAX),
                        r["createdAt"].as_u64().unwrap_or(u64::MAX),
                        (*id).clone(),
                    )
                })
                .map(|(id, r)| (id.clone(), r.clone(), s.clone())))
        });
        let Some((request, r, s)) = selected? else {
            return Ok(false);
        };
        if let Some(runner) = &self.local {
            if r["status"] == "uncertain" {
                // Interrupted remote/local work cannot safely be replayed.
                return Ok(false);
            }
            self.mutate(|state| {
                req_mut(state, &request)?["status"] = json!("processing");
                Self::emit(state, &request, "processing", None)
            })?;
            let files = r["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            let source = r["source"].as_str().unwrap_or("neo_mobile");
            let prompt = format!(
                "Input channel: {source}\nUser message:\n{}",
                text(&r, "text")?
            );
            let mut started = false;
            let result = runner.run(
                &prompt,
                s["localCodexThreadId"].as_str(),
                &files,
                &mut |id| {
                    started = true;
                    self.mutate(|state| {
                        if let Some(existing) = state["localCodexThreadId"].as_str() {
                            if existing != id {
                                return Err("local Codex thread conflict".into());
                            }
                        }
                        state["localCodexThreadId"] = json!(id);
                        Ok(())
                    })
                },
            );
            match result {
                Ok(answer) => match parse_envelope(&answer) {
                    Ok(envelope) => {
                        self.settle(&request, "completed", envelope["message"].clone())?
                    }
                    Err(e) => self.fail_verified(&request, &e)?,
                },
                Err(error) if started => self.mutate(|state| {
                    let row = req_mut(state, &request)?;
                    row["status"] = json!("uncertain");
                    row["lastError"] = json!(error.chars().take(160).collect::<String>());
                    Self::emit(state, &request, "uncertain", None)
                })?,
                Err(error) => self.fail_verified(&request, &error)?,
            }
            return Ok(true);
        }
        if r["status"] == "uncertain" {
            let Some(resp) = r["v1ResponseId"].as_str() else {
                return Ok(false);
            };
            let Some(response) = self.store.response(resp)? else {
                return Ok(false);
            };
            if response["status"] != "completed" || response["scrubbed"] == true {
                return Ok(false);
            }
            let tx = self.store.transaction()?;
            if tx
                .resolve(None, None, Some(text(&s, "codexThreadId")?))?
                .is_none_or(|m| m["id"] != response["sessionId"])
            {
                return Ok(false);
            }
            drop(tx);
            self.finish_model(&request, &response)?;
            return Ok(true);
        }
        self.mutate(|s| {
            req_mut(s, &request)?["status"] = json!("processing");
            Self::emit(s, &request, "processing", None)
        })?;
        let mut prompt = text(&r, "text")?.to_owned();
        let files = r["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        if let Some(refs) = r["attachments"].as_array().filter(|a| !a.is_empty()) {
            prompt.push_str("\n\nAttached files (verified, available locally for this turn): ");
            prompt.push_str(
                &refs
                    .iter()
                    .filter_map(|a| a["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        let enforcement = include_str!("orchestrator-enforcement.txt").trim();
        let body = json!({"model":"neo","stream":true,"reasoning":{"effort":"low"},"input":[{"role":"user","content":[{"type":"input_text","text":prompt}]}],"enforcement_context":enforcement});
        let result = self
            .client
            .as_ref()
            .ok_or("legacy Model client unavailable")?
            .run(body, text(&s, "codexThreadId")?, files, &mut |response| {
                self.mutate(|s| {
                    req_mut(s, &request)?["v1ResponseId"] = json!(response);
                    Ok(())
                })
            });
        match result {
            Ok(response) => self.finish_model(&request, &response)?,
            Err(e) => self.mutate(|s| {
                let r = req_mut(s, &request)?;
                r["status"] = json!("uncertain");
                r["lastError"] = json!(e.chars().take(160).collect::<String>());
                Self::emit(s, &request, "uncertain", None)
            })?,
        }
        Ok(true)
    }
    pub fn flush_one(&self) -> Result<bool> {
        let Some(notifier) = &self.notifier else {
            return Ok(false);
        };
        if self.notifying.swap(true, Ordering::AcqRel) {
            return Ok(false);
        }
        struct Flag<'a>(&'a AtomicBool);
        impl Drop for Flag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = Flag(&self.notifying);
        let selected = self.with_state(|s| {
            Ok(requests(s)?
                .iter()
                .find(|(_, r)| {
                    r["notification"]["status"] == "pending"
                        && r["notification"]["nextAttemptAt"].as_u64().unwrap_or(0) <= now_ms()
                })
                .map(|(id, r)| (id.clone(), r["notification"]["payload"].clone())))
        })?;
        let Some((request, payload)) = selected else {
            return Ok(false);
        };
        let result = if payload["kind"] == "completed" {
            Ok(NotifyOutcome::Suppressed)
        } else {
            notifier.send(&request, &payload)
        };
        self.mutate(|s| {
            let r = req_mut(s, &request)?;
            let n = &mut r["notification"];
            match result {
                Ok(NotifyOutcome::Accepted(id)) => {
                    n["status"] = json!("delivered");
                    n["deliveryId"] = json!(id);
                    n["deliveredAt"] = json!(now_ms());
                    n.as_object_mut().unwrap().remove("payload");
                }
                Ok(NotifyOutcome::Suppressed) => {
                    n["status"] = json!("suppressed");
                    n["suppressedAt"] = json!(now_ms());
                    n.as_object_mut().unwrap().remove("payload");
                }
                Err(e) => {
                    let attempt = n["attempts"].as_u64().unwrap_or(0) + 1;
                    n["attempts"] = json!(attempt);
                    n["lastError"] = json!(e.chars().take(120).collect::<String>());
                    n["nextAttemptAt"] = json!(
                        now_ms()
                            + 3_600_000u64.min(5000 * (1 << attempt.saturating_sub(1).min(10)))
                    );
                }
            }
            Ok(())
        })?;
        Ok(true)
    }
    pub fn start(self: &Arc<Self>, ready: Arc<AtomicBool>) {
        let o = self.clone();
        thread::spawn(move || {
            if let Some(local) = &o.local {
                let existing = o.with_state(|state| {
                    Ok(state["localCodexThreadId"].as_str().map(str::to_owned))
                });
                if let Ok(thread) = existing {
                    if let Err(e) = local.warm(thread.as_deref(), &mut |id| {
                        o.mutate(|state| {
                            if let Some(old) = state["localCodexThreadId"].as_str() {
                                if old != id {
                                    return Err("local Codex warmup thread conflict".into());
                                }
                            }
                            state["localCodexThreadId"] = json!(id);
                            Ok(())
                        })
                    }) {
                        eprintln!("[orchestrator-codex] warmup: {e}");
                    }
                }
            }
            loop {
                if ready.load(Ordering::Acquire) {
                    match o.process_one() {
                        Ok(true) => continue,
                        Ok(false) => {}
                        Err(e) => eprintln!("[orchestrator] {e}"),
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
        });
        if self.notifier.is_some() {
            let o = self.clone();
            thread::spawn(move || loop {
                match o.flush_one() {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => eprintln!("[orchestrator-notify] {e}"),
                }
                thread::sleep(Duration::from_secs(5));
            });
        }
    }
}
