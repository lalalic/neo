//! Website work is delegated to WebHelm Platform Actions, always --auto-session.
//! No browser tabs, cookies, or site-specific DOM logic live in Roku Service.
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
static NONCE: AtomicU64 = AtomicU64::new(0);

fn temp_file(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "neo-roku-{prefix}-{}-{}",
        std::process::id(),
        NONCE.fetch_add(1, Ordering::Relaxed)
    ))
}
fn cli() -> String {
    std::env::var("WEBHELM_BIN").unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_default();
        let candidate = format!("{home}/.local/bin/webhelm");
        if std::path::Path::new(&candidate).exists() {
            candidate
        } else {
            "webhelm".into()
        }
    })
}
pub fn action(name: &str, config: Option<Value>) -> Result<Value, String> {
    if !["home", "search", "episodes", "resolve"].contains(&name) {
        return Err("Unsupported IYF Action".into());
    }
    let cfg = temp_file("config");
    let out = temp_file("action-output");
    let err = temp_file("action-error");
    let work = (|| {
        if let Some(x) = config {
            fs::write(&cfg, serde_json::to_vec(&x).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
        }
        let stdout = fs::File::create(&out).map_err(|e| e.to_string())?;
        let stderr = fs::File::create(&err).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(cli());
        cmd.args(["platform", "run", "iyf", name, "--auto-session"])
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr);
        if cfg.exists() {
            cmd.arg("--config").arg(&cfg);
        }
        let mut child = cmd
            .spawn()
            .map_err(|_| "WebHelm Action runner unavailable".to_string())?;
        let deadline = Instant::now() + Duration::from_secs(65);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("WebHelm Action timed out".into());
                }
            }
        };
        if !status.success() {
            return Err(format!("IYF {name} Action failed"));
        }
        let result: Value = serde_json::from_slice(&fs::read(&out).map_err(|e| e.to_string())?)
            .map_err(|_| "Invalid WebHelm response".to_string())?;
        let value = result
            .pointer("/result/value")
            .cloned()
            .ok_or("Missing WebHelm result.value")?;
        if value["ok"] != true {
            return Err("Unverified IYF result".into());
        }
        Ok(value)
    })();
    let _ = fs::remove_file(cfg);
    let _ = fs::remove_file(out);
    let _ = fs::remove_file(err);
    work
}
pub fn valid_id(text: &str) -> bool {
    let n = text.len();
    (6..=64).contains(&n)
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
pub fn search(query: &str, pinyin: &crate::Pinyin) -> Result<Vec<Value>, String> {
    let query = query.trim();
    if query.len() > 80 || query.bytes().any(|c| c < 32) {
        return Err("Invalid search query".into());
    }
    if query.is_empty() {
        return Ok(vec![]);
    }
    let wild = query.contains('*') || query.contains('?');
    let clean = query.replace(['*', '?'], "");
    let mut terms = pinyin.candidates(&clean);
    if !terms.iter().any(|t| t == &clean) {
        terms.push(clean.clone());
    }
    let mut items = Vec::new();
    let max = if wild { 5 } else { 6 };
    for term in terms.into_iter().filter(|t| !t.is_empty()).take(max) {
        if let Ok(result) = action("search", Some(json!({"query":term}))) {
            if let Some(matches) = result["matches"].as_array() {
                for item in matches {
                    let id = item["show_id"].as_str().unwrap_or("");
                    let title = item["title"].as_str().unwrap_or("");
                    if valid_id(id)
                        && !title.is_empty()
                        && !items.iter().any(|v: &Value| v["show"] == id)
                    {
                        items.push(json!({"kind":"show","title":title,"show":id,"poster":"",
                            "description":"","category":"搜索结果","year":"","lastKey":""}));
                    }
                }
            }
        }
        if !items.is_empty() && !wild {
            break;
        }
    }
    if wild {
        let home = action("home", None).ok();
        if let Some(home) = home {
            for item in home["items"].as_array().into_iter().flatten() {
                let title = item["title"].as_str().unwrap_or("");
                let id = item["show"].as_str().unwrap_or("");
                if wild_match(query, title, pinyin) && !items.iter().any(|v| v["show"] == id) {
                    items.push(item.clone());
                }
            }
        }
        items.retain(|v| wild_match(query, v["title"].as_str().unwrap_or(""), pinyin));
    }
    items.truncate(150);
    Ok(items)
}
fn wild_match(pattern: &str, target: &str, pinyin: &crate::Pinyin) -> bool {
    let pattern = regex::escape(&pattern.to_lowercase())
        .replace("\\*", ".*")
        .replace("\\?", ".");
    regex::RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .map(|re| re.is_match(&target.to_lowercase()) || re.is_match(&pinyin.latin_title(target)))
        .unwrap_or(false)
}
pub fn resolve(show: &str, episode: Option<&str>) -> Result<String, String> {
    if !valid_id(show) || episode.is_some_and(|id| !valid_id(id)) {
        return Err("Invalid show or episode identifier".into());
    }
    let value = action(
        "resolve",
        Some(json!({"show_id":show,"episode_id":episode.unwrap_or("")})),
    )?;
    let url = value["url"].as_str().ok_or("Missing HLS URL")?;
    let parsed = url::Url::parse(url).map_err(|_| "Invalid HLS URL")?;
    if parsed.scheme() != "https" || !parsed.path().ends_with(".m3u8") {
        return Err("Unsafe media URL".into());
    }
    if let Some(expire) = parsed
        .query_pairs()
        .find(|(k, _)| k == "vendtime")
        .and_then(|(_, v)| v.parse::<u64>().ok())
    {
        if expire <= crate::unix_now() + 90 {
            return Err("Signed URL already expired".into());
        }
    }
    // Verify a genuine playlist from the origin before returning it to Roku.
    let status = Command::new("curl")
        .args([
            "--noproxy",
            "*",
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-time",
            "12",
            "-H",
            "Referer: https://www.iyf.tv/",
            "-H",
            "User-Agent: Mozilla/5.0",
            "--url",
            url,
        ])
        .output()
        .map_err(|_| "CDN probe unavailable")?;
    if !status.status.success() || !status.stdout.starts_with(b"#EXTM3U") {
        return Err("HLS playlist rejected".into());
    }
    Ok(url.to_string())
}
