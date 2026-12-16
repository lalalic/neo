use neo_paths::NeoPaths;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const HELP: &str = "Neo public read-only file mounts\n\n  neo files list\n  neo files mount NAME ABSOLUTE_DIRECTORY\n  neo files unmount NAME\n  neo files url ABSOLUTE_FILE_OR_FOLDER\n\nWARNING: All visible filenames and files within a mounted directory are publicly browseable over HTTPS. Mount only directories intended for public sharing.";

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 64
        || name == "_neoy"
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("invalid or reserved mount name".into());
    }
    Ok(())
}

fn load(path: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid mount configuration (not modified): {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save(path: &Path, mounts: &BTreeMap<String, PathBuf>) -> Result<(), String> {
    let parent = path.parent().ok_or("invalid configuration path")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut tmp, mounts).map_err(|e| e.to_string())?;
    tmp.write_all(b"\n").map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn absolute_existing(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if !path.is_absolute() {
        return Err("path must be absolute".into());
    }
    path.canonicalize().map_err(|e| format!("{value}: {e}"))
}

fn public_url(
    app: &Path,
    mounts: &BTreeMap<String, PathBuf>,
    path: &str,
) -> Result<String, String> {
    let file = absolute_existing(path)?;
    let directory = file.is_dir();
    if !directory && !file.is_file() {
        return Err("URL target must be a file or folder".into());
    }
    let deployment: Value =
        serde_json::from_slice(&fs::read(app.join("deployment.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let host = deployment["publicHostname"]
        .as_str()
        .filter(|s| !s.is_empty())
        .filter(|_| deployment["tunnelMode"] == "named")
        .ok_or("a named Neo public HTTPS hostname is required")?;
    let mut base = url::Url::parse(&format!("https://{host}/")).map_err(|e| e.to_string())?;
    if base.host_str().is_none()
        || base.path() != "/"
        || base.query().is_some()
        || base.fragment().is_some()
        || !base.username().is_empty()
        || base.password().is_some()
    {
        return Err("invalid public HTTPS hostname".into());
    }
    for (name, root) in mounts {
        if validate_name(name).is_err() {
            continue;
        }
        let Ok(root) = root.canonicalize() else {
            continue;
        };
        let Ok(relative) = file.strip_prefix(root) else {
            continue;
        };
        let parts: Option<Vec<_>> = relative
            .iter()
            .map(|part| part.to_str().filter(|s| !s.starts_with('.')))
            .collect();
        if let Some(parts) = parts.filter(|p| directory || !p.is_empty()) {
            {
                let mut segments = base.path_segments_mut().map_err(|_| "invalid public URL")?;
                segments.clear().push("files").push(name).extend(parts);
                if directory {
                    segments.push("");
                }
            }
            return Ok(base.to_string());
        }
    }
    Err("file is not inside a public mounted root".into())
}

pub fn run(args: &[String]) -> Result<String, String> {
    if args.is_empty() || matches!(args, [s] if matches!(s.as_str(), "--help" | "-h" | "help")) {
        return Ok(HELP.into());
    }
    let app = NeoPaths::resolve()?.app_data();
    let config = app.join("file-mounts.json");
    let mut mounts = load(&config)?;
    match args {
        [command] if command == "list" => {
            serde_json::to_string_pretty(&mounts).map_err(|e| e.to_string())
        }
        [command, name, path] if command == "mount" => {
            validate_name(name)?;
            let root = absolute_existing(path)?;
            if !root.is_dir() {
                return Err("mount target must be an existing directory".into());
            }
            if let Some(old) = mounts.get(name) {
                if old != &root {
                    return Err(
                        "mount name already exists; unmount it explicitly before replacing".into(),
                    );
                }
            }
            mounts.insert(name.clone(), root.clone());
            save(&config, &mounts)?;
            Ok(
                json!({"name":name,"path":root,"status":"mounted","visibility":"public"})
                    .to_string(),
            )
        }
        [command, name] if command == "unmount" => {
            validate_name(name)?;
            if mounts.remove(name).is_some() {
                save(&config, &mounts)?;
            }
            Ok(json!({"name":name,"status":"unmounted"}).to_string())
        }
        [command, path] if command == "url" => public_url(&app, &mounts, path),
        _ => Err(HELP.into()),
    }
}
