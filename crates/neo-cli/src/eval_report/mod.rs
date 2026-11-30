//! Read-only historical Job/Task reports. Relay identifies executions and
//! supplies durable lifecycle state; raw harness JSONL supplies observed behavior.
mod builders;
pub mod compare;
mod performance;
mod trace;
use crate::{process_guard, workspace};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use trace::{excerpt, s};
const REPORT_TEMPLATE_VERSION: u64 = 4;
fn cli(args: &[&str]) -> Result<Value, String> {
    let mut cmd = Command::new(crate::prompt_parts_client::relay_cli()?);
    cmd.args(args);
    let r = process_guard::capture(&mut cmd, Duration::from_secs(30), 32 * 1024 * 1024)?;
    if !r.status.success() {
        return Err(format!(
            "Relay read failed: {}",
            r.status.code().unwrap_or(-1)
        ));
    }
    serde_json::from_slice(&r.stdout).map_err(|_| "invalid Relay response".into())
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
}
fn opts(args: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let mut a = args.chunks_exact(2);
    for pair in &mut a {
        if !matches!(
            pair[0].as_str(),
            "--job-id"
                | "--task-id"
                | "--execution-id"
                | "--project"
                | "--repo"
                | "--mode"
                | "--format"
        ) {
            return Err(format!("unknown report option {}", pair[0]));
        }
        if pair[1].is_empty()
            || pair[1].starts_with('-')
            || out.insert(pair[0].clone(), pair[1].clone()).is_some()
        {
            return Err("missing or repeated report option".into());
        }
    }
    if !a.remainder().is_empty() {
        return Err("report option requires a value".into());
    }
    for k in ["--job-id", "--task-id"] {
        if out.get(k).is_some_and(|v| !valid_id(v)) {
            return Err("invalid Job/Task ID".into());
        }
    }
    if let Some(id) = out.get("--execution-id") {
        if uuid::Uuid::parse_str(id).is_err() || !out.contains_key("--task-id") {
            return Err("execution ID requires exact Task and UUID".into());
        }
    }
    Ok(out)
}
// Cursor is a provider-issued opaque token, NOT a JSON string literal.
// Keep numeric cursors explicit for Relay variants that publish numeric IDs.
fn cursor_value(page: &Value) -> Option<String> {
    match page.get("nextCursor")? {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}
fn event_rows(repo: &str, job: &str, task: &str) -> Value {
    let mut rows = Vec::new();
    let mut cursor = String::new();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..100 {
        let mut args = vec![
            "task",
            "events",
            "--repo",
            repo,
            "--id",
            job,
            "--task-id",
            task,
            "--limit",
            "60",
            "--order",
            "asc",
        ];
        if !cursor.is_empty() {
            args.extend(["--after", &cursor]);
        }
        let Ok(page) = cli(&args) else {
            return json!({"coverage":"UNKNOWN/partial","rows":rows});
        };
        if s(&page, "jobId") != job || s(&page, "taskId") != task {
            return json!({"coverage":"identity mismatch","rows":rows});
        }
        for e in page["events"].as_array().into_iter().flatten() {
            let id = s(e, "event_id");
            if !id.is_empty() && seen.insert(id.to_owned()) {
                rows.push(json!({"id":id,"type":e["type"],"timestamp":e["timestamp"],"source":e["source"]["id"],"message":excerpt(s(e,"message"),1000)}));
            }
        }
        if page["morePossible"] != true {
            return json!({"coverage":"Relay readback","rows":rows});
        }
        let Some(next) = cursor_value(&page) else {
            break;
        };
        if next == cursor {
            break;
        }
        cursor = next;
    }
    json!({"coverage":"UNKNOWN/partial pagination","rows":rows})
}
fn duration(start: &Value, end: &Value) -> Value {
    let dt = |v: &Value| {
        v.as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    match (dt(start), dt(end)) {
        (Some(a), Some(b)) if b >= a => json!((b - a).num_milliseconds()),
        _ => Value::Null,
    }
}
fn task_report(
    job: &Value,
    t: &Value,
    execution: Option<&str>,
    home: &Path,
) -> Result<Value, String> {
    let id = s(t, "id");
    let jid = s(job, "id");
    let repo = s(job, "repository");
    let events = event_rows(repo, jid, id);
    let mut histories = t["executionHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some(active) = t["executionId"].as_str().filter(|a| !a.is_empty()) {
        if !histories.iter().any(|h| s(h, "id") == active) {
            histories.push(json!({"id":active,"attempt":t["attempt"]}));
        }
    }
    if let Some(e) = execution {
        if !histories.iter().any(|h| s(h, "id") == e) {
            return Err("execution not recorded for selected Task".into());
        }
    }
    let mut unique_histories = Vec::with_capacity(histories.len());
    let mut seen_attempts = std::collections::HashSet::new();
    for history in histories {
        let eid = s(&history, "id");
        if eid.is_empty() || seen_attempts.insert(eid.to_owned()) {
            unique_histories.push(history);
        }
    }
    let total = unique_histories.len();
    let mut attempts = Vec::new();
    for (idx, h) in unique_histories.into_iter().enumerate() {
        let eid = s(&h, "id");
        if execution.is_some_and(|e| e != eid) {
            continue;
        }
        let binding = format!("job/{jid}/task/{id}/execution/{eid}");
        let last = idx + 1 == total;
        let thread = h["threadId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                // The builder must prove the exact execution binding in the candidate trace.
                t["threadId"].as_str().filter(|s| !s.is_empty())
            });
        let rows = events["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| s(e, "source") == binding)
            .cloned()
            .collect::<Vec<_>>();
        let terminal = rows
            .iter()
            .rev()
            .find(|e| {
                matches!(
                    s(e, "type"),
                    "task.completed" | "task.failed" | "task.cancelled" | "task.canceled"
                )
            })
            .cloned()
            .unwrap_or(Value::Null);
        let trace = builders::build(t, &h, last, thread, &binding, home);
        let verified_thread =
            if last || h["threadId"].as_str().is_some() || trace["binding"] == binding {
                thread
            } else {
                None
            };
        attempts.push(json!({"executionId":eid,"attempt":h["attempt"],"startedAt":h["startedAt"],"terminal":terminal,
            "durationMs":duration(&h["startedAt"],&terminal["timestamp"]),"threadId":verified_thread,"events":rows,"trace":trace}));
    }
    let mut metrics = performance::summarize(&attempts);
    let selected_finished_attempt =
        execution.is_some() && attempts.len() == 1 && attempts[0]["durationMs"].as_u64().is_some();
    if !performance::terminal_task_state(s(t, "state")) && !selected_finished_attempt {
        metrics["durationMs"] = Value::Null;
        metrics["durationCoverage"] = json!("partial/UNKNOWN");
    }
    let proof = &t["result"]["data"]["dag_result_proof"];
    let artifacts = proof["artifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| json!({"path":a["path"],"sha256":a["sha256"]}))
        .collect::<Vec<_>>();
    let input_sha = format!("{:x}", Sha256::digest(t["input"].to_string().as_bytes()));
    let objective = t["input"].as_str().map(str::to_owned).unwrap_or_else(|| {
        if t["input"].is_null() {
            String::new()
        } else {
            t["input"].to_string()
        }
    });
    Ok(
        json!({"id":id,"inputSha256":input_sha,"objective":excerpt(&objective,8000),"agent":t["agentName"],"title":excerpt(s(t,"title"),400),"state":t["state"],"adapter":t["adapter"],"reportKind":builders::task_kind(t,&attempts),"metrics":metrics,
        "dependencies":t["dependencies"],"createdAt":t["createdAt"],"updatedAt":t["updatedAt"],"recordedTaskSpanMs":duration(&t["createdAt"],&t["updatedAt"]),
        "route":{"provider":t["routing"]["provider"],"profile":t["routing"]["profile"],"model":t["routing"]["model"],"reasoning":t["routing"]["reasoning"]},
        "resultSummary":excerpt(s(&t["result"],"summary"),1000),"recordedArtifacts":artifacts,"recordedOutputProof":proof["resultSha256"],
        "eventCoverage":events["coverage"],"attempts":attempts}),
    )
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn val(v: &Value) -> String {
    if v.is_null() {
        "—".into()
    } else if let Some(s) = v.as_str() {
        esc(s)
    } else {
        esc(&v.to_string())
    }
}
fn html(report: &Value) -> String {
    if report["selection"]["taskId"].is_string() {
        task_html(report)
    } else {
        job_html(report)
    }
}

fn readable_duration(v: &Value) -> Value {
    let Some(ms) = v.as_u64() else {
        return json!("N/A");
    };
    let sec = ms / 1000;
    if sec >= 3600 {
        json!(format!("{}h {}m {}s", sec / 3600, sec / 60 % 60, sec % 60))
    } else if sec >= 60 {
        json!(format!("{}m {}s", sec / 60, sec % 60))
    } else if sec > 0 {
        json!(format!("{:.1}s", ms as f64 / 1000.0))
    } else {
        json!(format!("{ms}ms"))
    }
}

fn known_metric(metrics: &Value, key: &str, observed: &str) -> Value {
    if !metrics[key].is_null() {
        return metrics[key].clone();
    }
    if let Some(n) = metrics[observed].as_u64() {
        return json!(format!("≥{n} (partial)"));
    }
    json!("—")
}

fn stat(label: &str, value: &Value, coverage: Option<&Value>) -> String {
    format!(
        "<div class=stat><small>{}</small><br><b>{}</b>{}</div>",
        esc(label),
        val(value),
        coverage
            .map(|v| format!("<br><span class=coverage>{}</span>", val(v)))
            .unwrap_or_default()
    )
}

fn table_header(labels: &[&str]) -> String {
    let mut h = String::from("<thead><tr>");
    for label in labels {
        h.push_str(&format!("<th data-sort>{}</th>", esc(label)));
    }
    h.push_str("</tr></thead><tbody>");
    h
}

fn cache_percent(metrics: &Value) -> String {
    metrics["cachedInputPercent"]
        .as_f64()
        .map(|n| format!("{n:.1}%"))
        .unwrap_or_else(|| "—".into())
}

fn job_html(report: &Value) -> String {
    use std::fmt::Write;
    let mut h = String::new();
    let tasks = report["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let max = tasks
        .iter()
        .map(|t| t["metrics"]["toolCalls"].as_u64().unwrap_or(0))
        .max()
        .unwrap_or(0)
        .max(1);
    let wall_clock = readable_duration(&report["job"]["wallClockMs"]);
    let jm = &report["job"]["metrics"];
    let _ = write!(
        h,
        "<h1>Job {} · {}</h1><p class=muted>State: {} · Captured {}</p><div class=stats>{}{}{}{}{}{}</div><p class=muted>Job elapsed requires Relay Job-level execution start and terminal timestamps. Trace coverage: {}/{} executions. Partial counts are observed lower bounds; — means unavailable.</p><h2>Tasks</h2><table>{}",
        val(&report["job"]["id"]),
        val(&report["job"]["title"]),
        val(&report["job"]["state"]),
        val(&report["capturedAt"]),
        stat(
            "Job elapsed",
            &wall_clock,
            Some(&report["job"]["wallClockCoverage"]),
        ),
        stat(
            "Tool calls",
            &known_metric(jm,"toolCalls","observedToolCalls"),
            Some(&report["job"]["metrics"]["traceCoverage"])
        ),
        stat("Read operations", &known_metric(jm,"reads","observedReads"), Some(&report["job"]["metrics"]["fileCoverage"])),
        stat(
            "Distinct files",
            &known_metric(jm,"uniqueFiles","observedUniqueFiles"),
            Some(&report["job"]["metrics"]["fileCoverage"])
        ),
        stat("Searches", &known_metric(jm,"searches","observedSearches"), Some(&report["job"]["metrics"]["searchCoverage"])),
        stat(
            "Input / output / cached tokens",
            &json!(format!(
                "{} / {} / {} (cache {})",
                val(&known_metric(jm,"inputTokens","observedInputTokens")),
                val(&known_metric(jm,"outputTokens","observedOutputTokens")),
                val(&known_metric(jm,"cachedInputTokens","observedCachedInputTokens")),
                cache_percent(&report["job"]["metrics"])
            )),
            Some(&report["job"]["metrics"]["tokenCoverage"])
        ),
        val(&jm["observedAttempts"]),
        val(&jm["totalAttempts"]),
        table_header(&[
            "Task / Worker",
            "State",
            "Task time",
            "Calls",
            "Reads",
            "Files",
            "Searches",
            "Input / output / cached (%)",
            "Call volume"
        ])
    );
    for t in tasks {
        let m = &t["metrics"];
        let calls = m["toolCalls"].as_u64().unwrap_or(0);
        let bar = if m["toolCalls"].as_u64().is_some() {
            format!(
                "<div class=bar><i style='width:{}%'></i></div>",
                calls.saturating_mul(100) / max
            )
        } else {
            "—".into()
        };
        let _ = write!(
            h,
            "<tr><td>{} · {}</td><td>{}</td><td data-value='{}'>{}</td><td data-value='{}'>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} / {} / {} (cache {})</td><td>{}</td></tr>",
            val(&t["id"]),
            val(&t["agent"]),
            val(&t["state"]),
            val(&m["durationMs"]),
            val(&readable_duration(&m["durationMs"])),
            val(&known_metric(m,"toolCalls","observedToolCalls")),
            val(&known_metric(m,"toolCalls","observedToolCalls")),
            val(&known_metric(m,"reads","observedReads")),
            val(&known_metric(m,"uniqueFiles","observedUniqueFiles")),
            val(&known_metric(m,"searches","observedSearches")),
            val(&known_metric(m,"inputTokens","observedInputTokens")),
            val(&known_metric(m,"outputTokens","observedOutputTokens")),
            val(&known_metric(m,"cachedInputTokens","observedCachedInputTokens")),
            cache_percent(m),
            bar
        );
    }
    h.push_str("</tbody></table><p class=muted>Read paths are conservative command operands; they are not a filesystem audit. Tool calls count observed invocations, including failed calls. Cached input is a subset of input.</p>");
    include_str!("templates/job.html").replace("<!--REPORT-->", &h)
}

fn task_html(report: &Value) -> String {
    use std::fmt::Write;
    let Some(task) = report["tasks"].as_array().into_iter().flatten().next() else {
        return String::new();
    };
    let m = &task["metrics"];
    let mut h = String::new();
    let _ = write!(
        h,
        "<h1>Task {} · {}</h1><p class=muted>Job {} · {} · State {}</p><h2>Objective</h2><pre class=objective>{}</pre><div class=stats>{}{}{}{}{}{}</div><p class=muted>Attempt durations are summed excluding retry gaps. File operands are inferred from recorded commands. Missing traces and endpoints are UNKNOWN, not zero.</p><h2>Files · observed operands</h2><table>{}",
        val(&task["id"]),
        val(&task["title"]),
        val(&report["job"]["id"]),
        val(&report["job"]["title"]),
        val(&task["state"]),
        val(&task["objective"]),
        stat(
            "Active attempt time",
            &readable_duration(&m["durationMs"]),
            Some(&m["durationCoverage"])
        ),
        stat("Tool calls", &known_metric(m,"toolCalls","observedToolCalls"), Some(&m["traceCoverage"])),
        stat("Read operations", &known_metric(m,"reads","observedReads"), Some(&m["fileCoverage"])),
        stat("Distinct paths", &known_metric(m,"uniqueFiles","observedUniqueFiles"), Some(&m["fileCoverage"])),
        stat("Searches", &known_metric(m,"searches","observedSearches"), Some(&m["searchCoverage"])),
        stat(
            "Input / output / cached",
            &json!(format!(
                "{} / {} / {} (cache {})",
                val(&known_metric(m,"inputTokens","observedInputTokens")),
                val(&known_metric(m,"outputTokens","observedOutputTokens")),
                val(&known_metric(m,"cachedInputTokens","observedCachedInputTokens")),
                cache_percent(m)
            )),
            Some(&m["tokenCoverage"])
        ),
        table_header(&["Full path", "Read operations"])
    );
    for f in m["files"].as_array().into_iter().flatten() {
        let _ = write!(
            h,
            "<tr><td class=path>{}</td><td data-value='{}'>{}</td></tr>",
            val(&f["name"]),
            val(&f["count"]),
            val(&f["count"])
        );
    }
    h.push_str("</tbody></table><h2>Search commands</h2><table>");
    h.push_str(&table_header(&["Observed command", "Count"]));
    for q in m["searchQueries"].as_array().into_iter().flatten() {
        let _ = write!(
            h,
            "<tr><td><pre>{}</pre></td><td data-value='{}'>{}</td></tr>",
            val(&q["name"]),
            val(&q["count"]),
            val(&q["count"])
        );
    }
    h.push_str("</tbody></table><h2>Calls by category</h2><table>");
    h.push_str(&table_header(&["Category", "Calls"]));
    for c in m["categories"].as_array().into_iter().flatten() {
        let _ = write!(
            h,
            "<tr><td>{}</td><td data-value='{}'>{}</td></tr>",
            val(&c["name"]),
            val(&c["count"]),
            val(&c["count"])
        );
    }
    h.push_str("</tbody></table><h2>Attempts and observed calls</h2>");
    for a in task["attempts"].as_array().into_iter().flatten() {
        let tr = &a["trace"];
        let _ = write!(
            h,
            "<details><summary>Attempt {} · {} · {} · {}</summary><p>Builder: {} · harness: {} · result: {}</p><p>Trace: {} · {} records · {} malformed · execution tokens {}</p>",
            val(&a["attempt"]),
            val(&a["executionId"]),
            val(&readable_duration(&a["durationMs"])),
            val(&tr["toolCoverage"]),
            val(&tr["reportBuilder"]),
            val(&tr["harness"]),
            val(&a["terminal"]["type"]),
            val(&tr["source"]),
            val(&tr["records"]),
            val(&tr["malformed"]),
            val(&tr["tokenUsage"])
        );
        let Some(calls) = tr["calls"].as_array() else {
            h.push_str("<p>Call details unavailable.</p></details>");
            continue;
        };
        let mut groups: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
        for c in calls {
            let kind = performance::call_category(c);
            groups.entry(kind).or_default().push(c);
        }
        for (kind, rows) in groups {
            let _ = write!(h, "<h3>{} · {}</h3>", esc(kind), rows.len());
            for c in rows {
                let _ = write!(
                    h,
                    "<details><summary>{} · {} · {}</summary><p>Result: {} · output bytes {}</p><p>Arguments:</p><pre>{}</pre><p>Recorded result:</p><pre>{}</pre><p>Observed file operands: {}</p></details>",
                    val(&c["tool"]),
                    val(&c["line"]),
                    val(&c["result"]["status"]),
                    val(&c["result"]["status"]),
                    val(&c["result"]["returnedBytes"]),
                    val(&c["arguments"]),
                    val(&c["result"]["excerpt"]),
                    val(&c["files"])
                );
            }
        }
        h.push_str("</details>");
    }
    include_str!("templates/task.html").replace("<!--REPORT-->", &h)
}
fn private_report(base: &Path, report: &Value, rendered: &str) -> Result<PathBuf, String> {
    // Refuse redirected report roots. Non-Neo repository reports live outside
    // Git in a private per-user directory.
    for p in [base.parent().ok_or("Invalid report directory")?, base] {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Ok(_) => return Err("unsafe report directory".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(p).map_err(|e| e.to_string())?
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let p = base.join(format!(
        "execution-{}-{}",
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ"),
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir(&p).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        let mut opt = fs::OpenOptions::new();
        opt.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opt.mode(0o600);
        }
        let mut f = opt.open(path).map_err(|e| e.to_string())?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())
    }
    write(
        &p.join("report.json"),
        &serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    )?;
    write(&p.join("report.html"), rendered.as_bytes())?;
    Ok(p)
}
// The latest snapshot must match the exact requested scope. A single-task
// snapshot is never reused as a Job report; historical reports without a
// recorded selection are intentionally not guessed.
fn latest_report(
    base: &Path,
    root: &Path,
    job: &Value,
    opt: &BTreeMap<String, String>,
) -> Result<PathBuf, String> {
    for p in [base.parent().ok_or("Invalid report directory")?, base] {
        if !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            return Err("No saved report for this scope".into());
        }
    }
    let mut dirs = fs::read_dir(base)
        .map_err(|_| "No saved report for this scope")?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("execution-"))
        .map(|e| e.path())
        .collect::<Vec<_>>();
    dirs.sort();
    dirs.reverse();
    let selection = json!({"taskId":opt.get("--task-id"),"executionId":opt.get("--execution-id")});
    for p in dirs {
        if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            continue;
        }
        let data = p.join("report.json");
        let html = p.join("report.html");
        if ![&data, &html].iter().all(|f| {
            fs::symlink_metadata(f).is_ok_and(|m| {
                m.is_file() && !m.file_type().is_symlink() && m.len() <= 32 * 1024 * 1024
            })
        }) {
            continue;
        }
        let Ok(v) = fs::read(data)
            .map_err(|_| ())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| ()))
        else {
            continue;
        };
        if v["schema"] == "neo.execution-report.v1"
            && v["reportTemplateVersion"] == REPORT_TEMPLATE_VERSION
            && v["job"]["id"] == job["id"]
            && v["job"]["repository"] == job["repository"]
            && v["job"]["projectRoot"] == json!(root)
            && v["selection"] == selection
        {
            return Ok(p);
        }
    }
    Err("No saved report for this scope; generate one first".into())
}
// Viewer transport re-renders normalized JSON, never serves arbitrary
// saved HTML. The caller still must sandbox the generated HTML.
fn print_receipt(dir: &Path, report: &Value, viewer: bool) -> Result<(), String> {
    let mut result = json!({"jobId":report["job"]["id"],"repository":report["job"]["repository"],"selection":report["selection"],
        "capturedAt":report["capturedAt"],"taskCount":report["tasks"].as_array().map_or(0,Vec::len),
        "report":dir.join("report.html"),"data":dir.join("report.json")});
    if viewer {
        let page = html(report);
        if page.len() > 16 * 1024 * 1024 {
            return Err("Viewer report exceeds 16 MiB; use local HTML".into());
        }
        result["html"] = json!(page);
    }
    println!("{}", result);
    Ok(())
}
pub fn run(args: &[String]) -> Result<i32, String> {
    let opt = opts(args)?;
    let id = opt.get("--job-id").ok_or("report requires --job-id")?;
    let mut lookup = vec!["job", "show", "--id", id.as_str()];
    if let Some(repo) = opt.get("--repo") {
        lookup.extend(["--repo", repo.as_str()]);
    }
    let job = cli(&lookup)?;
    if opt
        .get("--repo")
        .is_some_and(|repo| s(&job, "repository") != repo)
    {
        return Err("Job repository mismatch".into());
    }
    if s(&job, "id") != id {
        return Err("Job identity mismatch".into());
    }
    let root = PathBuf::from(s(&job, "projectRoot"))
        .canonicalize()
        .map_err(|_| "Job project unavailable")?;
    let ws = workspace::load()?;
    // Relay Jobs also target ordinary Git repositories (including Relay and
    // Neo themselves). Verify the exact canonical Git root supplied by Relay;
    // never use a browser-supplied path or write trace artifacts into those repos.
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(&root)
        .args(["rev-parse", "--show-toplevel"]);
    let result = process_guard::capture(&mut git, Duration::from_secs(10), 16 * 1024)?;
    let actual = String::from_utf8_lossy(&result.stdout);
    if !result.status.success()
        || PathBuf::from(actual.trim()).canonicalize().ok().as_ref() != Some(&root)
    {
        return Err("Job project is not an independent Git repository".into());
    }
    let base = if root.parent() == Some(ws.neo_root.as_path())
        && ["AGENTS.md", "README.md", "graph.mmd"]
            .iter()
            .all(|name| root.join(name).is_file())
    {
        root.join(".evals/reports")
    } else {
        workspace::home()?
            .canonicalize()
            .map_err(|_| "Home unavailable")?
            .join(".neo-execution-reports/reports")
    };
    if opt
        .get("--project")
        .is_some_and(|p| root.file_name().and_then(|n| n.to_str()) != Some(p))
    {
        return Err("Job project mismatch".into());
    }
    if opt
        .get("--mode")
        .is_some_and(|m| m != "generate" && m != "latest")
    {
        return Err("report mode must be generate or latest".into());
    }
    if opt
        .get("--format")
        .is_some_and(|m| m != "viewer" && m != "receipt")
    {
        return Err("report format must be receipt or viewer".into());
    }
    if opt.get("--mode").is_some_and(|m| m == "latest") {
        let dir = latest_report(&base, &root, &job, &opt)?;
        let data = fs::read(dir.join("report.json")).map_err(|_| "Saved report unavailable")?;
        let report: Value = serde_json::from_slice(&data).map_err(|_| "Invalid saved report")?;
        print_receipt(
            &dir,
            &report,
            opt.get("--format").is_some_and(|m| m == "viewer"),
        )?;
        return Ok(0);
    }
    let home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or(workspace::home()?.join(".codex"));
    let selected = opt.get("--task-id");
    let mut tasks = Vec::new();
    for t in job["tasks"].as_array().ok_or("Job has no task array")? {
        if selected.is_some_and(|id| s(t, "id") != id) {
            continue;
        }
        if s(t, "jobId") != id || !valid_id(s(t, "id")) {
            return Err("Task binding mismatch".into());
        }
        tasks.push(task_report(
            &job,
            t,
            opt.get("--execution-id").map(String::as_str),
            &home,
        )?);
    }
    if tasks.is_empty() {
        return Err("no matching Task".into());
    }
    let all_attempts = tasks
        .iter()
        .flat_map(|t| t["attempts"].as_array().into_iter().flatten().cloned())
        .collect::<Vec<_>>();
    let mut job_metrics = performance::summarize(&all_attempts);
    let wall_clock = duration(&job["executionStartedAt"], &job["executionEndedAt"]);
    let wall_clock_coverage = if wall_clock.is_null() {
        "N/A/Relay Job execution timestamps unavailable"
    } else {
        "Relay lifecycle transitions"
    };
    job_metrics["durationMs"] = wall_clock.clone();
    job_metrics["durationCoverage"] = json!(wall_clock_coverage);
    let report = json!({"schema":"neo.execution-report.v1","reportTemplateVersion":REPORT_TEMPLATE_VERSION,"capturedAt":chrono::Utc::now().to_rfc3339(),"selection":{"taskId":selected,"executionId":opt.get("--execution-id")},"truth":{"behavior":"raw JSONL","lifecycle":"Relay readback","fileInventory":"conservative operand analysis, not filesystem audit","reasons":"inferred; human review required"},"job":{"id":id,"title":excerpt(s(&job,"title"),400),"state":job["state"],"projectRoot":root,"repository":job["repository"],"recordedSpanMs":duration(&job["createdAt"],&job["updatedAt"]),"wallClockMs":wall_clock,"wallClockCoverage":wall_clock_coverage,"metrics":job_metrics},"tasks":tasks});
    let dir = private_report(&base, &report, &html(&report))?;
    print_receipt(
        &dir,
        &report,
        opt.get("--format").is_some_and(|m| m == "viewer"),
    )?;
    Ok(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_is_sent_as_opaque_value_not_encoded_json() {
        assert_eq!(
            cursor_value(&json!({"nextCursor":"abc/def=="})),
            Some("abc/def==".into())
        );
        assert_eq!(
            cursor_value(&json!({"nextCursor":1729})),
            Some("1729".into())
        );
        assert_eq!(cursor_value(&json!({"nextCursor":null})), None);
        assert_eq!(cursor_value(&json!({})), None);
    }
    #[test]
    fn options_reject_ambiguous() {
        assert!(opts(&["--job-id".into(), "1".into(), "--job-id".into(), "2".into()]).is_err());
        assert!(opts(&["--job-id".into(), "../x".into()]).is_err());
    }
    #[test]
    fn html_escapes() {
        assert_eq!(esc("<script>&"), "&lt;script&gt;&amp;");
    }
    #[test]
    fn fixed_templates_render_scope_specific_safe_reports() {
        let task = json!({"id":"2","title":"title","agent":"worker","state":"failed","objective":"<svg onload=alert(1)>","metrics":{"durationMs":null,"durationCoverage":"partial/UNKNOWN","toolCalls":1,"traceCoverage":"observed","reads":0,"uniqueFiles":0,"searches":0,"tokenCoverage":"partial/UNKNOWN","inputTokens":null,"outputTokens":null,"cachedInputTokens":null,"files":[],"searchQueries":[],"categories":[{"name":"execute","count":1}]},"attempts":[{"executionId":"e","attempt":1,"startedAt":"2026-01-01T00:00:00Z","durationMs":null,"terminal":{"type":"task.failed"},"trace":{"toolCoverage":"observed local records only","reportBuilder":"codex-jsonl","harness":"codex","source":"/private/trace","records":2,"malformed":0,"calls":[{"tool":"exec_command","line":2,"arguments":"{&lt;redacted&gt;}","result":{"status":"nonzero exit","returnedBytes":12,"excerpt":"<img src=x onerror=alert(1)>"},"files":[]}]}}]});
        let task_report =
            json!({"selection":{"taskId":"2"},"job":{"id":"1","title":"job"},"tasks":[task]});
        let task_page = html(&task_report);
        assert!(task_page.contains("Task performance report"));
        assert!(task_page.contains("Search commands"));
        assert!(task_page.contains("&lt;svg onload=alert(1)&gt;"));
        assert!(task_page.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(!task_page.contains("<svg onload"));
        assert!(!task_page.contains("UNKNOWN%"));
        assert!(!task_page.contains("timeline"));
        let job_report = json!({"selection":{"taskId":null},"capturedAt":"now","job":{"id":"1","title":"job","state":"done","wallClockMs":1,"metrics":{"toolCalls":1,"traceCoverage":"observed","inputTokens":2,"outputTokens":1,"tokenCoverage":"complete"}},"tasks":[task]});
        let job_page = html(&job_report);
        assert!(job_page.contains("Job performance report"));
        assert!(job_page.contains("Reads"));
        assert!(job_page.contains("data-sort"));
    }
    #[test]
    fn latest_skips_legacy_template_cache() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("reports");
        std::fs::create_dir(&base).unwrap();
        let dir = base.join("execution-legacy");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("report.html"), "old").unwrap();
        let cached = json!({"schema":"neo.execution-report.v1","reportTemplateVersion":2,"job":{"id":"1","repository":"neo","projectRoot":root.path()},"selection":{"taskId":null,"executionId":null}});
        std::fs::write(dir.join("report.json"), cached.to_string()).unwrap();
        let job = json!({"id":"1","repository":"neo"});
        assert!(latest_report(&base, root.path(), &job, &BTreeMap::new()).is_err());
    }
}
