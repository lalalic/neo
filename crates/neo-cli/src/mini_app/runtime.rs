//! Mini app servers: a loopback Node process per app, supervised by PM2.
//!
//! The port and a fresh token are passed in `run.json`, not in arguments or
//! the environment, and PM2 gets a clean environment without shell secrets.
use super::{write_private, App};
use crate::process_guard;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    net::TcpListener,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
struct Run {
    port: u16,
    token: String,
    digest: String,
}

fn service(app: &App) -> String {
    format!("neo-app/{}", app.id)
}

fn pm2(args: &[&str], app: Option<&App>) -> Result<bool, String> {
    let mut command = Command::new("pm2");
    command.args(args).env_clear();
    for key in [
        "HOME", "PM2_HOME", "PATH", "USER", "LANG", "TMPDIR", "NEO_HOME",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    if let Some(app) = app {
        command
            .env("NEO_APP_ID", &app.id)
            .env("NEO_APP_RUN", app.data.join("run.json"))
            .env("NEO_APP_DATA", app.data.join("files"))
            .current_dir(app.data.join("files"));
    }
    process_guard::capture(&mut command, Duration::from_secs(30), 16 * 1024 * 1024)
        .map(|out| out.status.success())
        .map_err(|e| format!("Cannot run pm2: {e}"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .proxy(None)
        .build()
        .into()
}

/// True only when this app answers with its own token on the recorded port.
pub(super) fn healthy(app: &App, digest: &str) -> bool {
    let Some(run) = fs::read(app.data.join("run.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Run>(&b).ok())
    else {
        return false;
    };
    run.digest == digest
        && agent()
            .get(format!("http://127.0.0.1:{}/health", run.port))
            .header("authorization", format!("Bearer {}", run.token))
            .call()
            .ok()
            .and_then(|mut r| r.body_mut().read_json::<serde_json::Value>().ok())
            .is_some_and(|v| v["id"] == app.id.as_str())
}

pub(super) fn stop(app: &App) -> Result<(), String> {
    // PM2 reports failure when there is nothing to delete; both leave it stopped.
    pm2(&["delete", &service(app)], None)?;
    let _ = fs::remove_file(app.data.join("run.json"));
    Ok(())
}

pub(super) fn start(app: &App, package: &Path, server: &str, digest: &str) -> Result<(), String> {
    stop(app)?;
    let port = TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map_err(|e| e.to_string())?
        .port();
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
    write_private(
        &app.data.join("run.json"),
        &Run {
            port,
            token: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret),
            digest: digest.into(),
        },
    )?;
    let script = package.join(server);
    let log = app.data.join("server.log");
    let started = pm2(
        &[
            "start",
            &script.to_string_lossy(),
            "--name",
            &service(app),
            "--interpreter",
            "node",
            "--max-restarts",
            "5",
            "--merge-logs",
            "--output",
            &log.to_string_lossy(),
            "--error",
            &log.to_string_lossy(),
        ],
        Some(app),
    )?;
    let deadline = Instant::now() + Duration::from_secs(12);
    while started && Instant::now() < deadline {
        if healthy(app, digest) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    stop(app)?;
    Err(format!("{} did not start; see {}", app.id, log.display()))
}
