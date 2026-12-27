//! Version identifiers for local Escalation records. No endpoint, private
//! model path, credentials or model response content is retained here.
use crate::escalation_contract::Config;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn revision_valid(s: &str) -> bool {
    s == "unknown" || ((s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
fn repository(s: &str) -> bool {
    let (repo, quant) = s.split_once(':').map_or((s, None), |(r, q)| (r, Some(q)));
    repo.split_once('/')
        .is_some_and(|(owner, name)| component(owner) && component(name))
        && quant.is_none_or(component)
}
fn runtime_revision() -> String {
    // Do not read current source HEAD or a mutable activation receipt:
    // an already-running older binary must retain its own installed revision.
    let revision = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .and_then(|p| p.parent()?.parent().map(|root| root.join("manifest.json")))
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["revision"].as_str().map(str::to_owned));
    revision
        .filter(|r| revision_valid(r))
        .unwrap_or_else(|| "unknown".into())
}

pub fn capture(config: Option<&Config>) -> Value {
    let (engine, id, source) = match config {
        Some(c) if c.engine == "external" => {
            ("external", "unknown".to_owned(), "external_unverified")
        }
        Some(c) => {
            if repository(&c.model) {
                (c.engine.as_str(), c.model.clone(), "configured_repository")
            } else if Path::new(&c.model).is_absolute() {
                let name = Path::new(&c.model)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .filter(|v| component(v))
                    .unwrap_or("unknown");
                (c.engine.as_str(), name.to_owned(), "configured_local_file")
            } else {
                (c.engine.as_str(), "unknown".into(), "unknown")
            }
        }
        None => ("unknown", "unknown".into(), "unknown"),
    };
    json!({"runtime_revision":runtime_revision(),"engine":engine,"model_id":id,"model_identity_source":source})
}

pub(crate) fn valid(v: &Value) -> bool {
    if !v.as_object().is_some_and(|o| o.len() == 4) {
        return false;
    }
    let revision = v["runtime_revision"].as_str().unwrap_or("");
    let engine = v["engine"].as_str().unwrap_or("");
    let id = v["model_id"].as_str().unwrap_or("");
    let source = v["model_identity_source"].as_str().unwrap_or("");
    revision_valid(revision)
        && matches!(engine, "llama" | "mlx" | "external" | "unknown")
        && match source {
            "configured_repository" => repository(id),
            "configured_local_file" => component(id),
            "external_unverified" => engine == "external" && id == "unknown",
            "unknown" => id == "unknown",
            _ => false,
        }
}
