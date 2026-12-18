//! Hyper drives the request future until response or TCP peer disconnect.
//! Each parked question holds only a bounded response channel, never a SQL lock.
use super::{body_cap, clock, reject, Backend, Error, WireRequest, CSP};
use crate::{startup, worker};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header,
    http::request::Parts,
    server::conn::http1,
    service::service_fn,
    Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::HashMap,
    convert::Infallible,
    io::{Cursor, Read},
    net::SocketAddr,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{oneshot, Semaphore},
    task::LocalSet,
};

struct Wire {
    parts: Parts,
    remote: SocketAddr,
    route: String,
    length: Option<usize>,
    bytes: Cursor<Bytes>,
}
impl WireRequest for Wire {
    fn method_name(&self) -> &str {
        self.parts.method.as_str()
    }
    fn route(&self) -> &str {
        &self.route
    }
    fn peer(&self) -> Option<SocketAddr> {
        Some(self.remote)
    }
    fn one_header(&self, key: &'static str) -> Option<&str> {
        let mut values = self.parts.headers.get_all(key).iter();
        let first = values.next()?.to_str().ok()?;
        values.next().is_none().then_some(first)
    }
    fn has_header(&self, key: &'static str) -> bool {
        self.parts.headers.contains_key(key)
    }
    fn length(&self) -> Option<usize> {
        self.length
    }
    fn reader(&mut self) -> &mut dyn Read {
        &mut self.bytes
    }
}
type Reply = (u16, Value);
type HttpReply = Result<Response<Full<Bytes>>, Infallible>;
struct Pending {
    token: u64,
    seat: String,
    run: String,
    result: oneshot::Sender<Reply>,
}
struct State {
    backend: Backend,
    waiters: HashMap<String, Pending>,
    token: u64,
}
type Shared = Rc<RefCell<State>>;
struct Detach {
    state: Shared,
    id: String,
    token: u64,
}
impl Drop for Detach {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        if state
            .waiters
            .get(&self.id)
            .is_some_and(|w| w.token == self.token)
        {
            if let Some(w) = state.waiters.remove(&self.id) {
                if worker::legacy_disconnected(&mut state.backend.db, &w.seat, &w.run, &self.id)
                    .is_err()
                {
                    eprintln!("Neos could not persist a legacy transport detach");
                }
            }
        }
    }
}
impl State {
    fn flush(&mut self) {
        let done: Vec<_> = self
            .waiters
            .iter()
            .filter_map(|(id, w)| {
                match worker::legacy_delivery(&mut self.backend.db, &w.seat, &w.run, id, clock()) {
                    Ok(None) => None,
                    Ok(Some(v)) => Some((id.clone(), (200, v))),
                    Err(_) => Some((
                        id.clone(),
                        reject(
                            503,
                            "Could not deliver saved answer; retry with the same request ID",
                        ),
                    )),
                }
            })
            .collect();
        for (id, reply) in done {
            if let Some(w) = self.waiters.remove(&id) {
                let _ = w.result.send(reply);
            }
        }
    }
    fn hold(
        &mut self,
        seat: &str,
        run: &str,
        id: &str,
    ) -> Result<(u64, oneshot::Receiver<Reply>), Reply> {
        if self.waiters.contains_key(id) {
            return Err(reject(409, "Original question call is still waiting"));
        }
        // One outstanding question per active chat seat. Fail closed if the
        // roster or import unexpectedly permits too many active requests.
        if self.waiters.len() >= 16 {
            return Err(reject(503, "Too many pending transports"));
        }
        self.token = self.token.wrapping_add(1);
        let token = self.token;
        let (send, recv) = oneshot::channel();
        self.waiters.insert(
            id.into(),
            Pending {
                token,
                seat: seat.into(),
                run: run.into(),
                result: send,
            },
        );
        Ok((token, recv))
    }
}
fn response(status: u16, mime: &'static str, body: Bytes) -> HttpReply {
    Ok(Response::builder()
        .status(StatusCode::from_u16(status).expect("known status"))
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header(header::CONTENT_SECURITY_POLICY, CSP)
        .body(Full::new(body))
        .expect("fixed response headers"))
}
fn respond(reply: Reply) -> HttpReply {
    response(
        reply.0,
        "application/json; charset=utf-8",
        Bytes::from(reply.1.to_string()),
    )
}
async fn dispatch(
    req: Request<Incoming>,
    remote: SocketAddr,
    state: Shared,
    reads: Arc<Semaphore>,
) -> HttpReply {
    let (parts, incoming) = req.into_parts();
    // An origin-form path only. The host guard in the common router still
    // applies to assets, worker calls, and private owner operations.
    if parts.uri.scheme().is_some() || parts.uri.authority().is_some() {
        return respond(reject(400, "Invalid route"));
    }
    let Some(route) = parts.uri.path_and_query().map(|p| p.as_str().to_owned()) else {
        return respond(reject(400, "Invalid route"));
    };
    if !route.starts_with('/') || route.starts_with("//") {
        return respond(reject(400, "Invalid route"));
    }
    let length = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|x| x.to_str().ok())
        .and_then(|x| x.parse::<usize>().ok());
    let mut r = Wire {
        parts,
        remote,
        route,
        length,
        bytes: Cursor::new(Bytes::new()),
    };
    {
        let shared = state.borrow();
        if r.one_header("Host") != Some(&shared.backend.host) || !remote.ip().is_loopback() {
            return respond(reject(421, "Wrong loopback host"));
        }
        if let Some((mime, body)) = shared.backend.asset(&r) {
            return response(200, mime, Bytes::from_static(body.as_bytes()));
        }
    }
    if r.method_name() == "POST" {
        let max = body_cap(r.route());
        if r.length.is_none_or(|l| l > max) {
            return respond(reject(413, "Request body too large"));
        }
        {
            use subtle::ConstantTimeEq;
            let constant = |left: &str, right: &str| {
                left.len() == right.len() && bool::from(left.as_bytes().ct_eq(right.as_bytes()))
            };
            let backend = &state.borrow().backend;
            if r.route().starts_with("/private/") {
                if r.has_header("Origin")
                    || !r
                        .one_header("Authorization")
                        .is_some_and(|h| constant(h, &format!("Dot {}", backend.bridge)))
                {
                    return respond(reject(401, "Private Neo MCP bridge required"));
                }
            } else {
                if r.one_header("Origin") != Some(&backend.origin) {
                    return respond(reject(403, "Same-origin owner action required"));
                }
                if r.route() != "/owner/login"
                    && !r
                        .one_header("Authorization")
                        .is_some_and(|h| constant(h, &format!("Seat {}", backend.session)))
                {
                    return respond(reject(401, "Owner sign-in required"));
                }
            }
        }
        let Ok(_read) = reads.try_acquire_owned() else {
            return respond(reject(429, "Too many uploads or requests are in progress"));
        };
        let bytes = match tokio::time::timeout(
            Duration::from_secs(8),
            Limited::new(incoming, max).collect(),
        )
        .await
        {
            Ok(Ok(body)) => body.to_bytes(),
            _ => return respond(reject(422, "Invalid request body")),
        };
        if r.length != Some(bytes.len()) {
            return respond(reject(422, "Invalid request body"));
        }
        r.bytes = Cursor::new(bytes);
        // No await between unlocking the memory budget and parsing the body.
    }
    let reply = {
        let mut current = state.borrow_mut();
        let reply = current.backend.serve(&mut r, true);
        current.flush();
        reply
    };
    let found = if r.route() == "/private/tool" && reply.0 == 200 && reply.1["pending"] == true {
        match (
            reply.1["seatId"].as_str(),
            reply.1["runId"].as_str(),
            reply.1["questionId"].as_str(),
        ) {
            (Some(seat), Some(run), Some(id)) => Some((seat, run, id)),
            _ => None,
        }
    } else {
        None
    };
    let Some((seat, run, id)) = found else {
        return respond(reply);
    };
    let (token, result) = match state.borrow_mut().hold(seat, run, id) {
        Ok(pair) => pair,
        Err(err) => return respond(err),
    };
    // Dropping the Hyper service future removes only this transport. Never
    // retain submitted request bodies or hold the backend across the await.
    drop(r);
    let guard = Detach {
        state,
        id: id.to_owned(),
        token,
    };
    let answer = result.await.unwrap_or_else(|_| {
        reject(
            503,
            "The original question remains saved; retry the same request",
        )
    });
    drop(guard);
    respond(answer)
}
async fn serve(socket: std::net::TcpListener, backend: Backend) -> Result<(), Error> {
    let socket = TcpListener::from_std(socket)?;
    let state = Rc::new(RefCell::new(State {
        backend,
        waiters: HashMap::new(),
        token: 0,
    }));
    let conns = Arc::new(Semaphore::new(32));
    let reads = Arc::new(Semaphore::new(4));
    let mut signals = tokio::time::interval(Duration::from_millis(100));
    let mut clean = tokio::time::interval(Duration::from_secs(60));
    clean.tick().await;
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            _=signals.tick()=>{
                if startup::stopping(){break;}
            }
            _=clean.tick()=>{
                let mut guard = state.borrow_mut();
                let at = clock();
                if guard.backend.uploads.sweep(at).is_err(){eprintln!("Neos attachment cleanup failed");}
                let Backend {studio, db, ..} = &mut guard.backend;
                if let Some(studio) = studio {
                    if studio.reap(db, at).is_err(){eprintln!("Neos Studio cleanup failed");}
                }
            }
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{}
            accepted=socket.accept()=>{
                let (stream,remote)=accepted?;
                let Ok(permit)=conns.clone().try_acquire_owned() else {drop(stream);continue;};
                let state=state.clone();
                let reads=reads.clone();
                tasks.spawn_local(async move {
                    let _permit=permit;
                    let service=service_fn(move |req|dispatch(req,remote,state.clone(),reads.clone()));
                    let mut builder=http1::Builder::new();
                    builder.half_close(false)
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(8));
                    let _=builder.serve_connection(TokioIo::new(stream),service).await;
                });
            }
        }
    }
    {
        let mut s = state.borrow_mut();
        for (id, wait) in s.waiters.drain() {
            let _=wait.result.send((200,json!({"ok":true,"action":"dot.ask-questions","status":"disconnected","questionId":id,"persisted":true})));
        }
    }
    // Give loopback clients a bounded window for the explicit disconnect receipt.
    tokio::time::sleep(Duration::from_millis(50)).await;
    tasks.shutdown().await;
    Ok(())
}
pub(super) fn run(socket: std::net::TcpListener, backend: Backend) -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let local = LocalSet::new();
    local.block_on(&runtime, serve(socket, backend))
}
