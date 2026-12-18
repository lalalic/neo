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

fn active_worker(tx: &rusqlite::Transaction<'_>, seat: &str, run: &str) -> WorkerResult<Value> {
    let row: Option<(String, Option<String>, String)> = tx
        .query_row(
            "SELECT source,run_id,payload FROM seats WHERE seat_id=?1",
            [seat],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((source, current, raw)) = row else {
        return bad(404, "Seat not found");
    };
    if source != "dot-worker" || current.as_deref() != Some(run) {
        return bad(403, "Active seat lease required");
    }
    let s: Value = serde_json::from_str(&raw)?;
    if s["mode"] == "api" || s["state"] == "closing" {
        return bad(409, "Run is outside the native question slice");
    }
    Ok(s)
}

fn expired(s: &Value, now: i64) -> bool {
    !s["run"]["durable"].as_bool().unwrap_or(false)
        && s["run"]["expiresAt"].as_i64().is_some_and(|at| at <= now)
}

fn persist_current_question(
    tx: &rusqlite::Transaction<'_>,
    seat: &str,
    s: &mut Value,
    q: Value,
) -> WorkerResult<()> {
    let updated = tx.execute(
        "UPDATE questions SET payload=?1 WHERE seat_id=?2 AND id=?3",
        params![serde_json::to_string(&q)?, seat, q["id"].as_str()],
    )?;
    if updated != 1 {
        return bad(409, "Current question record missing");
    }
    s["pending"] = q;
    tx.execute(
        "UPDATE seats SET state=?1,payload=?2 WHERE seat_id=?3",
        params![s["state"].as_str(), serde_json::to_string(s)?, seat],
    )?;
    Ok(())
}

fn request_key(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 96
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}
fn field_id<'a>(value: &'a Value, reason: &'static str) -> WorkerResult<&'a str> {
    value
        .as_str()
        .filter(|s| hex(s))
        .ok_or(WorkerError::Reject(422, reason))
}
fn some_files(value: &Value) -> bool {
    value.as_array().is_some_and(|x| !x.is_empty())
}
fn expose_direction(row: &Value) -> Value {
    let mut result = json!({"id":row["id"],"text":row.get("workerText").filter(|v|!v.is_null()).unwrap_or(&row["text"])});
    if some_files(&row["files"]) {
        result["files"] = row["files"].clone();
    }
    result
}

/// Poll or acknowledge the exact current question and its ordered directions.
/// All visible effects and the delivery receipt commit together.
pub fn poll_question(conn: &mut Connection, args: &Value, now: i64) -> WorkerResult<Value> {
    let Some(a) = args.as_object() else {
        return bad(422, "Invalid question poll fields");
    };
    let common = ["action", "seatId", "runId", "requestId", "questionId"];
    let ack = a.get("action").is_some_and(|action| action == "ack");
    if !(ack || a.get("action").is_some_and(|action| action == "poll"))
        || !common.iter().all(|key| a.contains_key(*key))
        || (a.len() != common.len()
            && !(ack && a.len() == common.len() + 1 && a.contains_key("steerIds")))
    {
        return bad(422, "Invalid question poll fields");
    }
    let seat = field_id(&args["seatId"], "Invalid seatId")?;
    let run = field_id(&args["runId"], "Invalid runId")?;
    let rid =
        request_key(&args["requestId"]).ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
    let qid = field_id(&args["questionId"], "Invalid questionId")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut s = active_worker(&tx, seat, run)?;
    let mut q = s["pending"].clone();
    if q["id"] != qid || q["polling"] != true {
        return bad(409, "Question is not current for this worker");
    }
    if !matches!(
        s["state"].as_str(),
        Some("waiting" | "working" | "disconnected")
    ) || expired(&s, now)
    {
        return bad(409, "Worker is not active");
    }
    let mut reply = json!({"ok":true,"action":"dot.ask-questions","seatId":seat,
        "slot":s["slot"],"generation":s["generation"],"questionId":qid});
    if q["status"] == "waiting" {
        if ack {
            return bad(409, "No answer to acknowledge");
        }
        if s["state"] != "waiting" {
            s["state"] = "waiting".into();
            persist_current_question(&tx, seat, &mut s, q)?;
        }
        reply["status"] = "pending".into();
        reply["pollAfterMs"] = 3000.into();
    } else if q["status"] != "answered" {
        return bad(409, "Question is not answerable");
    } else if !ack {
        if q["steerBatch"].is_null() {
            let mut batch = vec![];
            for mut row in crate::json_rows(
                &tx,
                "SELECT payload FROM directions WHERE seat_id=?1 ORDER BY ordinal",
                Some(seat),
            )? {
                if !row["ack"].is_null()
                    || !row["removedAt"].is_null()
                    || q["continueSteerIds"]
                        .as_array()
                        .is_some_and(|set| !set.contains(&row["id"]))
                {
                    continue;
                }
                if row["deliveredAt"].is_null() {
                    row["deliveredAt"] = now.into();
                    tx.execute(
                        "UPDATE directions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                        params![serde_json::to_string(&row)?, seat, row["id"].as_str()],
                    )?;
                }
                batch.push(expose_direction(&row));
            }
            q["steerBatch"] = batch.into();
            persist_current_question(&tx, seat, &mut s, q.clone())?;
        }
        reply["status"] = "answered".into();
        reply["steers"] = q["steerBatch"].clone();
        reply["answer"] = q["result"]["answer"].clone();
        if some_files(&q["result"]["files"]) {
            reply["files"] = q["result"]["files"].clone();
        }
        reply["acknowledged"] = (!q["pollAck"].is_null()).into();
    } else {
        let batch = q["steerBatch"].as_array().ok_or(WorkerError::Reject(
            409,
            "Read the answer batch before acknowledging",
        ))?;
        let expected: Vec<_> = batch.iter().map(|row| row["id"].clone()).collect();
        if args
            .get("steerIds")
            .is_some_and(|ids| ids != &Value::Array(expected.clone()))
            || (args.get("steerIds").is_none() && !expected.is_empty())
        {
            return bad(
                409,
                "Ack must identify the exact ordered directions received",
            );
        }
        let duplicate = !q["pollAck"].is_null();
        if duplicate && q["pollAck"]["requestId"] != rid {
            return bad(409, "Use the original answer acknowledgement ID");
        }
        if !duplicate {
            q["pollAck"] = json!({"requestId":rid,"receiptId":new_id()?});
        }
        let receipt = q["pollAck"]["receiptId"].clone();
        for id in expected {
            let mut row: Value = serde_json::from_str(
                &tx.query_row::<String, _, _>(
                    "SELECT payload FROM directions WHERE seat_id=?1 AND id=?2",
                    params![seat, id.as_str()],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(WorkerError::Reject(409, "Steering record missing"))?,
            )?;
            if row["ack"].is_null() {
                row["ack"] = json!({"requestId":rid,"runId":run,"receiptId":receipt,"at":now});
                tx.execute(
                    "UPDATE directions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                    params![serde_json::to_string(&row)?, seat, id.as_str()],
                )?;
            }
        }
        if q["deliveredAt"].is_null() {
            q["deliveredAt"] = now.into();
        }
        s["state"] = "working".into();
        persist_current_question(&tx, seat, &mut s, q)?;
        reply["status"] = "acknowledged".into();
        reply["receiptId"] = receipt;
        reply["duplicate"] = duplicate.into();
    }
    tx.commit()?;
    Ok(reply)
}

fn report_title(v: &Value) -> WorkerResult<String> {
    let Some(s) = v.as_str() else {
        return bad(422, "Title must be a single plain-text line");
    };
    if s.encode_utf16().count() > 240
        || s.chars().any(|c| {
            matches!(c,
        '\u{0000}'..='\u{001f}'|'\u{007f}'..='\u{009f}'|'\u{2028}'|'\u{2029}'|
        '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'<'|'>')
        })
    {
        return bad(422, "Title must be a single plain-text line");
    }
    let normalized = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(s);
    let title = normalized
        .trim_matches(js_trim)
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() || title.chars().count() > 80 {
        return bad(422, "Title must contain 1–80 characters");
    }
    Ok(title)
}

/// Normal chat report and/or sidebar title. API and lifecycle control reports
/// remain with the legacy fixture until their distinct operations are ported.
pub fn report(conn: &mut Connection, args: &Value, now: i64) -> WorkerResult<Value> {
    use sha2::{Digest, Sha256};
    let Some(a) = args.as_object() else {
        return bad(422, "Invalid report fields");
    };
    let common = ["seatId", "runId", "requestId"];
    if !common.iter().all(|key| a.contains_key(*key))
        || !(a.contains_key("text") || a.contains_key("title"))
        || a.keys().any(|k| {
            !matches!(
                k.as_str(),
                "seatId" | "runId" | "requestId" | "text" | "title"
            )
        })
    {
        return bad(422, "Invalid report fields");
    }
    let seat = field_id(&args["seatId"], "Invalid seatId")?;
    let run = field_id(&args["runId"], "Invalid runId")?;
    let rid =
        request_key(&args["requestId"]).ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut s = active_worker(&tx, seat, run)?;
    if matches!(
        s["state"].as_str(),
        Some("closed" | "replacing" | "candidate" | "failed-candidate" | "resuming")
    ) || !s["close"]["ack"].is_null()
    {
        return bad(
            409,
            "This worker generation cannot publish or receive answers",
        );
    }
    let text = a
        .get("text")
        .map(|v| {
            v.as_str()
                .filter(|s| s.len() <= 24000)
                .map(|s| s.trim_matches(js_trim))
                .filter(|s| !s.is_empty())
                .ok_or(WorkerError::Reject(422, "Invalid text"))
        })
        .transpose()?;
    let title = a.get("title").map(report_title).transpose()?;
    let fingerprint = if let Some(title) = &title {
        json!({"text":text,"title":title})
    } else {
        json!(text)
    };
    let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&fingerprint)?));
    if let Some(raw) = tx
        .query_row::<String, _, _>(
            "SELECT payload FROM reports WHERE seat_id=?1 AND id=?2",
            params![seat, rid],
            |r| r.get(0),
        )
        .optional()?
    {
        let old: Value = serde_json::from_str(&raw)?;
        if old["digest"] != digest {
            return bad(409, "Report ID already used for different content");
        }
        let mut receipt = old["receipt"].clone();
        receipt["duplicate"] = true.into();
        return Ok(receipt);
    }
    if matches!(
        s["state"].as_str(),
        Some("stopped" | "disconnected" | "timed-out")
    ) || expired(&s, now)
    {
        return bad(409, "Seat is not connected or its startup lease expired");
    }
    let reports: i64 = tx.query_row(
        "SELECT count(*) FROM reports WHERE seat_id=?1",
        [seat],
        |r| r.get(0),
    )?;
    if reports >= 2000 {
        return bad(507, "Report log limit reached");
    }
    if let Some(text) = text {
        let messages: i64 = tx.query_row(
            "SELECT count(*) FROM messages WHERE seat_id=?1",
            [seat],
            |r| r.get(0),
        )?;
        if messages >= 500 || (messages >= 499 && s["pending"]["status"] == "waiting") {
            return bad(507, "Transcript limit reached");
        }
        let message = json!({"id":new_id()?,"role":"assistant","kind":"report","text":text,"at":timestamp(now)?});
        tx.execute("INSERT INTO messages SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM messages WHERE seat_id=?1",
            params![seat,message["id"].as_str(),serde_json::to_string(&message)?])?;
    }
    let mut receipt = json!({"ok":true,"action":"dot.report","seatId":seat,"requestId":rid,"receiptId":new_id()?,"recordedAt":now});
    if let Some(title) = title {
        s["title"] = title.clone().into();
        receipt["title"] = title.into();
    }
    if s["state"] == "starting" {
        s["state"] = "working".into();
    }
    let row = json!({"requestId":rid,"digest":digest,"receipt":receipt});
    tx.execute("INSERT INTO reports SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM reports WHERE seat_id=?1",
        params![seat,rid,serde_json::to_string(&row)?])?;
    tx.execute(
        "UPDATE seats SET state=?1,payload=?2,array_flags=array_flags | ?3 WHERE seat_id=?4",
        params![
            s["state"].as_str(),
            serde_json::to_string(&s)?,
            if text.is_some() { 9 } else { 8 },
            seat
        ],
    )?;
    tx.commit()?;
    receipt["duplicate"] = false.into();
    Ok(receipt)
}
