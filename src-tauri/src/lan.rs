use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

const LAN_PLUGINS: &[&str] = &["companion"];

// Each must leave the build unchanged; read_only_methods_leave_the_build_unchanged checks it.
pub(crate) const READ_ONLY: &[&str] = &[
    "build_rev",
    "version",
    "get_build",
    "get_sidebar",
    "get_skills",
    "get_items",
    "list_slots",
    "list_item_sets",
    "list_specs",
    "get_loadouts",
    "get_tree_state",
    "save_build_code",
    "build_summary",
    "sanity_check",
    "get_overview_stats",
    "overview_stat_catalog",
    "item_tooltip",
    "gem_tooltip",
    "jewel_radii",
    "get_config",
    "list_config_options",
    "list_classes",
];

const IDLE_STOP: Duration = Duration::from_secs(30 * 60);
const MAX_STREAMS: usize = 4;
const CALL_WAIT: Duration = Duration::from_secs(15);

struct Shared {
    app: AppHandle,
    plugin: String,
    files: HashMap<String, PathBuf>,
    token: String,
    host: String,
    origin: String,
    engine_turn: tokio::sync::Semaphore,
    streams: AtomicUsize,
    stopped: AtomicBool,
    last_seen: Mutex<Instant>,
}

struct Running {
    task: tauri::async_runtime::JoinHandle<()>,
    shared: Arc<Shared>,
    url: String,
    warnings: Vec<String>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LanStatus {
    running: bool,
    plugin: Option<String>,
    url: Option<String>,
    address: Option<String>,
    qr_svg: Option<String>,
    phones: usize,
    warnings: Vec<String>,
}

fn status() -> LanStatus {
    let guard = RUNNING.lock().unwrap();
    let Some(r) = guard.as_ref() else { return LanStatus::default() };
    LanStatus {
        running: true,
        plugin: Some(r.shared.plugin.clone()),
        url: Some(r.url.clone()),
        address: Some(r.shared.origin.clone()),
        qr_svg: qr_svg(&r.url),
        phones: r.shared.streams.load(Ordering::Relaxed),
        warnings: r.warnings.clone(),
    }
}

fn publish(app: &AppHandle) -> LanStatus {
    let s = status();
    let _ = app.emit("lan:status", s.clone());
    s
}

fn qr_svg(text: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some(code.render::<svg::Color>().min_dimensions(240, 240).dark_color(svg::Color("#000000")).light_color(svg::Color("#ffffff")).build())
}

fn is_private(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || (a == 100 && (64..128).contains(&b))
}

// A UDP connect sends nothing; it only picks the interface that holds the default route.
fn lan_address() -> Result<Ipv4Addr, String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).map_err(|_| "this PC is not on a network".to_string())?;
    match socket.local_addr().map_err(|e| e.to_string())?.ip() {
        IpAddr::V4(ip) if is_private(ip) => Ok(ip),
        IpAddr::V4(ip) => Err(format!("{ip} is not a private network address")),
        IpAddr::V6(_) => Err("this PC has no IPv4 network address".into()),
    }
}

#[cfg(windows)]
fn network_category(ip: Ipv4Addr) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let script = format!("(Get-NetConnectionProfile -InterfaceIndex (Get-NetIPAddress -IPAddress '{ip}').InterfaceIndex).NetworkCategory");
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(not(windows))]
fn network_category(_ip: Ipv4Addr) -> Option<String> {
    None
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn looks_like_local_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || s.starts_with("\\\\")
        || s.starts_with("file:")
        || ["/home/", "/Users/", "/root/", "/tmp/", "/var/", "/mnt/", "/media/", "/opt/", "/private/"].iter().any(|p| s.starts_with(p))
}

fn redact(v: &mut Value) {
    match v {
        Value::String(s) if looks_like_local_path(s) => *v = Value::Null,
        Value::Array(list) => list.iter_mut().for_each(redact),
        Value::Object(map) => map.values_mut().for_each(redact),
        _ => {}
    }
}

#[derive(Deserialize)]
pub(crate) struct PhoneFile {
    hash: String,
}

#[tauri::command]
pub(crate) async fn lan_start(app: AppHandle, plugin: String, files: BTreeMap<String, PhoneFile>) -> Result<LanStatus, String> {
    if !LAN_PLUGINS.contains(&plugin.as_str()) {
        return Err(format!("{plugin} may not serve a phone page"));
    }
    if !crate::plugins::is_enabled(&plugin) {
        return Err(format!("the {plugin} plugin is off"));
    }
    let mut served = HashMap::new();
    for (rel, file) in &files {
        let path = crate::plugins::stored_file(&app, &plugin, rel, &file.hash).ok_or_else(|| format!("{rel} is not downloaded"))?;
        served.insert(rel.clone(), path);
    }
    if !served.contains_key("index.html") {
        return Err("the phone page has no index.html".into());
    }
    lan_stop_inner();
    let ip = lan_address()?;
    let listener = tokio::net::TcpListener::bind((ip, 0)).await.map_err(|e| format!("cannot listen on {ip}: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = new_token()?;
    let host = format!("{ip}:{port}");
    let origin = format!("http://{host}");
    let url = format!("{origin}/#t={token}");
    let mut warnings = vec!["plain-http".to_string()];
    let category = tauri::async_runtime::spawn_blocking(move || network_category(ip)).await.ok().flatten();
    if category.as_deref() == Some("Public") {
        warnings.push("public-network".into());
    }
    let shared = Arc::new(Shared {
        app: app.clone(),
        plugin: plugin.clone(),
        files: served,
        token,
        host,
        origin,
        engine_turn: tokio::sync::Semaphore::new(1),
        streams: AtomicUsize::new(0),
        stopped: AtomicBool::new(false),
        last_seen: Mutex::new(Instant::now()),
    });
    let router = Router::new()
        .route("/api/engine", post(engine))
        .route("/api/events", get(events))
        .route("/tree/{*rel}", get(tree_file))
        .route("/art/{*rel}", get(art_file))
        .fallback(file)
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(axum::middleware::from_fn_with_state(shared.clone(), guard))
        .with_state(shared.clone());
    let watch = shared.clone();
    let task = tauri::async_runtime::spawn(async move {
        let serve = axum::serve(listener, router);
        let idle = async {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let quiet = watch.last_seen.lock().unwrap().elapsed();
                if quiet > IDLE_STOP && watch.streams.load(Ordering::Relaxed) == 0 {
                    break;
                }
            }
        };
        tokio::select! {
            r = serve => if let Err(e) = r { log::warn!("lan server stopped: {e}") },
            () = idle => log::info!("lan server stopped after {} idle minutes", IDLE_STOP.as_secs() / 60),
        }
        watch.stopped.store(true, Ordering::Relaxed);
        let app = watch.app.clone();
        let mut guard = RUNNING.lock().unwrap();
        if guard.as_ref().is_some_and(|r| Arc::ptr_eq(&r.shared, &watch)) {
            *guard = None;
        }
        drop(guard);
        publish(&app);
    });
    log::info!("lan server listening on {}", shared.origin);
    *RUNNING.lock().unwrap() = Some(Running { task, shared, url, warnings });
    Ok(publish(&app))
}

fn lan_stop_inner() {
    if let Some(r) = RUNNING.lock().unwrap().take() {
        r.shared.stopped.store(true, Ordering::Relaxed);
        r.task.abort();
        log::info!("lan server stopped");
    }
}

#[tauri::command]
pub(crate) fn lan_stop(app: AppHandle) -> LanStatus {
    lan_stop_inner();
    publish(&app)
}

#[tauri::command]
pub(crate) fn lan_status() -> LanStatus {
    status()
}

pub(crate) fn plugin_switched_off(app: &AppHandle, plugin: &str) {
    let serving = RUNNING.lock().unwrap().as_ref().is_some_and(|r| r.shared.plugin == plugin);
    if serving {
        lan_stop_inner();
        publish(app);
    }
}

fn deny(code: StatusCode, msg: &'static str) -> Response {
    log::warn!("lan request rejected: {msg}");
    (code, msg).into_response()
}

async fn guard(State(s): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    if s.stopped.load(Ordering::Relaxed) {
        return deny(StatusCode::SERVICE_UNAVAILABLE, "stopped");
    }
    let host_ok = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).is_some_and(|h| h.eq_ignore_ascii_case(&s.host));
    if !host_ok {
        return deny(StatusCode::MISDIRECTED_REQUEST, "unknown host");
    }
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        if origin.as_bytes() != s.origin.as_bytes() {
            return deny(StatusCode::FORBIDDEN, "foreign origin");
        }
    }
    let path = req.uri().path();
    let api = path.starts_with("/api/");
    if api || path.starts_with("/tree/") || path.starts_with("/art/") {
        let token = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        if !same(token.trim().as_bytes(), s.token.as_bytes()) {
            return deny(StatusCode::UNAUTHORIZED, "missing or wrong token");
        }
        *s.last_seen.lock().unwrap() = Instant::now();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
    );
    if api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

async fn file(State(s): State<Arc<Shared>>, req: Request) -> Response {
    let rel = req.uri().path().trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let Some(path) = s.files.get(rel).cloned() else { return (StatusCode::NOT_FOUND, "not found").into_response() };
    let mime = match rel.rsplit_once('.').map(|(_, e)| e) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("ttf") => "font/ttf",
        Some("woff2") => "font/woff2",
        Some("webp") => "image/webp",
        Some("png") => "image/png",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    };
    let cache = if rel == "index.html" { "no-cache" } else { "max-age=31536000, immutable" };
    match tokio::fs::read(&path).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache)], bytes).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

fn image_mime(rel: &str) -> &'static str {
    match rel.rsplit_once('.').map(|(_, e)| e) {
        Some("json") => "application/json",
        Some("webp") => "image/webp",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

async fn tree_file(State(s): State<Arc<Shared>>, Path(rel): Path<String>) -> Response {
    let wanted = rel.starts_with("TreeData/") && image_mime(&rel) != "application/octet-stream" && crate::is_safe_asset_rel(&rel);
    if !wanted {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let app = s.app.clone();
    let root = app.state::<crate::AppState>().pob_root();
    let mime = image_mime(&rel);
    let bytes = tauri::async_runtime::spawn_blocking(move || crate::tree_art::locate(&app, &root, &rel).and_then(|p| std::fs::read(p).ok())).await.ok().flatten();
    match bytes {
        Some(bytes) => ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400")], bytes).into_response(),
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn art_file(State(s): State<Arc<Shared>>, Path(rel): Path<String>) -> Response {
    let Some(cache) = s.app.path().app_cache_dir().ok().map(|d| d.join("art")) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let mut res = crate::art::route(&cache, &rel).await.map(Body::from);
    res.headers_mut().remove(header::ACCESS_CONTROL_ALLOW_ORIGIN);
    res.into_response()
}

#[derive(Deserialize)]
struct EngineCall {
    method: String,
    #[serde(default)]
    params: Value,
}

async fn engine(State(s): State<Arc<Shared>>, Json(call): Json<EngineCall>) -> Response {
    if !READ_ONLY.contains(&call.method.as_str()) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": format!("{} is not available on the phone", call.method) }))).into_response();
    }
    let Ok(Ok(_turn)) = tokio::time::timeout(CALL_WAIT, s.engine_turn.acquire()).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "the engine is busy" }))).into_response();
    };
    let engine = s.app.state::<crate::AppState>().engine();
    let out = tauri::async_runtime::spawn_blocking(move || engine.call(&call.method, call.params)).await;
    match out {
        Ok(Ok(outcome)) => {
            let mut result = outcome.result;
            redact(&mut result);
            Json(json!({ "result": result })).into_response()
        }
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": e.to_string() }))).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

struct StreamSlot(Arc<Shared>);

impl Drop for StreamSlot {
    fn drop(&mut self) {
        self.0.streams.fetch_sub(1, Ordering::Relaxed);
        publish(&self.0.app);
    }
}

// EventSource cannot send the Authorization header, so the phone reads this with fetch.
async fn events(State(s): State<Arc<Shared>>) -> Response {
    if s.streams.fetch_add(1, Ordering::Relaxed) >= MAX_STREAMS {
        s.streams.fetch_sub(1, Ordering::Relaxed);
        return (StatusCode::TOO_MANY_REQUESTS, "too many phones").into_response();
    }
    publish(&s.app);
    let slot = StreamSlot(s.clone());
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(8);
    tauri::async_runtime::spawn(async move {
        let mut last = Value::Null;
        let mut quiet = 0u32;
        loop {
            if slot.0.stopped.load(Ordering::Relaxed) {
                break;
            }
            let engine = slot.0.app.state::<crate::AppState>().engine();
            let rev = tauri::async_runtime::spawn_blocking(move || engine.call("build_rev", Value::Null)).await;
            let rev = match rev {
                Ok(Ok(o)) => o.result,
                _ => Value::Null,
            };
            let msg = if rev != last && !rev.is_null() {
                last = rev.clone();
                quiet = 0;
                Some(format!("data: {rev}\n\n"))
            } else {
                quiet += 1;
                (quiet % 15 == 0).then(|| ": ping\n\n".to_string())
            };
            if let Some(msg) = msg {
                if tx.send(Ok(Bytes::from(msg))).await.is_err() {
                    break;
                }
            } else if tx.is_closed() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    ([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_include_cgnat_and_exclude_public() {
        assert!(is_private(Ipv4Addr::new(192, 168, 1, 5)));
        assert!(is_private(Ipv4Addr::new(10, 0, 0, 2)));
        assert!(is_private(Ipv4Addr::new(172, 20, 0, 1)));
        assert!(is_private(Ipv4Addr::new(100, 101, 1, 1)));
        assert!(!is_private(Ipv4Addr::new(100, 128, 0, 1)));
        assert!(!is_private(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(!is_private(Ipv4Addr::new(169, 254, 1, 1)));
    }

    #[test]
    fn tokens_compare_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
        assert!(!same(b"", b"a"));
    }

    #[test]
    fn local_paths_are_removed_from_replies() {
        let mut v = json!({
            "file": "C:\\Users\\someone\\Documents\\Path of Building (PoE2)\\Builds\\a.xml",
            "userPath": "/home/someone/.local/share/pob/",
            "unc": "\\\\server\\share\\x",
            "name": "Fire Witch",
            "path": [1, 2, 3],
            "rows": [{ "lhs": "Life:", "rhs": "^71234" }, "D:/builds/b.xml"],
        });
        redact(&mut v);
        assert_eq!(v["file"], Value::Null);
        assert_eq!(v["userPath"], Value::Null);
        assert_eq!(v["unc"], Value::Null);
        assert_eq!(v["name"], "Fire Witch");
        assert_eq!(v["path"], json!([1, 2, 3]));
        assert_eq!(v["rows"][0]["rhs"], "^71234");
        assert_eq!(v["rows"][1], Value::Null);
    }

    #[test]
    fn no_method_that_touches_files_or_the_network_is_allowed() {
        for m in ["save_build_file", "set_build_name", "load_build_file", "load_build_xml", "build_file_code", "compare_add", "trade_leagues", "trade_rates", "refresh"] {
            assert!(!READ_ONLY.contains(&m), "{m} must not be reachable from the LAN");
        }
    }

    fn pob_root() -> Option<PathBuf> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/pob");
        root.join("SYNC.json").is_file().then_some(root)
    }

    fn snapshot(engine: &pob_engine::Engine) -> Value {
        engine
            .eval(
                "local b = launch.main.modes.BUILD
local function n(t) return t and t.undo and #t.undo or 0 end
local function r(t) return t and t.redo and #t.redo or 0 end
return { xml = b:SaveDB('lan'), unsaved = b.unsaved == true, modFlag = b.modFlag == true,
  undo = { n(b.itemsTab), n(b.skillsTab), n(b.treeTab), n(b.configTab), n(b.notesTab) },
  redo = { r(b.itemsTab), r(b.skillsTab), r(b.treeTab), r(b.configTab), r(b.notesTab) } }",
            )
            .unwrap()
    }

    fn sample_build(engine: &pob_engine::Engine) {
        engine.call("new_build", &json!({ "name": "LAN read test" })).unwrap();
        engine.call("set_level", &json!({ "level": 60 })).unwrap();
        engine.call("equip_item_raw", &json!({ "slot": "Body Armour", "text": "Rarity: Rare\nGrim Shell\nSerpentscale Coat\nImplicits: 0\n+60 to maximum Life" })).unwrap();
        engine.call("add_socket_group", &json!({})).unwrap();
        engine.call("add_gem", &json!({ "groupIndex": 1, "nameSpec": "Fireball" })).unwrap();
    }

    fn boot(root: PathBuf, tag: &str) -> pob_engine::Engine {
        let user_dir = std::env::temp_dir().join(format!("pob-lan-{tag}-{}", std::process::id()));
        pob_engine::Engine::boot(pob_engine::EngineConfig { pob_root: root, user_dir, cache_dir: None, data_dir: None }).unwrap()
    }

    #[test]
    fn read_only_methods_leave_the_build_unchanged() {
        let Some(root) = pob_root() else {
            eprintln!("skipping: run pob-sync");
            return;
        };
        let engine = boot(root, "read");
        sample_build(&engine);
        let item = engine.call("get_items", &Value::Null).unwrap()["items"][0]["id"].clone();
        assert!(item.is_number(), "the sample build has an item");
        let params = |m: &str| match m {
            "item_tooltip" => json!({ "itemId": item, "statDifferences": false }),
            "gem_tooltip" => json!({ "groupIndex": 1, "gemIndex": 1 }),
            "get_overview_stats" => json!({ "fields": ["Life", "CombinedDPS"] }),
            _ => Value::Null,
        };
        let before = snapshot(&engine);
        for m in READ_ONLY {
            engine.call(m, &params(m)).unwrap_or_else(|e| panic!("{m}: {e}"));
            assert_eq!(snapshot(&engine), before, "{m} changed the build");
        }
    }

    #[test]
    fn the_snapshot_catches_a_rename() {
        let Some(root) = pob_root() else { return };
        let engine = boot(root, "rename");
        sample_build(&engine);
        let before = snapshot(&engine);
        engine.call("rename_skill_set", &json!({ "id": 1, "title": "Renamed" })).unwrap();
        assert_ne!(snapshot(&engine), before, "rename_skill_set changes the build without refresh(); the snapshot must see it");
    }
}
