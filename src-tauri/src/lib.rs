use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

mod art;
mod build_index;
mod copied_items;
mod downloads;
mod economy;
mod fonts;
mod game_data;
mod game_locale;
mod tree_art;
mod mcp;
mod lan;
mod tools;
mod plugins;
mod library;
mod corpus_meta;
mod local_folders;
mod ai;
mod agent;
mod browser;
mod decide;
mod sites;
mod source_net;
mod source_reader;
mod mobalytics;
mod native_engine;
mod maxroll;
mod character;
mod ggg;
mod community;
mod links;
mod link_handler;
mod diagnostics;
mod game;
mod gpu;
mod trade;
mod assistant;
mod item_window;
mod layout;
mod overlay_window;
mod tab_window;
mod threads;
#[cfg(desktop)]
mod tray;
mod stretch;
mod tts;
mod voxcpm;
mod voice;
mod wake;
mod web;
mod webview_health;
mod webview_keys;
mod window_frame;

use std::sync::Arc;

// Pulls mimalloc's static library into this target so `mi_collect` resolves.
use libmimalloc_sys as _;
use pob_engine::{EngineConfig, EngineHandle, EnginePool, EngineStatus, PoolStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{Emitter, Manager, State};

use game::Game;

/// The engine and pool booted on one game's PoB. Replaced whole when the
/// user switches game, so every clone taken before the switch keeps driving
/// the engine it was taken from until it is dropped.
pub(crate) struct Runtime {
    pub(crate) game: Game,
    pub(crate) engine: EngineHandle,
    pub(crate) pool: Arc<EnginePool>,
    pub(crate) pob_root: PathBuf,
}

pub(crate) struct AppState {
    rt: std::sync::RwLock<Runtime>,
    pub(crate) user_dir: PathBuf,
    builds_dirs: std::sync::RwLock<game::BuildsDirs>,
    build_index: build_index::BuildIndex,
    pub(crate) mcp: mcp::McpState,
    /// True until a game has been chosen, inferred from a file, or set by env.
    first_run: std::sync::atomic::AtomicBool,
    pending_link: std::sync::Mutex<Option<links::Link>>,
    session: SessionInfo,
    /// Cleared once the page has asked, so a reload does not offer recovery twice.
    recovery_pending: std::sync::atomic::AtomicBool,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
struct SessionInfo {
    unclean_exit: bool,
    safe_mode: bool,
}

fn session_marker(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("session.lock"))
}

fn safe_mode() -> bool {
    std::env::args().any(|a| a == "--safe-mode") || std::env::var_os("POB_REDUX_SAFE_MODE").is_some()
}

/// A leftover marker means a crash, unless another instance runs or another version (an update) wrote it.
fn begin_session(app: &tauri::AppHandle) -> SessionInfo {
    let safe_mode = safe_mode();
    let Some(marker) = session_marker(app) else {
        return SessionInfo { unclean_exit: false, safe_mode };
    };
    let version = app.package_info().version.to_string();
    let unclean_exit = std::fs::read_to_string(&marker).is_ok_and(|m| m.lines().next() == Some(version.as_str())) && !links::instance_running();
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&marker, format!("{version}\n{}", std::process::id()));
    if unclean_exit {
        log::warn!("session: the last run did not exit cleanly");
    }
    SessionInfo { unclean_exit, safe_mode }
}

#[tauri::command]
fn session_info(state: State<'_, AppState>) -> SessionInfo {
    SessionInfo {
        unclean_exit: state.recovery_pending.swap(false, std::sync::atomic::Ordering::Relaxed),
        safe_mode: state.session.safe_mode,
    }
}

#[tauri::command]
async fn export_diagnostics(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> Result<(), String> {
    let engine = state.engine().status();
    let pool = state.pool().status();
    let pob = std::fs::read_to_string(state.pob_root().join("SYNC.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| {
            let field = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("?").to_string();
            format!("{} ({})", field("upstream_version"), field("upstream_commit").chars().take(12).collect::<String>())
        })
        .unwrap_or_else(|| "unknown".into());
    let mcp = state.mcp.status();
    let mut facts: Vec<(&str, String)> = vec![
        ("Version", app.package_info().version.to_string()),
        ("System", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)),
        ("Game", state.game().id().to_string()),
        ("Path of Building", pob),
        ("Engine", format!("{:?}, boot {} ms{}", engine.state, engine.boot_ms.unwrap_or(0), engine.message.map(|m| format!(", {m}")).unwrap_or_default())),
        ("Native engine", state.engine().native().map_or("off", |native| native.state()).into()),
        ("Worker pool", format!("{} of {} ready", pool.ready, pool.size)),
        ("Updates", update_method().to_string()),
        ("MCP server", if mcp.running { format!("on, port {}", mcp.port) } else { "off".into() }),
        ("Last run ended cleanly", if state.session.unclean_exit { "no".into() } else { "yes".into() }),
        ("Safe mode", if state.session.safe_mode { "yes".into() } else { "no".into() }),
    ];
    facts.extend(diagnostics::graphics_facts(&app));
    facts.extend(webview_health::facts(&app));
    let mut secrets = ai::stored_keys(&app);
    secrets.extend(mcp::saved_token(&app));
    secrets.extend(ggg::secrets(&app));
    secrets.extend(community::secrets(&app));
    tauri::async_runtime::spawn_blocking(move || diagnostics::write_report(&app, &path, &facts, &secrets))
        .await
        .map_err(|e| e.to_string())?
}

impl AppState {
    pub(crate) fn runtime(&self) -> (Game, EngineHandle, Arc<EnginePool>, PathBuf) {
        let rt = self.rt.read().unwrap();
        (rt.game, rt.engine.clone(), rt.pool.clone(), rt.pob_root.clone())
    }
    pub(crate) fn engine(&self) -> EngineHandle {
        self.rt.read().unwrap().engine.clone()
    }
    pub(crate) fn pool(&self) -> Arc<EnginePool> {
        self.rt.read().unwrap().pool.clone()
    }
    pub(crate) fn pob_root(&self) -> PathBuf {
        self.rt.read().unwrap().pob_root.clone()
    }
    pub(crate) fn game(&self) -> Game {
        self.rt.read().unwrap().game
    }
    pub(crate) fn builds_dir(&self) -> PathBuf {
        let game = self.game();
        self.builds_dirs.read().unwrap().get(game).cloned().unwrap_or_else(|| builds_dir(&self.user_dir, game))
    }
}

/// Worker engines for parallel scoring: half the cores, capped — each is a
/// ~240 MB Lua state, booted on first use. `POB_REDUX_POOL=n` overrides.
fn pool_size() -> usize {
    if let Some(n) = std::env::var("POB_REDUX_POOL").ok().and_then(|v| v.parse::<usize>().ok()) {
        return n.clamp(1, 16);
    }
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    (cores / 2).clamp(1, 8)
}

#[tauri::command]
fn pool_status(state: State<'_, AppState>) -> PoolStatus {
    state.pool().status()
}

/// How long the pool must go unused before its workers are dropped.
const POOL_IDLE_RELEASE: std::time::Duration = std::time::Duration::from_secs(120);
const POOL_REAP_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// Watch the pool and drop its workers once scanning stops. This lives here
/// rather than on a frontend timer because scans also arrive over MCP, which
/// never touches the UI.
///
/// Dropping a worker ends its thread, but mimalloc holds the heap that thread
/// abandoned and a later worker maps fresh pages instead of reusing it, so the
/// process grows by a poolful on every scan cycle. `mi_collect` reclaims those
/// segments. It runs a tick after the release because the threads wind down on
/// their own time, and there is nothing to reclaim until they have.
static NEEDS_MI_COLLECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn request_heap_reclaim() {
    NEEDS_MI_COLLECT.store(true, std::sync::atomic::Ordering::Release);
}

fn spawn_pool_reaper(app: tauri::AppHandle) {
    // libmimalloc-sys re-exports only the allocation entry points; the symbol
    // itself is in the static library mimalloc links.
    extern "C" {
        fn mi_collect(force: bool);
    }
    std::thread::spawn(move || {
        let mut collect_next = false;
        loop {
            std::thread::sleep(POOL_REAP_EVERY);
            let pending = NEEDS_MI_COLLECT.swap(false, std::sync::atomic::Ordering::AcqRel);
            if std::mem::take(&mut collect_next) || pending {
                // SAFETY: mi_collect takes no pointers and is safe to call from
                // any thread at any time.
                unsafe { mi_collect(true) };
                log::info!("pool: reclaimed the released workers' heaps");
            }
            collect_next = app.state::<AppState>().pool().shrink_if_idle(POOL_IDLE_RELEASE) > 0;
        }
    });
}

#[tauri::command]
async fn pool_release(state: State<'_, AppState>) -> Result<usize, String> {
    let pool = state.pool();
    let n = tauri::async_runtime::spawn_blocking(move || pool.shrink_if_idle(POOL_IDLE_RELEASE))
        .await
        .map_err(|e| e.to_string())?;
    if n > 0 {
        request_heap_reclaim();
    }
    Ok(n)
}

#[tauri::command]
async fn pool_presync(state: State<'_, AppState>) -> Result<(), String> {
    let (_, engine, pool, _) = state.runtime();
    if pool.status().ready < pool.size() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || pob_engine::pool::presync_from(&engine, &pool).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pool_trim(state: State<'_, AppState>) -> Result<(), String> {
    let (_, engine, pool, _) = state.runtime();
    tauri::async_runtime::spawn_blocking(move || {
        pool.trim();
        engine.call("gc", Value::Null).map(|_| ()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn power_scan_parallel(
    state: State<'_, AppState>,
    stat: Option<String>,
    max_depth: Option<f64>,
    on_progress: tauri::ipc::Channel<u32>,
    on_partial: tauri::ipc::Channel<Value>,
) -> Result<CallResult, String> {
    let (_, engine, pool, _) = state.runtime();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = std::time::Instant::now();
        let progress = |done: usize, total: usize| {
            let _ = on_progress.send((done * 100 / total.max(1)) as u32);
        };
        let partial = |v: &Value| {
            let _ = on_partial.send(v.clone());
        };
        let result = pob_engine::pool::power_scan_with_fallback(
            &engine, &pool, stat.as_deref(), max_depth, &progress, &partial,
        ).map_err(|e| e.to_string())?;
        Ok(CallResult { result, elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0 })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn plan_points_parallel(state: State<'_, AppState>, stat: String, budget: u32) -> Result<CallResult, String> {
    let (_, engine, pool, _) = state.runtime();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = std::time::Instant::now();
        let result = pob_engine::pool::plan_points(&engine, &pool, &stat, budget.clamp(1, 120)).map_err(|e| e.to_string())?;
        Ok(CallResult { result, elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0 })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn gem_dps_parallel(state: State<'_, AppState>, group_index: u32) -> Result<CallResult, String> {
    let (_, engine, pool, _) = state.runtime();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = std::time::Instant::now();
        let result = pob_engine::pool::gem_dps_fill(&engine, &pool, group_index).map_err(|e| e.to_string())?;
        Ok(CallResult { result, elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0 })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct CallResult {
    result: Value,
    elapsed_ms: f64,
}

#[tauri::command]
async fn engine_call(
    state: State<'_, AppState>,
    method: String,
    params: Option<Value>,
) -> Result<CallResult, String> {
    let engine = state.engine();
    let out = tauri::async_runtime::spawn_blocking(move || {
        engine.call(&method, params.unwrap_or(Value::Null))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(CallResult { result: out.result, elapsed_ms: out.elapsed_ms })
}

#[tauri::command]
fn engine_status(state: State<'_, AppState>) -> EngineStatus {
    state.engine().status()
}

#[derive(Serialize)]
struct AppPaths {
    game: Game,
    pob_root: String,
    user_dir: String,
    builds_dir: String,
    default_builds_dir: String,
    sync: Option<Value>,
    /// A build file to open once the engine is ready: first CLI argument
    /// ending in .xml (file association / drag onto the exe) or POB_REDUX_OPEN.
    open_on_start: Option<String>,
    /// Dev hook: initial tab (POB_REDUX_VIEW), used by the screenshot harness.
    initial_view: Option<String>,
    /// Dev hook: open the assistant panel on boot (POB_REDUX_CHAT).
    /// Set it to "settings" to open the provider sheet too.
    chat_open: Option<String>,
    /// Dev hook: send one message on boot (POB_REDUX_CHAT_ASK).
    chat_ask: Option<String>,
    /// Dev hook: skip the write-approval gate for that run (POB_REDUX_CHAT_ALLOW).
    chat_allow: Option<String>,
    /// Dev hook: write the transcript here when a run ends (POB_REDUX_CHAT_LOG).
    chat_log: Option<String>,
    /// Dev hooks: provider id and model to select on boot (POB_REDUX_CHAT_PROVIDER, POB_REDUX_CHAT_MODEL).
    chat_provider: Option<String>,
    chat_model: Option<String>,
}

fn open_on_start() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|a| a.to_ascii_lowercase().ends_with(".xml") && Path::new(a).is_file())
        .or_else(|| std::env::var("POB_REDUX_OPEN").ok().filter(|p| Path::new(p).is_file()))
}

/// How this copy gets updates. The updater replaces the running binary, which on
/// Linux only works for an AppImage. An AUR install updates through pacman, a Nix
/// install through Nix, and a .deb or .rpm install has to fetch the new package.
#[tauri::command]
fn update_method() -> &'static str {
    if !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some() {
        return "self";
    }
    if std::env::current_exe().is_ok_and(|exe| exe.starts_with("/nix/store")) {
        return "nix";
    }
    let from_aur = std::fs::read_dir("/var/lib/pacman/local")
        .map(|dir| dir.flatten().any(|e| e.file_name().to_string_lossy().starts_with("pob-redux-bin-")))
        .unwrap_or(false);
    if from_aur {
        "aur"
    } else {
        "package"
    }
}

#[tauri::command]
fn app_paths(state: State<'_, AppState>) -> AppPaths {
    let pob_root = state.pob_root();
    let sync = std::fs::read_to_string(pob_root.join("SYNC.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    AppPaths {
        game: state.game(),
        pob_root: pob_root.to_string_lossy().to_string(),
        user_dir: state.user_dir.to_string_lossy().to_string(),
        builds_dir: state.builds_dir().to_string_lossy().to_string(),
        default_builds_dir: builds_dir(&state.user_dir, state.game()).to_string_lossy().to_string(),
        sync,
        open_on_start: open_on_start(),
        initial_view: std::env::var("POB_REDUX_VIEW").ok(),
        chat_open: std::env::var("POB_REDUX_CHAT").ok(),
        chat_ask: std::env::var("POB_REDUX_CHAT_ASK").ok(),
        chat_allow: std::env::var("POB_REDUX_CHAT_ALLOW").ok(),
        chat_log: std::env::var("POB_REDUX_CHAT_LOG").ok(),
        chat_provider: std::env::var("POB_REDUX_CHAT_PROVIDER").ok(),
        chat_model: std::env::var("POB_REDUX_CHAT_MODEL").ok(),
    }
}

pub(crate) fn builds_dir(user_dir: &Path, game: Game) -> PathBuf {
    user_dir.join(game.user_subdir()).join("Builds")
}

/// Choose the current game's builds folder; `None` goes back to the default under Documents.
#[tauri::command]
fn set_builds_dir(app: tauri::AppHandle, state: State<'_, AppState>, dir: Option<String>) -> Result<String, String> {
    let game = state.game();
    let dir = dir.map(|d| PathBuf::from(d.trim())).filter(|d| !d.as_os_str().is_empty());
    if let Some(d) = &dir {
        if !d.is_absolute() {
            return Err(format!("not a full folder path: {}", d.display()));
        }
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let mut settings = game::load_settings(&app);
    settings.builds_dirs.set(game, dir.clone());
    game::save_settings(&app, &settings)?;
    state.builds_dirs.write().unwrap().set(game, dir);
    Ok(state.builds_dir().to_string_lossy().to_string())
}

#[tauri::command]
async fn read_tree_json(state: State<'_, AppState>, version: String) -> Result<String, String> {
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid tree version".into());
    }
    let path = state.pob_root().join("TreeData").join(&version).join("tree.json");
    tauri::async_runtime::spawn_blocking(move || std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display())))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn read_tree_keywords(state: State<'_, AppState>, version: String) -> Result<Option<String>, String> {
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid tree version".into());
    }
    let path = state.pob_root().join("TreeData").join(&version).join("keywords.json");
    tauri::async_runtime::spawn_blocking(move || match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub(crate) struct BuildEntry {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) folder: String,
    pub(crate) class_name: Option<String>,
    pub(crate) ascend_class_name: Option<String>,
    pub(crate) level: Option<u32>,
    pub(crate) modified: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) life: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) energy_shield: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ehp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) dps: Option<f64>,
}

#[tauri::command]
async fn list_builds(state: State<'_, AppState>) -> Result<Vec<BuildEntry>, String> {
    let dir = state.builds_dir();
    tauri::async_runtime::spawn_blocking(move || scan_builds(&dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn index_builds(app: tauri::AppHandle) -> Result<std::collections::HashMap<String, build_index::BuildDetail>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.build_index.scan(&state.builds_dir(), &state.pob_root())
    })
    .await
    .map_err(|e| e.to_string())
}

pub(crate) fn scan_builds(root: &Path) -> Result<Vec<BuildEntry>, String> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return Ok(out);
    }
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("xml") {
            continue;
        }
        let md = entry.metadata().map_err(|e| e.to_string())?;
        let modified = md
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let head = read_head(path, 16384);
        let mut tag = "";
        let mut stats: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for event in build_index::events(&head) {
            match event {
                build_index::Event::Open { name: "Build", attrs, .. } => tag = attrs,
                build_index::Event::Open { name: "PlayerStat", attrs, .. } => {
                    let value = build_index::attr(attrs, "value").and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
                    if let (Some(stat), Some(value)) = (build_index::attr(attrs, "stat"), value) {
                        stats.entry(stat.into_owned()).or_insert(value);
                    }
                }
                build_index::Event::Close("Build") => break,
                _ => {}
            }
        }
        let attr = |name: &str| build_index::attr(tag, name).map(|v| v.into_owned());
        let stat = |name: &str| stats.get(name).copied();
        let folder = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        out.push(BuildEntry {
            path: path.to_string_lossy().to_string(),
            name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            folder,
            class_name: attr("className"),
            ascend_class_name: attr("ascendClassName").filter(|s| s != "None"),
            level: attr("level").and_then(|l| l.parse().ok()),
            modified,
            life: stat("Life"),
            energy_shield: stat("EnergyShield"),
            ehp: stat("TotalEHP"),
            dps: stat("FullDPS").filter(|v| *v > 0.0).or_else(|| stat("CombinedDPS")).or_else(|| stat("TotalDPS")),
        });
    }
    out.sort_by(|a, b| b.modified.partial_cmp(&a.modified).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

fn read_head(path: &Path, max: usize) -> String {
    use std::io::Read;
    let mut buf = vec![0u8; max];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    String::from_utf8_lossy(&buf[..n]).to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchedCode {
    pub(crate) site: String,
    pub(crate) code: String,
}

/// Fetch a raw PoB build code from a share link (pobb.in, Maxroll, poe.ninja, …).
/// The result feeds the bridge's `load_build_code`, PoB's own decode path.
#[tauri::command]
async fn fetch_build_code(url: String) -> Result<FetchedCode, String> {
    fetch_code(&url).await
}

#[tauri::command]
fn build_link_site(url: String) -> Option<&'static str> {
    sites::download_url(&url).map(|(site, _)| site)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SharedLink {
    site: String,
    url: String,
}

/// Upload a build code to a sharing site and return the link, as PoB's
/// Import/Export tab does with its "Share" button.
#[tauri::command]
async fn share_build_code(state: State<'_, AppState>, site: String, code: String) -> Result<SharedLink, String> {
    let game = state.game();
    let target = sites::upload_target(game, &site).ok_or_else(|| {
        format!("Unknown share site {site:?}. Sites: {}.", sites::upload_targets(game).iter().map(|t| t.label).collect::<Vec<_>>().join(", "))
    })?;
    let code = code.trim();
    if code.is_empty() {
        return Err("nothing to share: the build code is empty".into());
    }
    let client = reqwest::Client::builder()
        .user_agent("pob-redux/0.1 Path of Building")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let body = format!("{}{}", target.post_fields, code);
    let content_type = if target.post_fields.is_empty() { "text/plain" } else { "application/x-www-form-urlencoded" };
    let resp = client
        .post(target.post_url)
        .header("content-type", content_type)
        .body(body)
        .send()
        .await
        .map_err(|e| format!("{}: {e}", target.label))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("{}: {e}", target.label))?;
    if !status.is_success() {
        let detail = text.trim();
        let detail = if detail.is_empty() { String::new() } else { format!(": {}", detail.chars().take(200).collect::<String>()) };
        return Err(format!("{} returned HTTP {status}{detail}", target.label));
    }
    let id = text.trim();
    if id.is_empty() || id.contains('<') {
        return Err(format!("{} did not return a link", target.label));
    }
    Ok(SharedLink { site: target.label.to_string(), url: format!("{}{}", target.code_out, id) })
}

/// Resolve a Mobalytics build page: its PoB code, if the author attached one,
/// and one Build Planner file per variant.
#[tauri::command]
async fn mobalytics_resolve(url: String) -> Result<mobalytics::Resolved, String> {
    mobalytics::resolve(&url).await
}

/// Resolve a Maxroll build guide or planner to the PoB links it offers.
#[tauri::command]
async fn maxroll_resolve(url: String) -> Result<maxroll::Resolved, String> {
    maxroll::resolve(&url).await
}

#[derive(Deserialize)]
struct GameBuildFile {
    name: String,
    json: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedGameBuild {
    name: String,
    path: String,
    replaced: bool,
}

/// Write Build Planner files into the game's folder. The game only scans the
/// folder root, so every file lands there flat. A file of the same name from
/// the same `link` is replaced (the guide was updated); any other clash gets
/// a numbered suffix.
#[tauri::command]
fn save_game_build_files(state: State<'_, AppState>, dir: Option<String>, files: Vec<GameBuildFile>) -> Result<Vec<SavedGameBuild>, String> {
    let dir = planner_dir(&state, dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        let parsed: serde_json::Value = serde_json::from_str(&file.json).map_err(|e| format!("{}: not a Build Planner file: {e}", file.name))?;
        let link = parsed.get("link").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
        let mut stem: String = file.name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
        stem = stem.trim().trim_end_matches('.').chars().take(120).collect();
        if stem.is_empty() {
            stem = "Build".into();
        }
        let mut path = dir.join(format!("{stem}.build"));
        let mut replaced = false;
        let mut n = 2;
        while path.exists() {
            let same_source = !link.is_empty()
                && std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                    .and_then(|v| v.get("link").and_then(serde_json::Value::as_str).map(|l| l == link))
                    .unwrap_or(false);
            if same_source {
                replaced = true;
                break;
            }
            path = dir.join(format!("{stem} ({n}).build"));
            n += 1;
        }
        std::fs::write(&path, file.json.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(SavedGameBuild { name: stem, path: path.to_string_lossy().to_string(), replaced });
    }
    Ok(out)
}

pub(crate) async fn fetch_code(url: &str) -> Result<FetchedCode, String> {
    fetch_code_depth(url, 0).await
}

fn fetch_client() -> Result<reqwest::Client, String> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::Client::builder()
        .user_agent("pob-redux/0.1 Path of Building")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = CLIENT.set(built.clone());
    Ok(built)
}

async fn fetch_code_depth(url: &str, depth: u8) -> Result<FetchedCode, String> {
    if depth >= 3 {
        return Err("too many redirects while resolving build link".into());
    }
    if mobalytics::build_link(url).is_some() {
        let r = mobalytics::resolve(url).await?;
        let code = r.pob_code.ok_or_else(|| {
            format!("That Mobalytics build has no Path of Building code, only {} Build Planner files (use the Builds tab to import those)", r.variants.len())
        })?;
        if code.starts_with("http://") || code.starts_with("https://") {
            return Box::pin(fetch_code_depth(&code, depth + 1)).await;
        }
        return Ok(FetchedCode { site: "Mobalytics".into(), code });
    }
    if maxroll::page(url).is_some() {
        let r = maxroll::resolve(url).await?;
        let first = r.links.first().ok_or_else(|| format!("The Maxroll page {} has no Path of Building link", r.url))?;
        return Box::pin(fetch_code_depth(&first.url, depth + 1)).await;
    }
    if sites::needs_copied_code(url) {
        return Err("Solved Exile links cannot be read directly. Open the build there, copy its code and paste that instead.".into());
    }
    let (site, download) =
        sites::download_url(url).ok_or_else(|| format!("Unrecognised build link. Supported sites: {}.", sites::SUPPORTED))?;
    let client = fetch_client()?;
    let resp = client.get(&download).send().await.map_err(|e| format!("{site}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{site} returned HTTP {status}"));
    }
    let text = resp.text().await.map_err(|e| format!("{site}: {e}"))?;
    let code = text.trim().to_string();
    if code.is_empty() {
        return Err(format!("{site} returned an empty response"));
    }
    Ok(FetchedCode { site: site.to_string(), code })
}

fn ensure_in_builds(root: &Path, path: &Path) -> Result<(), String> {
    let canon = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if canon.starts_with(&root) {
        Ok(())
    } else {
        Err("path is outside the builds folder".into())
    }
}

pub(crate) fn ensure_build_target_in_builds(root: &Path, path: &Path) -> Result<(), String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
        return Err(format!("{}: a build file must end in .xml", path.display()));
    }
    if !path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(format!("{}: give a full path without ..", path.display()));
    }
    if let Ok(md) = std::fs::symlink_metadata(path) {
        if md.file_type().is_symlink() {
            return Err("build target cannot be a symlink".into());
        }
        return ensure_in_builds(root, path);
    }
    let existing = path.ancestors().skip(1).find(|a| a.exists()).ok_or_else(|| format!("{}: no such folder", path.display()))?;
    ensure_in_builds(root, existing)
}

pub(crate) fn ensure_build_file_allowed(builds_root: &Path, planner_root: &Path, path: &Path) -> Result<(), String> {
    if path.components().any(|c| c == std::path::Component::ParentDir) {
        return Err("path cannot contain ..".into());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("xml") {
        ensure_in_builds(builds_root, path)
    } else if ext.eq_ignore_ascii_case("build") {
        ensure_in_builds(planner_root, path)
    } else {
        Err("only .xml and .build files can be opened".into())
    }
}

fn safe_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name == "." || name == ".." {
        return Err(format!("invalid name: {name:?}"));
    }
    Ok(name)
}

fn safe_folder(root: &Path, folder: &str) -> Result<PathBuf, String> {
    let mut dir = root.to_path_buf();
    for seg in folder.split('/').filter(|s| !s.is_empty()) {
        dir.push(safe_name(seg)?);
    }
    Ok(dir)
}

#[tauri::command]
fn rename_build(state: State<'_, AppState>, path: String, new_name: String) -> Result<String, String> {
    let src = PathBuf::from(&path);
    ensure_in_builds(&state.builds_dir(), &src)?;
    let dst = src.with_file_name(format!("{}.xml", safe_name(&new_name)?));
    if dst.exists() && dst.canonicalize().ok() != src.canonicalize().ok() {
        return Err(format!("{} already exists", dst.display()));
    }
    std::fs::rename(&src, &dst).map_err(|e| e.to_string())?;
    Ok(dst.to_string_lossy().to_string())
}

#[tauri::command]
fn duplicate_build(state: State<'_, AppState>, path: String, new_name: String) -> Result<String, String> {
    let src = PathBuf::from(&path);
    ensure_in_builds(&state.builds_dir(), &src)?;
    if src.extension().and_then(|e| e.to_str()) != Some("xml") {
        return Err("only .xml builds can be duplicated".into());
    }
    let name = safe_name(&new_name)?;
    let bytes = std::fs::read(&src).map_err(|e| e.to_string())?;
    for n in 1..1000 {
        let dst = src.with_file_name(if n == 1 { format!("{name}.xml") } else { format!("{name} {n}.xml") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&dst) {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(&bytes).map_err(|e| e.to_string())?;
                return Ok(dst.to_string_lossy().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dst.display())),
        }
    }
    Err(format!("too many copies of {name}"))
}

#[tauri::command]
fn move_build(state: State<'_, AppState>, path: String, folder: String) -> Result<String, String> {
    let root = state.builds_dir();
    let src = PathBuf::from(&path);
    ensure_in_builds(&root, &src)?;
    let dir = safe_folder(&root, &folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = dir.join(src.file_name().ok_or("bad path")?);
    if dst == src {
        return Ok(path);
    }
    if dst.exists() {
        return Err(format!("{} already exists", dst.display()));
    }
    std::fs::rename(&src, &dst).map_err(|e| e.to_string())?;
    Ok(dst.to_string_lossy().to_string())
}

#[tauri::command]
fn delete_build(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let src = PathBuf::from(&path);
    ensure_in_builds(&state.builds_dir(), &src)?;
    if src.extension().and_then(|e| e.to_str()) != Some("xml") {
        return Err("only .xml builds can be deleted".into());
    }
    std::fs::remove_file(&src).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_build_folder(state: State<'_, AppState>, folder: String) -> Result<(), String> {
    let dir = safe_folder(&state.builds_dir(), &folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_build_folder(state: State<'_, AppState>, folder: String) -> Result<(), String> {
    let root = state.builds_dir();
    let dir = safe_folder(&root, &folder)?;
    if dir == root {
        return Err("that is the builds folder itself".into());
    }
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    // Only an empty one goes, so a build is never deleted along with it.
    if std::fs::read_dir(&dir).map_err(|e| e.to_string())?.next().is_some() {
        return Err("the folder still has something in it".into());
    }
    std::fs::remove_dir(&dir).map_err(|e| e.to_string())
}

fn rename_folder(root: &Path, folder: &str, new_name: &str) -> Result<String, String> {
    let src = safe_folder(root, folder)?;
    if src == root {
        return Err("that is the builds folder itself".into());
    }
    if !src.is_dir() {
        return Err(format!("{} is not a folder", src.display()));
    }
    let dst = src.with_file_name(safe_name(new_name)?);
    // A case-only rename finds itself on a case-insensitive file system.
    if dst.exists() && dst.canonicalize().ok() != src.canonicalize().ok() {
        return Err(format!("{} already exists", dst.display()));
    }
    std::fs::rename(&src, &dst).map_err(|e| e.to_string())?;
    let rel = dst.strip_prefix(root).map_err(|e| e.to_string())?;
    Ok(rel.to_string_lossy().replace('\\', "/"))
}

#[tauri::command]
fn rename_build_folder(state: State<'_, AppState>, folder: String, new_name: String) -> Result<String, String> {
    rename_folder(&state.builds_dir(), &folder, &new_name)
}

#[tauri::command]
async fn list_build_folders(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let root = state.builds_dir();
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        if !root.is_dir() {
            return Ok(out);
        }
        for entry in walkdir::WalkDir::new(&root).min_depth(1).into_iter().flatten() {
            if entry.file_type().is_dir() {
                if let Ok(rel) = entry.path().strip_prefix(&root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        out.sort();
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameBuildList {
    dir: String,
    exists: bool,
    builds: Vec<GameBuildEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameBuildEntry {
    path: String,
    name: String,
    author: Option<String>,
    ascendancy: Option<String>,
    modified: f64,
}

/// The game's Build Planner folder, or the user's override of it.
pub(crate) fn planner_dir(state: &AppState, dir: Option<String>) -> PathBuf {
    dir.filter(|d| !d.trim().is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        // user_dir is the Documents folder (PoB appends its own subdir)
        state.user_dir.join("My Games").join("Path of Exile 2").join("BuildPlanner")
    })
}

/// List the game's Build Planner files (*.build). `dir` overrides the default
/// `Documents\My Games\Path of Exile 2\BuildPlanner`.
#[tauri::command]
async fn list_game_builds(state: State<'_, AppState>, dir: Option<String>) -> Result<GameBuildList, String> {
    let dir = planner_dir(&state, dir);
    tauri::async_runtime::spawn_blocking(move || scan_game_builds(dir))
        .await
        .map_err(|e| e.to_string())?
}

fn scan_game_builds(dir: PathBuf) -> Result<GameBuildList, String> {
    let mut builds = Vec::new();
    let exists = dir.is_dir();
    if exists {
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("build") {
                continue;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            // name and author live in the JSON; the filename is the game's
            // truncated copy of the name
            let json = read_text_lossy(&path.to_string_lossy())
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let field = |key: &str| {
                json.as_ref()
                    .and_then(|v| v.get(key))
                    .and_then(|n| n.as_str())
                    .filter(|n| !n.trim().is_empty())
                    .map(|n| n.to_string())
            };
            builds.push(GameBuildEntry {
                path: path.to_string_lossy().to_string(),
                name: field("name").unwrap_or(stem),
                author: field("author"),
                ascendancy: field("ascendancy").or_else(|| field("ascendancy_class")),
                modified,
            });
        }
        builds.sort_by(|a, b| b.modified.partial_cmp(&a.modified).unwrap_or(std::cmp::Ordering::Equal));
    }
    Ok(GameBuildList { dir: dir.to_string_lossy().to_string(), exists, builds })
}

/// Set the `name` and/or `author` of a game Build Planner file in place;
/// an empty author clears it. The rest of the JSON is kept as the game wrote
/// it, so a later import sees the same build. The file keeps its own name:
/// the game shows the name inside the JSON.
#[tauri::command]
fn set_game_build_meta(path: String, name: Option<String>, author: Option<String>) -> Result<(), String> {
    let p = Path::new(&path);
    if p.components().any(|c| c == std::path::Component::ParentDir)
        || p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("build")) != Some(true)
    {
        return Err("not a .build file".into());
    }
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing to modify symlink".into());
    }
    let text = read_text_lossy(&path)?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: not a valid .build file: {e}"))?;
    let obj = v.as_object_mut().ok_or_else(|| format!("{path}: not a valid .build file"))?;
    if let Some(name) = name {
        let name = name.trim();
        if name.is_empty() {
            return Err("a build needs a name".into());
        }
        obj.insert("name".into(), Value::String(name.to_string()));
    }
    if let Some(author) = author {
        let author = author.trim();
        if author.is_empty() {
            obj.remove("author");
        } else {
            obj.insert("author".into(), Value::String(author.to_string()));
        }
    }
    let out = serde_json::to_string(&v).map_err(|e| e.to_string())?;
    if !art::write_atomic(p, out.as_bytes()) {
        return Err(format!("{path}: could not write file"));
    }
    Ok(())
}

/// Read a text file tolerantly: UTF-16 (either BOM) is converted, a UTF-8 BOM
/// is stripped, and invalid UTF-8 bytes are replaced rather than failing.
pub(crate) fn read_text_lossy(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let utf16: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&utf16)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let utf16: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&utf16)
    } else {
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
        String::from_utf8_lossy(b).into_owned()
    };
    Ok(text)
}

fn check_text_path(path: &Path, exts: &[&str]) -> Result<(), String> {
    if !path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir) {
        return Err("path must be absolute without ..".into());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !exts.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        return Err(format!("unsupported file type: .{ext}"));
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("symlinks are not allowed".into());
    }
    Ok(())
}

#[tauri::command]
fn read_text_file(path: String) -> Result<String, String> {
    let p = Path::new(&path);
    check_text_path(p, &["build", "xml", "json", "txt"])?;
    let meta = std::fs::metadata(p).map_err(|e| format!("{path}: {e}"))?;
    if meta.len() > 32 * 1024 * 1024 {
        return Err("file is larger than 32 MB".into());
    }
    read_text_lossy(&path)
}

// The webview names the paths, so only .build files directly in `dir` may be recycled.
#[tauri::command]
async fn trash_planner_files(dir: String, paths: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(dir) = std::fs::canonicalize(&dir) else { return Ok(0) };
        let doomed: Vec<PathBuf> = paths
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.is_file() && p.parent() == Some(dir.as_path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("build")))
            .collect();
        if doomed.is_empty() {
            return Ok(0);
        }
        trash::delete_all(&doomed).map_err(|e| e.to_string())?;
        Ok(doomed.len())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn write_text_file(path: String, contents: String) -> Result<(), String> {
    let p = Path::new(&path);
    check_text_path(p, &["xml", "build", "json"])?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if !art::write_atomic(p, contents.as_bytes()) {
        return Err(format!("{path}: could not write file"));
    }
    Ok(())
}

/// The assistant's log file: one JSON line per run, written by the panel so
/// a failure can be reported with its context. Lives next to providers.json.
fn ai_log_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?.join("logs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("assistant.log"))
}

/// Append one line to the assistant log, rotating once it passes 4 MB so it
/// never grows without bound. Returns the log path.
#[tauri::command]
fn ai_log_append(app: tauri::AppHandle, line: String) -> Result<String, String> {
    use std::io::Write;
    let path = ai_log_path(&app)?;
    if std::fs::metadata(&path).map(|m| m.len() > 4 * 1024 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let line = line.replace(['\n', '\r'], " ");
    writeln!(f, "{line}").map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// Show the assistant log in the file manager.
#[tauri::command]
async fn ai_log_reveal(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = ai_log_path(&app)?;
        if !path.is_file() {
            std::fs::write(&path, "").map_err(|e| e.to_string())?;
        }
        browser::reveal(&app, &path)?;
        Ok(path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The system instructions for the chat panel: the same text the MCP server
/// sends to external clients.
#[tauri::command]
fn ai_instructions(state: State<'_, AppState>) -> String {
    tools::assistant_instructions(state.game())
}

/// The tool registry as JSON Schema, for the in-app chat panel. Same list the
/// MCP server serves over `tools/list`.
#[tauri::command]
fn ai_tools(state: State<'_, AppState>) -> Vec<tools::ToolDef> {
    tools::defs(state.game())
}

/// Run one tool against the open build. Goes through `tools::dispatch`, so it
/// behaves exactly as the same call would over MCP and emits `mcp:changed`.
#[tauri::command]
async fn ai_call_tool(
    app: tauri::AppHandle,
    name: String,
    args: Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<serde_json::Value, String> {
    let ctx = mcp::tool_context(&app);
    tools::dispatch(ctx, name, args.unwrap_or_default())
        .await
        .map(|(value, _)| value)
        .map_err(|e| match e {
            tools::ToolError::Invalid(m) | tools::ToolError::Failed(m) => m,
        })
}

/// Locate a game's vendored PoB program: an explicit override, the bundled
/// resources, or (dev builds) the pob-sync output next to this crate.
fn find_pob_root(app: &tauri::AppHandle, game: Game) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var(game.env_root()) {
        candidates.push(PathBuf::from(p));
    }
    if let Ok(res) = app.path().resource_dir() {
        candidates.push(res.join(game.resource_dir()));
        candidates.push(res.join("resources").join(game.resource_dir()));
    }
    if cfg!(debug_assertions) {
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(game.resource_dir()));
    }
    candidates.into_iter().find(|p| p.join("Launch.lua").is_file())
}

/// The game to boot: `POB_REDUX_GAME`, then the link or build file the app
/// was opened with, then the saved choice. With none of those the app boots
/// PoE2 and asks (`first_run`).
fn startup_game(app: &tauri::AppHandle, link: Option<&links::Link>) -> (Game, bool) {
    if let Some(g) = std::env::var("POB_REDUX_GAME").ok().and_then(|v| Game::from_id(&v)) {
        return (g, false);
    }
    if let Some(link) = link {
        return (link.game, false);
    }
    if let Some(g) = open_on_start().and_then(|p| Game::of_build_xml(&read_head(Path::new(&p), 4096))) {
        return (g, false);
    }
    match game::load_settings(app).game {
        Some(g) => (g, false),
        None => (Game::Poe2, true),
    }
}

/// Boot an engine, and an idle pool, on a game's PoB root.
fn boot_runtime(app: &tauri::AppHandle, game: Game, user_dir: &Path) -> Runtime {
    let pob_root = find_pob_root(app, game).unwrap_or_else(|| {
        log::error!("no PoB program found for {}; run `cargo run -p pob-sync -- --game {}` first", game.id(), game.id());
        PathBuf::from("resources").join(game.resource_dir())
    });
    log::info!("pob root: {}", pob_root.display());
    // Safe mode compiles PoB from source, so a bad cache cannot keep the app from starting.
    let cache_dir = if safe_mode() { None } else { app.path().app_cache_dir().ok().map(|d| d.join("engine")) };
    let cfg = EngineConfig { pob_root: pob_root.clone(), user_dir: user_dir.to_path_buf(), cache_dir, data_dir: game_data::dir(app, game) };
    let native = native_engine::on_at_start(app);
    log::info!("native engine: {}", if native { "on" } else { "off" });
    let engine = EngineHandle::spawn_for_app(cfg.clone(), native);
    // Workers boot on the first scan and are released again once the pool
    // goes idle. Warming them here cost every session ~240 MB per worker for
    // a feature most sessions never reach.
    let pool = Arc::new(EnginePool::new(cfg, pool_size()));
    pool.set_native(native);
    Runtime { game, engine, pool, pob_root }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameStatus {
    game: Game,
    first_run: bool,
}

fn game_status_of(state: &AppState) -> GameStatus {
    GameStatus {
        game: state.game(),
        first_run: state.first_run.load(std::sync::atomic::Ordering::Relaxed),
    }
}

#[tauri::command]
fn game_status(state: State<'_, AppState>) -> GameStatus {
    game_status_of(&state)
}

/// Held while the engine is replaced or changed over.
pub(crate) static ENGINE_SWITCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Choose the game. A change swaps the engine and pool for ones booted on the
/// other PoB; the caller polls `engine_status` until it is ready. The choice
/// is saved for the next start.
#[tauri::command]
async fn set_game(app: tauri::AppHandle, state: State<'_, AppState>, game: Game) -> Result<GameStatus, String> {
    let _switch = ENGINE_SWITCH.lock().await;
    state.first_run.store(false, std::sync::atomic::Ordering::Relaxed);
    let switching = state.game() != game;
    if switching && find_pob_root(&app, game).is_none() {
        return Err(format!("{} data is missing: run pob-sync --game {}", game.user_subdir(), game.id()));
    }
    let mut settings = game::load_settings(&app);
    settings.game = Some(game);
    game::save_settings(&app, &settings)?;
    if switching {
        let collecting = copied_items::before_game_change(&app);
        let fresh = boot_runtime(&app, game, &state.user_dir);
        let root = fresh.pob_root.clone();
        let old = std::mem::replace(&mut *state.rt.write().unwrap(), fresh);
        copied_items::after_game_change(&app, collecting);
        downloads::start(&app, game, root);
        tauri::async_runtime::spawn_blocking(move || {
            old.pool.release();
            old.engine.shutdown();
            request_heap_reclaim();
        });
    }
    Ok(game_status_of(&state))
}

/// Which game a build file belongs to, from its root element.
#[tauri::command]
fn build_file_game(path: String) -> Option<Game> {
    Game::of_build_xml(&read_head(Path::new(&path), 4096))
}

#[tauri::command]
fn build_xml_game(xml: String) -> Option<Game> {
    Game::of_build_xml(&xml)
}

fn find_user_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(p) = std::env::var("POB_REDUX_USER_DIR") {
        return PathBuf::from(p);
    }
    app.path()
        .document_dir()
        .or_else(|_| app.path().app_data_dir())
        .unwrap_or_else(|_| std::env::temp_dir().join("pob-redux"))
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(b[i + 1]), hex_nibble(b[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn is_safe_asset_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains(['\\', ':', '\0'])
        && Path::new(rel).components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Serves files from the vendored PoB directory to the webview as
/// `pobasset://localhost/<relative path>` (Windows: `http://pobasset.localhost/...`).
/// Used for tree sprite sheets, which are too large to ship over IPC.
pub(crate) fn respond_on_main(app: &tauri::AppHandle, responder: tauri::UriSchemeResponder, response: tauri::http::Response<Vec<u8>>) {
    if cfg!(target_os = "macos") {
        // WebKit throws if a cancelled request is answered, and wry can only see the cancel from the main thread.
        let _ = app.run_on_main_thread(move || responder.respond(response));
    } else {
        responder.respond(response);
    }
}

fn serve_pob_asset(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    use tauri::http::{header, Response, StatusCode};
    let respond = |status: StatusCode, body: Vec<u8>, mime: &str| {
        let cache = if status == StatusCode::OK { "max-age=3600" } else { "no-store" };
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, cache)
            .body(body)
            .unwrap()
    };
    let rel = percent_decode(request.uri().path().trim_start_matches('/'));
    if !is_safe_asset_rel(&rel) {
        responder.respond(respond(StatusCode::FORBIDDEN, Vec::new(), "text/plain"));
        return;
    }
    let app = ctx.app_handle().clone();
    let pob_root = app.state::<AppState>().pob_root();
    tauri::async_runtime::spawn_blocking(move || {
        let response = match tree_art::locate(&app, &pob_root, &rel) {
            None => respond(StatusCode::NOT_FOUND, Vec::new(), "text/plain"),
            Some(path) => {
                let mime = match path.extension().and_then(|e| e.to_str()) {
                    Some("png") => "image/png",
                    Some("webp") => "image/webp",
                    Some("json") => "application/json",
                    Some("jpg") | Some("jpeg") => "image/jpeg",
                    _ => "application/octet-stream",
                };
                match std::fs::read(&path) {
                    Ok(bytes) => respond(StatusCode::OK, bytes, mime),
                    Err(_) => respond(StatusCode::NOT_FOUND, Vec::new(), "text/plain"),
                }
            }
        };
        respond_on_main(&app, responder, response);
    });
}

/// Windows and Linux pass the launch link as an argument; macOS through the deep-link plugin.
fn start_link(app: &tauri::AppHandle) -> Option<links::Link> {
    if let Some(link) = links::from_args() {
        return Some(link);
    }
    #[cfg(desktop)]
    {
        use tauri_plugin_deep_link::DeepLinkExt;
        if let Ok(Some(urls)) = app.deep_link().get_current() {
            return urls.iter().find_map(|u| links::parse(u.as_str()));
        }
    }
    None
}

fn deliver_link(app: &tauri::AppHandle, link: links::Link) {
    log::info!("link: {}", link.url);
    *app.state::<AppState>().pending_link.lock().unwrap() = Some(link);
    #[cfg(desktop)]
    tray::show(app);
    #[cfg(not(desktop))]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    let _ = app.emit("open-link", ());
}

fn watch_links(app: &tauri::AppHandle) {
    let handle = app.clone();
    #[cfg(desktop)]
    let show = {
        let app = app.clone();
        move || tray::bring_back(&app)
    };
    #[cfg(not(desktop))]
    let show = || false;
    links::listen(move |link| deliver_link(&handle, link), show);
    #[cfg(desktop)]
    {
        use tauri_plugin_deep_link::DeepLinkExt;
        // An AppImage has no installer to register the schemes.
        #[cfg(target_os = "linux")]
        if std::env::var_os("APPIMAGE").is_some() {
            let reg_handle = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = reg_handle.deep_link().register_all() {
                    log::warn!("links: could not register the pob schemes: {e}");
                }
            });
        }
        let handle = app.clone();
        app.deep_link().on_open_url(move |event| {
            for url in event.urls() {
                if let Some(link) = links::parse(url.as_str()) {
                    deliver_link(&handle, link);
                }
            }
        });
    }
}

#[tauri::command]
fn take_open_link(state: State<'_, AppState>) -> Option<links::Link> {
    state.pending_link.lock().unwrap().take()
}

#[cfg(target_os = "linux")]
pub use gpu::prepare as prepare_gpu;

/// Returns true when the process handled an installer step or handed a deep link to an existing instance.
pub fn pre_start() -> bool {
    if link_handler::installer_step() {
        return true;
    }
    if let Some(raw) = std::env::args().skip(1).find(|a| links::parse(a).is_some()) {
        if links::hand_off(&raw) {
            return true;
        }
    }
    std::env::args().len() == 1 && links::show_running()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if pre_start() {
        return;
    }
    diagnostics::install_panic_hook();
    pob_engine::install_tls_provider();

    let builder = tauri::Builder::default()
        .plugin(diagnostics::log_plugin())
        .plugin(webview_health::plugin())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_process::init());
    // Registered on the builder: Tauri creates the main window before setup runs.
    #[cfg(desktop)]
    let builder = builder.plugin(
        tauri_plugin_window_state::Builder::new()
            .with_state_flags(
                tauri_plugin_window_state::StateFlags::POSITION
                    | tauri_plugin_window_state::StateFlags::SIZE
                    | tauri_plugin_window_state::StateFlags::MAXIMIZED,
            )
            .with_filter(|label| label == "main")
            .build(),
    );
    builder
        .register_asynchronous_uri_scheme_protocol("pobasset", serve_pob_asset)
        .register_asynchronous_uri_scheme_protocol("pobart", art::serve)
        .register_asynchronous_uri_scheme_protocol("pobplugin", plugins::serve)
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" && tray::keeps_running(window.app_handle()) {
                    api.prevent_close();
                    tray::hide_all(window.app_handle());
                }
            }
        })
        .setup(|app| {
            if let Some(main) = app.get_webview_window("main") {
                webview_keys::disable_browser_keys(&main);
            }
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_deep_link::init())?;
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
            let handle = app.handle();
            let link = start_link(handle);
            let user_dir = find_user_dir(handle);
            let (game, first_run) = startup_game(handle, link.as_ref());
            log::info!("game: {}", game.id());
            log::info!("user dir: {}", user_dir.display());
            let rt = boot_runtime(handle, game, &user_dir);
            let pob_root = rt.pob_root.clone();
            let session = begin_session(handle);
            app.manage(AppState {
                rt: std::sync::RwLock::new(rt),
                user_dir,
                builds_dirs: std::sync::RwLock::new(game::load_settings(handle).builds_dirs),
                build_index: build_index::BuildIndex::default(),
                mcp: mcp::McpState::new(),
                first_run: std::sync::atomic::AtomicBool::new(first_run),
                pending_link: std::sync::Mutex::new(link),
                recovery_pending: std::sync::atomic::AtomicBool::new(session.unclean_exit),
                session,
            });
            plugins::init(app.handle());
            source_reader::init(app.handle());
            downloads::start(app.handle(), game, pob_root);
            watch_links(app.handle());
            #[cfg(desktop)]
            tray::init(app.handle());
            spawn_pool_reaper(app.handle().clone());
            app.manage(ai::AiState::new(&app.handle().clone()));
            app.manage(agent::AgentState::new(&app.handle().clone()));
            app.manage(decide::DecideState::new(&app.handle().clone()));
            app.manage(voice::VoiceState::new());
            app.manage(wake::WakeState::default());
            app.manage(tts::TtsState::default());
            app.manage(voxcpm::VoxState::default());
            app.manage(ggg::GggState::default());
            app.manage(community::CommunityState::default());
            // POB_REDUX_MCP=<port> brings the MCP server up at launch (scripts, tests)
            if let Some(port) = std::env::var("POB_REDUX_MCP").ok().and_then(|v| v.parse::<u16>().ok()) {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = mcp::start_with_handle(&handle, port).await {
                        log::error!("mcp autostart: {e}");
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            engine_call,
            plugins::plugin_call,
            plugins::plugins_enabled,
            plugins::plugin_data_ensure,
            plugins::plugins_set_enabled,
            engine_status,
            pool_status,
            pool_presync,
            pool_trim,
            pool_release,
            power_scan_parallel,
            plan_points_parallel,
            gem_dps_parallel,
            app_paths,
            set_builds_dir,
            gpu::gpu_status,
            gpu::set_graphics,
            gpu::end_gpu_trial,
            update_method,
            take_open_link,
            link_handler::link_handlers,
            link_handler::set_link_handler,
            session_info,
            webview_health::take_webview_crash,
            webview_health::webview_runtime,
            export_diagnostics,
            diagnostics::log_frontend,
            diagnostics::reveal_logs,
            diagnostics::graphics_info,
            browser::open_link,
            game_status,
            set_game,
            build_file_game,
            build_xml_game,
            tree_art::tree_art_status,
            tree_art::tree_art_retry,
            game_data::game_data_status,
            read_tree_json,
            read_tree_keywords,
            game_locale::read_game_locale,
            list_builds,
            index_builds,
            list_game_builds,
            read_text_file,
            write_text_file,
            trash_planner_files,
            fetch_build_code,
            build_link_site,
            mobalytics_resolve,
            maxroll_resolve,
            economy::economy_prices,
            ggg::ggg_account,
            ggg::ggg_sign_in,
            ggg::ggg_sign_in_cancel,
            ggg::ggg_sign_out,
            ggg::ggg_characters,
            ggg::ggg_character,
            ggg::ggg_linked_character,
            ggg::ggg_trade_request,
            community::community_call,
            community::community_game_build,
            save_game_build_files,
            share_build_code,
            set_game_build_meta,
            rename_build,
            duplicate_build,
            move_build,
            delete_build,
            create_build_folder,
            delete_build_folder,
            rename_build_folder,
            list_build_folders,
            mcp::mcp_status,
            mcp::mcp_start,
            mcp::mcp_stop,
            mcp::mcp_set_confirm,
            lan::lan_start,
            lan::lan_stop,
            lan::lan_status,
            lan::lan_forget,
            ai_tools,
            ai_instructions,
            ai_log_append,
            ai_log_reveal,
            ai_call_tool,
            ai::ai_providers,
            ai::ai_key_set,
            ai::ai_key_clear,
            ai::ai_base_set,
            ai::ai_models,
            ai::ai_model_images,
            ai::ai_warm_model,
            ai::ai_unload_model,
            ai::ai_chat_stream,
            local_folders::assistant_folders_list,
            local_folders::assistant_folders_add,
            local_folders::assistant_folders_remove,
            agent::agent_open,
            agent::agent_send,
            agent::agent_approve,
            agent::agent_terms,
            agent::agent_stop,
            agent::agent_configure,
            agent::agent_close,
            agent::agent_resume_id,
            agent::agent_path_set,
            agent::agent_terminal,
            decide::decide_status,
            decide::decide_select,
            decide::decide_configure,
            decide::decide_ask,
            voice::voice_status,
            voice::voice_install,
            voice::voice_remove,
            voice::voice_start,
            voice::voice_stop,
            voice::voice_cancel,
            wake::wake_status,
            wake::wake_start,
            wake::wake_stop,
            wake::wake_resume,
            wake::wake_cancel,
            wake::wake_setup_start,
            wake::wake_setup_cancel,
            wake::wake_setup_next,
            wake::wake_setup_save,
            wake::wake_profile_reset,
            wake::wake_transcribe,
            wake::wake_reject,
            tts::tts_status,
            tts::tts_install,
            tts::tts_voice_install,
            tts::tts_remove,
            tts::tts_speak,
            tts::tts_stop,
            tts::tts_speak_server,
            voxcpm::voxcpm_status,
            voxcpm::voxcpm_install,
            voxcpm::voxcpm_cancel,
            voxcpm::voxcpm_remove,
            voxcpm::voxcpm_speak,
            trade::trade_window_open,
            assistant::assistant_window_open,
            assistant::assistant_window_close,
            assistant::main_window_focus,
            assistant::chat_handoff_put,
            assistant::chat_handoff_take,
            item_window::item_window_open,
            item_window::item_window_close,
            item_window::item_window_current,
            copied_items::copied_items,
            copied_items::copied_items_watch,
            copied_items::copied_items_add,
            copied_items::copied_items_add_game,
            copied_items::copied_items_remove,
            overlay_window::overlay_window_open,
            overlay_window::overlay_window_close,
            overlay_window::overlay_window_update,
            overlay_window::overlay_window_state,
            overlay_window::overlay_hotkeys_set,
            tab_window::tab_window_open,
            tab_window::tab_window_close,
            tab_window::tab_window_min_size,
            layout::layout_load,
            layout::layout_save,
            fonts::font_import,
            fonts::font_read,
            fonts::font_delete,
            threads::threads_list,
            threads::thread_load,
            threads::thread_save,
            threads::thread_delete,
            threads::attachment_open,
            threads::attachment_add,
            threads::attachment_read,
            threads::attachment_remove,
            #[cfg(desktop)]
            native_engine::native_engine_status,
            native_engine::native_engine_set,
            tray::tray_status,
            #[cfg(desktop)]
            tray::tray_set,
            #[cfg(desktop)]
            tray::autostart_set,
            #[cfg(desktop)]
            tray::tray_labels,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } = &event {
                if label == "main" {
                    trade::close(app);
                    assistant::close(app);
                    item_window::close(app);
                    overlay_window::close_all(app);
                    tab_window::close_all(app);
                }
                // Closed by its own button, the OS or a crash: the main window docks the conversation back.
                if label == assistant::LABEL {
                    let _ = app.emit_to("main", "assistant:closed", ());
                }
                // A torn-off Items tab follows the item window too.
                if label == item_window::LABEL {
                    let _ = app.emit("item-window:closed", ());
                }
                if let Some(view) = tab_window::view_of(label) {
                    let _ = app.emit_to("main", "tab-window:closed", view);
                }
                if let Some(kind) = overlay_window::kind_of(label) {
                    overlay_window::on_destroyed(app, kind);
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                tray::show(app);
            }
            if let tauri::RunEvent::Exit = event {
                app.state::<agent::AgentState>().shutdown();
                voxcpm::shutdown(app);
                links::cleanup();
                if let Some(marker) = session_marker(app) {
                    let _ = std::fs::remove_file(marker);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{ensure_build_target_in_builds, rename_folder};
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pob-redux-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn renames_a_nested_folder_with_its_builds() {
        let root = scratch("rename");
        std::fs::create_dir_all(root.join("leagues/old")).unwrap();
        std::fs::write(root.join("leagues/old/a.xml"), "<PathOfBuilding/>").unwrap();
        assert_eq!(rename_folder(&root, "leagues/old", "new").unwrap(), "leagues/new");
        assert!(root.join("leagues/new/a.xml").is_file());
        assert!(!root.join("leagues/old").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn allows_a_case_only_rename_but_not_onto_another_folder() {
        let root = scratch("case");
        std::fs::create_dir_all(root.join("starters")).unwrap();
        std::fs::create_dir_all(root.join("endgame")).unwrap();
        assert!(rename_folder(&root, "starters", "endgame").is_err());
        assert_eq!(rename_folder(&root, "starters", "Starters").unwrap(), "Starters");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn refuses_the_root_a_missing_folder_and_bad_names() {
        let root = scratch("refuse");
        std::fs::create_dir_all(root.join("a")).unwrap();
        assert!(rename_folder(&root, "", "x").is_err());
        assert!(rename_folder(&root, "missing", "x").is_err());
        assert!(rename_folder(&root, "a", "../escape").is_err());
        assert!(rename_folder(&root, "a", " ").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn build_targets_stay_in_the_builds_folder() {
        let base = scratch("target");
        let root = base.join("Builds");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("old.xml"), "<PathOfBuilding/>").unwrap();
        std::fs::write(base.join("outside.xml"), "<PathOfBuilding/>").unwrap();
        assert!(ensure_build_target_in_builds(&root, &root.join("old.xml")).is_ok());
        assert!(ensure_build_target_in_builds(&root, &root.join("new.xml")).is_ok());
        assert!(ensure_build_target_in_builds(&root, &root.join("leagues/new/a.XML")).is_ok());
        assert!(ensure_build_target_in_builds(&root, &base.join("outside.xml")).is_err());
        assert!(ensure_build_target_in_builds(&root, &base.join("elsewhere/new.xml")).is_err());
        assert!(ensure_build_target_in_builds(&root, &root.join("missing/../../escape.xml")).is_err());
        assert!(ensure_build_target_in_builds(&root, &root.join("notes.txt")).is_err());
        assert!(ensure_build_target_in_builds(&root, Path::new("Builds/relative.xml")).is_err());
        assert!(!root.join("new.xml").exists() && !root.join("leagues").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn asset_paths_reject_traversal_and_roots() {
        assert!(super::is_safe_asset_rel("TreeData/0_1/web/manifest.json"));
        assert!(!super::is_safe_asset_rel(&super::percent_decode("%2fetc%2fpasswd")));
        assert!(!super::is_safe_asset_rel("C:/Windows/win.ini"));
        assert!(!super::is_safe_asset_rel(&super::percent_decode("%5cWindows%5cwin.ini")));
        assert!(!super::is_safe_asset_rel("../secret.txt"));
        assert_eq!(super::percent_decode("%€"), "%€");
        assert_eq!(super::percent_decode("%a€"), "%a€");
    }
}
