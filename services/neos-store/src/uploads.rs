//! Owner-private local attachment staging. Never publishes a media URL.
use crate::{
    worker::{new_id, WorkerError},
    StoreError,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, WorkerError>;
const FILE: usize = 5 * 1024 * 1024;
const TOTAL: usize = 10 * 1024 * 1024;
const DISK: u64 = 128 * 1024 * 1024;
const DAY: i64 = 86_400_000;
fn bad<T>(code: u16, msg: &'static str) -> Result<T> {
    Err(WorkerError::Reject(code, msg))
}
fn safe_dir(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(StoreError::from)?;
    #[cfg(unix)]
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || (m.mode() & 0o077) != 0 {
        return bad(500, "Unsafe upload directory");
    }
    #[cfg(not(unix))]
    if !m.is_dir() {
        return bad(500, "Unsafe upload directory");
    }
    Ok(())
}
fn millis(m: fs::Metadata) -> std::io::Result<SystemTime> {
    m.modified()
}
fn qualified(name: &str) -> bool {
    name.strip_suffix(".upload").is_some_and(|x| {
        x.len() == 48
            && x.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
pub struct Uploads {
    root: PathBuf,
}
pub struct Batch {
    root: PathBuf,
    paths: Vec<PathBuf>,
    files: Vec<Value>,
    kept: bool,
}
impl Drop for Batch {
    fn drop(&mut self) {
        if !self.kept && safe_dir(&self.root).is_ok() {
            for p in &self.paths {
                let _ = fs::remove_file(p);
            }
        }
    }
}
impl Batch {
    pub fn files(&self) -> &[Value] {
        &self.files
    }
    pub fn keep(mut self) {
        self.kept = true;
    }
}
impl Uploads {
    pub fn new(root: &Path) -> Result<Self> {
        safe_dir(root)?;
        Ok(Self {
            root: root.canonicalize().map_err(StoreError::from)?,
        })
    }
    pub fn sweep(&self, now: i64) -> Result<u64> {
        safe_dir(&self.root)?;
        let mut used = 0_u64;
        for item in fs::read_dir(&self.root).map_err(StoreError::from)? {
            let item = item.map_err(StoreError::from)?;
            if !item.file_name().to_str().is_some_and(qualified) {
                continue;
            }
            let p = item.path();
            let meta = match fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(StoreError::from(e).into()),
            };
            if !meta.is_file() {
                continue;
            }
            #[cfg(unix)]
            if meta.uid() != unsafe { libc::geteuid() }
                || meta.mode() & 0o077 != 0
                || meta.nlink() != 1
            {
                continue;
            }
            let size = meta.len();
            let at = millis(meta)
                .ok()
                .and_then(|d| d.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_millis()).ok());
            if at.is_some_and(|t| t.saturating_add(DAY) <= now) {
                fs::remove_file(&p).map_err(StoreError::from)?;
            } else {
                used = used.saturating_add(size);
            }
        }
        Ok(used)
    }
    pub fn stage(&self, input: &Value, now: i64) -> Result<Batch> {
        let Some(rows) = input.as_array().filter(|a| a.len() <= 3) else {
            return bad(413, "Attach up to three files");
        };
        let mut total = 0usize;
        let mut valid = Vec::new();
        for f in rows {
            let name = f["name"]
                .as_str()
                .filter(|n| n.encode_utf16().count() <= 1024);
            let raw = f["data"]
                .as_str()
                .filter(|v| v.len() <= FILE.div_ceil(3) * 4);
            let (Some(name), Some(raw)) = (name, raw) else {
                return bad(413, "Each attachment must be 5 MiB or less");
            };
            let bytes = match STANDARD.decode(raw) {
                Ok(data) if !data.is_empty() && STANDARD.encode(&data) == raw => data,
                _ => return bad(422, "Invalid attachment data"),
            };
            if bytes.len() > FILE {
                return bad(413, "Each attachment must be 5 MiB or less");
            }
            let name = name
                .chars()
                .map(|c| {
                    if matches!(c,'\u{0000}'..='\u{001f}'|'\u{007f}'|'/'|'\\'|
                '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    {
                        '_'
                    } else {
                        c
                    }
                })
                .collect::<String>();
            let name = String::from_utf16_lossy(
                &name
                    .trim_matches(crate::worker::js_trim)
                    .encode_utf16()
                    .take(160)
                    .collect::<Vec<_>>(),
            );
            total += bytes.len();
            valid.push((
                if name.is_empty() {
                    "attachment".into()
                } else {
                    name
                },
                bytes,
            ));
        }
        if total > TOTAL {
            return bad(413, "Combined attachments exceed 10 MiB");
        }
        if total > 0 && self.sweep(now)?.saturating_add(total as u64) > DISK {
            return bad(507, "Temporary attachment storage is full");
        }
        let mut batch = Batch {
            root: self.root.clone(),
            paths: vec![],
            files: vec![],
            kept: false,
        };
        for (name, data) in valid {
            let path = self.root.join(new_id()? + ".upload");
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
            let mut file = options.open(&path).map_err(StoreError::from)?;
            batch.paths.push(path.clone());
            file.write_all(&data).map_err(StoreError::from)?;
            file.sync_all().map_err(StoreError::from)?;
            let local = path.to_str().ok_or(WorkerError::Reject(
                500,
                "Invalid private attachment storage path",
            ))?;
            batch.files.push(json!({"name":name,"localPath":local,"size":data.len(),
                "sha256":format!("{:x}",Sha256::digest(&data)),"expiresAt":now.saturating_add(DAY)}));
        }
        Ok(batch)
    }
    pub fn remove(&self, files: &[Value]) -> Result<()> {
        safe_dir(&self.root)?;
        for f in files {
            let Some(local) = f["localPath"].as_str() else {
                continue;
            };
            let p = Path::new(local);
            if p.parent() == Some(self.root.as_path())
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(qualified)
            {
                match fs::remove_file(p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(StoreError::from(e).into()),
                }
            }
        }
        Ok(())
    }
}
