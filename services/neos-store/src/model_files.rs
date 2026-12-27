//! Files for one Responses request from this node's owner: where a worker may
//! write its picture or video, and which pictures it may look at.
//!
//! Only the owner-session route `/owner/model-files` calls this. The gateway
//! does not serve that route, so a request over HTTPS cannot name a path.
use crate::{worker::WorkerError, StoreError};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

type Result<T> = std::result::Result<T, WorkerError>;
const MAX_REFERENCES: usize = 8;
const MAX_REFERENCE_BYTES: u64 = 30 * 1024 * 1024;
/// Five minutes in the queue and five for the work.
const TTL: i64 = 600_000;

fn refuse<T>(message: &'static str) -> Result<T> {
    Err(WorkerError::Reject(422, message))
}
fn mine(m: &fs::Metadata) -> bool {
    m.uid() == unsafe { libc::geteuid() }
}
/// An absolute path without links or `..`, so that the worker, the caller and
/// this check all mean the same file.
fn exact(v: &Value) -> Result<(PathBuf, PathBuf)> {
    let path = PathBuf::from(v.as_str().unwrap_or_default());
    let plain = path.is_absolute()
        && v.as_str().is_some_and(|s| {
            s.len() <= 1024 && !s.ends_with('/') && !s.chars().any(char::is_control)
        })
        && path
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)));
    let folder = path.parent().filter(|_| plain).map(Path::to_path_buf);
    let Some(folder) = folder else {
        return refuse("Files need absolute paths");
    };
    if folder.canonicalize().ok().as_ref() != Some(&folder) {
        return refuse("Files need real paths in an existing folder");
    }
    Ok((path, folder))
}
fn output(v: &Value) -> Result<Value> {
    let (path, folder) = exact(v)?;
    let kind = match path.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("mp4") => "video/mp4",
        _ => return refuse("The output must be a .png or .mp4 file"),
    };
    let m = fs::metadata(&folder).map_err(StoreError::from)?;
    if !m.is_dir() || !mine(&m) || m.mode() & 0o002 != 0 {
        return refuse("The output folder must belong to the owner");
    }
    if path.symlink_metadata().is_ok() {
        return refuse("The output file exists already");
    }
    Ok(json!({"path":path,"mimeType":kind}))
}
/// By content, not by name: this must never hand over anything but a picture.
fn picture(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}
fn reference(v: &Value) -> Result<Value> {
    let (path, _) = exact(v)?;
    let Ok(file) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    else {
        return refuse("A reference picture cannot be read");
    };
    let m = file.metadata().map_err(StoreError::from)?;
    if !m.is_file() || !mine(&m) || m.len() > MAX_REFERENCE_BYTES {
        return refuse("A reference must be the owner's own picture of at most 30 MB");
    }
    let mut bytes = Vec::with_capacity(m.len() as usize);
    file.take(MAX_REFERENCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(StoreError::from)?;
    let Some(kind) = picture(&bytes).filter(|_| bytes.len() as u64 <= MAX_REFERENCE_BYTES) else {
        return refuse("A reference must be a PNG, JPEG or WebP picture");
    };
    Ok(json!({"path":path,"mimeType":kind,"size":bytes.len(),
        "sha256":format!("{:x}", Sha256::digest(&bytes))}))
}

/// `{"output": path, "references": [path]}` to the scope that goes with the job.
pub(crate) fn authorize(files: &Value, at: i64) -> Result<Value> {
    let known = files.as_object().is_some_and(|o| {
        o.keys()
            .all(|k| matches!(k.as_str(), "output" | "references"))
    });
    let none = Vec::new();
    let references = match &files["references"] {
        Value::Null => Some(&none),
        v => v.as_array().filter(|r| r.len() <= MAX_REFERENCES),
    };
    let Some(references) = references.filter(|_| known) else {
        return refuse("Use one output path and at most 8 reference pictures");
    };
    let out = output(&files["output"])?;
    let references = references
        .iter()
        .map(reference)
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"action":"owner-media-file-v1","issuedBy":"neo-owner-session",
        "outputPath":out["path"],"outputMimeType":out["mimeType"],
        "references":references,"recordedAt":at,"expiresAt":at.saturating_add(TTL)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_new_media_files_and_real_pictures_are_in_scope() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let at = |name: &str| home.join(name).to_str().unwrap().to_owned();
        fs::write(at("face.jpg"), b"\xff\xd8\xff\xe0 picture").unwrap();
        fs::write(at("key.png"), b"not a picture but a secret").unwrap();
        fs::write(at("there.png"), b"").unwrap();
        symlink(at("face.jpg"), at("link.jpg")).unwrap();
        symlink(&home, at("elsewhere")).unwrap();

        let ok = authorize(
            &json!({"output":at("new.png"),"references":[at("face.jpg")]}),
            5,
        )
        .unwrap();
        assert_eq!(ok["outputPath"], json!(at("new.png")));
        assert_eq!(ok["outputMimeType"], "image/png");
        assert_eq!(ok["references"][0]["mimeType"], "image/jpeg");
        assert_eq!(ok["references"][0]["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(ok["expiresAt"], 5 + TTL);
        assert!(authorize(&json!({"output":at("new.mp4")}), 5).is_ok());

        for output in [
            at("there.png"),
            at("new.sh"),
            at("new"),
            at("none/new.png"),
            at("elsewhere/new.png"),
            at("../new.png"),
            "new.png".into(),
            String::new(),
        ] {
            assert!(authorize(&json!({"output":output}), 5).is_err(), "{output}");
        }
        for r in ["key.png", "link.jpg", "none.png", "elsewhere/face.jpg", ""] {
            let files = json!({"output":at("new.png"),"references":[at(r)]});
            assert!(authorize(&files, 5).is_err(), "{r}");
        }
        let many = vec![at("face.jpg"); MAX_REFERENCES + 1];
        assert!(authorize(&json!({"output":at("new.png"),"references":many}), 5).is_err());
        assert!(authorize(&json!({"output":at("new.png"),"provider":"any"}), 5).is_err());
    }
}
