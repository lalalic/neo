//! First native worker operation. Unexposed until full runtime parity.
use crate::{obj, Result, StoreError};
use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error("HTTP {0}: {1}")]
    Reject(u16, &'static str),
    #[error(transparent)]
    Storage(#[from] StoreError),
}
type WorkerResult<T> = std::result::Result<T, WorkerError>;
impl From<rusqlite::Error> for WorkerError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::from(e).into()
    }
}
impl From<serde_json::Error> for WorkerError {
    fn from(e: serde_json::Error) -> Self {
        StoreError::from(e).into()
    }
}

fn bad<T>(code: u16, message: &'static str) -> WorkerResult<T> {
    Err(WorkerError::Reject(code, message))
}
fn hex(value: &str) -> bool {
    value.len() == 48
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn new_id() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes)
        .map_err(|_| StoreError::Invalid("could not generate receipt ID".into()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn js_trim(c: char) -> bool {
    matches!(c,'\u{0009}'..='\u{000d}'|'\u{0020}'|'\u{00a0}'|'\u{1680}'|
        '\u{2000}'..='\u{200a}'|'\u{2028}'|'\u{2029}'|'\u{202f}'|'\u{205f}'|'\u{3000}'|'\u{feff}')
}
fn timestamp(now: i64) -> Result<String> {
    DateTime::<Utc>::from_timestamp_millis(now)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
        .ok_or_else(|| StoreError::Invalid("invalid worker clock".into()))
}

/// Open an exact, already-registered run's durable question. This module is
/// used only in isolated fixtures; it does not provide an auth boundary.
pub fn open_question(conn: &mut Connection, args: &Value, now: i64) -> WorkerResult<Value> {
    let a = match args.as_object() {
        Some(a) => a,
        None => return bad(422, "Invalid question fields"),
    };
    let require = ["action", "seatId", "runId", "requestId", "question"];
    if a.len() != require.len()
        || !require.iter().all(|key| a.contains_key(*key))
        || a["action"] != "open"
    {
        return bad(422, "Invalid question fields");
    }
    let seat = a["seatId"]
        .as_str()
        .filter(|x| hex(x))
        .ok_or(WorkerError::Reject(422, "Invalid seatId"))?;
    let rid = a["requestId"]
        .as_str()
        .filter(|x| {
            !x.is_empty()
                && x.len() <= 96
                && x.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
    let run = a["runId"]
        .as_str()
        .filter(|x| hex(x))
        .ok_or(WorkerError::Reject(422, "Invalid runId"))?;
    let text = a["question"]
        .as_str()
        .filter(|x| x.len() <= 2400)
        .map(|x| x.trim_matches(js_trim))
        .filter(|x| !x.is_empty())
        .ok_or(WorkerError::Reject(422, "Invalid question"))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, Option<String>, String)> = tx
        .query_row(
            "SELECT source,state,run_id,payload FROM seats WHERE seat_id=?1",
            [seat],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((source, state, current_run, raw)) = row else {
        return bad(404, "Seat not found");
    };
    if source != "dot-worker" || current_run.as_deref() != Some(run) {
        return bad(403, "Active seat lease required");
    }
    let mut s: Value = serde_json::from_str(&raw)?;
    obj(&s)?;
    if s["mode"] == "api" || state == "closing" {
        // These branches require the full API/Close compatibility handler.
        return bad(409, "Run is outside the native question-open slice");
    }
    let response = |q: &Value| {
        json!({
            "ok":true,"action":"dot.ask-questions","seatId":seat,"slot":s["slot"],
            "generation":s["generation"],"questionId":q["id"],
            "status": if q["status"]=="waiting" {Value::from("pending")} else {q["status"].clone()}
        })
    };
    let old:Option<String>=tx.query_row(
        "SELECT payload FROM questions WHERE seat_id=?1 AND json_extract(payload,'$.requestId')=?2",
        params![seat,rid],|r|r.get(0)).optional()?;
    if let Some(old) = old {
        let q: Value = serde_json::from_str(&old)?;
        if q["question"] != text {
            return bad(409, "Question ID already used for different content");
        }
        if s["pending"]["id"] != q["id"] {
            return bad(409, "Question is no longer current");
        }
        if !q["polling"].as_bool().unwrap_or(false) {
            return bad(409, "Legacy waiter requires the compatibility path");
        }
        if !matches!(state.as_str(), "waiting" | "working") {
            return bad(409, "Worker is not active");
        }
        let mut receipt = response(&q);
        if q["status"] == "waiting" {
            receipt["pollAfterMs"] = 3000.into();
        }
        tx.commit()?;
        return Ok(receipt);
    }
    if !matches!(state.as_str(), "starting" | "working" | "waiting")
        || (!s["run"]["durable"].as_bool().unwrap_or(false)
            && s["run"]["expiresAt"]
                .as_i64()
                .is_some_and(|deadline| deadline <= now))
    {
        return bad(
            409,
            "Seat live turn is unavailable; wait for Dot or close the seat",
        );
    }
    if s["pending"]["status"] == "waiting" {
        return bad(409, "Seat already has an unanswered question");
    }
    if s["pending"]["polling"] == true
        && s["pending"]["status"] == "answered"
        && s["pending"]["pollAck"].is_null()
    {
        return bad(409, "Acknowledge the previous answer first");
    }
    let messages: i64 = tx.query_row(
        "SELECT count(*) FROM messages WHERE seat_id=?1",
        [seat],
        |r| r.get(0),
    )?;
    if messages >= 499 {
        return bad(507, "Transcript limit reached");
    }
    let qid = new_id()?;
    let question = json!({"id":qid,"requestId":rid,"question":text,"openedAt":now,"status":"waiting","result":null,"polling":true});
    let msg = json!({"id":new_id()?,"role":"assistant","kind":"question","text":text,"at":timestamp(now)?,"questionId":qid});
    let mut receipt = response(&question);
    receipt["pollAfterMs"] = 3000.into();
    s["pending"] = question.clone();
    s["state"] = "waiting".into();
    s["run"]["durable"] = true.into();
    tx.execute("INSERT INTO questions SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM questions WHERE seat_id=?1",
        params![seat,qid,serde_json::to_string(&question)?])?;
    tx.execute("INSERT INTO messages SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM messages WHERE seat_id=?1",
        params![seat,msg["id"].as_str(),serde_json::to_string(&msg)?])?;
    tx.execute(
        "UPDATE seats SET state='waiting',array_flags=array_flags | 3,payload=?1 WHERE seat_id=?2",
        params![serde_json::to_string(&s)?, seat],
    )?;
    tx.commit()?;
    Ok(receipt)
}
