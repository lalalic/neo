//! Mini app manifest, file rules and the content-addressed package copy.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Component, Path},
};

const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const ALLOWS: [&str; 3] = ["camera", "wasm", "files"];
/// Code every service shares, next to the app folders in the Harness.
const SHARED: [&str; 2] = ["package.json", "_shared"];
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
    /// The address the app had before it moved here; Neo.app redirects it.
    #[serde(default)]
    pub was: Option<String>,
    /// Browser and file permissions the app needs beyond the strict default.
    #[serde(default)]
    pub allows: Vec<String>,
    /// What the app's service may ask of Neo.app (screen, desktop, paired node).
    #[serde(default)]
    pub native: Vec<String>,
    /// Public libraries fetched at install and checked by digest, so that
    /// large third-party files stay out of the repository.
    #[serde(default)]
    pub vendor: Vec<Vendor>,
    /// The kinds of file this app owns in the Neo Projects folder, each by a
    /// compound extension such as `.rp.json`. The app collects and opens them;
    /// no two apps may claim one extension.
    #[serde(default)]
    pub files: Vec<FileKind>,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct FileKind {
    /// `.<kind>.<format>`, for example `.rp.json` or `.mc.md`.
    pub ext: String,
    /// The `type` written inside each file, a light check against renames.
    #[serde(rename = "type")]
    pub kind: String,
    /// What a person calls one such file, for example 录制计划.
    #[serde(default)]
    pub label: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vendor {
    file: String,
    url: String,
    sha256: String,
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
/// A compound extension: a dot, then two to three lowercase parts, the last
/// one the format. A plain `.json` or `.md` belongs to no single app.
pub(super) fn valid_ext(ext: &str) -> bool {
    let Some(rest) = ext.strip_prefix('.') else {
        return false;
    };
    let parts: Vec<&str> = rest.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts.iter().all(|p| {
            (1..=12).contains(&p.len())
                && p.starts_with(|c: char| c.is_ascii_lowercase())
                && p.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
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

fn plain_path(path: &str) -> bool {
    path.len() > 1
        && path.starts_with('/')
        && !path.contains("//")
        && !path.starts_with("/apps/")
        && path[1..]
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-/".contains(&c))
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
        for (name, path) in [("opens", &m.opens), ("was", &m.was)] {
            if path.as_ref().is_some_and(|p| !plain_path(p)) {
                return Err(format!(
                    "mini-app.json {name} must be a plain path on the owner's site"
                ));
            }
        }
        if m.opens.is_some() && (m.guest || m.server.is_some() || m.was.is_some()) {
            return Err("mini-app.json opens cannot be combined with guest, server or was".into());
        }
        if !m.allows.iter().all(|a| ALLOWS.contains(&a.as_str())) {
            return Err(format!(
                "mini-app.json allows can only list {}",
                ALLOWS.join(", ")
            ));
        }
        if !m.native.iter().all(|n| valid_id(n)) || (!m.native.is_empty() && m.server.is_none()) {
            return Err("mini-app.json native needs plain names and a server".into());
        }
        if !m.vendor.iter().all(|v| {
            v.file.starts_with("web/")
                && v.file
                    .split('/')
                    .all(|part| !part.is_empty() && valid_name(part))
                && v.url.starts_with("https://")
                && valid_digest(&v.sha256)
        }) {
            return Err("mini-app.json vendor needs a web/ file, an https url and a sha256".into());
        }
        if m.files.len() > 4
            || !m.files.iter().all(|f| {
                valid_ext(&f.ext)
                    && valid_id(&f.kind)
                    && f.label.as_deref().is_none_or(|l| short(l, 20))
            })
        {
            return Err("mini-app.json files needs up to 4 entries, each a compound ext such as .rp.json, a type and an optional short label".into());
        }
        let mut exts: Vec<&str> = m.files.iter().map(|f| f.ext.as_str()).collect();
        exts.sort();
        if exts.windows(2).any(|w| w[0] == w[1]) {
            return Err("mini-app.json files lists one ext twice".into());
        }
        if !m.files.is_empty() && m.server.is_none() {
            return Err("mini-app.json files needs a server, which collects them".into());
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

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The same file from a version installed before, or a checked download.
fn vendored(vendor: &Vendor, versions: Option<&Path>) -> Result<Vec<u8>, String> {
    let kept = versions.and_then(|dir| fs::read_dir(dir).ok());
    for entry in kept.into_iter().flatten().flatten() {
        if let Ok(bytes) = fs::read(entry.path().join(&vendor.file)) {
            if sha256(&bytes) == vendor.sha256 {
                return Ok(bytes);
            }
        }
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .build()
        .into();
    let bytes = agent
        .get(&vendor.url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(MAX_BYTES).read_to_vec())
        .map_err(|e| format!("Cannot download {}: {e}", vendor.url))?;
    if sha256(&bytes) != vendor.sha256 {
        return Err(format!(
            "{} differs from the sha256 in mini-app.json",
            vendor.url
        ));
    }
    Ok(bytes)
}

/// Reads only the manifest, `web/`, `server/`, the shared service code and the
/// vendored libraries; tests, notes and private files never enter a package.
/// `versions` holds the app's installed versions.
pub(super) fn collect(source: &Path, versions: Option<&Path>) -> Result<(Manifest, Files), String> {
    let bytes = fs::read(source.join("mini-app.json"))
        .map_err(|e| format!("Cannot read mini-app.json: {e}"))?;
    let manifest = Manifest::parse(&bytes)?;
    if manifest.opens.is_some() {
        return Err("this app opens an existing page; there is nothing to install".into());
    }
    let mut files = vec![("mini-app.json".to_string(), bytes)];
    let mut total = 0;
    let mut folder =
        |root: &Path, part: &str, files: &mut Files| match fs::symlink_metadata(root.join(part)) {
            Ok(meta) if meta.is_dir() => walk(root, Path::new(part), files, &mut total),
            Ok(_) => Err(format!("{part} must be a real folder")),
            Err(_) => Ok(()),
        };
    for part in ["server", "web"] {
        folder(source, part, &mut files)?;
    }
    if manifest.server.is_some() {
        // An installed package has its own copy; an app folder uses its neighbour.
        let own = source.join(SHARED[1]).is_dir();
        let root = if own {
            Some(source)
        } else {
            source.parent().filter(|p| p.join(SHARED[1]).is_dir())
        };
        if let Some(root) = root {
            let bytes = fs::read(root.join(SHARED[0])).map_err(|e| e.to_string())?;
            files.push((SHARED[0].into(), bytes));
            folder(root, SHARED[1], &mut files)?;
        }
    }
    for vendor in &manifest.vendor {
        match files.iter().find(|(path, _)| *path == vendor.file) {
            Some((_, bytes)) if sha256(bytes) == vendor.sha256 => {}
            Some(_) => return Err(format!("{} is not the vendored file", vendor.file)),
            None => {
                let bytes = vendored(vendor, versions)?;
                total += bytes.len() as u64;
                if total > MAX_BYTES {
                    return Err("mini app is larger than 50 MB".into());
                }
                files.push((vendor.file.clone(), bytes));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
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
        if collect(target, None).is_ok_and(|(_, stored)| digest(&stored) == digest(files)) {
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
