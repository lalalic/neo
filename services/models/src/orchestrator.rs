//! Durable Sprite/Neo Mobile Orchestrator using native resident Codex app-server.
//! This path does not use Events Bus reply.* or WebHelm. The separate generic
//! `/v1` Models transport retains its own WebHelm/Event Bus reporting contract.
use crate::{
    attachments::{id, Attachments},
    delegation::{self, Delegator},
    local_codex::ThreadRunner,
    now_ms,
    store::{self, Store},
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
        delegation::validate_control(&control)?;
    }
    Ok(json!({"schema":"neo.orchestrator.reply.v1","message":message,"control":control}))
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
pub struct Orchestrator {
    dir: PathBuf,
    state: Mutex<Option<Value>>,
    local: Arc<dyn ThreadRunner>,
    delegator: Option<Arc<dyn Delegator>>,
    notifier: Option<Arc<dyn Notifier>>,
    busy: AtomicBool,
    dispatching: AtomicBool,
    notifying: AtomicBool,
}
impl Orchestrator {
    /// Sole production Orchestrator constructor. Generic `/v1` WebHelm
    /// execution is independent, and cannot be selected as a fallback.
    pub fn open_local(
        store: Store,
        runner: Arc<dyn ThreadRunner>,
        notifier: Option<Arc<dyn Notifier>>,
    ) -> Result<Arc<Self>> {
        Self::open_local_with_delegator(store, runner, notifier, None)
    }
    pub fn open_local_with_delegator(
        store: Store,
        runner: Arc<dyn ThreadRunner>,
        notifier: Option<Arc<dyn Notifier>>,
        delegator: Option<Arc<dyn Delegator>>,
    ) -> Result<Arc<Self>> {
        let dir = store.base.join("orchestrator");
        crate::input::private_dir(&dir)?;
        let path = dir.join("state.json");
        let mut state = store::read(&path)?;
        if state.is_none() {
            state = Some(json!({"sequence":0,"requests":{},"events":[]}));
            store::write(&path, state.as_ref().unwrap())?;
        }
        if let Some(s) = state.as_mut() {
            if s["sequence"].as_u64().is_none() || !s["events"].is_array() {
                return Err("invalid Orchestrator state".into());
            }
            if s["localCodexThreadId"].as_str().is_some() {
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
            // Pre-migration WebHelm owner/Project fields in persisted state
            // are archival. They are neither resolved nor used for new turns.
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
                    match r["delegation"]["state"].as_str() {
                        Some("ready") => {} // No external write has happened; safe resume.
                        Some("submitted") => {
                            // External receipt was durably stored before the crash;
                            // finish delivery from that receipt, never resubmit.
                            r["status"] = json!("completed");
                            r["message"] = r["delegation"]["receipt"].clone();
                        }
                        Some("attempted" | "unverified") => {
                            r["status"] = json!("completed");
                            r["delegation"]["state"] = json!("unverified");
                            r["message"] = Self::unverified_message(
                                "Interrupted before a verified dispatch receipt",
                            );
                        }
                        _ => r["status"] = json!("uncertain"),
                    }
                }
            }
            let recovered = requests(s)?
                .iter()
                .filter(|(_, row)| {
                    row["status"] == "completed"
                        && row["delegation"]["state"]
                            .as_str()
                            .is_some_and(|state| matches!(state, "submitted" | "unverified"))
                        && !s["events"].as_array().is_some_and(|events| {
                            events.iter().any(|event| {
                                event["requestId"] == row["requestId"]
                                    && event["status"] == "completed"
                            })
                        })
                })
                .map(|(id, row)| (id.clone(), row["message"].clone()))
                .collect::<Vec<_>>();
            for (id, message) in recovered {
                Self::emit(s, &id, "completed", Some(&message))?;
            }
            store::write(&path, s)?;
        }
        Ok(Arc::new(Self {
            dir,
            state: Mutex::new(state),
            local: runner,
            delegator,
            notifier,
            busy: AtomicBool::new(false),
            dispatching: AtomicBool::new(false),
            notifying: AtomicBool::new(false),
        }))
    }
    fn with_state<T>(&self, f: impl FnOnce(&Value) -> Result<T>) -> Result<T> {
        let g = self
            .state
            .lock()
            .map_err(|_| "Orchestrator state lock poisoned")?;
        f(g.as_ref().ok_or("Orchestrator local state unavailable")?)
    }
    fn mutate<T>(&self, f: impl FnOnce(&mut Value) -> Result<T>) -> Result<T> {
        let mut g = self
            .state
            .lock()
            .map_err(|_| "Orchestrator state lock poisoned")?;
        let mut next = g
            .as_ref()
            .ok_or("Orchestrator local state unavailable")?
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
        self.with_state(|s| {
            let ready = self.local.available() && s["sequence"].as_u64().is_some();
            let all = requests(s)?;
            let count = |status: &str| all.values().filter(|r| r["status"] == status).count();
            Ok(json!({
                "ready":ready,
                "mapping":"local_codex",
                "queued":count("queued"),
                "processing":count("processing"),
                "uncertain":count("uncertain"),
                "unacknowledged":all.values().filter(|r|r["ack"]!=true).count(),
                "apnsPending":all.values().filter(|r|r["notification"]["status"]=="pending").count(),
                "retentionAvailable":10000usize.saturating_sub(all.len())
            }))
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
    /// APNs acceptance is persisted independently from a chat reply and may
    /// occur AFTER the client already ACKed/cleared its SSE message. Expose
    /// only a mobile request-id allowlist, never notification tokens, chat
    /// contents or Sprite responses. This is read-only and bounded by the
    /// existing 10,000-request retention contract.
    pub fn mobile_apns_request_ids(&self) -> Result<Value> {
        self.with_state(|state| {
            let ids = requests(state)?
                .iter()
                .filter(|(_, r)| {
                    r["source"] != "sprite"
                        && r["notification"]["status"] == "delivered"
                        && r["notification"]["deliveryId"].as_str().is_some_and(|id| {
                            id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit())
                        })
                })
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>();
            Ok(json!({"requestIds":ids}))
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
        let idstr = self.mutate(|s| {
            let request = requests(s)?
                .iter()
                .find(|(_, r)| r["deliveryId"] == delivery)
                .map(|(k, _)| k.clone())
                .ok_or("unknown delivery")?;
            let r = req_mut(s, &request)?;
            if !matches!(r["status"].as_str(), Some("completed" | "failed")) {
                return Err("delivery not terminal".into());
            }
            r["ack"] = json!(true);
            for k in ["text", "message", "files", "attachments"] {
                r.as_object_mut().unwrap().remove(k);
            }
            // A conversation-derived Objective is private turn content too.
            // Keep route, state and verified receipt for reconciliation only.
            if let Some(control) = r
                .get_mut("delegation")
                .and_then(|d| d.get_mut("control"))
                .and_then(Value::as_object_mut)
            {
                control.remove("objective");
            }
            for e in s["events"].as_array_mut().ok_or("invalid events")? {
                if e["requestId"] == request {
                    for k in ["message", "text", "level", "needs", "jobId"] {
                        e.as_object_mut().unwrap().remove(k);
                    }
                }
            }
            Ok(request)
        })?;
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
    fn unverified_message(why: &str) -> Value {
        json!({"text":format!("任务派发未取得可验证回执，不能确认已创建。请先检查现有任务，避免重复提交。（{}）",why.chars().take(130).collect::<String>()),
               "level":"attention","needs":"phone","jobId":null})
    }

    fn fail_verified(&self, request: &str, error: &str) -> Result<()> {
        self.settle(request,"failed",json!({"text":format!("Orchestrator request failed: {}",error.chars().take(240).collect::<String>()),"level":"attention","needs":"retry","jobId":null}))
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
            // Native Codex owns turn state. Uncertain turns must never be
            // replayed, but must not block newer accepted requests.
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
        let result = self.local.run(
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
                    if envelope["control"].is_null() {
                        self.settle(&request, "completed", envelope["message"].clone())?;
                    } else {
                        // The resident Codex conversation remains responsive:
                        // store a durable dispatch intent, then return to the
                        // next spoken/phone turn. A *separate* worker owns the
                        // external CLI and verified receipt.
                        let control = envelope["control"].clone();
                        self.mutate(|state| {
                            req_mut(state, &request)?["delegation"] = json!({
                                "state":"ready", "control":control, "route":control["route"],
                                "createdAt":now_ms()
                            });
                            Ok(())
                        })?;
                    }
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
        Ok(true)
    }
    /// Safe, one-shot native dispatch outside the long-lived Codex thread.
    /// Before a CLI write: persisted `attempted`; on restart: never replay it.
    pub fn dispatch_one(&self) -> Result<bool> {
        if self.dispatching.swap(true, Ordering::AcqRel) {
            return Ok(false);
        }
        struct Flag<'a>(&'a AtomicBool);
        impl Drop for Flag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = Flag(&self.dispatching);
        let selected = self.with_state(|s| {
            Ok(requests(s)?
                .iter()
                .filter(|(_, r)| r["status"] == "processing" && r["delegation"]["state"] == "ready")
                .min_by_key(|(id, r)| (r["queueIndex"].as_u64().unwrap_or(u64::MAX), (*id).clone()))
                .map(|(id, r)| (id.clone(), r.clone())))
        })?;
        let Some((request, row)) = selected else {
            return Ok(false);
        };
        let control = row["delegation"]["control"].clone();
        if let Err(e) = delegation::validate_control(&control) {
            self.mutate(|state| {
                req_mut(state, &request)?["delegation"]["state"] = json!("unverified");
                Ok(())
            })?;
            self.settle(&request, "completed", Self::unverified_message(&e))?;
            return Ok(true);
        }
        self.mutate(|state| {
            req_mut(state, &request)?["delegation"]["state"] = json!("attempted");
            req_mut(state, &request)?["delegation"]["attemptedAt"] = json!(now_ms());
            Ok(())
        })?;
        let outcome = self
            .delegator
            .as_ref()
            .ok_or_else(|| "Orchestrator native delegation adapter unavailable".to_owned())
            .and_then(|dispatcher| dispatcher.dispatch(&request, text(&row, "text")?, &control));
        match outcome {
            Ok(receipt) => {
                let message = json!({"text":receipt.text,"level":"info","needs":"none","jobId":receipt.job_id});
                self.mutate(|state| {
                    let data = &mut req_mut(state, &request)?["delegation"];
                    data["state"] = json!("submitted");
                    data["receipt"] = message.clone();
                    Ok(())
                })?;
                self.settle(&request, "completed", message)?;
            }
            Err(e) => {
                self.mutate(|state| {
                    req_mut(state, &request)?["delegation"]["state"] = json!("unverified");
                    Ok(())
                })?;
                self.settle(&request, "completed", Self::unverified_message(&e))?;
            }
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
            {
                let local = &o.local;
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
        {
            let o = self.clone();
            thread::spawn(move || loop {
                match o.dispatch_one() {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => eprintln!("[orchestrator-delegation] {e}"),
                }
                thread::sleep(Duration::from_millis(350));
            });
        }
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
