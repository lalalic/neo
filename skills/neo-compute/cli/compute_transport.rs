//! Provider-independent Neo Compute v1 HTTP transport. Every transfer is
//! size-bounded and output publication is atomic create-if-absent.
use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    env,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
const MAX_OUTPUT: u64 = 2 * 1024 * 1024 * 1024;
#[derive(Clone)]
pub struct Endpoint {
    pub origin: String,
    pub bearer: Option<String>,
}
impl Endpoint {
    pub fn hf(job: &str) -> Result<Self, String> {
        if job.len() != 24 || !job.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid HF Job ID for Compute proxy".into());
        }
        let token = env::var("HF_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                let path = env::var_os("HF_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        PathBuf::from(env::var("HOME").unwrap_or_default())
                            .join(".cache/huggingface")
                    })
                    .join("token");
                fs::read_to_string(path)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .ok_or("Hugging Face token not configured on this host")?;
        Ok(Self {
            origin: format!("https://{job}--8000.hf.jobs"),
            bearer: Some(token),
        })
    }
    pub fn local(port: u16) -> Result<Self, String> {
        if port == 0 {
            return Err("Invalid local Compute service port".into());
        }
        Ok(Self {
            origin: format!("http://127.0.0.1:{port}"),
            bearer: None,
        })
    }
    fn agent(timeout: Duration) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .new_agent()
    }
    fn url(&self, path: &str) -> Result<String, String> {
        if !path.starts_with('/') || path.contains(['#', '?']) || path.contains("..") {
            return Err("Invalid Compute HTTP resource path".into());
        }
        Ok(format!("{}{}", self.origin, path))
    }
    fn get(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let url = self.url(path)?;
        let agent = Self::agent(timeout);
        let mut req = agent.get(&url);
        if let Some(token) = &self.bearer {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        let reply = req
            .call()
            .map_err(|_| "Compute service HTTP request failed")?;
        if !reply.status().is_success() {
            return Err(format!("Compute service {path} HTTP {}", reply.status()));
        }
        Ok(reply)
    }
    fn post(
        &self,
        path: &str,
        payload: &[u8],
        content_type: &str,
        timeout: Duration,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let url = self.url(path)?;
        let agent = Self::agent(timeout);
        let mut req = agent.post(&url).header("Content-Type", content_type);
        if let Some(token) = &self.bearer {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        let reply = req
            .send(payload)
            .map_err(|_| "Compute service upload failed")?;
        if !reply.status().is_success() {
            return Err(format!("Compute service {path} HTTP {}", reply.status()));
        }
        Ok(reply)
    }
    fn read_json(mut response: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
        response
            .body_mut()
            .with_config()
            .limit(128 * 1024)
            .read_json()
            .map_err(|_| "Invalid Compute service JSON result".into())
    }
    pub fn json_get(&self, path: &str, timeout: Duration) -> Result<Value, String> {
        Self::read_json(self.get(path, timeout)?)
    }
    pub fn json_post(
        &self,
        path: &str,
        body: &[u8],
        content_type: &str,
        timeout: Duration,
    ) -> Result<Value, String> {
        Self::read_json(self.post(path, body, content_type, timeout)?)
    }
    fn encode_name(name: &str) -> Result<&str, String> {
        if !regex::Regex::new(r"^[A-Za-z][A-Za-z0-9_-]{0,63}(?:\.[A-Za-z0-9]{1,10})?$")
            .expect("constant file binding name")
            .is_match(name)
        {
            return Err("Invalid Compute input/output name".into());
        }
        Ok(name)
    }
    fn output(&self, name: &str, location: &Path, timeout: Duration) -> Result<Value, String> {
        let name = Self::encode_name(name)?;
        let mut response = self.get(&format!("/outputs/{name}"), timeout)?;
        let length = response
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|size| *size > 0 && *size <= MAX_OUTPUT)
            .ok_or("Compute output size invalid")?;
        if fs::symlink_metadata(location).is_ok() {
            return Err("Output already exists".into());
        }
        let parent = location
            .parent()
            .filter(|path| path.is_dir())
            .ok_or("Output directory missing")?;
        let temp = parent.join(format!(".neo-compute-part-{}", uuid::Uuid::new_v4()));
        let mut open = OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        open.mode(0o600);
        let mut file = open.open(&temp).map_err(|e| e.to_string())?;
        let result = (|| {
            let mut source = response.body_mut().as_reader().take(length + 1);
            let count = std::io::copy(&mut source, &mut file)
                .map_err(|_| "Compute output download failed")?;
            if count != length {
                return Err("Compute output truncated or exceeded declared size".into());
            }
            file.flush()
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            fs::hard_link(&temp, location)
                .map_err(|_| "Output already exists or could not be published")?;
            Ok(json!({"name":name,"path":location,"bytes":length}))
        })();
        drop(file);
        let _ = fs::remove_file(temp);
        result
    }
}
pub fn run_service(
    endpoint: &Endpoint,
    inputs: &[Value],
    outputs: &[Value],
    deadline: Instant,
) -> Result<Vec<Value>, String> {
    let readiness = std::cmp::min(
        deadline
            .checked_sub(Duration::from_secs(45))
            .unwrap_or(deadline),
        Instant::now() + Duration::from_secs(420),
    );
    run_service_with_readiness(endpoint, inputs, outputs, deadline, readiness)
}

fn time_left(deadline: Instant, limit: Duration) -> Result<Duration, String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("Compute service timed out".into());
    }
    Ok(remaining.min(limit))
}

/// Classify the runtime's bounded private log without returning any raw
/// provider text, input paths, tokens, or URLs. A category is not a diagnosis.
fn failure_detail(status: &Value) -> String {
    let log = status["log"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let category = if log.contains("cuda out of memory") || log.contains("outofmemoryerror") {
        "GPU memory exhausted"
    } else if log.contains("401 client error")
        || log.contains("403 client error")
        || log.contains("gatedrepoerror")
        || log.contains("repositorynotfounderror")
    {
        "model asset access rejected"
    } else if log.contains("readtimeout")
        || log.contains("connecttimeout")
        || log.contains("connectionerror")
        || log.contains("connection reset")
        || log.contains("temporary failure in name resolution")
    {
        "workload network or model download failed"
    } else if log.contains("modulenotfounderror") || log.contains("importerror") {
        "workload dependency unavailable"
    } else if log.contains("did not return the original frame size")
        || log.contains("result duration does not match")
        || log.contains("final clip duration mismatch")
    {
        "model output failed dimension or duration verification"
    } else if log.contains("no face") || log.contains("no facial landmarks") {
        "face detection did not produce usable landmarks"
    } else if log.contains("timeoutexpired") {
        "workload subprocess timed out"
    } else if log.contains("filenotfounderror") || log.contains("no such file or directory") {
        "workload input or model asset missing"
    } else {
        "workload exited without a recognized failure category"
    };
    let code = status["exitCode"]
        .as_i64()
        .filter(|n| (0..=255).contains(n));
    format!(
        "Compute service reported failure: {category}{}; raw task logs suppressed",
        code.map(|n| format!(" (exit {n})")).unwrap_or_default()
    )
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[test]
    fn failure_categories_never_echo_sensitive_workload_logs() {
        for (log, category) in [
            (
                "CUDA out of memory. /private/owner.mov token=private",
                "GPU memory exhausted",
            ),
            (
                "requests.exceptions.ReadTimeout https://secret.invalid",
                "workload network or model download failed",
            ),
            (
                "ModuleNotFoundError: private",
                "workload dependency unavailable",
            ),
            (
                "MuseTalk result duration does not match the voice",
                "model output failed dimension or duration verification",
            ),
            (
                "unrecognized secret",
                "without a recognized failure category",
            ),
        ] {
            let msg = failure_detail(&json!({"phase":"failed","exitCode":1,"log":log}));
            assert!(msg.contains(category));
            assert!(msg.contains("exit 1"));
            assert!(
                !msg.contains("private") && !msg.contains("secret") && !msg.contains("https://")
            );
        }
    }
}

/// Called after HF reports an allocated job; the caller sets the startup
/// cutoff from the original lease deadline. Vast retains its existing cap.
pub fn run_service_with_readiness(
    endpoint: &Endpoint,
    inputs: &[Value],
    outputs: &[Value],
    deadline: Instant,
    readiness: Instant,
) -> Result<Vec<Value>, String> {
    let readiness = readiness.min(deadline);
    let mut ready = false;
    let mut last = "no health response".to_string();
    while let Ok(timeout) = time_left(readiness, Duration::from_secs(8)) {
        match endpoint.json_get("/health", timeout) {
            Ok(s) if s["ok"] == true && s["service"] == "neo-gpu-v1" => {
                ready = Instant::now() < readiness;
                break;
            }
            Ok(_) => last = "health response did not match neo-gpu-v1".into(),
            // Endpoint errors omit response bodies and authorization headers.
            Err(e) => last = e,
        }
        thread::sleep(
            Duration::from_secs(2).min(readiness.saturating_duration_since(Instant::now())),
        );
    }
    if !ready {
        return Err(format!(
            "Compute service readiness deadline reached; last health check: {last}"
        ));
    }
    eprintln!("Compute service ready; uploading authorized inputs");
    for binding in inputs {
        let name = binding["name"].as_str().ok_or("Invalid input binding")?;
        let path = binding["file"].as_str().ok_or("Missing input file")?;
        let meta = fs::symlink_metadata(path).map_err(|_| "Input unavailable")?;
        if !meta.is_file()
            || meta.file_type().is_symlink()
            || meta.len() == 0
            || meta.len() > 64 * 1024 * 1024
        {
            return Err("Compute input must be a 1..64MiB regular file".into());
        }
        let data = fs::read(path).map_err(|_| "Cannot read authorized Compute input")?;
        let name = Endpoint::encode_name(name)?;
        let info = endpoint.json_post(
            &format!("/inputs/{name}"),
            &data,
            "application/octet-stream",
            time_left(deadline, Duration::from_secs(90))?,
        )?;
        if info["bytes"].as_u64() != Some(data.len() as u64) {
            return Err("Incomplete Compute upload".into());
        }
    }
    eprintln!("Compute input transfer complete; starting workload");
    endpoint.json_post(
        "/start",
        b"{}",
        "application/json",
        time_left(deadline, Duration::from_secs(20))?,
    )?;
    let mut transient_errors = 0;
    loop {
        if Instant::now() + Duration::from_secs(45) >= deadline {
            return Err("Compute service timed out".into());
        }
        let status =
            match endpoint.json_get("/status", time_left(deadline, Duration::from_secs(20))?) {
                Ok(v) => {
                    transient_errors = 0;
                    v
                }
                Err(_e) if transient_errors < 3 => {
                    transient_errors += 1;
                    eprintln!("Temporary Compute status error; querying the same workload again");
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
                Err(e) => return Err(e),
            };
        match status["phase"].as_str() {
            Some("completed") => break,
            Some("running") => thread::sleep(Duration::from_secs(2)),
            Some("failed") => return Err(failure_detail(&status)),
            _ => return Err("Compute service reported invalid phase".into()),
        }
    }
    eprintln!("Compute workload completed; downloading output");
    let mut result = Vec::new();
    for binding in outputs {
        let name = binding["name"].as_str().ok_or("Invalid output binding")?;
        let target = PathBuf::from(
            binding["file"]
                .as_str()
                .ok_or("Invalid output destination")?,
        );
        result.push(endpoint.output(
            name,
            &target,
            time_left(deadline, Duration::from_secs(90))?,
        )?);
    }
    Ok(result)
}
