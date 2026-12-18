//! Owner-private, local-only Studio file staging. This module has no HTTP,
//! worker credential, provider transport or public file-serving code.
use crate::{worker::new_id, Result, StoreError};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
pub const SOURCE_MAX: usize = 1024 * 1024;
pub const PREVIEW_MAX: usize = 5 * 1024 * 1024;
pub const SOURCE_TTL: i64 = 600_000;
pub const PREVIEW_TTL: i64 = 1_800_000;
const LIMIT: usize = 10;
const PNG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn refuse<T>(why: &str) -> Result<T> {
    Err(StoreError::Invalid(why.into()))
}
fn private(m: &fs::Metadata) -> bool {
    m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0
}
fn dir(root: &Path) -> Result<()> {
    let m = fs::symlink_metadata(root)?;
    if !m.is_dir() || !private(&m) || root.canonicalize()? != root {
        return refuse("unsafe private Studio directory");
    }
    Ok(())
}
fn kind(b: &[u8], source: bool) -> bool {
    if b.len() < 45
        || b.len() > if source { SOURCE_MAX } else { PREVIEW_MAX }
        || &b[..8] != PNG
        || &b[8..16] != b"\x00\x00\x00\x0dIHDR"
    {
        return false;
    }
    let w = u32::from_be_bytes(b[16..20].try_into().expect("fixed width"));
    let h = u32::from_be_bytes(b[20..24].try_into().expect("fixed height"));
    if source {
        w == 480 && h == 480
    } else {
        (1..=2048).contains(&w) && (1..=2048).contains(&h)
    }
}
fn generated(s: &str) -> bool {
    s.strip_suffix(".png").is_some_and(|stem| {
        stem.len() == 48
            && stem
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn receipt(file: PathBuf, m: &fs::Metadata, bytes: &[u8]) -> Stored {
    Stored {
        file,
        dev: m.dev(),
        ino: m.ino(),
        size: m.len(),
        sha: digest(bytes),
    }
}
fn sane(m: &fs::Metadata, cap: usize) -> bool {
    m.is_file() && private(m) && m.nlink() == 1 && m.len() >= 45 && m.len() <= cap as u64
}
fn open(file: &Path, cap: usize, original: Option<&Stored>) -> Result<(Vec<u8>, fs::Metadata)> {
    let stated = fs::symlink_metadata(file)?;
    if !sane(&stated, cap) {
        return refuse("unsafe private Studio file");
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(file)?;
    let meta = f.metadata()?;
    if !sane(&meta, cap)
        || (meta.dev(), meta.ino(), meta.len()) != (stated.dev(), stated.ino(), stated.len())
        || original.is_some_and(|r| (meta.dev(), meta.ino(), meta.len()) != (r.dev, r.ino, r.size))
    {
        return refuse("private Studio file changed");
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take((cap + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() || original.is_some_and(|r| digest(&bytes) != r.sha) {
        return refuse("private Studio file bytes changed");
    }
    Ok((bytes, meta))
}

#[derive(Debug)]
pub struct Stored {
    file: PathBuf,
    dev: u64,
    ino: u64,
    size: u64,
    sha: String,
}
impl Stored {
    pub fn path(&self) -> &Path {
        &self.file
    }
    pub fn sha(&self) -> &str {
        &self.sha
    }
    pub fn size(&self) -> u64 {
        self.size
    }
}
pub struct StudioFiles {
    source: PathBuf,
    output: PathBuf,
    preview: PathBuf,
}
impl StudioFiles {
    pub fn new(root: &Path) -> Result<Self> {
        if !root.is_absolute() {
            return refuse("expected an absolute private Studio directory");
        }
        dir(root)?;
        let this = Self {
            source: root.join("sprite-photo-jobs"),
            output: root.join("sprite-concept-work"),
            preview: root.join("sprite-concept-previews"),
        };
        for f in this.roots() {
            match fs::DirBuilder::new().mode(0o700).create(f) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
            dir(f)?;
        }
        Ok(this)
    }
    fn roots(&self) -> [&Path; 3] {
        [&self.source, &self.output, &self.preview]
    }
    fn member<'a>(&self, record: &'a Stored, root: &Path) -> Result<&'a Path> {
        dir(root)?;
        let p = record.path();
        if p.parent() != Some(root)
            || !p
                .file_name()
                .and_then(|x| x.to_str())
                .is_some_and(generated)
        {
            return refuse("private Studio file is outside its assigned area");
        }
        Ok(p)
    }
    fn create(&self, root: &Path, bytes: &[u8]) -> Result<Stored> {
        dir(root)?;
        let mut count = 0;
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(generated) {
                count += 1;
                if count >= LIMIT {
                    return refuse("private Studio area is at capacity");
                }
            }
        }
        let name =
            new_id().map_err(|_| StoreError::Invalid("unable to create file identity".into()))?;
        let file = root.join(format!("{name}.png"));
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&file)?;
        let stored = (|| {
            f.write_all(bytes)?;
            f.sync_all()?;
            let m = f.metadata()?;
            File::open(root)?.sync_all()?;
            Ok(receipt(file.clone(), &m, bytes))
        })();
        if stored.is_err() {
            let _ = fs::remove_file(&file);
        }
        stored
    }
    pub fn source(&self, bytes: &[u8]) -> Result<Stored> {
        if !kind(bytes, true) {
            return refuse("expected one normalized 480 by 480 PNG");
        }
        self.create(&self.source, bytes)
    }
    pub fn validated_source(&self, row: &Stored) -> Result<()> {
        let file = self.member(row, &self.source)?;
        open(file, SOURCE_MAX, Some(row)).map(|_| ())
    }
    pub fn output_path(&self, row: &Stored) -> Result<PathBuf> {
        let file = self.member(row, &self.source)?;
        dir(&self.output)?;
        Ok(self.output.join(file.file_name().expect("member filename")))
    }
    pub fn stage_output(&self, row: &Stored) -> Result<Stored> {
        self.validated_source(row)?;
        let (bytes, _) = open(&self.output_path(row)?, PREVIEW_MAX, None)?;
        if !kind(&bytes, false) || digest(&bytes) == row.sha() {
            return refuse("invalid local 2D Studio preview");
        }
        self.create(&self.preview, &bytes)
    }
    pub fn read_preview(&self, row: &Stored) -> Result<Vec<u8>> {
        let file = self.member(row, &self.preview)?;
        open(file, PREVIEW_MAX, Some(row)).map(|(b, _)| b)
    }
    pub fn remove_source(&self, row: &Stored) -> Result<()> {
        let output = self.output_path(row)?;
        let file = self.member(row, &self.source)?;
        remove_file(file)?;
        remove_file(&output)
    }
    pub fn remove_preview(&self, row: &Stored) -> Result<()> {
        remove_file(self.member(row, &self.preview)?)
    }
    /// Reap only generated, old, private regular files, never unknown paths
    /// or symlinks. Caller supplies the still-tracked file paths.
    pub fn sweep_orphans(&self, active: &[&Path], now: i64) -> Result<()> {
        for (folder, ttl) in [
            (self.source.as_path(), SOURCE_TTL),
            (&self.output, SOURCE_TTL),
            (&self.preview, PREVIEW_TTL),
        ] {
            dir(folder)?;
            for entry in fs::read_dir(folder)? {
                let entry = entry?;
                let file = entry.path();
                if active.contains(&file.as_path())
                    || !entry.file_name().to_str().is_some_and(generated)
                {
                    continue;
                }
                let m = fs::symlink_metadata(&file)?;
                if !sane(&m, PREVIEW_MAX) {
                    continue;
                }
                let modified = m
                    .mtime()
                    .saturating_mul(1000)
                    .saturating_add(m.mtime_nsec() / 1_000_000);
                if modified.saturating_add(ttl) <= now {
                    remove_file(&file)?;
                }
            }
        }
        Ok(())
    }
}
fn remove_file(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::time::{SystemTime, UNIX_EPOCH};
    // A synthetic header fixture only. Production preserves the existing
    // structural PNG boundary; browser/producer normalizes decoded media.
    fn sample(w: u32, h: u32, tag: u8) -> Vec<u8> {
        let mut b = vec![0u8; 48];
        b[..8].copy_from_slice(PNG);
        b[8..16].copy_from_slice(b"\x00\x00\x00\x0dIHDR");
        b[16..20].copy_from_slice(&w.to_be_bytes());
        b[20..24].copy_from_slice(&h.to_be_bytes());
        b[47] = tag;
        b
    }
    fn private_root() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
        d
    }
    #[test]
    fn only_expected_dimensions_and_owner_private_bytes_are_pinned() {
        let root = private_root();
        let f = StudioFiles::new(&root.path().canonicalize().unwrap()).unwrap();
        assert!(f.source(&sample(481, 480, 1)).is_err());
        let source = f.source(&sample(480, 480, 1)).unwrap();
        assert_eq!(source.size(), 48);
        assert_eq!(fs::metadata(source.path()).unwrap().mode() & 0o777, 0o600);
        assert_eq!(source.sha(), digest(&sample(480, 480, 1)));
        let output = f.output_path(&source).unwrap();
        let other = root.path().join("fictional-outside.png");
        fs::write(&other, sample(1, 1, 2)).unwrap();
        symlink(&other, &output).unwrap();
        assert!(f.stage_output(&source).is_err());
        fs::remove_file(&output).unwrap();
        fs::hard_link(&other, &output).unwrap();
        assert!(f.stage_output(&source).is_err());
        fs::remove_file(&output).unwrap();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&output)
            .unwrap();
        file.write_all(&sample(480, 480, 1)).unwrap();
        assert!(f.stage_output(&source).is_err());
        fs::write(&output, sample(640, 480, 2)).unwrap();
        let preview = f.stage_output(&source).unwrap();
        assert_eq!(f.read_preview(&preview).unwrap(), sample(640, 480, 2));
        fs::write(preview.path(), sample(640, 480, 3)).unwrap();
        assert!(f.read_preview(&preview).is_err());
        fs::write(source.path(), sample(480, 480, 3)).unwrap();
        assert!(f.validated_source(&source).is_err());
        f.remove_source(&source).unwrap();
        f.remove_preview(&preview).unwrap();
        assert!(!output.exists() && other.exists());
    }
    #[test]
    fn expiry_only_removes_untracked_generated_files() {
        let root = private_root();
        let f = StudioFiles::new(&root.path().canonicalize().unwrap()).unwrap();
        let tracked = f.source(&sample(480, 480, 1)).unwrap();
        let stray = f.source(&sample(480, 480, 2)).unwrap();
        let unrelated = f.source.join("leave-this-alone.png");
        fs::write(&unrelated, sample(480, 480, 3)).unwrap();
        let symlink_name = f.source.join(format!("{}.png", "b".repeat(48)));
        symlink(&unrelated, &symlink_name).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
            + SOURCE_TTL
            + 2000;
        f.sweep_orphans(&[tracked.path()], now).unwrap();
        assert!(tracked.path().exists() && !stray.path().exists() && unrelated.exists());
        assert!(symlink_name.symlink_metadata().unwrap().is_symlink());
    }
}
