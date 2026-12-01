//! Controlled revision requests for an existing, privately bound Project Run.
//! Relay owns revision Tasks, idempotency and dependency-revision workflow.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

const HELP: &str = "Usage: neo project rerun --job JOB --from NODE [--input TEXT] [--request-id ID] [--dry-run]\n\nRequests a controlled revision on the existing completed Project Run Job. Relay owns DAG validation, revision Tasks, idempotency and lifecycle. Reuse the same --request-id after an uncertain response; without one, Neo generates an ID and includes it in success and Relay error output. Dry-run validates without changing Run files or the binding.\n";

#[derive(Default)]
struct Options {
    job: Option<String>,
    from: Option<String>,
    input: Option<String>,
    request_id: Option<String>,
    dry_run: bool,
}

fn parse(args: &[String]) -> Result<Option<Options>, String> {
    let mut parsed = Options::default();
    let mut seen = std::collections::HashSet::new();
    let mut i = 0;
    while i < args.len() {
        let raw = &args[i];
        if matches!(raw.as_str(), "--help" | "-h") {
            if args.len() != 1 {
                return Err("help cannot be combined with options".into());
            }
            print!("{HELP}");
            return Ok(None);
        }
        if raw == "--dry-run" {
            if !seen.insert("--dry-run") {
                return Err("--dry-run may be specified only once".into());
            }
            parsed.dry_run = true;
            i += 1;
            continue;
        }
        let (key, inline) = raw
            .split_once('=')
            .map_or((raw.as_str(), None), |(key, value)| (key, Some(value)));
        if !matches!(key, "--job" | "--from" | "--input" | "--request-id") || !seen.insert(key) {
            return Err(format!("unknown or duplicate project rerun option: {raw}"));
        }
        let value = if let Some(value) = inline {
            value.to_owned()
        } else {
            i += 1;
            args.get(i).cloned().unwrap_or_default()
        };
        if value.is_empty() || (key != "--input" && value.starts_with('-')) {
            return Err(format!("{key} requires a nonempty value"));
        }
        match key {
            "--job" => parsed.job = Some(value),
            "--from" => parsed.from = Some(value),
            "--input" => parsed.input = Some(value),
            "--request-id" => parsed.request_id = Some(value),
            _ => unreachable!(),
        }
        i += 1;
    }
    let job = parsed
        .job
        .as_deref()
        .ok_or("project rerun requires --job JOB")?;
    if !valid_id(job) {
        return Err("--job must be a valid Relay Job identifier".into());
    }
    let node = parsed
        .from
        .as_deref()
        .ok_or("project rerun requires --from NODE")?;
    if node.trim() != node || node.is_empty() || node.chars().any(char::is_control) {
        return Err("--from requires a nonempty exact node name".into());
    }
    if let Some(id) = parsed.request_id.as_deref() {
        if id.len() > 128 || !valid_id(id) {
            return Err(
                "--request-id must be 1–128 ASCII letters, digits, dots, underscores or hyphens"
                    .into(),
            );
        }
    }
    Ok(Some(parsed))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.bytes().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn valid_task_id(id: &str) -> bool {
    id.parse::<u64>()
        .is_ok_and(|value| value > 0 && value.to_string() == id)
}

fn id_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
}

fn find_bound_run(job: &str) -> Result<(String, PathBuf), String> {
    let root = crate::workspace::load()?.neo_root;
    let mut matches = Vec::new();
    for entry in fs::read_dir(&root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let Some(project) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let selected = match crate::run_validation::safe_project(&root, &project) {
            Ok(project) => project,
            Err(_) => continue,
        };
        let git_root = Command::new("git")
            .args([
                "-C",
                selected.project.to_str().ok_or("invalid project path")?,
                "rev-parse",
                "--show-toplevel",
            ])
            .output();
        if !git_root.is_ok_and(|out| {
            out.status.success()
                && PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())
                    .canonicalize()
                    .ok()
                    .as_ref()
                    == Some(&selected.project)
        }) {
            continue;
        }
        let runs = selected.project.join("runs");
        let Ok(runs_real) = runs.canonicalize() else {
            continue;
        };
        if !runs_real.starts_with(&selected.project) {
            continue;
        }
        let Ok(days) = fs::read_dir(&runs_real) else {
            continue;
        };
        for day in days.flatten() {
            if !day.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let mut candidates = vec![day.path()];
            if let Ok(children) = fs::read_dir(candidates[0].clone()) {
                candidates.extend(
                    children
                        .flatten()
                        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                        .map(|e| e.path()),
                );
            }
            for run in candidates {
                let Ok(run_real) = run.canonicalize() else {
                    continue;
                };
                if run_real != run || !run_real.starts_with(&runs_real) {
                    continue;
                }
                let binding = run_real.join(".neo-project-run.json");
                let Ok(meta) = fs::symlink_metadata(&binding) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_file() {
                    continue;
                }
                #[cfg(unix)]
                if {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o077 != 0
                } {
                    continue;
                }
                let Ok(value) = fs::read(&binding).and_then(|bytes| {
                    serde_json::from_slice::<Value>(&bytes).map_err(std::io::Error::other)
                }) else {
                    continue;
                };
                if id_text(&value["jobId"]).as_deref() == Some(job) {
                    matches.push((project.clone(), run_real));
                }
            }
        }
    }
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!(
            "Relay Job {job} has no canonical private Project Run binding under NEO_ROOT"
        )),
        _ => Err(format!(
            "Relay Job {job} has multiple Project Run bindings; refusing to guess"
        )),
    }
}

fn relay_json(args: &[&str]) -> Result<Value, String> {
    crate::run_live::relay(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
}

fn task_rows(value: &Value) -> Vec<&Value> {
    value
        .as_array()
        .or_else(|| value.get("tasks").and_then(Value::as_array))
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn read_private_file(path: &Path, run: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "bound Project Run input is missing or unreadable")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("bound Project Run input is unsafe".into());
    }
    #[cfg(unix)]
    if {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o077 != 0
    } {
        return Err("bound Project Run input is not private".into());
    }
    if path.canonicalize().map_err(|e| e.to_string())?.parent() != Some(run) {
        return Err("bound Project Run input escapes its canonical Run".into());
    }
    fs::read_to_string(path).map_err(|_| "bound Project Run input is missing or unreadable".into())
}

fn verify_binding(project: &str, run: &Path, job: &str) -> Result<String, String> {
    let selected =
        crate::run_validation::safe_project(&crate::workspace::load()?.neo_root, project)?;
    let run = crate::run_validation::validate_run_path(run, &selected)?;
    let run_text = run.to_str().ok_or("invalid canonical Run path")?;
    let files = crate::run_files::paths(&run);
    let meta =
        fs::symlink_metadata(&files.binding).map_err(|_| "Project Run binding is missing")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Project Run binding is unsafe".into());
    }
    #[cfg(unix)]
    if {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o077 != 0
    } {
        return Err("Project Run binding is not private".into());
    }
    let saved: Value =
        serde_json::from_slice(&fs::read(&files.binding).map_err(|e| e.to_string())?)
            .map_err(|_| "Project Run binding is unreadable")?;
    if saved["schemaVersion"] != 1
        || saved["project"] != project
        || saved["runPath"] != run_text
        || id_text(&saved["jobId"]).as_deref() != Some(job)
        || saved["repository"] != project
        || saved["evidence"] != files.evidence.to_string_lossy().as_ref()
        || saved["objective"] != files.objective.to_string_lossy().as_ref()
        || saved["taskInput"] != files.task_input.to_string_lossy().as_ref()
        || saved["output"] != files.output.to_string_lossy().as_ref()
    {
        return Err("bound Project Run identity or immutable file paths are invalid".into());
    }
    let input = read_private_file(&files.task_input, &run)?;
    let (dag, graph) =
        crate::run_dry::selected_graph(&selected, saved["dag"].as_str(), Some(&run))?;
    if dag.as_deref() != saved["dag"].as_str() {
        return Err("bound Project Run Graph selection is invalid".into());
    }
    let graph = fs::read_to_string(graph)
        .map_err(|_| "bound Project Run Graph is missing or unreadable")?;
    let initial_task = saved["taskId"]
        .as_str()
        .ok_or("bound initial Coordinator Task ID is invalid")?
        .to_owned();
    if !valid_task_id(&initial_task) {
        return Err("bound initial Coordinator Task ID is invalid".into());
    }
    let job_data = relay_json(&["job", "show", "--repo", project, "--id", job])?;
    if id_text(&job_data["id"]).as_deref() != Some(job)
        || job_data["repository"] != project
        || job_data["projectRoot"] != selected.project.to_string_lossy().as_ref()
        || !matches!(job_data["state"].as_str(), Some("COMPLETED" | "ACTIVE"))
    {
        return Err(
            "Relay Job is not the completed bound Project Run (or an idempotent active replay)"
                .into(),
        );
    }
    let tasks = relay_json(&["task", "list", "--repo", project, "--id", job])?;
    let task = task_rows(&tasks)
        .into_iter()
        .find(|task| {
            id_text(
                task.get("id")
                    .or_else(|| task.get("taskId"))
                    .unwrap_or(&Value::Null),
            )
            .as_deref()
                == Some(initial_task.as_str())
        })
        .ok_or("initial Project Run Coordinator Task is missing from Relay")?;
    if task["input"] != input
        || task["agentGraph"] != graph
        || task["output"]["kind"] != "file"
        || task["output"]["path"] != saved["output"]
    {
        return Err("initial Coordinator does not match immutable Project Run input, Graph and output binding".into());
    }
    Ok(initial_task)
}

pub fn run(args: &[String]) -> Result<Option<Value>, String> {
    let Some(options) = parse(args)? else {
        return Ok(None);
    };
    let job = options.job.as_deref().expect("validated job");
    let (project, run) = find_bound_run(job)?;
    let coordinator = verify_binding(&project, &run, job)?;
    let request_id = options
        .request_id
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let mut argv = vec![
        "project".to_owned(),
        "rerun".to_owned(),
        "--id".into(),
        job.into(),
        "--repo".into(),
        project,
        "--from".into(),
        options.from.expect("validated node"),
        "--request-id".into(),
        request_id.clone(),
    ];
    if let Some(input) = options.input {
        argv.extend(["--input".into(), input]);
    }
    if options.dry_run {
        argv.push("--dry-run".into());
    }
    let mut response = crate::run_live::relay(&argv)
        .map_err(|e| format!("{e}; request-id={request_id}; retry with this same --request-id"))?;
    let invalid = |reason: &str| {
        format!("{reason}; request-id={request_id}; retry with this same --request-id")
    };
    if id_text(&response["jobId"]).as_deref() != Some(job) {
        return Err(invalid(
            "Relay rerun response selected a different or missing Job",
        ));
    }
    let state = response
        .get("state")
        .or_else(|| response.get("status"))
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("Relay rerun response omitted state/status"))?;
    if state.is_empty() || state.chars().any(char::is_control) {
        return Err(invalid(
            "Relay rerun response contained an invalid state/status",
        ));
    }
    if options.dry_run {
        if response.get("taskId").is_some_and(|v| !v.is_null()) {
            return Err(invalid(
                "Relay dry-run unexpectedly returned a revision taskId",
            ));
        }
    } else {
        let task_id = response
            .get("taskId")
            .and_then(id_text)
            .ok_or_else(|| invalid("Relay rerun response omitted revision taskId"))?;
        if task_id == coordinator || !valid_task_id(&task_id) {
            return Err(invalid(
                "Relay rerun response taskId is not a new revision Task",
            ));
        }
    }
    response["requestId"] = json!(request_id);
    Ok(Some(response))
}
