//! iPhone Neo MCP is the only photo source. Cached photos stay readable offline.
//! We never run a Python/Node photo helper, upload to cloud, or serve the full library.
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
const LIMIT: usize = 80;
const MAX_IMAGE: usize = 8 * 1024 * 1024;
// 1080p Roku with a 19% Ken Burns zoom needs >2285 actual pixels across the
// cropped image. A 3200px PhotoKit JPEG provides ~2400px even for 4:3 portrait.
const TV_PHOTO_LONG_EDGE: u32 = 3200;
const TV_CACHE_PROFILE: &str = "roku-tv-3200-v2";
const SYNC_SECONDS: u64 = 300;
fn get_json(path: &Path, default: Value) -> Value {
    fs::read(path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or(default)
}
fn store_json(path: &Path, data: &Value) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(data).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}
pub fn album_id(name: &str) -> String {
    format!("a-{:x}", Sha256::digest(name.as_bytes()))[..22].into()
}
fn valid_album(id: &str) -> bool {
    if id == "favorites" || id == "recent" {
        return true;
    }
    id.len() == 22 && id.starts_with("a-") && id[2..].bytes().all(|x| x.is_ascii_hexdigit())
}
fn valid_image(name: &str) -> bool {
    name.len() == 36 && name.ends_with(".jpg") && name[..32].bytes().all(|x| x.is_ascii_hexdigit())
}
fn err_json(error: &str) -> String {
    error.chars().take(140).collect()
}

/// Read JPEG SOF dimensions without decoding the image. Supports old cached
/// images whose album manifests do not yet include dimensions.
fn jpeg_dimensions(jpeg: &[u8]) -> Option<(u32, u32)> {
    if !jpeg.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    let mut offset = 2;
    while offset + 4 <= jpeg.len() {
        if jpeg[offset] != 0xff {
            return None;
        }
        while offset < jpeg.len() && jpeg[offset] == 0xff {
            offset += 1;
        }
        let marker = *jpeg.get(offset)?;
        offset += 1;
        if marker == 0xd9 || marker == 0xda {
            break;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let segment_length =
            u16::from_be_bytes([*jpeg.get(offset)?, *jpeg.get(offset + 1)?]) as usize;
        if segment_length < 2 || offset + segment_length > jpeg.len() {
            return None;
        }
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if segment_length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([jpeg[offset + 3], jpeg[offset + 4]]) as u32;
            let width = u16::from_be_bytes([jpeg[offset + 5], jpeg[offset + 6]]) as u32;
            return (width > 0 && height > 0).then_some((width, height));
        }
        offset += segment_length;
    }
    None
}

fn jpeg_file_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = fs::File::open(path).ok()?;
    let mut prefix = vec![0; 128 * 1024];
    let count = file.read(&mut prefix).ok()?;
    jpeg_dimensions(&prefix[..count])
}

/// Photo dimensions are used on-device to reduce excessive zoom on assets
/// that are physically smaller than the Roku 1080p display.
fn best_dimensions(entry: &Value, image_file: &Path) -> (u32, u32) {
    if let (Some(w), Some(h)) = (entry["width"].as_u64(), entry["height"].as_u64()) {
        if w > 0 && h > 0 {
            return (w as u32, h as u32);
        }
    }
    jpeg_file_dimensions(image_file).unwrap_or((0, 0))
}

#[derive(Clone)]
struct Data {
    albums: Value,
    selected: String,
    status: Value,
}

pub struct Photos {
    root: PathBuf,
    base: String,
    tx: SyncSender<()>,
    state: Arc<Mutex<Data>>,
    render_lock: Mutex<()>,
}
impl Photos {
    pub fn new(root: PathBuf, base: String) -> Arc<Self> {
        let _ = fs::create_dir_all(root.join("images"));
        let settings = get_json(&root.join("settings.json"), json!({"selected":"favorites"}));
        let selected = settings["selected"]
            .as_str()
            .filter(|s| valid_album(s))
            .unwrap_or("favorites")
            .to_string();
        let albums = get_json(&root.join("albums.json"), json!({"albums":[]}));
        let (tx, rx) = mpsc::sync_channel(1);
        let photos = Arc::new(Self {
            root,
            base,
            tx,
            render_lock: Mutex::new(()),
            state: Arc::new(Mutex::new(Data {
                albums,
                selected,
                status: json!({"connected":false,"syncing":false,"last_sync":null,"phase":"idle","last_error":"等待 iPhone Neo Phone 连接"}),
            })),
        });
        let background = Arc::clone(&photos);
        thread::Builder::new()
            .name("roku-phone-photo-sync".into())
            .spawn(move || background.sync_loop(rx))
            .expect("phone sync");
        photos.trigger();
        photos
    }
    pub fn status(&self) -> Value {
        self.state.lock().unwrap().status.clone()
    }
    pub fn selected(&self) -> String {
        self.state.lock().unwrap().selected.clone()
    }
    pub fn trigger(&self) {
        let st = self.state.lock().unwrap().status.clone();
        let previous = st["last_sync"].as_u64().unwrap_or(0);
        if previous == 0 || crate::unix_now().saturating_sub(previous) >= SYNC_SECONDS {
            let _ = self.tx.try_send(());
        }
    }
    fn manifest(&self, id: &str) -> Value {
        if !valid_album(id) {
            return json!({"items":[]});
        }
        get_json(
            &self.root.join(format!("album-{id}.json")),
            json!({"items":[]}),
        )
    }
    pub fn albums(&self) -> Value {
        self.trigger();
        let state = self.state.lock().unwrap().clone();
        let mut items = vec![
            json!({"id":"favorites","title":"个人收藏","description":"iPhone 收藏的照片"}),
            json!({"id":"recent","title":"最近照片","description":"最近 90 天的照片"}),
        ];
        for album in state.albums["albums"].as_array().into_iter().flatten() {
            if album["id"].as_str().is_some_and(valid_album) {
                items.push(album.clone());
            }
        }
        for item in items.iter_mut() {
            let id = item["id"].as_str().unwrap_or("");
            let data = self.manifest(id);
            let entries = data["items"].as_array();
            let length = entries.map(|x| x.len()).unwrap_or(0);
            let path = entries
                .and_then(|x| x.first())
                .and_then(|x| x["path"].as_str())
                .unwrap_or("");
            item["poster"] = if path.is_empty() {
                json!("")
            } else {
                json!(format!("{}{}", self.base, path))
            };
            item["kind"] = json!("photo_album");
            item["category"] = json!("iPhone 相册");
            item["genre"] = json!(if length > 0 {
                format!("{length} 张已缓存")
            } else {
                "等待照片同步".into()
            });
        }
        json!({"items":items,"status":state.status,"selected":state.selected})
    }
    pub fn list(&self, id: &str) -> Option<Value> {
        if !valid_album(id) {
            return None;
        }
        let known = self.albums();
        if !known["items"].as_array()?.iter().any(|a| a["id"] == id) {
            return None;
        }
        let mut data = self.manifest(id);
        let items = data["items"].as_array_mut()?;
        for item in items.iter_mut() {
            let path = item["path"].as_str().unwrap_or("").to_string();
            if let Some(name) = path
                .strip_prefix("/photos/image/")
                .filter(|n| valid_image(n))
            {
                let (width, height) = best_dimensions(item, &self.root.join("images").join(name));
                item["width"] = json!(width);
                item["height"] = json!(height);
            }
            item["poster"] = json!(format!("{}{}", self.base, path));
            item["image"] = json!(format!("{}{}", self.base, path));
        }
        Some(json!({"items":items,"status":self.status(),"album":id}))
    }
    pub fn select(&self, id: &str) -> bool {
        if !self.albums()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == id)
        {
            return false;
        }
        let mut st = self.state.lock().unwrap();
        st.selected = id.into();
        let ok = store_json(&self.root.join("settings.json"), &json!({"selected":id})).is_ok();
        drop(st);
        if ok {
            let _ = self.tx.try_send(());
        }
        ok
    }
    pub fn image(&self, name: &str) -> Option<Vec<u8>> {
        if !valid_image(name) {
            return None;
        }
        fs::read(self.root.join("images").join(name))
            .ok()
            .filter(|b| b.len() <= MAX_IMAGE && b.starts_with(b"\xff\xd8\xff"))
    }
    /// Render circles on the Neo Master in *opaque pixels* (RGB PNG).
    /// Do not rely on Roku MaskGroup: non-OpenGL Roku devices render
    /// MaskGroup children unmasked, leaking full-screen photography.
    ///
    /// The photo/source remains untouched. Generated 1080p PNGs are cached
    /// by source hash and circle layout. Outside circles is literal black.
    pub fn circle_image(&self, name: &str, mask_index: &str) -> Option<Vec<u8>> {
        if !valid_image(name)
            || mask_index.len() != 2
            || !mask_index.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let index = mask_index.parse::<u8>().ok()?;
        if index >= 20 {
            return None;
        }
        let source = self.root.join("images").join(name);
        if !source.is_file() {
            return None;
        }
        let mask_root = std::env::var("NEO_ROKU_CIRCLE_MASK_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                PathBuf::from(std::env::var("HOME").unwrap_or_default())
                    .join(".local/share/neo-roku-service/circle-masks")
            });
        let mask = mask_root.join(format!("circles-{mask_index}.png"));
        if !mask.is_file() {
            return None;
        }
        let destdir = self.root.join("circles");
        fs::create_dir_all(&destdir).ok()?;
        let basename = format!("{}-{mask_index}-v3.png", &name[..32]);
        let dest = destdir.join(basename);
        let read_cached = || {
            fs::read(&dest)
                .ok()
                .filter(|b| b.len() <= 12 * 1024 * 1024 && b.starts_with(b"\x89PNG\r\n\x1a\n"))
        };
        if let Some(data) = read_cached() {
            return Some(data);
        }
        let _lock = self.render_lock.lock().ok()?;
        if let Some(data) = read_cached() {
            return Some(data);
        }
        let tmp = dest.with_extension(format!("{}-{}.tmp", std::process::id(), crate::unix_now()));
        let graph="[0:v]scale=1920:1080:force_original_aspect_ratio=increase:flags=lanczos,crop=1920:1080,format=rgba[photo];[1:v]format=rgba,alphaextract[alpha];[photo][alpha]alphamerge[fg];color=c=black:s=1920x1080:r=1,format=rgba[bg];[bg][fg]overlay=format=auto,format=rgb24[out]";
        let work = (|| -> Option<()> {
            let mut child = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
                .arg(&source)
                .arg("-i")
                .arg(&mask)
                .args([
                    "-filter_complex",
                    graph,
                    "-map",
                    "[out]",
                    "-frames:v",
                    "1",
                    "-c:v",
                    "png",
                    "-f",
                    "image2",
                ])
                .arg(&tmp)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let deadline = std::time::Instant::now() + Duration::from_secs(18);
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(25))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                }
            };
            if !status.success() {
                return None;
            }
            let bytes = fs::read(&tmp).ok()?;
            if bytes.len() > 12 * 1024 * 1024 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return None;
            }
            fs::rename(&tmp, &dest).ok()?;
            Some(())
        })();
        if work.is_none() {
            let _ = fs::remove_file(&tmp);
            return None;
        }
        read_cached()
    }
    fn sync_loop(&self, rx: Receiver<()>) {
        loop {
            let _ = rx.recv_timeout(Duration::from_secs(SYNC_SECONDS));
            self.sync_once();
        }
    }
    fn set_phase(&self, phase: &str) {
        self.state.lock().unwrap().status["phase"] = json!(phase);
    }
    fn sync_once(&self) {
        let selected = {
            let mut st = self.state.lock().unwrap();
            if st.status["syncing"] == true {
                return;
            }
            st.status["syncing"] = json!(true);
            st.status["phase"] = json!("phone_transaction");
            st.selected.clone()
        };
        let mut phone = Phone::new();
        let mut transaction = None;
        let result = (|| -> Result<(), String> {
            let t = phone.call(
                "phone.transaction.start",
                json!({"label":"Roku Neo photo wall",
                "reason":"Refresh cached photos","timeout_minutes":15}),
            )?;
            transaction = t["transaction_id"].as_str().map(str::to_string);
            if transaction.is_none() {
                return Err("Phone transaction did not start".into());
            }
            self.set_phase("albums");
            match phone.call("media.albums", json!({})) {
                Ok(remote) => {
                    let albums:Vec<Value>=remote["albums"].as_array().into_iter().flatten().take(200)
                    .filter_map(|item|{
                        let name=item["title"].as_str()?.chars().take(100).collect::<String>();
                        if name.is_empty(){return None}
                        Some(json!({"id":album_id(&name),"title":name,
                            "description":format!("{} 张照片",item["count"].as_u64().unwrap_or(0))}))
                    }).collect();
                    store_json(&self.root.join("albums.json"), &json!({"albums":albums}))?;
                    self.state.lock().unwrap().albums = json!({"albums":albums});
                }
                Err(e) if e.contains("unknown") || e.contains("not found") => {}
                Err(e) => return Err(e),
            }
            self.set_phase("search");
            let args = if selected == "favorites" {
                json!({"media_type":"image","limit":LIMIT,"favorited":true})
            } else if selected == "recent" {
                json!({"media_type":"image","limit":LIMIT,"days":90})
            } else {
                let st = self.state.lock().unwrap();
                let name = st.albums["albums"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["id"] == selected)
                    .and_then(|a| a["title"].as_str())
                    .ok_or("Unknown selected album")?;
                json!({"media_type":"image","limit":LIMIT,"album":name})
            };
            let assets = phone.call("media.search", args)?;
            self.set_phase("thumbnails");
            let mut items = vec![];
            for asset in assets["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .take(LIMIT)
            {
                let Some(asset_id) = asset["id"].as_str().filter(|x| !x.is_empty()) else {
                    continue;
                };
                // Versioned filename prevents old low-resolution thumbnails
                // from being silently reused after a service upgrade.
                let hash = format!(
                    "{:x}",
                    Sha256::digest(format!("{asset_id}|{TV_CACHE_PROFILE}").as_bytes())
                );
                let name = format!("{}.jpg", &hash[..32]);
                let dest = self.root.join("images").join(&name);
                let mut dimensions = None;
                if !dest.is_file() {
                    let meta = phone.call(
                        "media.thumbnail",
                        json!({"id":asset_id,"max_side":TV_PHOTO_LONG_EDGE}),
                    )?;
                    let path = meta["url"].as_str().ok_or("Phone thumbnail URL missing")?;
                    let jpeg = phone.image(path)?;
                    dimensions = jpeg_dimensions(&jpeg);
                    // PhotoKit's returned size is useful if the JPEG SOF was
                    // not recognized; do not trust it over the image bytes.
                    if dimensions.is_none() {
                        dimensions = meta["width"]
                            .as_u64()
                            .zip(meta["height"].as_u64())
                            .map(|(w, h)| (w as u32, h as u32));
                    }
                    let tmp = dest.with_extension("tmp");
                    fs::write(&tmp, &jpeg).map_err(|e| e.to_string())?;
                    fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
                }
                let (width, height) = dimensions
                    .or_else(|| jpeg_file_dimensions(&dest))
                    .unwrap_or((0, 0));
                let title = asset["created"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect::<String>();
                items.push(json!({"kind":"photo","id":&hash[..32],"title":if title.is_empty(){"照片"}else{&title},
                    "path":format!("/photos/image/{name}"),"category":"iPhone 照片",
                    "width":width,"height":height,"source_profile":TV_CACHE_PROFILE,
                    "description":asset["filename"].as_str().unwrap_or("").chars().take(100).collect::<String>()}));
            }
            store_json(
                &self.root.join(format!("album-{selected}.json")),
                &json!({"items":items}),
            )?;
            Ok(())
        })();
        if let Some(tx) = transaction {
            let _ = phone.call("media.clear", json!({}));
            let _ = phone.call(
                "phone.transaction.end",
                json!({"transaction_id":tx,
                "outcome":if result.is_ok(){"completed"}else{"failed"}}),
            );
        }
        let mut st = self.state.lock().unwrap();
        st.status["syncing"] = json!(false);
        st.status["phase"] = json!("idle");
        st.status["connected"] = json!(result.is_ok());
        if let Err(e) = result {
            st.status["last_error"] = json!(err_json(&e))
        } else {
            st.status["last_sync"] = json!(crate::unix_now());
            st.status["last_error"] = json!("")
        }
    }
}
struct Phone {
    url: String,
}
impl Phone {
    fn new() -> Self {
        Self {
            url: std::env::var("NEO_ROKU_PHONE_MCP_URL").unwrap_or_default(),
        }
    }
    fn valid_host(url: &str) -> bool {
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        if parsed.scheme() != "http" || parsed.port() != Some(9223) {
            return false;
        }
        let Some(host) = parsed.host_str() else {
            return false;
        };
        host.parse::<IpAddr>()
            .map(|ip| {
                ip.is_loopback()
                    || match ip {
                        IpAddr::V4(v) => v.is_private(),
                        IpAddr::V6(_) => false,
                    }
            })
            .unwrap_or(false)
    }
    fn probe(url: &str) -> bool {
        if !Self::valid_host(url) {
            return false;
        }
        let Ok(response) = Self::rpc_at(url, "tools/list", "", json!({}), 2) else {
            return false;
        };
        let names = response["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .collect::<Vec<_>>();
        ["media.search", "media.thumbnail", "phone.transaction.start"]
            .iter()
            .all(|x| names.contains(x))
    }
    fn discover(&mut self) -> Result<(), String> {
        if !self.url.is_empty() && Self::probe(&self.url) {
            return Ok(());
        }
        // Scan only neighbors already observed via ARP; no indiscriminate LAN sweep.
        let output = Command::new("arp")
            .arg("-an")
            .output()
            .map_err(|_| "ARP unavailable")?;
        let arp = String::from_utf8_lossy(&output.stdout);
        let regex = Regex::new(r"\((10\.0\.0\.\d+)\) at ([0-9a-f:]{11,})").unwrap();
        let addresses = regex
            .captures_iter(&arp)
            .map(|c| c[1].to_string())
            .collect::<Vec<_>>();
        let mut workers = vec![];
        for ip in addresses {
            workers.push(thread::spawn(move || {
                let candidate = format!("http://{ip}:9223");
                if Self::probe(&candidate) {
                    Some(candidate)
                } else {
                    None
                }
            }));
        }
        for result in workers {
            if let Ok(Some(url)) = result.join() {
                self.url = url;
                return Ok(());
            }
        }
        Err("iPhone Neo Phone MCP is offline; open Neo on the iPhone".into())
    }
    fn rpc_at(
        endpoint: &str,
        method: &str,
        name: &str,
        args: Value,
        seconds: u64,
    ) -> Result<Value, String> {
        let mut request = json!({"jsonrpc":"2.0","id":1,"method":method});
        if method == "tools/call" {
            request["params"] = json!({"name":name,"arguments":args})
        }
        let body = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
        let mut child = Command::new("curl")
            .args([
                "--noproxy",
                "*",
                "--silent",
                "--show-error",
                "--fail",
                "--max-time",
                &seconds.to_string(),
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
                "--url",
                &format!("{}/mcp", endpoint.trim_end_matches('/')),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Phone HTTP client unavailable")?;
        child
            .stdin
            .take()
            .ok_or("Phone stdin unavailable")?
            .write_all(&body)
            .map_err(|e| e.to_string())?;
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("Phone MCP HTTP unavailable".into());
        }
        let value: Value =
            serde_json::from_slice(&output.stdout).map_err(|_| "Bad Phone MCP response")?;
        if !value["error"].is_null() {
            return Err(format!("Phone MCP error: {}", value["error"]));
        }
        let result = value["result"].clone();
        if method != "tools/call" {
            return Ok(result);
        }
        let text = result["content"][0]["text"]
            .as_str()
            .ok_or("Empty Phone MCP result")?;
        if result["isError"] == true || text.starts_with("Error:") {
            return Err(err_json(text));
        }
        serde_json::from_str(text).map_err(|_| "Invalid Phone MCP tool payload".into())
    }
    fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        if self.url.is_empty() {
            self.discover()?
        }
        let timeout = if name.starts_with("phone.transaction.") || name == "media.clear" {
            8
        } else {
            35
        };
        let result = Self::rpc_at(&self.url, "tools/call", name, args, timeout);
        if result.is_err() && name == "phone.transaction.start" {
            self.url.clear()
        }
        result
    }
    fn image(&self, path: &str) -> Result<Vec<u8>, String> {
        let valid = Regex::new(r"^/files/[A-Za-z0-9_.-]{1,160}$").unwrap();
        if !Self::valid_host(&self.url) || !valid.is_match(path) {
            return Err("Invalid Phone photo URL".into());
        }
        let url = format!("{}{}", self.url, path);
        let output = Command::new("curl")
            .args([
                "--noproxy",
                "*",
                "--silent",
                "--show-error",
                "--fail",
                "--max-time",
                "25",
                "--max-filesize",
                "8388608",
                "--url",
                &url,
            ])
            .output()
            .map_err(|_| "Phone photo download unavailable")?;
        if !output.status.success()
            || output.stdout.len() > MAX_IMAGE
            || !output.stdout.starts_with(b"\xff\xd8\xff")
        {
            return Err("Invalid or oversize Phone JPEG".into());
        }
        Ok(output.stdout)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes_and_path_guard() {
        assert_eq!(album_id("Family Trips"), "a-725153f7b3c962a18c82"); // verified against Python cache contract
        assert!(valid_album("favorites"));
        assert!(!valid_album("../../hello"));
        assert!(!valid_image("../secrets.jpg"));
        assert!(valid_image("f40fd3b46dfd48ce64268866c6e67413.jpg"));
    }
    #[test]
    fn tv_quality_profile_preserves_old_cache_and_reads_dimensions() {
        assert_eq!(TV_PHOTO_LONG_EDGE, 3200);
        assert_ne!(
            format!("{:x}", Sha256::digest(b"photo-id".as_slice())),
            format!(
                "{:x}",
                Sha256::digest(format!("photo-id|{TV_CACHE_PROFILE}").as_bytes())
            )
        );
        // JPEG SOF0: height=3072, width=2304. Parser handles old cache JPEGs.
        let jpeg: Vec<u8> = vec![
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 7, 8, 0x0c, 0, 0x09, 0, 0xff, 0xd9,
        ];
        assert_eq!(jpeg_dimensions(&jpeg), Some((2304, 3072)));
        assert_eq!(jpeg_dimensions(&[0xff, 0xd8, 0xff]), None);
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("sample.jpg");
        fs::write(&file, &jpeg).unwrap();
        assert_eq!(jpeg_file_dimensions(&file), Some((2304, 3072)));
        assert_eq!(best_dimensions(&json!({}), &file), (2304, 3072));
    }

    #[test]
    fn retains_cached_album() {
        let tmp = tempfile::tempdir().unwrap();
        store_json(
            &tmp.path().join("album-favorites.json"),
            &json!({"items":[{"path":"/photos/image/f40fd3b46dfd48ce64268866c6e67413.jpg"}]}),
        )
        .unwrap();
        let photos = Photos::new(tmp.path().to_path_buf(), "http://10.0.0.111:8788".into());
        assert_eq!(
            photos.list("favorites").unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(photos.list("../escape").is_none());
    }
}
