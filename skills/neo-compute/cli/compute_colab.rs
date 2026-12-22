//! Offline, authenticated, one-shot notebook exchange. Never provisions Colab,
//! exposes an endpoint, polls, or executes a remote notebook.
use crate::compute;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const WORKER: &str = include_str!("../colab/worker.py");
const LIMIT: usize = 64 * 1024 * 1024;
const WIRE_LIMIT: usize = 128 * 1024 * 1024;
const PROTOCOL: &str = "neo-gpu-v1";

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn mac(key: &[u8; 32], data: &[u8]) -> String {
    // RFC 2104 HMAC-SHA256, fixed 256-bit random key.
    let mut inner = [0x36u8; 64];
    let mut outer = [0x5cu8; 64];
    for (i, b) in key.iter().enumerate() {
        inner[i] ^= b;
        outer[i] ^= b;
    }
    let digest = Sha256::new()
        .chain_update(inner)
        .chain_update(data)
        .finalize();
    hex(&Sha256::new()
        .chain_update(outer)
        .chain_update(digest)
        .finalize())
}
fn seal(value: &Value, key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let raw = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    serde_json::to_vec(&json!({"payload":STANDARD.encode(&raw),"mac":mac(key,&raw)}))
        .map_err(|e| e.to_string())
}
fn unseal(wire: &[u8], key: &[u8; 32]) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(wire).map_err(|_| "Invalid Colab envelope")?;
    let raw = STANDARD
        .decode(v["payload"].as_str().ok_or("Missing payload")?)
        .map_err(|_| "Invalid Colab payload encoding")?;
    let expected = mac(key, &raw);
    let actual = v["mac"].as_str().ok_or("Missing authentication tag")?;
    if actual.len() != expected.len()
        || actual
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            != 0
    {
        return Err("Colab result authentication failed".into());
    }
    serde_json::from_slice(&raw).map_err(|_| "Invalid Colab payload".into())
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "Missing Colab file")?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() == 0
        || meta.len() > limit as u64
    {
        return Err("Invalid Colab file size or type".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.is_empty() || data.len() > limit {
        return Err("Colab file size exceeded".into());
    }
    Ok(data)
}
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    opts.mode(0o600);
    opts.open(path)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .map_err(|e| e.to_string())
}
fn notebook(source: &str) -> Result<Vec<u8>, String> {
    let cell = |code: &str| json!({"cell_type":"code","execution_count":null,"metadata":{},"outputs":[],"source":code.lines().map(|l|format!("{l}\n")).collect::<Vec<_>>()});
    // The workload is deliberately visible as source in its own cell before execution.
    let script = format!(
        "WORKLOAD_SOURCE = {}\nprint(WORKLOAD_SOURCE)",
        serde_json::to_string(source).map_err(|e| e.to_string())?
    );
    let worker = format!("{}\n", WORKER);
    let run = r#"from google.colab import files
from getpass import getpass
uploaded = files.upload()
if len(uploaded) != 1:
    raise ValueError("Select exactly one Neo request.json")
token = getpass("Neo job token (from token.txt): ")
try:
    result = execute(next(iter(uploaded.values())), token, WORKLOAD_SOURCE)
finally:
    del token
Path("neo-result.json").write_bytes(result)
files.download("neo-result.json")"#;
    serde_json::to_vec_pretty(&json!({"nbformat":4,"nbformat_minor":0,
        "metadata":{"kernelspec":{"display_name":"Python 3","language":"python","name":"python3"}},
        "cells":[{"cell_type":"markdown","metadata":{},"source":["# Neo Compute — interactive job\n","Review the workload and run cells manually. Use only permitted workloads and a free CPU runtime for the fixture. Do not purchase credits, create deepfakes, or use this as a remote service. Disconnect/delete runtime after downloading. Do not share the token."]},cell(&script),cell(&worker),cell(run)]})).map_err(|e|e.to_string())
}
pub fn prepare(plan: &Value) -> Result<Value, String> {
    let dir = PathBuf::from(plan["colabJob"].as_str().ok_or("Missing --colab-job")?);
    let script = read(
        Path::new(
            plan["colabScript"]
                .as_str()
                .ok_or("Missing --colab-script")?,
        ),
        256 * 1024,
    )?;
    let source = std::str::from_utf8(&script).map_err(|_| "Colab adapter must be UTF-8 Python")?;
    let mut inputs = serde_json::Map::new();
    let mut total = 0;
    for binding in plan["inputs"].as_array().ok_or("Missing inputs")? {
        let data = read(
            Path::new(binding["file"].as_str().ok_or("Invalid input")?),
            LIMIT,
        )?;
        total += data.len();
        if total > LIMIT {
            return Err("Colab total input limit is 64 MiB".into());
        }
        inputs.insert(
            binding["name"].as_str().ok_or("Invalid input name")?.into(),
            json!(STANDARD.encode(data)),
        );
    }
    let outputs = plan["outputs"].as_array().ok_or("Missing outputs")?;
    let names = outputs
        .iter()
        .map(|b| b["name"].clone())
        .collect::<Vec<_>>();
    let id = uuid::Uuid::new_v4().to_string();
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|_| "Colab random token unavailable")?;
    let request = seal(
        &json!({"service":PROTOCOL,"kind":"colab-request","jobId":id,
        "scriptSha256":hex(&Sha256::digest(&script)),"inputs":inputs,"outputs":names,"maxSeconds":plan["maxSeconds"]}),
        &key,
    )?;
    if request.len() > WIRE_LIMIT {
        return Err("Colab request envelope too large".into());
    }
    let nb = notebook(source)?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder
        .create(&dir)
        .map_err(|e| format!("Colab job directory must be new: {e}"))?;
    let result = (|| {
        write(&dir.join("request.json"), &request)?;
        write(&dir.join("job.ipynb"), &nb)?;
        write(&dir.join("token.txt"), hex(&key).as_bytes())?;
        write(
            &dir.join("receipt.json"),
            &serde_json::to_vec(&json!({"jobId":id,"outputs":outputs}))
                .map_err(|e| e.to_string())?,
        )?;
        Ok(
            json!({"provider":"colab","phase":"awaiting_notebook","jobId":id,"job":dir,
            "notebook":dir.join("job.ipynb"),"request":dir.join("request.json"),"tokenFile":dir.join("token.txt"),
            "notebookUrl":"https://colab.research.google.com/","provisioned":false}),
        )
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}
pub fn collect(args: &[String]) -> Result<Value, String> {
    if args.len() != 4 || args[0] != "--job" || args[2] != "--result" {
        return Err("Usage: neo compute colab collect --job DIR --result FILE".into());
    }
    let dir = Path::new(&args[1]);
    let token = read(&dir.join("token.txt"), 64)?;
    let s = std::str::from_utf8(&token).map_err(|_| "Invalid token")?;
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid token".into());
    }
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| "Invalid token")?;
    }
    let receipt = compute::read_json(&dir.join("receipt.json"), Value::Null)?;
    let result = unseal(&read(Path::new(&args[3]), WIRE_LIMIT)?, &key)?;
    if result["service"] != PROTOCOL
        || result["kind"] != "colab-result"
        || result["phase"] != "completed"
        || !receipt["jobId"].is_string()
        || result["jobId"] != receipt["jobId"]
    {
        return Err("Colab result does not match this job".into());
    }
    let expected = receipt["outputs"].as_array().ok_or("Invalid job receipt")?;
    let files = result["outputs"]
        .as_object()
        .ok_or("Invalid Colab outputs")?;
    if files.len() != expected.len() {
        return Err("Unexpected Colab output set".into());
    }
    let mut staged = Vec::new();
    let mut total = 0;
    let mut paths = std::collections::BTreeSet::new();
    for row in expected {
        let name = row["name"].as_str().ok_or("Invalid receipt name")?;
        let target = PathBuf::from(row["file"].as_str().ok_or("Invalid destination")?);
        let data = STANDARD
            .decode(
                files
                    .get(name)
                    .and_then(Value::as_str)
                    .ok_or("Missing output")?,
            )
            .map_err(|_| "Invalid output encoding")?;
        total += data.len();
        if data.is_empty()
            || total > LIMIT
            || !paths.insert(target.clone())
            || fs::symlink_metadata(&target).is_ok()
        {
            return Err("Invalid output size or destination already exists".into());
        }
        let parent = target
            .parent()
            .filter(|p| p.is_dir())
            .ok_or("Output directory missing")?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        tmp.write_all(&data)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        staged.push((
            tmp,
            target,
            json!({"name":name,"path":row["file"],"bytes":data.len()}),
        ));
    }
    let mut results = Vec::new();
    for (tmp, target, info) in staged {
        tmp.persist_noclobber(target)
            .map_err(|_| "Output destination exists or could not be published")?;
        results.push(info);
    }
    Ok(
        json!({"event":"NEO_GPU_RUN_PASS","provider":"colab","jobId":receipt["jobId"],"outputs":results}),
    )
}
