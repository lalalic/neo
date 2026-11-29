//! Shared native paths. The explicit offline migration commits layout-v1
//! only after legacy data has been moved and compatibility links installed.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct NeoPaths {
    pub home: PathBuf,
    pub config: PathBuf,
    user_home: PathBuf,
    pub migrated: bool,
    pub pending: bool,
}

impl NeoPaths {
    pub fn resolve() -> Result<Self, String> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME is not set")?;
        Self::for_home(&home)
    }

    pub fn for_home(user_home: &Path) -> Result<Self, String> {
        let paths = Self::migration_view(user_home)?;
        if paths.pending {
            return Err("Neo path migration is pending; keep services stopped and resume neo paths migrate --offline".into());
        }
        Ok(paths)
    }

    // Only the offline migration command may inspect an unfinished layout.
    pub fn migration_view(user_home: &Path) -> Result<Self, String> {
        let home = env::var_os("NEO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home.join(".neo"));
        Self::with_home(user_home, &home)
    }

    pub fn with_home(user_home: &Path, home: &Path) -> Result<Self, String> {
        if !user_home.is_absolute() || !home.is_absolute() {
            return Err("HOME and NEO_HOME must be absolute paths".into());
        }
        let marker = home.join("layout-v1");
        let migrated = match fs::symlink_metadata(&marker) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() && meta.len() == 2 => {
                if fs::read(&marker).map_err(|e| e.to_string())? != b"1\n" {
                    return Err("Invalid Neo layout marker".into());
                }
                true
            }
            Ok(_) => return Err("Invalid Neo layout marker".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.to_string()),
        };
        let pending = if migrated {
            false
        } else {
            match fs::symlink_metadata(home.join("state/layout-migration.json")) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => return Err(e.to_string()),
            }
        };
        Ok(Self {
            home: home.into(),
            config: home.join("config.toml"),
            user_home: user_home.into(),
            migrated,
            pending,
        })
    }

    fn selected(&self, canonical: &str, legacy: &str) -> PathBuf {
        if self.migrated {
            self.home.join(canonical)
        } else {
            self.user_home.join(legacy)
        }
    }
    pub fn app_data(&self) -> PathBuf {
        self.selected("data/app", "Library/Application Support/NeoY")
    }
    pub fn logs(&self) -> PathBuf {
        self.selected("logs", "Library/Logs/NeoY")
    }
    pub fn harness_data(&self) -> PathBuf {
        self.selected("data/harness", ".local/share/neo")
    }
    pub fn harness_state(&self) -> PathBuf {
        self.selected("state/harness", ".local/state/neo")
    }
    pub fn service_config(&self) -> PathBuf {
        self.selected("data/service-config", ".config/neo")
    }
    pub fn harness_runtime(&self) -> PathBuf {
        self.selected("versions/harness", ".local/share/neo-rust")
    }
    pub fn execution_queue(&self) -> PathBuf {
        self.selected("state/execution-queue", ".neo/execution-queue")
    }
    pub fn package_service_updater(&self) -> PathBuf {
        self.selected(
            "state/package-service-updater",
            ".neo/package-service-updater",
        )
    }
    pub fn handoff(&self) -> PathBuf {
        self.selected("state/app-handoff/inbox", ".neoy/inbox")
    }
}
