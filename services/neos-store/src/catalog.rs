//! The catalog consumes a trusted, service-owned neo skill list result.
//! Browser and worker text can only select an exact catalog name.
use crate::worker::js_trim;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Catalog {
    skills: BTreeMap<String, (PathBuf, String)>,
    next_refresh: Option<Instant>,
}
fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn utf16_limit(s: &str, count: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(count).collect::<Vec<_>>())
}
fn description(s: &str) -> String {
    let mut plain = String::new();
    let mut gap = false;
    for c in utf16_limit(s, 4096).chars() {
        if js_trim(c)
            || matches!(c,'\u{0000}'..='\u{001f}'|'\u{007f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            gap = !plain.is_empty();
            continue;
        }
        if gap {
            plain.push(' ');
            gap = false;
        }
        plain.push(c);
    }
    let end = plain
        .char_indices()
        .find_map(|(i, c)| match c {
            '。' | '！' | '？' => Some(i + c.len_utf8()),
            '.' | '!' | '?' if plain.as_bytes().get(i + 1) == Some(&b' ') => Some(i + 1),
            _ => None,
        })
        .unwrap_or(plain.len());
    let first = &plain[..end];
    if first.chars().count() <= 96 {
        return first.into();
    }
    let cut = first.chars().take(95).collect::<String>();
    let candidate = cut
        .rfind(' ')
        .filter(|index| cut[..*index].encode_utf16().count() >= 64)
        .map_or(cut.as_str(), |i| &cut[..i]);
    candidate.trim_end_matches(js_trim).to_owned() + "…"
}
fn full_skill_path(s: &str) -> bool {
    let p = Path::new(s);
    s.encode_utf16().count() <= 2048
        && p.is_absolute()
        && p.file_name().is_some_and(|v| v == "SKILL.md")
        && !s.chars().any(|c| {
            matches!(
                c,
                '(' | ')' | '【' | '】' | '\u{0000}'..='\u{001f}' | '\u{007f}'
            )
        })
}

impl Catalog {
    pub fn from_listing(listing: &Value) -> Self {
        let Some(entries) = listing.as_array().filter(|v| v.len() <= 1024) else {
            return Self::default();
        };
        let mut rows: BTreeMap<String, BTreeMap<PathBuf, String>> = BTreeMap::new();
        for row in entries {
            let (Some(name), Some(path)) = (
                row["name"].as_str().filter(|x| name_ok(x)),
                row["path"].as_str().filter(|p| full_skill_path(p)),
            ) else {
                continue;
            };
            let descriptions = rows.entry(name.to_ascii_lowercase()).or_default();
            let d = descriptions.entry(path.into()).or_default();
            if d.is_empty() {
                *d = description(row["description"].as_str().unwrap_or_default());
            }
        }
        Self {
            skills: rows
                .into_iter()
                .filter_map(|(name, paths)| {
                    if paths.len() != 1 {
                        return None;
                    }
                    let (p, d) = paths.into_iter().next()?;
                    if p.is_file() {
                        Some((name, (p, d)))
                    } else {
                        None
                    }
                })
                .collect(),
            next_refresh: None,
        }
    }
    pub fn public(&self) -> Value {
        json!({"skills":self.skills.keys().take(256).collect::<Vec<_>>(),
            "skillDescriptions":self.skills.iter().take(256).filter(|(_,(_,d))|!d.is_empty())
             .map(|(k,(_,d))|(k,d)).collect::<BTreeMap<_,_>>()})
    }
    // Called only by the native owner/chat routes, never for health or failed
    // authentication. A catalog failure leaves slash messages untouched.
    pub fn refresh_installed(&mut self) {
        let at = Instant::now();
        if self.next_refresh.is_some_and(|t| t > at) {
            return;
        }
        if let Some(listing) = installed_listing() {
            *self = Self::from_listing(&listing);
            self.next_refresh = Some(at + Duration::from_secs(45));
        } else {
            self.skills.clear();
            self.next_refresh = Some(at + Duration::from_secs(8));
        }
    }

    pub fn expand(&self, text: &str) -> Option<String> {
        if text.len() > 16000 {
            return None;
        }
        let rest = text.strip_prefix('/')?;
        let end = rest.find(js_trim).unwrap_or(rest.len());
        let name = &rest[..end];
        if !name_ok(name) {
            return None;
        }
        let (p, _) = self.skills.get(&name.to_ascii_lowercase())?;
        if !p.is_file() {
            return None;
        }
        let task = rest[end..].trim_start_matches([' ', '\t']);
        let task = task
            .strip_prefix("\r\n")
            .or_else(|| task.strip_prefix('\n'))
            .unwrap_or(task);
        let prefix = format!("【user require use skill ({})】", p.to_str()?);
        let out = if task.is_empty() {
            prefix
        } else {
            format!("{prefix}\n{task}")
        };
        (out.len() <= 16000).then_some(out)
    }
}

// Use only local service configuration and fixed arguments. Never pass
// client-provided executable paths, cwd, arguments, or stdin to the CLI.
fn installed_listing() -> Option<Value> {
    use std::{
        env,
        io::Read,
        process::{Command, Stdio},
    };
    const MAX: usize = 512 * 1024;
    let base = env::var_os("PATH").unwrap_or_default();
    let home = PathBuf::from(env::var_os("HOME")?);
    if !home.is_absolute() {
        return None;
    }
    let candidates = env::var_os("NEO_DOTS_SKILL_CLI")
        .map(PathBuf::from)
        .into_iter()
        .chain([
            PathBuf::from("/opt/homebrew/bin/neo"),
            PathBuf::from("/usr/local/bin/neo"),
        ])
        .chain(
            env::split_paths(&base)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("neo")),
        );
    let bin = candidates.into_iter().find(|p| {
        if !p.is_absolute() {
            return false;
        }
        let Ok(m) = p.metadata() else {
            return false;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            m.is_file() && m.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        m.is_file()
    })?;
    let search = env::join_paths(
        std::iter::once(bin.parent()?.to_path_buf())
            .chain(
                ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"]
                    .into_iter()
                    .map(PathBuf::from),
            )
            .chain(env::split_paths(&base)),
    )
    .ok()?;
    let mut child = Command::new(bin)
        .args(["skill", "list"])
        .current_dir(home)
        .env("PATH", search)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let _reader = std::thread::spawn(move || {
        let mut bytes = vec![];
        if stdout
            .take((MAX + 1) as u64)
            .read_to_end(&mut bytes)
            .is_ok()
        {
            let _ = send.send(bytes);
        }
    });
    let deadline = Instant::now() + Duration::from_millis(2200);
    let output = receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None)
                if output.as_ref().is_some_and(|v| v.len() <= MAX) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let output = output.filter(|o| ok && o.len() <= MAX)?;
    let listing: Value = serde_json::from_slice(&output).ok()?;
    listing.as_array().filter(|a| a.len() <= 1024)?;
    Some(listing)
}
