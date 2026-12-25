//! `neo model`: the owner's local, credential-free entry to the Personal Model API.
//!
//! It serves the same models as `POST /neo-model/v1/responses` on the personal
//! host. The CLI reads the private service keys itself, exactly as `neo neos`
//! does, sends them only to fixed loopback ports and never prints them. It
//! opens no listener and changes no gateway rule.
#[cfg(unix)]
use serde_json::{json, Value};
#[cfg(unix)]
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

const HELP: &str = "Usage:
  neo model create [--key IDEMPOTENCY_KEY] < request.json
  neo model get RESPONSE_ID
  neo model cancel RESPONSE_ID

  request.json is a Responses body: {\"model\":\"claude/claude-sonnet-5-6\",\"input\":\"...\"}
  claude/MODEL, claude-NAME/MODEL and Codex PROFILE/MODEL return the finished response.
  neo/HOSTs (neo/dots, neo/muses, neo/duets) return an ID; poll it with get.
  Prints the response JSON. A rejected request prints {\"error\":{\"message\",\"status\"}} and exits 1.
  For this macOS user on the owner node only; no token is needed or shown.";

#[cfg(unix)]
const MAX_REQUEST: u64 = 64 * 1024;
#[cfg(unix)]
const MAX_REPLY: u64 = 2 * 1024 * 1024;

/// `neo/` + host + `s`, the alias namespace the gateway forwards to Neos.
#[cfg(unix)]
fn is_pool(model: &str) -> bool {
    let Some(name) = model.strip_prefix("neo/").and_then(|v| v.strip_suffix('s')) else {
        return false;
    };
    (1..=24).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

#[cfg(unix)]
fn is_response(id: &str) -> bool {
    id.strip_prefix("resp_dots_").is_some_and(|v| {
        v.len() == 48
            && v.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

#[cfg(unix)]
fn models_token(path: &Path) -> Result<String, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "The local Models service has no key on this node")?;
    let m = file.metadata().map_err(|e| e.to_string())?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err("Expected an owner-private Models key file".into());
    }
    let mut token = String::new();
    file.take(4096)
        .read_to_string(&mut token)
        .map_err(|_| "Unreadable Models key")?;
    let token = token.trim();
    if token.len() < 24 || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Invalid Models key".into());
    }
    Ok(token.into())
}

#[cfg(unix)]
fn port(name: &str, default: u16) -> Result<u16, String> {
    match std::env::var(name) {
        Err(_) => Ok(default),
        Ok(v) => v
            .parse::<u16>()
            .ok()
            .filter(|p| *p >= 1024)
            .ok_or_else(|| format!("Invalid {name}")),
    }
}

/// Returns the reply and whether it was accepted.
#[cfg(unix)]
fn finish(
    reply: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    service: &str,
) -> Result<(Value, bool), String> {
    let mut reply = reply.map_err(|_| format!("Could not reach the local {service} service"))?;
    let status = reply.status().as_u16();
    let value: Value = reply
        .body_mut()
        .with_config()
        .limit(MAX_REPLY)
        .read_json()
        .map_err(|_| format!("Invalid {service} reply"))?;
    if (200..300).contains(&status) {
        return Ok((value, true));
    }
    let message = value["error"]["message"]
        .as_str()
        .or(value["error"].as_str())
        .unwrap_or("request rejected");
    Ok((json!({"error":{"message":message,"status":status}}), false))
}

#[cfg(unix)]
fn seats(command: &Value) -> Result<(Value, bool), String> {
    let state = match std::env::var_os("NEO_NEOS_STATE") {
        Some(v) => PathBuf::from(v),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not configured")?)
            .join(".neo/data/app/dots"),
    };
    let owner = crate::neos::connect(&state, port("NEO_NEOS_PORT", 8982)?)?;
    finish(owner.post("/owner/model", command)?, "Neos")
}

#[cfg(unix)]
fn direct(body: &Value) -> Result<(Value, bool), String> {
    if body.get("stream").is_some_and(|v| v != &json!(false)) {
        return Err("neo model returns finished responses; omit stream".into());
    }
    let paths = neo_paths::NeoPaths::resolve()?;
    let file = match std::env::var_os("NEO_MODELS_TOKEN_FILE") {
        Some(v) => PathBuf::from(v),
        None => paths.service_config().join("models/token"),
    };
    let token = models_token(&file)?;
    let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        // The service itself stops a turn after five minutes.
        .timeout_global(Some(Duration::from_secs(330)))
        .max_redirects(0)
        .max_redirects_will_error(true)
        .http_status_as_error(false)
        .build()
        .new_agent();
    let url = format!(
        "http://127.0.0.1:{}/neo-model/v1/responses",
        port("NEO_MODELS_PORT", 8769)?
    );
    finish(
        agent
            .post(url)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .send(bytes.as_slice()),
        "Models",
    )
}

#[cfg(unix)]
pub fn run(args: &[String], input: &mut dyn Read) -> Result<(String, i32), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (value, accepted) = match words.as_slice() {
        [] | ["--help"] | ["-h"] => return Ok((HELP.into(), 0)),
        ["create", rest @ ..] => {
            let key = match rest {
                [] => None,
                ["--key", key] => Some(*key),
                _ => return Err(HELP.into()),
            };
            let mut text = String::new();
            input
                .take(MAX_REQUEST + 1)
                .read_to_string(&mut text)
                .map_err(|_| "Expected UTF-8 JSON on standard input")?;
            if text.len() as u64 > MAX_REQUEST {
                return Err("The request is larger than 64 KiB".into());
            }
            let body: Value =
                serde_json::from_str(&text).map_err(|_| "Expected JSON on standard input")?;
            let model = body["model"].as_str().ok_or("model is required")?;
            if is_pool(model) {
                let mut command = json!({"action":"create","body":body});
                if let Some(key) = key {
                    command["key"] = json!(key);
                }
                seats(&command)?
            } else {
                if key.is_some() {
                    return Err("--key applies to neo/HOSTs models only".into());
                }
                direct(&body)?
            }
        }
        [action @ ("get" | "cancel"), id] if is_response(id) => {
            seats(&json!({"action":action,"id":id}))?
        }
        _ => return Err(HELP.into()),
    };
    let text = serde_json::to_string(&value).map_err(|e| e.to_string())?;
    Ok((text, i32::from(!accepted)))
}

#[cfg(not(unix))]
pub fn run(_: &[String], _: &mut dyn std::io::Read) -> Result<(String, i32), String> {
    Err("Use neo model on the owner node.".into())
}
