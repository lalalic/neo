//! Native Neo Models Gateway. Explicit live mode owns the canonical state and port.
use neo_models::{
    delegation::NativeDelegator,
    engine::Engine,
    http::{self, App},
    local_codex::CodexThreadRunner,
    nats,
    notifier::NeoNotifier,
    orchestrator::Orchestrator,
    orchestrator_client::Grants,
    store::Store,
    webhelm::WebHelm,
    Result,
};
use std::{
    env, fs,
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
    },
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};
fn run() -> Result<()> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME unavailable")?);
    let live = env::var("NEO_MODELS_LIVE").as_deref() == Ok("1");
    let paths = neo_paths::NeoPaths::for_home(&home)?;
    let prod = paths.harness_data().join("model-gateway");
    let mut base = env::var_os("NEO_MODELS_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| live.then(|| prod.clone()))
        .ok_or("candidate requires explicit NEO_MODELS_STATE_DIR")?;
    // An existing legacy service environment may still name the compatibility
    // alias. Only accept it if it resolves to the exact canonical state root.
    if live
        && base != prod
        && base.is_absolute()
        && base
            .canonicalize()
            .ok()
            .zip(prod.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
    {
        base = prod.clone();
    }
    let port = env::var("NEO_MODEL_GATEWAY_PORT")
        .unwrap_or(if live { "8769" } else { "8786" }.into())
        .parse::<u16>()
        .map_err(|_| "invalid Models port")?;
    if port < 1024 || (live && (port != 8769 || base != prod)) || (!live && port == 8769) {
        return Err(
            "live mode requires canonical Models state and port; candidate must be isolated".into(),
        );
    }
    // Reserve the listener before touching durable state, preventing an
    // accidental concurrent owner while the prior service still listens.
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let token_path = env::var_os("NEO_MODELS_TOKEN_FILE")
        .map(PathBuf::from)
        .unwrap_or(paths.service_config().join("models/token"));
    let meta = fs::symlink_metadata(&token_path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.permissions().mode() & 0o077 != 0 {
        return Err("model token file permissions must be 0600".into());
    }
    let token = fs::read_to_string(token_path)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned();
    if token.len() < 24 {
        return Err("private Bearer token required".into());
    }
    if !live {
        if let Ok(prod) = prod.canonicalize() {
            let mut existing = base.as_path();
            while !existing.exists() {
                existing = existing
                    .parent()
                    .ok_or("candidate state path must be absolute")?;
            }
            let canonical = existing.canonicalize().map_err(|e| e.to_string())?;
            if canonical.starts_with(&prod) || (base.exists() && prod.starts_with(&canonical)) {
                return Err("candidate state path overlaps production".into());
            }
        }
    }
    if !base.is_absolute() {
        return Err("candidate state path must be absolute".into());
    }
    let store = Store::open(base.clone())?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .open(base.join(".native-owner.lock"))
        .map_err(|e| e.to_string())?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("Models state already has a native owner".into());
    }
    let legacy_origin = env::var("NEO_MODELS_LEGACY_ORIGIN").ok();
    if let Some(origin) = &legacy_origin {
        if !regex::Regex::new(r"^http://127\.0\.0\.1:[0-9]+$")
            .unwrap()
            .is_match(origin)
        {
            return Err("legacy origin must be loopback".into());
        }
    }
    neo_models::engine::migrate_thread_mappings(&store)?;
    let transport = Arc::new(WebHelm::from_env(&home, &base)?);
    let engine = Engine::new(store.clone(), transport.clone());
    let ready = if env::var("NEO_MODEL_REPLY_EVENTS").as_deref() == Ok("0") {
        Arc::new(AtomicBool::new(false))
    } else {
        nats::start(nats::Config::from_env(&home)?, store.clone())?
    };

    let token = Arc::new(token);
    let grants = Grants::default();
    // Orchestrator uses the local Codex conversation, not the generic Neo
    // Models -> WebHelm transport. The `/v1` API remains unchanged for others.
    let delegation_dir = base.join("orchestrator/delegations");
    let delegator = Arc::new(NativeDelegator::new(home.clone(), delegation_dir)?);
    let orchestrator = Orchestrator::open_local_with_delegator(
        store,
        Arc::new(CodexThreadRunner::from_env(&home)?),
        Some(Arc::new(NeoNotifier::from_env(&home)?)),
        Some(delegator),
    )?;
    if env::var("NEO_ORCHESTRATOR_RELAY_EVENTS").as_deref() == Ok("1") {
        neo_models::relay_monitor::start(
            &base,
            &home,
            nats::Config::from_env(&home)?,
            orchestrator.clone(),
        )?;
    }
    if orchestrator.health()["ready"] == true {
        orchestrator.start(Arc::new(AtomicBool::new(true)));
    }
    println!("Neo native Models gateway on loopback port {port} (live={live})");
    http::serve(
        server,
        App {
            engine,
            token,
            grants,
            personal: Arc::new(neo_models::personal::PersonalModel::from_env(&home)),
            orchestrator,
            ready,
            legacy_origin,
        },
    )
}
fn main() {
    if let Err(e) = run() {
        eprintln!("[models] {e}");
        std::process::exit(1)
    }
}
