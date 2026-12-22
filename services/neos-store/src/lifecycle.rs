//! Native, transactionally fenced seat bookkeeping. This module does not
//! start or observe native workers; caller must supply actual terminal facts.
use crate::{
    json_rows,
    worker::{field_id, js_trim, new_id, request_key, WorkerError},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
type Result<T> = std::result::Result<T, WorkerError>;
const RUN_MS: i64 = 30 * 60_000;
const START_MS: i64 = 120_000;
fn bad<T>(code: u16, message: &'static str) -> Result<T> {
    Err(WorkerError::Reject(code, message))
}
fn shape(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == keys.len() && keys.iter().all(|k| m.contains_key(*k)))
}
fn req(a: &Value) -> Result<&str> {
    request_key(&a["requestId"]).ok_or(WorkerError::Reject(422, "Invalid requestId"))
}
fn text<'a>(v: &'a Value, max: usize, reason: &'static str) -> Result<&'a str> {
    v.as_str()
        .filter(|x| x.len() <= max)
        .map(|x| x.trim_matches(js_trim))
        .filter(|x| !x.is_empty())
        .ok_or(WorkerError::Reject(422, reason))
}
fn native_status(v: &Value) -> bool {
    matches!(v.as_str(), Some("completed" | "failed" | "cancelled"))
}
fn fingerprint(v: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(v)?)))
}
fn fields(x: &Value) -> Value {
    json!({"seatId":x["id"],"slot":x["slot"],"generation":x["generation"],"closeId":x["close"]["id"]})
}
fn same_generation(x: &Value, a: &Value) -> bool {
    a["slot"] == x["slot"] && a["generation"] == x["generation"]
}
fn same_close(x: &Value, a: &Value) -> bool {
    same_generation(x, a) && !x["close"].is_null() && a["closeId"] == x["close"]["id"]
}
fn get(tx: &Transaction<'_>, id: &Value) -> Result<Value> {
    let id = field_id(id, "Invalid seatId")?;
    let raw = tx
        .query_row::<String, _, _>("SELECT payload FROM seats WHERE seat_id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(WorkerError::Reject(404, "Seat not found"))?;
    Ok(serde_json::from_str(&raw)?)
}
fn save(tx: &Transaction<'_>, s: &Value) -> Result<()> {
    tx.execute(
        "UPDATE seats SET state=?1,mode=?2,run_id=?3,payload=?4 WHERE seat_id=?5",
        params![
            s["state"].as_str(),
            s["mode"].as_str(),
            s["run"]["id"].as_str(),
            serde_json::to_string(s)?,
            s["id"].as_str()
        ],
    )?;
    Ok(())
}
fn authorized_run(s: &Value, a: &Value) -> Result<bool> {
    Ok(s["source"] == "dot-worker" && s["run"]["id"] == field_id(&a["runId"], "Invalid runId")?)
}
fn with_duplicate(row: &Value, duplicate: bool) -> Value {
    let mut out = row.clone();
    out["duplicate"] = duplicate.into();
    out
}
fn closing(x: &Value, action: &Value) -> Value {
    json!({"ok":true,"action":action,"status":"closing","answer":null,"close":fields(x)})
}
fn remove(v: &mut Value, key: &str) {
    if let Some(m) = v.as_object_mut() {
        m.remove(key);
    }
}

pub fn register(conn: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    let Some(list) = a["workers"].as_array() else {
        return bad(422, "Expected a Dot worker list");
    };
    let rid = req(a)?;
    let replace = !a["replaceSeatId"].is_null();
    let fp = fingerprint(&if replace {
        json!({"list":list,"replacement":a["replaceSeatId"],"closeId":a["closeId"],"slot":a["slot"],"generation":a["generation"]})
    } else {
        json!({"list":list,"replacement":null})
    })?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let raw: String = tx.query_row("SELECT root_fields FROM migration WHERE id=1", [], |r| {
        r.get(0)
    })?;
    let mut root: Value = serde_json::from_str(&raw)?;
    if let Some(old) = root["registrations"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["requestId"] == rid))
    {
        if old["fingerprint"] != fp {
            return bad(409, "Registration ID already used for a different roster");
        }
        return Ok(json!({"workers":old["workers"],"duplicate":true}));
    }
    let roster = json_rows(&tx, "SELECT payload FROM seats ORDER BY ordinal", None)?;
    let mut retired = if replace {
        Some(get(&tx, &a["replaceSeatId"])?)
    } else {
        None
    };
    if let Some(r) = &retired {
        if r["source"] != "dot-worker"
            || r["state"] != "replacing"
            || r["close"]["terminal"].is_null()
            || !r["candidateSeat"].is_null()
            || !same_close(r, a)
        {
            return bad(409,"Replacement requires terminal confirmation for the exact retained slot and close ID");
        }
        if list.len() != 1 || list[0]["label"] != r["label"] {
            return bad(422, "Replace one worker and retain the slot label");
        }
    } else if list.len() != 5 || roster.iter().any(|s| s["source"] == "dot-worker") {
        return bad(
            409,
            "The initial roster requires exactly five new native workers",
        );
    }
    if roster
        .iter()
        .filter(|s| s["archiveDeletedAt"].is_null())
        .count()
        + list.len()
        > 100
    {
        return bad(507, "Archived seat limit reached");
    }
    let mut names = HashSet::new();
    let mut identities = HashSet::new();
    let mut workers = vec![];
    for (i, row) in list.iter().enumerate() {
        if !shape(row, &["label", "worker"]) {
            return bad(422, "Invalid Dot worker entry");
        }
        let label = text(&row["label"], 80, "Invalid label")?;
        let worker = text(&row["worker"], 240, "Invalid worker")?;
        if !worker.strip_prefix("/root/").is_some_and(|w| {
            !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }) {
            return bad(422, "Native worker identity required");
        }
        if !names.insert(label)
            || !identities.insert(worker)
            || roster.iter().any(|s| s["run"]["worker"] == worker)
        {
            return bad(409, "Worker identities and roster names must be unique");
        }
        let seat_id = new_id()?;
        let run_id = new_id()?;
        let slot = retired
            .as_ref()
            .and_then(|s| s["slot"].as_i64())
            .unwrap_or(i as i64 + 1);
        let generation = retired
            .as_ref()
            .and_then(|s| s["generation"].as_i64())
            .unwrap_or(0)
            .saturating_add(1);
        let state = if replace { "candidate" } else { "starting" };
        let expires = at.saturating_add(RUN_MS);
        let payload = json!({"id":seat_id,"label":label,"source":"dot-worker","state":state,"slot":slot,"generation":generation,
          "startBy":at.saturating_add(START_MS),"pending":null,"run":{"id":run_id,"worker":worker,"expiresAt":expires},
          "replacementOf":a["replaceSeatId"]});
        tx.execute("INSERT INTO seats SELECT ?1,COALESCE(MAX(ordinal)+1,0),'dot-worker',?2,?3,?4,NULL,?5,11,?6 FROM seats",
            params![seat_id,slot,generation,state,run_id,serde_json::to_string(&payload)?])?;
        let mut grant = json!({"seatId":seat_id,"runId":run_id,"worker":worker,"expiresAt":expires,"label":label,"slot":slot,"generation":generation});
        if let Some(r) = retired.as_mut() {
            r["candidateSeat"] = seat_id.into();
            grant["replaceSeatId"] = r["id"].clone();
            grant["replacesGeneration"] = r["generation"].clone();
            grant["closeId"] = r["close"]["id"].clone();
            save(&tx, r)?;
        }
        workers.push(grant);
    }
    if root["registrations"].is_null() {
        root["registrations"] = json!([]);
    }
    root["registrations"]
        .as_array_mut()
        .ok_or(WorkerError::Reject(409, "Invalid registration ledger"))?
        .push(json!({"requestId":rid,"fingerprint":fp,"workers":workers}));
    tx.execute(
        "UPDATE migration SET root_fields=?1 WHERE id=1",
        [serde_json::to_string(&root)?],
    )?;
    tx.commit()?;
    Ok(json!({"workers":workers,"duplicate":false}))
}

pub fn close(conn: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    if x["source"] != "dot-worker" {
        return bad(409, "Archived transcript is read-only");
    }
    if !shape(a, &["confirmed", "generation", "seatId", "slot"]) || !same_generation(&x, a) {
        return bad(409, "Seat generation changed; refresh before closing");
    }
    if a["confirmed"] != true {
        return bad(409, "Confirm closing this worker");
    }
    if !x["close"].is_null() {
        return Ok(json!({"ok":true,"status":x["state"],"close":fields(&x),"duplicate":true}));
    }
    if matches!(x["state"].as_str(), Some("closed" | "candidate")) {
        return bad(409, "Only the current worker can be closed");
    }
    x["close"] = json!({"id":new_id()?,"requestedAt":at,"priorState":x["state"]});
    x["state"] = "closing".into();
    let close = fields(&x);
    let mut q = x["pending"].clone();
    if q["status"] == "waiting" {
        q["status"] = "closing".into();
        q["result"] = json!({"ok":true,"action":"dot.ask-questions","seatId":x["id"],
          "questionId":q["id"],"requestId":q["requestId"],"status":"closing","answer":null,
          "openedAt":q["openedAt"],"settledAt":at,"waitedMs":at.saturating_sub(q["openedAt"].as_i64().unwrap_or(at)),"close":close});
        let n = tx.execute(
            "UPDATE questions SET payload=?1 WHERE seat_id=?2 AND id=?3",
            params![
                serde_json::to_string(&q)?,
                x["id"].as_str(),
                q["id"].as_str()
            ],
        )?;
        if n != 1 {
            return bad(409, "Current question record missing");
        }
        x["pending"] = q;
    }
    save(&tx, &x)?;
    tx.commit()?;
    Ok(json!({"ok":true,"status":"closing","close":close,"duplicate":false}))
}

pub fn stop(conn: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    if !authorized_run(&x, a)? || x["run"]["worker"] != a["worker"] {
        return bad(403, "Worker identity and lease must match");
    }
    match x["state"].as_str() {
        Some("candidate") => {
            let mut parent = get(&tx, &x["replacementOf"])?;
            if parent["candidateSeat"] == x["id"] {
                remove(&mut parent, "candidateSeat");
                save(&tx, &parent)?;
            }
            x["state"] = "failed-candidate".into();
        }
        Some("closing") => {
            if x["close"]["workerStoppedAt"].is_null() {
                x["close"]["workerStoppedAt"] = at.into();
            }
        }
        Some("closed" | "replacing" | "failed-candidate") => {}
        _ => {
            if x["resume"]["phase"] == "claimed" {
                x["resume"]["phase"] = "ended-before-ack".into();
            }
            x["state"] = "stopped".into();
        }
    }
    save(&tx, &x)?;
    tx.commit()?;
    Ok(json!({"state":x["state"]}))
}

pub fn terminal(conn: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    let rid = req(a)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    if x["close"].is_null() || !authorized_run(&x, a)? {
        return bad(403, "Current retiring worker scope required");
    }
    if !shape(
        a,
        &[
            "closeId",
            "evidence",
            "generation",
            "requestId",
            "runId",
            "seatId",
            "slot",
            "worker",
        ],
    ) || !same_close(&x, a)
    {
        return bad(409, "Exact retired slot and generation required");
    }
    if x["run"]["worker"] != a["worker"] {
        return bad(403, "Wrong terminal worker");
    }
    let e = &a["evidence"];
    let prior_live = matches!(
        x["close"]["priorState"].as_str(),
        Some("waiting" | "starting" | "working")
    );
    if !shape(
        e,
        &["nativeStatus", "nativeWorker", "observedAt", "receiptId"],
    ) || e["nativeWorker"] != x["run"]["worker"]
        || !native_status(&e["nativeStatus"])
        || e["observedAt"].as_i64().is_none_or(|t| {
            t > at.saturating_add(5000)
                || (prior_live && x["close"]["requestedAt"].as_i64().is_some_and(|r| t < r))
        })
    {
        return bad(422, "A verified native terminal observation is required");
    }
    let evidence = json!({"nativeWorker":e["nativeWorker"],"nativeStatus":e["nativeStatus"],
      "observedAt":e["observedAt"],"receiptId":e["receiptId"]});
    let receipt = if e["receiptId"].is_null() {
        Value::Null
    } else {
        Value::from(text(&e["receiptId"], 96, "Invalid receiptId")?)
    };
    if receipt != x["close"]["ack"]["receiptId"] {
        return bad(
            409,
            "Terminal evidence disagrees with stored worker acknowledgement",
        );
    }
    if x["close"]["ack"].is_null()
        && x["close"]["workerStoppedAt"].is_null()
        && e["nativeStatus"] == "completed"
        && prior_live
    {
        return bad(409,"Active worker completed without acknowledging Close; reconcile its actual stopped disposition");
    }
    let old = &x["close"]["terminal"];
    if !old.is_null() {
        if old["requestId"] != rid || old["evidence"] != evidence {
            return bad(409, "Terminal evidence is immutable");
        }
        return Ok(with_duplicate(old, true));
    }
    if x["state"] != "closing" {
        return bad(409, "Seat is not closing");
    }
    let result = json!({"ok":true,"status":"replacing","close":fields(&x),"acknowledged":!x["close"]["ack"].is_null(),
      "requestId":rid,"evidence":evidence,"recordedAt":at});
    x["close"]["terminal"] = result.clone();
    x["state"] = "replacing".into();
    save(&tx, &x)?;
    tx.commit()?;
    Ok(with_duplicate(&result, false))
}

fn recovery_snapshot(tx: &Transaction<'_>, x: &Value) -> Result<Value> {
    let q = &x["pending"];
    let later: bool = tx.query_row(
        "SELECT EXISTS(
      SELECT 1 FROM messages m WHERE m.seat_id=?1 AND json_extract(m.payload,'$.role')='assistant'
       AND m.ordinal>(SELECT min(a.ordinal) FROM messages a WHERE a.seat_id=?1 AND
        json_extract(a.payload,'$.kind')='answer' AND json_extract(a.payload,'$.questionId')=?2)
    )",
        params![x["id"].as_str(), q["id"].as_str()],
        |r| r.get(0),
    )?;
    Ok(
        if q["status"] == "waiting"
            || (q["status"] == "answered" && q["pollAck"].is_null() && !later)
        {
            json!({"requestId":q["requestId"],"question":q["question"],"answerSaved":q["status"]=="answered"})
        } else {
            Value::Null
        },
    )
}
pub fn recover(conn: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    let rid = req(a)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    if x["source"] != "dot-worker" {
        return bad(409, "Not a native worker");
    }
    if !x["close"].is_null() || !same_generation(&x, a) || x["run"]["worker"] != a["worker"] {
        return bad(409, "Exact current non-closed worker required");
    }
    let e = &a["evidence"];
    if !shape(
        a,
        &[
            "evidence",
            "generation",
            "requestId",
            "runId",
            "seatId",
            "slot",
            "worker",
        ],
    ) || !shape(e, &["nativeStatus", "nativeWorker", "observedAt"])
    {
        return bad(422, "Actual prior native terminal observation required");
    }
    let signature = fingerprint(&json!([
        rid,
        e["nativeStatus"],
        e["nativeWorker"],
        e["observedAt"]
    ]))?;
    let old = &x["resume"];
    if old["requestId"] == rid {
        if old["oldRun"] != a["runId"] || old["signature"] != signature {
            return bad(409, "Recovery ID already used with different evidence");
        }
        return Ok(json!({"ok":true,"grant":old["grant"],"duplicate":true}));
    }
    if x["run"]["id"] != a["runId"] {
        return bad(403, "Current worker grant required");
    }
    if !matches!(
        x["state"].as_str(),
        Some("timed-out" | "stopped" | "disconnected")
    ) {
        return bad(409, "Never recover a live, recovering or closed worker");
    }
    if e["nativeWorker"] != x["run"]["worker"]
        || !native_status(&e["nativeStatus"])
        || e["observedAt"]
            .as_i64()
            .is_none_or(|t| t < at.saturating_sub(60000) || t > at.saturating_add(5000))
    {
        return bad(422, "Fresh actual native terminal observation required");
    }
    let snapshot = recovery_snapshot(&tx, &x)?;
    let run = new_id()?;
    let resume = new_id()?;
    let grant = json!({"seatId":x["id"],"runId":run,"grantId":new_id()?,"worker":x["run"]["worker"],
      "label":x["label"],"slot":x["slot"],"generation":x["generation"],"resumeId":resume,
      "expiresAt":at.saturating_add(RUN_MS),"recover":snapshot});
    x["resume"] = json!({"id":resume,"phase":"claimed","requestId":rid,"oldRun":x["run"]["id"],"newRun":run,
      "signature":signature,"claimedAt":at,"grant":grant});
    x["run"] = json!({"id":run,"worker":x["run"]["worker"],"expiresAt":at.saturating_add(RUN_MS),"durable":!snapshot.is_null()});
    x["state"] = "resuming".into();
    x["startBy"] = at.saturating_add(START_MS).into();
    save(&tx, &x)?;
    tx.commit()?;
    Ok(json!({"ok":true,"grant":grant,"duplicate":false}))
}

// Explicit owner replacement only. Keep the conversation ID and all of its
// tables; only the native worker generation/run changes. This is not Close.
pub fn renew(conn: &mut Connection, a: &Value, id: &Value, at: i64) -> Result<Value> {
    if !shape(
        a,
        &[
            "action",
            "seatId",
            "workerId",
            "previousWorkerId",
            "generation",
            "nativeStatus",
            "observedAt",
            "requestId",
            "checkpoint",
        ],
    ) {
        return bad(422, "Invalid renewal fields");
    }
    let rid = req(a)?;
    let checkpoint = text(&a["checkpoint"], 8192, "A bounded checkpoint is required")?;
    let worker = text(&a["workerId"], 240, "Invalid replacement worker")?;
    if !crate::hosts::valid_worker(worker) || a["workerId"] == a["previousWorkerId"]
    {
        return bad(422, "A distinct native worker ID is required");
    }
    let signature = fingerprint(a)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, id)?;
    if x["source"] != "dot-worker" || x["mode"] == "api" || !x["close"].is_null() {
        return bad(409, "Renew requires an open chat seat");
    }
    if x["resume"]["kind"] == "renew" && x["resume"]["requestId"] == rid {
        if x["resume"]["signature"] != signature || x["resume"]["newRun"] != x["run"]["id"] {
            return bad(409, "Renewal ID already used with different evidence");
        }
        return Ok(json!({"ok":true,"grant":x["resume"]["grant"],"duplicate":true}));
    }
    if x["generation"] != a["generation"]
        || x["run"]["worker"] != a["previousWorkerId"]
        || !matches!(
            x["state"].as_str(),
            Some("waiting" | "working" | "disconnected" | "timed-out" | "stopped")
        )
        || x["resume"]["phase"] == "claimed" && x["startBy"].as_i64().is_some_and(|d| d > at)
    {
        return bad(409, "Renewal does not match the current worker generation");
    }
    if !native_status(&a["nativeStatus"])
        || a["observedAt"]
            .as_i64()
            .is_none_or(|v| v < at.saturating_sub(60_000) || v > at.saturating_add(5_000))
    {
        return bad(422, "Fresh actual native terminal observation required");
    }
    let pool = crate::hosts::for_slot(&tx, x["slot"].as_i64().unwrap_or(0))?
        .ok_or(WorkerError::Reject(409, "Seat has no registered host"))?
        .domain;
    let collision: bool = tx.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM seats WHERE state!='closed' AND json_extract(payload,'$.run.worker')=?1
           AND COALESCE(json_extract(payload,'$.provider'), {})=?2
         UNION ALL SELECT 1 FROM provider_bindings WHERE domain=?2 AND worker=?1 AND seat IS NULL AND deadline>?3)",
         crate::hosts::sql_domain_of("slot")),
        params![worker,pool,at], |r| r.get(0))?;
    if collision {
        return bad(409, "Replacement worker is already assigned");
    }
    let generation = x["generation"]
        .as_i64()
        .and_then(|g| g.checked_add(1))
        .ok_or(WorkerError::Reject(409, "Invalid seat generation"))?;
    let recent = renewal_history(&tx, x["id"].as_str().expect("validated seat"), i64::MAX)?;
    let mut question = x["pending"].clone();
    let pending = if question["status"] == "waiting"
        || question["status"] == "answered"
            && question["pollAck"].is_null()
            && (question["polling"] == true || question["deliveredAt"].is_null())
    {
        // A terminal legacy waiter cannot compete with this run. Move only
        // its outstanding exact question to short polling, never its receipt.
        if question["polling"] != true {
            question["polling"] = true.into();
            let n = tx.execute(
                "UPDATE questions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                params![
                    serde_json::to_string(&question)?,
                    x["id"].as_str(),
                    question["id"].as_str()
                ],
            )?;
            if n != 1 {
                return bad(409, "Renewal lost its pending question");
            }
            x["pending"] = question.clone();
        }
        json!({"questionId":question["id"],"requestId":question["requestId"],
               "question":question["question"],"answerSaved":question["status"]=="answered"})
    } else {
        Value::Null
    };
    let resume = new_id()?;
    let run = new_id()?;
    let grant = json!({"seatId":x["id"],"slot":x["slot"],"generation":generation,"worker":worker,
        "runId":run,"resumeId":resume,"kind":"renew","checkpoint":checkpoint,"pending":pending,
        "history":recent,"previousWorker":x["run"]["worker"],"title":x["title"]});
    x["resume"] = json!({"kind":"renew","phase":"claimed","id":resume,"requestId":rid,
        "oldRun":x["run"]["id"],"newRun":run,"signature":signature,"grant":grant});
    x["run"] =
        json!({"id":run,"worker":worker,"durable":true,"expiresAt":at.saturating_add(RUN_MS)});
    x["generation"] = generation.into();
    x["startBy"] = at.saturating_add(START_MS).into();
    x["state"] = if x["pending"]["status"] == "waiting" {
        "waiting"
    } else {
        "working"
    }
    .into();
    save(&tx, &x)?;
    tx.execute(
        "UPDATE seats SET generation=?1 WHERE seat_id=?2",
        params![generation, id.as_str()],
    )?;
    tx.execute(
        "DELETE FROM provider_bindings WHERE alias=?1",
        [a["seatId"].as_str()],
    )?;
    tx.commit()?;
    Ok(json!({"ok":true,"grant":grant,"duplicate":false}))
}

fn renewal_history(tx: &Transaction<'_>, seat: &str, before: i64) -> Result<Value> {
    let mut stmt = tx.prepare("SELECT ordinal,payload FROM messages WHERE seat_id=?1 AND ordinal<?2 ORDER BY ordinal DESC LIMIT 21")?;
    let mut rows = stmt.query(params![seat, before])?;
    let mut messages = Vec::new();
    let mut cursor = None;
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let ordinal: i64 = row.get(0)?;
        let raw: String = row.get(1)?;
        if !messages.is_empty() && (messages.len() == 20 || bytes + raw.len() > 64_000) {
            break;
        }
        let m: Value = serde_json::from_str(&raw)?;
        messages.push(
            json!({"role":m["role"],"kind":m["kind"],"text":m["text"],"at":m["at"],
            "questionId":m["questionId"]}),
        );
        bytes += raw.len();
        cursor = Some(ordinal);
    }
    messages.reverse();
    Ok(json!({"messages":messages,"before":cursor.filter(|v|*v>0)}))
}

pub fn tool_control(
    conn: &mut Connection,
    name: &Value,
    a: &Value,
    at: i64,
) -> Result<Option<Value>> {
    let rid = req(a)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    if !authorized_run(&x, a)? {
        return bad(403, "Active seat lease required");
    }
    let is_report = name == "dot.report";
    let result = if is_report && !a["closeAck"].is_null() {
        let v = &a["closeAck"];
        if !shape(a, &["closeAck", "requestId", "runId", "seatId"])
            || !shape(v, &["closeId", "generation", "quiescent", "slot"])
            || !same_close(&x, v)
            || v["quiescent"] != true
        {
            return bad(
                409,
                "Exact current close tuple and quiescent confirmation required",
            );
        }
        if !x["close"]["ack"].is_null() {
            if x["close"]["ack"]["requestId"] != rid {
                return bad(409, "Close already acknowledged");
            }
            return Ok(Some(with_duplicate(&x["close"]["ack"], true)));
        }
        if x["state"] != "closing"
            || !x["close"]["terminal"].is_null()
            || !x["close"]["workerStoppedAt"].is_null()
            || matches!(
                x["close"]["priorState"].as_str(),
                Some("stopped" | "timed-out")
            )
        {
            return bad(409, "Only a live closing worker can acknowledge");
        }
        let receipt = json!({"ok":true,"action":"dot.report","status":"close-ack","close":fields(&x),
          "requestId":rid,"receiptId":new_id()?,"recordedAt":at});
        x["close"]["ack"] = receipt.clone();
        with_duplicate(&receipt, false)
    } else if is_report && !a["ready"].is_null() {
        let v = &a["ready"];
        if !shape(a, &["ready", "requestId", "runId", "seatId"])
            || !shape(
                v,
                &[
                    "closeId",
                    "generation",
                    "replaceSeatId",
                    "replacesGeneration",
                    "slot",
                    "worker",
                ],
            )
        {
            return bad(
                409,
                "Replacement must report its exact assigned identity and next generation",
            );
        }
        let mut retired = get(&tx, &x["replacementOf"])?;
        if retired["id"] != v["replaceSeatId"]
            || retired["close"]["id"] != v["closeId"]
            || !same_generation(&x, v)
            || retired["generation"] != v["replacesGeneration"]
            || x["run"]["worker"] != v["worker"]
        {
            return bad(
                409,
                "Replacement must report its exact assigned identity and next generation",
            );
        }
        if !x["readyReceipt"].is_null() {
            if x["readyReceipt"]["requestId"] != rid {
                return bad(409, "Replacement already reported ready");
            }
            return Ok(Some(with_duplicate(&x["readyReceipt"], true)));
        }
        if x["state"] != "candidate"
            || x["startBy"].as_i64().is_some_and(|t| t <= at)
            || crate::worker::expired(&x, at)
            || retired["state"] != "replacing"
            || retired["candidateSeat"] != x["id"]
            || retired["close"]["terminal"].is_null()
        {
            return bad(409, "Replacement attempt is no longer current");
        }
        retired["state"] = "closed".into();
        retired["closedAt"] = at.into();
        retired["replacementSeat"] = x["id"].clone();
        remove(&mut retired, "candidateSeat");
        save(&tx, &retired)?;
        x["state"] = "working".into();
        let receipt = json!({"ok":true,"action":"dot.report","status":"ready","slot":x["slot"],"generation":x["generation"],
          "seatId":x["id"],"worker":x["run"]["worker"],"replaceSeatId":retired["id"],"replacesGeneration":retired["generation"],
          "closeId":retired["close"]["id"],"requestId":rid,"receiptId":new_id()?,"recordedAt":at});
        x["readyReceipt"] = receipt.clone();
        with_duplicate(&receipt, false)
    } else if x["state"] == "closing"
        && x["close"]["ack"].is_null()
        && (is_report || name == "dot.ask-questions")
    {
        return Ok(Some(closing(&x, name)));
    } else if is_report && !a["resumeAck"].is_null() {
        let t = &x["resume"];
        let v = &a["resumeAck"];
        if t.is_null()
            || !x["close"].is_null()
            || !shape(a, &["requestId", "resumeAck", "runId", "seatId"])
            || !shape(v, &["generation", "resumeId", "slot", "worker"])
            || !same_generation(&x, v)
            || v["resumeId"] != t["id"]
            || v["worker"] != x["run"]["worker"]
            || t["newRun"] != x["run"]["id"]
        {
            return bad(
                409,
                "Exact claimed same-worker resume acknowledgment required",
            );
        }
        if !t["receipt"].is_null() {
            if t["receipt"]["requestId"] != rid {
                return bad(409, "Resume already acknowledged");
            }
            return Ok(Some(with_duplicate(&t["receipt"], true)));
        }
        if t["phase"] != "claimed"
            || (t["kind"] != "renew" && x["state"] != "resuming")
            || x["startBy"].as_i64().is_none_or(|d| d <= at)
        {
            return bad(409, "Resume claim is no longer current");
        }
        let receipt = json!({"ok":true,"action":"dot.report","status":"resumed","seatId":x["id"],"slot":x["slot"],
          "generation":x["generation"],"resumeId":t["id"],"worker":x["run"]["worker"],"requestId":rid,
          "receiptId":new_id()?,"recordedAt":at});
        let is_renewal = t["kind"] == "renew";
        x["resume"]["phase"] = "acknowledged".into();
        if !is_renewal {
            x["state"] = "working".into();
        }
        x["resume"]["receipt"] = receipt.clone();
        with_duplicate(&receipt, false)
    } else if x["resume"]["kind"] == "renew" && x["resume"]["phase"] == "claimed" {
        return bad(
            409,
            "Acknowledge renewal before receiving inputs or reporting",
        );
    } else if name == "dot.ask-questions" && a["action"] == "history" {
        if x["resume"]["kind"] != "renew"
            || x["mode"] == "api"
            || !x["close"].is_null()
            || !shape(a, &["seatId", "runId", "requestId", "action", "before"])
        {
            return bad(409, "Active renewed chat required");
        }
        let before = a["before"]
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or(WorkerError::Reject(422, "Invalid history cursor"))?;
        let seat = field_id(&a["seatId"], "Invalid seatId")?;
        return Ok(Some(renewal_history(&tx, seat, before)?));
    } else {
        return Ok(None);
    };
    save(&tx, &x)?;
    tx.commit()?;
    Ok(Some(result))
}

pub fn intents(conn: &Connection) -> Result<Value> {
    let rows = json_rows(
        conn,
        "SELECT payload FROM seats WHERE state IN ('closing','replacing') ORDER BY ordinal",
        None,
    )?;
    Ok(json!(rows.iter().filter(|x|!x["close"].is_null()).map(|x|
        json!({"state":x["state"],"close":fields(x),"worker":x["run"]["worker"],"acknowledged":!x["close"]["ack"].is_null(),
            "receiptId":x["close"]["ack"]["receiptId"],"candidate":!x["candidateSeat"].is_null()})).collect::<Vec<_>>()))
}

/// Delete only the explicitly confirmed, exact archived chat. The caller
/// removes the returned attachment paths through the private upload manager
/// after the SQLite transaction commits.
pub fn delete_archive(conn: &mut Connection, a: &Value, at: i64) -> Result<(Value, Vec<Value>)> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut x = get(&tx, &a["seatId"])?;
    // A seat whose worker is confirmed gone and that has no replacement in
    // flight is retired here instead of waiting forever in `replacing`.
    let retire = x["state"] == "replacing"
        && !x["close"]["terminal"].is_null()
        && x["candidateSeat"].is_null();
    let active = x["source"] == "dot-worker"
        && !retire
        && !matches!(
            x["state"].as_str(),
            Some("closed" | "candidate" | "failed-candidate")
        );
    if active
        || matches!(x["state"].as_str(), Some("candidate" | "failed-candidate"))
        || !shape(a, &["confirmed", "generation", "seatId", "slot"])
        || !same_generation(&x, a)
        || a["confirmed"] != true
    {
        return bad(409, "Confirm deletion of the exact archived chat");
    }
    if !x["archiveDeletedAt"].is_null() {
        return Ok((json!({"ok":true,"deleted":true,"duplicate":true}), vec![]));
    }
    if x["pending"]["status"] == "waiting" {
        return bad(409, "Only a settled archived chat may be deleted");
    }
    let id = x["id"]
        .as_str()
        .ok_or(WorkerError::Reject(500, "Invalid seat record"))?;
    let mut files = std::collections::BTreeMap::<String, Value>::new();
    let mut collect = |v: &Value| {
        for file in v.as_array().into_iter().flatten() {
            if let Some(path) = file["localPath"].as_str() {
                files.insert(path.into(), file.clone());
            }
        }
    };
    for table in ["messages", "questions", "directions", "reports"] {
        if table != "reports" {
            for row in json_rows(
                &tx,
                &format!("SELECT payload FROM {table} WHERE seat_id=?1"),
                Some(id),
            )? {
                if table != "questions" {
                    collect(&row["files"]);
                } else {
                    collect(&row["result"]["files"]);
                    for steer in row["steerBatch"].as_array().into_iter().flatten() {
                        collect(&steer["files"]);
                    }
                }
            }
        }
        tx.execute(&format!("DELETE FROM {table} WHERE seat_id=?1"), [id])?;
    }
    collect(&x["pending"]["result"]["files"]);
    x["pending"] = Value::Null;
    remove(&mut x, "title");
    x["archiveDeletedAt"] = at.into();
    if retire {
        x["state"] = "closed".into();
        x["closedAt"] = at.into();
    }
    tx.execute(
        "UPDATE seats SET payload=?1,array_flags=15 WHERE seat_id=?2",
        params![serde_json::to_string(&x)?, x["id"].as_str()],
    )?;
    tx.commit()?;
    Ok((
        json!({"ok":true,"deleted":true,"duplicate":false}),
        files.into_values().collect(),
    ))
}
