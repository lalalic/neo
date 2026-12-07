//! Best-effort workstation inference from local WebHelm observations.
//! Does not access browsing history, messages, screenshots, or credentials.
use neo_harness_cli::mcp_local::cluster_command;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const FRESH_MS: u64 = 45_000;
const INPUT_MS: u64 = 10 * 60_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn local_file() -> PathBuf {
    let root = std::env::var_os("WEBHELM_LOCAL_ROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/webhelm")))
        .unwrap_or_default();
    root.join("footprint.json")
}
fn local_observation() -> Option<Value> {
    let text = std::fs::read_to_string(local_file()).ok()?;
    if text.len() > 4096 {
        return None;
    }
    serde_json::from_str(&text).ok()
}
fn remote_observation(node: &str) -> Option<Value> {
    if node == "self" {
        return local_observation();
    }
    if node.is_empty()
        || node.len() > 64
        || !node
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let result =
        cluster_command(&format!("invoke {node} exec -- run -- webhelm footprint")).ok()?;
    let process: Value = serde_json::from_str(result["result"].as_str()?).ok()?;
    if process["exitCode"].as_i64()? != 0 {
        return None;
    }
    serde_json::from_str(process["stdout"].as_str()?).ok()
}
fn recent_age(now: u64, timestamp: &Value, max: u64) -> Option<u64> {
    let at = timestamp.as_u64()?;
    if at == 0 || at > now + 2000 || now.saturating_sub(at) > max {
        None
    } else {
        Some(now.saturating_sub(at))
    }
}
fn score(value: &Value, now: u64) -> Option<(u64, &str)> {
    if value["schema"] != 1
        || value["stale"] == true
        || recent_age(now, &value["observed_at"], FRESH_MS).is_none()
    {
        return None;
    }
    // Only genuine browser-wide input is used. The selected ChatGPT tab may
    // have changed during model inference, so current tab is irrelevant.
    let age = recent_age(now, &value["last_activity_at"], INPUT_MS)?;
    let base = 120_u64.saturating_sub(age / 2000);
    Some((
        base + if value["window_focused"] == true {
            5
        } else {
            0
        },
        "recent_browser_activity",
    ))
}
fn best_guess(nodes: &[(String, Option<Value>)], now: u64) -> Value {
    let mut candidates: Vec<(String, u64, &str, bool)> = Vec::new();
    let mut evidence = Vec::new();
    for (node, observation) in nodes {
        let qualified = observation.as_ref().and_then(|v| score(v, now));
        evidence.push(json!({
          "node":node,
          "state":if qualified.is_some() {"active"} else if observation.is_some() {"inactive_or_stale"} else {"unavailable"},
          "focused":observation.as_ref().and_then(|v|v["window_focused"].as_bool()).unwrap_or(false),
          "active_chatgpt":observation.as_ref().and_then(|v|v["active_chatgpt"].as_bool()).unwrap_or(false),
          "design_supported":observation.as_ref().and_then(|v|v["design_supported"].as_bool()).unwrap_or(false),
        }));
        if let Some((score, reason)) = qualified {
            candidates.push((
                node.clone(),
                score,
                reason,
                observation
                    .as_ref()
                    .is_some_and(|v| v["design_supported"] == true),
            ));
        }
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1));
    let mut name: Option<String> = None;
    let mut confidence = "unknown";
    let mut reason = "no_recent_webhelm_activity";
    if let Some(top) = candidates.first() {
        if candidates
            .get(1)
            .is_some_and(|other| top.1.saturating_sub(other.1) < 10)
        {
            reason = "ambiguous_active_nodes";
        } else {
            name = Some(top.0.clone());
            confidence = if top.1 >= 100 {
                "high"
            } else if top.1 >= 50 {
                "medium"
            } else {
                "low"
            };
            reason = top.2;
        }
    }
    json!({
      "name":name,"confidence":confidence,"reason":reason,
      "node_count":nodes.len(),
      "design_supported":name.is_some() && candidates.first().is_some_and(|c|c.3),
      "observations":evidence,
    })
}
pub fn discover() -> Value {
    let nodes = match cluster_command("list") {
        Ok(value) => value.as_array().map(|list| {
            list.iter()
                .filter(|v| v["enabled"] == true)
                .filter_map(|v| v["name"].as_str().map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        }),
        Err(_) => None,
    };
    let Some(nodes) = nodes else {
        return json!({"name":null,"confidence":"unknown","reason":"cluster_unavailable","node_count":null});
    };
    if nodes.is_empty() {
        return json!({"name":null,"confidence":"unknown","reason":"cluster_empty","node_count":0});
    }
    let observations = nodes
        .iter()
        .map(|node| (node.clone(), remote_observation(node)))
        .collect::<Vec<_>>();
    best_guess(&observations, now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fp(now: u64, focused: bool, chat: bool, input: Option<u64>) -> Value {
        json!({"schema":1,"observed_at":now-1000,"window_focused":focused,
     "active_chatgpt":chat,"thread_id":if chat {Some("abc")}else{None},
     "last_activity_at":input,"last_chatgpt_at":input,
     "design_supported":true})
    }
    fn nodes(n: Vec<(&str, Option<Value>)>) -> Vec<(String, Option<Value>)> {
        n.into_iter().map(|(s, v)| (s.to_string(), v)).collect()
    }
    #[test]
    fn prefers_recent_actual_input_over_two_focused_browsers() {
        let now = 200_000;
        let x = nodes(vec![
            ("self", Some(fp(now, true, true, Some(now - 80_000)))),
            ("work", Some(fp(now, true, true, Some(now - 5000)))),
        ]);
        let result = best_guess(&x, now);
        assert_eq!(result["name"], "work");
        assert_eq!(result["confidence"], "high");
    }
    #[test]
    fn single_focused_chatgpt_is_a_medium_guess() {
        let now = 200_000;
        let x = nodes(vec![
            ("self", Some(fp(now, false, false, Some(now - 180_000)))),
            ("work", Some(fp(now, true, true, Some(now - 80_000)))),
        ]);
        assert_eq!(best_guess(&x, now)["name"], "work");
        assert_eq!(best_guess(&x, now)["confidence"], "medium");
    }
    #[test]
    fn conflicts_and_stale_records_never_default_to_master() {
        let now = 200_000;
        let both = nodes(vec![
            ("self", Some(fp(now, true, true, Some(now - 80_000)))),
            ("work", Some(fp(now, true, true, Some(now - 80_000)))),
        ]);
        assert!(best_guess(&both, now)["name"].is_null());
        let old = nodes(vec![
            ("self", Some(fp(now - 90_000, true, true, Some(100_000)))),
            ("work", None),
        ]);
        assert!(best_guess(&old, now)["name"].is_null());
    }
    #[test]
    fn latest_real_browser_activity_wins_even_if_other_chat_tab_is_focused() {
        let now = 200_000;
        let x = nodes(vec![
            ("self", Some(fp(now, true, true, Some(now - 80_000)))),
            ("work", Some(fp(now, false, false, Some(now - 2000)))),
        ]);
        assert_eq!(best_guess(&x, now)["name"], "work");
    }
    #[test]
    fn unsupported_split_is_reported_without_changing_guess() {
        let now = 200_000;
        let mut value = fp(now, true, true, Some(now - 1000));
        value["design_supported"] = json!(false);
        let result = best_guess(&nodes(vec![("work", Some(value))]), now);
        assert_eq!(result["name"], "work");
        assert_eq!(result["design_supported"], false);
    }
}
