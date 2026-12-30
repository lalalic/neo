//! Compatibility storage seam for Neos. No network or live write path.

pub mod api;
pub mod catalog;
pub mod hosts;
pub mod http;
pub mod lifecycle;
#[cfg(unix)]
mod model_files;
mod roster;
mod runtime;
#[cfg(unix)]
mod startup;
#[cfg(unix)]
pub mod studio;
#[cfg(unix)]
pub mod studio_files;
#[cfg(unix)]
mod style_workshop;
pub mod uploads;
pub mod views;
pub mod worker;

use rusqlite::{params, Connection, OpenFlags, Transaction};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Invalid(String),
    #[error("filesystem operation failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite operation failed: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("invalid stored JSON at line {0}, column {1}")]
    Json(usize, usize),
}
impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e.line(), e.column())
    }
}
pub type Result<T> = std::result::Result<T, StoreError>;
trait Context<T> {
    fn with_context(self, reason: impl FnOnce() -> String) -> Result<T>;
    fn context(self, reason: &str) -> Result<T>
    where
        Self: Sized,
    {
        self.with_context(|| reason.into())
    }
}
impl<T> Context<T> for Option<T> {
    fn with_context(self, reason: impl FnOnce() -> String) -> Result<T> {
        self.ok_or_else(|| StoreError::Invalid(reason()))
    }
}
macro_rules! bail {
    ($msg:expr) => {
        return Err(StoreError::Invalid($msg.into()))
    };
}
macro_rules! ensure {
    ($test:expr, $msg:expr) => {
        if !$test {
            bail!($msg);
        }
    };
}

const MAX_SOURCE: u64 = 128 * 1024 * 1024;
const APP_ID: i64 = 1313165140;
const SCHEMA: &str = include_str!("schema.sql");
const GROUPS: [(&str, &str, &str); 4] = [
    ("messages", "messages", "id"),
    ("questions", "questions", "id"),
    ("steers", "directions", "id"),
    ("reports", "reports", "requestId"),
];

pub struct Snapshot {
    value: Value,
    sha: String,
}

fn obj(value: &Value) -> Result<&Map<String, Value>> {
    value.as_object().context("expected object")
}
fn array(value: &Value) -> Result<&Vec<Value>> {
    value.as_array().context("expected array")
}
fn field<'a>(value: &'a Map<String, Value>, name: &str) -> Result<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .with_context(|| format!("missing or invalid {name}"))
}
fn opt_text<'a>(value: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .with_context(|| format!("invalid {name}")),
    }
}
fn opt_pos(value: &Map<String, Value>, name: &str) -> Result<Option<i64>> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|n| *n > 0)
            .map(Some)
            .with_context(|| format!("invalid {name}")),
    }
}

impl Snapshot {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() as u64 <= MAX_SOURCE,
            "source exceeds importer limit"
        );
        let value: Value = serde_json::from_slice(bytes).map_err(|e| {
            StoreError::Invalid(format!(
                "invalid JSON at line {}, column {}",
                e.line(),
                e.column()
            ))
        })?;
        let outer = obj(&value)?;
        ensure!(
            outer.get("version").and_then(Value::as_u64) == Some(2),
            "expected Neos ledger version 2"
        );
        let seats = array(outer.get("seats").context("missing seats")?)?;
        for seat in seats {
            let s = obj(seat)?;
            let source = field(s, "source")?;
            field(s, "id")?;
            field(s, "state")?;
            let slot = opt_pos(s, "slot")?;
            let generation = opt_pos(s, "generation")?;
            if source == "dot-worker" {
                ensure!(
                    slot.is_some() && generation.is_some(),
                    "worker lacks its slot/generation"
                );
                let run = obj(s.get("run").context("worker lacks run")?)?;
                field(run, "id")?;
                field(run, "worker")?;
                if let Some(pending) = s.get("pending").filter(|v| !v.is_null()) {
                    let id = field(obj(pending)?, "id")?;
                    ensure!(
                        s.get("questions")
                            .and_then(Value::as_array)
                            .is_some_and(|rows| rows
                                .iter()
                                .any(|row| row["id"].as_str() == Some(id))),
                        "pending question missing from its seat"
                    );
                }
            }
            for (key, _, row_id) in GROUPS {
                if let Some(rows) = s.get(key) {
                    for row in array(rows)? {
                        field(obj(row)?, row_id)?;
                    }
                }
            }
        }
        if let Some(rows) = outer.get("apiResponses") {
            for row in array(rows)? {
                field(obj(row)?, "id")?;
                field(obj(row)?, "status")?;
            }
        }
        Ok(Self {
            value,
            sha: format!("{:x}", Sha256::digest(bytes)),
        })
    }
    pub fn from_file(path: &Path) -> Result<Self> {
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let file = opts.open(path)?;
        ensure!(file.metadata()?.is_file(), "source must be a regular file");
        let mut bytes = Vec::new();
        file.take(MAX_SOURCE + 1).read_to_end(&mut bytes)?;
        Self::from_bytes(&bytes)
    }
}

fn write(tx: &Transaction<'_>, snapshot: &Snapshot) -> Result<()> {
    let mut root = obj(&snapshot.value)?.clone();
    let seats = root.remove("seats").context("missing seats")?;
    let api = root.remove("apiResponses");
    root.remove("version");
    tx.execute(
        "INSERT INTO migration VALUES (1,2,?1,?2,?3)",
        params![
            snapshot.sha,
            serde_json::to_string(&root)?,
            i64::from(api.is_some())
        ],
    )?;
    for (n, row) in array(&seats)?.iter().enumerate() {
        let mut payload = obj(row)?.clone();
        let arrays = GROUPS.map(|(key, _, _)| payload.remove(key));
        let flags = arrays
            .iter()
            .enumerate()
            .fold(0, |flags, (i, v)| flags | (i64::from(v.is_some()) << i));
        let s = obj(row)?;
        let seat = field(s, "id")?;
        let run = s.get("run").and_then(|r| r["id"].as_str());
        tx.execute(
            "INSERT INTO seats VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                seat,
                n as i64,
                field(s, "source")?,
                opt_pos(s, "slot")?,
                opt_pos(s, "generation")?,
                field(s, "state")?,
                opt_text(s, "mode")?,
                run,
                flags,
                serde_json::to_string(&payload)?
            ],
        )?;
        for ((_, table, key), values) in GROUPS.into_iter().zip(arrays) {
            if let Some(values) = values {
                let mut statement =
                    tx.prepare_cached(&format!("INSERT INTO {table} VALUES (?1,?2,?3,?4)"))?;
                for (i, v) in array(&values)?.iter().enumerate() {
                    statement.execute(params![
                        seat,
                        i as i64,
                        field(obj(v)?, key)?,
                        serde_json::to_string(v)?
                    ])?;
                }
            }
        }
    }
    if let Some(rows) = api {
        let mut st = tx.prepare_cached("INSERT INTO api_responses VALUES (?1,?2,?3,?4,?5)")?;
        for (n, v) in array(&rows)?.iter().enumerate() {
            let a = obj(v)?;
            st.execute(params![
                field(a, "id")?,
                n as i64,
                field(a, "status")?,
                opt_text(a, "viewSeatId")?,
                serde_json::to_string(v)?
            ])?;
        }
    }
    Ok(())
}

fn json_rows(conn: &Connection, query: &str, arg: Option<&str>) -> Result<Vec<Value>> {
    let mut st = conn.prepare_cached(query)?;
    let mut rows = match arg {
        Some(s) => st.query(params![s])?,
        None => st.query([])?,
    };
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        out.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(out)
}

fn restore(conn: &Connection) -> Result<Value> {
    let (legacy, raw, had_api): (i64, String, bool) = conn.query_row(
        "SELECT legacy_version,root_fields,had_api_responses FROM migration WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut root: Map<String, Value> = serde_json::from_str(&raw)?;
    root.insert("version".into(), legacy.into());
    let mut st =
        conn.prepare("SELECT seat_id, array_flags, payload FROM seats ORDER BY ordinal")?;
    let mut rows = st.query([])?;
    let mut seats = vec![];
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let flags: i64 = row.get(1)?;
        let raw: String = row.get(2)?;
        let mut seat: Map<String, Value> = serde_json::from_str(&raw)?;
        for (n, (key, table, _)) in GROUPS.into_iter().enumerate() {
            if flags & (1 << n) != 0 {
                let values = json_rows(
                    conn,
                    &format!("SELECT payload FROM {table} WHERE seat_id=?1 ORDER BY ordinal"),
                    Some(&id),
                )?;
                seat.insert(key.into(), Value::Array(values));
            }
        }
        seats.push(Value::Object(seat));
    }
    root.insert("seats".into(), Value::Array(seats));
    if had_api {
        root.insert(
            "apiResponses".into(),
            Value::Array(json_rows(
                conn,
                "SELECT payload FROM api_responses ORDER BY ordinal",
                None,
            )?),
        );
    }
    Ok(Value::Object(root))
}

fn inspect(conn: &Connection, snapshot: &Snapshot, status: &str) -> Result<Value> {
    ensure!(
        conn.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? == APP_ID,
        "destination is not a Neos migration database"
    );
    ensure!(
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 1,
        "unsupported database schema"
    );
    let digest: String =
        conn.query_row("SELECT source_sha256 FROM migration WHERE id=1", [], |r| {
            r.get(0)
        })?;
    ensure!(
        digest == snapshot.sha,
        "destination contains a different snapshot"
    );
    ensure!(
        conn.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0))? == "ok",
        "SQLite integrity check failed"
    );
    ensure!(
        restore(conn)? == snapshot.value,
        "database did not round-trip the snapshot"
    );
    let mut counts = Map::new();
    for table in [
        "seats",
        "messages",
        "questions",
        "directions",
        "reports",
        "api_responses",
    ] {
        let n: i64 = conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        counts.insert(table.into(), n.into());
    }
    Ok(serde_json::json!({"status":status,"counts":counts,"schemaVersion":1}))
}

fn build(conn: &mut Connection, snapshot: &Snapshot) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE;")?;
    let tx = conn.transaction()?;
    tx.execute_batch(SCHEMA)?;
    write(&tx, snapshot)?;
    tx.commit()?;
    Ok(())
}

pub fn dry_run(snapshot: &Snapshot) -> Result<Value> {
    let mut conn = Connection::open_in_memory()?;
    build(&mut conn, snapshot)?;
    inspect(&conn, snapshot, "validated")
}

pub fn import(snapshot: &Snapshot, dest: &Path) -> Result<Value> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    // SQLite NOFOLLOW rejects symlinked ancestor segments too (e.g. /var on
    // macOS). Canonicalize only the parent and never follow the final name.
    let dest = parent.join(dest.file_name().context("destination needs a filename")?);
    #[cfg(unix)]
    {
        let meta = parent.metadata()?;
        ensure!(
            meta.is_dir() && meta.mode() & 0o077 == 0 && meta.uid() == unsafe { libc::geteuid() },
            "database directory must be private and owned by the current user"
        );
    }
    match fs::symlink_metadata(&dest) {
        Ok(meta) => {
            ensure!(meta.is_file(), "destination must be a regular file");
            #[cfg(unix)]
            ensure!(
                meta.mode() & 0o077 == 0 && meta.uid() == unsafe { libc::geteuid() },
                "database must be owner-private"
            );
            let existing = Connection::open_with_flags(
                dest,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            return inspect(&existing, snapshot, "already_imported");
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let temp = tempfile::NamedTempFile::new_in(&parent)?;
    let report = {
        let mut conn = Connection::open_with_flags(
            temp.path(),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        build(&mut conn, snapshot)?;
        let checked = inspect(&conn, snapshot, "imported")?;
        conn.close().map_err(|(_, e)| e)?;
        checked
    };
    temp.as_file().sync_all()?;
    if temp.persist_noclobber(dest).is_err() {
        bail!("could not publish the verified database without overwriting an existing file");
    }
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(report)
}
/// Write a verified legacy snapshot into an unused owner-private destination.
/// Both services must be stopped before a rollback cutover. The read transaction
/// makes the export internally consistent; it does not coordinate writer shutdown.
pub fn export_legacy(source: &Path, dest: &Path) -> Result<Value> {
    #[cfg(not(unix))]
    {
        let _ = (source, dest);
        bail!("legacy export requires owner-private Unix file permissions");
    }
    #[cfg(unix)]
    {
        const LEGACY_MAX: usize = 16 * 1024 * 1024;
        fn parent(path: &Path) -> Result<std::path::PathBuf> {
            let root = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .canonicalize()?;
            let meta = root.metadata()?;
            ensure!(
                meta.is_dir()
                    && meta.mode() & 0o077 == 0
                    && meta.uid() == unsafe { libc::geteuid() },
                "rollback directories must be owner-private"
            );
            Ok(root)
        }
        let source = parent(source)?.join(source.file_name().context("source needs a filename")?);
        let out = parent(dest)?;
        let dest = out.join(dest.file_name().context("destination needs a filename")?);
        let meta = fs::symlink_metadata(&source)?;
        ensure!(
            meta.is_file() && meta.mode() & 0o077 == 0 && meta.uid() == unsafe { libc::geteuid() },
            "source database must be an owner-private regular file"
        );
        let mut conn = Connection::open_with_flags(
            source,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
        let tx = conn.transaction()?;
        ensure!(
            tx.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? == APP_ID
                && tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 1,
            "unsupported Neos database"
        );
        ensure!(
            tx.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0))? == "ok"
                && !tx.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "SQLite integrity check failed"
        );
        let candidate = serde_json::to_vec(&restore(&tx)?)?;
        ensure!(
            candidate.len() <= LEGACY_MAX,
            "rollback exceeds the legacy 16 MiB reader limit; no file written"
        );
        let expected = Snapshot::from_bytes(&candidate)?;
        tx.commit()?;
        let mut temp = tempfile::NamedTempFile::new_in(&out)?;
        temp.as_file_mut().write_all(&candidate)?;
        temp.as_file().sync_all()?;
        let verified = Snapshot::from_file(temp.path())?;
        ensure!(expected.sha == verified.sha, "rollback verification failed");
        if temp.persist_noclobber(dest).is_err() {
            bail!("could not publish rollback snapshot without overwriting an existing file");
        }
        fs::File::open(out)?.sync_all()?;
        Ok(serde_json::json!({"status":"exported","schemaVersion":2,"bytes":candidate.len()}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn fixture() -> Value {
        let mut seats = (1..=5).map(|i| json!({
            "id":format!("seat-{i}"),"source":"dot-worker","slot":i,"generation":2,
            "state":"waiting","mode":if i==5 {"api"} else {"chat"},
            "run":{"id":format!("run-{i}"),"worker":format!("/root/fixture_{i}")},
            "pending":{"id":"qid","status":"waiting"},
            "questions":[{"id":"qid","status":"waiting","exactUnknown":[1,2,3]}],
            "steers":[{"id":"direction","text":"pending","ack":null}],
            "messages":[{"id":"m0","text":"你好","files":[{"localPath":"/imaginary/submission.png"}]},
                        {"id":"m1","text":"newer","steerId":"direction"}],
            "reports":[{"requestId":"r0","receipt":{"id":"rr0"}}]
        })).collect::<Vec<_>>();
        seats.push(
            json!({"id":"archive","source":"legacy-archive","state":"closed",
            "messages":[{"id":"old","text":"historic"}],"metadata":{"keep":true}}),
        );
        json!({"version":2,"seats":seats,
            "registrations":[{"requestId":"fixture-register"}],
            "apiResponses":[{"id":"rid","status":"completed","viewSeatId":"seat-5","result":"answer","spritePhoto":true}],
            "unknownRoot":{"keep":true}})
    }
    fn snapshot(v: &Value) -> Snapshot {
        Snapshot::from_bytes(&serde_json::to_vec(v).unwrap()).unwrap()
    }
    fn private() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    #[test]
    fn restores_all_rows_and_only_builds_private_destination() {
        let d = private();
        let source = d.path().join("history.json");
        let dest = d.path().join("store.db");
        let v = fixture();
        let bytes = serde_json::to_vec(&v).unwrap();
        fs::write(&source, &bytes).unwrap();
        let s = Snapshot::from_file(&source).unwrap();
        assert_eq!(dry_run(&s).unwrap()["counts"]["messages"], 11);
        assert!(!dest.exists());
        assert_eq!(import(&s, &dest).unwrap()["status"], "imported");
        assert_eq!(import(&s, &dest).unwrap()["status"], "already_imported");
        let c = Connection::open(&dest).unwrap();
        assert_eq!(restore(&c).unwrap(), v);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        #[cfg(unix)]
        assert_eq!(dest.metadata().unwrap().mode() & 0o077, 0);
    }
    #[test]
    fn rejects_duplicate_rows_and_keeps_destination_absent() {
        let d = private();
        let dest = d.path().join("store.db");
        let mut v = fixture();
        let row = v["seats"][0]["messages"][0].clone();
        v["seats"][0]["messages"].as_array_mut().unwrap().push(row);
        assert!(import(&snapshot(&v), &dest).is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }
    #[test]
    fn cannot_clobber_existing_database_or_input() {
        let d = private();
        let dest = d.path().join("store.db");
        let a = fixture();
        import(&snapshot(&a), &dest).unwrap();
        let before = fs::read(&dest).unwrap();
        let mut b = a;
        b["seats"][0]["messages"][0]["text"] = "different".into();
        assert!(import(&snapshot(&b), &dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(), before);
        let source = d.path().join("source.json");
        fs::write(&source, serde_json::to_vec(&b).unwrap()).unwrap();
        let src_before = fs::read(&source).unwrap();
        assert!(import(&snapshot(&b), &source).is_err());
        assert_eq!(fs::read(&source).unwrap(), src_before);
    }
    #[test]
    fn mobile_lists_api_and_other_host_seats_but_never_closed_or_archived() {
        let d = private();
        let dest = d.path().join("store.db");
        let mut v = fixture();
        let mut muse = v["seats"][4].clone();
        muse["id"] = "seat-muse".into();
        muse["slot"] = 1001.into();
        muse["label"] = "muse.1".into();
        muse["run"]["id"] = "run-muse".into();
        muse["run"]["worker"] = "/root/fixture_muse".into();
        let mut closed = v["seats"][0].clone();
        closed["id"] = "seat-closed".into();
        closed["state"] = "closed".into();
        closed["run"]["id"] = "run-closed".into();
        closed["run"]["worker"] = "/root/fixture_closed".into();
        for seat in [&mut muse, &mut closed] {
            let id = seat["id"].as_str().unwrap().to_owned();
            for (i, m) in seat["messages"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                m["id"] = format!("{id}-m{i}").into();
            }
            seat["reports"][0]["requestId"] = format!("{id}-r").into();
            seat["reports"][0]["receipt"]["id"] = format!("{id}-rr").into();
        }
        v["seats"].as_array_mut().unwrap().extend([muse, closed]);
        import(&snapshot(&v), &dest).unwrap();
        let c = Connection::open(&dest).unwrap();
        let agents = views::mobile_agents(&c).unwrap()["agents"].clone();
        let ids: Vec<_> = agents
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [
                "seat-1",
                "seat-2",
                "seat-3",
                "seat-4",
                "seat-5",
                "seat-muse"
            ]
        );
        assert_eq!(agents[4]["mode"], "api");
        assert_eq!(agents[0]["mode"], "chat");
        assert_eq!(agents[5]["title"], "muse.1");
        assert!(agents
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a.get("run").is_none()));
    }
    #[test]
    fn checks_transcript_relationships_before_import() {
        let mut v = fixture();
        v["seats"][0]["pending"]["id"] = "wrong".into();
        assert!(Snapshot::from_bytes(&serde_json::to_vec(&v).unwrap()).is_err());
        assert!(Snapshot::from_bytes(br#"{"version":1,"seats":[]}"#).is_err());
        assert!(Snapshot::from_bytes(br#"{"version":2,"seats":[false]}"#).is_err());
        assert!(Snapshot::from_bytes(br#"{"version":2,"seats":[],"apiResponses":null}"#).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_and_public_target_directory() {
        let d = private();
        let source = d.path().join("source.json");
        let sym = d.path().join("alias");
        let dest = d.path().join("elsewhere.db");
        fs::write(&source, serde_json::to_vec(&fixture()).unwrap()).unwrap();
        std::os::unix::fs::symlink(&source, &sym).unwrap();
        assert!(Snapshot::from_file(&sym).is_err());
        assert!(import(&snapshot(&fixture()), &sym).is_err());
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(import(&snapshot(&fixture()), &dest).is_err());
        assert!(!dest.exists());
    }
    #[test]
    fn rows_scale_independently_of_legacy_transcript_cap() {
        let mut v = fixture();
        let rows = (0..900)
            .map(|i| json!({"id":format!("extra-{i}"),"text":"message"}))
            .collect();
        v["seats"][0]["messages"] = Value::Array(rows);
        let mut conn = Connection::open_in_memory().unwrap();
        build(&mut conn, &snapshot(&v)).unwrap();
        let page:i64=conn.query_row(
            "SELECT count(*) FROM (SELECT payload FROM messages WHERE seat_id=?1 ORDER BY ordinal DESC LIMIT 20)",
            ["seat-1"],|r|r.get(0)).unwrap();
        assert_eq!(page, 20);
        conn.execute(
            "UPDATE messages SET payload=?1 WHERE seat_id=?2 AND ordinal=899",
            params![r#"{"id":"extra-899","text":"changed"}"#, "seat-1"],
        )
        .unwrap();
        let other: String = conn
            .query_row(
                "SELECT payload FROM messages WHERE seat_id=?1 AND ordinal=0",
                ["seat-2"],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&other).unwrap(),
            v["seats"][1]["messages"][0]
        );
    }
    #[test]
    fn transactionally_opens_and_replays_one_question() {
        let d = private();
        let dest = d.path().join("store.db");
        let seat = "a".repeat(48);
        let run = "b".repeat(48);
        let s = snapshot(
            &json!({"version":2,"seats":[{"id":seat,"source":"dot-worker","slot":1,
                "generation":3,"state":"starting","messages":[],"questions":[],"pending":null,
                "run":{"id":run,"worker":"/root/fixture","expiresAt":40000}}
            ]}),
        );
        import(&s, &dest).unwrap();
        let req = json!({"action":"open","seatId":seat,"runId":run,"requestId":"same","question":"\u{feff}hello\u{feff}"});
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let path = dest.clone();
                let request = req.clone();
                let gate = barrier.clone();
                std::thread::spawn(move || {
                    let mut c = Connection::open(path).unwrap();
                    c.busy_timeout(std::time::Duration::from_secs(3)).unwrap();
                    gate.wait();
                    worker::open_question(&mut c, &request, 1000).unwrap()
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(results.iter().all(|r| r == &results[0]));
        let mut c = Connection::open(&dest).unwrap();
        let updated = restore(&c).unwrap();
        assert_eq!(updated["seats"][0]["messages"].as_array().unwrap().len(), 1);
        assert_eq!(updated["seats"][0]["messages"][0]["text"], "hello");
        assert_eq!(
            updated["seats"][0]["messages"][0]["at"],
            "1970-01-01T00:00:01.000Z"
        );
        assert_eq!(
            updated["seats"][0]["questions"][0],
            updated["seats"][0]["pending"]
        );
        assert_eq!(updated["seats"][0]["run"]["durable"], true);
        let mut wrong = req.clone();
        wrong["runId"] = "c".repeat(48).into();
        assert!(matches!(
            worker::open_question(&mut c, &wrong, 1000),
            Err(worker::WorkerError::Reject(403, _))
        ));
        wrong = req.clone();
        wrong["question"] = "changed".into();
        assert!(matches!(
            worker::open_question(&mut c, &wrong, 1000),
            Err(worker::WorkerError::Reject(409, _))
        ));
        wrong = req;
        wrong["requestId"] = "other".into();
        assert!(matches!(
            worker::open_question(&mut c, &wrong, 1000),
            Err(worker::WorkerError::Reject(409, _))
        ));
        assert_eq!(restore(&c).unwrap(), updated);
    }

    #[test]
    fn queued_steer_precedes_question_without_fake_chat_bubbles() {
        let seat = "a".repeat(48);
        let run = "b".repeat(48);
        let first = "1".repeat(48);
        let second = "2".repeat(48);
        let removed = "3".repeat(48);
        let fixture = json!({"version":2,"seats":[{"id":seat,"source":"dot-worker","mode":"chat",
            "slot":3,"generation":2,"state":"working","pending":null,"messages":[],"questions":[],
            "steers":[{"id":first,"text":"first","recordedAt":10},{"id":removed,"text":"removed","removedAt":11},
                      {"id":second,"text":"second","workerText":"expanded","files":[{"name":"sample.txt"}],"recordedAt":12}],
            "run":{"id":run,"worker":"/root/fixture","durable":true}}]});
        let mut c = Connection::open_in_memory().unwrap();
        build(&mut c, &snapshot(&fixture)).unwrap();
        let ask = json!({"action":"open","seatId":seat,"runId":run,"requestId":"ask","question":"Should I ask this?"});
        let opened = worker::open_question(&mut c, &ask, 50).unwrap();
        assert_eq!(opened["steerReady"], true);
        assert_eq!(opened["status"], "pending");
        assert_eq!(opened["pollAfterMs"], 0);
        assert_eq!(opened, worker::open_question(&mut c, &ask, 51).unwrap());
        let before = restore(&c).unwrap();
        assert_eq!(before["seats"][0]["state"], "working");
        assert_eq!(before["seats"][0]["messages"], json!([]));
        let q = opened["questionId"].clone();
        let poll =
            json!({"action":"poll","seatId":seat,"runId":run,"requestId":"poll","questionId":q});
        let batch = worker::poll_question(&mut c, &poll, 52).unwrap();
        assert_eq!(batch["continuation"], "steer");
        assert_eq!(batch["status"], "answered");
        assert_eq!(
            batch["steers"],
            json!([{"id":first,"text":"first"},{"id":second,"text":"expanded","files":[{"name":"sample.txt"}]}])
        );
        assert_eq!(batch, worker::poll_question(&mut c, &poll, 53).unwrap());
        let mut next = ask;
        next["requestId"] = "different".into();
        assert!(worker::open_question(&mut c, &next, 54).is_err());
        let mut ack = json!({"action":"ack","seatId":seat,"runId":run,"requestId":"ack","questionId":q,"steerIds":[second,first]});
        assert!(worker::poll_question(&mut c, &ack, 55).is_err());
        ack["steerIds"] = json!([first, second]);
        let done = worker::poll_question(&mut c, &ack, 56).unwrap();
        assert_eq!(done["status"], "acknowledged");
        assert_eq!(
            worker::poll_question(&mut c, &ack, 57).unwrap()["receiptId"],
            done["receiptId"]
        );
        assert_eq!(restore(&c).unwrap()["seats"][0]["messages"], json!([]));
        let shown = worker::open_question(&mut c, &next, 58).unwrap();
        assert_eq!(shown["status"], "pending");
        assert!(shown["steerReady"].is_null());
        assert_eq!(
            restore(&c).unwrap()["seats"][0]["messages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn existing_wait_autodelivers_only_steers_from_before_ask() {
        let seat = "a".repeat(48);
        let run = "b".repeat(48);
        let qid = "c".repeat(48);
        let early = "1".repeat(48);
        let explicit = "2".repeat(48);
        let equal = "3".repeat(48);
        let q =
            json!({"id":qid,"requestId":"ask","openedAt":100,"status":"waiting","polling":true});
        let fixture = json!({"version":2,"seats":[{"id":seat,"source":"dot-worker","mode":"chat",
            "slot":3,"generation":2,"state":"waiting","pending":q,"messages":[],"questions":[q],
            "steers":[{"id":early,"text":"early","recordedAt":99},
                      {"id":explicit,"text":"queue explicitly","recordedAt":98,"forQuestionId":qid},
                      {"id":equal,"text":"equal","recordedAt":100}],
            "run":{"id":run,"worker":"/root/fixture","durable":true}}]});
        let mut c = Connection::open_in_memory().unwrap();
        build(&mut c, &snapshot(&fixture)).unwrap();
        let poll =
            json!({"action":"poll","seatId":seat,"runId":run,"requestId":"poll","questionId":qid});
        let out = worker::poll_question(&mut c, &poll, 110).unwrap();
        assert_eq!(out["continuation"], "steer");
        assert_eq!(out["steers"], json!([{"id":early,"text":"early"}]));
        let saved = restore(&c).unwrap();
        assert_eq!(saved["seats"][0]["pending"]["id"], qid);
        assert!(saved["seats"][0]["steers"][1]["deliveredAt"].is_null());
        assert!(saved["seats"][0]["steers"][2]["deliveredAt"].is_null());
        assert_eq!(saved["seats"][0]["messages"], json!([]));
    }

    #[test]
    fn polls_freezes_and_acknowledges_exact_batch() {
        let seat = "a".repeat(48);
        let run = "b".repeat(48);
        let question = "c".repeat(48);
        let first = "1".repeat(48);
        let next = "2".repeat(48);
        let q = json!({"id":question,"requestId":"open","openedAt":10,"status":"answered","polling":true,
                "result":{"answer":"Fixture answer","files":[{"name":"fictional.png"}]}});
        let v = json!({"version":2,"seats":[{"id":seat,"source":"dot-worker","slot":1,"generation":2,
            "state":"waiting","pending":q,"questions":[q],"steers":[
                {"id":first,"text":"raw","workerText":"expanded"},
                {"id":next,"text":"second","files":[{"name":"fictional.txt"}]},
                {"id":"third","text":"removed","removedAt":3}],
            "run":{"id":run,"worker":"/root/fixture","durable":true}}]});
        let mut conn = Connection::open_in_memory().unwrap();
        build(&mut conn, &snapshot(&v)).unwrap();
        let poll = json!({"action":"poll","seatId":seat,"runId":run,"requestId":"poll","questionId":question});
        let mut ack = json!({"action":"ack","seatId":seat,"runId":run,"requestId":"ack","questionId":question,
            "steerIds":[first,next]});
        assert!(matches!(
            worker::poll_question(&mut conn, &ack, 101),
            Err(worker::WorkerError::Reject(409, _))
        ));
        let result = worker::poll_question(&mut conn, &poll, 102).unwrap();
        assert_eq!(result["answer"], "Fixture answer");
        assert_eq!(result["files"][0]["name"], "fictional.png");
        assert_eq!(
            result["steers"],
            json!([{"id":first,"text":"expanded"},{"id":next,"text":"second","files":[{"name":"fictional.txt"}]}])
        );
        assert_eq!(
            worker::poll_question(&mut conn, &poll, 105).unwrap(),
            result
        );
        let mut wrong = ack.clone();
        wrong["steerIds"] = json!([next, first]);
        assert!(worker::poll_question(&mut conn, &wrong, 106).is_err());
        let receipt = worker::poll_question(&mut conn, &ack, 107).unwrap();
        assert_eq!(receipt["duplicate"], false);
        let retry = worker::poll_question(&mut conn, &ack, 108).unwrap();
        assert_eq!(retry["receiptId"], receipt["receiptId"]);
        assert_eq!(retry["duplicate"], true);
        ack["requestId"] = "other".into();
        assert!(worker::poll_question(&mut conn, &ack, 109).is_err());
        let state = restore(&conn).unwrap();
        assert_eq!(
            state["seats"][0]["questions"][0],
            state["seats"][0]["pending"]
        );
        assert_eq!(state["seats"][0]["state"], "working");
        assert_eq!(state["seats"][0]["steers"][0]["ack"]["at"], 107);
        assert!(state["seats"][0]["steers"][2]["ack"].is_null());
    }

    #[test]
    fn reports_reuse_receipt_and_titles_do_not_duplicate_bubbles() {
        let seat = "a".repeat(48);
        let run = "b".repeat(48);
        let v = json!({"version":2,"seats":[{"id":seat,"source":"dot-worker","slot":1,"generation":3,
            "state":"starting","questions":[],"messages":[],"reports":[],"pending":null,
            "run":{"id":run,"worker":"/root/fixture","expiresAt":90000}}]});
        let mut conn = Connection::open_in_memory().unwrap();
        build(&mut conn, &snapshot(&v)).unwrap();
        let input = json!({"seatId":seat,"runId":run,"requestId":"title","title":"  Cafe\u{301}  review  "});
        let first = worker::report(&mut conn, &input, 1000).unwrap();
        assert_eq!(first["title"], "Café review");
        let result = worker::report(&mut conn, &input, 2000).unwrap();
        assert_eq!(result["receiptId"], first["receiptId"]);
        assert_eq!(result["duplicate"], true);
        assert_eq!(restore(&conn).unwrap()["seats"][0]["messages"], json!([]));
        let mut changed = input;
        changed["title"] = "different".into();
        assert!(matches!(
            worker::report(&mut conn, &changed, 2000),
            Err(worker::WorkerError::Reject(409, _))
        ));
        let text = json!({"seatId":seat,"runId":run,"requestId":"text","text":" done "});
        worker::report(&mut conn, &text, 2000).unwrap();
        let data = restore(&conn).unwrap();
        assert_eq!(data["seats"][0]["messages"][0]["text"], "done");
        assert_eq!(data["seats"][0]["reports"].as_array().unwrap().len(), 2);
        assert_eq!(data["seats"][0]["state"], "working");
    }

    #[test]
    fn private_attachment_stage_cleanup_and_receipt() {
        let dir = private();
        let uploads = crate::uploads::Uploads::new(dir.path()).unwrap();
        let batch = uploads
            .stage(&json!([{"name":"a/b","data":"cHJpdmF0ZQ=="}]), 1000)
            .unwrap();
        let meta = batch.files()[0].clone();
        let path = std::path::PathBuf::from(meta["localPath"].as_str().unwrap());
        assert_eq!(meta["name"], "a_b");
        assert_eq!(fs::read(&path).unwrap(), b"private");
        #[cfg(unix)]
        assert_eq!(path.metadata().unwrap().mode() & 0o077, 0);
        drop(batch);
        assert!(!path.exists());
        let batch = uploads
            .stage(&json!([{"name":"fixture","data":"QQ=="}]), 1000)
            .unwrap();
        let kept = batch.files()[0].clone();
        batch.keep();
        assert_eq!(fs::read(kept["localPath"].as_str().unwrap()).unwrap(), b"A");
        uploads.remove(std::slice::from_ref(&kept)).unwrap();
        assert!(!Path::new(kept["localPath"].as_str().unwrap()).exists());
        assert!(uploads
            .stage(&json!([{"name":"bad","data":"QQ"}]), 1000)
            .is_err());
    }
}

#[cfg(all(test, unix))]
mod studio_tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    fn png(w: u32) -> Vec<u8> {
        let mut p = vec![0; 45];
        p[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        p[8..12].copy_from_slice(&13_u32.to_be_bytes());
        p[12..16].copy_from_slice(b"IHDR");
        p[16..20].copy_from_slice(&w.to_be_bytes());
        p[20..24].copy_from_slice(&w.to_be_bytes());
        p
    }
    #[test]
    fn local_studio_leases_and_approval_are_exact_and_restart_loses_media_scope() {
        let home = tempfile::tempdir().unwrap();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let folder = home.path().canonicalize().unwrap();
        let id = "a".repeat(48);
        let run = "b".repeat(48);
        let other = "c".repeat(48);
        let other_run = "d".repeat(48);
        let at = 1_000_000;
        let fixture = json!({"version":2,"seats":[
            {"id":id,"source":"dot-worker","slot":1,"generation":1,"mode":"api","state":"waiting",
             "api":{"runId":run,"heartbeat":at},"run":{"id":run,"worker":"/root/fixture1"}, "messages":[]},
            {"id":other,"source":"dot-worker","slot":2,"generation":1,"mode":"api","state":"waiting",
             "api":{"runId":other_run,"heartbeat":at},"run":{"id":other_run,"worker":"/root/fixture2"}, "messages":[]}
        ]});
        let file = folder.join("neos.db");
        import(
            &Snapshot::from_bytes(&serde_json::to_vec(&fixture).unwrap()).unwrap(),
            &file,
        )
        .unwrap();
        let mut db = Connection::open(file).unwrap();
        let mut studio = studio::Studio::new(&folder).unwrap();
        let queued = studio.queue(&mut db, &png(480), at).unwrap();
        let response_id = queued["id"].as_str().unwrap();
        let poll = json!({"requestId":"p","seatId":id,"runId":run,"action":"api-poll"});
        assert!(api::worker_poll(&mut db, &poll, at).is_err());
        let delivery = studio.poll(&mut db, &poll, at).unwrap();
        let concept = &delivery["job"]["concept"];
        let lease = &delivery["job"]["leaseId"];
        assert_eq!(delivery["job"]["responseId"], response_id);
        assert_eq!(
            studio.poll(&mut db, &poll, at).unwrap()["job"]["leaseId"],
            *lease
        );
        let output = concept["outputLocalPath"].as_str().unwrap();
        let mut report = json!({"requestId":"r","seatId":id,"runId":run,"api":{
            "kind":"completed","text":concept["completeText"],"leaseId":lease,"responseId":response_id}});
        assert!(studio.report(&mut db, &report, at).is_err());
        fs::write(output, png(120)).unwrap();
        fs::set_permissions(output, fs::Permissions::from_mode(0o600)).unwrap();
        let mut stolen = report.clone();
        stolen["seatId"] = other.into();
        stolen["runId"] = other_run.into();
        assert!(studio.report(&mut db, &stolen, at).is_err());
        assert!(!studio
            .status(&mut db, response_id, at)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("previewPNG"));
        assert_eq!(
            studio.report(&mut db, &report, at).unwrap()["status"],
            "completed"
        );
        assert_eq!(
            studio.report(&mut db, &report, at).unwrap()["duplicate"],
            true
        );
        report["api"]["text"] = "altered marker".into();
        assert!(studio.report(&mut db, &report, at).is_err());
        let owner = studio.status(&mut db, response_id, at).unwrap();
        let artifact = owner["artifactId"].as_str().unwrap();
        let sha = owner["sha256"].as_str().unwrap();
        assert!(studio
            .approve(&mut db, response_id, artifact, "wrong", at)
            .is_err());
        assert_eq!(
            studio
                .approve(&mut db, response_id, artifact, sha, at)
                .unwrap()["status"],
            "owner-approved-2d"
        );
        assert_eq!(
            studio.status(&mut db, response_id, at).unwrap()["approved"],
            true
        );
        assert!(!Path::new(output).exists());
        assert!(api::model_request(&mut db,&json!({"action":"create","body":{"model":"neo/dots","input":"do not inherit a private stage","previous_response_id":response_id}}),at).is_err());
        let orphan = studio.queue(&mut db, &png(480), at).unwrap();
        let mut restarted = studio::Studio::new(&folder).unwrap();
        assert_eq!(
            restarted
                .status(&mut db, orphan["id"].as_str().unwrap(), at)
                .unwrap()["status"],
            "cancelled"
        );
        assert!(restarted.status(&mut db, response_id, at).is_err());
    }
    #[test]
    fn files_of_a_local_request_reach_only_the_worker_of_that_request() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().canonicalize().unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        let (id, run, at) = ("a".repeat(48), "b".repeat(48), 1_000_000);
        let fixture = json!({"version":2,"seats":[
            {"id":id,"source":"dot-worker","slot":1,"generation":1,"mode":"api","state":"waiting",
             "api":{"runId":run,"heartbeat":at},"run":{"id":run,"worker":"/root/fixture1"}, "messages":[]}]});
        let file = folder.join("neos.db");
        import(
            &Snapshot::from_bytes(&serde_json::to_vec(&fixture).unwrap()).unwrap(),
            &file,
        )
        .unwrap();
        let mut db = Connection::open(file).unwrap();
        let face = folder.join("face.png");
        fs::write(&face, png(480)).unwrap();
        let ask = |out: &str| {
            json!({"action":"create","key":"one","body":{"model":"neo/dots","input":"draw"},
            "files":{"output":folder.join(out),"references":[face]}})
        };
        let create = |db: &mut Connection, a: &Value| api::model_request_with_files(db, a, at);
        assert!(create(&mut db, &ask("run.sh")).is_err());
        let (code, first) = create(&mut db, &ask("new.png")).unwrap();
        assert_eq!(code, 202);
        assert_eq!(
            create(&mut db, &ask("new.png")).unwrap().1["id"],
            first["id"]
        );
        // The same key cannot move the request to another file.
        assert!(create(&mut db, &ask("other.png")).is_err());
        // A Responses payload cannot carry the scope itself, and `files` means nothing on the ordinary route.
        let mut forged = ask("new.png");
        forged["key"] = "two".into();
        let (_, plain) = api::model_request(&mut db, &forged, at).unwrap();
        forged["body"]["fileAuthorization"] = json!({"outputPath":"/x.png"});
        assert!(api::model_request(&mut db, &forged, at).is_err());

        // Studio's own sweep leaves these requests alone.
        let mut studio = studio::Studio::new(&folder).unwrap();
        studio.reap(&mut db, at).unwrap();
        let poll = json!({"requestId":"p","seatId":id,"runId":run,"action":"api-poll"});
        let job = studio.poll(&mut db, &poll, at).unwrap();
        let scope = &job["job"]["fileAuthorization"];
        assert_eq!(job["job"]["responseId"], first["id"]);
        assert_eq!(scope["responseId"], first["id"]);
        assert_eq!(scope["outputPath"], json!(folder.join("new.png")));
        assert_eq!(scope["references"][0]["path"], json!(face));
        assert!(job["guidance"]
            .as_str()
            .unwrap()
            .contains("job.fileAuthorization"));
        let report = json!({"requestId":"r","seatId":id,"runId":run,"api":{"kind":"completed","text":"done",
            "leaseId":job["job"]["leaseId"],"responseId":first["id"]}});
        studio.report(&mut db, &report, at).unwrap();
        let next = studio.poll(&mut db, &poll, at).unwrap();
        assert_eq!(next["job"]["responseId"], plain["id"]);
        assert!(next["job"].get("fileAuthorization").is_none());
    }
}
