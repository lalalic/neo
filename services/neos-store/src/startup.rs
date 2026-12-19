//! Acquisition of the isolated/native service workspace and Node-compatible writer sentinel.
use crate::{Result, StoreError, APP_ID};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn terminate(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}
pub fn stopping() -> bool {
    STOP.load(Ordering::Relaxed)
}
pub fn install_shutdown() -> Result<()> {
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let rc = unsafe { libc::signal(signal, terminate as *const () as libc::sighandler_t) };
        if rc == libc::SIG_ERR {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

fn private(meta: &fs::Metadata) -> bool {
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0
}
fn bad(reason: &'static str) -> StoreError {
    StoreError::Invalid(reason.into())
}

struct WriterGuard {
    path: PathBuf,
    file: File,
}
impl WriterGuard {
    fn acquire(root: &Path) -> Result<Self> {
        let path = root.join("live.lock");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    bad("state directory already has a writer lock; no automatic reclamation")
                } else {
                    error.into()
                }
            })?;
        let mut guard = Self { path, file };
        // Legacy Node also acquires this exact file via O_EXCL. Neither backend
        // may start using the same root while the other has this sentinel.
        guard.file.write_all(
            json!({"pid":std::process::id(),"backend":"rust"})
                .to_string()
                .as_bytes(),
        )?;
        guard.file.sync_all()?;
        Ok(guard)
    }
}
impl Drop for WriterGuard {
    fn drop(&mut self) {
        if let (Ok(file), Ok(path)) = (self.file.metadata(), fs::symlink_metadata(&self.path)) {
            if (file.dev(), file.ino()) == (path.dev(), path.ino()) {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}
pub(crate) fn private_hex_key(path: &Path, len: u64) -> Result<String> {
    let info = fs::symlink_metadata(path)?;
    if !info.is_file() || !private(&info) {
        return Err(bad("service requires existing owner-private keys"));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let info = file.metadata()?;
    if !info.is_file() || info.file_type().is_socket() || !private(&info) || info.len() != len {
        return Err(bad("service requires existing owner-private keys"));
    }
    let mut bytes = Vec::new();
    file.take(len + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len
        || !bytes
            .iter()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(x))
    {
        return Err(bad("malformed service key"));
    }
    String::from_utf8(bytes).map_err(|_| bad("malformed service key"))
}
pub struct NativeState {
    pub db: Connection,
    pub owner: String,
    pub bridge: String,
    pub uploads: PathBuf,
    _writer: WriterGuard,
}
impl NativeState {
    pub fn open(root: &Path) -> Result<Self> {
        let info = fs::symlink_metadata(root)?;
        if !root.is_absolute() || !info.is_dir() || !private(&info) {
            return Err(bad("expected an absolute owner-private state directory"));
        }
        let root = root.canonicalize()?;
        let guard = WriterGuard::acquire(&root)?;
        let owner = private_hex_key(&root.join("owner.key"), 48)?;
        let bridge = private_hex_key(&root.join("bridge.key"), 48)?;
        if owner == bridge {
            return Err(bad("owner and bridge keys must be distinct"));
        }
        let path = root.join("neos.db");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || !private(&meta) {
            return Err(bad("expected a pre-imported owner-private Neos database"));
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
        if db.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? != APP_ID
            || db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? != 1
        {
            return Err(bad("unsupported Neos database"));
        }
        if db.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0))? != "ok"
            || db.prepare("PRAGMA foreign_key_check")?.exists([])?
        {
            return Err(bad("invalid Neos database integrity"));
        }
        let uploads = root.join("uploads");
        let meta = fs::symlink_metadata(&uploads)?;
        if !meta.is_dir() || !private(&meta) {
            return Err(bad("expected an owner-private uploads directory"));
        }
        Ok(Self {
            db,
            owner,
            bridge,
            uploads,
            _writer: guard,
        })
    }
}
