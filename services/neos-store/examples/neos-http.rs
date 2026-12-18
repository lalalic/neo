//! Synthetic-only loopback compatibility server. Never run against live state.
use neo_neos_store::{
    api, views,
    worker::{self, WorkerError},
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

fn reject(code: u16, text: &'static str) -> (u16, Value) {
    (code, json!({"error":text}))
}
fn constant(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}
fn header<'a>(request: &'a Request, key: &'static str) -> Option<&'a str> {
    let mut values = request.headers().iter().filter(|h| h.field.equiv(key));
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    Some(first.value.as_str())
}
fn random() -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| "random fixture credentials unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Fixture {
    db: Connection,
    host: String,
    origin: String,
    owner: String,
    bridge: String,
    session: String,
}
impl Fixture {
    fn serve(&mut self, r: &mut Request) -> (u16, Value) {
        if !r
            .remote_addr()
            .is_some_and(|x| x.ip().to_string() == "127.0.0.1")
            || header(r, "Host") != Some(&self.host)
        {
            return reject(421, "Wrong loopback host");
        }
        let route = r.url().to_string();
        let seat_auth = header(r, "Authorization")
            .is_some_and(|value| constant(value, &format!("Seat {}", self.session)));
        if r.method() == &Method::Get {
            return match route.as_str() {
                "/health" => (200, json!({"ok":true,"node":"fixture","loopback":true})),
                "/owner/mobile-agents" if seat_auth => convert(views::mobile_agents(&self.db)),
                "/owner/mobile-agents" => reject(401, "Owner sign-in required"),
                _ => reject(404, "Unknown route"),
            };
        }
        if r.method() != &Method::Post || route.contains('?') {
            return reject(405, "Method not allowed");
        }
        if route == "/private/tool" {
            if r.headers().iter().any(|h| h.field.equiv("Origin"))
                || !header(r, "Authorization")
                    .is_some_and(|value| constant(value, &format!("Dot {}", self.bridge)))
            {
                return reject(401, "Private Neo MCP bridge required");
            }
        } else {
            if header(r, "Origin") != Some(&self.origin) {
                return reject(403, "Same-origin owner action required");
            }
            if route != "/owner/login" && !seat_auth {
                return reject(401, "Owner sign-in required");
            }
        }
        if header(r, "Content-Type") != Some("application/json") {
            return reject(422, "Expected JSON");
        }
        if r.body_length().is_none_or(|len| len > 131072) {
            return reject(413, "Fixture body too large");
        }
        let mut bytes = vec![];
        if r.as_reader().take(131073).read_to_end(&mut bytes).is_err() {
            return reject(422, "Invalid request body");
        }
        if bytes.len() > 131072 {
            return reject(413, "Fixture body too large");
        }
        let body: Value = match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => value,
            _ => return reject(422, "Expected JSON object"),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        match route.as_str() {
            "/owner/login" => {
                if !body["key"]
                    .as_str()
                    .is_some_and(|value| constant(value, &self.owner))
                {
                    return reject(401, "Wrong owner access key");
                }
                (200, json!({"session":self.session}))
            }
            "/owner/answer" => convert(worker::owner_text(&mut self.db, "answer", &body, now)),
            "/owner/steer" => convert(worker::owner_text(&mut self.db, "steer", &body, now)),
            "/owner/mode" => convert(api::switch_mode(&mut self.db, &body, now)),
            "/owner/mobile-thread" => convert(views::mobile_thread(&self.db, &body)),
            "/owner/model" => match api::model_request(&mut self.db, &body, now) {
                Ok(pair) => pair,
                Err(error) => convert(Err(error)),
            },
            "/private/tool" => {
                let a = &body["arguments"];
                let res = match (body["name"].as_str(), a["action"].as_str()) {
                    (Some("dot.ask-questions"), Some("open")) => {
                        worker::open_question(&mut self.db, a, now)
                    }
                    (Some("dot.ask-questions"), Some("poll" | "ack")) => {
                        worker::poll_question(&mut self.db, a, now)
                    }
                    (Some("dot.ask-questions"), Some("api-poll")) => {
                        api::worker_poll(&mut self.db, a, now)
                    }
                    (Some("dot.report"), _) if a.get("api").is_some() => {
                        api::worker_report(&mut self.db, a, now)
                    }
                    (Some("dot.report"), _) => worker::report(&mut self.db, a, now),
                    _ => return reject(404, "Unsupported fixture tool call"),
                };
                convert(res)
            }
            _ => reject(404, "Unknown route"),
        }
    }
}
fn convert(result: Result<Value, WorkerError>) -> (u16, Value) {
    match result {
        Ok(value) => (200, value),
        Err(WorkerError::Reject(code, msg)) => reject(code, msg),
        Err(_) => reject(500, "Private service error"),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("fixture database path is required")?;
    let test_db = Path::new(&path);
    if test_db.file_name().and_then(|x| x.to_str()) != Some("synthetic-parity.db") {
        return Err("test tool requires a synthetic-parity.db".into());
    }
    let db = Connection::open_with_flags(
        test_db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let mut fixture = Fixture {
        origin: format!("http://{host}"),
        host,
        db,
        owner: random()?,
        bridge: random()?,
        session: random()?,
    };
    // This pipe is scoped to the local fixture and contains only disposable keys.
    println!(
        "{}",
        json!({"origin":fixture.origin,"owner":fixture.owner,"bridge":fixture.bridge})
    );
    for mut request in server.incoming_requests() {
        let (status, body) = fixture.serve(&mut request);
        let reply = Response::from_string(body.to_string())
            .with_status_code(StatusCode(status))
            .with_header(
                Header::from_bytes("Content-Type", "application/json").expect("fixed header"),
            )
            .with_header(Header::from_bytes("Cache-Control", "no-store").expect("fixed header"));
        let _ = request.respond(reply);
    }
    Ok(())
}
