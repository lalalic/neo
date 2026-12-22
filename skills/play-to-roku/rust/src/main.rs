//! Native Roku Neo HTTP service. No Python interpreter or Node server.
//! Site actions remain in WebHelm; the iPhone remains the photo source.
mod iyf;
mod photos;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const DEMO_MP4: &[u8] = include_bytes!("../assets/demo.mp4");
const SIMULATOR: &str = include_str!("../assets/simulator.html");
const SAMPLE_HLS: &str = "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8";
fn live_catalog() -> Value {
    let path = std::env::var("NEO_ROKU_LIVE_CATALOG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join("Library/Application Support/NeoRoku/live-tv.json")
        });
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .filter(|v| v["items"].is_array())
        .unwrap_or_else(|| json!({"items": []}))
}
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
struct Pinyin {
    phrases: HashMap<String, Vec<String>>,
    chars: HashMap<String, Vec<String>>,
    hanzi: HashMap<String, String>,
}
impl Pinyin {
    fn new() -> Self {
        Self {
            phrases: serde_json::from_str(include_str!("../assets/pinyin-phrases.json"))
                .expect("pinyin phrases"),
            chars: serde_json::from_str(include_str!("../assets/pinyin-chars.json"))
                .expect("pinyin chars"),
            hanzi: serde_json::from_str(include_str!("../assets/hanzi-to-pinyin.json"))
                .expect("hanzi-to-pinyin"),
        }
    }
    fn latin_title(&self, title: &str) -> String {
        let mut output = String::new();
        for character in title.chars() {
            let token = character.to_string();
            if let Some(pinyin) = self.hanzi.get(&token) {
                output.push_str(pinyin)
            } else if character.is_ascii_alphanumeric() {
                output.push(character.to_ascii_lowercase())
            }
        }
        output
    }
    fn candidates(&self, query: &str) -> Vec<String> {
        if !query
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '-')
        {
            return vec![];
        }
        let lower = query.to_lowercase();
        let mut syllables = vec![];
        for word in lower.split([' ', '-']).filter(|w| !w.is_empty()) {
            if self.chars.contains_key(word) {
                syllables.push(word.to_string());
                continue;
            }
            let mut i = 0;
            while i < word.len() {
                let mut pick = None;
                for j in (i + 1..=usize::min(word.len(), i + 7)).rev() {
                    if word.is_char_boundary(j) && self.chars.contains_key(&word[i..j]) {
                        pick = Some(j);
                        break;
                    }
                }
                let Some(j) = pick else { return vec![] };
                syllables.push(word[i..j].into());
                i = j;
                if syllables.len() > 12 {
                    return vec![];
                }
            }
        }
        if syllables.is_empty() {
            return vec![];
        }
        let key = syllables.join(",");
        if let Some(phrases) = self.phrases.get(&key) {
            return phrases.iter().take(5).cloned().collect();
        }
        let mut results = vec![String::new()];
        let mut i = 0;
        while i < syllables.len() {
            let mut segment = None;
            for j in (i + 1..=syllables.len()).rev() {
                if let Some(phrases) = self.phrases.get(&syllables[i..j].join(",")) {
                    segment = Some((j, phrases.iter().take(3).cloned().collect::<Vec<_>>()));
                    break;
                }
            }
            let Some((j, options)) = segment.or_else(|| {
                self.chars
                    .get(&syllables[i])
                    .map(|x| (i + 1, x.iter().take(3).cloned().collect()))
            }) else {
                break;
            };
            let mut next = vec![];
            for prev in &results {
                for opt in &options {
                    next.push(format!("{prev}{opt}"));
                    if next.len() >= 12 {
                        break;
                    }
                }
            }
            results = next;
            i = j;
        }
        results.truncate(5);
        results
    }
}
struct Cached {
    value: Value,
    expires: u64,
}
struct State {
    photos: Arc<photos::Photos>,
    home: Mutex<Option<Cached>>,
    episodes: Mutex<HashMap<String, Cached>>,
    hls: Mutex<HashMap<String, Cached>>,
    registry: Mutex<HashMap<String, String>>,
    registry_path: PathBuf,
    pinyin: Pinyin,
    host: String,
}
impl State {
    fn new(host: String, port: u16) -> Arc<Self> {
        let home = std::env::var("HOME").unwrap_or_default();
        let root = std::env::var("NEO_ROKU_PHOTO_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                PathBuf::from(&home).join("Library/Application Support/NeoRoku/photos")
            });
        let registry_path = std::env::var("NEO_ROKU_REGISTRY")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                PathBuf::from(&home).join("Library/Application Support/NeoRoku/streams.json")
            });
        let raw: Value = fs::read(&registry_path)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or(json!({}));
        let registry = raw
            .as_object()
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        Arc::new(Self {
            photos: photos::Photos::new(root, format!("http://{host}:{port}")),
            home: Mutex::new(None),
            episodes: Mutex::new(HashMap::new()),
            hls: Mutex::new(HashMap::new()),
            registry: Mutex::new(registry),
            registry_path,
            pinyin: Pinyin::new(),
            host,
        })
    }
    fn home(&self, force: bool) -> Result<Vec<Value>, String> {
        if !force {
            let cache = self.home.lock().unwrap();
            if let Some(c) = cache.as_ref().filter(|x| x.expires > unix_now()) {
                return Ok(c.value.as_array().cloned().unwrap_or_default());
            }
        }
        match iyf::action("home", None) {
            Ok(value) => {
                let items = value["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    return Err("Empty IYF catalog".into());
                }
                *self.home.lock().unwrap() = Some(Cached {
                    value: json!(items),
                    expires: unix_now() + 600,
                });
                Ok(items)
            }
            Err(e) => {
                if let Some(c) = self.home.lock().unwrap().as_ref() {
                    return Ok(c.value.as_array().cloned().unwrap_or_default());
                }
                Err(e)
            }
        }
    }
    fn episodes(&self, show: &str, fallback: &str) -> Result<Vec<Value>, String> {
        if !iyf::valid_id(show) {
            return Err("Invalid show key".into());
        }
        if let Some(c) = self
            .episodes
            .lock()
            .unwrap()
            .get(show)
            .filter(|x| x.expires > unix_now())
        {
            return Ok(c.value.as_array().cloned().unwrap_or_default());
        }
        let value = iyf::action("episodes", Some(json!({"show_id":show})))?;
        let mut items = vec![];
        for ep in value["episodes"].as_array().into_iter().flatten() {
            let id = ep["episode_id"].as_str().unwrap_or("");
            if iyf::valid_id(id) {
                items.push(json!({"kind":"episode","title":ep["title"].as_str().unwrap_or("播放"),"id":id,"show":show}))
            }
        }
        if items.is_empty() {
            items.push(json!({"kind":"episode","title":"立即播放",
            "id":if iyf::valid_id(fallback){fallback}else{show},"show":show}))
        }
        self.episodes.lock().unwrap().insert(
            show.into(),
            Cached {
                value: json!(items),
                expires: unix_now() + 600,
            },
        );
        Ok(items)
    }
    fn playback(&self, show: &str, episode: Option<&str>) -> Result<String, String> {
        if !iyf::valid_id(show) || episode.is_some_and(|e| !iyf::valid_id(e)) {
            return Err("Invalid show or episode identifier".into());
        }
        let key = format!("{show}:{}", episode.unwrap_or(""));
        if let Some(c) = self
            .hls
            .lock()
            .unwrap()
            .get(&key)
            .filter(|x| x.expires > unix_now())
        {
            if let Some(url) = c.value.as_str() {
                return Ok(url.to_string());
            }
        }
        let url = iyf::resolve(show, episode)?;
        let parsed = url::Url::parse(&url).map_err(|_| "Bad HLS URL")?;
        let expiry = parsed
            .query_pairs()
            .find(|(k, _)| k == "vendtime")
            .and_then(|(_, v)| v.parse::<u64>().ok());
        let until = expiry
            .map(|x| std::cmp::min(unix_now() + 300, x.saturating_sub(90)))
            .unwrap_or(unix_now() + 180);
        self.hls.lock().unwrap().insert(
            key,
            Cached {
                value: json!(url),
                expires: until,
            },
        );
        Ok(url)
    }
    fn registry_items(&self) -> Value {
        let r = self.registry.lock().unwrap();
        json!({"items":r.iter().map(|(id,url)|json!({"title":id,"id":id,"url":url})).collect::<Vec<_>>()})
    }
}
struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}
fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(20)))
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Request disconnected".into());
        }
        raw.extend_from_slice(&buf[..n]);
        if raw.len() > 32768 {
            return Err("HTTP headers too large".into());
        }
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or("Missing HTTP request line")?;
    let mut parts = first.split_whitespace();
    let method = parts.next().ok_or("Missing method")?.to_string();
    let path = parts.next().ok_or("Missing path")?.to_string();
    if !path.starts_with('/') || path.len() > 8192 {
        return Err("Bad HTTP request path".into());
    }
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|_| "Invalid HTTP body length")?
        .unwrap_or(0);
    if length > 16384 {
        return Err("Request body too large".into());
    }
    let mut body = raw[header_end..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Incomplete HTTP body".into());
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(length);
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}
struct Response {
    status: u16,
    content_type: &'static str,
    bytes: Vec<u8>,
    extra: Vec<(&'static str, String)>,
}
impl Response {
    fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            bytes: serde_json::to_vec(&value).unwrap_or_default(),
            extra: vec![],
        }
    }
    fn error(status: u16, error: &str) -> Self {
        Self::json(status, json!({"error":error}))
    }
    fn binary(status: u16, content_type: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            bytes,
            extra: vec![],
        }
    }
    fn header(mut self, k: &'static str, v: String) -> Self {
        self.extra.push((k, v));
        self
    }
}
fn parse_params(url: &url::Url) -> HashMap<String, String> {
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}
fn arg<'a>(args: &'a HashMap<String, String>, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}
fn allowed_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.octets()[..3] == [10, 0, 0],
        IpAddr::V6(v) => v.is_loopback(),
    }
}
fn allowed_photo(ip: IpAddr, state: &State) -> bool {
    ip.is_loopback()
        || ip.to_string() == state.host
        || ip.to_string() == std::env::var("NEO_ROKU_TV_IP").unwrap_or_else(|_| "10.0.0.35".into())
}
fn get_status_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Error",
    }
}
fn send(stream: &mut TcpStream, resp: Response) {
    let mut header=format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n",
        resp.status,get_status_phrase(resp.status),resp.content_type,resp.bytes.len());
    for (k, v) in resp.extra {
        header.push_str(&format!("{k}: {v}\r\n"))
    }
    header.push_str("\r\n");
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&resp.bytes);
}
fn demo_items() -> Vec<Value> {
    let mut items = vec![
        json!({"title":"Playback test - Public HLS sample","id":"demo-hls","url":SAMPLE_HLS}),
        json!({"title":"Playback test - Public MP4 sample","id":"demo-mp4","url":"http://10.0.0.111:8788/demo.mp4"}),
    ];
    if std::env::var("ROKU_LIVE_TEST").as_deref() == Ok("1") {
        items.push(json!({"title":"IYF live playback test - 沙丘：预言 01","id":"fcQyIHpDEL0","show":"xKLAIe7Zrp6","url":""}));
    }
    items
}
fn process(state: &State, peer: IpAddr, req: &HttpRequest) -> Response {
    if !allowed_lan(peer) {
        return Response::error(403, "LAN access only");
    }
    let Ok(url) = url::Url::parse(&format!("http://localhost{}", req.path)) else {
        return Response::error(400, "Bad URI");
    };
    let path = url.path();
    let params = parse_params(&url);
    if req.method == "POST" {
        if path == "/photos/select" {
            if !allowed_photo(peer, state) {
                return Response::error(403, "Roku photo access denied");
            }
            let id = arg(&params, "id");
            return if state.photos.select(id) {
                Response::json(200, json!({"ok":true,"album":id}))
            } else {
                Response::error(404, "Unknown album")
            };
        }
        if path == "/register" {
            if !peer.is_loopback() && peer.to_string() != state.host {
                return Response::error(403, "Register only from Neo Master localhost");
            }
            let Ok(value) = serde_json::from_slice::<Value>(&req.body) else {
                return Response::error(400, "Invalid registration");
            };
            let id = value["id"].as_str().unwrap_or("");
            let url = value["url"].as_str().unwrap_or("");
            let verified = url::Url::parse(url)
                .ok()
                .filter(|u| {
                    u.scheme() == "https"
                        && (u.path().contains(".m3u8") || u.path().ends_with(".mp4"))
                })
                .is_some();
            if id.is_empty() || id.len() > 120 || !verified {
                return Response::error(400, "Invalid media registration");
            }
            let mut registry = state.registry.lock().unwrap();
            registry.insert(id.into(), url.into());
            if let Some(parent) = state.registry_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let temp = state.registry_path.with_extension("tmp");
            let _ = fs::write(&temp, serde_json::to_vec(&*registry).unwrap_or_default());
            let _ = fs::rename(&temp, &state.registry_path);
            return Response::json(200, json!({"ok":true,"id":id}));
        }
        return Response::error(404, "Not found");
    }
    if req.method != "GET" {
        return Response::error(405, "Only GET/POST supported");
    }
    match path {
        "/health" => {
            return Response::json(
                200,
                json!({"ok":true,"service":"roku-service","features":["iyf","live_tv","photos"]}),
            )
        }
        "/service/status" => {
            if !peer.is_loopback() && peer.to_string() != state.host {
                return Response::error(403, "Local diagnostics only");
            }
            return Response::json(
                200,
                json!({"service":"roku-service","ok":true,"engine":"rust","version":env!("CARGO_PKG_VERSION"),
                "features":{"iyf":["home","search","episodes","play"],"live_tv":live_catalog()["items"].as_array().map_or(0, Vec::len),"photos":true,"spotify":false},
                "phone":state.photos.status()}),
            );
        }
        "/live" => return Response::json(200, live_catalog()),
        "/photos/status" => {
            return if allowed_photo(peer, state) {
                Response::json(200, json!({"status":state.photos.status()}))
            } else {
                Response::error(403, "Roku photo access denied")
            }
        }
        "/photos/albums" => {
            return if allowed_photo(peer, state) {
                Response::json(200, state.photos.albums())
            } else {
                Response::error(403, "Roku photo access denied")
            }
        }
        "/photos" => {
            if !allowed_photo(peer, state) {
                return Response::error(403, "Roku photo access denied");
            }
            let album = params
                .get("album")
                .cloned()
                .unwrap_or_else(|| state.photos.selected());
            return match state.photos.list(&album) {
                Some(data) => Response::json(200, data),
                None => Response::error(404, "Unknown album"),
            };
        }
        "/home" => {
            return match state.home(arg(&params, "refresh") == "1") {
                Ok(items) => Response::json(200, json!({"items":items})),
                Err(_) => Response::error(502, "Home catalog unavailable"),
            }
        }
        "/episodes" => {
            return match state.episodes(arg(&params, "show"), arg(&params, "last")) {
                Ok(items) => Response::json(200, json!({"items":items})),
                Err(e) if e == "Invalid show key" => Response::error(400, &e),
                Err(_) => Response::error(502, "Episode list unavailable"),
            }
        }
        "/search" => {
            return match iyf::search(arg(&params, "q"), &state.pinyin) {
                Ok(items) => Response::json(200, json!({"items":items})),
                Err(e) => Response::error(502, &e),
            }
        }
        "/play" => {
            let id = arg(&params, "id");
            if id == "demo-hls" {
                return Response::json(
                    200,
                    json!({"items":[{"title":"HLS test","url":SAMPLE_HLS}]}),
                );
            }
            if id == "demo-mp4" {
                return Response::json(
                    200,
                    json!({"items":[{"title":"MP4 test","url":"http://10.0.0.111:8788/demo.mp4"}]}),
                );
            }
            let registered = state.registry.lock().unwrap().get(id).cloned();
            let url = if let Some(u) = registered {
                Ok(u)
            } else {
                let show = params.get("show").map(String::as_str).unwrap_or(id);
                state.playback(show, if show != id { Some(id) } else { None })
            };
            return match url {
                Ok(url) => Response::json(
                    200,
                    json!({"items":[{"title":id,"url":url,
                    "headers":{"Referer":"https://www.iyf.tv/","User-Agent":"Mozilla/5.0"}}]}),
                ),
                Err(e) if e == "Invalid show or episode identifier" => Response::error(400, &e),
                Err(_) => Response::error(502, "Could not resolve a playable iyf.tv stream"),
            };
        }
        "/demo" => return Response::json(200, json!({"items":demo_items()})),
        "/catalog" => return Response::json(200, state.registry_items()),
        "/demo.mp4" => {
            let size = DEMO_MP4.len();
            let range = req.headers.get("range").filter(|s| s.starts_with("bytes="));
            let (start, end) = if let Some(text) = range {
                let Some((a, b)) = text[6..].split_once('-') else {
                    return Response::error(416, "Invalid range");
                };
                let begin = if a.is_empty() {
                    0
                } else {
                    a.parse::<usize>().unwrap_or(size)
                };
                let last = if b.is_empty() {
                    size.saturating_sub(1)
                } else {
                    b.parse::<usize>().unwrap_or(size)
                };
                if begin >= size || last < begin {
                    return Response::error(416, "Invalid range");
                }
                (begin, usize::min(last, size - 1))
            } else {
                (0, size - 1)
            };
            let mut resp = Response::binary(
                if range.is_some() { 206 } else { 200 },
                "video/mp4",
                DEMO_MP4[start..=end].to_vec(),
            )
            .header("Accept-Ranges", "bytes".into())
            .header("Cache-Control", "public,max-age=3600".into());
            if range.is_some() {
                resp = resp.header("Content-Range", format!("bytes {start}-{end}/{size}"))
            }
            return resp;
        }
        "/" | "/simulator" => {
            let query = arg(&params, "q");
            let (items, auto) = if let Some(id) = params.get("play") {
                let show = arg(&params, "show");
                let values = state.playback(show, Some(id));
                (
                    values
                        .map(|url| {
                            vec![json!({"title":"Selected episode","url":url,"id":id,"show":show})]
                        })
                        .unwrap_or_default(),
                    true,
                )
            } else if !query.is_empty() {
                (iyf::search(query, &state.pinyin).unwrap_or_default(), false)
            } else {
                (demo_items(), false)
            };
            let mut html = SIMULATOR
                .replace(
                    "__INITIAL_ITEMS__",
                    &serde_json::to_string(&items)
                        .unwrap_or_default()
                        .replace('<', "\\u003c")
                        .replace('&', "\\u0026"),
                )
                .replace(
                    "__INITIAL_QUERY__",
                    &serde_json::to_string(query).unwrap_or_default(),
                )
                .replace("__AUTO_PLAY__", if auto { "true" } else { "false" });
            // HTML page is limited to the private LAN.
            return Response::binary(
                200,
                "text/html; charset=utf-8",
                std::mem::take(&mut html).into_bytes(),
            );
        }
        _ => {}
    }
    if let Some(request) = path.strip_prefix("/photos/circle/") {
        if !allowed_photo(peer, state) {
            return Response::error(403, "Roku photo access denied");
        }
        if let Some((name, mask_name)) = request.split_once('/') {
            if let Some(index) = mask_name.strip_suffix(".png") {
                return match state.photos.circle_image(name, index) {
                    Some(bytes) => Response::binary(200, "image/png", bytes)
                        .header("Cache-Control", "private,max-age=86400".into()),
                    None => Response::error(404, "Circle image unavailable"),
                };
            }
        }
        return Response::error(404, "Circle image unavailable");
    }
    if let Some(name) = path.strip_prefix("/photos/image/") {
        if !allowed_photo(peer, state) {
            return Response::error(403, "Roku photo access denied");
        }
        return match state.photos.image(name) {
            Some(data) => Response::binary(200, "image/jpeg", data)
                .header("Cache-Control", "private,max-age=300".into()),
            None => Response::error(404, "Photo not cached"),
        };
    }
    Response::error(404, "Not found")
}
fn serve(mut stream: TcpStream, peer: SocketAddr, state: Arc<State>) {
    let response = match read_request(&mut stream) {
        Ok(req) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            process(&state, peer.ip(), &req)
        }))
        .unwrap_or_else(|_| Response::error(500, "Internal Roku error")),
        Err(e) => Response::error(400, &e),
    };
    send(&mut stream, response);
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("ROKU_LISTEN_HOST").unwrap_or_else(|_| "10.0.0.111".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(8788);
    let state = State::new(host.clone(), port);
    let server = TcpListener::bind((host.as_str(), port))?;
    println!(
        "Roku Service engine=rust version={} host={host} port={port}",
        env!("CARGO_PKG_VERSION")
    );
    for client in server.incoming() {
        match client {
            Ok(stream) => {
                let peer = stream.peer_addr()?;
                let state = Arc::clone(&state);
                let _ = thread::Builder::new()
                    .name("roku-http".into())
                    .spawn(move || serve(stream, peer, state));
            }
            Err(e) => eprintln!("Roku accept failed: {e}"),
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinyin_parity() {
        let p = Pinyin::new();
        assert!(p.candidates("shaqiu").iter().any(|s| s == "沙丘"));
        assert!(p.candidates("sha qiu").iter().any(|s| s == "沙丘"));
        assert!(p.candidates("chang an").iter().any(|s| s == "长安"));
        assert_eq!(p.latin_title("沙丘：预言"), "shaqiuyuyan");
    }
    #[test]
    fn route_access() {
        assert!(allowed_lan("10.0.0.111".parse().unwrap()));
        assert!(!allowed_lan("8.8.8.8".parse().unwrap()));
    }
}
