//! Private loopback HTTP routing shared by the compatibility fixture and native candidate.
use crate::catalog::Catalog;
use crate::{
    api, lifecycle,
    uploads::Uploads,
    views,
    worker::{self, WorkerError},
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Request, Response, Server, StatusCode};
#[cfg(unix)]
mod gateway;
#[cfg(unix)]
mod native;

trait WireRequest {
    fn method_name(&self) -> &str;
    fn route(&self) -> &str;
    fn peer(&self) -> Option<std::net::SocketAddr>;
    fn one_header(&self, key: &'static str) -> Option<&str>;
    fn has_header(&self, key: &'static str) -> bool;
    fn length(&self) -> Option<usize>;
    fn reader(&mut self) -> &mut dyn Read;
}
impl WireRequest for Request {
    fn method_name(&self) -> &str {
        self.method().as_str()
    }
    fn route(&self) -> &str {
        self.url()
    }
    fn peer(&self) -> Option<std::net::SocketAddr> {
        self.remote_addr().copied()
    }
    fn one_header(&self, key: &'static str) -> Option<&str> {
        let mut values = self.headers().iter().filter(|h| h.field.equiv(key));
        let first = values.next()?;
        values.next().is_none().then_some(first.value.as_str())
    }
    fn has_header(&self, key: &'static str) -> bool {
        self.headers().iter().any(|h| h.field.equiv(key))
    }
    fn length(&self) -> Option<usize> {
        self.body_length()
    }
    fn reader(&mut self) -> &mut dyn Read {
        self.as_reader()
    }
}
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; worker-src blob:; img-src blob: 'self' https:; media-src 'self' https:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'";
fn body_cap(route: &str) -> usize {
    if matches!(route, "/owner/answer" | "/owner/steer") {
        14_050_000
    } else if matches!(route, "/owner/sprite-concepts" | "/owner/style-workshop") {
        1_409_000
    } else {
        131072
    }
}

fn reject(code: u16, text: &'static str) -> (u16, Value) {
    (code, json!({"error":text}))
}
fn constant(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}
fn random() -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| "secure randomness unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Backend {
    db: Connection,
    host: String,
    origin: String,
    owner: String,
    bridge: String,
    session: String,
    uploads: Uploads,
    catalog: Catalog,
    #[cfg(unix)]
    studio: Option<crate::studio::Studio>,
    #[cfg(unix)]
    art: Option<crate::style_workshop::Art>,
}
impl Backend {
    fn asset(&self, r: &impl WireRequest) -> Option<(&'static str, &'static str)> {
        if r.method_name() != "GET"
            || r.one_header("Host") != Some(&self.host)
            || !r.peer().is_some_and(|addr| addr.ip().is_loopback())
        {
            return None;
        }
        let html = include_str!("../../personal-seats/live/index.html");
        let js = concat!(
            include_str!("../../personal-seats/live/rich.bundle.js"),
            "\n",
            include_str!("../../personal-seats/live/locale.js"),
            "\n",
            include_str!("../../personal-seats/live/app.js")
        );
        let css = include_str!("../../personal-seats/web/app.css");
        match r.route() {
            "/" | "/?node=master-live" => Some(("text/html; charset=utf-8", html)),
            "/app.js" => Some(("text/javascript; charset=utf-8", js)),
            "/app.css" => Some(("text/css; charset=utf-8", css)),
            _ => None,
        }
    }

    fn serve(&mut self, r: &mut impl WireRequest, native: bool) -> (u16, Value) {
        if !r.peer().is_some_and(|x| x.ip().to_string() == "127.0.0.1")
            || r.one_header("Host") != Some(&self.host)
        {
            return reject(421, "Wrong loopback host");
        }
        let route = r.route().to_string();
        let seat_auth = r
            .one_header("Authorization")
            .is_some_and(|value| constant(value, &format!("Seat {}", self.session)));
        if r.method_name() == "GET" {
            return match route.as_str() {
                "/health" => (
                    200,
                    json!({"ok":true,"node":if native {"master-live"} else {"fixture"},"loopback":true}),
                ),
                "/owner/state" if seat_auth => {
                    let at = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64;
                    if native {
                        if let Err(err) = crate::runtime::refresh(&mut self.db, at) {
                            return convert(Err(err));
                        }
                    }
                    if native {
                        self.catalog.refresh_installed();
                    }
                    convert(views::owner_state(&self.db, at).map(|mut view| {
                        let catalog = self.catalog.public();
                        view["skills"] = catalog["skills"].clone();
                        view["skillDescriptions"] = catalog["skillDescriptions"].clone();
                        view
                    }))
                }
                "/owner/state" => reject(401, "Owner sign-in required"),
                "/owner/mobile-agents" if seat_auth => {
                    if native {
                        if let Err(err) = crate::runtime::refresh(&mut self.db, clock()) {
                            return convert(Err(err));
                        }
                    }
                    convert(views::mobile_agents(&self.db))
                }
                "/owner/mobile-agents" => reject(401, "Owner sign-in required"),
                _ => reject(404, "Unknown route"),
            };
        }
        if r.method_name() != "POST" || route.contains('?') {
            return reject(405, "Method not allowed");
        }
        if route.starts_with("/private/") {
            if r.has_header("Origin")
                || !r
                    .one_header("Authorization")
                    .is_some_and(|value| constant(value, &format!("Dot {}", self.bridge)))
            {
                return reject(401, "Private Neo MCP bridge required");
            }
        } else {
            if r.one_header("Origin") != Some(&self.origin) {
                return reject(403, "Same-origin owner action required");
            }
            if route != "/owner/login" && !seat_auth {
                return reject(401, "Owner sign-in required");
            }
        }
        if r.one_header("Content-Type") != Some("application/json") {
            return reject(422, "Expected JSON");
        }
        let max = body_cap(&route);
        if r.length().is_none_or(|len| len > max) {
            return reject(413, "Request body too large");
        }
        let mut bytes = vec![];
        if r.reader()
            .take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return reject(422, "Invalid request body");
        }
        if bytes.len() > max {
            return reject(413, "Request body too large");
        }
        let body: Value = match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => value,
            _ => return reject(422, "Expected JSON object"),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        if native
            && matches!(
                route.as_str(),
                "/owner/answer"
                    | "/owner/steer"
                    | "/owner/delete-steer"
                    | "/owner/delete-archive"
                    | "/owner/close"
                    | "/private/register"
                    | "/private/stop"
                    | "/private/terminal"
                    | "/private/recover"
                    | "/owner/mode"
                    | "/owner/api-prompt"
                    | "/owner/mobile-thread"
                    | "/owner/model"
                    | "/owner/model-files"
                    | "/owner/sprite-concepts"
                    | "/owner/style-workshop"
                    | "/private/tool"
            )
        {
            if let Err(err) = crate::runtime::refresh(&mut self.db, now) {
                return convert(Err(err));
            }
        }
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
            "/owner/answer" | "/owner/steer" => {
                let command = route.trim_start_matches("/owner/");
                if native
                    && body["composer"] == 1
                    && body[if command == "answer" {
                        "answer"
                    } else {
                        "text"
                    }]
                    .as_str()
                    .is_some_and(|text| text.starts_with('/'))
                {
                    self.catalog.refresh_installed();
                }
                if body["composer"] == 1 {
                    match self.uploads.stage(&body["attachments"], now) {
                        Ok(batch) => {
                            let field = if command == "answer" {
                                "answer"
                            } else {
                                "text"
                            };
                            let directive = body[field]
                                .as_str()
                                .and_then(|text| self.catalog.expand(text));
                            let result = worker::owner_composed(
                                &mut self.db,
                                command,
                                &body,
                                batch.files(),
                                directive.as_deref(),
                                now,
                            );
                            if result.as_ref().is_ok_and(|out| out["duplicate"] != true) {
                                batch.keep();
                            }
                            convert(result)
                        }
                        Err(err) => convert(Err(err)),
                    }
                } else if command == "answer" && body.get("steerIds").is_some() {
                    convert(worker::continue_with_directions(&mut self.db, &body, now))
                } else {
                    convert(worker::owner_text(&mut self.db, command, &body, now))
                }
            }
            "/owner/delete-steer" => match worker::delete_steer(&mut self.db, &body, now) {
                Ok((value, files)) => match self.uploads.remove(&files) {
                    Ok(()) => (200, value),
                    Err(err) => convert(Err(err)),
                },
                Err(err) => convert(Err(err)),
            },
            "/owner/delete-archive" => match lifecycle::delete_archive(&mut self.db, &body, now) {
                Ok((value, files)) => match self.uploads.remove(&files) {
                    Ok(()) => (200, value),
                    Err(err) => convert(Err(err)),
                },
                Err(err) => convert(Err(err)),
            },
            "/owner/roster" if native => convert(crate::roster::operator(&mut self.db, &body, now)),
            "/owner/close" => convert(lifecycle::close(&mut self.db, &body, now)),
            "/private/register" => convert(lifecycle::register(&mut self.db, &body, now)),
            "/private/intents" => convert(lifecycle::intents(&self.db)),
            "/private/stop" => convert(lifecycle::stop(&mut self.db, &body, now)),
            "/private/terminal" => convert(lifecycle::terminal(&mut self.db, &body, now)),
            "/private/recover" => convert(lifecycle::recover(&mut self.db, &body, now)),
            "/owner/mode" => convert(api::switch_mode(&mut self.db, &body, now)),
            "/owner/api-prompt" => match api::browser_prompt(&mut self.db, &body, now) {
                Ok(reply) => reply,
                Err(e) => convert(Err(e)),
            },
            "/owner/mobile-thread" => convert(views::mobile_thread(&self.db, &body)),
            #[cfg(unix)]
            "/owner/style-workshop" => {
                let Some(art) = &self.art else {
                    return reject(404, "Unknown route");
                };
                match art.request(&mut self.db, &body, now) {
                    Ok(pair) => pair,
                    Err(error) => convert(Err(error)),
                }
            }
            #[cfg(unix)]
            "/owner/sprite-concepts" => {
                let Some(studio) = &mut self.studio else {
                    return reject(404, "Unknown route");
                };
                match studio.request(&mut self.db, &body, now) {
                    Ok(pair) => pair,
                    Err(error) => convert(Err(error)),
                }
            }
            "/owner/model" => {
                #[cfg(unix)]
                if let Some(studio) = &mut self.studio {
                    return match studio.model(&mut self.db, &body, now) {
                        Ok(pair) => pair,
                        Err(error) => convert(Err(error)),
                    };
                }
                match api::model_request(&mut self.db, &body, now) {
                    Ok(pair) => pair,
                    Err(error) => convert(Err(error)),
                }
            }
            // Not on the gateway: only a program of this macOS user reaches it.
            #[cfg(unix)]
            "/owner/model-files" => match api::model_request_with_files(&mut self.db, &body, now) {
                Ok(pair) => pair,
                Err(error) => convert(Err(error)),
            },
            "/private/tool" => {
                let a = &body["arguments"];
                if native && a["seatId"].as_str().is_some_and(crate::roster::is_alias) {
                    return convert(crate::roster::first(&mut self.db, &body["name"], a, now));
                }
                match lifecycle::tool_control(&mut self.db, &body["name"], a, now) {
                    Ok(Some(output)) => return (200, output),
                    Err(err) => return convert(Err(err)),
                    Ok(None) => {}
                }
                if !(a["action"] == "api-poll" || a.get("api").is_some()) {
                    match api::chat_mode_control(&self.db, a) {
                        Ok(Some(output)) => return (200, output),
                        Err(err) => return convert(Err(err)),
                        Ok(None) => {}
                    }
                }
                let res = match (body["name"].as_str(), a["action"].as_str()) {
                    (Some("dot.ask-questions"), Some("open") | None) => {
                        let opened = worker::open_question(&mut self.db, a, now);
                        if a.get("action").is_none() {
                            if let Ok(ref value) = opened {
                                if value["pending"] == true {
                                    return (
                                        200,
                                        json!({"pending":true,"seatId":value["seatId"],
                                        "questionId":value["questionId"],"runId":a["runId"]}),
                                    );
                                }
                            }
                        }
                        opened
                    }
                    (Some("dot.ask-questions"), Some("poll" | "ack")) => {
                        worker::poll_question(&mut self.db, a, now)
                    }
                    (Some("dot.ask-questions"), Some("steer-poll" | "steer-ack")) => {
                        worker::poll_steer(&mut self.db, a, now)
                    }
                    (Some("dot.ask-questions"), Some("api-poll")) => {
                        #[cfg(unix)]
                        if let Some(studio) = &mut self.studio {
                            return convert(studio.poll(&mut self.db, a, now));
                        }
                        api::worker_poll(&mut self.db, a, now)
                    }
                    (Some("dot.report"), _) if a.get("api").is_some() => {
                        #[cfg(unix)]
                        if let Some(studio) = &mut self.studio {
                            return convert(studio.report(&mut self.db, a, now));
                        }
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

type Error = Box<dyn std::error::Error + Send + Sync>;

pub fn run_synthetic() -> Result<(), Error> {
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
    let folder = test_db
        .parent()
        .ok_or("isolated database parent required")?
        .join("uploads");
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let mut fixture = Backend {
        #[cfg(unix)]
        studio: None,
        #[cfg(unix)]
        art: None,
        uploads: Uploads::new(&folder)?,
        catalog: match std::env::var_os("NEOS_SYNTHETIC_CATALOG") {
            Some(path) => Catalog::from_listing(&serde_json::from_slice(&std::fs::read(path)?)?),
            None => Catalog::default(),
        },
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
    run_loop(server, &mut fixture)
}

#[cfg(unix)]
pub fn run_native() -> Result<(), Error> {
    use crate::startup::NativeState;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let parse_port = |port: &std::ffi::OsStr| -> Result<u16, Error> {
        port.to_str()
            .and_then(|value| value.parse().ok())
            .filter(|port| *port >= 1024)
            .ok_or_else(|| "expected an unprivileged loopback port".into())
    };
    let (dir, port, gate) =
        match args.as_slice() {
            [dir, port] => (dir, parse_port(port)?, None),
            [dir, port, gate, key] if port != gate => (
                dir,
                parse_port(port)?,
                Some(gateway::Gateway::bind(parse_port(gate)?, Path::new(key))?),
            ),
            _ => return Err(
                "usage: neos-service PRIVATE_STATE_DIRECTORY PORT [GATEWAY_PORT GATEWAY_KEY_FILE]"
                    .into(),
            ),
        };
    crate::startup::install_shutdown()?;
    let state = NativeState::open(Path::new(dir))?;
    crate::roster::setup(&state.db)?;
    let socket = std::net::TcpListener::bind(("127.0.0.1", port))?;
    socket.set_nonblocking(true)?;
    let host = socket.local_addr()?.to_string();
    let mut backend = Backend {
        art: Some(crate::style_workshop::Art::new(
            &Path::new(dir).canonicalize()?,
        )),
        studio: if std::env::var("NEOS_ENABLE_LOCAL_STUDIO").as_deref() == Ok("1") {
            Some(crate::studio::Studio::new(&Path::new(dir).canonicalize()?)?)
        } else {
            None
        },
        uploads: Uploads::new(&state.uploads)?,
        catalog: Catalog::default(),
        origin: format!("http://{host}"),
        host,
        db: state.db,
        owner: state.owner,
        bridge: state.bridge,
        session: random()?,
    };
    crate::runtime::reconnect(&mut backend.db)?;
    backend.uploads.sweep(clock())?;
    if let Some(studio) = &mut backend.studio {
        studio.reap(&mut backend.db, clock())?;
    }
    // Never print credentials or session tokens in service mode.
    native::run(socket, gate, backend)
}

struct Waiter {
    request: Request,
    seat: String,
    run: String,
}
fn respond(request: Request, status: u16, value: &Value) {
    let reply = Response::from_string(value.to_string())
        .with_status_code(StatusCode(status))
        .with_header(Header::from_bytes("Content-Type", "application/json").expect("fixed type"))
        .with_header(Header::from_bytes("Cache-Control", "no-store").expect("fixed header"))
        .with_header(
            Header::from_bytes("X-Content-Type-Options", "nosniff").expect("fixed header"),
        );
    let _ = request.respond(reply);
}
fn clock() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn flush_legacy(backend: &mut Backend, waiters: &mut HashMap<String, Waiter>) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let resolved:Vec<_>=waiters.iter().filter_map(|(id,wait)|
        match worker::legacy_delivery(&mut backend.db,&wait.seat,&wait.run,id,now) {
            Ok(None)=>None,
            Ok(Some(value))=>Some((id.clone(),200,value)),
            Err(_)=>Some((id.clone(),503,json!({"error":"Could not deliver saved answer; retry with the same request ID"}))),
        }
    ).collect();
    for (id, code, value) in resolved {
        if let Some(wait) = waiters.remove(&id) {
            respond(wait.request, code, &value);
        }
    }
}
fn run_loop(server: Server, backend: &mut Backend) -> Result<(), Error> {
    let mut waiters: HashMap<String, Waiter> = HashMap::new();
    loop {
        let Some(mut request) = server.recv_timeout(std::time::Duration::from_millis(250))? else {
            continue;
        };
        if let Some((mime, body)) = backend.asset(&request) {
            let reply = Response::from_string(body)
                .with_header(Header::from_bytes("Content-Type", mime).expect("fixed type"))
                .with_header(Header::from_bytes("Cache-Control", "no-store").expect("fixed header"))
                .with_header(
                    Header::from_bytes("X-Content-Type-Options", "nosniff").expect("fixed header"),
                )
                .with_header(
                    Header::from_bytes("Content-Security-Policy", CSP).expect("fixed policy"),
                );
            let _ = request.respond(reply);
            continue;
        }

        let (status, body) = backend.serve(&mut request, false);
        let prior = if request.url() == "/private/tool" && status == 200 && body["pending"] == true
        {
            match (
                body["seatId"].as_str(),
                body["runId"].as_str(),
                body["questionId"].as_str(),
            ) {
                (Some(seat), Some(run), Some(id)) => {
                    if waiters.contains_key(id) {
                        respond(
                            request,
                            409,
                            &json!({"error":"Original question call is still waiting"}),
                        );
                    } else {
                        waiters.insert(
                            id.into(),
                            Waiter {
                                request,
                                seat: seat.into(),
                                run: run.into(),
                            },
                        );
                    }
                    None
                }
                _ => Some((request, status, body)),
            }
        } else {
            Some((request, status, body))
        };
        if !waiters.is_empty() {
            flush_legacy(backend, &mut waiters);
        }
        if let Some((request, status, body)) = prior {
            respond(request, status, &body);
        }
    }
}
