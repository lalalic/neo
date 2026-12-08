//! Local, static report. Never interpret stored Handoffs as HTML or code.
use crate::{escalation_experience::sanitize, escalation_history};
use serde_json::Value;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

const HELP: &str = "Usage: neo escalation report [--include-raw] [--no-open]\n\nOpen a local HTML report. --include-raw adds exact failed Handoffs (private data).\n--no-open prints the generated path without launching a browser.\n";
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn val(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn safe(v: &Value) -> String {
    escape(&sanitize(val(v), 500))
}
fn identifier(v: &Value) -> String {
    escape(val(v))
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn failure_code(f: &Value) -> &str {
    if val(&f["failure"]["message"]).starts_with("Invalid local notification report") {
        "invalid_notification_report"
    } else {
        f["failure"]["code"].as_str().unwrap_or("unknown")
    }
}
fn version_label(record: &Value) -> String {
    let p = &record["provenance"];
    if !crate::escalation_provenance::valid(p) {
        return "Unversioned".into();
    }
    format!(
        "{} · {} · {} ({})",
        identifier(&p["runtime_revision"]),
        identifier(&p["engine"]),
        identifier(&p["model_id"]),
        identifier(&p["model_identity_source"])
    )
}
fn render(history: &Value, cases: &Value, include_raw: bool, baseline: Option<&str>) -> String {
    let mut starts = BTreeSet::new();
    let mut finished = BTreeSet::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut reasons = BTreeMap::<String, usize>::new();
    let mut versions = BTreeMap::<String, usize>::new();
    for c in arr(history) {
        for e in arr(&c["attempts"]) {
            let id = val(&e["attempt_id"]);
            if id.is_empty() {
                continue;
            }
            match val(&e["event"]) {
                "started" => {
                    if starts.insert(id) {
                        *versions.entry(version_label(e)).or_default() += 1;
                    }
                }
                "finished" => {
                    if finished.insert(id) {
                        *counts.entry(val(&e["outcome"]).into()).or_default() += 1;
                        if e["outcome"] == "failed" {
                            let code = failure_code(e);
                            *reasons.entry(code.into()).or_default() += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let attempts = starts.union(&finished).count();
    let incomplete = starts.difference(&finished).count();
    let failures = escalation_history::failure_rows(history, usize::MAX, "");
    let mut h = String::new();
    let _ = write!(
        h,
        "<header><div class='eyebrow'>NEO / LOCAL ESCALATION</div><h1>Escalation report</h1><p>Snapshot · {} · private, local only</p></header><nav><a href='#overview'>Overview</a><a href='#failures'>Failures</a><a href='#cases'>Experiences</a><a href='#challenges'>Challenges</a></nav><section id='overview'><h2>Overview</h2><div class='metrics'>",
        chrono::Utc::now().format("%Y-%m-%d %H:%M UTC")
    );
    for (name, n) in [
        ("Challenges", arr(history).len()),
        ("Attempts", attempts),
        ("Resolved", *counts.get("resolved").unwrap_or(&0)),
        ("Failed", *counts.get("failed").unwrap_or(&0)),
        ("Needs user", *counts.get("needs_user").unwrap_or(&0)),
        ("Incomplete", incomplete),
        (
            "Experiences",
            arr(cases)
                .iter()
                .filter(|c| c["source"] != "owner_taught")
                .count(),
        ),
        (
            "Owner taught",
            arr(cases)
                .iter()
                .filter(|c| c["source"] == "owner_taught")
                .count(),
        ),
    ] {
        let _ = write!(
            h,
            "<div class='metric'><span>{name}</span><strong>{n}</strong></div>"
        );
    }
    h.push_str("</div>");
    if let Some(baseline) = baseline {
        let _ = write!(
            h,
            "<p>New recording baseline: {} · archived records excluded.</p>",
            escape(baseline)
        );
    }
    h.push_str("<h3>Attempts by runtime and model</h3><table><thead><tr><th>Runtime · engine · model</th><th>Count</th></tr></thead><tbody>");
    for (label, n) in versions {
        let _ = write!(h, "<tr><td>{label}</td><td>{n}</td></tr>");
    }
    h.push_str("</tbody></table>");
    h.push_str("<h3>Failure categories</h3><table><thead><tr><th>Code</th><th>Count</th></tr></thead><tbody>");
    let mut reason_rows: Vec<_> = reasons.into_iter().collect();
    reason_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (reason, n) in reason_rows {
        let _ = write!(h, "<tr><td>{}</td><td>{n}</td></tr>", escape(&reason));
    }
    h.push_str("</tbody></table><p>Incomplete means no terminal record, not necessarily currently running. Historical notification errors are grouped by their recorded error prefix.</p></section>");
    let _ = write!(
        h,
        "<section id='failures'><h2>Failed attempts <small>{}</small></h2>",
        arr(&failures).len()
    );
    if include_raw {
        h.push_str("<p class='warning'>This file contains unredacted original request text and private paths. Do not share or upload it. Expand a failed attempt to inspect its input.</p>");
    } else {
        h.push_str("<p>Full original requests are omitted; diagnostic summaries may still contain private context. Generate with <code>neo escalation report --include-raw</code> to inspect exact failed Handoffs locally.</p>");
    }
    for f in arr(&failures) {
        let _ = write!(
            h,
            "<details><summary><span class='failed'>Failed</span> {} <span class='muted'>{}</span></summary><div class='detail'><dl><dt>Attempt</dt><dd>{}</dd><dt>Challenge</dt><dd>{}</dd><dt>Stage</dt><dd>{}</dd><dt>Failure</dt><dd>{}</dd><dt>Diagnostic</dt><dd>{}</dd><dt>Tool calls / errors</dt><dd>{} / {}</dd></dl>",
            escape(failure_code(f)),
            identifier(&f["at"]),
            identifier(&f["attempt_id"]),
            identifier(&f["challenge_id"]),
            safe(&f["failure"]["stage"]),
            escape(failure_code(f)),
            safe(&f["failure"]["message"]),
            f["observed"]["calls"].as_u64().unwrap_or(0),
            f["observed"]["failures"].as_u64().unwrap_or(0)
        );
        let _ = write!(h, "<p>Runtime / model: {}</p>", version_label(f));
        if !val(&f["summary"]).is_empty() {
            let _ = write!(h, "<p>{}</p>", safe(&f["summary"]));
        }
        if include_raw {
            let raw = &f["raw_input"];
            let _ = write!(
                h,
                "<h4>Raw input</h4><p>Working directory: <code>{}</code></p><p>Correlation ID: <code>{}</code></p><pre><span>{}</span></pre>",
                identifier(&raw["cwd"]),
                identifier(&raw["correlation_id"]),
                escape(raw["handoff"].as_str().unwrap_or("Raw input unavailable"))
            );
        }
        h.push_str("</div></details>");
    }
    h.push_str("</section><section id='cases'><h2>Experience library</h2><p>Sanitized candidates; not verified training data.</p>");
    for c in arr(cases) {
        let _ = write!(
            h,
            "<details><summary>{} · {} <span class='muted'>{}</span></summary><div class='detail'><p>{}</p><dl><dt>Source</dt><dd>{}</dd><dt>Strategy</dt><dd>{}</dd><dt>Verification</dt><dd>{}</dd><dt>Failure reason</dt><dd>{}</dd><dt>Lesson</dt><dd>{}</dd></dl><ol>",
            safe(&c["outcome"]),
            safe(&c["scenario"]["key"]),
            safe(&c["scenario"]["category"]),
            safe(&c["scenario"]["symptom"]),
            safe(&c["source"]),
            safe(&c["strategy"]["key"]),
            safe(&c["strategy"]["verification"]),
            safe(&c["strategy"]["failure_reason"]),
            safe(&c["strategy"]["lesson"])
        );
        let _ = write!(h, "<p>Runtime / model: {}</p>", version_label(c));
        for step in arr(&c["strategy"]["steps"]) {
            let _ = write!(h, "<li>{}</li>", safe(step));
        }
        h.push_str("</ol></div></details>");
    }
    h.push_str("</section><section id='challenges'><h2>Challenges</h2><p>Attempt history; raw failed requests are in the Failures section.</p>");
    for c in arr(history) {
        let _ = write!(
            h,
            "<details><summary>{} <span class='muted'>{}</span></summary><div class='detail'><p>Challenge <code>{}</code></p><table><thead><tr><th>Time (UTC)</th><th>Event</th><th>Outcome / stage</th><th>Attempt</th><th>Runtime / model</th></tr></thead><tbody>",
            safe(&c["goal"]),
            identifier(&c["last_event_at"]),
            identifier(&c["id"])
        );
        for e in arr(&c["attempts"]) {
            let _ = write!(
                h,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                identifier(&e["at"]),
                safe(&e["event"]),
                safe(e.get("outcome").unwrap_or(&e["stage"])),
                identifier(&e["attempt_id"]),
                version_label(e)
            );
        }
        h.push_str("</tbody></table></div></details>");
    }
    h.push_str("</section><footer>Generated by Neo · no scripts, no remote resources · regenerate to refresh</footer>");
    include_str!("../assets/escalation-report.html").replace("<!--REPORT-->", &h)
}
fn write_report(root: &Path, html: &str) -> Result<PathBuf, String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(root).map_err(|e| e.to_string())?;
    let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Report directory must be a private real directory".into());
    }
    #[cfg(unix)]
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("Report directory must be mode 0700".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("report-")
        .tempdir_in(root)
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    let path = dir.path().join("report.html");
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(&path).map_err(|e| e.to_string())?;
    file.write_all(html.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    let dir = dir.keep();
    Ok(dir.join("report.html"))
}
pub fn run(args: &[String]) -> Result<(), String> {
    let mut raw = false;
    let mut no_open = false;
    for arg in args {
        match arg.as_str() {
            "--include-raw" => raw = true,
            "--no-open" => no_open = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            _ => return Err(HELP.into()),
        }
    }
    let history = escalation_history::challenges(usize::MAX, "")?;
    let cases = escalation_history::cases(usize::MAX, "")?;
    // Derive reports beside the configured Challenge directory, including
    // isolated test storage; never use a shared /tmp file or serve over HTTP.
    let challenges = crate::escalation_ledger::directory()?;
    let root = challenges
        .parent()
        .ok_or("Missing escalation storage parent")?
        .join("reports");
    let marker = challenges.parent().map(|p| p.join("baseline.json"));
    let baseline = marker
        .filter(|p| {
            fs::symlink_metadata(p)
                .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink() && m.len() <= 16384)
        })
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| {
            v["started_at"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.to_rfc3339())
        });
    let path = write_report(&root, &render(&history, &cases, raw, baseline.as_deref()))?;
    println!("{}", path.display());
    if !no_open {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let status = Command::new(opener)
            .arg(&path)
            .status()
            .map_err(|e| format!("Report generated; cannot open browser: {e}"))?;
        if !status.success() {
            return Err(
                "Report generated; browser open failed. Open the printed local path manually."
                    .into(),
            );
        }
    }
    Ok(())
}
