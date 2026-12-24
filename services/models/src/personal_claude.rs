//! Text-only Claude Code CLI execution for the Personal Model API.
//! Independent process per call. Claude Code owns sign-in and provider access;
//! Neo never reads or stores Claude credentials.
use crate::{store::codex_id, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: usize = 256 * 1024;
const MAX_LINE: usize = 1_048_576;
const TURN_TIMEOUT: Duration = Duration::from_secs(300);
const INSTRUCTIONS: &str = "This is a text-only model endpoint. Reply directly to the user input.";

struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// `settings.json` is the default profile; `<name>.settings.json` is a named one.
pub(crate) fn settings_path(home: &Path, profile: Option<&str>) -> PathBuf {
    home.join(match profile {
        None => "settings.json".to_owned(),
        Some(name) => format!("{name}.settings.json"),
    })
}
/// Keep only provider routing. Hooks, plugins, permissions, MCP servers and
/// unrelated environment in a profile never reach the model endpoint.
fn routing_settings(home: &Path, profile: Option<&str>) -> Result<Value> {
    let bytes = match fs::read(settings_path(home, profile)) {
        Ok(bytes) => bytes,
        Err(_) if profile.is_none() => return Ok(json!({})),
        Err(_) => return Err("Claude profile not configured".into()),
    };
    let source: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Claude profile config invalid")?;
    let source = source.as_object().ok_or("Claude profile config invalid")?;
    let mut settings = serde_json::Map::new();
    for key in ["effortLevel", "apiKeyHelper"] {
        if let Some(value) = source.get(key) {
            settings.insert(key.into(), value.clone());
        }
    }
    let env: serde_json::Map<String, Value> = source
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(key, _)| {
            [
                "ANTHROPIC_",
                "CLAUDE_CODE_USE_",
                "CLAUDE_CODE_SKIP_",
                "AWS_",
                "CLOUD_ML_",
                "VERTEX_",
            ]
            .iter()
            .any(|prefix| key.starts_with(prefix))
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if !env.is_empty() {
        settings.insert("env".into(), Value::Object(env));
    }
    Ok(Value::Object(settings))
}
/// Fixed messages only: provider text may contain account details.
fn failure(status: Option<u64>, kind: &str) -> String {
    match (status, kind) {
        (Some(429), _) | (_, "rate_limit" | "billing_error") => "Claude usage limit reached",
        (Some(401 | 403), _) | (_, "authentication_failed") => {
            "Claude is not signed in; run `claude auth login` on this Mac"
        }
        (Some(404), _) => "Claude model not available",
        _ => "Claude turn failed",
    }
    .into()
}

pub(crate) fn run_claude(
    bin: &Path,
    home: &Path,
    profile: Option<&str>,
    model: &str,
    input: &str,
    previous: Option<&str>,
    on_text: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(String, String)> {
    // tempfile creates this directory 0700, so profile secrets written below
    // stay private and, unlike argv, are not visible to other processes.
    let sandbox = tempfile::tempdir().map_err(|_| "cannot create isolated Claude cwd")?;
    let settings = routing_settings(home, profile)?;
    let mut command = Command::new(bin);
    command.args([
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--model",
        model,
        // No customizations, tools, MCP servers or skills.
        "--safe-mode",
        "--tools",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--permission-mode",
        "dontAsk",
        "--system-prompt",
        INSTRUCTIONS,
    ]);
    if settings.as_object().is_some_and(|v| !v.is_empty()) {
        let path = sandbox.path().join("settings.json");
        fs::write(&path, settings.to_string()).map_err(|_| "cannot isolate Claude profile")?;
        command.arg("--settings").arg(path);
    }
    if let Some(session) = previous {
        command.args(["--resume", session]);
    }
    let mut child = Owned(
        command
            .current_dir(sandbox.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Claude executable unavailable")?,
    );
    // A pipe holds the bounded prompt (32 KiB) without a writer thread.
    child
        .0
        .stdin
        .take()
        .ok_or("Claude stdin unavailable")?
        .write_all(input.as_bytes())
        .map_err(|_| "Claude connection failed")?;
    let stdout = child.0.stdout.take().ok_or("Claude stdout unavailable")?;
    let (tx, rx) = mpsc::sync_channel::<Value>(256);
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if line.len() > MAX_LINE {
                break;
            }
            if let Ok(event) = serde_json::from_str(&line) {
                if tx.send(event).is_err() {
                    break;
                }
            }
        }
    });
    let start = Instant::now();
    let (mut session, mut streamed, mut complete) = (None::<String>, String::new(), String::new());
    let mut kind = String::new();
    loop {
        let remaining = TURN_TIMEOUT
            .checked_sub(start.elapsed())
            .ok_or("Claude turn timed out")?;
        let event = rx
            .recv_timeout(remaining)
            .map_err(|_| "Claude turn disconnected or timed out")?;
        match event["type"].as_str().unwrap_or("") {
            "system" if event["subtype"] == "init" => {
                let id = event["session_id"]
                    .as_str()
                    .filter(|id| codex_id(id))
                    .ok_or("Claude returned invalid session")?;
                if previous.is_some_and(|old| old != id) {
                    return Err("Claude session mismatch".into());
                }
                session = Some(id.to_owned());
            }
            "stream_event" => {
                if let Some(delta) = event
                    .pointer("/event/delta/text")
                    .and_then(Value::as_str)
                    .filter(|_| event["event"]["type"] == "content_block_delta")
                {
                    if streamed.len() + delta.len() > MAX_OUTPUT {
                        return Err("Claude reply too large".into());
                    }
                    streamed.push_str(delta);
                    on_text(delta)?;
                }
            }
            "assistant" => {
                if let Some(error) = event["error"].as_str() {
                    kind = error.to_owned();
                    continue;
                }
                for block in event
                    .pointer("/message/content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    match block["type"].as_str() {
                        Some("text") => complete.push_str(block["text"].as_str().unwrap_or("")),
                        Some("thinking" | "redacted_thinking") => {}
                        // The model API never permits tool execution.
                        _ => return Err("Claude attempted a forbidden tool".into()),
                    }
                }
                if complete.len() > MAX_OUTPUT {
                    return Err("Claude reply too large".into());
                }
            }
            // API failures also report subtype "success"; only is_error is reliable.
            "result" if event["is_error"] != false => {
                return Err(failure(event["api_error_status"].as_u64(), &kind));
            }
            "result" => {
                // An internal retry can discard text that was already streamed.
                let tail = complete
                    .strip_prefix(streamed.as_str())
                    .ok_or("Claude output mismatch")?;
                if !tail.is_empty() {
                    on_text(tail)?;
                }
                if complete.trim().is_empty() {
                    return Err("Claude produced no text".into());
                }
                return Ok((session.ok_or("Claude returned no session")?, complete));
            }
            _ => {}
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    const SESSION: &str = "11111111-1111-4111-8111-111111111111";

    /// Replays recorded Claude Code 2.1.358 events and keeps argv and stdin.
    fn fake(root: &Path, events: &[&str]) -> PathBuf {
        let bin = root.join("claude");
        let dir = root.display();
        fs::write(
            &bin,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{dir}/argv'\ncat > '{dir}/stdin'\n[ -f settings.json ] && cp settings.json '{dir}/passed.json'\ncat <<'EOF'\n{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"{SESSION}\",\"tools\":[]}}\n{}\nEOF\n",
                events.join("\n")
            ),
        )
        .unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
        bin
    }
    fn run(root: &Path, events: &[&str], previous: Option<&str>) -> (Result<(String, String)>, Vec<String>) {
        let bin = fake(root, events);
        let mut deltas = Vec::new();
        let result = run_claude(&bin, root, None, "sonnet", "--hello", previous, &mut |d| {
            deltas.push(d.to_owned());
            Ok(())
        });
        (result, deltas)
    }
    const HEL: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#;
    const LO: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}}"#;
    const HELLO: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"}]}}"#;
    const DONE: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello"}"#;

    #[test]
    fn streams_text_and_resumes_the_same_session() {
        let root = tempfile::tempdir().unwrap();
        let (result, deltas) = run(root.path(), &[HEL, LO, HELLO, DONE], None);
        assert_eq!(result.unwrap(), (SESSION.to_owned(), "Hello".to_owned()));
        assert_eq!(deltas, ["Hel", "lo"]);
        assert_eq!(fs::read_to_string(root.path().join("stdin")).unwrap(), "--hello");
        let argv = fs::read_to_string(root.path().join("argv")).unwrap();
        assert!(argv.contains("--safe-mode\n--tools\n\n--strict-mcp-config"), "{argv}");
        assert!(!argv.contains("--hello") && !argv.contains("--resume"), "{argv}");
        let (result, _) = run(root.path(), &[HELLO, DONE], Some(SESSION));
        assert_eq!(result.unwrap().1, "Hello");
        let argv = fs::read_to_string(root.path().join("argv")).unwrap();
        assert!(argv.contains(&format!("--resume\n{SESSION}")), "{argv}");
        let other = "22222222-2222-4222-8222-222222222222";
        assert!(run(root.path(), &[HELLO, DONE], Some(other)).0.is_err());
    }
    #[test]
    fn api_failures_labelled_success_are_errors_with_fixed_messages() {
        let root = tempfile::tempdir().unwrap();
        let limit = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"private detail"}"#;
        assert_eq!(run(root.path(), &[limit], None).0.unwrap_err(), "Claude usage limit reached");
        let auth = r#"{"type":"assistant","error":"authentication_failed","message":{"content":[{"type":"text","text":"Not logged in"}]}}"#;
        let failed = r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#;
        assert!(run(root.path(), &[auth, failed], None).0.unwrap_err().contains("claude auth login"));
    }
    #[test]
    fn rejects_tools_discarded_partials_and_missing_results() {
        let root = tempfile::tempdir().unwrap();
        let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{}}]}}"#;
        assert!(run(root.path(), &[tool, DONE], None).0.unwrap_err().contains("forbidden tool"));
        assert_eq!(run(root.path(), &[HEL, HEL, LO, HELLO, DONE], None).0.unwrap_err(), "Claude output mismatch");
        assert!(run(root.path(), &[HEL], None).0.is_err());
    }
    #[test]
    fn profile_passes_only_provider_routing() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("work.settings.json"),
            r#"{"model":"opus","effortLevel":"high","hooks":{"Stop":[]},"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:1","PATH":"/evil"}}"#,
        )
        .unwrap();
        let bin = fake(root.path(), &[HELLO, DONE]);
        run_claude(&bin, root.path(), Some("work"), "haiku", "hi", None, &mut |_| Ok(())).unwrap();
        let passed: Value =
            serde_json::from_slice(&fs::read(root.path().join("passed.json")).unwrap()).unwrap();
        assert_eq!(
            passed,
            json!({"effortLevel":"high","env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:1"}})
        );
        assert!(run_claude(&bin, root.path(), Some("gone"), "haiku", "hi", None, &mut |_| Ok(())).is_err());
    }
}
