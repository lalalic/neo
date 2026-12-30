//! Neo-owned configuration storage. Relay and project configuration are not
//! part of this store. Read-only commands never create or migrate files.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

pub use neo_paths::NeoPaths;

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallbackRule {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port_range: Option<Vec<u16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    setup_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    get_navigation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consent_origin: Option<bool>,
}

#[derive(Serialize, Deserialize)]
struct CallbackTable {
    callbacks: Vec<CallbackRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallbackChange {
    expected: Option<Vec<CallbackRule>>,
    replacement: Vec<CallbackRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallbackPolicy {
    defaults: Vec<CallbackRule>,
    legacy: Option<Vec<CallbackRule>>,
    overrides: Option<Vec<CallbackRule>>,
    disabled: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyChange {
    expected: CallbackPolicy,
    overrides: Vec<CallbackRule>,
    disabled: Vec<String>,
}

fn callback_defaults() -> Result<Vec<CallbackRule>, String> {
    let defaults: CallbackTable = toml::from_str(include_str!("oauth-callback-defaults.toml"))
        .map_err(|_| "Invalid shipped OAuth callback defaults")?;
    Ok(defaults.callbacks)
}

fn child_table<'a>(
    parent: &'a mut dyn toml_edit::TableLike,
    key: &str,
) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    if !parent.contains_key(key) {
        parent.insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
    }
    parent
        .get_mut(key)
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or_else(|| "Invalid Neo OAuth configuration table".into())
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

    fn oauth(&self) -> Result<Option<&toml::Table>, String> {
        let Some(mcp) = self.sections.get("mcp") else {
            return Ok(None);
        };
        let mcp = mcp.as_table().ok_or("Invalid Neo MCP configuration")?;
        mcp.get("oauth")
            .map(|oauth| {
                oauth
                    .as_table()
                    .ok_or("Invalid Neo OAuth configuration".into())
            })
            .transpose()
    }

    fn callback_field<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, String> {
        self.oauth()?
            .and_then(|oauth| oauth.get(key))
            .map(|value| {
                value
                    .clone()
                    .try_into()
                    .map_err(|_| "Invalid Neo OAuth callback configuration".into())
            })
            .transpose()
    }

    fn policy(&self) -> Result<CallbackPolicy, String> {
        let policy = CallbackPolicy {
            defaults: callback_defaults()?,
            legacy: self.callback_field("callbacks")?,
            overrides: self.callback_field("callback_overrides")?,
            disabled: self.callback_field("disabled_callbacks")?,
        };
        if policy.legacy.is_some() && (policy.overrides.is_some() || policy.disabled.is_some()) {
            return Err("Conflicting legacy and override OAuth callback configurations".into());
        }
        if [&policy.legacy, &policy.overrides]
            .iter()
            .any(|rules| rules.as_ref().is_some_and(|r| r.len() > 128))
            || policy.disabled.as_ref().is_some_and(|ids| ids.len() > 128)
        {
            return Err("OAuth callback rule limit exceeded".into());
        }
        Ok(policy)
    }

    fn callbacks(&self) -> Result<Option<Vec<CallbackRule>>, String> {
        let policy = self.policy()?;
        if policy.overrides.is_some() || policy.disabled.is_some() {
            return Err("OAuth callback overrides require a compatible policy reader".into());
        }
        Ok(policy.legacy)
    }

    fn replace_policy(&mut self, change: PolicyChange) -> Result<(), String> {
        if self.policy()? != change.expected {
            return Err("OAuth callback configuration changed; retry the operation".into());
        }
        if change.overrides.len() > 128 || change.disabled.len() > 128 {
            return Err("OAuth callback rule limit exceeded".into());
        }
        let mcp = self
            .sections
            .entry("mcp")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let mcp = mcp.as_table_mut().ok_or("Invalid Neo MCP configuration")?;
        let oauth = mcp
            .entry("oauth")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let oauth = oauth
            .as_table_mut()
            .ok_or("Invalid Neo OAuth configuration")?;
        oauth.remove("callbacks");
        if change.overrides.is_empty() {
            oauth.remove("callback_overrides");
        } else {
            oauth.insert(
                "callback_overrides".into(),
                toml::Value::try_from(change.overrides)
                    .map_err(|_| "Cannot encode OAuth callback overrides")?,
            );
        }
        if change.disabled.is_empty() {
            oauth.remove("disabled_callbacks");
        } else {
            oauth.insert(
                "disabled_callbacks".into(),
                toml::Value::try_from(change.disabled)
                    .map_err(|_| "Cannot encode disabled OAuth callbacks")?,
            );
        }
        Ok(())
    }

    fn replace_callbacks(&mut self, change: CallbackChange) -> Result<(), String> {
        if self.callbacks()? != change.expected {
            return Err("OAuth callback configuration changed; retry the operation".into());
        }
        if change.replacement.len() > 128 {
            return Err("OAuth callback rule limit exceeded".into());
        }
        let value = toml::Value::try_from(change.replacement)
            .map_err(|_| "Cannot encode OAuth callback configuration")?;
        let mcp = self
            .sections
            .entry("mcp")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let mcp = mcp.as_table_mut().ok_or("Invalid Neo MCP configuration")?;
        let oauth = mcp
            .entry("oauth")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let oauth = oauth
            .as_table_mut()
            .ok_or("Invalid Neo OAuth configuration")?;
        oauth.insert("callbacks".into(), value);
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
        if previous.workspace.neo_root == config.workspace.neo_root
            && previous.sections == config.sections
        {
            return Ok(config);
        }
        // Preserve manually authored comments and all unrelated sections.
        let mut document = raw
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| "Invalid Neo TOML configuration".to_string())?;
        if previous.workspace.neo_root != config.workspace.neo_root {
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
        }
        if previous.sections != config.sections {
            let policy = config.policy()?;
            let mcp = child_table(document.as_table_mut(), "mcp")?;
            let oauth = child_table(mcp, "oauth")?;
            for (key, rules) in [
                ("callbacks", policy.legacy),
                ("callback_overrides", policy.overrides),
            ] {
                if let Some(callbacks) = rules {
                    let encoded = toml::to_string(&CallbackTable { callbacks })
                        .map_err(|_| "Cannot encode OAuth callback configuration")?;
                    let replacement = encoded
                        .parse::<toml_edit::DocumentMut>()
                        .map_err(|_| "Cannot encode OAuth callback configuration")?;
                    oauth.insert(key, replacement["callbacks"].clone());
                } else {
                    oauth.remove(key);
                }
            }
            if let Some(disabled) = policy.disabled {
                let array: toml_edit::Array = disabled.into_iter().collect();
                oauth.insert("disabled_callbacks", toml_edit::value(array));
            } else {
                oauth.remove("disabled_callbacks");
            }
        }
        document.to_string()
    } else {
        toml::to_string_pretty(&config)
            .map_err(|_| "Cannot encode Neo configuration".to_string())?
    };
    // Verify the exact edited document before replacing the owner's file.
    let readback: NeoConfig =
        toml::from_str(&data).map_err(|_| "Edited Neo configuration is invalid")?;
    if readback.schema_version != config.schema_version
        || readback.workspace.neo_root != config.workspace.neo_root
        || readback.sections != config.sections
    {
        return Err("Edited Neo configuration did not match requested state".into());
    }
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

pub const HELP: &str = "Neo configuration (workspace and OAuth callbacks)\n\n  neo config path\n  neo config paths                     # read-only storage diagnostics\n  neo config validate\n  neo config get workspace.neoRoot\n  neo config set workspace.neoRoot ABSOLUTE_PATH\n  neo config workspace                 # saved workspace JSON receipt\n  neo config migrate                   # explicit legacy workspace import\n\nDefault: ~/.neo/config.toml; NEO_HOME selects an absolute directory.\nNEO_ROOT overrides the effective project root for an invocation.\nStorage migration is owned by the installer; workspace import retains legacy JSON.\nOAuth callback policy: neo config oauth-callbacks get (JSON; null means not initialized), or neo config oauth-callbacks replace ABSOLUTE_CHANGE_JSON (compare-and-set). Layered policy: neo config oauth-callbacks policy (JSON), or neo config oauth-callbacks policy-replace ABSOLUTE_CHANGE_JSON (compare-and-set). Other modules and Relay are unchanged.";

pub fn run(args: &[String]) -> Result<String, String> {
    if matches!(args, []) || args == ["--help"] || args == ["-h"] || args == ["help"] {
        return Ok(HELP.into());
    }
    if args == ["paths"] {
        return crate::path_migration::diagnostics();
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
        ["oauth-callbacks", "get"] => {
            let config = NeoConfig::parse(&paths.config)?
                .ok_or("Neo configuration does not exist; run neo config migrate")?;
            serde_json::to_string(&config.callbacks()?)
                .map_err(|_| "Cannot encode OAuth callback configuration".into())
        }
        ["oauth-callbacks", "policy"] => {
            let config = NeoConfig::parse(&paths.config)?
                .ok_or("Neo configuration does not exist; run neo config migrate")?;
            serde_json::to_string(&config.policy()?)
                .map_err(|_| "Cannot encode OAuth callback policy".into())
        }
        [
            "oauth-callbacks",
            action @ ("replace" | "policy-replace"),
            input,
        ] => {
            let path = Path::new(input);
            if !path.is_absolute() {
                return Err("Callback change input must be an absolute path".into());
            }
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)
                .map_err(|_| "Cannot read callback change input")?;
            if !file
                .metadata()
                .map_err(|_| "Cannot read callback change metadata")?
                .is_file()
            {
                return Err("Invalid callback change input".into());
            }
            let mut bytes = Vec::new();
            file.take(MAX_CONFIG_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "Cannot read callback change input")?;
            if bytes.len() as u64 > MAX_CONFIG_BYTES {
                return Err("Oversized callback change input".into());
            }
            if *action == "policy-replace" {
                let change: PolicyChange = serde_json::from_slice(&bytes)
                    .map_err(|_| "Invalid callback policy change input")?;
                let config = update(&paths, |current| {
                    let mut config = current
                        .ok_or("Neo configuration does not exist; run neo config migrate")?;
                    config.replace_policy(change)?;
                    Ok(config)
                })?;
                return serde_json::to_string(&config.policy()?)
                    .map_err(|_| "Cannot encode OAuth callback policy".into());
            }
            let change: CallbackChange =
                serde_json::from_slice(&bytes).map_err(|_| "Invalid callback change input")?;
            let config = update(&paths, |current| {
                let mut config =
                    current.ok_or("Neo configuration does not exist; run neo config migrate")?;
                config.replace_callbacks(change)?;
                Ok(config)
            })?;
            serde_json::to_string(&config.callbacks()?)
                .map_err(|_| "Cannot encode OAuth callback configuration".into())
        }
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
