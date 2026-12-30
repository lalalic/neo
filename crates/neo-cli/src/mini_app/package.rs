//! Mini app manifest, file rules and the content-addressed package copy.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Component, Path},
};

const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const COLORS: [&str; 7] = ["peach", "violet", "mint", "blue", "amber", "ink", "slate"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub schema: u32,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub mark: String,
    pub color: String,
    #[serde(default)]
    pub guest: bool,
    #[serde(default)]
    pub server: Option<String>,
    /// Place on the home page, lowest first.
    #[serde(default)]
    pub order: Option<u16>,
    /// An app that still lives at its own address on the site. The folder then
    /// holds only the manifest, and there is nothing to install or run.
    #[serde(default)]
    pub opens: Option<String>,
}
pub(super) type Files = Vec<(String, Vec<u8>)>;

pub(super) fn valid_id(id: &str) -> bool {
    (2..=40).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.ends_with('-')
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
pub(super) fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
/// Names that are also safe as URL path segments.
fn valid_name(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let m: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("invalid mini-app.json: {e}"))?;
        let short = |text: &str, max: usize| {
            !text.trim().is_empty()
                && text.chars().count() <= max
                && !text.contains(char::is_control)
        };
        if m.schema != 1 {
            return Err("mini-app.json schema must be 1".into());
        }
        if !valid_id(&m.id) {
            return Err("mini-app.json id must be lowercase letters, digits and -".into());
        }
        if !short(&m.title, 40) || !short(&m.detail, 80) || !short(&m.mark, 2) {
            return Err("mini-app.json title, detail or mark is empty or too long".into());
        }
        if !COLORS.contains(&m.color.as_str()) {
            return Err(format!(
                "mini-app.json color must be one of {}",
                COLORS.join(", ")
            ));
        }
        if let Some(path) = &m.opens {
            let safe = path.starts_with('/')
                && !path.contains("//")
                && path[1..]
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-/".contains(&c));
            if !safe || path.len() < 2 || path.starts_with("/apps/") {
                return Err("mini-app.json opens must be a plain path on the owner's site".into());
            }
            if m.guest || m.server.is_some() {
                return Err("mini-app.json opens cannot be combined with guest or server".into());
            }
        }
        if let Some(server) = &m.server {
            if !server.starts_with("server/")
                || !server.ends_with(".mjs")
                || !server.split('/').all(valid_name)
            {
                return Err("mini-app.json server must be a server/*.mjs file".into());
            }
        }
        Ok(m)
    }
    pub(super) fn read(dir: &Path) -> Result<Self, String> {
        Self::parse(
            &fs::read(dir.join("mini-app.json"))
                .map_err(|e| format!("Cannot read mini-app.json: {e}"))?,
        )
    }
}

fn walk(root: &Path, relative: &Path, out: &mut Files, total: &mut u64) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(root.join(relative))
        .map_err(|e| format!("Cannot read {}: {e}", relative.display()))?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = relative.join(&name);
        if name == ".DS_Store" {
            continue;
        }
        if !valid_name(&name) {
            return Err(format!("file name is not allowed: {}", path.display()));
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            walk(root, &path, out, total)?;
        } else if kind.is_file() {
            *total += entry.metadata().map_err(|e| e.to_string())?.len();
            if out.len() >= MAX_FILES || *total > MAX_BYTES {
                return Err("mini app is larger than 500 files or 50 MB".into());
            }
            let bytes = fs::read(entry.path()).map_err(|e| e.to_string())?;
            out.push((path.to_string_lossy().to_string(), bytes));
        } else {
            return Err(format!("links are not allowed: {}", path.display()));
        }
    }
    Ok(())
}

/// Reads only the manifest, `web/` and `server/`; tests, notes and private
/// project files never enter a package.
pub(super) fn collect(source: &Path) -> Result<(Manifest, Files), String> {
    let bytes = fs::read(source.join("mini-app.json"))
        .map_err(|e| format!("Cannot read mini-app.json: {e}"))?;
    let manifest = Manifest::parse(&bytes)?;
    if manifest.opens.is_some() {
        return Err("this app opens an existing page; there is nothing to install".into());
    }
    let mut files = vec![("mini-app.json".to_string(), bytes)];
    let mut total = 0;
    for part in ["server", "web"] {
        match fs::symlink_metadata(source.join(part)) {
            Ok(meta) if meta.is_dir() => walk(source, Path::new(part), &mut files, &mut total)?,
            Ok(_) => return Err(format!("{part} must be a real folder")),
            Err(_) => {}
        }
    }
    let has = |name: &str| files.iter().any(|(path, _)| path == name);
    if !has("web/owner/index.html") {
        return Err("web/owner/index.html is required".into());
    }
    if manifest.guest && !has("web/guest/index.html") {
        return Err("web/guest/index.html is required when guest is true".into());
    }
    if manifest.server.as_ref().is_some_and(|s| !has(s)) {
        return Err("the server file is missing".into());
    }
    Ok((manifest, files))
}

pub(super) fn digest(files: &Files) -> String {
    let mut hash = Sha256::new();
    for (path, bytes) in files {
        hash.update((path.len() as u64).to_be_bytes());
        hash.update(path.as_bytes());
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    format!("{:x}", hash.finalize())
}

pub(super) fn store(files: &Files, target: &Path) -> Result<(), String> {
    if target.exists() {
        // Same content was installed before; make sure it is still intact.
        if collect(target).is_ok_and(|(_, stored)| digest(&stored) == digest(files)) {
            return Ok(());
        }
        fs::remove_dir_all(target).map_err(|e| e.to_string())?;
    }
    let temp = target.with_file_name(format!(".new-{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        for (path, bytes) in files {
            let relative = Path::new(path);
            if !relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            {
                return Err("invalid package path".into());
            }
            let file = temp.join(relative);
            super::private_dir(file.parent().ok_or("invalid package path")?)?;
            fs::write(file, bytes).map_err(|e| e.to_string())?;
        }
        fs::rename(&temp, target).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result
}
