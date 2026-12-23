//! Owner/mobile projections. Does not provide an authentication boundary.
use crate::{json_rows, worker::WorkerError};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
type Result<T> = std::result::Result<T, WorkerError>;

fn active(x: &Value) -> bool {
    x["source"] == "dot-worker"
        && !matches!(
            x["state"].as_str(),
            Some("closed" | "candidate" | "failed-candidate")
        )
}
/// Every public seat number fits under this, across all host bands.
const MAX_MOBILE_SLOT: i64 = 99_999;
fn mobile_slot(x: &Value) -> bool {
    x["slot"]
        .as_i64()
        .is_some_and(|n| (1..=MAX_MOBILE_SLOT).contains(&n))
}
fn visible_agent(x: &Value) -> Value {
    json!({"id":x["id"],"slot":x["slot"],"generation":x["generation"],
    "title":x.get("title").filter(|v|!v.is_null()).unwrap_or(&x["label"]),"state":x["state"],
    "mode":if x["mode"]=="api" {"api"} else {"chat"}})
}
pub fn mobile_agents(conn: &Connection) -> Result<Value> {
    let rows = json_rows(
        conn,
        "SELECT payload FROM seats WHERE source='dot-worker' ORDER BY slot,ordinal",
        None,
    )?;
    Ok(
        json!({"agents": rows.iter().filter(|x|active(x)&&mobile_slot(x)).map(visible_agent).collect::<Vec<_>>() }),
    )
}
fn not_null(v: &Value) -> bool {
    !v.is_null()
}
fn owner_progress(conn: &Connection, id: &str, x: &Value) -> Result<Value> {
    let item:Option<(i64,String)>=conn.query_row(
        "SELECT ordinal,payload FROM messages WHERE seat_id=?1 AND json_extract(payload,'$.role')='user' ORDER BY ordinal DESC LIMIT 1",
        [id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((ordinal, raw)) = item else {
        return Ok(Value::Null);
    };
    let msg: Value = serde_json::from_str(&raw)?;
    fn by_id(conn: &Connection, sql: &str, seat: &str, id: Option<&str>) -> Result<Value> {
        let Some(id) = id else { return Ok(Value::Null) };
        let raw = conn
            .query_row::<String, _, _>(sql, params![seat, id], |r| r.get(0))
            .optional()?;
        raw.map(|s| serde_json::from_str(&s).map_err(Into::into))
            .unwrap_or(Ok(Value::Null))
    }
    let q = by_id(
        conn,
        "SELECT payload FROM questions WHERE seat_id=?1 AND id=?2",
        id,
        msg["questionId"].as_str(),
    )?;
    let steer = by_id(
        conn,
        "SELECT payload FROM directions WHERE seat_id=?1 AND id=?2",
        id,
        msg["steerId"].as_str(),
    )?;
    if q.is_null() && steer.is_null() {
        return Ok(Value::Null);
    }
    let got = not_null(&steer["ack"])
        || not_null(&q["pollAck"])
        || (q["polling"] != true && not_null(&q["deliveredAt"]));
    let delivered = not_null(&q["steerBatch"])
        || not_null(&steer["deliveredAt"])
        || not_null(&q["deliveredAt"]);
    if got&&conn.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE seat_id=?1 AND ordinal>?2 AND json_extract(payload,'$.role')='assistant')",
        params![id,ordinal],|r|r.get::<_,bool>(0))?{return Ok(Value::Null);}
    if matches!(
        x["state"].as_str(),
        Some("starting" | "resuming" | "disconnected" | "stopped" | "timed-out")
    ) {
        return Ok("offline".into());
    }
    Ok(if got && x["state"] == "working" {
        "working"
    } else if got || delivered {
        "delivered"
    } else {
        "queued"
    }
    .into())
}

// json_type returns the string 'null' for an explicit JSON null. Production's
// JS truth check treats missing and explicit null as unacknowledged.
const VISIBLE: &str = "FROM messages AS m WHERE m.seat_id=?1 AND NOT EXISTS(
    SELECT 1 FROM directions AS d WHERE d.seat_id=m.seat_id
     AND d.id=json_extract(m.payload,'$.steerId') AND json_extract(d.payload,'$.ack') IS NULL
)";

pub fn mobile_thread(conn: &Connection, a: &Value) -> Result<Value> {
    let exact = a.as_object().is_some_and(|v| {
        v.len() == 3
            && ["seatId", "slot", "generation"]
                .iter()
                .all(|k| v.contains_key(*k))
    });
    if !exact {
        return Err(WorkerError::Reject(422, "Expected exact Dots seat tuple"));
    }
    let Some(id) = a["seatId"].as_str().filter(|s| {
        s.len() == 48
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) else {
        return Err(WorkerError::Reject(422, "Invalid seatId"));
    };
    let raw = conn
        .query_row::<String, _, _>("SELECT payload FROM seats WHERE seat_id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(WorkerError::Reject(404, "Seat not found"))?;
    let x: Value = serde_json::from_str(&raw)?;
    if !active(&x)
        || !mobile_slot(&x)
        || x["slot"] != a["slot"]
        || x["generation"] != a["generation"]
    {
        return Err(WorkerError::Reject(
            409,
            "Dots seat changed; choose it again",
        ));
    }
    // A seat in model API mode is listed and readable, but chat input is off
    // until the owner switches it back, exactly as on the Neos page.
    let is_api = x["mode"] == "api";
    let pending = if !is_api && x["pending"]["status"] == "waiting" {
        json!({"id":x["pending"]["id"],"question":x["pending"]["question"]})
    } else {
        Value::Null
    };
    let rows = json_rows(
        conn,
        &format!("SELECT m.payload {VISIBLE} ORDER BY m.ordinal DESC LIMIT 61"),
        Some(id),
    )?;
    let available = rows.len();
    let mut messages = Vec::new();
    let mut bytes = 0;
    for row in rows.into_iter().take(60) {
        let mut m = serde_json::Map::new();
        for field in ["id", "role", "kind", "text", "at"] {
            if let Some(v) = row.get(field) {
                m.insert(field.into(), v.clone());
            }
        }
        let mut item = Value::Object(m);
        let size = serde_json::to_vec(&item)?.len() + 1;
        if bytes + size > 52000 {
            if messages.is_empty() {
                let clipped = item["text"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(6500)
                    .collect::<String>()
                    + "…";
                item["text"] = clipped.into();
                messages.push(item);
            }
            break;
        }
        messages.push(item);
        bytes += size;
    }
    messages.reverse();
    let can_steer = !is_api
        && x["close"].is_null()
        && x["pending"]["status"] != "waiting"
        && (x["state"] == "working"
            || (x["state"] == "waiting" && x["pending"]["status"] == "answered"));
    let progress = if is_api {
        Value::Null
    } else {
        owner_progress(conn, id, &x)?
    };
    Ok(
        json!({"agent":visible_agent(&x),"pending":pending,"canSteer":can_steer,"ownerProgress":progress,
        "hasOlder":messages.len()<available,"messages":messages}),
    )
}

fn safe_files(v: &Value) -> Value {
    json!(v
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let mut row = serde_json::Map::new();
            for field in ["name", "size", "expiresAt"] {
                if let Some(value) = f.get(field) {
                    row.insert(field.into(), value.clone());
                }
            }
            Value::Object(row)
        })
        .collect::<Vec<_>>())
}
fn api_history(rows: &[Value], x: &Value, now: i64) -> Result<Value> {
    let run = &x["run"]["id"];
    let mut view = vec![];
    let mut size = 2;
    for j in rows
        .iter()
        .rev()
        .filter(|j| {
            j["browserPrompt"] != true
                && (j["viewSeatId"] == x["id"]
                    || (j["viewSeatId"].is_null()
                        && (j["lease"]["seatId"] == x["id"]
                            || (!run.is_null() && j["receipt"]["runId"] == *run))))
        })
        .take(15)
    {
        if j["finishedAt"]
            .as_i64()
            .is_some_and(|t| t != 0 && now.saturating_sub(t) >= 86_400_000)
        {
            continue;
        }
        let mut row = json!({"id":j["id"],"input":j["input"],"status":j["status"],"at":j["at"]});
        if matches!(j["status"].as_str(), Some("completed" | "requires_action")) {
            row["output"] = j["result"].clone();
            row["finishedAt"] = j["finishedAt"].clone();
        }
        size += serde_json::to_vec(&row)?.len() + 1;
        if size > 56000 {
            break;
        }
        view.push(row);
    }
    view.reverse();
    Ok(view.into())
}
/// Browser-created responses are owner-only and pool-scoped on the page.
/// No API caller's input, capability, lease or worker ID is included here.
fn browser_history(rows: &[Value], now: i64) -> Result<Value> {
    let cutoff = now.saturating_sub(86_400_000);
    let mut counts = std::collections::HashMap::new();
    let mut view = vec![];
    for j in rows.iter().rev().filter(|j| j["browserPrompt"] == true) {
        let Some(model) = j["model"].as_str() else {
            continue;
        };
        if j["finishedAt"]
            .as_i64()
            .is_some_and(|t| t != 0 && t <= cutoff)
        {
            continue;
        }
        let (n, bytes) = counts.entry(model).or_insert((0, 0));
        if *n >= 15 || *bytes >= 168_000 {
            continue;
        }
        let mut row = json!({"id":j["id"],"input":j["input"],"status":j["status"],"at":j["at"],
            "model":model,"servingSlot":j["servingSlot"],"finishedAt":j["finishedAt"]});
        if matches!(j["status"].as_str(), Some("completed" | "requires_action")) {
            row["output"] = j["result"].clone();
        }
        *n += 1;
        *bytes += serde_json::to_vec(&row)?.len() + 1;
        view.push(row);
    }
    view.reverse();
    Ok(view.into())
}
fn web_seat(
    conn: &Connection,
    x: &Value,
    archive: bool,
    rows: &[Value],
    now: i64,
) -> Result<Value> {
    let Some(id) = x["id"].as_str() else {
        return Err(WorkerError::Reject(500, "Invalid seat record"));
    };
    let mut row = json!({"id":id,"title":x["title"],"state":if archive{Value::from("archived")}else{x["state"].clone()},
        "slot":x["slot"],"generation":x["generation"]});
    if let Some(provider) = x.get("provider") {
        row["provider"] = provider.clone();
        row["seatAlias"] = x["seatAlias"].clone();
    }
    if let Some(slot) = x["slot"].as_i64() {
        if let Some(h) = crate::hosts::for_slot(conn, slot)? {
            row["modelApi"] = json!(h.model_api);
        }
    }
    if let Some(v) = x.get("label") {
        row["label"] = v.clone();
    }
    let is_api = !archive && x["mode"] == "api";
    let pending = &x["pending"];
    row["pending"] = if !archive && !is_api && pending["status"] == "waiting" {
        json!({"id":pending["id"],"question":pending["question"]})
    } else {
        Value::Null
    };
    row["ownerProgress"] = if is_api {
        Value::Null
    } else {
        owner_progress(conn, id, x)?
    };
    row["canSteer"] = (!archive
        && !is_api
        && x["close"].is_null()
        && pending["status"] != "waiting"
        && (x["state"] == "working"
            || (x["state"] == "waiting" && pending["status"] == "answered")))
        .into();
    row["canContinueDirections"] = (x["mode"] != "api"
        && x["close"].is_null()
        && pending["polling"] == true
        && pending["status"] == "waiting")
        .into();
    row["messages"] = if is_api {
        json!([])
    } else {
        let mut out = json_rows(
            conn,
            &format!("SELECT m.payload {VISIBLE} ORDER BY m.ordinal"),
            Some(id),
        )?;
        for message in &mut out {
            if let Some(files) = message.get("files") {
                message["files"] = safe_files(files);
            }
        }
        out.into()
    };
    row["steerQueue"] = if archive || is_api {
        json!([])
    } else {
        let source = json_rows(
            conn,
            "SELECT payload FROM directions WHERE seat_id=?1 ORDER BY ordinal",
            Some(id),
        )?;
        json!(source.iter().filter(|v|v["ack"].is_null()&&v["removedAt"].is_null()).map(|v|json!({
            "id":v["id"],"text":v["text"],"files":safe_files(&v["files"]),
            "inFlight":!v["deliveredAt"].is_null()||pending["continueSteerIds"].as_array().is_some_and(|a|a.contains(&v["id"]))
        })).collect::<Vec<_>>())
    };
    if !archive {
        let claimed = rows.iter().find(|j| crate::api::lease_match(j, x));
        row["mode"] = if is_api { "api" } else { "chat" }.into();
        row["draining"] = (x["apiDrain"] == true).into();
        row["apiRequest"] = claimed.map_or(Value::Null, |j| j["id"].clone());
        row["apiStatus"] = if is_api {
            Value::from(match claimed {
                Some(j) => {
                    if crate::api::terminal(j) {
                        "stopping"
                    } else {
                        "working"
                    }
                }
                None => {
                    if crate::api::ready(x, now) {
                        "idle"
                    } else {
                        "offline"
                    }
                }
            })
        } else {
            Value::Null
        };
        if is_api {
            row["apiHistory"] = api_history(rows, x, now)?;
            row["apiModel"] = json!(crate::api::browser_model(conn, x)?);
        }
    }
    Ok(row)
}

/// Compatibility snapshot for the existing web UI. It has the same
/// transcript visibility rules, with no worker capabilities or private paths.
pub fn owner_state(conn: &Connection, now: i64) -> Result<Value> {
    let seats = json_rows(conn, "SELECT payload FROM seats ORDER BY ordinal", None)?;
    let rows = json_rows(
        conn,
        "SELECT payload FROM api_responses ORDER BY ordinal",
        None,
    )?;
    let mut current = Vec::new();
    let mut archive = Vec::new();
    for s in seats {
        if active(&s) {
            current.push(web_seat(conn, &s, false, &rows, now)?);
        } else if !matches!(s["state"].as_str(), Some("candidate" | "failed-candidate"))
            && s["archiveDeletedAt"].is_null()
        {
            archive.push(web_seat(conn, &s, true, &rows, now)?);
        }
    }
    current.sort_by_key(|s| s["slot"].as_u64().unwrap_or_default());
    Ok(
        json!({"capacity":5,"seats":current,"archive":archive,"skills":[],"skillDescriptions":{},
        "apiPrompts":browser_history(&rows, now)?}),
    )
}
