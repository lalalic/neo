//! The Orchestrator's local Codex conversation runner.
//! Generic `/v1` model traffic remains owned by the existing Models transport.
use crate::{store::codex_id, Result};
const ORCHESTRATOR_ROLE: &str = include_str!("../../../agents/orchestrator.agent.md");
/// The Codex API calls the instant (no reasoning) effort "none".
const ORCHESTRATOR_REASONING_EFFORT: &str = "none";
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        mpsc::{self, Receiver},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

/// The service owns a long-running, single local Codex app-server, not a new
/// executable per speech or phone turn. All callers share a persisted thread.
pub trait ThreadRunner: Send + Sync {
    fn available(&self) -> bool;
    /// Boot and bind a resident thread without sending any user request.
    fn warm(
        &self,
        _thread: Option<&str>,
        _started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        Ok(())
    }
    fn run(
        &self,
        prompt: &str,
        thread: Option<&str>,
        attachments: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String>;
}

struct Resident {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    backlog: VecDeque<Value>,
    next_id: u64,
    active_thread: Option<String>,
    default_model: String,
}
impl Drop for Resident {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Resident {
    fn write(&mut self, message: Value) -> Result<()> {
        self.stdin
            .write_all(format!("{message}\n").as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|_| "Codex resident service disconnected".to_owned())
    }
    fn recv(&mut self, limit: Duration) -> Result<Value> {
        self.rx
            .recv_timeout(limit)
            .map_err(|_| "Codex resident service timed out/disconnected".into())
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        let start = Instant::now();
        loop {
            let left = Duration::from_secs(35)
                .checked_sub(start.elapsed())
                .ok_or("Codex resident request timed out")?;
            let event = self.recv(left)?;
            if event["id"] == id && event["method"].is_null() {
                if !event["error"].is_null() {
                    return Err("Codex resident rejected request".into());
                }
                return Ok(event["result"].clone());
            }
            // Early item/turn notifications can precede the turn/start receipt.
            if self.backlog.len() < 128 && event["method"].is_string() {
                self.backlog.push_back(event);
            }
        }
    }
    fn resolve_default_model(&mut self, cwd: &Path) -> Result<String> {
        let config = self.request("config/read", json!({"cwd":cwd,"includeLayers":false}))?;
        if let Some(model) = config["config"]["model"].as_str().filter(|m| !m.is_empty()) {
            return Ok(model.to_owned());
        }
        let models = self.request("model/list", json!({"limit":100,"includeHidden":false}))?;
        models["data"]
            .as_array()
            .and_then(|models| models.iter().find(|m| m["isDefault"] == true))
            .and_then(|model| model["model"].as_str())
            .filter(|m| !m.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "Codex default model unavailable".to_owned())
    }
    fn next_event(&mut self, limit: Duration) -> Result<Value> {
        if let Some(event) = self.backlog.pop_front() {
            return Ok(event);
        }
        self.recv(limit)
    }
}

pub struct CodexThreadRunner {
    bin: PathBuf,
    cwd: PathBuf,
    reviewer_home: PathBuf,
    resident: Mutex<Option<Resident>>,
}
impl CodexThreadRunner {
    pub fn from_env(home: &Path, work: &Path) -> Result<Self> {
        let bin = env::var_os("NEO_ORCHESTRATOR_CODEX_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/bin/codex"));
        let cwd = work.to_path_buf();
        crate::input::private_dir(&cwd)?;
        Self::new(bin, cwd)
    }
    pub fn new(bin: PathBuf, cwd: PathBuf) -> Result<Self> {
        if !bin.is_absolute() || !cwd.is_absolute() || !cwd.is_dir() {
            return Err("local Codex executable/working directory not configured".into());
        }
        Ok(Self {
            bin,
            reviewer_home: cwd.join("reviewer-codex"),
            cwd,
            resident: Mutex::new(None),
        })
    }
    // Nested Relay reviewers need their own writable Codex runtime databases.
    // Reference existing authenticated configuration without copying credentials
    // or making the owner's Codex home writable from the agent sandbox.
    fn prepare_reviewer_home(&self) -> Result<()> {
        let source = env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")))
            .ok_or("Codex home unavailable")?;
        crate::input::private_dir(&self.reviewer_home)?;
        fs::set_permissions(&self.reviewer_home, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        if !source.is_dir() {
            return Ok(());
        }
        for entry in fs::read_dir(&source).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let Some(n) = name.to_str() else {
                continue;
            };
            if !matches!(n, "config.toml" | "auth.json" | "AGENTS.md")
                && !n.ends_with(".config.toml")
            {
                continue;
            }
            let original = entry.path();
            if !original.is_file() {
                continue;
            }
            let dest = self.reviewer_home.join(&name);
            match fs::symlink_metadata(&dest) {
                Ok(meta)
                    if meta.file_type().is_symlink()
                        && fs::read_link(&dest).ok().as_ref() == Some(&original) => {}
                Ok(_) => return Err("Unexpected nested reviewer configuration entry".into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    symlink(&original, &dest).map_err(|e| e.to_string())?
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
    fn spawn(&self) -> Result<Resident> {
        self.prepare_reviewer_home()?;
        let mut child = Command::new(&self.bin)
            .arg("-c")
            .arg("model_provider=\"openai\"")
            .arg("-c")
            .arg(format!(
                "model_reasoning_effort=\"{ORCHESTRATOR_REASONING_EFFORT}\""
            ))
            .args(["app-server", "--stdio"])
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "cannot launch resident Codex app-server")?;
        let stdin = child.stdin.take().ok_or("missing Codex resident stdin")?;
        let stdout = child.stdout.take().ok_or("missing Codex resident stdout")?;
        let (tx, rx) = mpsc::sync_channel(256);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.len() > 1_048_576 {
                    break;
                }
                if let Ok(value) = serde_json::from_str(&line) {
                    if tx.send(value).is_err() {
                        break;
                    }
                }
            }
        });
        let mut resident = Resident {
            child,
            stdin,
            rx,
            backlog: VecDeque::new(),
            next_id: 0,
            active_thread: None,
            default_model: String::new(),
        };
        resident.request(
            "initialize",
            json!({"clientInfo":{"name":"neo-orchestrator","version":"1"}}),
        )?;
        resident.write(json!({"jsonrpc":"2.0","method":"initialized","params":{}}))?;
        // Resume otherwise restores the old thread's model, ignoring the
        // configured default. Resolve it once per resident app-server.
        resident.default_model = resident.resolve_default_model(&self.cwd)?;
        Ok(resident)
    }
    fn ensure_thread(
        &self,
        resident: &mut Resident,
        thread: Option<&str>,
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        if resident.active_thread.is_none() || resident.active_thread.as_deref() != thread {
            let result = if let Some(id) = thread {
                resident.request(
                    "thread/resume",
                    json!({"threadId":id,
                    "developerInstructions":ORCHESTRATOR_ROLE,
                    "model":resident.default_model,
                    "cwd":self.cwd, "sandbox":"workspace-write", "approvalPolicy":"never",
                    "config":{"model_reasoning_effort":ORCHESTRATOR_REASONING_EFFORT,"sandbox_workspace_write.network_access":true,"shell_environment_policy.set.CODEX_HOME":self.reviewer_home}}),
                )?
            } else {
                resident.request(
                    "thread/start",
                    json!({"developerInstructions":ORCHESTRATOR_ROLE,
                    "model":resident.default_model,
                    "cwd":self.cwd, "sandbox":"workspace-write", "approvalPolicy":"never",
                    "config":{"model_reasoning_effort":ORCHESTRATOR_REASONING_EFFORT,"sandbox_workspace_write.network_access":true,"shell_environment_policy.set.CODEX_HOME":self.reviewer_home}}),
                )?
            };
            if result["model"] != resident.default_model
                || result["reasoningEffort"] != ORCHESTRATOR_REASONING_EFFORT
            {
                return Err("Codex resident model/effort mismatch".into());
            }
            let id = result["thread"]["id"]
                .as_str()
                .or_else(|| result["threadId"].as_str())
                .filter(|id| codex_id(id))
                .ok_or("Codex resident failed to provide thread identity")?;
            if thread.is_some_and(|old| old != id) {
                return Err("Codex resident thread identity conflict".into());
            }
            // Durable mapping before accepting a turn means restart recovers
            // the exact same session, not an unrelated new conversation.
            started(id)?;
            resident.active_thread = Some(id.to_owned());
            eprintln!(
                "[orchestrator-codex] bound model={} effort={}",
                resident.default_model, ORCHESTRATOR_REASONING_EFFORT
            );
        } else if let Some(id) = thread {
            started(id)?;
        }
        Ok(())
    }
    fn run_resident(
        &self,
        resident: &mut Resident,
        prompt: &str,
        thread: Option<&str>,
        attachments: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        self.ensure_thread(resident, thread, started)?;
        let id = resident
            .active_thread
            .as_deref()
            .ok_or("missing local Codex thread")?
            .to_owned();
        let mut input = vec![json!({"type":"text","text":prompt})];
        for path in attachments {
            input.push(json!({"type":"localImage","path":path}));
        }
        // The app-server's outputSchema enforces the reply envelope at model
        // decoding time. User prompts such as "reply with the number only"
        // must not override the persistent delivery contract.
        let reply_schema = json!({
            "type": "object", "additionalProperties": false,
            "required": ["schema", "message", "control"],
            "properties": {
                "schema": {"type": "string", "enum": ["neo.orchestrator.reply.v1"]},
                "message": {"type": "object", "additionalProperties": false,
                    "required": ["text", "level", "needs", "jobId"],
                    "properties": {
                        "text": {"type": "string"},
                        "level": {"type": "string", "enum": ["info", "attention"]},
                        "needs": {"type": "string", "enum": ["none", "phone", "work_node", "retry"]},
                        "jobId": {"type": ["string","null"]}
                    }
                },
                "control": {"type":"null"}
            }
        });
        let result = resident.request(
            "turn/start",
            json!({"threadId":id,"input":input,
            "outputSchema":reply_schema,
            "model":resident.default_model,
            "effort":ORCHESTRATOR_REASONING_EFFORT,
            "cwd":self.cwd,"sandboxPolicy":{"type":"workspaceWrite","writableRoots":[self.cwd],"networkAccess":true},"approvalPolicy":"never"}),
        )?;
        let turn = result["turn"]["id"]
            .as_str()
            .or_else(|| result["turnId"].as_str())
            .filter(|t| codex_id(t))
            .ok_or("Codex resident returned no turn identity")?
            .to_owned();
        let mut answer = String::new();
        let mut job_readbacks = std::collections::HashSet::new();
        let started_at = Instant::now();
        loop {
            let remaining = Duration::from_secs(1800)
                .checked_sub(started_at.elapsed())
                .ok_or("Codex resident turn timed out")?;
            let message = resident.next_event(remaining)?;
            let method = message["method"].as_str().unwrap_or("");
            let params = &message["params"];
            let target = params["turnId"]
                .as_str()
                .or_else(|| params["turn"]["id"].as_str());
            if target != Some(turn.as_str()) {
                continue;
            }
            match method {
                "item/completed" if params["item"]["type"] == "commandExecution" => {
                    if let Some(id) = verified_job_readback(&params["item"]) {
                        job_readbacks.insert(id);
                    }
                }
                "item/completed" if params["item"]["type"] == "agentMessage" => {
                    if let Some(text) = params["item"]["text"].as_str() {
                        if text.len() > 24000 {
                            return Err("Codex resident reply too large".into());
                        }
                        answer = text.into();
                    }
                }
                "turn/completed" | "turn/complete" => {
                    if params["turn"]["status"] == "failed" || answer.is_empty() {
                        return Err("Codex resident turn did not return verified answer".into());
                    }
                    if let Ok(envelope) = crate::orchestrator::parse_envelope(&answer) {
                        if let Some(id) = envelope["message"]["jobId"].as_str() {
                            if !job_readbacks.contains(id) {
                                return Err(
                                    "Job ID not verified by agent's successful Relay job show"
                                        .into(),
                                );
                            }
                        }
                    }
                    return Ok(answer);
                }
                "turn/failed" | "turn/error" => return Err("Codex resident turn failed".into()),
                _ => {}
            }
        }
    }
}
// Observe the actual tool result in the same native turn, not a model claim.
fn verified_job_readback(item: &Value) -> Option<String> {
    if item["status"] != "completed" || item["exitCode"].as_i64() != Some(0) {
        return None;
    }
    let command = item["command"].as_str()?;
    if !command.contains("agents-relay") || !command.contains("job show") {
        return None;
    }
    let output = item["aggregatedOutput"].as_str()?;
    let job: Value = serde_json::from_str(output.trim()).ok()?;
    let id = job["id"].as_str()?;
    if id.is_empty()
        || id.len() > 64
        || !id.bytes().all(|b| b.is_ascii_digit())
        || job["repository"].as_str().is_none()
        || !job["projectRoot"]
            .as_str()
            .is_some_and(|p| p.starts_with('/'))
    {
        return None;
    }
    Some(id.to_owned())
}

impl ThreadRunner for CodexThreadRunner {
    fn warm(
        &self,
        thread: Option<&str>,
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        if !self.available() {
            return Err("local Codex executable unavailable".into());
        }
        if thread.is_some_and(|id| !codex_id(id)) {
            return Err("invalid local Codex thread".into());
        }
        let mut slot = self
            .resident
            .lock()
            .map_err(|_| "resident Codex mutex poisoned")?;
        if slot.is_none() {
            *slot = Some(self.spawn()?);
        }
        // Warm the long-lived Codex *process*, not an empty conversation.
        // Codex app-server may return a Thread ID before creating a durable
        // rollout file. Persisting that unmaterialized ID makes the next
        // launchd restart fail `thread/resume` (no rollout found).
        // A new thread is started by the first real accepted user turn.
        let Some(thread) = thread else {
            return Ok(());
        };
        let result = self.ensure_thread(slot.as_mut().unwrap(), Some(thread), started);
        if result.is_err() {
            *slot = None;
        }
        result
    }
    fn available(&self) -> bool {
        use std::os::unix::fs::PermissionsExt;
        self.bin
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    fn run(
        &self,
        prompt: &str,
        thread: Option<&str>,
        attachments: &[PathBuf],
        started: &mut dyn FnMut(&str) -> Result<()>,
    ) -> Result<String> {
        if !self.available() {
            return Err("local Codex executable unavailable".into());
        }
        if thread.is_some_and(|id| !codex_id(id)) {
            return Err("invalid local Codex thread".into());
        }
        if attachments.len() > 4 || attachments.iter().any(|p| !p.is_absolute()) {
            return Err("invalid Codex attachment paths".into());
        }
        let mut lock = self
            .resident
            .lock()
            .map_err(|_| "Codex resident lock poisoned")?;
        if lock.is_none() {
            *lock = Some(self.spawn()?);
        }
        let answer =
            self.run_resident(lock.as_mut().unwrap(), prompt, thread, attachments, started);
        if answer.is_err() {
            *lock = None;
        } // next request reconnects safely; uncertain turns never replay
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_design_markcut_is_a_live_session_not_a_relay_job() {
        let skill = include_str!("../../../skills/design-markcut/SKILL.md");
        for phrase in [
            "design-markcut",
            "#design-markcut",
            "Design Markcut",
            "进入 Markcut 设计模式",
        ] {
            assert!(
                ORCHESTRATOR_ROLE.contains(phrase),
                "missing orchestrator trigger: {phrase}"
            );
        }
        assert!(ORCHESTRATOR_ROLE.contains("execute its WebHelm Design"));
        assert!(skill.contains("helpers.design_mode.enter()"));
        assert!(skill.contains("helpers.design_mode.status()"));
        assert!(skill.contains("window.markcutPreview"));
        assert!(skill.contains("not a software hotfix, Relay Job"));
        assert!(skill.contains("Do **not** stop a"));
    }
    #[test]
    fn job_receipt_requires_successful_readback_and_identity() {
        let mut item = json!({"status":"completed","exitCode":0,"command":"agents-relay job show --id 777","aggregatedOutput":"{\"id\":\"777\",\"repository\":\"neo\",\"projectRoot\":\"/tmp/neo\"}"});
        assert_eq!(verified_job_readback(&item).as_deref(), Some("777"));
        item["exitCode"] = json!(1);
        assert!(verified_job_readback(&item).is_none());
        item["exitCode"] = json!(0);
        item["command"] = json!("echo fake");
        assert!(verified_job_readback(&item).is_none());
    }
    #[test]
    fn rejects_missing_executable_or_cwd() {
        assert!(CodexThreadRunner::new(PathBuf::from("relative"), PathBuf::from("/tmp")).is_err());
        let runner =
            CodexThreadRunner::new(PathBuf::from("/tmp/missing-codex"), PathBuf::from("/tmp"))
                .unwrap();
        assert!(!runner.available());
    }
}
