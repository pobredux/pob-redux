use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use pobredux_plugin_api as api;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, UriSchemeContext, UriSchemeResponder, Wry};

use crate::downloads::{self, Job};
use crate::game::Game;
use crate::tools::{ToolDef, ToolError};

static PLUGINS: &[&dyn api::Plugin] = &[
    &pobredux_plugin_atlas::PLUGIN,
    &pobredux_plugin_loot_filter::PLUGIN,
    &pobredux_plugin_stash::PLUGIN,
];

static CONFIG: OnceLock<PathBuf> = OnceLock::new();
static ENABLED: RwLock<Vec<String>> = RwLock::new(Vec::new());

#[derive(Serialize, Deserialize, Default)]
struct Config {
    #[serde(default)]
    enabled: Vec<String>,
}

fn enabled_list() -> RwLockReadGuard<'static, Vec<String>> {
    ENABLED.read().unwrap_or_else(|e| e.into_inner())
}

fn enabled_mut() -> RwLockWriteGuard<'static, Vec<String>> {
    ENABLED.write().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn init(app: &AppHandle) {
    let Ok(dir) = app.path().app_config_dir() else { return };
    let path = dir.join("plugins.json");
    if let Some(config) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Config>(&b).ok()) {
        *enabled_mut() = config.enabled;
    }
    let _ = CONFIG.set(path);
}

fn enabled(id: &str) -> bool {
    enabled_list().iter().any(|e| e == id)
}

fn set_enabled(id: &str, on: bool) -> Vec<String> {
    let mut list = enabled_mut();
    list.retain(|e| e != id);
    if on {
        list.push(id.to_string());
    }
    list.clone()
}

/// Ids become window labels (`tab-<view>`), event prefixes and folder names.
pub(crate) fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && (2..=40).contains(&id.len())
        && !id.starts_with("page-")
        && id != "sidebar"
        && id != "import"
}

fn api_game(game: Game) -> api::Game {
    match game {
        Game::Poe1 => api::Game::Poe1,
        Game::Poe2 => api::Game::Poe2,
    }
}

fn active(plugins: &'static [&'static dyn api::Plugin], game: Game) -> impl Iterator<Item = &'static dyn api::Plugin> {
    plugins.iter().copied().filter(move |p| enabled(p.id()) && p.games().contains(&api_game(game)))
}

pub(crate) fn defs(game: Game) -> Vec<ToolDef> {
    defs_from(PLUGINS, game)
}

fn defs_from(plugins: &'static [&'static dyn api::Plugin], game: Game) -> Vec<ToolDef> {
    active(plugins, game)
        .flat_map(|p| p.tools(api_game(game)))
        .map(|t| ToolDef {
            name: t.name,
            description: t.description,
            schema: t.schema,
            output_schema: None,
            read_only: t.read_only,
            destructive: false,
            idempotent: t.idempotent,
            open_world: t.open_world,
            slow: false,
            assistant: t.assistant,
        })
        .collect()
}

/// Runs `name` when an active plugin owns it; `None` leaves it to the app's own tools.
pub(crate) async fn run(app: &AppHandle, game: Game, name: &str, args: &Map<String, Value>) -> Option<Result<(Value, bool), ToolError>> {
    let plugin = active(PLUGINS, game).find(|p| p.tools(api_game(game)).iter().any(|t| t.name == name))?;
    let host = PluginHost { app: app.clone(), id: plugin.id() };
    let (name, args) = (name.to_string(), args.clone());
    let out = tauri::async_runtime::spawn_blocking(move || plugin.call_tool(&host, &name, args)).await;
    Some(match out {
        Err(e) => Err(ToolError::Failed(e.to_string())),
        Ok(Ok(o)) => Ok((o.value, o.changed)),
        Ok(Err(api::ToolError::Invalid(m))) => Err(ToolError::Invalid(m)),
        Ok(Err(api::ToolError::Failed(m))) => Err(ToolError::Failed(m)),
    })
}

pub(crate) fn instructions(game: Game) -> Vec<&'static str> {
    active(PLUGINS, game).filter_map(|p| p.instructions(api_game(game))).collect()
}

pub(crate) fn topics(game: Game) -> Vec<&'static api::Topic> {
    active(PLUGINS, game).flat_map(|p| p.topics(api_game(game))).collect()
}

pub(crate) fn guides(game: Game) -> Vec<&'static str> {
    active(PLUGINS, game).filter_map(|p| p.guide(api_game(game))).collect()
}

#[tauri::command]
pub(crate) fn plugins_enabled() -> Vec<String> {
    enabled_list().clone()
}

#[tauri::command]
pub(crate) async fn plugins_set_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    if !valid_id(&id) {
        return Err(format!("{id} is not a plugin id"));
    }
    let list = set_enabled(&id, enabled);
    if !enabled {
        crate::lan::plugin_switched_off(&app, &id);
    }
    let path = CONFIG.get().ok_or("the app has no settings folder")?.clone();
    let bytes = serde_json::to_vec_pretty(&Config { enabled: list }).map_err(|e| e.to_string())?;
    let app2 = app.clone();
    let id2 = id.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        if !crate::art::write_atomic(&path, &bytes) {
            return Err(format!("could not write {}", path.display()));
        }
        if !enabled {
            data_statuses().lock().unwrap().retain(|(plugin, _), _| plugin != &id2);
            if let Some(store) = store_dir(&app2, &id2) {
                let _ = std::fs::remove_dir_all(store);
            }
            if let Ok(cache) = app2.path().app_cache_dir() {
                let _ = std::fs::remove_dir_all(cache.join("plugins").join(&id2).join("cache"));
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("plugins:changed", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn plugin_call(app: AppHandle, plugin: String, command: String, args: Option<Value>) -> Result<Value, String> {
    let game = app.state::<crate::AppState>().game();
    let Some(p) = PLUGINS.iter().copied().find(|p| p.id() == plugin) else {
        return Err(format!("there is no {plugin} plugin"));
    };
    if !enabled(p.id()) {
        return Err(format!("the {plugin} plugin is off"));
    }
    if !p.games().contains(&api_game(game)) {
        return Err(format!("the {plugin} plugin does not run in {}", game.label()));
    }
    let host = PluginHost { app, id: p.id() };
    tauri::async_runtime::spawn_blocking(move || p.command(&host, &command, args.unwrap_or(Value::Null)))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
pub(crate) struct DataFile {
    hash: String,
    size: u64,
}

/// A plugin's `data.json`: game id, then the file's path in the plugin's own tree, then its hash and size.
type DataManifest = BTreeMap<String, BTreeMap<String, DataFile>>;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DataStatus {
    plugin: String,
    game: Game,
    /// "none" (nothing to download), "checking", "downloading", "ready" or "failed".
    state: &'static str,
    done: u64,
    total: u64,
    error: Option<String>,
}

impl DataStatus {
    fn new(plugin: &str, game: Game, state: &'static str) -> DataStatus {
        DataStatus { plugin: plugin.to_string(), game, state, done: 0, total: 0, error: None }
    }
}

fn data_statuses() -> &'static Mutex<HashMap<(String, &'static str), DataStatus>> {
    static S: OnceLock<Mutex<HashMap<(String, &'static str), DataStatus>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn publish(app: &AppHandle, status: DataStatus) -> DataStatus {
    data_statuses().lock().unwrap().insert((status.plugin.clone(), status.game.id()), status.clone());
    let _ = app.emit("plugins:data", status.clone());
    status
}

/// Files are stored and served under their content hash, so a name never needs checking against its bytes again.
fn valid_key(key: &str) -> bool {
    key.split_once('.').is_some_and(|(hash, ext)| {
        hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && (1..=8).contains(&ext.len())
            && ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

fn data_key(rel: &str, file: &DataFile) -> Option<String> {
    let ext = rel.rsplit_once('.').map_or("bin", |(_, e)| e);
    Some(format!("{}.{ext}", file.hash)).filter(|k| valid_key(k))
}

fn store_dir(app: &AppHandle, id: &str) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok().map(|d| d.join("plugins").join(id).join("store"))
}

fn dev_store(id: &str) -> Option<PathBuf> {
    downloads::dev_files().then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/plugin-data").join(id).join("store"))
}

fn stored(app: &AppHandle, id: &str, key: &str) -> Option<PathBuf> {
    store_dir(app, id).into_iter().chain(dev_store(id)).map(|d| d.join(key)).find(|p| p.is_file())
}

pub(crate) fn stored_file(app: &AppHandle, id: &str, rel: &str, hash: &str) -> Option<PathBuf> {
    let key = data_key(rel, &DataFile { hash: hash.to_string(), size: 0 })?;
    (valid_id(id) && valid_key(&key)).then(|| stored(app, id, &key)).flatten()
}

pub(crate) fn is_enabled(id: &str) -> bool {
    enabled(id)
}

/// Downloads the open game's files of an enabled plugin, reporting progress as `plugins:data` events.
#[tauri::command]
pub(crate) async fn plugin_data_ensure(app: AppHandle, plugin: String, data: DataManifest) -> Result<DataStatus, String> {
    if !valid_id(&plugin) {
        return Err(format!("{plugin} is not a plugin id"));
    }
    if !enabled(&plugin) {
        return Err(format!("the {plugin} plugin is off"));
    }
    let game = app.state::<crate::AppState>().game();
    let checking = DataStatus::new(&plugin, game, "checking");
    {
        let mut map = data_statuses().lock().unwrap();
        if let Some(busy) = map.get(&(plugin.clone(), game.id())).filter(|s| matches!(s.state, "checking" | "downloading")) {
            return Ok(busy.clone());
        }
        map.insert((plugin.clone(), game.id()), checking.clone());
    }
    let Some(files) = data.get(game.id()) else { return Ok(publish(&app, DataStatus::new(&plugin, game, "none"))) };
    let Some(store) = store_dir(&app, &plugin) else {
        return Ok(publish(&app, DataStatus { error: Some("no app data folder".into()), ..DataStatus::new(&plugin, game, "failed") }));
    };
    let _ = app.emit("plugins:data", checking);
    let base = downloads::base_url();
    let mut jobs = Vec::new();
    for (rel, file) in files {
        let Some(key) = data_key(rel, file) else {
            return Ok(publish(&app, DataStatus { error: Some(format!("{rel} has no valid hash")), ..DataStatus::new(&plugin, game, "failed") }));
        };
        if stored(&app, &plugin, &key).is_none() {
            jobs.push(Job { url: format!("{base}/plugin/{key}"), hash: file.hash.clone(), size: file.size, dest: store.join(&key) });
        }
    }
    let total: u64 = jobs.iter().map(|j| j.size).sum();
    let status = if jobs.is_empty() {
        DataStatus::new(&plugin, game, "ready")
    } else {
        publish(&app, DataStatus { total, ..DataStatus::new(&plugin, game, "downloading") });
        let (reporter, id) = (app.clone(), plugin.clone());
        let progress = downloads::throttled(total, move |done| {
            publish(&reporter, DataStatus { done, total, ..DataStatus::new(&id, game, "downloading") });
        });
        match downloads::fetch_all(jobs, progress).await {
            Ok(()) => DataStatus { done: total, total, ..DataStatus::new(&plugin, game, "ready") },
            Err(e) => {
                log::warn!("{plugin} data for {}: {e}", game.id());
                DataStatus { total, error: Some(e), ..DataStatus::new(&plugin, game, "failed") }
            }
        }
    };
    if !enabled(&plugin) {
        let _ = std::fs::remove_dir_all(&store);
        data_statuses().lock().unwrap().retain(|(p, _), _| p != &plugin);
        return Ok(DataStatus::new(&plugin, game, "none"));
    }
    if status.state == "ready" {
        let keep: HashSet<String> = data.values().flatten().filter_map(|(rel, f)| data_key(rel, f)).collect();
        for entry in std::fs::read_dir(&store).into_iter().flatten().flatten() {
            if !keep.contains(entry.file_name().to_string_lossy().as_ref()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(publish(&app, status))
}

/// Serves a plugin's downloaded files as `pobplugin://localhost/<plugin>/<hash>.<ext>` (Windows: `http://pobplugin.localhost/...`).
pub(crate) fn serve(ctx: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = crate::percent_decode(request.uri().path().trim_start_matches('/'));
    tauri::async_runtime::spawn_blocking(move || {
        let file = path.split_once('/').filter(|(id, key)| valid_id(id) && valid_key(key)).and_then(|(id, key)| stored(&app, id, key));
        let found = file.and_then(|f| Some((std::fs::read(&f).ok()?, f)));
        let response = match found {
            Some((bytes, file)) => {
                let mime = match file.extension().and_then(|e| e.to_str()) {
                    Some("json") => "application/json",
                    Some("webp") => "image/webp",
                    Some("png") => "image/png",
                    _ => "application/octet-stream",
                };
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, mime)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
                    .body(bytes)
            }
            None => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CONTENT_TYPE, "text/plain")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Vec::new()),
        };
        crate::respond_on_main(&app, responder, response.unwrap());
    });
}

struct PluginHost {
    app: AppHandle,
    id: &'static str,
}

impl api::Host for PluginHost {
    fn game(&self) -> api::Game {
        api_game(self.app.state::<crate::AppState>().game())
    }

    fn engine(&self, method: &str, params: Value) -> Result<Value, String> {
        self.app.state::<crate::AppState>().engine().call(method, params).map(|o| o.result).map_err(|e| e.to_string())
    }

    fn dir(&self, dir: api::Dir) -> Result<PathBuf, String> {
        let paths = self.app.path();
        let (path, own) = match dir {
            api::Dir::Config => (paths.app_config_dir(), true),
            api::Dir::Data => (paths.app_data_dir(), true),
            api::Dir::Cache => (paths.app_cache_dir(), true),
            api::Dir::Documents => (paths.document_dir(), false),
            api::Dir::Home => (paths.home_dir(), false),
        };
        let mut path = path.map_err(|e| e.to_string())?;
        if own {
            path = path.join("plugins").join(self.id);
            if dir == api::Dir::Cache {
                path = path.join("cache");
            }
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        }
        Ok(path)
    }

    fn download(&self, url: &str, dest: &Path, bytes: u64, sha256: &str) -> Result<(), String> {
        let client = crate::tts::client()?;
        tauri::async_runtime::block_on(crate::tts::download(&client, url, dest, bytes, sha256, |_| {}))
    }

    fn fetch(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let client = crate::tts::client()?;
        tauri::async_runtime::block_on(async {
            let mut response = client.get(url).send().await.and_then(reqwest::Response::error_for_status).map_err(|e| e.to_string())?;
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                body.extend_from_slice(&chunk);
                if body.len() as u64 > max_bytes {
                    return Err(format!("{url} is larger than expected"));
                }
            }
            Ok(body)
        })
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        if crate::art::write_atomic(path, bytes) {
            Ok(())
        } else {
            Err(format!("could not write {}", path.display()))
        }
    }

    fn emit(&self, event: &str, payload: Value) {
        let _ = self.app.emit(&format!("{}:{event}", self.id), payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl api::Plugin for Fake {
        fn id(&self) -> &'static str {
            "fake-tools"
        }

        fn games(&self) -> &'static [api::Game] {
            &[api::Game::Poe2]
        }

        fn tools(&self, _game: api::Game) -> Vec<api::ToolSpec> {
            vec![api::ToolSpec {
                name: "fake_read",
                description: "Reads nothing".into(),
                schema: serde_json::json!({ "type": "object", "properties": {} }),
                read_only: true,
                idempotent: true,
                open_world: false,
                assistant: true,
            }]
        }
    }

    static FAKE: Fake = Fake;
    static LIST: &[&dyn api::Plugin] = &[&FAKE];

    #[test]
    fn tools_follow_the_game_and_the_switch() {
        let names = |game| defs_from(LIST, game).iter().map(|d| (d.name, d.read_only, d.assistant)).collect::<Vec<_>>();
        assert!(names(Game::Poe2).is_empty(), "plugins start off");
        set_enabled("fake-tools", true);
        assert_eq!(names(Game::Poe2), vec![("fake_read", true, true)]);
        assert!(names(Game::Poe1).is_empty());
        set_enabled("fake-tools", false);
        assert!(names(Game::Poe2).is_empty());
    }

    #[test]
    fn ids_fit_window_labels_and_folders() {
        for good in ["loot-filter", "ab", "x2"] {
            assert!(valid_id(good), "{good}");
        }
        for bad in ["", "a", "Loot", "loot_filter", "2fa", "page-x", "sidebar", "import", "../x", &"a".repeat(41)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn data_keys_are_content_hashes() {
        let file = |hash: &str| DataFile { hash: hash.into(), size: 1 };
        let hash = "0123456789abcdef".repeat(4);
        assert_eq!(data_key("poe1/tree.json", &file(&hash)), Some(format!("{hash}.json")));
        assert_eq!(data_key("art/sheet", &file(&hash)), Some(format!("{hash}.bin")));
        assert_eq!(data_key("a.json", &file("../../x")), None);
        assert_eq!(data_key("a.JSON", &file(&hash)), None);
        assert!(!valid_key(&format!("{hash}.json/../x")));
        assert!(!valid_key(&format!("{}.json", hash.to_uppercase())));
    }
}
