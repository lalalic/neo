//! `neo app`: installs, updates, rolls back and runs Neo mini apps (小程序).
//!
//! Each mini app is a folder in the Harness, `apps/<id>/`, holding its pages
//! (`web/`), its optional Node service (`server/`) and `mini-app.json`.
//! Installing copies that folder to a private version, so an app can be
//! updated or rolled back alone. The Harness owns packages and processes. Neo.app owns sign-in,
//! guest links and the public route, and reads the files written here:
//!
//! - `versions/mini-apps/<id>/<digest>/`  immutable package
//! - `data/mini-apps/<id>/install.json`   active and previous digest
//! - `data/mini-apps/<id>/run.json`       loopback port and token (0600)
//! - `data/mini-apps/<id>/files/`         the app's own data, never removed here
mod package;
mod runtime;

use neo_paths::NeoPaths;
use package::Manifest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const USAGE: &str = "usage: neo app list | status ID | install ID|ABSOLUTE_DIR --apply | rollback ID --apply | start|stop|restart ID --apply | remove ID --apply";

#[derive(Serialize, Deserialize, Clone)]
struct Install {
    id: String,
    active: String,
    #[serde(default)]
    previous: Option<String>,
    source: String,
    installed_at: String,
}

pub(crate) struct App {
    id: String,
    data: PathBuf,
    versions: PathBuf,
}

pub(crate) fn private_dir(path: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| format!("Cannot create {}: {e}", path.display()))
}

/// Replaces a private file in one step so a reader never sees half of it.
pub(crate) fn write_private(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let temp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("Cannot write {}: {e}", path.display())
    })
}

impl App {
    fn new(paths: &NeoPaths, id: &str) -> Result<Self, String> {
        if !package::valid_id(id) {
            return Err("invalid mini app id".into());
        }
        Ok(Self {
            id: id.into(),
            data: paths.home.join("data/mini-apps").join(id),
            versions: paths.home.join("versions/mini-apps").join(id),
        })
    }
    fn install_file(&self) -> PathBuf {
        self.data.join("install.json")
    }
    fn installed(&self) -> Result<Install, String> {
        let bytes = fs::read(self.install_file())
            .map_err(|_| format!("mini app is not installed: {}", self.id))?;
        let value: Install =
            serde_json::from_slice(&bytes).map_err(|_| "invalid install.json".to_string())?;
        let digests = std::iter::once(&value.active).chain(value.previous.iter());
        if value.id != self.id || !digests.into_iter().all(|d| package::valid_digest(d)) {
            return Err("invalid install.json".into());
        }
        Ok(value)
    }
    fn package_dir(&self, digest: &str) -> PathBuf {
        self.versions.join(digest)
    }
    /// One change per app at a time, across processes.
    fn lock(&self) -> Result<fs::File, String> {
        use std::os::fd::AsRawFd;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(self.data.join(".lock"))
            .map_err(|e| e.to_string())?;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err("Cannot lock the mini app".into());
        }
        Ok(file)
    }
    fn describe(&self) -> Result<Value, String> {
        let install = self.installed()?;
        let manifest = Manifest::read(&self.package_dir(&install.active))?;
        Ok(json!({
            "id": self.id, "title": manifest.title, "path": format!("/apps/{}/", self.id),
            "active": install.active, "previous": install.previous, "source": install.source,
            "installed_at": install.installed_at, "guest": manifest.guest,
            "server": if manifest.server.is_none() { "none" } else if runtime::healthy(self, &install.active) { "running" } else { "stopped" },
        }))
    }
    fn start(&self) -> Result<(), String> {
        let install = self.installed()?;
        let dir = self.package_dir(&install.active);
        match Manifest::read(&dir)?.server {
            Some(server) if !runtime::healthy(self, &install.active) => {
                runtime::start(self, &dir, &server, &install.active)
            }
            _ => Ok(()),
        }
    }
    /// Makes a version active. If it does not come up, the former one returns.
    fn activate(&self, next: Install) -> Result<(), String> {
        let before = self.installed().ok();
        write_private(&self.install_file(), &next)?;
        let Err(problem) = self.start() else {
            return Ok(());
        };
        let _ = runtime::stop(self);
        let recovered = match before {
            Some(old) => {
                write_private(&self.install_file(), &old)?;
                match self.start() {
                    Ok(()) => "the former version is running again".to_string(),
                    Err(e) => format!("the former version is active but did not start: {e}"),
                }
            }
            None => {
                let _ = fs::remove_file(self.install_file());
                "nothing was installed".to_string()
            }
        };
        Err(format!("{problem}; {recovered}"))
    }
}

fn harness_apps() -> Result<PathBuf, String> {
    Ok(crate::workspace::harness_root()?.join("apps"))
}

fn install(paths: &NeoPaths, source: &str) -> Result<Value, String> {
    let in_harness = package::valid_id(source);
    let folder = if in_harness {
        harness_apps()?.join(source)
    } else {
        PathBuf::from(source)
    };
    if !folder.is_absolute() {
        return Err("install needs an app in the Harness or an absolute folder path".into());
    }
    let app = App::new(paths, &Manifest::read(&folder)?.id)?;
    if in_harness && app.id != source {
        return Err("the app folder name and its id differ".into());
    }
    let (manifest, files) = package::collect(&folder, Some(&app.versions))?;
    private_dir(&app.data.join("files"))?;
    private_dir(&app.versions)?;
    let _lock = app.lock()?;
    let digest = package::digest(&files);
    package::store(&files, &app.package_dir(&digest))?;
    let old = app.installed().ok();
    let previous = match &old {
        Some(o) if o.active == digest => o.previous.clone(),
        Some(o) => Some(o.active.clone()),
        None => None,
    };
    app.activate(Install {
        id: manifest.id,
        active: digest,
        previous,
        source: source.to_string(),
        installed_at: chrono::Utc::now().to_rfc3339(),
    })?;
    // Keep what is active and what a rollback needs.
    let now = app.installed()?;
    for entry in fs::read_dir(&app.versions).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if package::valid_digest(&name)
            && name != now.active
            && Some(&name) != now.previous.as_ref()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    app.describe()
}

/// An app folder that is not installed: an entry to an existing page, an app
/// waiting for `install`, or a folder with a mistake in it.
fn in_harness(name: &str) -> Value {
    let manifest = harness_apps().and_then(|apps| Manifest::read(&apps.join(name)));
    match manifest {
        Ok(m) if m.id != name => json!({"id": name, "error": "the folder name and id differ"}),
        Ok(m) => match m.opens {
            Some(path) => json!({"id": name, "title": m.title, "path": path, "order": m.order}),
            None => json!({"id": name, "title": m.title, "installed": false}),
        },
        Err(error) => json!({"id": name, "error": error}),
    }
}

fn list(paths: &NeoPaths) -> Result<Value, String> {
    let folders = [Some(paths.home.join("data/mini-apps")), harness_apps().ok()];
    let mut names: Vec<String> = folders
        .iter()
        .flatten()
        .flat_map(fs::read_dir)
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| package::valid_id(n))
        .collect();
    names.sort();
    names.dedup();
    let mut rows = Vec::new();
    for name in names {
        let app = App::new(paths, &name)?;
        rows.push(if app.install_file().exists() {
            app.describe()
                .unwrap_or_else(|e| json!({"id": name, "error": e}))
        } else {
            in_harness(&name)
        });
    }
    Ok(json!(rows))
}

pub fn run(args: &[String]) -> Result<Value, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    // Refuse malformed or unconfirmed changes before touching anything.
    let (action, target) = match words.as_slice() {
        ["list"] => return list(&NeoPaths::resolve()?),
        ["status", id] => return App::new(&NeoPaths::resolve()?, id)?.describe(),
        [action @ ("install" | "rollback" | "start" | "stop" | "restart" | "remove"), target, "--apply"] => {
            (*action, *target)
        }
        _ => return Err(USAGE.into()),
    };
    let paths = NeoPaths::resolve()?;
    if action == "install" {
        return install(&paths, target);
    }
    let app = App::new(&paths, target)?;
    app.installed()?;
    let _lock = app.lock()?;
    match action {
        "start" => app.start()?,
        "stop" => runtime::stop(&app)?,
        "restart" => {
            runtime::stop(&app)?;
            app.start()?;
        }
        "rollback" => {
            let now = app.installed()?;
            let previous = now.previous.clone().ok_or("there is no former version")?;
            app.activate(Install {
                active: previous,
                previous: Some(now.active.clone()),
                ..now
            })?;
        }
        _ => {
            runtime::stop(&app)?;
            fs::remove_file(app.install_file()).map_err(|e| e.to_string())?;
            return Ok(json!({"id": app.id, "removed": true, "data_kept": app.data.join("files")}));
        }
    }
    app.describe()
}
