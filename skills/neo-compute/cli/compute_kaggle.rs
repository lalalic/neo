//! Kaggle is a private, notebook-native ML experiment provider, not a Docker
//! rental or web gateway. Every submission gets its own random notebook slug.
use super::{
    absolute, capture, number, options, parse_bindings, read_json, rx, state_dir, uid,
    write_private_state,
};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MIN_CLI: (u32, u32, u32) = (2, 2, 6);
const MAX_SOURCE: u64 = 4 * 1024 * 1024;
const MAX_OUTPUT: u64 = 256 * 1024 * 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(45);

pub(super) fn selected(args: &[String]) -> bool {
    args.windows(2)
        .any(|w| w[0] == "--provider" && w[1] == "kaggle")
}

pub(super) fn plan(args: &[String]) -> Result<Value, String> {
    let opts = options(
        args,
        &[
            "--provider",
            "--notebook",
            "--owner",
            "--accelerator",
            "--max-seconds",
        ],
        &["--output"],
        &["--allow-run", "--allow-upload", "--dry-run"],
    )?;
    if !opts.pos.is_empty() || opts.get("--provider", "") != "kaggle" {
        return Err(
            "Kaggle requires --provider kaggle --notebook FILE, not a Docker service/image".into(),
        );
    }
    let owner = opts.get("--owner", "");
    if !rx(r"^[a-z0-9][a-z0-9_-]{0,63}$").is_match(owner) {
        return Err("Provide the authenticated Kaggle username via --owner".into());
    }
    let raw = opts
        .values
        .get("--notebook")
        .ok_or("--notebook FILE is required for Kaggle; Docker images are not supported")?;
    let source = absolute(raw)?;
    let kind = match source.extension().and_then(|s| s.to_str()) {
        Some("py") => "script",
        Some("ipynb") => "notebook",
        _ => return Err("Kaggle source must be .py or .ipynb".into()),
    };
    let meta = fs::symlink_metadata(&source).map_err(|_| "Kaggle notebook source not found")?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() == 0
        || meta.len() > MAX_SOURCE
    {
        return Err("Kaggle source must be a regular 1..4MiB file".into());
    }
    // Validate the exact file locally, without executing it or uploading anything.
    let _ = source_bytes(&source, kind)?;
    let requested = opts.get("--accelerator", "cpu");
    let machine = match requested {
        "cpu" => None,
        "t4" => Some("NvidiaTeslaT4"),
        "l4" => Some("NvidiaL4"),
        _ => return Err("Kaggle accelerator must be cpu, t4, or l4".into()),
    };
    let outputs = parse_bindings(&opts.mult("--output"), false)?;
    if outputs.is_empty() {
        return Err("Kaggle requires at least one --output NAME=PATH".into());
    }
    let mut paths = std::collections::BTreeSet::new();
    for binding in &outputs {
        let p = Path::new(binding["file"].as_str().ok_or("Invalid output path")?);
        let parent = p
            .parent()
            .ok_or("Invalid output directory")?
            .canonicalize()
            .map_err(|_| "Invalid output directory")?;
        if !paths.insert(parent.join(p.file_name().ok_or("Invalid output name")?)) {
            return Err("Duplicate local output path".into());
        }
    }
    let seconds = number(
        opts.get("--max-seconds", "1200"),
        "--max-seconds",
        180,
        1800,
    )?;
    Ok(
        json!({"provider":"kaggle", "mode":"notebook_batch", "notebook":source, "kind":kind,
        "owner":owner, "accelerator":requested, "machineShape":machine, "outputs":outputs,
        "maxSeconds":seconds, "private":true, "internet":false, "paid":false,
        "dryRun":opts.flag("--dry-run"), "allowRun":opts.flag("--allow-run"), "allowUpload":opts.flag("--allow-upload")}),
    )
}

fn source_bytes(path: &Path, kind: &str) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "Kaggle notebook source missing")?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() == 0
        || meta.len() > MAX_SOURCE
    {
        return Err("Unsafe Kaggle source".into());
    }
    let bytes = fs::read(path).map_err(|_| "Cannot read Kaggle source")?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_SOURCE {
        return Err("Invalid Kaggle source size".into());
    }
    if kind == "script" {
        std::str::from_utf8(&bytes).map_err(|_| "Python script must be UTF-8")?;
        return Ok(bytes);
    }
    let mut n: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid Jupyter notebook JSON")?;
    if n["nbformat"].as_u64() != Some(4) || !n["cells"].is_array() {
        return Err("Expected Jupyter nbformat 4 notebook".into());
    }
    if let Some(metadata) = n["metadata"].as_object_mut() {
        metadata.remove("kaggle");
    }
    // Old cell outputs can contain unrelated data and aren't part of the experiment.
    for cell in n["cells"].as_array_mut().unwrap() {
        if cell["cell_type"] == "code" {
            cell["outputs"] = json!([]);
            cell["execution_count"] = Value::Null;
        }
    }
    serde_json::to_vec(&n).map_err(|_| "Cannot normalize notebook".into())
}

fn require_cli() -> Result<(), String> {
    if !super::tool_ok("kaggle") {
        return Err("Kaggle CLI missing: install official kaggle >=2.2.6 (uv tool install kaggle), then kaggle auth login".into());
    }
    let text = capture("kaggle", &["--version"], None, CALL_TIMEOUT)?;
    let v = rx(r"(?i)\bkaggle(?:\s+(?:api|cli))?\s+(?:version\s+)?v?(\d+)\.(\d+)\.(\d+)\b")
        .captures(&text)
        .or_else(|| rx(r"(?m)^v?(\d+)\.(\d+)\.(\d+)\s*$").captures(&text))
        .ok_or("Could not verify Kaggle CLI version (need >=2.2.6)")?;
    let ver = (
        v[1].parse().unwrap_or(0),
        v[2].parse().unwrap_or(0),
        v[3].parse().unwrap_or(0),
    );
    if ver < MIN_CLI {
        return Err("Kaggle CLI >=2.2.6 required for pinned version and safe downloads".into());
    }
    Ok(())
}

fn call(args: &[&str], timeout: Duration) -> Result<String, String> {
    capture("kaggle", args, None, timeout).map_err(|_| format!("Kaggle {} failed (check auth, quota, connectivity or provider status); no automatic resubmission", if args.first()==Some(&"kernels") { args.get(1).unwrap_or(&"kernels") } else { args.first().unwrap_or(&"command") }))
}
fn remaining(start: Instant, max: Duration) -> Result<Duration, String> {
    max.checked_sub(start.elapsed()).filter(|d| !d.is_zero()).map(|d| d.min(CALL_TIMEOUT)).ok_or("Kaggle local deadline reached; inspect the saved run and provider status. Provider timeout is separate from queue wait.".into())
}

fn pinned_ref(lease: &Value) -> Result<String, String> {
    let kernel = lease["kernel"]
        .as_str()
        .ok_or("Missing Kaggle kernel identity")?;
    if !rx(r"^[a-z0-9][a-z0-9_-]{0,63}/neo-compute-[a-f0-9]{18}$").is_match(kernel)
        || lease["version"] != 1
    {
        return Err("Kaggle submission identity is unconfirmed; reconcile manually, do not delete or resubmit".into());
    }
    Ok(format!("{kernel}/1"))
}
fn status(lease: &Value, timeout: Duration) -> Result<String, String> {
    let r = pinned_ref(lease)?;
    let text = call(&["kernels", "status", &r], timeout)?;
    let prefix = format!("{r} has status \"");
    let state = text
        .lines()
        .find_map(|l| l.strip_prefix(&prefix)?.strip_suffix('"'))
        .ok_or("Kaggle status receipt not bound to requested version")?;
    let state = state
        .rsplit('.')
        .next()
        .unwrap_or(state)
        .to_ascii_lowercase();
    match state.as_str() {
        "complete"
        | "running"
        | "queued"
        | "new_script"
        | "cancel_requested"
        | "error"
        | "cancel_acknowledged" => Ok(state),
        _ => Err("Unrecognized Kaggle run status; inspect the exact run manually".into()),
    }
}
fn terminal(state: &str) -> bool {
    matches!(state, "complete" | "error" | "cancel_acknowledged")
}

fn load_lease(args: &[String]) -> Result<(PathBuf, Value), String> {
    let opts = options(args, &["--lease"], &[], &[])?;
    if !opts.pos.is_empty() || opts.values.len() != 1 {
        return Err("Use --lease ABSOLUTE_PATH".into());
    }
    let raw = opts.values.get("--lease").ok_or("--lease required")?;
    if !Path::new(raw).is_absolute() {
        return Err("Lease path must be absolute".into());
    }
    let path = super::validate_lease(raw)?;
    let lease = read_json(&path, Value::Null)?;
    if lease["provider"] != "kaggle" {
        return Err("Not a Kaggle lease".into());
    }
    Ok((path, lease))
}

pub(super) fn inspect(args: &[String]) -> Result<Value, String> {
    let (path, lease) = load_lease(args)?;
    if lease["phase"] == "released" {
        return Ok(lease);
    }
    require_cli()?;
    let state = status(&lease, CALL_TIMEOUT)?;
    Ok(
        json!({"provider":"kaggle", "lease":path, "kernel":pinned_ref(&lease)?, "status":state, "terminal":terminal(&state)}),
    )
}

pub(super) fn cleanup(path: &Path, lease: &mut Value) -> Result<String, String> {
    require_cli()?;
    let state = status(lease, CALL_TIMEOUT)?;
    if !terminal(&state) {
        return Err("Kaggle run not terminal; official API does not expose a validated cancel operation. Wait for provider deadline or stop in Kaggle UI. Lease retained.".into());
    }
    // Kaggle delete targets the entire notebook, not the pinned version.
    // Mark compute released only from terminal-version evidence; retain the private
    // notebook so we cannot erase a later owner-created version.
    lease["phase"] = json!("released");
    lease["terminalStatus"] = json!(state);
    lease["notebookRetained"] = json!(true);
    write_private_state(path, lease)?;
    Ok(state)
}

fn deliver(
    plan: &Value,
    lease: &Value,
    work: &Path,
    start: Instant,
    max: Duration,
) -> Result<Vec<Value>, String> {
    let r = pinned_ref(lease)?;
    let outputs = plan["outputs"]
        .as_array()
        .ok_or("Invalid output bindings")?;
    // The official CLI files response carries exact byte sizes. Fail closed on
    // pagination/unknown size or excess total before retrieving any artifact.
    let listing = call(
        &[
            "kernels",
            "files",
            &r,
            "--page-size",
            "200",
            "--format",
            "json",
        ],
        remaining(start, max)?,
    )?;
    let listed: Vec<Value> = serde_json::from_str(&listing).map_err(|_| {
        "Kaggle output listing unavailable or paginated; inspect the pinned version"
    })?;
    let mut sizes = std::collections::BTreeMap::new();
    let mut total = 0u64;
    for binding in outputs {
        let name = binding["name"].as_str().unwrap();
        let mut matches = listed.iter().filter(|v| v["name"] == name);
        let size = matches
            .next()
            .and_then(|v| v["size"].as_u64())
            .filter(|n| *n > 0 && *n <= MAX_OUTPUT)
            .ok_or_else(|| format!("Kaggle missing or oversized declared output {name}"))?;
        if matches.next().is_some() {
            return Err("Duplicate remote output name".into());
        }
        total = total
            .checked_add(size)
            .ok_or("Kaggle output size overflow")?;
        if total > MAX_OUTPUT {
            return Err("Kaggle declared outputs exceed 256MiB combined".into());
        }
        sizes.insert(name, size);
    }
    let pattern = format!(
        "^(?:{})$",
        outputs
            .iter()
            .map(|v| regex::escape(v["name"].as_str().unwrap()))
            .collect::<Vec<_>>()
            .join("|")
    );
    let download = work.join("output");
    fs::create_dir(&download).map_err(|_| "Cannot create private Kaggle download directory")?;
    let download_str = download.to_str().ok_or("Non-UTF8 download path")?;
    call(
        &[
            "kernels",
            "output",
            &r,
            "--path",
            download_str,
            "--file-pattern",
            &pattern,
        ],
        remaining(start, max)?,
    )?;
    // Validate every declared output before creating any destination.
    let mut files = Vec::new();
    for binding in outputs {
        let name = binding["name"].as_str().unwrap();
        let local = PathBuf::from(binding["file"].as_str().unwrap());
        let source = download.join(name);
        let m = fs::symlink_metadata(&source)
            .map_err(|_| format!("Kaggle missing declared output {name}"))?;
        if !m.is_file()
            || m.file_type().is_symlink()
            || m.len() == 0
            || m.len() != sizes[name]
            || local.exists()
        {
            return Err(format!("Invalid output {name}; no overwrite permitted"));
        }
        files.push((name, local, source, m.len()));
    }
    let mut results = Vec::new();
    for (name, local, source, size) in files {
        let mut f = fs::File::open(source).map_err(|_| "Cannot read downloaded output")?;
        let mut tmp =
            tempfile::NamedTempFile::new_in(local.parent().ok_or("Missing output parent")?)
                .map_err(|_| "Cannot stage local output")?;
        let copied = io::copy(&mut f, &mut tmp).map_err(|_| "Cannot copy downloaded output")?;
        if copied != size {
            return Err("Kaggle output changed during copy".into());
        }
        tmp.as_file()
            .sync_all()
            .map_err(|_| "Cannot sync local output")?;
        tmp.persist_noclobber(&local)
            .map_err(|_| "Cannot install output; refusing overwrite")?;
        results.push(json!({"name":name,"file":local,"bytes":size}));
    }
    Ok(results)
}

pub(super) fn execute(plan: &Value) -> Result<Value, String> {
    if plan["allowRun"] != true || plan["allowUpload"] != true {
        return Err("Kaggle requires --allow-run (free quota) and --allow-upload (private notebook source); run --dry-run first".into());
    }
    require_cli()?;
    // Read-only auth/quota probe; do not print account/token data. No submit before success.
    let quota = call(&["quota", "--format", "json"], CALL_TIMEOUT)?;
    if plan["accelerator"] != "cpu" {
        let rows: Value =
            serde_json::from_str(&quota).map_err(|_| "Kaggle GPU free quota cannot be verified")?;
        let hours = rows
            .as_array()
            .and_then(|rows| rows.iter().find(|v| v["resource"] == "GPU"))
            .and_then(|v| v["remaining"].as_str())
            .and_then(|v| v.strip_suffix('h'))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let needed = plan["maxSeconds"].as_u64().unwrap() as f64 / 3600.0;
        if hours.is_none_or(|v| v < needed + 0.01) {
            return Err("Kaggle reported insufficient or unknown GPU quota for this deadline; no paid fallback".into());
        }
    }
    let max = Duration::from_secs(plan["maxSeconds"].as_u64().unwrap());
    let start = Instant::now();
    let id = uid()?;
    let slug = format!("neo-compute-{id}");
    let kernel = format!("{}/{slug}", plan["owner"].as_str().unwrap());
    let source = Path::new(plan["notebook"].as_str().unwrap());
    let kind = plan["kind"].as_str().unwrap();
    let code_file = if kind == "script" {
        "experiment.py"
    } else {
        "experiment.ipynb"
    };
    let tmp = tempfile::tempdir().map_err(|_| "Cannot allocate private Kaggle staging")?;
    // Official CLI creates a local template from its authenticated config;
    // compare username without accessing or printing any credential file.
    let stage_path = tmp.path().to_str().ok_or("Non-UTF8 Kaggle staging path")?;
    call(
        &["kernels", "init", "--path", stage_path],
        remaining(start, max)?,
    )?;
    let template = read_json(&tmp.path().join("kernel-metadata.json"), Value::Null)?;
    let expected = format!(
        "{}/INSERT_KERNEL_SLUG_HERE",
        plan["owner"].as_str().unwrap()
    );
    if template["id"] != expected {
        return Err(
            "Authenticated Kaggle account does not match --owner; nothing submitted".into(),
        );
    }
    fs::write(tmp.path().join(code_file), source_bytes(source, kind)?)
        .map_err(|_| "Cannot stage Kaggle source")?;
    let metadata = json!({"id":kernel,"title":format!("Neo Compute {id}"),"code_file":code_file,
        "language":"python","kernel_type":kind,"is_private":true,"enable_gpu":!plan["machineShape"].is_null(),"enable_tpu":false,"enable_internet":false,
        "dataset_sources":[],"competition_sources":[],"kernel_sources":[],"model_sources":[]});
    fs::write(
        tmp.path().join("kernel-metadata.json"),
        serde_json::to_vec(&metadata).unwrap(),
    )
    .map_err(|_| "Cannot stage private Kaggle metadata")?;
    let lease_path = state_dir()?.join(format!("lease-{id}.json"));
    if lease_path.exists() {
        return Err("Kaggle lease collision".into());
    }
    let mut lease = json!({"provider":"kaggle","phase":"creating","kernel":kernel,"version":Value::Null,"deadline":chrono::Utc::now().timestamp_millis()+max.as_millis() as i64,"requestedAccelerator":plan["accelerator"]});
    write_private_state(&lease_path, &lease)?;
    let result = (|| {
        let path = tmp.path().to_str().ok_or("Non-UTF8 Kaggle staging path")?;
        let seconds = max.as_secs().to_string();
        let mut args = vec!["kernels", "push", "--path", path, "--timeout", &seconds];
        if let Some(machine) = plan["machineShape"].as_str() {
            args.extend(["--accelerator", machine]);
        }
        let response = call(&args, remaining(start, max)?)?;
        let url = format!("https://www.kaggle.com/code/{kernel}");
        let accepted = response.lines().any(|l| {
            l.starts_with("Kernel version 1 successfully pushed.")
                && l.split_whitespace()
                    .last()
                    .is_some_and(|u| u == url || u == format!("{url}/"))
        });
        if !accepted {
            return Err("Kaggle creation receipt not confirmed as new version 1; do not retry or delete automatically".into());
        }
        lease["version"] = json!(1);
        lease["phase"] = json!("submitted");
        write_private_state(&lease_path, &lease)?;
        loop {
            let state = status(&lease, remaining(start, max)?)?;
            if terminal(&state) {
                lease["phase"] = json!("terminal");
                lease["terminalStatus"] = json!(state);
                write_private_state(&lease_path, &lease)?;
                if state != "complete" {
                    return Err(format!("Kaggle run ended: {state}"));
                }
                break;
            }
            std::thread::sleep(Duration::from_secs(10).min(remaining(start, max)?));
        }
        deliver(plan, &lease, tmp.path(), start, max)
    })();
    match result {
        Ok(files) => {
            let state = cleanup(&lease_path, &mut lease).map_err(|e| {
                format!(
                    "Kaggle outputs delivered but terminal state unconfirmed; lease {}: {e}",
                    lease_path.display()
                )
            })?;
            Ok(
                json!({"event":"NEO_COMPUTE_KAGGLE_PASS","provider":"kaggle","kernel":kernel,"version":1,"requestedAccelerator":plan["accelerator"],"outputs":files,"lease":lease_path,"terminalStatus":state,"cleanup":"released","notebookRetained":true}),
            )
        }
        Err(e) => Err(format!(
            "{e}; lease {} retained for reconciliation; no automatic resubmission",
            lease_path.display()
        )),
    }
}
