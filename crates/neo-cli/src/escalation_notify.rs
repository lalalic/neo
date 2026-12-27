//! Neo-owned adapter: submit a human-action alert to the existing local NeoY
//! APNs transport. The durable escalation ID is the stable APNs request ID.
//! No tokens, raw diagnostics, or secrets cross the lock-screen boundary.
use serde_json::{json, Value};
use std::{fs, io::Read, path::Path, time::Duration};
use uuid::Uuid;

fn bounded_id(value: &Value, key: &str) -> Result<String, String> {
    value[key]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(str::to_owned)
        .ok_or_else(|| format!("Invalid escalation {key}"))
}
fn payload(request: &Value) -> Result<Value, String> {
    let id = request["escalationId"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or("Escalation ID must be a UUID")?
        .hyphenated()
        .to_string();
    if request["idempotencyKey"].as_str() != Some(format!("escalation/{id}").as_str()) {
        return Err("Escalation identity mismatch".into());
    }
    let job = bounded_id(request, "jobId")?;
    let task = bounded_id(request, "taskId")?;
    let body = if job == "local" {
        "A local Neo escalation requires your action. Check the originating conversation."
            .to_owned()
    } else {
        format!("Job {job}, Task {task}: action required. Open Neo Mobile Jobs for details.")
    };
    Ok(
        json!({"id":id,"title":"Neo escalation: action required","body":body,
        "payload":{"neoNotificationId":id,"jobId":job,"taskId":task,"escalationId":id}}),
    )
}
fn receipt(payload: &Value, response: &Value) -> Result<Value, String> {
    if response["accepted"] != true || response["status"] != "apns_submission" {
        return Err("Neo Mobile APNs did not accept the escalation notification".into());
    }
    // 'delivered' is the Relay transport receipt contract; APNs submission
    // is verified, phone display/owner acknowledgement is not implied.
    Ok(
        json!({"delivered":true,"channel":"neo-mobile-apns","deliveryId":payload["id"],
        "deliveredAt":chrono::Utc::now().to_rfc3339(),"status":"apns_submission"}),
    )
}
pub fn send(request: &Value) -> Result<Value, String> {
    let payload = payload(request)?;
    let endpoint = crate::mcp_local::local_endpoint()?;
    let url = format!(
        "{}/mobile/notify",
        endpoint
            .strip_suffix("/mcp")
            .ok_or("Invalid local Neo endpoint")?
    );
    let agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent();
    let mut response = agent
        .post(&url)
        .send_json(&payload)
        .map_err(|_| "Local Neo Mobile APNs transport unavailable")?;
    if !response.status().is_success() {
        return Err("Neo Mobile APNs HTTP rejection".into());
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|_| "Neo Mobile APNs response unavailable")?;
    if bytes.len() > 16384 {
        return Err("Neo Mobile APNs response too large".into());
    }
    let result: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid Neo Mobile APNs response")?;
    receipt(&payload, &result)
}
pub fn run(args: &[String]) -> Result<Value, String> {
    if args.len() != 2 || args[0] != "--request-file" || !Path::new(&args[1]).is_absolute() {
        return Err("usage: neo escalation notify --request-file ABSOLUTE_JSON_PATH".into());
    }
    let file =
        fs::File::open(&args[1]).map_err(|_| "Escalation notification request unavailable")?;
    let mut bytes = Vec::new();
    file.take(1048577)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read notification request")?;
    if bytes.len() > 1048576 {
        return Err("Notification request too large".into());
    }
    let request =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid escalation notification request")?;
    send(&request)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_id_and_no_private_context_on_lock_screen() {
        let id = "12345678-1234-4123-8123-123456789abc";
        let request = json!({"jobId":"765","taskId":"2454","escalationId":id,
            "idempotencyKey":format!("escalation/{id}"),"requiredAction":"PRIVATE","context":"SECRET"});
        let p = payload(&request).unwrap();
        assert_eq!(p["id"], id);
        assert_eq!(p["payload"]["jobId"], "765");
        assert!(!p.to_string().contains("PRIVATE"));
        assert!(!p.to_string().contains("SECRET"));
        assert!(receipt(&p, &json!({"accepted":true,"status":"apns_submission"})).is_ok());
        assert!(receipt(&p, &json!({"accepted":false,"status":"apns_submission"})).is_err());
        assert!(receipt(&p, &json!({"accepted":true})).is_err());
        let mut invalid = request;
        invalid["idempotencyKey"] = json!("wrong");
        assert!(payload(&invalid).is_err());
    }
}
