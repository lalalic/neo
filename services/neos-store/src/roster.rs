//! Provider-scoped first calls. The owner signs in through the existing local
//! boundary; a worker receives only its slot's bootstrap proof and run lease.
use crate::{
    hosts::{self, Host, MAX_SLOTS as MAX},
    json_rows,
    worker::{self, new_id, WorkerError},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
type Result<T> = std::result::Result<T, WorkerError>;
const HOLD_MS: i64 = 600_000;
fn reject<T>(code: u16, msg: &'static str) -> Result<T> {
    Err(WorkerError::Reject(code, msg))
}
pub fn setup(db: &Connection) -> Result<()> {
    db.execute_batch(
        "
     CREATE TABLE IF NOT EXISTS provider_targets(
       domain TEXT PRIMARY KEY, target INTEGER NOT NULL CHECK(target BETWEEN 1 AND 40)
     ) STRICT;
     CREATE TABLE IF NOT EXISTS provider_bindings(
       alias TEXT PRIMARY KEY, domain TEXT NOT NULL, slot INTEGER NOT NULL UNIQUE,
       generation INTEGER NOT NULL, worker TEXT NOT NULL, digest TEXT NOT NULL,
       deadline INTEGER NOT NULL, predecessor TEXT, seat TEXT REFERENCES seats(seat_id),
       run TEXT, request_digest TEXT, receipt TEXT, UNIQUE(domain,worker)
     ) STRICT;
     CREATE TABLE IF NOT EXISTS seat_checkin(
       seat TEXT PRIMARY KEY REFERENCES seats(seat_id) ON DELETE CASCADE,
       run TEXT NOT NULL, at INTEGER NOT NULL
     ) STRICT;",
    )?;
    hosts::setup(db)?;
    Ok(())
}
/// Whether a worker seat ID is a public `host.N` slot name rather than an
/// opaque seat ID. The host itself is resolved against the registry later.
pub fn is_alias(s: &str) -> bool {
    hosts::split_alias(s).is_some()
}
fn seat_host(db: &Connection, key: &str) -> Result<(Host, i64)> {
    hosts::resolve(db, key)?.ok_or(WorkerError::Reject(422, "Invalid provider seat"))
}
fn hex(v: &Value, n: usize) -> Option<&str> {
    v.as_str().filter(|s| {
        s.len() == n
            && s.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}
fn sha(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}
fn target(db: &Connection, provider: &str) -> Result<i64> {
    Ok(db
        .query_row(
            "SELECT target FROM provider_targets WHERE domain=?1",
            [provider],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(hosts::DEFAULT_TARGET))
}
fn shape(a: &Value, required: &[&str], optional: &[&str]) -> bool {
    a.as_object().is_some_and(|a| {
        required.iter().all(|k| a.contains_key(*k))
            && a.keys()
                .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
    })
}
fn seat_rows(db: &Connection) -> Result<Vec<Value>> {
    Ok(json_rows(db,"SELECT payload FROM seats WHERE source='dot-worker' ORDER BY slot,generation DESC,ordinal DESC",None)?)
}
fn slot_alias(db: &Connection, s: &Value) -> Result<Option<String>> {
    if let Some(a) = s["seatAlias"].as_str() {
        return Ok(Some(a.into()));
    }
    // Seats saved before hosts were named belong to whichever host owns their band.
    let Some(slot) = s["slot"].as_i64() else {
        return Ok(None);
    };
    Ok(hosts::for_slot(db, slot)?.map(|h| h.alias(h.number(slot))))
}
fn list(db: &Connection, a: &Value, at: i64) -> Result<Value> {
    if !shape(a, &["action"], &["provider"]) {
        return reject(422, "Invalid roster query");
    }
    let provider = a["provider"].as_str();
    if a.get("provider").is_some() && !provider.is_some_and(hosts::valid_name) {
        return reject(422, "Invalid host name");
    }
    let mut seats = std::collections::BTreeMap::new();
    for s in seat_rows(db)? {
        let Some(key) = slot_alias(db, &s)? else {
            continue;
        };
        let (d, _) =
            hosts::split_alias(&key).ok_or(WorkerError::Reject(500, "Invalid saved slot"))?;
        if provider.is_some_and(|p| p != d) || seats.contains_key(&key) {
            continue;
        }
        let last: Option<i64> = db
            .query_row(
                "SELECT at FROM seat_checkin WHERE seat=?1 AND run=?2",
                params![s["id"].as_str(), s["run"]["id"].as_str()],
                |r| r.get(0),
            )
            .optional()?;
        let at_seen = last.or(s["api"]["heartbeat"].as_i64().filter(|t| *t > 0));
        seats.insert(key.clone(),json!({"seatId":key,"provider":d,"workerId":s["run"]["worker"],"generation":s["generation"],
            "state":s["state"],"mode":s["mode"].as_str().unwrap_or("chat"),"lastContact":at_seen,
            "contactFresh":at_seen.is_some_and(|t|at-t<=45_000)}));
    }
    let mut q=db.prepare("SELECT alias,domain,worker,generation FROM provider_bindings WHERE seat IS NULL AND deadline>?1")?;
    for row in q.query_map([at], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })? {
        let (key, d, worker, generation) = row?;
        if provider.is_some_and(|p| p != d) {
            continue;
        }
        seats.insert(key.clone(),json!({"seatId":key,"provider":d,"workerId":worker,"generation":generation,"state":"registration_pending",
            "lastContact":null,"contactFresh":false}));
    }
    let mut targets = serde_json::Map::new();
    let mut model_api = serde_json::Map::new();
    for h in hosts::all(db)? {
        if provider.is_none_or(|d| d == h.domain) {
            targets.insert(h.domain.clone(), json!(target(db, &h.domain)?));
            model_api.insert(h.domain, json!(h.model_api));
        }
    }
    if let Some(p) = provider.filter(|p| !targets.contains_key(*p)) {
        targets.insert(p.into(), json!(target(db, p)?));
        model_api.insert(p.into(), json!(false));
    }
    Ok(
        json!({"ok":true,"targets":targets,"modelApi":model_api,"maxSlotCount":MAX,
        "unownedLegacySeats":hosts::unowned_legacy(db)?,"seats":seats.values().collect::<Vec<_>>()}),
    )
}
fn lifecycle_action(db: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    if !shape(
        a,
        &[
            "action",
            "seatId",
            "workerId",
            "generation",
            "nativeStatus",
            "observedAt",
            "requestId",
        ],
        &[],
    ) {
        return reject(
            422,
            "Provide exact provider, worker, generation and native observation",
        );
    }
    let (_, slot) = seat_host(db, a["seatId"].as_str().unwrap_or(""))?;
    let s = seat_rows(db)?
        .into_iter()
        .find(|s| s["slot"] == slot)
        .ok_or(WorkerError::Reject(404, "Seat not found"))?;
    if s["generation"] != a["generation"] || s["run"]["worker"] != a["workerId"] {
        return reject(409, "Native observation does not match the current seat");
    }
    if a["observedAt"]
        .as_i64()
        .is_none_or(|v| v < at - 60000 || v > at + 5000)
    {
        return reject(422, "Fresh native observation required");
    }
    let run = if a["action"] == "recover" && s["resume"]["requestId"] == a["requestId"] {
        &s["resume"]["oldRun"]
    } else {
        &s["run"]["id"]
    };
    let mut body = json!({"seatId":s["id"],"runId":run,"worker":a["workerId"],"slot":slot,"generation":a["generation"],
        "requestId":a["requestId"],"evidence":{"nativeStatus":a["nativeStatus"],"nativeWorker":a["workerId"],"observedAt":a["observedAt"]}});
    if a["action"] == "recover" {
        crate::lifecycle::recover(db, &body, at)
    } else {
        body["closeId"] = s["close"]["id"].clone();
        body["evidence"]["receiptId"] = s["close"]["ack"]["receiptId"].clone();
        let out = crate::lifecycle::terminal(db, &body, at)?;
        Ok(
            json!({"ok":true,"seatId":a["seatId"],"generation":a["generation"],"status":out["status"],"duplicate":out["duplicate"]}),
        )
    }
}
pub fn operator(db: &mut Connection, a: &Value, at: i64) -> Result<Value> {
    match a["action"].as_str() {
        Some("list") => return list(db, a, at),
        Some("recover" | "confirm-close") => return lifecycle_action(db, a, at),
        Some("renew") => {
            let (_, slot) = seat_host(db, a["seatId"].as_str().unwrap_or(""))?;
            let row = seat_rows(db)?
                .into_iter()
                .find(|s| s["slot"] == slot)
                .ok_or(WorkerError::Reject(404, "Seat not found"))?;
            return crate::lifecycle::renew(db, a, &row["id"], at);
        }
        Some("target") => {
            if !shape(a, &["action", "provider", "count"], &[]) {
                return reject(422, "Invalid target fields");
            }
            let d = a["provider"]
                .as_str()
                .filter(|d| hosts::valid_name(d))
                .ok_or(WorkerError::Reject(422, "Invalid host name"))?;
            hosts::register(db, d, false)?.ok_or(WorkerError::Reject(409, "No free host band"))?;
            let count = a["count"]
                .as_i64()
                .filter(|n| (1..=MAX).contains(n))
                .ok_or(WorkerError::Reject(422, "Unsupported seat count"))?;
            db.execute("INSERT INTO provider_targets VALUES(?1,?2) ON CONFLICT(domain) DO UPDATE SET target=excluded.target WHERE target!=excluded.target",params![d,count])?;
            return Ok(json!({"ok":true,"provider":d,"target":count}));
        }
        Some("host") => {
            if !shape(a, &["action", "provider"], &["modelApi", "adoptLegacy"])
                || a.get("modelApi").is_some_and(|v| !v.is_boolean())
                || a.get("adoptLegacy").is_some_and(|v| !v.is_boolean())
            {
                return reject(422, "Invalid host fields");
            }
            let d = a["provider"]
                .as_str()
                .filter(|d| hosts::valid_name(d))
                .ok_or(WorkerError::Reject(422, "Invalid host name"))?;
            let adopt = a["adoptLegacy"] == true;
            let h = hosts::register(db, d, adopt)?.ok_or(WorkerError::Reject(
                409,
                if adopt {
                    "No unowned legacy seats for this host to adopt"
                } else {
                    "No free host band"
                },
            ))?;
            if let Some(on) = a["modelApi"].as_bool() {
                hosts::set_model_api(db, d, on)?;
            }
            let h = hosts::get(db, d)?.unwrap_or(h);
            return Ok(
                json!({"ok":true,"provider":h.domain,"modelApi":h.model_api,"legacy":h.band==0}),
            );
        }
        Some("bind") => {}
        _ => return reject(422, "Unknown roster command"),
    }
    if !shape(
        a,
        &["action", "seatId", "workerId", "proofDigest"],
        &["replaceGeneration"],
    ) {
        return reject(422, "Invalid binding fields");
    }
    let key = a["seatId"].as_str().unwrap_or("");
    let (d, _) =
        hosts::split_alias(key).ok_or(WorkerError::Reject(422, "Invalid provider seat"))?;
    let worker = a["workerId"]
        .as_str()
        .filter(|x| hosts::valid_worker(x))
        .ok_or(WorkerError::Reject(422, "Invalid native worker ID"))?;
    let digest = hex(&a["proofDigest"], 64)
        .ok_or(WorkerError::Reject(422, "Invalid assignment proof digest"))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let host =
        hosts::register(&tx, d, false)?.ok_or(WorkerError::Reject(409, "No free host band"))?;
    let slot = host.slot(hosts::split_alias(key).map_or(0, |(_, n)| n));
    let old: Option<(String, String, i64, i64, Option<String>)> = tx
        .query_row(
            "SELECT worker,digest,generation,deadline,seat FROM provider_bindings WHERE alias=?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let row = seat_rows(&tx)?.into_iter().find(|s| s["slot"] == slot);
    if let Some((wid, hash, gen, deadline, seat)) = &old {
        let current = row
            .as_ref()
            .is_some_and(|x| seat.as_deref() == x["id"].as_str() && x["close"].is_null());
        if wid == worker && hash == digest && (current || seat.is_none() && *deadline > at) {
            return Ok(json!({"ok":true,"duplicate":true,"seatId":key,"generation":gen}));
        }
        if seat.is_none() && *deadline > at {
            return reject(409, "Seat already has a pending binding");
        }
    }
    let reused: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM provider_bindings WHERE digest=?1)",
        [digest],
        |r| r.get(0),
    )?;
    if reused {
        return reject(409, "Use a fresh private proof for a distinct binding");
    }
    let capacity = target(&tx, d)?;
    if host.number(slot) > capacity {
        return reject(409, "Seat exceeds provider target");
    }
    let (generation, predecessor) = match row {
        None => (1, None),
        Some(x)
            if a["replaceGeneration"] == x["generation"]
                && matches!(x["state"].as_str(), Some("closed" | "replacing"))
                && !x["close"]["terminal"].is_null()
                && x["candidateSeat"].is_null() =>
        {
            (
                x["generation"].as_i64().unwrap_or(0).saturating_add(1),
                x["id"].as_str().map(ToOwned::to_owned),
            )
        }
        _ => return reject(409, "Seat already has a worker; use its explicit lifecycle"),
    };
    let collision:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM provider_bindings WHERE domain=?1 AND worker=?2 AND alias!=?3 AND (seat IS NOT NULL OR deadline>?4))",
        params![d,worker,key,at],|r|r.get(0))?;
    let mut taken = false;
    for s in seat_rows(&tx)? {
        if s["run"]["worker"] == worker
            && s["state"] != "closed"
            && slot_alias(&tx, &s)?.is_some_and(|other| other.starts_with(&format!("{d}.")))
        {
            taken = true;
        }
    }
    if collision || taken {
        return reject(409, "Worker is assigned to another seat");
    }
    tx.execute(
        "DELETE FROM provider_bindings WHERE seat IS NULL AND deadline<=?1",
        [at],
    )?;
    tx.execute("INSERT INTO provider_bindings VALUES(?1,?2,?3,?4,?5,?6,?7,?8,NULL,NULL,NULL,NULL)
      ON CONFLICT(alias) DO UPDATE SET generation=excluded.generation,worker=excluded.worker,digest=excluded.digest,deadline=excluded.deadline,
      predecessor=excluded.predecessor,seat=NULL,run=NULL,request_digest=NULL,receipt=NULL",
      params![key,d,slot,generation,worker,digest,at+HOLD_MS,predecessor])?;
    tx.commit()?;
    Ok(json!({"ok":true,"seatId":key,"generation":generation,"state":"registration_pending"}))
}
#[allow(clippy::type_complexity)]
pub fn first(db: &mut Connection, name: &Value, a: &Value, at: i64) -> Result<Value> {
    let key = a["seatId"].as_str().unwrap_or("");
    if !is_alias(key) {
        return reject(422, "Invalid provider seat");
    }
    if !(name == "dot.report"
        && shape(
            a,
            &["seatId", "requestId"],
            &["bindingProof", "text", "title"],
        )
        || name == "dot.ask-questions"
            && a["action"] == "open"
            && shape(
                a,
                &["seatId", "requestId", "action", "question"],
                &["bindingProof"],
            ))
    {
        return reject(
            422,
            "The first call must be a report or nonblocking question open",
        );
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // A host is registered when its launcher binds the first seat; until then
    // the worker simply waits for that binding.
    let Some((host, slot)) = hosts::resolve(&tx, key)? else {
        return Ok(json!({"ok":false,"status":"registration_pending","retryAfterMs":3000}));
    };
    let provider = host.domain.as_str();
    let row:Option<(String,String,i64,i64,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>)>=tx.query_row(
        "SELECT worker,digest,generation,deadline,predecessor,seat,run,request_digest,receipt FROM provider_bindings WHERE alias=?1",[key],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?))).optional()?;
    let Some((
        worker,
        digest,
        generation,
        deadline,
        predecessor,
        old_seat,
        old_run,
        old_fp,
        receipt,
    )) = row
    else {
        return Ok(json!({"ok":false,"status":"registration_pending","retryAfterMs":3000}));
    };
    if !hex(&a["bindingProof"], 48).is_some_and(|secret| {
        bool::from(sha(secret.as_bytes()).as_bytes().ct_eq(digest.as_bytes()))
    }) {
        return reject(403, "Current assignment proof required");
    }
    let fp = sha(&serde_json::to_vec(&json!([
        name,
        a["requestId"],
        a["action"],
        a["question"],
        a["text"],
        a["title"]
    ]))?);
    if let (Some(seat), Some(run), Some(original), Some(receipt)) =
        (old_seat, old_run, old_fp, receipt)
    {
        let active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM seats WHERE seat_id=?1 AND run_id=?2 AND generation=?3
            AND state IN ('working','waiting','disconnected'))",
            params![seat, run, generation],
            |r| r.get(0),
        )?;
        if !active || fp != original {
            return reject(409, "First call conflicts with the current assignment");
        }
        return Ok(serde_json::from_str(&receipt)?);
    }
    if deadline <= at {
        return reject(409, "Binding expired; ask the launcher to reconcile");
    }
    let collision:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM seats WHERE slot=?1 AND state!='closed' AND (?2 IS NULL OR seat_id!=?2))",
        params![slot,predecessor],|r|r.get(0))?;
    if collision {
        return reject(409, "Seat changed before first call");
    }
    if let Some(old) = predecessor {
        let changed=tx.execute("UPDATE seats SET state='closed', payload=json_set(payload,'$.state','closed','$.closedAt',?1)
            WHERE seat_id=?2 AND state IN ('closed','replacing') AND json_extract(payload,'$.close.terminal') IS NOT NULL
            AND json_extract(payload,'$.candidateSeat') IS NULL",params![at,old])?;
        if changed != 1 {
            return reject(409, "Replacement lost its terminal predecessor");
        }
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM seats WHERE json_extract(payload,'$.archiveDeletedAt') IS NULL",
        [],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return reject(507, "Archived seat limit reached");
    }
    let seat = new_id()?;
    let run = new_id()?;
    let payload = json!({"id":seat,"label":key,"seatAlias":key,"provider":provider,"source":"dot-worker","state":"starting",
        "slot":slot,"generation":generation,"pending":null,"run":{"id":run,"worker":worker,"expiresAt":at+HOLD_MS,"durable":true}});
    tx.execute("INSERT INTO seats SELECT ?1,COALESCE(MAX(ordinal)+1,0),'dot-worker',?2,?3,'starting',NULL,?4,11,?5 FROM seats",
        params![seat,slot,generation,run,serde_json::to_string(&payload)?])?;
    let mut args = a.clone();
    args.as_object_mut()
        .expect("validated first call")
        .remove("bindingProof");
    args["seatId"] = json!(seat);
    args["runId"] = json!(run);
    let mut out = if name == "dot.report" {
        worker::report_in(&tx, &args, at)?
    } else {
        worker::open_question_in(&tx, &args, at)?
    };
    out["runId"] = json!(run);
    out["seatAlias"] = json!(key);
    tx.execute(
        "UPDATE provider_bindings SET seat=?1,run=?2,request_digest=?3,receipt=?4 WHERE alias=?5",
        params![seat, run, fp, serde_json::to_string(&out)?, key],
    )?;
    checkin(&tx, &args, at)?;
    tx.commit()?;
    Ok(out)
}
pub fn checkin(db: &Connection, args: &Value, at: i64) -> Result<()> {
    let (Some(seat), Some(run)) = (hex(&args["seatId"], 48), hex(&args["runId"], 48)) else {
        return Ok(());
    };
    db.execute("INSERT INTO seat_checkin SELECT ?1,?2,?3 FROM seats WHERE seat_id=?1 AND run_id=?2
      ON CONFLICT(seat) DO UPDATE SET run=excluded.run,at=excluded.at WHERE run!=excluded.run OR at+5000<=excluded.at",params![seat,run,at])?;
    Ok(())
}
