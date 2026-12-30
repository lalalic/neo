//! Dedicated loopback ingress for the trusted Neo Personal gateway.
use super::{constant, Error};
use base64::{engine::general_purpose::STANDARD, Engine};
use hyper::HeaderMap;
use sha2::{Digest, Sha256};
use std::{net::TcpListener, path::Path};

const HOST: &str = "my.neo.qili2.com";
const HTML: &str = include_str!("../../../personal-seats/live/index.html");
const APP: &str = include_str!("../../../personal-seats/live/app.js");
const LOCALE: &str = include_str!("../../../personal-seats/live/locale.js");
const RICH: &str = include_str!("../../../personal-seats/live/rich.bundle.js");
const CSS: &str = include_str!("../../../personal-seats/web/app.css");

pub(super) struct Gateway {
    local_host: String,
    key: String,
    page: String,
    pub(super) csp: String,
}
pub(super) enum Dispatch {
    Page(String),
    Forward(&'static str, bool),
    Preflight(&'static str),
}
fn cap(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
}
fn field<'a>(headers: &'a HeaderMap, key: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}
fn replace(s: &str, from: &str, to: &str) -> Result<String, Error> {
    if s.matches(from).count() != 1 {
        return Err("Neos gateway asset markers changed".into());
    }
    Ok(s.replacen(from, to, 1))
}
fn remove_region(s: &str, start: &str, end: &str) -> Result<String, Error> {
    let (before, rest) = s
        .split_once(start)
        .ok_or("Neos gateway start marker missing")?;
    let (_, after) = rest
        .split_once(end)
        .ok_or("Neos gateway end marker missing")?;
    Ok(format!("{before}{after}"))
}
impl Gateway {
    pub(super) fn bind(port: u16, file: &Path) -> Result<(TcpListener, Self), Error> {
        if !file.is_absolute() {
            return Err("expected an absolute private gateway key file".into());
        }
        let key = crate::startup::private_hex_key(file, 64)?;
        let socket = TcpListener::bind(("127.0.0.1", port))?;
        socket.set_nonblocking(true)?;
        let value = Self::new(socket.local_addr()?.to_string(), key)?;
        Ok((socket, value))
    }
    fn new(local_host: String, key: String) -> Result<Self, Error> {
        let html = remove_region(HTML, "<main id=\"login\">", "</main>")?;
        let html = replace(&html, "<link rel=\"stylesheet\" href=\"/app.css\">", "")?;
        let html = replace(&html, "<script src=\"/app.js\" defer></script>", "")?;
        let app = remove_region(APP, "by('login-form').onsubmit=", "\n")?;
        let app = replace(
            &app,
            "sessionStorage.getItem('neo-live-session')||''",
            "document.querySelector('meta[name=neo-dots-capability]').content",
        )?;
        let app = replace(&app, "sessionStorage.removeItem('neo-live-session');", "")?;
        let app = app.replace("by('login').hidden=", "if(by('login'))by('login').hidden=");
        let app = replace(&app, "fetch('/owner/'+route,", "fetch('/dots/api/'+route,")?;
        let app = replace(
            &app,
            "signal:AbortSignal.timeout(",
            "credentials:'omit',signal:AbortSignal.timeout(",
        )?;
        let app = replace(
            &app,
            "if(f.status===401&&route!=='login')clear();",
            "if(f.status===401)location.replace('/dots');",
        )?;
        let app = replace(&app, "by('lock').onclick=()=>{if(!busy)clear();};",
            "by('lock').onclick=()=>perform(async()=>{await request('logout',{});location.replace('/personal/login');});")?;
        let script = format!("{RICH}\n{LOCALE}\n{app}");
        if script.to_ascii_lowercase().contains("</script")
            || CSS.to_ascii_lowercase().contains("</style")
            || app.contains("sessionStorage")
        {
            return Err("unsafe Neos gateway bundle".into());
        }
        let page = replace(&html, "</head>", &format!("<style>{CSS}</style></head>"))?;
        let page = replace(
            &page,
            "</body>",
            &format!("<script>{script}</script></body>"),
        )?;
        let hash = |s: &str| STANDARD.encode(Sha256::digest(s.as_bytes()));
        let csp = format!("sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox; default-src 'none'; script-src 'sha256-{}'; style-src 'sha256-{}'; worker-src blob:; img-src blob: https:; media-src https:; connect-src https://{HOST}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'", hash(&script), hash(CSS));
        Ok(Self {
            local_host,
            key,
            page,
            csp,
        })
    }
    pub(super) fn dispatch(
        &self,
        h: &HeaderMap,
        method: &str,
        route: &str,
    ) -> Result<Dispatch, (u16, &'static str)> {
        if !matches!(field(h, "host"), Some(host) if host == HOST || host == self.local_host) {
            return Err((421, "Wrong host"));
        }
        if !field(h, "x-neo-personal-gateway")
            .is_some_and(|given| cap(given) && constant(given, &self.key))
        {
            return Err((401, "Neo gateway required"));
        }
        if route == "/dots" && matches!(method, "GET" | "HEAD") {
            let capability = field(h, "x-neo-dots-capability")
                .filter(|v| cap(v))
                .ok_or((401, "Neo owner sign-in required"))?;
            let page = if method == "HEAD" {
                String::new()
            } else {
                self.page.replacen(
                    "</head>",
                    &format!("<meta name=\"neo-dots-capability\" content=\"{capability}\"></head>"),
                    1,
                )
            };
            return Ok(Dispatch::Page(page));
        }
        if matches!(
            route,
            "/dots/_machine/responses"
                | "/dots/_machine/sprite-concepts"
                | "/dots/_machine/style-workshop"
        ) {
            return if method == "POST" && !h.contains_key("origin") {
                Ok(Dispatch::Forward(
                    if route == "/dots/_machine/responses" {
                        "/owner/model"
                    } else if route == "/dots/_machine/style-workshop" {
                        "/owner/style-workshop"
                    } else {
                        "/owner/sprite-concepts"
                    },
                    true,
                ))
            } else {
                Err((403, "Machine route only"))
            };
        }
        let (inner, expected) = match route {
            "/dots/api/state" => ("/owner/state", "GET"),
            "/dots/api/mobile-agents" => ("/owner/mobile-agents", "GET"),
            "/dots/api/mobile-thread" => ("/owner/mobile-thread", "POST"),
            "/dots/api/answer" => ("/owner/answer", "POST"),
            "/dots/api/steer" => ("/owner/steer", "POST"),
            "/dots/api/delete-steer" => ("/owner/delete-steer", "POST"),
            "/dots/api/delete-archive" => ("/owner/delete-archive", "POST"),
            "/dots/api/close" => ("/owner/close", "POST"),
            "/dots/api/mode" => ("/owner/mode", "POST"),
            "/dots/api/prompt" => ("/owner/api-prompt", "POST"),
            _ => return Err((404, "Not found")),
        };
        if field(h, "origin") != Some("null") {
            return Err((403, "Opaque Dots origin required"));
        }
        if method == "OPTIONS" && field(h, "access-control-request-method") == Some(expected) {
            return Ok(Dispatch::Preflight(expected));
        }
        if method != expected {
            return Err((405, "Wrong method"));
        }
        Ok(Dispatch::Forward(inner, false))
    }
}
