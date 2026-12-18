//! The catalog consumes a trusted, service-owned neo skill list result.
//! Browser and worker text can only select an exact catalog name.
use crate::worker::js_trim;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(Default)]
pub struct Catalog {
    skills: BTreeMap<String, (PathBuf, String)>,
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
        }
    }
    pub fn public(&self) -> Value {
        json!({"skills":self.skills.keys().collect::<Vec<_>>(),
            "skillDescriptions":self.skills.iter().filter(|(_,(_,d))|!d.is_empty())
             .map(|(k,(_,d))|(k,d)).collect::<BTreeMap<_,_>>()})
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
