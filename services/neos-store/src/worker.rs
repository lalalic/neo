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
pub(crate) fn new_id() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes)
        .map_err(|_| StoreError::Invalid("could not generate receipt ID".into()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub(crate) fn js_trim(c: char) -> bool {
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
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let value = open_question_in(&tx, args, now)?;
    tx.commit()?;
    Ok(value)
}

pub(crate) fn open_question_in(
    tx: &rusqlite::Transaction<'_>,
    args: &Value,
    now: i64,
) -> WorkerResult<Value> {
    let a = match args.as_object() {
        Some(a) => a,
        None => return bad(422, "Invalid question fields"),
    };
    let polling = a.get("action").is_some();
    let required = ["seatId", "runId", "requestId", "question"];
    if !required.iter().all(|key| a.contains_key(*key))
        || a.keys().any(|key| {
            !required.contains(&key.as_str())
                && !matches!(
                    (polling, key.as_str()),
                    (true, "action") | (false, "waitMs")
                )
        })
        || (polling && a["action"] != "open")
    {
        return bad(422, "Invalid question fields");
    }
    if a.get("waitMs").is_some()
        && !a["waitMs"]
            .as_i64()
            .is_some_and(|ms| (1000..=120000).contains(&ms))
    {
        return bad(422, "Invalid legacy waitMs");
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
        if !polling {
            return json!({"pending":true,"seatId":seat,"questionId":q["id"]});
        }
        let steer_first = q["automaticSteer"] == true && q["pollAck"].is_null();
        let mut out = json!({
            "ok":true,"action":"dot.ask-questions","seatId":seat,"slot":s["slot"],
            "generation":s["generation"],"questionId":q["id"],
            "status": if q["status"]=="waiting" || steer_first {Value::from("pending")} else {q["status"].clone()}
        });
        if steer_first {
            // Existing workers fetch the batch through their normal poll.
            out["pollAfterMs"] = 0.into();
            out["steerReady"] = true.into();
        }
        out
    };
    let old:Option<String>=tx.query_row(
        "SELECT payload FROM questions WHERE seat_id=?1 AND json_extract(payload,'$.requestId')=?2",
        params![seat,rid],|r|r.get(0)).optional()?;
    if let Some(old) = old {
        let mut q: Value = serde_json::from_str(&old)?;
        if q["question"] != text {
            return bad(409, "Question ID already used for different content");
        }
        if !polling {
            if q["polling"] == true {
                return bad(409, "Use nonblocking poll for this question");
            }
            if !q["result"].is_null() {
                let mut result = q["result"].clone();
                result["replayed"] = true.into();
                return Ok(result);
            }
            if s["state"] == "stopped" {
                return bad(
                    409,
                    "The worker stopped; the question remains answerable by the owner",
                );
            }
            if s["pending"]["id"] != q["id"] {
                return bad(409, "Question is no longer current");
            }
            let receipt = response(&q);
            s["state"] = "waiting".into();
            persist_current_question(tx, seat, &mut s, q)?;
            return Ok(receipt);
        }
        if s["pending"]["id"] != q["id"] {
            return bad(409, "Question is no longer current");
        }
        if !matches!(state.as_str(), "waiting" | "working") {
            return bad(409, "Worker is not active");
        }
        let mut receipt = response(&q);
        if q["status"] == "waiting" {
            receipt["pollAfterMs"] = 3000.into();
        }
        if q["polling"] != true {
            q["polling"] = true.into();
            persist_current_question(tx, seat, &mut s, q)?;
        }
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
    // A queued steer takes precedence over opening a visible question.
    // Decide in the same transaction that records the ask.
    let queued = if polling {
        queued_direction_ids(tx, seat, None)?
    } else {
        Vec::new()
    };
    let steer_first = !queued.is_empty();
    let messages: i64 = tx.query_row(
        "SELECT count(*) FROM messages WHERE seat_id=?1",
        [seat],
        |r| r.get(0),
    )?;
    if !steer_first && messages >= 499 {
        return bad(507, "Transcript limit reached");
    }
    let qid = new_id()?;
    let mut question = json!({"id":qid,"requestId":rid,"question":text,"openedAt":now,"status":"waiting","result":null});
    if polling {
        question["polling"] = true.into();
    }
    if steer_first {
        prepare_steer_continuation(&mut question, seat, queued, now);
    }
    let mut receipt = response(&question);
    if polling && !steer_first {
        receipt["pollAfterMs"] = 3000.into();
    }
    s["pending"] = question.clone();
    s["state"] = if steer_first { "working" } else { "waiting" }.into();
    s["run"]["durable"] = true.into();
    tx.execute("INSERT INTO questions SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM questions WHERE seat_id=?1",
        params![seat,qid,serde_json::to_string(&question)?])?;
    if !steer_first {
        let msg = json!({"id":new_id()?,"role":"assistant","kind":"question","text":text,"at":timestamp(now)?,"questionId":qid});
        tx.execute("INSERT INTO messages SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM messages WHERE seat_id=?1",
            params![seat,msg["id"].as_str(),serde_json::to_string(&msg)?])?;
    }
    tx.execute(
        "UPDATE seats SET state=?1,array_flags=array_flags | 3,payload=?2 WHERE seat_id=?3",
        params![s["state"].as_str(), serde_json::to_string(&s)?, seat],
    )?;
    Ok(receipt)
}

// Called only for an authenticated outstanding legacy transport. Result and
// receipt remain stored even if the client vanished before the response.
pub fn legacy_delivery(
    conn: &mut Connection,
    seat: &str,
    run: &str,
    question: &str,
    now: i64,
) -> WorkerResult<Option<Value>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row:Option<(Option<String>,String,String)>=tx.query_row(
        "SELECT s.run_id,s.payload,q.payload FROM seats s JOIN questions q ON q.seat_id=s.seat_id WHERE s.seat_id=?1 AND q.id=?2",
        params![seat,question],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    ).optional()?;
    let disconnected = || json!({"ok":true,"action":"dot.ask-questions","status":"disconnected","questionId":question,"persisted":true});
    let Some((id, seat_raw, q_raw)) = row else {
        return Ok(Some(disconnected()));
    };
    if id.as_deref() != Some(run) {
        return Ok(Some(disconnected()));
    }
    let mut s: Value = serde_json::from_str(&seat_raw)?;
    let mut q: Value = serde_json::from_str(&q_raw)?;
    if !q["result"].is_null() {
        let answer = q["result"].clone();
        if q["status"] == "answered" && s["state"] == "waiting" && s["pending"]["id"] == q["id"] {
            s["state"] = "working".into();
            if q["deliveredAt"].is_null() {
                q["deliveredAt"] = now.into();
            }
            persist_current_question(&tx, seat, &mut s, q)?;
        }
        tx.commit()?;
        return Ok(Some(answer));
    }
    if q["polling"] == true || s["state"] != "waiting" || s["pending"]["id"] != q["id"] {
        return Ok(Some(disconnected()));
    }
    Ok(None)
}

// Cancel only the transport. The owner may answer this same durable
// question while disconnected, and the same run can replay it later.
pub(crate) fn legacy_disconnected(
    conn: &mut Connection,
    seat: &str,
    run: &str,
    question: &str,
) -> WorkerResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<String> = tx
        .query_row(
            "SELECT payload FROM seats WHERE seat_id=?1 AND run_id=?2 AND state='waiting'",
            params![seat, run],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(raw) = row {
        let mut x: Value = serde_json::from_str(&raw)?;
        if x["pending"]["id"] == question
            && x["pending"]["status"] == "waiting"
            && x["pending"]["polling"] != true
        {
            x["state"] = "disconnected".into();
            tx.execute(
                "UPDATE seats SET state='disconnected',payload=?1 WHERE seat_id=?2",
                params![serde_json::to_string(&x)?, seat],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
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

pub(crate) fn expired(s: &Value, now: i64) -> bool {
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

pub(crate) fn request_key(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 96
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}
pub(crate) fn field_id<'a>(value: &'a Value, reason: &'static str) -> WorkerResult<&'a str> {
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

fn queued_direction_ids(
    tx: &rusqlite::Transaction<'_>,
    seat: &str,
    strictly_before: Option<i64>,
) -> WorkerResult<Vec<Value>> {
    let mut stmt = tx.prepare(
        "SELECT id FROM directions WHERE seat_id=?1
        AND json_extract(payload,'$.ack') IS NULL
        AND json_extract(payload,'$.removedAt') IS NULL
        AND json_extract(payload,'$.deliveredAt') IS NULL
        AND (?2 IS NULL OR (json_extract(payload,'$.forQuestionId') IS NULL
             AND json_extract(payload,'$.recordedAt')<?2))
        ORDER BY ordinal",
    )?;
    let rows = stmt.query_map(params![seat, strictly_before], |r| r.get::<_, String>(0))?;
    Ok(rows
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .map(Value::from)
        .collect())
}

fn prepare_steer_continuation(q: &mut Value, seat: &str, ids: Vec<Value>, now: i64) {
    let explanation = "The service delivered previously queued directions before asking this question. Handle the directions; if you still need an answer, ask again. This is not a user answer, consent, or approval.";
    q["status"] = "answered".into();
    q["automaticSteer"] = true.into();
    q["continueSteerIds"] = ids.into();
    q["result"] = json!({"ok":true,"action":"dot.ask-questions","seatId":seat,
        "questionId":q["id"],"requestId":q["requestId"],"status":"answered",
        "answer":explanation,"openedAt":q["openedAt"],"settledAt":now,
        "waitedMs":now.saturating_sub(q["openedAt"].as_i64().unwrap_or(now))});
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
    if !ack && q["status"] == "waiting" {
        if let Some(opened) = q["openedAt"].as_i64() {
            // Repair queued-before-ask races left by older versions. A
            // direction explicitly queued while waiting remains deferred.
            let queued = queued_direction_ids(&tx, seat, Some(opened))?;
            if !queued.is_empty() {
                prepare_steer_continuation(&mut q, seat, queued, now);
                s["state"] = "working".into();
                persist_current_question(&tx, seat, &mut s, q.clone())?;
            }
        }
    }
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
        if q["automaticSteer"] == true {
            reply["continuation"] = "steer".into();
        }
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
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let value = report_in(&tx, args, now)?;
    tx.commit()?;
    Ok(value)
}

pub(crate) fn report_in(
    tx: &rusqlite::Transaction<'_>,
    args: &Value,
    now: i64,
) -> WorkerResult<Value> {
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
    let mut s = active_worker(tx, seat, run)?;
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
    receipt["duplicate"] = false.into();
    Ok(receipt)
}

fn room_for_message(tx: &rusqlite::Transaction<'_>, seat: &str, limit: i64) -> WorkerResult<()> {
    let n: i64 = tx.query_row(
        "SELECT count(*) FROM messages WHERE seat_id=?1",
        [seat],
        |r| r.get(0),
    )?;
    if n >= limit {
        return bad(507, "Transcript limit reached");
    }
    Ok(())
}
fn owner_seat(tx: &rusqlite::Transaction<'_>, seat: &str) -> WorkerResult<Value> {
    let raw: String = tx
        .query_row("SELECT payload FROM seats WHERE seat_id=?1", [seat], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(WorkerError::Reject(404, "Seat not found"))?;
    let s: Value = serde_json::from_str(&raw)?;
    if s["source"] != "dot-worker" {
        return bad(409, "Archived transcript is read-only");
    }
    if s["mode"] == "api" {
        return bad(409, "API seat cannot receive chat messages");
    }
    Ok(s)
}
fn scoped(s: &Value, a: &Value) -> bool {
    s["slot"] == a["slot"]
        && s["generation"] == a["generation"]
        && s["close"].is_null()
        && !matches!(
            s["state"].as_str(),
            Some("closed" | "candidate" | "failed-candidate")
        )
}
fn can_steer(s: &Value) -> bool {
    s["mode"] != "api"
        && s["close"].is_null()
        && s["pending"]["status"] != "waiting"
        && (s["state"] == "working"
            || (s["state"] == "waiting" && s["pending"]["status"] == "answered"))
}
fn add_owner_message(
    tx: &rusqlite::Transaction<'_>,
    seat: &str,
    message: &Value,
) -> WorkerResult<()> {
    tx.execute("INSERT INTO messages SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM messages WHERE seat_id=?1",
        params![seat,message["id"].as_str(),serde_json::to_string(message)?])?;
    Ok(())
}

/// Text-only owner operations for the compatibility fixture. The production
/// owner authentication, attachment and skill-expansion edges are not wired.
pub fn owner_text(
    conn: &mut Connection,
    command: &str,
    args: &Value,
    now: i64,
) -> WorkerResult<Value> {
    let Some(a) = args.as_object() else {
        return bad(422, "Expected JSON object");
    };
    let seat = field_id(&args["seatId"], "Invalid seatId")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut s = owner_seat(&tx, seat)?;
    let bounded = |key: &str, message: &'static str| {
        args[key]
            .as_str()
            .filter(|t| t.len() <= 24000)
            .map(|t| t.trim_matches(js_trim))
            .filter(|t| !t.is_empty())
            .ok_or(WorkerError::Reject(422, message))
    };
    let value = match command {
        "answer" => {
            let primary = ["seatId", "questionId", "answer"];
            let has_scope = a.len() == 5 && a.contains_key("slot") && a.contains_key("generation");
            if !primary.iter().all(|k| a.contains_key(*k)) || (a.len() != 3 && !has_scope) {
                return bad(422, "Invalid owner answer fields");
            }
            if has_scope && !scoped(&s, args) {
                return bad(409, "Answer requires the current worker generation");
            }
            let qid = field_id(&args["questionId"], "Invalid questionId")?;
            let old: Option<String> = tx
                .query_row(
                    "SELECT payload FROM questions WHERE seat_id=?1 AND id=?2",
                    params![seat, qid],
                    |r| r.get(0),
                )
                .optional()?;
            let mut q: Value = serde_json::from_str(&old.ok_or(WorkerError::Reject(
                409,
                "This question is no longer current",
            ))?)?;
            let answer = bounded("answer", "Invalid answer")?;
            if q["status"] == "answered"
                && q.get("typedAnswer").unwrap_or(&q["result"]["answer"]) == answer
                && !some_files(&q["result"]["files"])
            {
                return Ok(json!({"answered":true,"duplicate":true,"canSteer":can_steer(&s)}));
            }
            if s["pending"]["id"] != qid || q["status"] != "waiting" || s["state"] == "closed" {
                return bad(409, "This question is closed or no longer current");
            }
            room_for_message(&tx, seat, 500)?;
            let message = json!({"id":new_id()?,"role":"user","kind":"answer","text":answer,"questionId":qid,"at":timestamp(now)?});
            add_owner_message(&tx, seat, &message)?;
            q["status"] = "answered".into();
            q["result"] = json!({"ok":true,"action":"dot.ask-questions","seatId":seat,"questionId":qid,
                "requestId":q["requestId"],"status":"answered","answer":answer,"openedAt":q["openedAt"],
                "settledAt":now,"waitedMs":now.saturating_sub(q["openedAt"].as_i64().unwrap_or(now))});
            persist_current_question(&tx, seat, &mut s, q)?;
            json!({"answered":true,"canSteer":can_steer(&s)})
        }
        "steer" => {
            let needed = ["seatId", "slot", "generation", "requestId", "text"];
            if a.len() != needed.len()
                || !needed.iter().all(|k| a.contains_key(*k))
                || !scoped(&s, args)
            {
                return bad(409, "Steering requires the current non-closing worker");
            }
            let rid = request_key(&args["requestId"])
                .ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
            let text = bounded("text", "Invalid steering message")?;
            let mut queued: Vec<Value> = Vec::new();
            for row in crate::json_rows(
                &tx,
                "SELECT payload FROM directions WHERE seat_id=?1 ORDER BY ordinal",
                Some(seat),
            )? {
                if row["requestId"] == rid {
                    if !row["removedAt"].is_null() {
                        use sha2::{Digest, Sha256};
                        let digest = format!(
                            "{:x}",
                            Sha256::digest(serde_json::to_vec(&Value::from(text))?)
                        );
                        if row["fingerprint"] != digest {
                            return bad(409, "Steering request already used for different content");
                        }
                        return Ok(
                            json!({"ok":true,"steerId":row["id"],"duplicate":true,"removed":true}),
                        );
                    }
                    if row["text"] != text {
                        return bad(409, "Steering request already used for different content");
                    }
                    return Ok(json!({"ok":true,"steerId":row["id"],"duplicate":true}));
                }
                if row["ack"].is_null() && row["removedAt"].is_null() {
                    queued.push(
                        row.get("workerText")
                            .filter(|x| !x.is_null())
                            .unwrap_or(&row["text"])
                            .clone(),
                    );
                }
            }
            room_for_message(
                &tx,
                seat,
                if s["pending"]["status"] == "waiting" {
                    499
                } else {
                    500
                },
            )?;
            queued.push(text.into());
            if serde_json::to_vec(&queued)?.len() > 24000 {
                return bad(
                    409,
                    "Pending directions are full; wait for the worker to pick them up",
                );
            }
            let steer = new_id()?;
            let row = json!({"id":steer,"requestId":rid,"text":text,"recordedAt":now});
            let message = json!({"id":new_id()?,"role":"user","kind":"steer","text":text,"steerId":steer,"at":timestamp(now)?});
            add_owner_message(&tx, seat, &message)?;
            tx.execute("INSERT INTO directions SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM directions WHERE seat_id=?1",
                params![seat,steer,serde_json::to_string(&row)?])?;
            tx.execute(
                "UPDATE seats SET array_flags=array_flags | 5 WHERE seat_id=?1",
                [seat],
            )?;
            json!({"ok":true,"steerId":steer,"duplicate":false})
        }
        _ => return bad(404, "Unknown owner operation"),
    };
    tx.commit()?;
    Ok(value)
}

/// Browser composer path. The gateway authenticates the owner and stages
/// bytes first; this transaction stores only the staged private metadata.
pub fn owner_composed(
    conn: &mut Connection,
    command: &str,
    args: &Value,
    files: &[Value],
    directive: Option<&str>,
    now: i64,
) -> WorkerResult<Value> {
    use sha2::{Digest, Sha256};
    let Some(a) = args.as_object() else {
        return bad(422, "Expected JSON object");
    };
    let expected: &[&str] = match command {
        "answer" => &[
            "answer",
            "attachments",
            "composer",
            "generation",
            "questionId",
            "seatId",
            "slot",
        ],
        "steer" if a.contains_key("forQuestionId") => &[
            "attachments",
            "composer",
            "forQuestionId",
            "generation",
            "requestId",
            "seatId",
            "slot",
            "text",
        ],
        "steer" => &[
            "attachments",
            "composer",
            "generation",
            "requestId",
            "seatId",
            "slot",
            "text",
        ],
        _ => return bad(404, "Unknown owner operation"),
    };
    if a.len() != expected.len()
        || !expected.iter().all(|key| a.contains_key(*key))
        || args["composer"] != 1
    {
        return bad(422, "Invalid composer fields");
    }
    let seat = field_id(&args["seatId"], "Invalid seatId")?;
    let key = if command == "answer" {
        "answer"
    } else {
        "text"
    };
    let failure = if command == "answer" {
        "Invalid answer"
    } else {
        "Invalid steering message"
    };
    let text = args[key]
        .as_str()
        .filter(|t| t.len() <= 16000 && (!t.trim_matches(js_trim).is_empty() || !files.is_empty()))
        .ok_or(WorkerError::Reject(422, failure))?;
    let fingerprints: Vec<_> = files
        .iter()
        .map(|f| json!({"name":f["name"],"size":f["size"],"sha256":f["sha256"]}))
        .collect();
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&json!([text, fingerprints]))?)
    );
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = owner_seat(&tx, seat)?;
    if !scoped(&x, args) {
        return bad(
            409,
            if command == "answer" {
                "Answer requires the current worker generation"
            } else {
                "Steering requires the current non-closing worker"
            },
        );
    }
    let value = if command == "answer" {
        let qid = field_id(&args["questionId"], "Invalid questionId")?;
        let raw = tx
            .query_row::<String, _, _>(
                "SELECT payload FROM questions WHERE seat_id=?1 AND id=?2",
                params![seat, qid],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(WorkerError::Reject(
                409,
                "This question is no longer current",
            ))?;
        let mut q: Value = serde_json::from_str(&raw)?;
        if q["status"] == "answered"
            && q.get("typedAnswer").unwrap_or(&q["result"]["answer"]) == text
            && q["answerFingerprint"] == digest
        {
            return Ok(json!({"answered":true,"duplicate":true,"canSteer":can_steer(&x)}));
        }
        if x["pending"]["id"] != qid || q["status"] != "waiting" || x["state"] == "closed" {
            return bad(409, "This question is closed or no longer current");
        }
        room_for_message(&tx, seat, 500)?;
        let mut message = json!({"id":new_id()?,"role":"user","kind":"answer","text":text,"questionId":qid,"at":timestamp(now)?});
        if !files.is_empty() {
            message["files"] = json!(files);
        }
        add_owner_message(&tx, seat, &message)?;
        q["status"] = "answered".into();
        if directive.is_some() {
            q["typedAnswer"] = text.into();
        }
        q["answerFingerprint"] = digest.into();
        q["result"] = json!({"ok":true,"action":"dot.ask-questions","seatId":seat,"questionId":qid,"requestId":q["requestId"],
            "status":"answered","answer":directive.unwrap_or(text),"openedAt":q["openedAt"],"settledAt":now,
            "waitedMs":now.saturating_sub(q["openedAt"].as_i64().unwrap_or(now))});
        if !files.is_empty() {
            q["result"]["files"] = json!(files);
        }
        persist_current_question(&tx, seat, &mut x, q)?;
        json!({"answered":true,"canSteer":can_steer(&x)})
    } else {
        let rid =
            request_key(&args["requestId"]).ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
        let mut unread = Vec::new();
        for row in crate::json_rows(
            &tx,
            "SELECT payload FROM directions WHERE seat_id=?1 ORDER BY ordinal",
            Some(seat),
        )? {
            if row["requestId"] == rid {
                if row["fingerprint"] != digest {
                    return bad(409, "Direction retry does not match the original");
                }
                return Ok(
                    json!({"ok":true,"steerId":row["id"],"duplicate":true,"removed":!row["removedAt"].is_null()}),
                );
            }
            if row["ack"].is_null() && row["removedAt"].is_null() {
                unread.push(
                    row.get("workerText")
                        .filter(|v| !v.is_null())
                        .unwrap_or(&row["text"])
                        .clone(),
                );
            }
        }
        let pending = &x["pending"];
        let queue_for_question = a.contains_key("forQuestionId")
            && pending["polling"] == true
            && pending["status"] == "waiting"
            && pending["id"] == args["forQuestionId"];
        if if a.contains_key("forQuestionId") {
            !queue_for_question
        } else {
            !can_steer(&x)
        } {
            return bad(
                409,
                "Composer changed; review the current question before sending",
            );
        }
        room_for_message(
            &tx,
            seat,
            if pending["status"] == "waiting" {
                499
            } else {
                500
            },
        )?;
        unread.push(directive.unwrap_or(text).into());
        if serde_json::to_vec(&unread)?.len() > 24000 {
            return bad(
                409,
                "Pending directions are full; wait for the worker to pick them up",
            );
        }
        let id = new_id()?;
        let mut row =
            json!({"id":id,"requestId":rid,"text":text,"recordedAt":now,"fingerprint":digest});
        if queue_for_question {
            row["forQuestionId"] = args["forQuestionId"].clone();
        }
        let mut message = json!({"id":new_id()?,"role":"user","kind":"steer","text":text,"steerId":id,"at":timestamp(now)?});
        if let Some(d) = directive {
            row["workerText"] = d.into();
        }
        if !files.is_empty() {
            row["files"] = json!(files);
            message["files"] = json!(files);
        }
        add_owner_message(&tx, seat, &message)?;
        tx.execute("INSERT INTO directions SELECT ?1,COALESCE(MAX(ordinal)+1,0),?2,?3 FROM directions WHERE seat_id=?1",
            params![seat,id,serde_json::to_string(&row)?])?;
        tx.execute(
            "UPDATE seats SET array_flags=array_flags | 5 WHERE seat_id=?1",
            [seat],
        )?;
        json!({"ok":true,"steerId":id,"duplicate":false})
    };
    tx.commit()?;
    Ok(value)
}

/// Explicit owner action accepting the current ordered steer batch as the
/// reply. It does not convert instructions into authorization.
pub fn continue_with_directions(conn: &mut Connection, a: &Value, now: i64) -> WorkerResult<Value> {
    let expected = ["generation", "questionId", "seatId", "slot", "steerIds"];
    if !a
        .as_object()
        .is_some_and(|m| m.len() == 5 && expected.iter().all(|k| m.contains_key(*k)))
    {
        return bad(
            409,
            "Continue requires the current question and queued directions",
        );
    }
    let seat = field_id(&a["seatId"], "Invalid seatId")?;
    let qid = field_id(&a["questionId"], "Invalid questionId")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = owner_seat(&tx, seat)?;
    let mut q = x["pending"].clone();
    if !scoped(&x, a)
        || q["id"] != qid
        || q["polling"] != true
        || a["steerIds"]
            .as_array()
            .is_none_or(|ids| ids.is_empty() || ids.len() > 500)
    {
        return bad(
            409,
            "Continue requires the current question and queued directions",
        );
    }
    if q["status"] == "answered" && q["continueSteerIds"] == a["steerIds"] {
        return Ok(json!({"answered":true,"duplicate":true,"canSteer":can_steer(&x)}));
    }
    let queue: Vec<_> = crate::json_rows(
        &tx,
        "SELECT payload FROM directions WHERE seat_id=?1 ORDER BY ordinal",
        Some(seat),
    )?
    .into_iter()
    .filter(|d| d["deliveredAt"].is_null() && d["ack"].is_null() && d["removedAt"].is_null())
    .map(|d| d["id"].clone())
    .collect();
    if q["status"] != "waiting" || a["steerIds"] != Value::Array(queue) {
        return bad(
            409,
            "Question or directions changed; refresh before continuing",
        );
    }
    room_for_message(&tx, seat, 500)?;
    let text="Continue with my queued directions. If they do not answer your question, ask again. This is not consent or approval for any action.";
    let msg = json!({"id":new_id()?,"role":"user","kind":"answer","text":text,"questionId":qid,"at":timestamp(now)?});
    add_owner_message(&tx, seat, &msg)?;
    q["status"] = "answered".into();
    q["continueSteerIds"] = a["steerIds"].clone();
    q["result"] = json!({"ok":true,"action":"dot.ask-questions","seatId":seat,"questionId":qid,
        "requestId":q["requestId"],"status":"answered","answer":text,"openedAt":q["openedAt"],"settledAt":now,
        "waitedMs":now.saturating_sub(q["openedAt"].as_i64().unwrap_or(now))});
    persist_current_question(&tx, seat, &mut x, q)?;
    tx.commit()?;
    Ok(json!({"answered":true}))
}

pub fn poll_steer(conn: &mut Connection, a: &Value, at: i64) -> WorkerResult<Value> {
    let ack = a["action"] == "steer-ack";
    let fields: &[&str] = if ack {
        &["action", "requestId", "runId", "seatId", "steerId"]
    } else {
        &["action", "requestId", "runId", "seatId"]
    };
    if !(ack || a["action"] == "steer-poll")
        || !a
            .as_object()
            .is_some_and(|m| m.len() == fields.len() && fields.iter().all(|k| m.contains_key(*k)))
    {
        return bad(422, "Invalid steering control fields");
    }
    let seat = field_id(&a["seatId"], "Invalid seatId")?;
    let run = field_id(&a["runId"], "Invalid runId")?;
    let rid = request_key(&a["requestId"]).ok_or(WorkerError::Reject(422, "Invalid requestId"))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let s = active_worker(&tx, seat, run)?;
    if !matches!(
        s["state"].as_str(),
        Some("working" | "waiting" | "disconnected")
    ) || expired(&s, at)
    {
        return bad(409, "Worker is not active");
    }
    let q = &s["pending"];
    if q["status"] == "waiting"
        || (q["polling"] == true && q["status"] == "answered" && q["pollAck"].is_null())
    {
        if ack {
            return bad(409, "Acknowledge these directions with the answer");
        }
        return Ok(json!({"ok":true,"status":"deferred"}));
    }
    let next=tx.query_row::<String,_,_>(
        "SELECT payload FROM directions WHERE seat_id=?1 AND json_extract(payload,'$.ack') IS NULL AND json_extract(payload,'$.removedAt') IS NULL ORDER BY ordinal LIMIT 1",
        [seat],|r|r.get(0)).optional()?.map(|raw|serde_json::from_str::<Value>(&raw)).transpose()?;
    let out = if !ack {
        if let Some(mut d) = next {
            if d["deliveredAt"].is_null() {
                d["deliveredAt"] = at.into();
                tx.execute(
                    "UPDATE directions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                    params![serde_json::to_string(&d)?, seat, d["id"].as_str()],
                )?;
            }
            json!({"ok":true,"status":"steer","steer":expose_direction(&d)})
        } else {
            json!({"ok":true,"status":"empty"})
        }
    } else {
        let id = field_id(&a["steerId"], "Invalid steerId")?;
        let mut d: Value = serde_json::from_str(
            &tx.query_row::<String, _, _>(
                "SELECT payload FROM directions WHERE seat_id=?1 AND id=?2",
                params![seat, id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(WorkerError::Reject(
                409,
                "Only the next steering message can be acknowledged",
            ))?,
        )?;
        if !d["removedAt"].is_null()
            || d["deliveredAt"].is_null()
            || (d["ack"].is_null() && !next.as_ref().is_some_and(|n| n["id"] == id))
        {
            return bad(409, "Only the next steering message can be acknowledged");
        }
        let duplicate = !d["ack"].is_null();
        if duplicate && (d["ack"]["requestId"] != rid || d["ack"]["runId"] != run) {
            return bad(409, "Steering already acknowledged");
        }
        if !duplicate {
            d["ack"] = json!({"requestId":rid,"runId":run,"receiptId":new_id()?,"at":at});
            tx.execute(
                "UPDATE directions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                params![serde_json::to_string(&d)?, seat, id],
            )?;
        }
        json!({"ok":true,"status":"steer-acknowledged","steerId":id,"receiptId":d["ack"]["receiptId"],"duplicate":duplicate})
    };
    tx.commit()?;
    Ok(out)
}

pub fn delete_steer(
    conn: &mut Connection,
    args: &Value,
    now: i64,
) -> WorkerResult<(Value, Vec<Value>)> {
    use sha2::{Digest, Sha256};
    let fields = ["generation", "seatId", "slot", "steerId"];
    let seat = field_id(&args["seatId"], "Invalid seatId")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let x = owner_seat(&tx, seat)?;
    if !args
        .as_object()
        .is_some_and(|m| m.len() == fields.len() && fields.iter().all(|k| m.contains_key(*k)))
        || !scoped(&x, args)
    {
        return bad(
            409,
            "Deleting a direction requires the current non-closing worker",
        );
    }
    let id = field_id(&args["steerId"], "Invalid steerId")?;
    let mut d: Value = serde_json::from_str(
        &tx.query_row::<String, _, _>(
            "SELECT payload FROM directions WHERE seat_id=?1 AND id=?2",
            params![seat, id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(WorkerError::Reject(404, "Pending direction not found"))?,
    )?;
    if !d["removedAt"].is_null() {
        return Ok((json!({"ok":true,"removed":true,"duplicate":true}), vec![]));
    }
    if !d["deliveredAt"].is_null()
        || !d["ack"].is_null()
        || x["pending"]["continueSteerIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|v| v == id))
    {
        return bad(
            409,
            "Direction already committed; send a correction instead",
        );
    }
    if d["fingerprint"].is_null() {
        d["fingerprint"] = format!("{:x}", Sha256::digest(serde_json::to_vec(&d["text"])?)).into();
    }
    let files = d["files"].as_array().cloned().unwrap_or_default();
    d["removedAt"] = now.into();
    if let Some(o) = d.as_object_mut() {
        for field in ["text", "workerText", "files"] {
            o.remove(field);
        }
    }
    tx.execute(
        "UPDATE directions SET payload=?1 WHERE seat_id=?2 AND id=?3",
        params![serde_json::to_string(&d)?, seat, id],
    )?;
    tx.execute(
        "DELETE FROM messages WHERE seat_id=?1 AND json_extract(payload,'$.steerId')=?2",
        params![seat, id],
    )?;
    tx.commit()?;
    Ok((json!({"ok":true,"removed":true,"duplicate":false}), files))
}
