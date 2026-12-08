//! Read-only best-guess of the user's working Neo node AND WebHelm profile.
//! The current ChatGPT tab is deliberately not a routing signal.
use neo_harness_cli::mcp_local::cluster_command;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FRESH_MS: u64 = 45_000;
const INPUT_MS: u64 = 10 * 60_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn local_observation() -> Option<Value> {
    // WebHelm itself owns Profile discovery and config root resolution.
    // This command must not start Chrome, WebHelm daemon, or a Session.
    // Native app processes do not always inherit the interactive shell PATH.
    let user_cli =
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin/webhelm"));
    let executable = user_cli
        .as_ref()
        .filter(|candidate| candidate.is_file())
        .map(|p| p.as_os_str())
        .unwrap_or_else(|| std::ffi::OsStr::new("webhelm"));
    let mut child = Command::new(executable)
        .arg("footprint")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let output = child.wait_with_output().ok()?;
                if output.stdout.len() > 65536 {
                    return None;
                }
                return serde_json::from_slice(&output.stdout).ok();
            }
            Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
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
    let stdout = process["stdout"].as_str()?;
    if stdout.len() > 65536 {
        return None;
    }
    serde_json::from_str(stdout).ok()
}

fn recent_age(now: u64, timestamp: &Value, max: u64) -> Option<u64> {
    let at = timestamp.as_u64()?;
    if at == 0 || at > now + 2000 || now.saturating_sub(at) > max {
        None
    } else {
        Some(now.saturating_sub(at))
    }
}

fn score(value: &Value, now: u64) -> Option<(u64, &'static str)> {
    if value["daemon_running"] != true
        || value["schema"] != 1
        || value["stale"] == true
        || recent_age(now, &value["observed_at"], FRESH_MS).is_none()
    {
        return None;
    }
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

fn is_profile(name: &str) -> bool {
    name.len() > 0
        && name.len() <= 20
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn best_guess(nodes: &[(String, Option<Value>)], now: u64) -> Value {
    let mut candidates: Vec<(String, String, u64, &str, bool)> = Vec::new();
    let mut evidence = Vec::new();
    let mut profile_count = 0;
    for (node, observation) in nodes {
        let Some(value) = observation else {
            evidence.push(json!({"node":node,"profile":null,"state":"unavailable"}));
            continue;
        };
        if value["schema"] != 2 || !value["profiles"].is_array() {
            // Old WebHelm knows only the default profile. Do not use it for
            // auto-routing: named Profiles would be invisible.
            evidence
                .push(json!({"node":node,"profile":null,"state":"profile_discovery_unavailable"}));
            continue;
        }
        let profiles = value["profiles"].as_array().expect("checked above");
        if profiles.len() > 100 {
            evidence.push(json!({"node":node,"profile":null,"state":"too_many_profiles"}));
            continue;
        }
        for p in profiles {
            let Some(profile) = p["profile"].as_str().filter(|p| is_profile(p)) else {
                continue;
            };
            profile_count += 1;
            let qualified = score(p, now);
            evidence.push(json!({
              "node":node,"profile":profile,
              "state":if qualified.is_some() {"active"} else {"inactive_or_stale"},
              "daemon_running":p["daemon_running"]==true,
              "focused":p["window_focused"]==true,
              "active_chatgpt":p["active_chatgpt"]==true,
              "design_supported":p["design_supported"]==true,
            }));
            if let Some((rank, why)) = qualified {
                candidates.push((
                    node.clone(),
                    profile.to_string(),
                    rank,
                    why,
                    p["design_supported"] == true,
                ));
            }
        }
    }
    candidates.sort_by(|a, b| b.2.cmp(&a.2));
    let mut node = None;
    let mut profile = None;
    let mut confidence = "unknown";
    let mut reason = "no_recent_webhelm_activity";
    if let Some(best) = candidates.first() {
        if candidates
            .get(1)
            .is_some_and(|other| best.2.saturating_sub(other.2) < 10)
        {
            reason = "ambiguous_node_or_profile";
        } else {
            node = Some(best.0.clone());
            profile = Some(best.1.clone());
            confidence = if best.2 >= 100 {
                "high"
            } else if best.2 >= 50 {
                "medium"
            } else {
                "low"
            };
            reason = best.3;
        }
    }
    json!({
        "name":node,"profile":profile,"confidence":confidence,"reason":reason,
        "node_count":nodes.len(),"profile_count":profile_count,
        "design_supported":node.is_some()&&candidates.first().is_some_and(|c|c.4),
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
        return json!({"name":null,"profile":null,"confidence":"unknown","reason":"cluster_unavailable","node_count":null});
    };
    if nodes.is_empty() {
        return json!({"name":null,"profile":null,"confidence":"unknown","reason":"cluster_empty","node_count":0});
    }
    // Concurrent read-only probes keep one unavailable peer from delaying
    // every other working-node observation.
    let probes = nodes
        .into_iter()
        .map(|name| {
            thread::spawn(move || {
                let record = remote_observation(&name);
                (name, record)
            })
        })
        .collect::<Vec<_>>();
    let observations = probes
        .into_iter()
        .filter_map(|probe| probe.join().ok())
        .collect::<Vec<_>>();
    best_guess(&observations, now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fp(now: u64, focused: bool, last_input: Option<u64>) -> Value {
        json!({"schema":1,"observed_at":now-1000,"stale":false,
          "daemon_running":true,"window_focused":focused,"active_chatgpt":false,
          "last_activity_at":last_input,"design_supported":true})
    }
    fn node(profile_values: Vec<(&str, Value)>) -> Option<Value> {
        Some(json!({"schema":2,"profiles":profile_values.into_iter()
          .map(|(profile,mut v)|{v["profile"]=json!(profile);v})
          .collect::<Vec<_>>()}))
    }
    fn nodes(values: Vec<(&str, Option<Value>)>) -> Vec<(String, Option<Value>)> {
        values
            .into_iter()
            .map(|(n, v)| (n.to_string(), v))
            .collect()
    }
    #[test]
    fn selects_profile_with_latest_real_activity_even_on_background_tab() {
        let now = 300_000;
        let result = best_guess(
            &nodes(vec![
                (
                    "self",
                    node(vec![("default", fp(now, true, Some(now - 100_000)))]),
                ),
                (
                    "work",
                    node(vec![
                        ("default", fp(now, true, Some(now - 80_000))),
                        ("office", fp(now, false, Some(now - 2000))),
                    ]),
                ),
            ]),
            now,
        );
        assert_eq!(result["name"], "work");
        assert_eq!(result["profile"], "office");
        assert_eq!(result["confidence"], "high");
        assert_eq!(result["profile_count"], 3);
    }
    #[test]
    fn chooses_named_profile_on_the_only_node() {
        let now = 300_000;
        let result = best_guess(
            &nodes(vec![(
                "self",
                node(vec![
                    ("default", fp(now, false, None)),
                    ("creative", fp(now, true, Some(now - 2000))),
                ]),
            )]),
            now,
        );
        assert_eq!(result["name"], "self");
        assert_eq!(result["profile"], "creative");
    }
    #[test]
    fn ambiguous_profiles_on_one_machine_cannot_silently_choose_default() {
        let now = 300_000;
        let result = best_guess(
            &nodes(vec![(
                "work",
                node(vec![
                    ("default", fp(now, true, Some(now - 2000))),
                    ("office", fp(now, true, Some(now - 2500))),
                ]),
            )]),
            now,
        );
        assert!(result["name"].is_null());
        assert!(result["profile"].is_null());
        assert_eq!(result["reason"], "ambiguous_node_or_profile");
    }
    #[test]
    fn old_single_profile_report_is_not_eligible_for_routing() {
        let now = 300_000;
        let result = best_guess(
            &nodes(vec![("work", Some(fp(now, true, Some(now - 1000))))]),
            now,
        );
        assert!(result["name"].is_null());
        assert_eq!(
            result["observations"][0]["state"],
            "profile_discovery_unavailable"
        );
    }
    #[test]
    fn stale_or_offline_profiles_and_missing_nodes_do_not_win() {
        let now = 300_000;
        let mut offline = fp(now, true, Some(now - 1000));
        offline["daemon_running"] = json!(false);
        let stale = fp(now - 90_000, true, Some(now - 100_000));
        let result = best_guess(
            &nodes(vec![
                ("work", node(vec![("default", offline), ("office", stale)])),
                ("self", None),
            ]),
            now,
        );
        assert!(result["name"].is_null());
        assert_eq!(result["observations"].as_array().unwrap().len(), 3);
    }
    #[test]
    fn split_support_reported_for_chosen_profile() {
        let now = 300_000;
        let mut office = fp(now, true, Some(now - 1000));
        office["design_supported"] = json!(false);
        let result = best_guess(&nodes(vec![("work", node(vec![("office", office)]))]), now);
        assert_eq!(result["profile"], "office");
        assert_eq!(result["design_supported"], false);
    }
}
