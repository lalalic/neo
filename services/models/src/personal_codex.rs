//! User-owned, text-only Codex app-server execution for the Personal Model API.
//! Independent process/thread per call, never the resident Sprite Orchestrator.
use crate::{store::codex_id, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: usize = 256 * 1024;
const TURN_TIMEOUT: Duration = Duration::from_secs(300);

struct Rpc {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<Value>,
    id: u64,
    backlog: std::collections::VecDeque<Value>,
}
impl Drop for Rpc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Rpc {
    fn spawn(bin: &Path, profile: &str, model: &str, cwd: &Path) -> Result<Self> {
        let mut command = Command::new(bin);
        if profile != "default" {
            command.args(["-p", &profile]);
        }
        command.args([
            "-m",
            &model,
            "-c",
            "project_doc_max_bytes=0",
            "-c",
            "features.skills=false",
            "app-server",
            "--stdio",
        ]);
        let mut child = command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Codex executable unavailable")?;
        let stdin = child.stdin.take().ok_or("Codex stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Codex stdout unavailable")?;
        let (tx, rx) = mpsc::sync_channel(256);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.len() > 1_048_576 {
                    break;
                }
                if let Ok(event) = serde_json::from_str(&line) {
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            }
        });
        let mut rpc = Self {
            child,
            stdin,
            events: rx,
            id: 0,
            backlog: std::collections::VecDeque::new(),
        };
        rpc.request(
            "initialize",
            json!({"clientInfo":{"name":"neo-personal-model","version":"1"}}),
        )?;
        rpc.write(json!({"jsonrpc":"2.0","method":"initialized","params":{}}))?;
        Ok(rpc)
    }
    fn write(&mut self, v: Value) -> Result<()> {
        writeln!(self.stdin, "{v}")
            .and_then(|_| self.stdin.flush())
            .map_err(|_| "Codex connection failed".into())
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let id = self.id;
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        let start = Instant::now();
        loop {
            let remaining = Duration::from_secs(35)
                .checked_sub(start.elapsed())
                .ok_or("Codex request timeout")?;
            let event = self
                .events
                .recv_timeout(remaining)
                .map_err(|_| "Codex request disconnected or timed out")?;
            if event["id"] == id && event["method"].is_null() {
                return if !event["error"].is_null() {
                    Err("Codex rejected request".into())
                } else {
                    Ok(event["result"].clone())
                };
            }
            if event["method"].is_string() && self.backlog.len() < 128 {
                self.backlog.push_back(event);
            }
        }
    }
}
pub(crate) fn run_codex(
    bin: &Path,
    profile: &str,
    model: &str,
    input: &str,
    previous: Option<&str>,
    on_text: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(String, String)> {
    let sandbox = tempfile::tempdir().map_err(|_| "cannot create isolated Codex cwd")?;
    let mut rpc = Rpc::spawn(bin, profile, model, sandbox.path())?;
    let params = if let Some(thread) = previous {
        json!({"threadId":thread,"model":model,"sandbox":"read-only","approvalPolicy":"never",
            "developerInstructions":"This is a text-only model endpoint. Reply to the user input; do not use any tools, shell, files, network browsing, plugins, or MCP."})
    } else {
        json!({"cwd":sandbox.path(),"model":model,"sandbox":"read-only","approvalPolicy":"never",
            "developerInstructions":"This is a text-only model endpoint. Reply to the user input; do not use any tools, shell, files, network browsing, plugins, or MCP."})
    };
    let created = rpc.request(
        if previous.is_some() {
            "thread/resume"
        } else {
            "thread/start"
        },
        params,
    )?;
    let thread = created["thread"]["id"]
        .as_str()
        .or_else(|| created["threadId"].as_str())
        .filter(|id| codex_id(id))
        .ok_or("Codex returned invalid thread")?
        .to_owned();
    if previous.is_some_and(|old| old != thread) {
        return Err("Codex thread mismatch".into());
    }
    let started=rpc.request("turn/start",json!({"threadId":thread,"model":model,
        "input":[{"type":"text","text":input}],"sandboxPolicy":{"type":"readOnly"},"approvalPolicy":"never"}))?;
    let turn = started["turn"]["id"]
        .as_str()
        .or_else(|| started["turnId"].as_str())
        .filter(|id| codex_id(id))
        .ok_or("Codex returned invalid turn")?
        .to_owned();
    let start = Instant::now();
    let mut text = String::new();
    loop {
        let remaining = TURN_TIMEOUT
            .checked_sub(start.elapsed())
            .ok_or("Codex turn timed out")?;
        let event = if let Some(event) = rpc.backlog.pop_front() {
            event
        } else {
            rpc.events
                .recv_timeout(remaining)
                .map_err(|_| "Codex turn disconnected or timed out")?
        };
        let name = event["method"].as_str().unwrap_or("");
        let params = &event["params"];
        let target = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if target != Some(&turn) {
            continue;
        }
        match name {
            "item/agentMessage/delta" => {
                if let Some(delta) = params["delta"].as_str() {
                    if text.len() + delta.len() > MAX_OUTPUT {
                        return Err("Codex reply too large".into());
                    }
                    text.push_str(delta);

                    on_text(delta)?;
                }
            }
            "item/completed" if params["item"]["type"] == "agentMessage" => {
                if let Some(final_text) = params["item"]["text"].as_str() {
                    if final_text.len() > MAX_OUTPUT {
                        return Err("Codex reply too large".into());
                    }
                    if !final_text.starts_with(&text) {
                        return Err("Codex output mismatch".into());
                    }
                    let tail = &final_text[text.len()..];
                    if !tail.is_empty() {
                        on_text(tail)?;
                        text.push_str(tail)
                    }
                }
            }
            "turn/completed" | "turn/complete" => {
                if params["turn"]["status"] == "failed" {
                    return Err("Codex turn failed".into());
                }
                if text.trim().is_empty() {
                    return Err("Codex produced no text".into());
                }
                return Ok((thread, text));
            }
            "turn/failed" | "turn/error" => return Err("Codex turn failed".into()),
            // Model API never permits tool execution or interactive approval.
            "item/started"
                if matches!(
                    params["item"]["type"].as_str(),
                    Some("commandExecution" | "fileChange" | "mcpToolCall" | "webSearch")
                ) =>
            {
                return Err("Codex attempted a forbidden tool".into())
            }
            _ => {}
        }
    }
}
