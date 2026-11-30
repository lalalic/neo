//! Deterministic summaries over the already collected lifecycle and trace data.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn add(map: &mut BTreeMap<String, u64>, key: String, n: u64) {
    *map.entry(key).or_default() += n;
}

fn is_search(part: &str) -> bool {
    let words = part.split_whitespace().collect::<Vec<_>>();
    let Some(first) = words.first().map(|s| s.rsplit('/').next().unwrap_or(s)) else {
        return false;
    };
    matches!(
        first,
        "rg" | "grep" | "egrep" | "fgrep" | "find" | "fd" | "ast-grep"
    ) || (first == "git" && words.get(1) == Some(&"grep"))
}

fn is_edit(part: &str) -> bool {
    let words = part.split_whitespace().collect::<Vec<_>>();
    let Some(first) = words.first().map(|s| s.rsplit('/').next().unwrap_or(s)) else {
        return false;
    };
    matches!(
        first,
        "cp" | "mv" | "rm" | "mkdir" | "rmdir" | "touch" | "tee" | "install"
    ) || (first == "sed"
        && words
            .iter()
            .any(|word| *word == "-i" || word.starts_with("-i")))
        || (first == "perl" && words.iter().any(|word| word.starts_with("-i")))
}

fn call_kind(tool: &str, args: &Value) -> &'static str {
    let name = tool.to_ascii_lowercase();
    if name.contains("search") || name.contains("grep") {
        "search"
    } else if name.contains("edit") || name.contains("patch") || name.contains("write") {
        "edit"
    } else if name.contains("read") || name.contains("view_image") {
        "read"
    } else if name == "exec_command" {
        let parsed = args
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let cmd = args["cmd"]
            .as_str()
            .or_else(|| parsed.as_ref().and_then(|v| v["cmd"].as_str()))
            .unwrap_or("");
        shell_kind(cmd)
    } else {
        "other"
    }
}

pub(super) fn shell_kind(cmd: &str) -> &'static str {
    if cmd
        .split(|c: char| matches!(c, ';' | '|' | '&' | '\n'))
        .any(is_search)
    {
        "search"
    } else if cmd
        .split(|c: char| matches!(c, ';' | '|' | '&' | '\n'))
        .any(is_edit)
    {
        "edit"
    } else if cmd
        .split(|c: char| matches!(c, ';' | '|' | '&' | '\n'))
        .any(|part| {
            let first = part
                .split_whitespace()
                .next()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("");
            matches!(
                first,
                "cat" | "head" | "tail" | "less" | "more" | "sed" | "awk" | "nl" | "jq"
            )
        })
    {
        "read"
    } else {
        "execute"
    }
}

pub(super) fn call_category(call: &Value) -> &'static str {
    if call["searchCommands"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
    {
        return "search";
    }
    match call["commandCategory"].as_str() {
        Some("search") => "search",
        Some("edit") => "edit",
        Some("read") => "read",
        Some("execute") => "execute",
        _ => call_kind(call["tool"].as_str().unwrap_or(""), &call["arguments"]),
    }
}

fn search_commands(call: &Value) -> Vec<String> {
    if let Some(rows) = call["searchCommands"]
        .as_array()
        .filter(|rows| !rows.is_empty())
    {
        return rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    let arguments = call["arguments"].as_str().unwrap_or("");
    let parsed = serde_json::from_str::<Value>(arguments).ok();
    let tool = call["tool"].as_str().unwrap_or("search");
    if tool.to_ascii_lowercase().contains("search")
        || parsed
            .as_ref()
            .is_some_and(|v| v.get("search_query").is_some())
    {
        let query = parsed
            .as_ref()
            .and_then(|v| {
                ["query", "q", "search_query", "searchTerm", "search_term"]
                    .into_iter()
                    .find_map(|key| v.get(key).filter(|value| !value.is_null()))
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string())
                    })
            })
            .unwrap_or_else(|| {
                if arguments.is_empty() {
                    "[query unavailable]".into()
                } else {
                    arguments.to_owned()
                }
            });
        return vec![format!("{tool}: {query}")];
    }
    if call["searchCommands"].is_array() {
        return vec![];
    }
    // arguments are already passed through the trace parser's credential filter.
    let cmd = parsed
        .and_then(|v| v["cmd"].as_str().map(str::to_owned))
        .unwrap_or_default();
    cmd.split(|c: char| matches!(c, ';' | '|' | '&' | '\n'))
        .filter_map(|part| is_search(part).then(|| part.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .collect()
}

fn sorted_counts(map: BTreeMap<String, u64>, key: &str) -> Vec<Value> {
    let mut rows = map
        .into_iter()
        .map(|(name, count)| json!({"name":name,"count":count}))
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| {
        b["count"]
            .as_u64()
            .cmp(&a["count"].as_u64())
            .then_with(|| a[key].as_str().cmp(&b[key].as_str()))
    });
    rows
}

pub(super) fn summarize(attempts: &[Value]) -> Value {
    let mut calls = 0u64;
    let mut reads = 0u64;
    let mut categories = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut searches = BTreeMap::new();
    let mut tools = BTreeMap::new();
    let mut unknown_calls = attempts.is_empty();
    let mut observed = 0u64;
    let mut input_observed = 0u64;
    let mut output_observed = 0u64;
    let mut cached_observed = 0u64;
    let mut unknown_unique_paths = false;
    let mut file_partial = false;
    let mut durations = 0u64;
    let mut duration_known = !attempts.is_empty();
    let mut input = 0u64;
    let mut output = 0u64;
    let mut cached = 0u64;
    let mut input_known = !attempts.is_empty();
    let mut output_known = !attempts.is_empty();
    let mut cached_known = !attempts.is_empty();
    let mut partial = false;
    let mut attempt_ids = BTreeSet::new();

    for attempt in attempts {
        let id = attempt["executionId"].as_str().unwrap_or_default();
        if !id.is_empty() && !attempt_ids.insert(id) {
            continue;
        }
        if let Some(ms) = attempt["durationMs"].as_u64() {
            durations = durations.saturating_add(ms);
        } else {
            duration_known = false;
        }
        let trace = &attempt["trace"];
        let Some(rows) = trace["calls"].as_array() else {
            unknown_calls = true;
            input_known = false;
            output_known = false;
            cached_known = false;
            partial = true;
            continue;
        };
        observed += 1;
        let valid_usage = trace["malformed"].as_u64().unwrap_or(0) == 0;
        if trace["turnComplete"] == false {
            partial = true;
            file_partial = true;
        }
        if !valid_usage {
            partial = true;
            file_partial = true;
            input_known = false;
            output_known = false;
            cached_known = false;
        }
        for call in rows {
            calls += 1;
            if call["unclassified"] == true {
                file_partial = true;
            }
            add(
                &mut tools,
                call["tool"].as_str().unwrap_or("unknown").to_owned(),
                1,
            );
            add(&mut categories, call_category(call).to_owned(), 1);
            for file in call["files"].as_array().into_iter().flatten() {
                reads += 1;
                let path = file["path"].as_str().unwrap_or("UNKNOWN");
                if path == "UNKNOWN"
                    || path.contains("credential-like evidence withheld")
                    || path.contains("[truncated]")
                {
                    unknown_unique_paths = true;
                    file_partial = true;
                }
                add(&mut files, path.to_owned(), 1);
            }
            for query in search_commands(call) {
                add(&mut searches, query, 1);
            }
        }
        let usage = &trace["tokenUsage"];
        if let Some(i) = usage["input_tokens"].as_u64().filter(|_| valid_usage) {
            input_observed += 1;
            input = input.saturating_add(i);
        } else {
            input_known = false;
        }
        if let Some(o) = usage["output_tokens"].as_u64().filter(|_| valid_usage) {
            output_observed += 1;
            output = output.saturating_add(o);
        } else {
            output_known = false;
        }
        if let Some(c) = usage["cached_input_tokens"]
            .as_u64()
            .filter(|_| valid_usage)
        {
            cached_observed += 1;
            cached = cached.saturating_add(c);
        } else {
            cached_known = false;
        }
    }
    let unique_files = files.len();
    let observed_unique_files = files
        .keys()
        .filter(|p| {
            !p.contains("credential-like evidence withheld")
                && !p.contains("[truncated]")
                && *p != "UNKNOWN"
        })
        .count();
    let token_known = input_known && output_known && cached_known;
    let token_coverage = if token_known {
        "complete"
    } else {
        "partial/UNKNOWN"
    };
    let duration_coverage = if duration_known {
        "complete"
    } else {
        "partial/UNKNOWN"
    };
    let cached_input_percent = if input_known && cached_known && input > 0 {
        json!(cached as f64 * 100.0 / input as f64)
    } else {
        Value::Null
    };
    json!({
        "observedAttempts": observed, "totalAttempts": attempt_ids.len(),
        "observedToolCalls": if observed>0 {json!(calls)} else {Value::Null},
        "observedReads": if observed>0 {json!(reads)} else {Value::Null},
        "observedUniqueFiles": if observed>0 {json!(observed_unique_files)} else {Value::Null},
        "observedSearches": if observed>0 {json!(searches.values().sum::<u64>())} else {Value::Null},
        "observedInputTokens": if input_observed>0 {json!(input)} else {Value::Null},
        "observedOutputTokens": if output_observed>0 {json!(output)} else {Value::Null},
        "observedCachedInputTokens": if cached_observed>0 {json!(cached)} else {Value::Null},
        "toolCalls": if unknown_calls { Value::Null } else { json!(calls) },
        "reads": if unknown_calls { Value::Null } else { json!(reads) },
        "uniqueFiles": if unknown_calls || unknown_unique_paths { Value::Null } else { json!(unique_files) },
        "fileCoverage": if unknown_calls { "partial/UNKNOWN" } else if file_partial { "partial" } else { "observed" },
        "searches": if unknown_calls { Value::Null } else { json!(searches.values().sum::<u64>()) },
        "searchCoverage": if unknown_calls { "partial/UNKNOWN" } else if partial { "partial" } else { "recognized commands/tools only" },
        "durationMs": if duration_known { json!(durations) } else { Value::Null },
        "durationCoverage": duration_coverage,
        "inputTokens": if input_known { json!(input) } else { Value::Null },
        "outputTokens": if output_known { json!(output) } else { Value::Null },
        "cachedInputTokens": if cached_known { json!(cached) } else { Value::Null },
        "cachedInputPercent": cached_input_percent,
        "tokenCoverage": token_coverage,
        "traceCoverage": if unknown_calls { "partial/UNKNOWN" } else if partial { "partial" } else { "observed" },
        "categories": sorted_counts(categories, "name"),
        "tools": sorted_counts(tools, "name"),
        "files": sorted_counts(files, "name"),
        "searchQueries": sorted_counts(searches, "name"),
    })
}

pub(super) fn terminal_task_state(state: &str) -> bool {
    matches!(
        state.to_ascii_lowercase().as_str(),
        "completed"
            | "complete"
            | "succeeded"
            | "success"
            | "failed"
            | "cancelled"
            | "canceled"
            | "skipped"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_invocations_paths_searches_and_tokens() {
        let task = |id: &str, start: &str, end: &str, duration: u64, path: &str, usage: Value| {
            json!({"state":"completed","attempts":[{
            "executionId":id,"startedAt":start,"durationMs":duration,"terminal":{"type":"task.completed","timestamp":end},"trace":{"calls":[
                {"tool":"exec_command","arguments":"{\"cmd\":\"rg needle src\"}","files":[{"path":path}]},
                {"tool":"exec_command","arguments":"{\"cmd\":\"rg needle src\"}","files":[{"path":"/b/file.rs"}]}
            ],"tokenUsage":usage,"malformed":0}}]})
        };
        let a = task(
            "a",
            "2026-01-01T00:00:00Z",
            "2026-01-01T00:00:40Z",
            40_000,
            "/a/file.rs",
            json!({"input_tokens":100,"output_tokens":20,"cached_input_tokens":25}),
        );
        let b = task(
            "b",
            "2026-01-01T00:00:45Z",
            "2026-01-01T00:01:00Z",
            15_000,
            "/b/file.rs",
            json!({"input_tokens":30,"output_tokens":4,"cached_input_tokens":5}),
        );
        let m = summarize(a["attempts"].as_array().unwrap());
        assert_eq!(m["durationMs"], 40_000);
        assert_eq!(m["toolCalls"], 2);
        assert_eq!(m["reads"], 2);
        assert_eq!(m["uniqueFiles"], 2);
        assert_eq!(m["searches"], 2);
        assert_eq!(m["fileCoverage"], "observed");
        assert_eq!(m["searchCoverage"], "recognized commands/tools only");
        assert_eq!(m["inputTokens"], 100);
        assert_eq!(m["cachedInputTokens"], 25);
        assert_eq!(m["cachedInputPercent"], 25.0);
        assert_eq!(
            summarize(b["attempts"].as_array().unwrap())["durationMs"],
            15_000
        );
        let combined = a["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .chain(b["attempts"].as_array().unwrap())
            .cloned()
            .collect::<Vec<_>>();
        let job_metrics = summarize(&combined);
        assert_eq!(job_metrics["toolCalls"], 4);
        assert_eq!(job_metrics["reads"], 4);
        assert_eq!(job_metrics["uniqueFiles"], 2);
        assert_eq!(job_metrics["searches"], 4);
        assert_eq!(job_metrics["inputTokens"], 130);
    }
    #[test]
    fn absent_trace_is_unknown_and_zero_trace_is_zero() {
        let absent = summarize(&[json!({"executionId":"a","trace":{"toolCoverage":"UNKNOWN"}})]);
        assert!(absent["toolCalls"].is_null());
        let zero = summarize(&[
            json!({"executionId":"b","durationMs":0,"trace":{"calls":[],"tokenUsage":{"input_tokens":0,"output_tokens":0,"cached_input_tokens":0}}}),
        ]);
        assert_eq!(zero["toolCalls"], 0);
        assert_eq!(zero["inputTokens"], 0);
        let malformed = summarize(&[
            json!({"executionId":"m","durationMs":0,"trace":{"calls":[],"malformed":1,"tokenUsage":{"input_tokens":10,"output_tokens":2,"cached_input_tokens":1}}}),
        ]);
        assert_eq!(malformed["toolCalls"], 0);
        assert!(malformed["inputTokens"].is_null());
        assert_eq!(malformed["fileCoverage"], "partial");
        assert_eq!(malformed["traceCoverage"], "partial");
        let withheld = summarize(&[
            json!({"executionId":"p","durationMs":0,"trace":{"calls":[{"tool":"cat","files":[{"path":"[credential-like evidence withheld]"}]}],"tokenUsage":null}}),
        ]);
        assert_eq!(withheld["reads"], 1);
        assert!(withheld["uniqueFiles"].is_null());
        assert_eq!(withheld["observedUniqueFiles"], 0);
        assert_eq!(withheld["fileCoverage"], "partial");
    }

    #[test]
    fn mixed_coverage_preserves_observed_lower_bounds() {
        let rows = [
            json!({"executionId":"a","trace":{"calls":[{"tool":"read","files":[{"path":"/a.rs"}]}],"tokenUsage":{"input_tokens":10,"output_tokens":2,"cached_input_tokens":4}}}),
            json!({"executionId":"b","trace":{"toolCoverage":"UNKNOWN"}}),
        ];
        let metrics = summarize(&rows);
        assert!(metrics["toolCalls"].is_null());
        assert_eq!(metrics["observedToolCalls"], 1);
        assert_eq!(metrics["observedUniqueFiles"], 1);
        assert_eq!(metrics["observedInputTokens"], 10);
        assert_eq!(metrics["observedAttempts"], 1);
        assert_eq!(metrics["totalAttempts"], 2);
    }

    #[test]
    fn failed_cancelled_and_retried_attempts_are_counted_once() {
        let attempts = json!([
            {"executionId":"a1","startedAt":"2026-01-01T00:00:00Z","durationMs":40_000,"terminal":{"type":"task.failed","timestamp":"2026-01-01T00:00:40Z"},"trace":{"calls":[],"tokenUsage":{"input_tokens":10,"output_tokens":2,"cached_input_tokens":1}}},
            {"executionId":"a1","startedAt":"2026-01-01T00:00:00Z","durationMs":40_000,"terminal":{"type":"task.failed","timestamp":"2026-01-01T00:00:40Z"},"trace":{"calls":[],"tokenUsage":{"input_tokens":10,"output_tokens":2,"cached_input_tokens":1}}},
            {"executionId":"a2","startedAt":"2026-01-01T00:00:50Z","durationMs":10_000,"terminal":{"type":"task.completed","timestamp":"2026-01-01T00:01:00Z"},"trace":{"calls":[],"tokenUsage":{"input_tokens":20,"output_tokens":3,"cached_input_tokens":4}}}
        ]);
        let task = json!({"state":"completed","attempts":attempts});
        let metrics = summarize(task["attempts"].as_array().unwrap());
        assert_eq!(metrics["durationMs"], 50_000);
        assert_eq!(metrics["inputTokens"], 30);
        assert_eq!(metrics["cachedInputPercent"], 16.666666666666668);
        let cancelled = json!({"state":"cancelled","attempts":[{"executionId":"c","durationMs":15_000,"startedAt":"2026-01-01T00:00:10Z","terminal":{"type":"task.cancelled","timestamp":"2026-01-01T00:00:25Z"}}]});
        assert_eq!(
            summarize(cancelled["attempts"].as_array().unwrap())["durationMs"],
            15_000
        );
        let pending = json!({"state":"pending","attempts":[]});
        assert!(summarize(pending["attempts"].as_array().unwrap())["durationMs"].is_null());
    }

    #[test]
    fn categories_are_stable_for_search_edit_read_and_execute() {
        assert_eq!(
            call_category(&json!({"tool":"exec_command","arguments":"{\"cmd\":\"rg term src\"}"})),
            "search"
        );
        assert_eq!(
            call_category(
                &json!({"tool":"exec_command","arguments":"{\"cmd\":\"sed -i s/a/b/ src.rs\"}"})
            ),
            "edit"
        );
        assert_eq!(
            call_category(&json!({"tool":"exec_command","arguments":"{\"cmd\":\"cat src.rs\"}"})),
            "read"
        );
        assert_eq!(
            call_category(&json!({"tool":"exec_command","arguments":"{\"cmd\":\"cargo test\"}"})),
            "execute"
        );
        let search_tool = json!({"tool":"mcp__browser__search","arguments":"{\"query\":\"distinctive query\"}","searchCommands":[]});
        assert_eq!(call_category(&search_tool), "search");
        assert_eq!(
            search_commands(&search_tool),
            ["mcp__browser__search: distinctive query"]
        );
    }
}
