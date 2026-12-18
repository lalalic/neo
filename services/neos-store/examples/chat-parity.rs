//! Test adapter for comparing the native storage operations to the Node contract.
//! Never wire this to an ingress or to a production database.
use neo_neos_store::{
    api, lifecycle,
    worker::{self, WorkerError},
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead},
    path::Path,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("fixture database path is required")?;
    let test_db = Path::new(&path);
    if test_db.file_name().and_then(|x| x.to_str()) != Some("synthetic-parity.db") {
        return Err("test tool requires a synthetic-parity.db".into());
    }
    let mut db = Connection::open_with_flags(
        test_db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    for line in io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line?)?;
        let at = req["at"].as_i64().ok_or("fixture timestamp required")?;
        let a = &req["args"];
        let operation = req["operation"].as_str();
        if operation == Some("model") {
            let output = match api::model_request(&mut db, a, at) {
                Ok((status, value)) => json!({"status":status,"value":value}),
                Err(WorkerError::Reject(status, error)) => json!({"status":status,"error":error}),
                Err(other) => return Err(other.into()),
            };
            println!("{output}");
            continue;
        }
        let result = match operation {
            Some("register") => lifecycle::register(&mut db, a, at),
            Some("stop") => lifecycle::stop(&mut db, a, at),
            Some("terminal") => lifecycle::terminal(&mut db, a, at),
            Some("recover") => lifecycle::recover(&mut db, a, at),
            Some("close") => lifecycle::close(&mut db, a, at),
            Some("delete-archive") => {
                lifecycle::delete_archive(&mut db, a, at).map(|(result, _)| result)
            }
            Some("intents") => lifecycle::intents(&db),
            Some("life") => lifecycle::tool_control(&mut db, &a["name"], &a["args"], at)
                .and_then(|out| out.ok_or(WorkerError::Reject(404, "Not a lifecycle control"))),
            Some("mode") => api::switch_mode(&mut db, a, at),
            Some("api-poll") => api::worker_poll(&mut db, a, at),
            Some("api-report") => api::worker_report(&mut db, a, at),
            Some("open") => worker::open_question(&mut db, a, at),
            Some("poll" | "ack") => worker::poll_question(&mut db, a, at),
            Some("report") => worker::report(&mut db, a, at),
            Some(operation @ ("answer" | "steer")) => worker::owner_text(&mut db, operation, a, at),
            _ => return Err("unknown fixture operation".into()),
        };
        let output = match result {
            Ok(value) => json!({"status":200,"value":value}),
            Err(WorkerError::Reject(status, error)) => json!({"status":status,"error":error}),
            Err(other) => return Err(other.into()),
        };
        println!("{output}");
    }
    Ok(())
}
