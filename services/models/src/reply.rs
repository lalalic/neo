use crate::{
    key, now_ms,
    store::{response_id, Store},
    Result,
};
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) const REPLY_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// The first deadline starts with accepted transport submission. Before
/// acceptance, submission itself owns its bounded failure handling.
pub(crate) fn expire_if_idle(r: &mut Value, idle: Duration, now: u64) -> bool {
    let Some(accepted_at) = r["reply_wait_started_at"].as_u64() else {
        return false;
    };
    let activity = r["last_activity_at"].as_u64().unwrap_or(0).max(accepted_at);
    if r["status"] != "in_progress" || (now.saturating_sub(activity) as u128) < idle.as_millis() {
        return false;
    }
    r["status"] = json!("failed");
    r["error"] = json!({"type":"transport_error","message":"ChatGPT model result not reported before 30-minute reply inactivity timeout"});
    true
}


/// Validate exact channel/source/subject and apply one in-memory response update.
/// Text is never a terminal event. Unknown response IDs are ignored.
pub fn apply(store: &Store, subject: &str, prefix: &str, event: &Value) -> Result<Value> {
    let parsed = neo_reply::validate(subject, prefix, event)?;
    let id = parsed.request_id;
    if parsed.channel != "models" || !response_id(id) {
        return Err("invalid model reply channel or response_id".into());
    }
    let (kind, seq, text, error) = match parsed.payload {
        neo_reply::Payload::Text { seq, text } => ("reply.text", Some(seq), Some(text), None),
        neo_reply::Payload::Heartbeat => ("reply.heartbeat", None, None, None),
        neo_reply::Payload::Completed => ("reply.completed", None, None, None),
        neo_reply::Payload::Failed { error } => ("reply.failed", None, None, Some(error)),
    };
    let tx = store.transaction()?;
    let Some(mut r) = tx.response(id)? else {
        return Ok(json!({"ignored":true}));
    };
    let received_at = now_ms();
    if expire_if_idle(&mut r, REPLY_IDLE_TIMEOUT, received_at) {
        tx.put_response(&r)?;
        return Err("reply inactivity timeout already elapsed".into());
    }
    if let Some(seq) = seq {
        let reports = r["reports"].as_array().cloned().unwrap_or_default();
        let expected = reports.len() as u64 + 1;
        if seq < expected {
            if reports[(seq - 1) as usize].as_str() == text {
                return Ok(json!({"duplicate":true}));
            }
            return Err("conflicting model reply sequence".into());
        }
        if seq != expected {
            return Err("out-of-order model reply sequence".into());
        }
    }
    if (kind == "reply.completed" && r["status"] == "completed")
        || (kind == "reply.failed" && r["status"] == "failed")
    {
        return Ok(r);
    }
    if r["status"] != "in_progress" {
        return Err("cannot update terminal response".into());
    }
    match kind {
        "reply.heartbeat" => {
            r["last_activity_at"] = json!(received_at);
            r["heartbeat_count"] = json!(r["heartbeat_count"].as_u64().unwrap_or(0) + 1);
        }
        "reply.text" => {
            let mut reports = r["reports"].as_array().cloned().unwrap_or_default();
            // Bound memory for a single turn; do not leave a permanently pending response.
            if reports
                .iter()
                .filter_map(Value::as_str)
                .map(str::len)
                .sum::<usize>()
                + text.unwrap().len()
                > 2 * 1024 * 1024
            {
                r["status"] = json!("failed");
                r["error"] = json!({"type":"model_execution_failed","message":"model reply exceeds response memory limit"});
                tx.put_response(&r)?;
                return Ok(r);
            }
            reports.push(json!(text.unwrap()));
            let combined = reports
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            r["reports"] = json!(reports);
            r["last_activity_at"] = json!(received_at);
            if r["output"].as_array().is_none_or(|a| a.is_empty()) {
                r["output"] = json!([{"id":format!("msg_{}",key()?),"type":"message","status":"in_progress","role":"assistant","content":[{"type":"output_text","text":combined,"annotations":[]}]}]);
            } else {
                r["output"][0]["content"][0]["text"] = json!(combined)
            }
        }
        "reply.completed" => {
            if r["output"].as_array().is_none_or(|a| a.is_empty()) {
                return Err("at least one text report required before completion".into());
            }
            r["output"][0]["status"] = json!("completed");
            r["status"] = json!("completed");
        }
        "reply.failed" => {
            r["status"] = json!("failed");
            r["error"] = json!({"type":"model_execution_failed","message":error.unwrap().chars().take(500).collect::<String>()});
        }
        _ => unreachable!(),
    }
    tx.put_response(&r)?;
    Ok(r)
}
