#[cfg(unix)]
use serde_json::{json, Value};
#[cfg(unix)]
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

const HELP:&str="Usage:
  HOST is any launcher host name from a Build Neos host contract (lowercase, e.g. dot).
  neo neos list [--provider HOST] [--json]
  neo neos target --provider HOST --count N
  neo neos host --provider HOST [--model-api on|off] [--adopt-legacy]
  neo neos bind --seat HOST.1 --worker ID --proof-file PRIVATE_ABSOLUTE_PATH [--replace-generation N]
  neo neos recover|confirm-close --seat HOST.1 --worker ID --generation N --status completed|failed|cancelled --observed-at EPOCH_MS --request-id ID [--grant-file PRIVATE_ABSOLUTE_PATH]\n  neo neos renew --seat HOST.1 --worker NEW_ID --previous-worker OLD_ID --generation N --status completed|failed|cancelled --observed-at EPOCH_MS --request-id ID --checkpoint-file PRIVATE_ABSOLUTE_PATH --grant-file PRIVATE_ABSOLUTE_PATH
  All commands accept --state PRIVATE_STATE_DIRECTORY and --port LOOPBACK_PORT.
  Bind writes the proof only to the specified owner-private file; deliver it only to the exact bound worker.";

#[cfg(unix)]
fn read_secret(path: &Path) -> Result<String, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| e.to_string())?;
    let m = file.metadata().map_err(|e| e.to_string())?;
    if !m.is_file()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o077 != 0
        || m.len() != 48
    {
        return Err("Expected an owner-private regular key file".into());
    }
    let mut secret = String::new();
    file.take(49)
        .read_to_string(&mut secret)
        .map_err(|_| "Unreadable private key")?;
    if secret.len() != 48
        || !secret
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("Invalid private key".into());
    }
    Ok(secret)
}
#[cfg(unix)]
fn private_destination(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Use an absolute proof file path inside an owner-private directory".into());
    }
    let parent = path.parent().ok_or("Proof directory required")?;
    let m = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err("Proof directory must be owner-private".into());
    }
    Ok(())
}
#[cfg(unix)]
fn proof(path: &Path) -> Result<String, String> {
    private_destination(path)?;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(mut file) => {
            let mut random = [0; 24];
            getrandom::fill(&mut random).map_err(|_| "Secure randomness unavailable")?;
            let s: String = random.iter().map(|b| format!("{b:02x}")).collect();
            file.write_all(s.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read_secret(path),
        Err(e) => Err(e.to_string()),
    }
}
/// An owner session with the local Neos service. The key and session stay here.
#[cfg(unix)]
pub(crate) struct Owner {
    agent: ureq::Agent,
    origin: String,
    session: String,
}
#[cfg(unix)]
impl Owner {
    /// The outer error is ours, the inner one is the connection's.
    pub(crate) fn post(
        &self,
        route: &str,
        body: &Value,
    ) -> Result<Result<ureq::http::Response<ureq::Body>, ureq::Error>, String> {
        let body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        Ok(self
            .agent
            .post(format!("{}{route}", self.origin))
            .header("origin", &self.origin)
            .header("authorization", format!("Seat {}", self.session))
            .header("content-type", "application/json")
            .header("content-length", body.len().to_string())
            .send(body.as_slice()))
    }
}
#[cfg(unix)]
pub(crate) fn connect(dir: &Path, port: u16) -> Result<Owner, String> {
    let origin = format!("http://127.0.0.1:{port}");
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(5)))
        .max_redirects(0)
        .max_redirects_will_error(true)
        .http_status_as_error(false)
        .build()
        .new_agent();
    let login_body = serde_json::to_vec(&json!({"key":read_secret(&dir.join("owner.key"))?}))
        .map_err(|e| e.to_string())?;
    let mut login = agent
        .post(format!("{origin}/owner/login"))
        .header("origin", &origin)
        .header("content-type", "application/json")
        .header("content-length", login_body.len().to_string())
        .send(login_body.as_slice())
        .map_err(|_| "Could not reach the local Neos service")?;
    if !login.status().is_success() {
        return Err(format!(
            "Neos did not accept the local owner key (HTTP {})",
            login.status().as_u16()
        ));
    }
    let value: Value = login
        .body_mut()
        .with_config()
        .limit(4096)
        .read_json()
        .map_err(|_| "Invalid owner reply")?;
    let session = value["session"]
        .as_str()
        .filter(|x| x.len() == 48 && x.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("Invalid owner reply")?
        .to_string();
    Ok(Owner {
        agent,
        origin,
        session,
    })
}
#[cfg(unix)]
pub fn run(args: &[String]) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    if args.is_empty() || args.iter().any(|v| matches!(v.as_str(), "--help" | "-h")) {
        return Ok(HELP.into());
    }
    let command = args[0].as_str();
    let accepted = match command {
        "list" => &["--provider"][..],
        "target" => &["--provider", "--count"][..],
        "host" => &["--provider", "--model-api"][..],
        "bind" => &["--seat", "--worker", "--proof-file", "--replace-generation"][..],
        "renew" => &[
            "--seat",
            "--worker",
            "--previous-worker",
            "--generation",
            "--status",
            "--observed-at",
            "--request-id",
            "--checkpoint-file",
            "--grant-file",
        ][..],
        "recover" | "confirm-close" => &[
            "--seat",
            "--worker",
            "--generation",
            "--status",
            "--observed-at",
            "--request-id",
            "--grant-file",
        ][..],
        _ => return Err(HELP.into()),
    };
    let mut flags = BTreeMap::new();
    let mut json_flag = false;
    let mut adopt_legacy = false;
    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        if flag == "--json" && command == "list" && !json_flag {
            json_flag = true;
            continue;
        }
        if flag == "--adopt-legacy" && command == "host" && !adopt_legacy {
            adopt_legacy = true;
            continue;
        }
        if !accepted.contains(&flag.as_str()) && !matches!(flag.as_str(), "--state" | "--port") {
            return Err(HELP.into());
        }
        let value = rest
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or("Missing option value")?;
        if flags.insert(flag.as_str(), value.as_str()).is_some() {
            return Err("Duplicate option".into());
        }
    }
    let required = |key| {
        flags
            .get(key)
            .copied()
            .ok_or_else(|| format!("Missing {key}"))
    };
    let dir = if let Some(v) = flags.get("--state") {
        PathBuf::from(v)
    } else {
        PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not configured")?)
            .join(".neo/data/app/dots")
    };
    if !dir.is_absolute() {
        return Err("Expected an absolute state directory".into());
    }
    let port = flags
        .get("--port")
        .unwrap_or(&"8982")
        .parse::<u16>()
        .ok()
        .filter(|p| *p >= 1024)
        .ok_or("Invalid loopback port")?;
    let owner = connect(&dir, port)?;
    let mut command_body = match command {
        "list" => {
            let mut q = json!({"action":"list"});
            if let Some(provider) = flags.get("--provider") {
                q["provider"] = json!(provider)
            }
            q
        }
        "target" => {
            json!({"action":"target","provider":required("--provider")?,"count":required("--count")?.parse::<u16>().map_err(|_|"Invalid count")?})
        }
        "host" => {
            let mut q = json!({"action":"host","provider":required("--provider")?});
            match flags.get("--model-api").copied() {
                Some("on") => q["modelApi"] = json!(true),
                Some("off") => q["modelApi"] = json!(false),
                Some(_) => return Err("Use --model-api on|off".into()),
                None => {}
            }
            if adopt_legacy {
                q["adoptLegacy"] = json!(true);
            }
            q
        }
        "recover" | "confirm-close" | "renew" => {
            if matches!(command, "recover" | "renew") {
                let path = Path::new(required("--grant-file")?);
                private_destination(path)?;
                if path.exists() {
                    return Err("Choose a fresh private grant file".into());
                }
            } else if flags.contains_key("--grant-file") {
                return Err("Only recovery returns a grant".into());
            }
            let mut body = json!({"action":command,"seatId":required("--seat")?,"workerId":required("--worker")?,
                "generation":required("--generation")?.parse::<u64>().map_err(|_|"Invalid generation")?,
                "observedAt":required("--observed-at")?.parse::<u64>().map_err(|_|"Invalid observation time")?,
                "nativeStatus":required("--status")?,"requestId":required("--request-id")?});
            if command == "renew" {
                let path = Path::new(required("--checkpoint-file")?);
                private_destination(path)?;
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(path)
                    .map_err(|_| "Could not open private checkpoint")?;
                let m = file
                    .metadata()
                    .map_err(|_| "Could not inspect private checkpoint")?;
                if !m.is_file()
                    || m.uid() != unsafe { libc::geteuid() }
                    || m.mode() & 0o077 != 0
                    || !(1..=8192).contains(&m.len())
                {
                    return Err("Expected a private checkpoint of at most 8192 bytes".into());
                }
                let mut checkpoint = String::new();
                file.take(8193)
                    .read_to_string(&mut checkpoint)
                    .map_err(|_| "Unreadable private checkpoint")?;
                body["checkpoint"] = json!(checkpoint);
                body["previousWorkerId"] = json!(required("--previous-worker")?);
            }
            body
        }
        _ => {
            let seat = required("--seat")?;
            let worker = required("--worker")?;
            let file = Path::new(required("--proof-file")?);
            let token = proof(file)?;
            json!({"action":"bind","seatId":seat,"workerId":worker,"proofDigest":format!("{:x}",Sha256::digest(token.as_bytes()))})
        }
    };
    if let Some(g) = flags.get("--replace-generation") {
        command_body["replaceGeneration"] =
            json!(g.parse::<u64>().map_err(|_| "Invalid generation")?);
    }
    let mut r = owner
        .post("/owner/roster", &command_body)?
        .map_err(|_| "Could not reach the local Neos roster")?;
    let status = r.status();
    let mut out: Value = r
        .body_mut()
        .with_config()
        .limit(262144)
        .read_json()
        .map_err(|_| "Invalid roster reply")?;
    if !status.is_success() {
        return Err(format!(
            "Neos rejected the operation ({}): {}",
            status.as_u16(),
            out["error"].as_str().unwrap_or("unknown error")
        ));
    }
    if matches!(command, "recover" | "renew") {
        let grant = out
            .get_mut("grant")
            .map(Value::take)
            .filter(|g| g.is_object())
            .ok_or("Missing recovery grant")?;
        let path = required("--grant-file")?;
        let mut f=OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)
            .map_err(|_|"Could not safely save the recovery grant; retry the exact request with a new private path")?;
        serde_json::to_writer(&mut f, &grant).map_err(|_| "Could not save the recovery grant")?;
        f.sync_all()
            .map_err(|_| "Could not save the recovery grant")?;
        out = json!({"ok":true,"duplicate":out["duplicate"],"privateGrantFile":path,"seatId":required("--seat")?});
    }
    if let Some(path) = flags.get("--proof-file") {
        out["privateProofFile"] = json!(path);
    }
    serde_json::to_string_pretty(&out).map_err(|e| e.to_string())
}
#[cfg(not(unix))]
pub fn run(args: &[String]) -> Result<String, String> {
    if args.iter().any(|v| matches!(v.as_str(), "--help" | "-h")) {
        Ok(HELP.into())
    } else {
        Err("Launch Neo seats through Neo Shell on the owner node.".into())
    }
}
