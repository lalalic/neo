//! Explicit offline, same-filesystem path migration. No migration runs on
//! startup or on read-only discovery. The durable plan makes an interrupted
//! rename resumable without copying large private data or overwriting files.
use neo_paths::NeoPaths;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    os::unix::fs::{symlink, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

const PLAN: &str = "state/layout-migration.json";
const MARKER: &str = "layout-v1";
const CURSOR: &str = "state/layout-migration.cursor";

#[derive(Debug, Serialize, Deserialize)]
struct Move {
    source: PathBuf,
    destination: PathBuf,
    // A legacy directory alias preserves embedded absolute paths and external
    // readers. Log tree aliases point at the flat log root, not empty trees.
    alias: Option<PathBuf>,
    dev: u64,
    ino: u64,
    directory: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Plan {
    version: u32,
    user_home: PathBuf,
    neo_home: PathBuf,
    moves: Vec<Move>,
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot inspect {}: {e}", path.display())),
    }
}

fn private_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.is_dir() || m.file_type().is_symlink() {
        return Err(format!("Unsafe migration directory: {}", path.display()));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

fn sync_dir(path: &Path) -> Result<(), String> {
    fs::File::open(path)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

fn atomic_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing migration parent")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(path)
        .map_err(|e| e.error.to_string())?;
    sync_dir(dir)
}

fn push_move(
    moves: &mut Vec<Move>,
    source: PathBuf,
    destination: PathBuf,
    alias: Option<PathBuf>,
    directory: bool,
) -> Result<(), String> {
    let Some(m) = metadata(&source)? else {
        return Ok(());
    };
    if m.file_type().is_symlink() || (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err(format!("Unexpected legacy file type: {}", source.display()));
    }
    if source == destination || destination.starts_with(&source) || source.starts_with(&destination)
    {
        return Err(format!("Overlapping migration paths: {}", source.display()));
    }
    moves.push(Move {
        source,
        destination,
        alias,
        dev: m.dev(),
        ino: m.ino(),
        directory,
    });
    Ok(())
}

fn log_name(root: &Path, path: &Path, prefix: &str) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
    let pieces = relative
        .iter()
        .map(|p| p.to_str().ok_or("Non-UTF-8 log name"))
        .collect::<Result<Vec<_>, _>>()?;
    // Keep the active log and the old machine rotations recognizable. Manual
    // archives and nested historical traces get collision-resistant names.
    let name = if prefix.is_empty()
        && (pieces.len() == 1
            || (pieces.len() == 2
                && pieces[0] == "audit-rotated"
                && pieces[1].starts_with("tool-calls-")))
    {
        pieces.last().unwrap().to_string()
    } else {
        let mut parts = Vec::new();
        if !prefix.is_empty() {
            parts.push(prefix.to_owned());
        }
        parts.extend(
            pieces
                .iter()
                .map(|s| s.replace('%', "%25").replace('-', "%2D")),
        );
        parts.join("--")
    };
    if name.len() > 240 {
        return Err(format!(
            "Flattened log filename is too long: {}",
            path.display()
        ));
    }
    Ok(name)
}

fn walk_logs(
    moves: &mut Vec<Move>,
    root: &Path,
    dir: &Path,
    logs: &Path,
    prefix: &str,
) -> Result<(), String> {
    let Some(meta) = metadata(dir)? else {
        return Ok(());
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(format!(
            "Unexpected legacy log directory: {}",
            dir.display()
        ));
    }
    let mut entries = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            walk_logs(moves, root, &path, logs, prefix)?;
        } else if kind.is_file() {
            if entry.file_name() == ".DS_Store" {
                continue;
            }
            let target = logs.join(log_name(root, &path, prefix)?);
            push_move(moves, path, target, None, false)?;
        } else {
            return Err(format!("Unsafe legacy log entry: {}", path.display()));
        }
    }
    Ok(())
}

fn physical_path(path: &Path) -> Result<PathBuf, String> {
    let mut current = path;
    let mut suffix = Vec::new();
    loop {
        match fs::canonicalize(current) {
            Ok(mut resolved) => {
                for component in suffix.iter().rev() {
                    resolved.push(component);
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                suffix.push(
                    current
                        .file_name()
                        .ok_or("Cannot resolve path")?
                        .to_os_string(),
                );
                current = current.parent().ok_or("Cannot resolve path parent")?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn validate_roots(user: &Path, home: &Path) -> Result<(), String> {
    use std::path::Component;
    if home == user
        || home.parent().is_none()
        || home
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("NEO_HOME cannot overlap the user home or contain dot components".into());
    }
    for relative in [
        "Library/Application Support/NeoY",
        "Library/Logs/NeoY",
        ".local/share/neo",
        ".local/state/neo",
        ".config/neo",
        ".local/share/neo-rust",
        ".neoy",
    ] {
        let legacy = user.join(relative);
        if home.starts_with(&legacy) || legacy.starts_with(home) {
            return Err(format!(
                "NEO_HOME overlaps a legacy root: {}",
                legacy.display()
            ));
        }
    }
    for relative in [
        "",
        "data",
        "state",
        "cache",
        "versions",
        "logs",
        "state/layout-migration",
    ] {
        let path = home.join(relative);
        if let Some(m) = metadata(&path)? {
            if !m.is_dir() || m.file_type().is_symlink() {
                return Err(format!("Unsafe migration directory: {}", path.display()));
            }
        }
    }
    let logs = home.join("logs");
    if logs.is_dir() {
        for entry in fs::read_dir(&logs).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                return Err(format!(
                    "Neo logs must contain regular files only: {}",
                    entry.path().display()
                ));
            }
        }
    }
    Ok(())
}

fn write_cursor(path: &Path, value: usize) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing cursor parent")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(value.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.error.to_string())?;
    sync_dir(dir)
}

fn read_cursor(path: &Path, count: usize) -> Result<usize, String> {
    match metadata(path)? {
        None => Ok(0),
        Some(m) if m.is_file() && !m.file_type().is_symlink() && m.len() <= 20 => {
            let cursor = fs::read_to_string(path)
                .map_err(|e| e.to_string())?
                .parse::<usize>()
                .map_err(|_| "Invalid migration cursor")?;
            if cursor > count {
                return Err("Migration cursor exceeds plan".into());
            }
            Ok(cursor)
        }
        Some(_) => Err("Unsafe migration cursor".into()),
    }
}

fn build_plan(user: &Path, home: &Path) -> Result<Plan, String> {
    validate_roots(user, home)?;
    let physical_home = physical_path(home)?;
    if physical_home == physical_path(user)? {
        return Err("NEO_HOME resolves to the user home".into());
    }
    for relative in [
        "Library/Application Support/NeoY",
        "Library/Logs/NeoY",
        ".local/share/neo",
        ".local/state/neo",
        ".config/neo",
        ".local/share/neo-rust",
        ".neoy",
    ] {
        let legacy = physical_path(&user.join(relative))?;
        if physical_home.starts_with(&legacy) || legacy.starts_with(&physical_home) {
            return Err("NEO_HOME physically overlaps a legacy root".into());
        }
    }
    let logs = home.join("logs");
    let app = user.join("Library/Application Support/NeoY");
    let old_logs = user.join("Library/Logs/NeoY");
    let old_handoff = user.join(".neoy");
    let old_neo = user.join(".neo");
    let mut moves = Vec::new();
    walk_logs(&mut moves, &old_logs, &old_logs, &logs, "")?;
    walk_logs(
        &mut moves,
        &app.join("logs"),
        &app.join("logs"),
        &logs,
        "app",
    )?;
    // Old launchd and updater log paths remain usable by rollback tooling.
    for (dir, prefix) in [(&old_handoff, ""), (&old_neo, ""), (&app, "app")] {
        if let Some(meta) = metadata(dir)? {
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err(format!("Unsafe legacy root {}", dir.display()));
            }
            let mut entries = fs::read_dir(dir)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("log") {
                    let dest = logs.join(log_name(dir, &p, prefix)?);
                    push_move(&mut moves, p, dest.clone(), Some(dest), false)?;
                }
            }
        }
    }
    // These are Neo-owned service logs referenced by legacy launchd jobs.
    // Do not move Project-owned provider logs or unrelated services.
    for (base, stem, label) in [
        (
            user.join("Library/Logs/Neo"),
            "com.neo.models.gateway",
            "models-gateway",
        ),
        (
            user.join("Library/Logs/Neo"),
            "com.neo.models.tunnel",
            "models-tunnel",
        ),
        (
            user.join("Library/Logs/Neo"),
            "compute-web-gateway",
            "compute-web-gateway",
        ),
        (
            user.join("Library/Logs/Neo"),
            "gpu-web-gateway",
            "gpu-web-gateway",
        ),
        (
            user.join("Library/Logs/Neo"),
            "gpu-web-tunnel",
            "gpu-web-tunnel",
        ),
        (
            app.join("monitoring/shortcuts"),
            "launchd",
            "shortcuts-monitor",
        ),
        (
            app.join("monitoring/shortcuts"),
            "repair",
            "shortcuts-repair",
        ),
    ] {
        for stream in ["stdout", "stderr"] {
            let source = base.join(format!("{stem}.{stream}.log"));
            let dest = logs.join(format!("{label}.{stream}.log"));
            push_move(&mut moves, source, dest.clone(), Some(dest), false)?;
        }
    }
    // Move the now-empty historical log trees out of logs/. Do not discard
    // filesystem metadata or any manually archived regular log file.
    for (source, name) in [
        (old_logs, "legacy-app-log-tree"),
        (app.join("logs"), "legacy-support-log-tree"),
    ] {
        push_move(
            &mut moves,
            source,
            home.join("state/layout-migration").join(name),
            Some(logs.clone()),
            true,
        )?;
    }
    for (source, relative) in [
        (app, "data/app"),
        (user.join(".local/share/neo"), "data/harness"),
        (user.join(".local/state/neo"), "state/harness"),
        (user.join(".config/neo"), "data/service-config"),
        (user.join(".local/share/neo-rust"), "versions/harness"),
        (old_handoff, "state/app-handoff"),
        (old_neo.join("execution-queue"), "state/execution-queue"),
        (
            old_neo.join("package-service-updater"),
            "state/package-service-updater",
        ),
    ] {
        let dest = home.join(relative);
        push_move(&mut moves, source, dest.clone(), Some(dest), true)?;
    }
    let plan = Plan {
        version: 1,
        user_home: user.into(),
        neo_home: home.into(),
        moves,
    };
    let mut destinations = BTreeSet::new();
    for op in &plan.moves {
        if !destinations.insert(op.destination.clone()) || metadata(&op.destination)?.is_some() {
            return Err(format!(
                "Migration destination collision: {}",
                op.destination.display()
            ));
        }
        // Detect cross-volume moves before any data is relocated.
        let mut parent = op.destination.as_path();
        while metadata(parent)?.is_none() {
            parent = parent.parent().ok_or("No migration destination ancestor")?;
        }
        let m = fs::metadata(parent).map_err(|e| e.to_string())?;
        if m.dev() != op.dev {
            return Err(format!(
                "Cross-filesystem migration is not supported: {}",
                op.source.display()
            ));
        }
    }
    Ok(plan)
}

fn same(m: &fs::Metadata, op: &Move) -> bool {
    !m.file_type().is_symlink()
        && m.dev() == op.dev
        && m.ino() == op.ino
        && if op.directory {
            m.is_dir()
        } else {
            m.is_file()
        }
}

#[cfg(target_os = "macos")]
fn rename_exclusive(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(source.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
fn rename_exclusive(source: &Path, destination: &Path) -> io::Result<()> {
    if fs::symlink_metadata(destination).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination exists",
        ));
    }
    // Neo.app's coordinated migrator is macOS-only; do not pretend this
    // check plus rename is an atomic no-clobber operation on other platforms.
    let _ = source;
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "native migration requires macOS",
    ))
}

fn apply_move(op: &Move) -> Result<(), String> {
    let src = metadata(&op.source)?;
    let dst = metadata(&op.destination)?;
    match (&src, &dst) {
        (Some(s), None) if same(s, op) => {
            let parent = op
                .destination
                .parent()
                .ok_or("Missing destination parent")?;
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            rename_exclusive(&op.source, &op.destination)
                .map_err(|e| format!("Move {} failed: {e}", op.source.display()))?;
            sync_dir(parent)?;
            sync_dir(op.source.parent().ok_or("Missing source parent")?)?;
        }
        (_, Some(d)) if same(d, op) => {
            // Resume after rename, including old paths already redirected
            // through a migrated parent directory.
            if let Some(s) = &src {
                let alias_ok = op.alias.as_ref().is_some_and(|a| {
                    s.file_type().is_symlink() && fs::read_link(&op.source).ok().as_ref() == Some(a)
                });
                if !alias_ok && !same(s, op) {
                    return Err(format!(
                        "Legacy source changed during migration: {}",
                        op.source.display()
                    ));
                }
            }
        }
        _ => {
            return Err(format!(
                "Migration source or destination changed: {}",
                op.source.display()
            ))
        }
    }
    if let Some(target) = &op.alias {
        if metadata(&op.source)?.is_none() {
            symlink(target, &op.source).map_err(|e| format!("Cannot create legacy alias: {e}"))?;
            sync_dir(op.source.parent().ok_or("Missing alias parent")?)?;
        } else if fs::read_link(&op.source).ok().as_ref() != Some(target) {
            return Err(format!("Legacy alias conflict: {}", op.source.display()));
        }
    }
    Ok(())
}

fn show(paths: &NeoPaths) -> Value {
    json!({"neoHome":paths.home,"config":paths.config,"migrated":paths.migrated,
        "appData":paths.app_data(),"logs":paths.logs(),"harnessData":paths.harness_data(),
        "harnessState":paths.harness_state(),"serviceConfig":paths.service_config(),
        "harnessRuntime":paths.harness_runtime(),"handoff":paths.handoff(),
        "executionQueue":paths.execution_queue(),"packageServiceUpdater":paths.package_service_updater(),
        "cache":paths.home.join("cache")})
}

fn migrate(user: &Path, paths: &NeoPaths) -> Result<Value, String> {
    if paths.migrated {
        return Ok(show(paths));
    }
    // The offline flag is an explicit operator assertion, not a service stop.
    // All app/Harness/service writers must be quiescent before this command.
    validate_roots(user, &paths.home)?;
    private_dir(&paths.home)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(paths.home.join("layout.lock"))
        .map_err(|e| e.to_string())?;
    if !lock.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Unsafe layout lock".into());
    }
    lock.try_lock()
        .map_err(|_| "Another Neo layout migration is active")?;
    let paths = NeoPaths::with_home(user, &paths.home)?;
    if paths.migrated {
        return Ok(show(&paths));
    }
    let journal = paths.home.join(PLAN);
    let plan = match metadata(&journal)? {
        Some(m) if m.is_file() && !m.file_type().is_symlink() && m.len() <= 8 * 1024 * 1024 => {
            serde_json::from_slice::<Plan>(&fs::read(&journal).map_err(|e| e.to_string())?)
                .map_err(|_| "Invalid Neo path migration plan")?
        }
        Some(_) => return Err("Unsafe Neo path migration plan".into()),
        None => {
            let plan = build_plan(user, &paths.home)?;
            private_dir(&paths.home.join("state"))?;
            let bytes = serde_json::to_vec_pretty(&plan).map_err(|e| e.to_string())?;
            if bytes.len() > 8 * 1024 * 1024 {
                return Err("Neo migration plan exceeds size limit".into());
            }
            atomic_new(&journal, &bytes)?;
            plan
        }
    };
    if plan.version != 1 || plan.user_home != user || plan.neo_home != paths.home {
        return Err("Migration plan does not belong to this Neo home".into());
    }
    for name in [
        "data",
        "state",
        "cache",
        "versions",
        "logs",
        "state/layout-migration",
    ] {
        private_dir(&paths.home.join(name))?;
    }
    let cursor = paths.home.join(CURSOR);
    let next = read_cursor(&cursor, plan.moves.len())?;
    for (index, op) in plan.moves.iter().enumerate().skip(next) {
        if !op.source.starts_with(user)
            || !op.destination.starts_with(&paths.home)
            || op
                .alias
                .as_ref()
                .is_some_and(|a| !a.starts_with(&paths.home))
        {
            return Err("Migration plan contains paths outside the owned roots".into());
        }
        apply_move(op)?;
        write_cursor(&cursor, index + 1)?;
    }
    // Fresh installations still get an identical root structure.
    for name in [
        "data/app",
        "data/harness",
        "data/service-config",
        "state/harness",
        "state/app-handoff",
        "versions/harness",
    ] {
        private_dir(&paths.home.join(name))?;
    }
    for op in &plan.moves {
        let Some(m) = metadata(&op.destination)? else {
            return Err(format!(
                "Migration read-back missing: {}",
                op.destination.display()
            ));
        };
        if !same(&m, op) {
            return Err(format!(
                "Migration read-back mismatch: {}",
                op.destination.display()
            ));
        }
        if let Some(alias) = &op.alias {
            if fs::read_link(&op.source).ok().as_ref() != Some(alias) {
                return Err(format!(
                    "Migration alias read-back mismatch: {}",
                    op.source.display()
                ));
            }
        }
    }
    atomic_new(&paths.home.join(MARKER), b"1\n")?;
    Ok(show(&NeoPaths::with_home(user, &paths.home)?))
}

/// Public read-only diagnostics, including pending recovery state.
pub fn diagnostics() -> Result<String, String> {
    let user = crate::workspace::home()?;
    let paths = NeoPaths::migration_view(&user)?;
    let value = if paths.pending {
        json!({"neoHome":paths.home,"migrated":false,"migrationPending":true,
               "recovery":"Resume the coordinated Neo installer with all writers stopped"})
    } else {
        show(&paths)
    };
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

// The offline installer owns quiescence. Check actual open files as a second
// fence; this is not a replacement for unloading supervising services.
fn ensure_no_open_files(user: &Path, home: &Path) -> Result<(), String> {
    use std::process::Command;
    let mut roots = vec![home.to_path_buf()];
    for suffix in [
        "Library/Application Support/NeoY",
        "Library/Logs/NeoY",
        ".neoy",
        ".neo",
        ".config/neo",
        ".local/share/neo",
        ".local/state/neo",
        ".local/share/neo-rust",
    ] {
        roots.push(user.join(suffix));
    }
    // Do not reject unrelated Project provider logs in Library/Logs/Neo.
    for stem in [
        "com.neo.models.gateway",
        "com.neo.models.tunnel",
        "compute-web-gateway",
        "gpu-web-gateway",
        "gpu-web-tunnel",
    ] {
        for stream in ["stdout", "stderr"] {
            roots.push(
                user.join("Library/Logs/Neo")
                    .join(format!("{stem}.{stream}.log")),
            );
        }
    }
    let canonical = roots
        .iter()
        .map(|p| physical_path(p))
        .collect::<Result<Vec<_>, _>>()?;
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-w", "-Fpn", "-a", "-u"])
        .arg(unsafe { libc::geteuid() }.to_string())
        .output()
        .map_err(|_| "Cannot inspect open Neo files; migration refused")?;
    if !output.status.success() {
        return Err("Cannot verify Neo file quiescence; migration refused".into());
    }
    let self_pid = std::process::id();
    let mut pid = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse::<u32>().ok();
        } else if let Some(name) = line.strip_prefix('n') {
            if pid == Some(self_pid) {
                continue;
            }
            let path = Path::new(name);
            if path.is_absolute()
                && (roots.iter().any(|root| path.starts_with(root))
                    || canonical.iter().any(|root| path.starts_with(root)))
            {
                return Err(format!("Neo storage is still in use (PID {}); stop affected writers before installation", pid.unwrap_or(0)));
            }
        }
    }
    Ok(())
}

pub(crate) fn installer_hook(args: &[String]) -> Result<Value, String> {
    let user = crate::workspace::home()?;
    let paths = NeoPaths::migration_view(&user)?;
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--prepare"] => {
            if paths.migrated {
                return Ok(show(&paths));
            }
            ensure_no_open_files(&user, &paths.home)?;
            if paths.pending {
                return Ok(json!({"migrationPending":true}));
            }
            serde_json::to_value(build_plan(&user, &paths.home)?).map_err(|e| e.to_string())
        }
        ["--offline"] => {
            if !paths.migrated {
                ensure_no_open_files(&user, &paths.home)?;
            }
            migrate(&user, &paths)
        }
        _ => Err("Invalid native installer layout hook".into()),
    }
}
