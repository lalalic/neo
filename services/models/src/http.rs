//! Authenticated loopback HTTP endpoints for generic Responses and Chat API.
use crate::{
    catalog,
    engine::Engine,
    orchestrator::Orchestrator,
    orchestrator_client::Grants,
    sse::{self, Writer},
    store::{codex_id, response_id},
    Result,
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use url::Url;
const MAX_BODY: usize = 48 * 1024 * 1024;
#[derive(Clone)]
pub struct App {
    pub engine: Engine,
    pub token: Arc<String>,
    pub ready: Arc<AtomicBool>,
    pub legacy_origin: Option<String>,
    pub orchestrator: Arc<Orchestrator>,
    pub grants: Grants,
    pub personal: Arc<crate::personal::PersonalModel>,
}
fn header<'a>(r: &'a Request, name: &str) -> Option<&'a str> {
    r.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}
// Generic turn-scoped enforcement transport for clients whose API schema
// cannot add custom JSON fields (e.g. Codex). Auth and existing enforcement
// validation still apply. Reject ambiguity instead of silently overriding.
fn apply_enforcement_header(input: &mut Value, headers: &[&str]) -> Result<()> {
    if headers.is_empty() {
        return Ok(());
    }
    if headers.len() != 1 || input.get("enforcement_context").is_some() {
        return Err("conflicting enforcement context".into());
    }
    let raw = headers[0].as_bytes();
    if raw.is_empty()
        || raw.len() > 8192
        || raw.len() % 2 != 0
        || !raw.iter().all(u8::is_ascii_hexdigit)
    {
        return Err("invalid enforcement context header".into());
    }
    let bytes: Vec<u8> = raw
        .chunks_exact(2)
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII hex"), 16)
                .expect("validated hex")
        })
        .collect();
    let text = String::from_utf8(bytes).map_err(|_| "invalid enforcement context UTF-8")?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err("invalid enforcement context control character".into());
    }
    let body = input.as_object_mut().ok_or("invalid request JSON object")?;
    body.insert("enforcement_context".into(), json!(text));
    Ok(())
}
fn valid_resume_token(token: &str, owner: Option<&str>) -> bool {
    token
        .split_once(':')
        .is_some_and(|(thread, nonce)| owner == Some(thread) && codex_id(thread) && codex_id(nonce))
}
fn valid_mvp_run(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}
fn h(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("static header")
}
fn send(r: Request, status: u16, value: Value) {
    let response = Response::from_string(value.to_string())
        .with_status_code(StatusCode(status))
        .with_header(h("Content-Type", "application/json; charset=utf-8"))
        .with_header(h("Cache-Control", "no-store"));
    let _ = r.respond(response);
}
fn error(r: Request, status: u16, message: &str, kind: &str) {
    send(r, status, json!({"error":{"message":message,"type":kind}}))
}
fn raw(r: &mut Request) -> Result<Vec<u8>> {
    if r.body_length().is_some_and(|n| n > MAX_BODY) {
        return Err("request too large".into());
    }
    let mut data = vec![];
    r.as_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > MAX_BODY {
        return Err("request too large".into());
    }
    Ok(data)
}
fn body(r: &mut Request) -> Result<Value> {
    if !header(r, "content-type").is_some_and(|s| s.contains("application/json")) {
        return Err("application/json required".into());
    }
    serde_json::from_slice(&raw(r)?).map_err(|_| "invalid request JSON".into())
}
fn full_text(r: &Value) -> String {
    r["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["content"][0]["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
fn chat(r: &Value, stream: bool, delta: Value, finish: Value) -> Value {
    let id = r["id"].as_str().unwrap_or("resp_unknown");
    let content = if stream {
        json!({"index":0,"delta":delta,"finish_reason":finish})
    } else {
        json!({"index":0,"message":{"role":"assistant","content":full_text(r)},"finish_reason":"stop"})
    };
    let mut result = json!({"id":format!("chatcmpl_{}",id.strip_prefix("resp_").unwrap_or(id)),"object":if stream{"chat.completion.chunk"}else{"chat.completion"},"created":r["created_at"],"model":r["model"],"choices":[content]});
    if !stream {
        result["usage"] = Value::Null
    }
    result
}
/// Explicit chunk framing and flush, rather than tiny_http's buffered
/// response reader, ensures each report is visible immediately.
pub struct Stream {
    writer: Box<dyn Write + Send>,
}
impl Stream {
    pub fn open(r: Request) -> std::io::Result<Self> {
        let mut writer = r.into_writer();
        writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-transform\r\nX-Accel-Buffering: no\r\nTransfer-Encoding: chunked\r\n\r\n")?;
        writer.flush()?;
        Ok(Self { writer })
    }
    pub fn chunk(&mut self, s: &str) -> std::io::Result<()> {
        if s.is_empty() {
            return Ok(());
        }
        write!(self.writer, "{:x}\r\n", s.len())?;
        self.writer.write_all(s.as_bytes())?;
        self.writer.write_all(b"\r\n")?;
        self.writer.flush()
    }
    pub fn finish(mut self) {
        let _ = self.writer.write_all(b"0\r\n\r\n");
        let _ = self.writer.flush();
    }
}
fn stream(r: Request, app: &App, id: &str, chat_path: bool) {
    let Ok(mut out) = Stream::open(r) else { return };
    let mut writer = Writer::default();
    let mut seen = 0;
    let mut started = false;
    let mut last = Instant::now();
    loop {
        let snapshot = app.engine.snapshot(id);
        let value = match snapshot {
            Ok(Some(v)) => v,
            _ => {
                let e = if chat_path {
                    format!(
                        "data: {}\n\n",
                        json!({"error":{"message":"response unavailable","type":"model_error"}})
                    )
                } else {
                    writer.fail(id, "response unavailable")
                };
                let _ = out.chunk(&e);
                break;
            }
        };
        if !chat_path {
            if out.chunk(&writer.update(&value)).is_err() {
                return;
            }
            if writer.terminal {
                break;
            }
        } else {
            if !started {
                if out
                    .chunk(&format!(
                        "data: {}\n\n",
                        chat(&value, true, json!({"role":"assistant"}), Value::Null)
                    ))
                    .is_err()
                {
                    return;
                }
                started = true;
            }
            let content = full_text(&value);
            if content.len() > seen {
                let delta = &content[seen..];
                seen = content.len();
                if out
                    .chunk(&format!(
                        "data: {}\n\n",
                        chat(&value, true, json!({"content":delta}), Value::Null)
                    ))
                    .is_err()
                {
                    return;
                }
            }
            if value["status"] == "completed" {
                let _ = out.chunk(&format!(
                    "data: {}\n\ndata: [DONE]\n\n",
                    chat(&value, true, json!({}), json!("stop"))
                ));
                break;
            }
            if value["status"] == "failed" {
                let _ = out.chunk(&format!(
                    "data: {}\n\n",
                    json!({"error":{"message":value["error"]["message"],"type":"model_error"}})
                ));
                break;
            }
        }
        if last.elapsed() >= Duration::from_secs(12) {
            if out.chunk(": keepalive\n\n").is_err() {
                return;
            }
            last = Instant::now();
        }
        thread::sleep(Duration::from_millis(100));
    }
    out.finish()
}
fn proxy(mut r: Request, origin: &str, token: &str) {
    let target = format!("{origin}{}", r.url());
    let method = r.method().as_str().to_owned();
    let content_type = header(&r, "content-type").map(str::to_owned);
    let data = match raw(&mut r) {
        Ok(v) => v,
        Err(e) => {
            error(r, 400, &e, "invalid_request_error");
            return;
        }
    };
    let agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(90)))
        .build()
        .new_agent();
    let response = if method == "GET" {
        agent
            .get(&target)
            .header("Authorization", format!("Bearer {token}"))
            .call()
    } else {
        let req = ureq::http::Request::builder()
            .method(method.as_str())
            .uri(&target)
            .header("Authorization", format!("Bearer {token}"))
            .header(
                "Content-Type",
                content_type.as_deref().unwrap_or("application/json"),
            )
            .body(data);
        match req {
            Ok(req) => agent.run(req),
            Err(_) => {
                error(r, 400, "invalid upstream request", "invalid_request_error");
                return;
            }
        }
    };
    match response {
        Ok(mut upstream) => {
            let status = upstream.status().as_u16();
            if (300..400).contains(&status) {
                error(r, 502, "upstream redirects disallowed", "upstream_error");
                return;
            }
            let ct = upstream
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_owned();
            let mut bytes = vec![];
            if upstream
                .body_mut()
                .as_reader()
                .take(128 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .is_err()
                || bytes.len() > 128 * 1024 * 1024
            {
                error(r, 502, "provider unavailable", "upstream_error");
                return;
            }
            let _ = r.respond(
                Response::from_data(bytes)
                    .with_status_code(StatusCode(status))
                    .with_header(h("Content-Type", &ct))
                    .with_header(h("Cache-Control", "no-store")),
            );
        }
        Err(_) => error(r, 502, "provider unavailable", "upstream_error"),
    }
}
fn orch_error(r: Request, e: &str) {
    let status = if e == "requestId conflict" || e.starts_with("event cursor expired") {
        409
    } else if ["unavailable", "not verified", "retention capacity"]
        .iter()
        .any(|x| e.contains(x))
    {
        503
    } else {
        400
    };
    send(r, status, json!({"error":{"message":e}}));
}
fn orchestrator(mut r: Request, app: &App, url: &Url) {
    let o = &app.orchestrator;
    let path = url.path();
    let result: Result<(u16, Value)> = match (r.method(), path) {
        (&Method::Get, "/orchestrator-chat/health") => {
            let mut v = o.health();
            v["modelApi"] = json!("available");
            Ok((if v["ready"] == true { 200 } else { 503 }, v))
        }
        (&Method::Get, "/orchestrator-chat/apns") => o.mobile_apns_request_ids().map(|v| (200, v)),
        (&Method::Get, "/orchestrator-chat/pending") => {
            let id = url
                .query_pairs()
                .find(|(k, _)| k == "requestId")
                .map(|(_, v)| v.into_owned());
            let sprite_observer = url.query_pairs().any(|(k, v)| k == "view" && v == "sprite");
            o.pending_for(id.as_deref(), sprite_observer)
                .map(|v| (200, v))
        }
        (&Method::Post, "/orchestrator-chat/messages") => body(&mut r).and_then(|v| {
            if header(&r, "idempotency-key").is_none()
                || header(&r, "idempotency-key") != v["requestId"].as_str()
            {
                return Err("Idempotency-Key must match requestId".into());
            }
            o.submit(&v).map(|v| (202, v))
        }),
        (&Method::Post, "/orchestrator-chat/attachments") => {
            body(&mut r).and_then(|v| o.upload(&v)).map(|v| (200, v))
        }
        (&Method::Post, "/orchestrator-chat/ack") => body(&mut r)
            .and_then(|v| o.ack(v["deliveryId"].as_str().ok_or("invalid deliveryId")?))
            .map(|v| (200, v)),
        (&Method::Get, "/orchestrator-chat/events") => {
            let query = url
                .query_pairs()
                .find(|(k, _)| k == "cursor")
                .map(|(_, v)| v.into_owned());
            let raw = header(&r, "last-event-id")
                .or(query.as_deref())
                .unwrap_or("0");
            let cursor = raw.parse::<u64>().ok().filter(|_| {
                raw.len() <= 16
                    && (raw == "0" || !raw.starts_with('0'))
                    && raw.bytes().all(|b| b.is_ascii_digit())
            });
            let Some(mut cursor) = cursor else {
                orch_error(r, "invalid event cursor");
                return;
            };
            let mut events = match o.events_after(cursor) {
                Ok(v) => v,
                Err(e) => {
                    orch_error(r, &e);
                    return;
                }
            };
            let sprite_observer = url.query_pairs().any(|(k, v)| k == "view" && v == "sprite");
            let Ok(mut out) = Stream::open(r) else { return };
            let mut heartbeat = Instant::now();
            loop {
                for raw_event in events {
                    let v = crate::orchestrator::event_for_audience(&raw_event, sprite_observer);
                    let Some(id) = v["id"].as_u64() else {
                        out.finish();
                        return;
                    };
                    let status = v["status"].as_str().unwrap_or("unknown");
                    let name = if status == "queued" {
                        "accepted"
                    } else {
                        status
                    };
                    if out
                        .chunk(&format!("id: {id}\nevent: message.{name}\ndata: {v}\n\n"))
                        .is_err()
                    {
                        return;
                    }
                    cursor = id;
                }
                if heartbeat.elapsed() >= Duration::from_secs(15) {
                    if out.chunk(": keepalive\n\n").is_err() {
                        return;
                    }
                    heartbeat = Instant::now();
                }
                thread::sleep(Duration::from_millis(250));
                events = match o.events_after(cursor) {
                    Ok(v) => v,
                    Err(_) => {
                        out.finish();
                        return;
                    }
                };
            }
        }
        _ => Ok((404, json!({"error":{"message":"not found"}}))),
    };
    match result {
        Ok((status, v)) => send(r, status, v),
        Err(e) => orch_error(r, &e),
    }
}
pub fn handle(mut r: Request, app: &App) {
    let expected = format!("Bearer {}", app.token);
    if !header(&r, "authorization").is_some_and(|s| equal(s.as_bytes(), expected.as_bytes())) {
        error(r, 401, "unauthorized", "authentication_error");
        return;
    }
    let url = match Url::parse(&format!("http://127.0.0.1{}", r.url())) {
        Ok(v) => v,
        Err(_) => {
            error(r, 400, "invalid URL", "invalid_request_error");
            return;
        }
    };
    let path = url.path();
    if path == "/neo-model/v1/responses" && r.method() == &Method::Post {
        app.personal.handle(r);
        return;
    }
    if path.starts_with("/neo-model/") {
        error(r, 404, "not found", "invalid_request_error");
        return;
    }
    if path.starts_with("/orchestrator-chat/") {
        orchestrator(r, app, &url);
        return;
    }
    if r.method() == &Method::Get && path == "/v1/models" {
        send(
            r,
            200,
            catalog::list(url.query_pairs().any(|(k, _)| k == "client_version")),
        );
        return;
    }
    // Read-only release gate evidence scoped to a random, explicit test run.
    // The ordinary public Responses API never exposes private correlation fields.
    if r.method() == &Method::Get && path == "/internal/models/mvp-evidence" {
        let run = header(&r, "x-neo-mvp-run").filter(|s| valid_mvp_run(s));
        let Some(run) = run.map(str::to_owned) else {
            error(
                r,
                400,
                "release test run identity required",
                "invalid_request_error",
            );
            return;
        };
        let result = app.engine.store.transaction().and_then(|tx| tx.responses());
        match result {
            Ok(rows) => send(
                r,
                200,
                json!({"data":rows.into_iter().filter(|row| row["mvpRun"] == run).collect::<Vec<_>>()}),
            ),
            Err(e) => error(r, 500, &e, "internal_error"),
        }
        return;
    }
    if r.method() == &Method::Get {
        if let Some(id) = path
            .strip_prefix("/v1/responses/")
            .filter(|s| response_id(s))
        {
            match app.engine.snapshot(id) {
                Ok(Some(v)) => send(r, 200, sse::public(&v)),
                Ok(None) => {
                    if let Some(origin) = &app.legacy_origin {
                        proxy(r, origin, &app.token)
                    } else {
                        error(
                            r,
                            404,
                            "response expired or unknown",
                            "invalid_request_error",
                        )
                    }
                }
                Err(e) => error(r, 500, &e, "internal_error"),
            }
            return;
        }
    }
    if path.starts_with("/api/v2/rodin") || matches!(path, "/api/v2/status" | "/api/v2/download") {
        if let Some(origin) = &app.legacy_origin {
            proxy(r, origin, &app.token)
        } else {
            error(r, 503, "configured provider unavailable", "upstream_error")
        }
        return;
    }
    let chat_path = path == "/v1/chat/completions";
    if r.method() != &Method::Post || !(chat_path || path == "/v1/responses") {
        error(r, 404, "not found", "invalid_request_error");
        return;
    }
    if !app.ready.load(Ordering::Acquire) {
        error(
            r,
            503,
            "Events Bus reply subscription unavailable",
            "model_error",
        );
        return;
    }
    let mut input = match body(&mut r) {
        Ok(v) => v,
        Err(e) => {
            error(r, 400, &e, "invalid_request_error");
            return;
        }
    };
    if chat_path {
        input["input"] = input["messages"].clone();
    }
    input.as_object_mut().map(|m| {
        m.remove("_neoMvpRun");
        m.remove("_neoResumeToken");
    });
    if let Some(run) = header(&r, "x-neo-mvp-run").filter(|s| valid_mvp_run(s)) {
        input["_neoMvpRun"] = json!(run);
    }
    let ids = r
        .headers()
        .iter()
        .filter(|h| {
            h.field.as_str().as_str().eq_ignore_ascii_case("thread-id")
                || h.field.as_str().as_str().eq_ignore_ascii_case("thread_id")
        })
        .map(|h| h.value.as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if ids.windows(2).any(|w| w[0] != w[1]) {
        error(
            r,
            400,
            "conflicting Codex Thread headers",
            "invalid_request_error",
        );
        return;
    }
    let owner = ids.first().copied().map(str::to_owned);
    if owner.as_deref().is_some_and(|s| !codex_id(s)) {
        error(
            r,
            400,
            "invalid Codex Thread header",
            "invalid_request_error",
        );
        return;
    }
    if owner.is_none() && (header(&r, "session-id").is_some() || header(&r, "session_id").is_some())
    {
        error(
            r,
            400,
            "Codex Thread ID required; session-id is not a Thread identity",
            "invalid_request_error",
        );
        return;
    }
    let resume_headers = r
        .headers()
        .iter()
        .filter(|h| {
            h.field
                .as_str()
                .as_str()
                .eq_ignore_ascii_case("x-neo-resume-token")
        })
        .map(|h| h.value.as_str())
        .collect::<Vec<_>>();
    if !resume_headers.is_empty() {
        match resume_headers.as_slice() {
            [token] if !chat_path && valid_resume_token(token, owner.as_deref()) => {
                input["_neoResumeToken"] = json!(token);
            }
            _ => {
                error(
                    r,
                    400,
                    "invalid Codex resume ownership token",
                    "invalid_request_error",
                );
                return;
            }
        }
    }
    let single_envelope = header(&r, "x-neo-orchestrator-grant").is_some();
    let files = if let Some(grant) = header(&r, "x-neo-orchestrator-grant") {
        if chat_path {
            error(
                r,
                403,
                "unauthorized private /v1 request",
                "authentication_error",
            );
            return;
        }
        match app.grants.take(grant, owner.as_deref()) {
            Ok(v) => v,
            Err(_) => {
                error(
                    r,
                    403,
                    "unauthorized private /v1 request",
                    "authentication_error",
                );
                return;
            }
        }
    } else {
        vec![]
    };
    let enforcement_headers = r
        .headers()
        .iter()
        .filter(|h| {
            h.field
                .as_str()
                .as_str()
                .eq_ignore_ascii_case("x-neo-enforcement-context")
        })
        .map(|h| h.value.as_str())
        .collect::<Vec<_>>();
    if let Err(e) = apply_enforcement_header(&mut input, &enforcement_headers) {
        error(r, 400, &e, "invalid_request_error");
        return;
    }
    let streaming = input["stream"].as_bool().unwrap_or(false);
    let admitted = match app
        .engine
        .start_for(input, owner.as_deref(), files, single_envelope)
    {
        Ok(v) => v,
        Err(e) => {
            if streaming {
                if let Ok(mut out) = Stream::open(r) {
                    let msg = if chat_path {
                        format!(
                            "data: {}\n\n",
                            json!({"error":{"message":e,"type":"model_error"}})
                        )
                    } else {
                        Writer::default().fail("unknown", &e)
                    };
                    let _ = out.chunk(&msg);
                    out.finish()
                }
            } else {
                error(r, if chat_path { 502 } else { 400 }, &e, "model_error")
            }
            return;
        }
    };
    if streaming {
        stream(r, app, &admitted.id, chat_path)
    } else if chat_path {
        match app.engine.wait(&admitted.id) {
            Ok(v) => send(r, 200, chat(&v, false, Value::Null, Value::Null)),
            Err(e) => error(r, 502, &e, "model_error"),
        }
    } else {
        send(
            r,
            if admitted.initial["status"] == "completed" {
                200
            } else {
                202
            },
            sse::public(&admitted.initial),
        )
    }
}
pub fn serve(server: Server, app: App) -> Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    for request in server.incoming_requests() {
        if active.fetch_add(1, Ordering::AcqRel) >= 128 {
            active.fetch_sub(1, Ordering::AcqRel);
            error(request, 503, "gateway at capacity", "model_error");
            continue;
        }
        let app = app.clone();
        let active = active.clone();
        thread::spawn(move || {
            struct Guard(Arc<AtomicUsize>);
            impl Drop for Guard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _guard = Guard(active);
            handle(request, &app);
        });
    }
    Ok(())
}

#[cfg(test)]
mod resume_token_tests {
    use super::*;
    #[test]
    fn token_is_bound_to_exact_codex_owner() {
        let owner = "01a237f6-3fdf-7751-8af3-e3e0a648faa4";
        let token = format!("{owner}:01a237f6-3fdf-7751-8af3-e3e0a648faa5");
        assert!(valid_resume_token(&token, Some(owner)));
        assert!(!valid_resume_token(&token, None));
        assert!(!valid_resume_token(
            &token,
            Some("01a237f6-3fdf-7751-8af3-e3e0a648faa6")
        ));
        assert!(!valid_resume_token(
            &format!("{owner}:invalid"),
            Some(owner)
        ));
    }
}
