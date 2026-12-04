//! Existing WebHelm CLI Actions own the browser. No browser pool or browser
//! protocol implementation is embedded in Models.
use crate::{
    input::private_dir,
    store::{project_id, thread_id},
    Result,
};
use serde_json::{json, Value};
use std::{
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThreadState {
    Running,
    Completed,
    Timeout,
    Maximum,
    RateLimit,
    Unexpected,
}
impl ThreadState {
    fn parse(value: &Value) -> Result<Self> {
        match value["state"].as_str() {
            Some("running") => Ok(Self::Running),
            Some("completed") => Ok(Self::Completed),
            Some("timeout") => Ok(Self::Timeout),
            Some("maximum") => Ok(Self::Maximum),
            Some("rate-limit") => Ok(Self::RateLimit),
            Some("unexpected") => Ok(Self::Unexpected),
            _ => Err("invalid WebHelm thread state".into()),
        }
    }
}

pub struct Handoff<'a> {
    pub previous: &'a str,
    pub project: Option<&'a str>,
    pub response: &'a str,
    pub next_seq: usize,
    pub enforcement: &'a str,
    pub thinking: Option<&'a str>,
    pub single_envelope: bool,
}
pub trait Submission: Send {
    fn receipt(&self) -> &Value;
    fn heartbeat(&self) -> Result<()> {
        Ok(())
    }
    fn get_thread_state(&self) -> Result<ThreadState> {
        Ok(ThreadState::Unexpected)
    }
    fn continue_turn(&self, _response: &str, _attempt: usize) -> Result<bool> {
        Err("same-thread continuation is unavailable".into())
    }
    fn handoff(&mut self, _context: &Handoff<'_>) -> Result<()> {
        Err("thread handoff is unavailable".into())
    }
    fn remind(
        &self,
        _response: &str,
        _next_seq: usize,
        _attempt: usize,
        _single_envelope: bool,
    ) -> Result<bool> {
        Err("same-thread recovery is unavailable".into())
    }
}
pub trait Transport: Send + Sync {
    fn submit(
        &self,
        thread: Option<&str>,
        project: Option<&str>,
        prompt: &str,
        enforcement: &str,
        files: &[PathBuf],
        response: &str,
        thinking: Option<&str>,
        resume_takeover: bool,
    ) -> Result<Box<dyn Submission>>;
}
pub struct WebHelm {
    binary: PathBuf,
    temp: PathBuf,
    project: Option<String>,
    platform: String,
    app: String,
    hold: bool,
    serialize: bool,
    new_thread: Mutex<()>,
}
pub struct Held {
    binary: PathBuf,
    temp: PathBuf,
    session: Option<String>,
    receipt: Value,
    platform: String,
}
fn command(binary: &Path, temp: &Path, args: &[String]) -> Result<Value> {
    command_timeout(binary, temp, args, 300)
}
fn command_timeout(binary: &Path, temp: &Path, args: &[String], seconds: u64) -> Result<Value> {
    let output = tempfile::NamedTempFile::new_in(temp).map_err(|e| e.to_string())?;
    let errors = tempfile::NamedTempFile::new_in(temp).map_err(|e| e.to_string())?;
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(output.reopen().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(errors.reopen().map_err(|e| e.to_string())?))
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > Duration::from_secs(seconds)
            || output
                .as_file()
                .metadata()
                .map_err(|e| e.to_string())?
                .len()
                > 2 * 1024 * 1024
            || errors
                .as_file()
                .metadata()
                .map_err(|e| e.to_string())?
                .len()
                > 2 * 1024 * 1024
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(
                "WebHelm command timeout or output bound; submission status uncertain".into(),
            );
        }
        thread::sleep(Duration::from_millis(30));
    };
    let mut bytes = Vec::new();
    output
        .reopen()
        .map_err(|e| e.to_string())?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("WebHelm output bound exceeded".into());
    }
    let parsed: Value =
        serde_json::from_slice(&bytes).map_err(|_| "WebHelm returned invalid JSON")?;
    if !status.success() || parsed["ok"] == false || parsed["result"]["ok"] == false {
        let error = parsed["result"]["error"]
            .as_str()
            .or_else(|| parsed["error"].as_str())
            .unwrap_or("WebHelm action failed");
        return Err(error.chars().take(300).collect());
    }
    Ok(parsed
        .pointer("/result/value")
        .or_else(|| parsed.get("result"))
        .unwrap_or(&parsed)
        .clone())
}
fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}
fn close(binary: &Path, temp: &Path, session: &str) {
    if let Err(e) = command(binary, temp, &strings(&["session", "stop", session])) {
        eprintln!("[models] WebHelm cleanup failed: {e}");
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            close(&self.binary, &self.temp, session)
        }
    }
}
// Recover only from the URL in the original caller-owned Session after Send.
impl Held {
    fn observe_url(&self) -> Result<Value> {
        let session = self.session.as_deref().ok_or("no owned session")?;
        let mut file = tempfile::NamedTempFile::new_in(&self.temp).map_err(|e| e.to_string())?;
        file.write_all(b"return (await page_info()).url;")
            .map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        let r = command_timeout(
            &self.binary,
            &self.temp,
            &strings(&[
                "session",
                "exec",
                session,
                "--code-file",
                file.path().to_str().ok_or("invalid temp path")?,
            ]),
            35,
        )?;
        if r["ok"] != true {
            return Err("owned browser URL observation not verified".into());
        }
        Ok(r["value"].clone())
    }
    fn recover_receipt(&self, project: Option<&str>) -> Result<Value> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(90) {
            if let Ok(observed) = self.observe_url() {
                if let Some((id, url)) = verified_thread_url(&observed, project) {
                    return Ok(
                        json!({"status":"submitted","thread_id":id,"thread_url":url,"project_id":project,"verified_by":"same-session-recovery"}),
                    );
                }
            }
            self.heartbeat()?;
            thread::sleep(Duration::from_secs(2));
        }
        Err("Send clicked; original Thread ID still unconfirmed; no resend".into())
    }
}
fn verified_thread_url(value: &Value, project: Option<&str>) -> Option<(String, String)> {
    let mut u = Url::parse(value.as_str()?).ok()?;
    if u.scheme() != "https"
        || u.host_str() != Some("chatgpt.com")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let p = u
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let id = match (p.as_slice(), project) {
        (["c", id], None) => *id,
        (["g", scope, "c", id], Some(project))
            if *scope == project || scope.starts_with(&format!("{project}-")) =>
        {
            *id
        }
        _ => return None,
    };
    if !thread_id(id) || id.starts_with("local-") {
        return None;
    }
    let id = id.to_owned();
    u.set_query(None);
    u.set_fragment(None);
    Some((id, u.to_string()))
}
// Only delivery uses a prompt; recovery readiness opens only the plain Thread URL.
fn recovery_config(
    thread: &str,
    response: &str,
    next_seq: usize,
    attempt: usize,
    single_envelope: bool,
) -> Value {
    let cadence = if single_envelope {
        "Preserve the existing Orchestrator single-envelope JSON contract: publish only the complete envelope when ready, never partial fragments."
    } else {
        "**EVERY 5 MINUTES OR SOONER, publish actual progress or partial results via reply.text and continue working. NEVER go more than 5 MINUTES between reply.text reports while executing.**"
    };
    let reporting = if single_envelope && next_seq > 1 {
        format!("The complete Orchestrator envelope was already accepted at reply/models/{response}. Do not publish another reply.text.")
    } else {
        format!("Publish remaining actual progress/result text to reply/models/{response} using reply.text, seq={next_seq}, with data={{\"seq\":{next_seq},\"text\":\"actual result\"}}; increment seq for further fragments only when permitted by the reply contract. Do not repeat accepted fragments; skip reply.text if all final text was already accepted.")
    };
    let message=format!("Continue the existing request {response} from your current progress, including any required tool calls or reading attachments. Do not repeat completed actions or report completion prematurely. {cadence} {reporting} When the entire task is complete, publish reply.completed separately with data={{}}. If unrecoverable failure prevents completion, publish reply.failed with data={{\"error\":\"actual reason\"}} instead. Verify all publish receipts. Report via Events Bus only, not chat.");

    json!({"thread_id":thread,"message":message,"thinking_level":"","mergeable":false,"idempotency_key":format!("{response}-recovery-{attempt}")})
}
impl Submission for Held {
    fn receipt(&self) -> &Value {
        &self.receipt
    }
    fn heartbeat(&self) -> Result<()> {
        if let Some(session) = &self.session {
            command(
                &self.binary,
                &self.temp,
                &strings(&["session", "heartbeat", session]),
            )?;
        }
        Ok(())
    }
    fn get_thread_state(&self) -> Result<ThreadState> {
        let Some(session) = self.session.as_deref() else {
            return Ok(ThreadState::Unexpected);
        };
        let thread = self.receipt["thread_id"]
            .as_str()
            .ok_or("no verified thread")?;
        let config = json!({"thread_id":thread});
        let mut f = tempfile::NamedTempFile::new_in(&self.temp).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, &config).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        let result = command_timeout(
            &self.binary,
            &self.temp,
            &strings(&[
                "platform",
                "run",
                &self.platform,
                "get_thread_state",
                "--session-id",
                session,
                "--config",
                f.path().to_str().ok_or("invalid temp path")?,
            ]),
            35,
        )?;
        ThreadState::parse(&result)
    }
    fn continue_turn(&self, response: &str, attempt: usize) -> Result<bool> {
        let thread = self.receipt["thread_id"]
            .as_str()
            .ok_or("no verified thread")?;
        self.send_recovery(json!({
            "thread_id":thread, "message":"continue", "thinking_level":"",
            "mergeable":false, "idempotency_key":format!("{response}-recovery-{attempt}")
        }))
    }
    fn handoff(&mut self, context: &Handoff<'_>) -> Result<()> {
        let session = self.session.as_deref().ok_or("no owned session")?;
        if self.receipt["thread_id"] != context.previous {
            return Err("handoff predecessor does not match submission".into());
        }
        let config = handoff_config(context)?;
        let mut receipt = self.run_action("new-thread", &config, session)?;
        if receipt["status"] == "submitted"
            && receipt["receipt_pending"] == true
            && receipt["verified_by"] == "send-clicked"
        {
            receipt = self.recover_receipt(context.project)?;
        }
        verify_successor(&receipt, context.previous, context.project)?;
        self.receipt = receipt;
        Ok(())
    }
    fn remind(
        &self,
        response: &str,
        next_seq: usize,
        attempt: usize,
        single_envelope: bool,
    ) -> Result<bool> {
        let thread = self.receipt["thread_id"]
            .as_str()
            .ok_or("no verified thread")?;
        self.send_recovery(recovery_config(
            thread,
            response,
            next_seq,
            attempt,
            single_envelope,
        ))
    }
}

fn handoff_config(context: &Handoff<'_>) -> Result<Value> {
    if !thread_id(context.previous)
        || !crate::store::response_id(context.response)
        || context.next_seq == 0
        || context.project.is_some_and(|p| !project_id(p))
    {
        return Err("invalid handoff context".into());
    }
    let old_url = match context.project {
        Some(p) => format!("https://chatgpt.com/g/{p}/c/{}", context.previous),
        None => format!("https://chatgpt.com/c/{}", context.previous),
    };
    let reporting = if context.single_envelope && context.next_seq > 1 {
        format!("The complete envelope at reply/models/{} was already accepted. Do not publish another reply.text; publish only the appropriate terminal event.",context.response)
    } else {
        format!("Continue reporting to reply/models/{} starting at reply.text seq={}. Do not repeat accepted fragments; if all final text was already accepted, publish only the remaining terminal event.",context.response,context.next_seq)
    };
    let message = format!("Continue the unfinished task from the previous conversation:\n\n{old_url}\n\nRecover the task context and current progress. Continue from where it stopped. Do not repeat completed work. {reporting}");
    let enforcement = if context.single_envelope && context.next_seq > 1 {
        // The original complete-envelope contract is retained, with an
        // explicit recovery exception: that envelope has already arrived.
        format!("{}\nRecovery: reply.text seq=1 already accepted. Do not send more text reports; only the terminal event remains.",context.enforcement)
    } else {
        context
            .enforcement
            .replacen("\"seq\":1", &format!("\"seq\":{}", context.next_seq), 1)
    };
    if enforcement.encode_utf16().count() > 1500 {
        return Err("handoff enforcement_context exceeds WebHelm limit".into());
    }
    let mut config = json!({"message":message,"enforcement_context":enforcement,
        "source_thread_id":context.previous,"mode":"chat","temporary":false,
        "recover_thread_receipt":true});
    if let Some(p) = context.project {
        config["project_id"] = json!(p);
    }
    if let Some(t) = context.thinking {
        config["thinking_level"] = json!(t);
    }
    Ok(config)
}

pub(crate) fn verify_successor(
    receipt: &Value,
    previous: &str,
    project: Option<&str>,
) -> Result<()> {
    let id = receipt["thread_id"]
        .as_str()
        .filter(|s| thread_id(s) && *s != previous)
        .ok_or("handoff returned no distinct successor ID")?;
    if receipt["status"] != "submitted"
        || !verified_thread_url(&receipt["thread_url"], project).is_some_and(|(t, _)| t == id)
        || receipt["project_id"].as_str() != project
        || !receipt["verified_by"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    {
        return Err("handoff successor receipt unverified; no resend".into());
    }
    Ok(())
}

impl Held {
    fn run_action(&self, name: &str, config: &Value, session: &str) -> Result<Value> {
        let mut f = tempfile::NamedTempFile::new_in(&self.temp).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, config).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        command(
            &self.binary,
            &self.temp,
            &strings(&[
                "platform",
                "run",
                &self.platform,
                name,
                "--session-id",
                session,
                "--config",
                f.path().to_str().ok_or("invalid temp path")?,
            ]),
        )
    }
    fn send_recovery(&self, mut config: Value) -> Result<bool> {
        let session = self.session.as_deref().ok_or("no owned session")?;
        let thread = self.receipt["thread_id"]
            .as_str()
            .ok_or("no verified thread")?;
        if let Some(p) = self.receipt["project_id"].as_str() {
            config["project_id"] = json!(p);
        }
        let r = self.run_action("new-turn", &config, session)?;
        if r["status"] == "not_ready" {
            return Ok(false);
        }
        if r["status"] != "submitted"
            || r["thread_id"] != thread
            || !r["verified_by"].as_str().is_some_and(|v| !v.is_empty())
        {
            return Err("same-thread recovery submission unconfirmed".into());
        }
        Ok(true)
    }
}
impl WebHelm {
    pub fn from_env(home: &Path, base: &Path) -> Result<Self> {
        let cfg = neo_paths::NeoPaths::for_home(home)?
            .service_config()
            .join("models/chatgpt-project.json");
        let project = match crate::store::read(&cfg)? {
            None => None,
            Some(v) => {
                let id = v["project_id"]
                    .as_str()
                    .filter(|s| {
                        s.len() == 36
                            && s.starts_with("g-p-")
                            && s[4..].bytes().all(|b| b.is_ascii_alphanumeric())
                    })
                    .ok_or("Invalid Neo model ChatGPT Project ID")?;
                Some(id.to_owned())
            }
        };
        let temp = base.join("tmp");
        private_dir(&temp)?;
        let binary = env::var_os("NEO_MODELS_WEBHELM_COMMAND")
            .map(PathBuf::from)
            .unwrap_or(home.join(".local/bin/webhelm"));
        Ok(Self {
            binary,
            temp,
            project,
            platform: env::var("NEO_MODEL_WEBHELM_PLATFORM").unwrap_or("chatgpt".into()),
            app: env::var("NEO_MODEL_APP_MENTION").unwrap_or_default(),
            hold: env::var("NEO_MODEL_HOLD_CHATGPT_SESSION").as_deref() != Ok("0"),
            serialize: env::var("NEO_MODEL_SERIAL_NEW_THREAD").as_deref() != Ok("0"),
            new_thread: Mutex::new(()),
        })
    }
    fn open(&self, url: &str) -> Result<String> {
        let r = command(
            &self.binary,
            &self.temp,
            &strings(&["session", "start", "--url", url]),
        )?;
        let id = r["session_id"]
            .as_str()
            .filter(|s| {
                s.len() == 16
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            })
            .ok_or("WebHelm session start returned invalid session ID")?;
        if r["workspace"] != "WebHelm" {
            close(&self.binary, &self.temp, id);
            return Err("Model transport requires the default WebHelm workspace".into());
        }
        Ok(id.to_owned())
    }
    fn action(
        &self,
        action: &str,
        config: &Value,
        session: Option<&str>,
        auto: bool,
    ) -> Result<Value> {
        let mut f = tempfile::NamedTempFile::new_in(&self.temp).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, config).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        let mut args = strings(&["platform", "run", &self.platform, action]);
        if auto {
            args.push("--auto-session".into())
        } else if let Some(s) = session {
            args.extend(strings(&["--session-id", s]));
        }
        args.extend(strings(&[
            "--config",
            f.path().to_str().ok_or("invalid temp path")?,
        ]));
        command(&self.binary, &self.temp, &args)
    }
}
// Observe transient unavailable states before the first resumed submission.
// A timeout still needs the new execution binding in its actual Resume prompt;
// never substitute an old response's generic "continue" during initial takeover.
fn prepare_resume(
    thread: &str,
    mut action: impl FnMut(&str) -> Result<Value>,
    mut wait: impl FnMut() -> Result<()>,
) -> Result<()> {
    for attempt in 0..3 {
        let state = ThreadState::parse(&action("get_thread_state")?)?;
        match state {
            ThreadState::Running => {
                let receipt = action("stop_conversation")?;
                if receipt["thread_id"] != thread ||
                    !matches!(receipt["status"].as_str(), Some("stopped" | "already_stopped")) {
                    return Err("resume stop outcome unverified; no new turn".into());
                }
                return Ok(());
            }
            ThreadState::Completed | ThreadState::Timeout => return Ok(()),
            ThreadState::RateLimit | ThreadState::Unexpected if attempt < 2 => wait()?,
            _ => return Err(format!("resume thread not ready: {state:?}; no new turn")),
        }
    }
    unreachable!()
}
impl Transport for WebHelm {
    fn submit(
        &self,
        thread: Option<&str>,
        project: Option<&str>,
        prompt: &str,
        enforcement: &str,
        files: &[PathBuf],
        response: &str,
        thinking: Option<&str>,
        resume_takeover: bool,
    ) -> Result<Box<dyn Submission>> {
        if files.len() > 4 || files.iter().any(|p| !p.is_absolute()) {
            return Err("invalid ChatGPT attachment paths".into());
        }
        let _serial = if thread.is_none() && self.serialize {
            Some(
                self.new_thread
                    .lock()
                    .map_err(|_| "WebHelm serialization lock poisoned")?,
            )
        } else {
            None
        };
        let project = if thread.is_none() {
            self.project.as_deref()
        } else {
            project
        };
        if project.is_some_and(|p| !project_id(p)) {
            return Err("invalid ChatGPT project".into());
        }
        if thread.is_some_and(|t| !thread_id(t)) {
            return Err("invalid ChatGPT thread".into());
        }
        let url = thread
            .map(|t| format!("https://chatgpt.com/c/{t}"))
            .unwrap_or("https://chatgpt.com/".into());
        let session = if self.hold {
            Some(self.open(&url)?)
        } else {
            None
        };
        let mut held = Held {
            binary: self.binary.clone(),
            temp: self.temp.clone(),
            session,
            receipt: Value::Null,
            platform: self.platform.clone(),
        };
        // Explicit managed Resume only. The same owned browser Session is
        // used for observation, a single verified Stop, and the new turn.
        if resume_takeover {
            let t = thread.ok_or("resume takeover requires an existing thread")?;
            let session = held.session.as_deref().ok_or("resume takeover requires an owned session")?;
            let state_config = json!({"thread_id":t});
            prepare_resume(t, |action| self.action(action, &state_config, Some(session), false), || {
                held.heartbeat()?;
                thread::sleep(Duration::from_secs(10));
                Ok(())
            })?;
        }
        let mut config = json!({"message":prompt,"enforcement_context":enforcement});
        if let Some(level) = thinking {
            config["thinking_level"] = json!(level);
        }
        if let Some(p) = project {
            config["project_id"] = json!(p)
        }
        if !self.app.is_empty() {
            config["app"] = json!(self.app)
        }
        if let Some(t) = thread {
            config["thread_id"] = json!(t);
            config["mergeable"] = json!(false);
            config["idempotency_key"] = json!(response);
            if !files.is_empty() {
                config["file"] = json!(files)
            }
            let receipt = self.action("new-turn", &config, held.session.as_deref(), false)?;
            let valid = if held.session.is_some() {
                receipt["status"] == "submitted"
                    && receipt["thread_id"] == t
                    && receipt["verified_by"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty())
            } else {
                receipt["status"] == "queued"
                    && receipt["queue_id"].as_str().is_some_and(|s| !s.is_empty())
            };
            if !valid {
                return Err("new-turn returned no verified direct or durable queue receipt".into());
            }
            held.receipt = receipt;
            if let Some(p) = project {
                held.receipt["project_id"] = json!(p);
            }
        } else {
            config["mode"] = json!("chat");
            config["temporary"] = json!(false);
            if held.session.is_some() {
                config["recover_thread_receipt"] = json!(true);
            }
            // The existing new-thread Action receives image references in the
            // user prompt; subsequent turns use its supported file field.
            let mut receipt = self.action(
                "new-thread",
                &config,
                held.session.as_deref(),
                held.session.is_none(),
            )?;
            if receipt["status"] == "submitted"
                && receipt["receipt_pending"] == true
                && receipt["verified_by"] == "send-clicked"
                && held.session.is_some()
            {
                receipt = held.recover_receipt(project)?;
            }
            let id = receipt["thread_id"]
                .as_str()
                .filter(|s| thread_id(s))
                .ok_or("new-thread returned no verified thread ID")?;
            if receipt["status"] != "submitted"
                || !verified_thread_url(&receipt["thread_url"], project)
                    .is_some_and(|(thread, _)| thread == id)
            {
                return Err("new-thread returned no verified submission receipt".into());
            }
            if let Some(p) = project {
                if receipt["project_id"] != p {
                    return Err("new-thread did not verify configured project".into());
                }
            }
            held.receipt = receipt;
        }
        Ok(Box::new(held))
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn resume_stops_only_running_and_requires_verified_receipt() {
        for (state, should_stop, success) in [
            ("running", true, true), ("completed", false, true),
            ("timeout", false, true), ("maximum", false, false),
            ("rate-limit", false, false), ("unexpected", false, false),
        ] {
            let mut calls = vec![];
            let result = prepare_resume("fixture_thread", |action| {
                calls.push(action.to_owned());
                Ok(if action == "get_thread_state" { json!({"state":state}) }
                   else { json!({"thread_id":"fixture_thread","status":"stopped"}) })
            }, || Ok(()));
            assert_eq!(result.is_ok(), success, "{state}");
            assert_eq!(calls.iter().filter(|a| *a == "stop_conversation").count(), usize::from(should_stop));
            assert_eq!(calls.iter().filter(|a| *a == "get_thread_state").count(),
                if matches!(state, "rate-limit" | "unexpected") { 3 } else { 1 });
        }
        let mut calls = vec![];
        let result = prepare_resume("fixture_thread", |action| {
            calls.push(action.to_owned());
            Ok(if action == "get_thread_state" { json!({"state":"running"}) }
               else { json!({"thread_id":"other_thread","status":"stopped"}) })
        }, || Ok(()));
        assert!(result.is_err());
        assert_eq!(calls, ["get_thread_state","stop_conversation"]);
    }
    #[test]
    fn resume_waits_for_transient_rate_limit_then_stops_once() {
        let mut states = ["rate-limit","running"].into_iter();
        let mut stops = 0;
        let mut waits = 0;
        prepare_resume("fixture_thread", |action| {
            if action == "get_thread_state" { Ok(json!({"state":states.next().unwrap()})) }
            else { stops += 1; Ok(json!({"thread_id":"fixture_thread","status":"already_stopped"})) }
        }, || { waits += 1; Ok(()) }).unwrap();
        assert_eq!((stops, waits), (1,1));
    }

    #[test]
    fn recovery_accepts_only_durable_chatgpt_urls() {
        let id = "6b0614ab-8228-83e9-81d3-e675192bc7e1";
        assert_eq!(
            verified_thread_url(
                &json!(format!("https://chatgpt.com/c/{id}?prompt=ignored")),
                None
            ),
            Some((id.to_owned(), format!("https://chatgpt.com/c/{id}")))
        );
        let project = "g-p-example123";
        assert!(verified_thread_url(
            &json!(format!("https://chatgpt.com/g/{project}-slug/c/{id}")),
            Some(project)
        )
        .is_some());
        for url in [
            "https://chatgpt.com/c/local-chatgpt%3A12345678",
            "https://chatgpt.com/c/local-chatgpt-12345678",
            "https://evil.example/c/fixture_thread_123",
            "https://chatgpt.com/?prompt=hi",
        ] {
            assert!(verified_thread_url(&json!(url), None).is_none(), "{url}");
        }
        assert!(verified_thread_url(
            &json!(format!("https://chatgpt.com/g/g-p-other123/c/{id}")),
            Some(project)
        )
        .is_none());
    }

    #[test]
    fn recovery_uses_standard_new_turn_input_and_unique_key() {
        let response = format!("resp_{}", "a".repeat(40));
        let first = recovery_config("thread123456", &response, 1, 1, false);
        let next = recovery_config("thread123456", &response, 2, 2, false);
        assert_eq!(first["thread_id"], "thread123456");
        assert!(first["message"]
            .as_str()
            .unwrap()
            .contains(&format!("reply/models/{response}")));
        assert!(next["message"].as_str().unwrap().contains("seq=2"));
        assert_ne!(first["idempotency_key"], next["idempotency_key"]);
        assert_eq!(first["mergeable"], false);
        assert_eq!(first["thinking_level"], "");
        assert!(first.get("recovery_response_id").is_none());
        assert_eq!(
            first["message"]
                .as_str()
                .unwrap()
                .matches("5 MINUTES")
                .count(),
            2
        );
        let mobile = recovery_config("thread123456", &response, 1, 1, true);
        assert!(mobile["message"]
            .as_str()
            .unwrap()
            .contains("single-envelope JSON contract"));
        assert!(!mobile["message"].as_str().unwrap().contains("5 MINUTES"));
        let terminal = recovery_config("thread123456", &response, 2, 2, true);
        assert!(terminal["message"]
            .as_str()
            .unwrap()
            .contains("Do not publish another reply.text"));
        assert!(!terminal["message"].as_str().unwrap().contains("seq=2"));
    }
    #[test]
    fn strict_thread_state_and_tool_agnostic_handoff() {
        for (wire, state) in [
            ("running", ThreadState::Running),
            ("completed", ThreadState::Completed),
            ("timeout", ThreadState::Timeout),
            ("maximum", ThreadState::Maximum),
            ("rate-limit", ThreadState::RateLimit),
            ("unexpected", ThreadState::Unexpected),
        ] {
            assert_eq!(ThreadState::parse(&json!({"state":wire})).unwrap(), state);
        }
        assert!(ThreadState::parse(&json!(true)).is_err());
        assert!(ThreadState::parse(&json!({"state":"unavailable"})).is_err());
        let response = format!("resp_{}", "a".repeat(40));
        let generic = Handoff {
            previous: "fixture_thread_123",
            project: None,
            response: &response,
            next_seq: 2,
            enforcement: r#"{"seq":1}"#,
            thinking: None,
            single_envelope: false,
        };
        let cfg = handoff_config(&generic).unwrap();
        assert!(cfg["message"]
            .as_str()
            .unwrap()
            .contains("https://chatgpt.com/c/fixture_thread_123"));
        assert!(!cfg["message"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("webhelm"));
        assert_eq!(cfg["enforcement_context"], r#"{"seq":2}"#);
        let mobile = Handoff {
            single_envelope: true,
            project: Some("g-p-fixtureproject"),
            ..generic
        };
        let cfg = handoff_config(&mobile).unwrap();
        assert!(cfg["message"]
            .as_str()
            .unwrap()
            .contains("Do not publish another reply.text"));
        assert!(cfg["enforcement_context"]
            .as_str()
            .unwrap()
            .contains("seq=1 already accepted"));
        assert_eq!(cfg["project_id"], "g-p-fixtureproject");
    }
}
