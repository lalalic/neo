//! Neo-owned configuration storage. Relay and project configuration are not
//! part of this store. Read-only commands never create or migrate files.
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct NeoPaths {
    pub home: PathBuf,
    pub config: PathBuf,
}

impl NeoPaths {
    pub fn resolve() -> Result<Self, String> {
        let user_home = crate::workspace::home()?;
        let home = env::var_os("NEO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home.join(".neo"));
        if !home.is_absolute() {
            return Err("NEO_HOME must be an absolute path".into());
        }
        Ok(Self {
            config: home.join("config.toml"),
            home,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceSection {
    #[serde(rename = "neoRoot")]
    neo_root: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NeoConfig {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    workspace: WorkspaceSection,
    // Preserve independent sections without reading or exposing their values.
    #[serde(flatten)]
    sections: toml::Table,
}

impl NeoConfig {
    fn read(path: &Path) -> Result<Option<(Self, String)>, String> {
        // Reject symlinks, FIFOs, devices and overlarge files before parsing.
        // O_NONBLOCK prevents an unexpected FIFO from hanging the CLI.
        let file = match fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read Neo config: {e}")),
        };
        let info = file.metadata().map_err(|e| e.to_string())?;
        if !info.is_file() || info.len() > MAX_CONFIG_BYTES {
            return Err("Invalid or oversized Neo configuration file".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_CONFIG_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_CONFIG_BYTES {
            return Err("Oversized Neo configuration file".into());
        }
        let data = String::from_utf8(bytes).map_err(|_| "Neo configuration must be UTF-8")?;
        // Parser diagnostics may contain configuration values; do not echo them.
        let config: Self = toml::from_str(&data)
            .map_err(|_| format!("Invalid Neo TOML configuration at {}", path.display()))?;
        config.validate_schema()?;
        Ok(Some((config, data)))
    }

    fn parse(path: &Path) -> Result<Option<Self>, String> {
        Self::read(path).map(|value| value.map(|(config, _)| config))
    }

    fn validate_schema(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("Unsupported Neo configuration schema version".into());
        }
        if !self.workspace.neo_root.is_absolute() {
            return Err("NEO_ROOT must be an absolute path".into());
        }
        if self.sections.values().any(|value| !value.is_table()) {
            return Err("Neo configuration sections must be tables".into());
        }
        Ok(())
    }

    fn new(root: PathBuf) -> Self {
        Self {
            schema_version: 1,
            workspace: WorkspaceSection { neo_root: root },
            sections: toml::Table::new(),
        }
    }
}

pub fn validate_root(root: &Path) -> Result<PathBuf, String> {
    if !root.is_absolute() {
        return Err("NEO_ROOT must be an absolute path".into());
    }
    if !root.is_dir() {
        return Err(format!(
            "NEO_ROOT is not an accessible directory: {}",
            root.display()
        ));
    }
    root.canonicalize().map_err(|_| {
        format!(
            "NEO_ROOT is not an accessible directory: {}",
            root.display()
        )
    })
}

pub fn configured_workspace() -> Result<Option<PathBuf>, String> {
    let paths = NeoPaths::resolve()?;
    Ok(NeoConfig::parse(&paths.config)?.map(|config| config.workspace.neo_root))
}

fn update(
    paths: &NeoPaths,
    change: impl FnOnce(Option<NeoConfig>) -> Result<NeoConfig, String>,
) -> Result<NeoConfig, String> {
    fs::create_dir_all(&paths.home).map_err(|e| e.to_string())?;
    let lock_path = paths.home.join("config.lock");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(lock_path)
        .map_err(|e| e.to_string())?;
    if !lock.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Invalid Neo configuration lock file".into());
    }
    // Configuration writes are also called synchronously from the app.
    // A stalled writer must not freeze its settings UI indefinitely.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err("Neo configuration is busy; retry the operation".into());
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(format!("Cannot lock Neo configuration: {e}"));
            }
        }
    }
    // Read and update while holding a separate stable lock file, not the
    // replaceable config inode. All writes are full atomic replacements.
    let before = NeoConfig::read(&paths.config)?;
    let config = change(before.as_ref().map(|(config, _)| config.clone()))?;
    config.validate_schema()?;
    validate_root(&config.workspace.neo_root)?;
    let data = if let Some((previous, raw)) = before {
        if previous.workspace.neo_root == config.workspace.neo_root {
            return Ok(config);
        }
        // Preserve manually authored comments and all unrelated sections.
        let mut document = raw
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| "Invalid Neo TOML configuration".to_string())?;
        let root = config
            .workspace
            .neo_root
            .to_str()
            .ok_or("NEO_ROOT is not UTF-8")?;
        let current = document["workspace"]["neoRoot"]
            .as_value_mut()
            .ok_or("Invalid Neo workspace value")?;
        let decor = current.decor().clone();
        *current = toml_edit::Value::from(root);
        *current.decor_mut() = decor;
        document.to_string()
    } else {
        toml::to_string_pretty(&config)
            .map_err(|_| "Cannot encode Neo configuration".to_string())?
    };
    // A successful write must remain readable under the same limit.
    if data.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Updated Neo configuration exceeds size limit".into());
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&paths.home).map_err(|e| e.to_string())?;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    temporary
        .write_all(data.as_bytes())
        .map_err(|e| e.to_string())?;
    temporary.as_file().sync_all().map_err(|e| e.to_string())?;
    temporary
        .persist(&paths.config)
        .map_err(|e| e.error.to_string())?;
    fs::File::open(&paths.home)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(config)
}

pub const HELP: &str = "Neo configuration (workspace-only staged migration)\n\n  neo config path\n  neo config validate\n  neo config get workspace.neoRoot\n  neo config set workspace.neoRoot ABSOLUTE_PATH\n  neo config workspace                 # saved workspace JSON receipt\n  neo config migrate                   # explicit legacy workspace import\n\nDefault: ~/.neo/config.toml; NEO_HOME selects an absolute directory.\nNEO_ROOT overrides the effective project root for an invocation.\nMigration retains legacy JSON and requires a coordinated app cutover.\nOther configuration modules and Relay are unchanged.";

pub fn run(args: &[String]) -> Result<String, String> {
    if matches!(args, []) || args == ["--help"] || args == ["-h"] || args == ["help"] {
        return Ok(HELP.into());
    }
    let paths = NeoPaths::resolve()?;
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["path"] => Ok(paths.config.display().to_string()),
        ["validate"] => {
            let config = NeoConfig::parse(&paths.config)?
                .ok_or("Neo configuration does not exist; run neo config migrate")?;
            validate_root(&config.workspace.neo_root)?;
            Ok("valid".into())
        }
        ["workspace"] => {
            let config = NeoConfig::parse(&paths.config)?
                .ok_or("Neo configuration does not exist; run neo config migrate")?;
            Ok(serde_json::json!({"schemaVersion":config.schema_version,"neoRoot":config.workspace.neo_root}).to_string())
        }
        ["get", "workspace.neoRoot"] => configured_workspace()?
            .map(|root| root.display().to_string())
            .ok_or_else(|| "Neo configuration does not exist; run neo config migrate".into()),
        ["migrate"] => {
            let config = update(&paths, |current| match current {
                Some(config) => Ok(config),
                None => Ok(NeoConfig::new(validate_root(
                    &crate::workspace::legacy_configured_root()?,
                )?)),
            })?;
            Ok(serde_json::json!({"schemaVersion":config.schema_version,"neoRoot":config.workspace.neo_root}).to_string())
        }
        ["set", "workspace.neoRoot", root] => {
            let root = validate_root(Path::new(root))?;
            let config = update(&paths, |current| {
                let mut config =
                    current.ok_or("Neo configuration does not exist; run neo config migrate")?;
                config.workspace.neo_root = root;
                Ok(config)
            })?;
            Ok(serde_json::json!({"schemaVersion":config.schema_version,"neoRoot":config.workspace.neo_root}).to_string())
        }
        _ => Err("Invalid neo config command; see neo config --help".into()),
    }
}
