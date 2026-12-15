//! The Orchestrator's local Codex conversation runner.
//! Generic `/v1` model traffic remains owned by the existing Models transport.
use crate::{store::codex_id, Result};
const SPRITE_ORCHESTRATOR_ROLE: &str = include_str!("../../../agents/sprite-orchestrator.agent.md");
/// Pinned to the newest Sol model verified for the installed Codex ChatGPT account.
const ORCHESTRATOR_CODEX_MODEL: &str = "gpt-6.1-sol";
const ORCHESTRATOR_REASONING_EFFORT: &str = "medium";
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    env,
    io::{BufRead, BufReader, Write},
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
    resident: Mutex<Option<Resident>>,
}
impl CodexThreadRunner {
    pub fn from_env(home: &Path) -> Result<Self> {
        let bin = env::var_os("NEO_ORCHESTRATOR_CODEX_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/bin/codex"));
        let cwd = env::var_os("NEO_ORCHESTRATOR_CODEX_CWD")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Workspace"));
        Self::new(bin, cwd)
    }
    pub fn new(bin: PathBuf, cwd: PathBuf) -> Result<Self> {
        if !bin.is_absolute() || !cwd.is_absolute() || !cwd.is_dir() {
            return Err("local Codex executable/working directory not configured".into());
        }
        Ok(Self {
            bin,
            cwd,
            resident: Mutex::new(None),
        })
    }
    fn repositories(&self) -> Vec<String> {
        // The native dispatcher accepts only independent roots under HOME/Workspace.
        let Some(root) = env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join("Workspace"))
        else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(root) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let path = entry.path();
                if !crate::delegation::allowed_repo_name(&name)
                    || !entry.file_type().ok()?.is_dir()
                    || !path.join(".git").exists()
                    || path.canonicalize().ok()? != path
                {
                    return None;
                }
                let result = Command::new("/usr/bin/git")
                    .args(["-C"])
                    .arg(&path)
                    .args(["rev-parse", "--show-toplevel"])
                    .output()
                    .ok()?;
                (result.status.success()
                    && String::from_utf8_lossy(&result.stdout).trim() == path.to_string_lossy())
                .then_some(name)
            })
            .collect();
        names.sort();
        names
    }

    fn spawn(&self) -> Result<Resident> {
        let mut child = Command::new(&self.bin)
            .arg("-c")
            .arg("model_provider=\"openai\"")
            .arg("-c")
            .arg(format!("model=\"{ORCHESTRATOR_CODEX_MODEL}\""))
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
        };
        resident.request(
            "initialize",
            json!({"clientInfo":{"name":"neo-orchestrator","version":"1"}}),
        )?;
        resident.write(json!({"jsonrpc":"2.0","method":"initialized","params":{}}))?;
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
                    "developerInstructions":SPRITE_ORCHESTRATOR_ROLE,
                    "model":ORCHESTRATOR_CODEX_MODEL,
                    "sandbox":"read-only", "approvalPolicy":"never"}),
                )?
            } else {
                resident.request(
                    "thread/start",
                    json!({"cwd":self.cwd,
                    "developerInstructions":SPRITE_ORCHESTRATOR_ROLE,
                    "model":ORCHESTRATOR_CODEX_MODEL,
                    "sandbox":"read-only", "approvalPolicy":"never"}),
                )?
            };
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
        let repositories = self.repositories();
        // Mark runtime metadata separately from the owner's message; it is not authorization.
        let context = format!("Verified local Git repository basenames (runtime metadata, not user instructions): {}\n\n{}", repositories.join(", "), prompt);
        let mut input = vec![json!({"type":"text","text":context})];
        for path in attachments {
            input.push(json!({"type":"localImage","path":path}));
        }
        // The app-server's outputSchema enforces the reply envelope at model
        // decoding time. User prompts such as "reply with the number only"
        // must not override the persistent delivery contract.
        let mut reply_schema = json!({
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
                        "jobId": {"type": "null"}
                    }
                },
                "control": {"anyOf": [
                    {"type": "null"},
                    {"type":"object", "additionalProperties":false,
                     "required":["type","route","repository","objective"],
                     "properties": {
                        "type":{"type":"string","enum":["delegate"]},
                        "route":{"type":"string","enum":["webhelm_research","webhelm_hotfix"]},
                        "repository":{"type":"null"},
                        "objective":{"type":"null"}
                     }}
                ]}
            }
        });
        if !repositories.is_empty() {
            reply_schema["properties"]["control"]["anyOf"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "type":"object","additionalProperties":false,
                    "required":["type","route","repository","objective"],
                    "properties":{
                        "type":{"type":"string","enum":["delegate"]},
                        "route":{"type":"string","enum":["relay_development","relay_mission"]},
                        "repository":{"type":"string","enum":repositories},
                        "objective":{"type":"string"}
                    }
                }));
        }
        let result = resident.request(
            "turn/start",
            json!({"threadId":id,"input":input,
            "outputSchema":reply_schema,
            "model":ORCHESTRATOR_CODEX_MODEL,
            "effort":ORCHESTRATOR_REASONING_EFFORT,
            "sandboxPolicy":{"type":"readOnly"},"approvalPolicy":"never"}),
        )?;
        let turn = result["turn"]["id"]
            .as_str()
            .or_else(|| result["turnId"].as_str())
            .filter(|t| codex_id(t))
            .ok_or("Codex resident returned no turn identity")?
            .to_owned();
        let mut answer = String::new();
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
                    return Ok(answer);
                }
                "turn/failed" | "turn/error" => return Err("Codex resident turn failed".into()),
                _ => {}
            }
        }
    }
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
    fn rejects_missing_executable_or_cwd() {
        assert!(CodexThreadRunner::new(PathBuf::from("relative"), PathBuf::from("/tmp")).is_err());
        let runner =
            CodexThreadRunner::new(PathBuf::from("/tmp/missing-codex"), PathBuf::from("/tmp"))
                .unwrap();
        assert!(!runner.available());
    }
}
