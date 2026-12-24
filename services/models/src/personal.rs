//! Personal OpenAI Responses endpoint powered by the owner's local Codex or Claude CLI.
//! No WebHelm model transport, OAuth registry, or shared Orchestrator thread.
use crate::{
    http::Stream,
    key,
    personal_claude::{run_claude, settings_path},
    personal_codex::run_codex,
    Result,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tiny_http::Request;

const MAX_REQUEST: usize = 64 * 1024;
const MAX_ACTIVE: usize = 4;
const MAX_HISTORY: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Profile {
    Codex(String),
    /// `claude/...` is the default profile, `claude-NAME/...` a named one.
    Claude(Option<String>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Selection {
    profile: Profile,
    model: String,
    requested: String,
}
fn selection(value: &Value, codex_home: &Path, claude_home: &Path) -> Result<Selection> {
    let name = value.as_str().ok_or("model must be profile/model")?;
    let (profile, model) = name.split_once('/').ok_or("model must be profile/model")?;
    if !(1..=40).contains(&profile.len())
        || !profile
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_'))
        || !(1..=128).contains(&model.len())
        || !model
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'.' | b'_' | b'/' | b':' | b'-'))
        || !model.as_bytes()[0].is_ascii_alphanumeric()
        || model.contains("..")
    {
        return Err("invalid profile/model".into());
    }
    // `claude` and `claude-*` are reserved and never name a Codex profile.
    let (profile, file, missing) = if profile == "claude" {
        (Profile::Claude(None), None, "")
    } else if let Some(name) = profile.strip_prefix("claude-") {
        (
            Profile::Claude(Some(name.into())),
            Some(settings_path(claude_home, Some(name))),
            "Claude profile not configured",
        )
    } else {
        let file = if profile == "default" {
            "config.toml".to_owned()
        } else {
            format!("{profile}.config.toml")
        };
        (
            Profile::Codex(profile.into()),
            Some(codex_home.join(file)),
            "Codex profile not configured",
        )
    };
    // The default Claude profile needs no settings file, only a signed-in CLI.
    if let Some(file) = file {
        let meta = fs::symlink_metadata(&file).map_err(|_| missing)?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(missing.into());
        }
    }
    Ok(Selection {
        profile,
        model: model.into(),
        requested: name.into(),
    })
}
fn prompt(input: &Value) -> Result<String> {
    let text = match input {
        Value::String(s) => s.clone(),
        Value::Array(items) if !items.is_empty() && items.len() <= 16 => {
            let mut parts = Vec::new();
            for item in items {
                if item["role"] != "user" {
                    return Err("only user input supported".into());
                }
                match &item["content"] {
                    Value::String(s) => parts.push(s.clone()),
                    Value::Array(c) if !c.is_empty() => {
                        for entry in c {
                            if entry["type"] != "input_text" {
                                return Err("only input_text supported".into());
                            }
                            parts.push(entry["text"].as_str().ok_or("invalid input_text")?.into());
                        }
                    }
                    _ => return Err("only text input supported".into()),
                }
            }
            parts.join("\n")
        }
        _ => return Err("input must be text or user input_text messages".into()),
    };
    if text.trim().is_empty() || text.len() > 32768 {
        return Err("input text must be 1..32768 bytes".into());
    }
    Ok(text)
}
#[derive(Clone)]
struct History {
    thread: String,
    model: String,
    when: Instant,
}

pub struct PersonalModel {
    bin: PathBuf,
    codex_home: PathBuf,
    claude_bin: PathBuf,
    claude_home: PathBuf,
    running: AtomicUsize,
    history: Mutex<HashMap<String, History>>,
}
struct Reservation<'a>(&'a AtomicUsize);
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
impl PersonalModel {
    pub fn from_env(home: &Path) -> Self {
        Self {
            bin: env::var_os("NEO_ORCHESTRATOR_CODEX_BIN")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/bin/codex")),
            codex_home: env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex")),
            claude_bin: env::var_os("NEO_CLAUDE_BIN")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/bin/claude")),
            claude_home: env::var_os("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".claude")),
            running: AtomicUsize::new(0),
            history: Mutex::new(HashMap::new()),
        }
    }
    fn reserve(&self) -> Result<Reservation<'_>> {
        if self.running.fetch_add(1, Ordering::AcqRel) >= MAX_ACTIVE {
            self.running.fetch_sub(1, Ordering::AcqRel);
            return Err("Personal model concurrency limit reached".into());
        }
        Ok(Reservation(&self.running))
    }
    fn resume(&self, previous: Option<&str>, selected: &Selection) -> Result<Option<String>> {
        let Some(previous) = previous else {
            return Ok(None);
        };
        let history = self
            .history
            .lock()
            .map_err(|_| "personal model state unavailable")?;
        let Some(found) = history.get(previous) else {
            return Err("previous_response_id unknown or expired".into());
        };
        if found.model != selected.requested {
            return Err("previous_response_id model mismatch".into());
        }
        Ok(Some(found.thread.clone()))
    }
    fn remember(&self, id: String, thread: String, selected: &Selection) {
        if let Ok(mut h) = self.history.lock() {
            h.retain(|_, v| v.when.elapsed() < Duration::from_secs(3600));
            if h.len() >= MAX_HISTORY {
                if let Some(oldest) = h.iter().min_by_key(|(_, v)| v.when).map(|(k, _)| k.clone()) {
                    h.remove(&oldest);
                }
            }
            h.insert(
                id,
                History {
                    thread,
                    model: selected.requested.clone(),
                    when: Instant::now(),
                },
            );
        }
    }
    pub fn handle(&self, mut request: Request) {
        let size = request.body_length().unwrap_or(0);
        if size > MAX_REQUEST {
            respond(request, 413, "request too large");
            return;
        }
        let mut bytes = Vec::new();
        if request
            .as_reader()
            .take(MAX_REQUEST as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() > MAX_REQUEST
        {
            respond(request, 413, "request too large");
            return;
        }
        if !request.headers().iter().any(|h| {
            h.field
                .as_str()
                .as_str()
                .eq_ignore_ascii_case("content-type")
                && h.value.as_str().starts_with("application/json")
        }) {
            respond(request, 415, "application/json required");
            return;
        }
        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => {
                respond(request, 400, "invalid request JSON");
                return;
            }
        };
        // The supported Responses subset is explicit: fail rather than silently discard unsupported features.
        let Some(obj) = body.as_object() else {
            respond(request, 400, "request must be an object");
            return;
        };
        if obj.keys().any(|k| {
            !matches!(
                k.as_str(),
                "model" | "input" | "stream" | "previous_response_id" | "store"
            )
        }) {
            respond(request, 400, "unsupported Responses API parameter");
            return;
        }
        if obj.get("store").is_some_and(|v| v != &json!(false)) {
            respond(request, 400, "store=true not supported");
            return;
        }
        let selected = match selection(&body["model"], &self.codex_home, &self.claude_home) {
            Ok(v) => v,
            Err(e) => {
                respond(request, 400, &e);
                return;
            }
        };
        let prompt = match prompt(&body["input"]) {
            Ok(v) => v,
            Err(e) => {
                respond(request, 400, &e);
                return;
            }
        };
        let streaming = match body.get("stream") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            _ => {
                respond(request, 400, "stream must be boolean");
                return;
            }
        };
        let previous = match body.get("previous_response_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(v)) => Some(v.as_str()),
            _ => {
                respond(request, 400, "invalid previous_response_id");
                return;
            }
        };
        let resume = match self.resume(previous, &selected) {
            Ok(v) => v,
            Err(e) => {
                respond(request, 404, &e);
                return;
            }
        };
        let _reservation = match self.reserve() {
            Ok(v) => v,
            Err(e) => {
                respond(request, 429, &e);
                return;
            }
        };
        let id = match key() {
            Ok(v) => format!("resp_{v}"),
            Err(_) => {
                respond(request, 503, "cannot create response identity");
                return;
            }
        };
        let created = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut snapshot = json!({"id":id,"object":"response","created_at":created,"model":selected.requested,
            "status":"in_progress","output":[],"error":null,"usage":null,"incomplete_details":null});
        let run = |on_text: &mut dyn FnMut(&str) -> Result<()>| -> Result<(String, String)> {
            match &selected.profile {
                Profile::Codex(profile) => run_codex(
                    &self.bin,
                    &self.codex_home,
                    profile,
                    &selected.model,
                    &prompt,
                    resume.as_deref(),
                    on_text,
                ),
                Profile::Claude(profile) => run_claude(
                    &self.claude_bin,
                    &self.claude_home,
                    profile.as_deref(),
                    &selected.model,
                    &prompt,
                    resume.as_deref(),
                    on_text,
                ),
            }
        };
        if streaming {
            let Ok(output) = Stream::open(request) else {
                return;
            };
            let mut emitter = ResponseEmitter::new(output);
            if emitter.start(&snapshot).is_err() {
                return;
            }
            let result = run(&mut |delta| emitter.delta(&id, delta));
            match result {
                Ok((thread, final_text)) => {
                    match emitter.complete(&mut snapshot, &id, &final_text) {
                        Ok(()) => self.remember(id.clone(), thread, &selected),
                        Err(e) => {
                            let _ = emitter.fail(&mut snapshot, &e);
                        }
                    }
                }
                Err(e) => {
                    let _ = emitter.fail(&mut snapshot, &e);
                }
            }
            emitter.finish();
        } else {
            let result = run(&mut |_| Ok(()));
            match result {
                Ok((thread, text)) => {
                    self.remember(id.clone(), thread, &selected);
                    snapshot["status"] = json!("completed");
                    snapshot["output"] = json!([message(&id, &text)]);
                    respond_value(request, 200, snapshot)
                }
                // Both runners return fixed messages, never provider text.
                Err(e) => respond(request, 502, &e),
            }
        }
    }
}
/// OpenAI Responses SSE: preserve each Codex delta byte-for-byte. The generic
/// WebHelm writer adds report separators, which are invalid for token deltas.
struct ResponseEmitter {
    output: Stream,
    seq: u64,
    has_item: bool,
    text: String,
}
impl ResponseEmitter {
    fn new(output: Stream) -> Self {
        Self {
            output,
            seq: 0,
            has_item: false,
            text: String::new(),
        }
    }
    fn emit(&mut self, kind: &str, mut event: Value) -> Result<()> {
        event["type"] = json!(kind);
        event["sequence_number"] = json!(self.seq);
        self.seq += 1;
        self.output
            .chunk(&format!("event: {kind}\ndata: {event}\n\n"))
            .map_err(|_| "client disconnected".into())
    }
    fn start(&mut self, response: &Value) -> Result<()> {
        self.emit("response.created", json!({"response":response}))?;
        self.emit("response.in_progress", json!({"response":response}))
    }
    fn delta(&mut self, id: &str, delta: &str) -> Result<()> {
        if delta.is_empty() {
            return Ok(());
        }
        if !self.has_item {
            self.emit("response.output_item.added",json!({"output_index":0,"item":{"id":format!("msg_{}",&id[5..]),"type":"message","status":"in_progress","role":"assistant","content":[]}}))?;
            self.emit("response.content_part.added",json!({"output_index":0,"content_index":0,"item_id":format!("msg_{}",&id[5..]),"part":{"type":"output_text","text":"","annotations":[]}}))?;
            self.has_item = true;
        }
        self.text.push_str(delta);
        self.emit("response.output_text.delta",json!({"output_index":0,"content_index":0,"item_id":format!("msg_{}",&id[5..]),"delta":delta}))
    }
    fn complete(&mut self, response: &mut Value, id: &str, final_text: &str) -> Result<()> {
        if !final_text.starts_with(&self.text) {
            return Err("Model final output mismatch".into());
        }
        let tail = &final_text[self.text.len()..];
        if !tail.is_empty() {
            self.delta(id, tail)?
        }
        let item = message(id, final_text);
        self.emit(
            "response.output_text.done",
            json!({"output_index":0,"content_index":0,"item_id":item["id"],"text":final_text}),
        )?;
        self.emit("response.content_part.done",json!({"output_index":0,"content_index":0,"item_id":item["id"],"part":item["content"][0]}))?;
        self.emit(
            "response.output_item.done",
            json!({"output_index":0,"item":item}),
        )?;
        response["status"] = json!("completed");
        response["output"] = json!([item]);
        self.emit("response.completed", json!({"response":response}))
    }
    fn fail(&mut self, response: &mut Value, error: &str) -> Result<()> {
        response["status"] = json!("failed");
        response["error"] = json!({"type":"model_error","message":error});
        self.emit("response.failed", json!({"response":response}))
    }
    fn finish(self) {
        self.output.finish()
    }
}
fn message(id: &str, text: &str) -> Value {
    json!({"id":format!("msg_{}",&id[5..]),"type":"message","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":text,"annotations":[]}]})
}
fn respond(request: Request, status: u16, message: &str) {
    respond_value(
        request,
        status,
        json!({"error":{"message":message,"type":"invalid_request_error"}}),
    )
}
fn respond_value(request: Request, status: u16, value: Value) {
    let response = tiny_http::Response::from_string(value.to_string())
        .with_status_code(status)
        .with_header(
            tiny_http::Header::from_bytes("Content-Type", "application/json").expect("header"),
        )
        .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").expect("header"));
    let _ = request.respond(response);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_model_validation() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.toml"), "").unwrap();
        fs::write(root.path().join("openrouter.config.toml"), "").unwrap();
        assert_eq!(
            selection(&json!("default/gpt-6"), root.path(), root.path())
                .unwrap()
                .model,
            "gpt-6"
        );
        assert_eq!(
            selection(&json!("openrouter/deepseek/deepseek-v4"), root.path(), root.path())
                .unwrap()
                .model,
            "deepseek/deepseek-v4"
        );
        for s in [
            "foo",
            "../abc",
            "openrouter/../../x",
            "missing/gpt-6",
            "openrouter/-invalid",
            "openrouter/",
        ] {
            assert!(selection(&json!(s), root.path(), root.path()).is_err(), "{s}");
        }
        let claude = |name: &str| selection(&json!(name), root.path(), root.path());
        let default = claude("claude/claude-opus-5-6").unwrap();
        assert_eq!(default.profile, Profile::Claude(None));
        assert_eq!(default.model, "claude-opus-5-6");
        assert!(claude("claude-work/opus").is_err());
        fs::write(root.path().join("work.settings.json"), "{}").unwrap();
        assert_eq!(
            claude("claude-work/opus").unwrap().profile,
            Profile::Claude(Some("work".into()))
        );
        assert!(claude("claude-/opus").is_err());
        assert!(claude("claude/--resume").is_err());
    }
    #[test]
    fn strict_text_input() {
        assert_eq!(
            prompt(&json!([{"role":"user","content":[{"type":"input_text","text":"hi"}]}]))
                .unwrap(),
            "hi"
        );
        assert!(prompt(&json!([{"role":"system","content":"override"}])).is_err());
        assert!(prompt(
            &json!([{"role":"user","content":[{"type":"input_image","image_url":"data"}]}])
        )
        .is_err());
    }
}
