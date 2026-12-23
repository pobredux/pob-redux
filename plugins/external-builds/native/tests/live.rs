use pobredux_plugin_api::{Dir, Game, Host, Plugin};
use pobredux_plugin_external_builds::PLUGIN;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Live(Game);

impl Host for Live {
    fn game(&self) -> Game { self.0 }
    fn fetch(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let client = reqwest::blocking::Client::builder().user_agent("pob-redux/0.1 Path of Building").build().map_err(|e| e.to_string())?;
        let body = client.get(url).send().and_then(reqwest::blocking::Response::error_for_status).and_then(|r| r.bytes()).map_err(|e| e.to_string())?;
        if body.len() as u64 > max { return Err(format!("{url} is larger than expected")); }
        Ok(body.to_vec())
    }
    fn engine(&self, _: &str, _: Value) -> Result<Value, String> { panic!("catalogues must not access the current engine") }
    fn dir(&self, _: Dir) -> Result<PathBuf, String> { panic!("catalogues must not access user directories") }
    fn download(&self, _: &str, _: &Path, _: u64, _: &str) -> Result<(), String> { panic!("no file downloads") }
    fn write_atomic(&self, _: &Path, _: &[u8]) -> Result<(), String> { panic!("catalogues must not write") }
    fn emit(&self, _: &str, _: Value) { panic!("catalogues must not emit changes") }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pob-external-builds-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn engine(game: Game, scratch: &Scratch) -> pob_engine::Engine {
    let root = if matches!(game, Game::Poe1) { "pob1" } else { "pob" };
    pob_engine::Engine::boot(pob_engine::EngineConfig {
        pob_root: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../src-tauri/resources").join(root),
        user_dir: scratch.0.clone(), cache_dir: None, data_dir: None,
    }).expect("boot isolated engine")
}

fn pobb_code(share: &str) -> String {
    let id = share.strip_prefix("https://pobb.in/").expect("pobb.in share");
    String::from_utf8(Live(Game::Poe1).fetch(&format!("https://pobb.in/pob/{id}"), 1 << 20).unwrap()).unwrap().trim().to_string()
}

fn import(current: &pob_engine::Engine, code: &str) -> Value {
    current.call("load_build_code", &json!({ "code": code })).unwrap();
    let character = current.call("get_build", &Value::Null).unwrap();
    assert!(character["level"].as_u64().unwrap_or(0) > 1, "{character}");
    character
}

#[test]
#[ignore = "live PoE1 catalogues and pobb.in exports, isolated engine"]
fn live_poe1_catalogues_import() {
    pob_engine::install_tls_provider();
    let scratch = Scratch::new("poe1");
    let current = engine(Game::Poe1, &scratch);
    for source in ["pohx", "quantrik"] {
        let catalogue = PLUGIN.command(&Live(Game::Poe1), "catalogue", json!({ "source": source })).unwrap();
        assert_eq!(catalogue["snapshot"], false);
        let entries = catalogue["builds"].as_array().unwrap();
        let url = entries[0]["buildUrl"].as_str().unwrap();
        let character = import(&current, &pobb_code(url));
        println!("{source}: {} entries; {url}; level={}, class={}", entries.len(), character["level"], character["className"]);
    }
}

#[test]
#[ignore = "live PoE2Brain index and exports, isolated PoE2 engine"]
fn live_poe2brain_exports_import() {
    pob_engine::install_tls_provider();
    let scratch = Scratch::new("poe2");
    let current = engine(Game::Poe2, &scratch);
    let catalogue = PLUGIN.command(&Live(Game::Poe2), "catalogue", json!({ "source": "poe2brain" })).unwrap();
    assert_eq!(catalogue["snapshot"], false);
    let entries = catalogue["builds"].as_array().unwrap();
    for item in entries.iter().take(2) {
        let code = PLUGIN.command(&Live(Game::Poe2), "export", json!({ "url": item["buildUrl"] })).unwrap();
        let character = import(&current, code.as_str().unwrap().trim());
        if let Some(class) = item["className"].as_str() { assert_eq!(character["className"], class); }
        println!("{}: level={}, class={}", item["title"], character["level"], character["className"]);
    }
}

#[test]
#[ignore = "live guide share, isolated PoE1 engine"]
fn live_guide_export() {
    pob_engine::install_tls_provider();
    let scratch = Scratch::new("guide");
    let current = engine(Game::Poe1, &scratch);
    let link = PLUGIN.command(&Live(Game::Poe1), "guide_export", json!({ "url": "https://poebuilds.app/poe1/builds/chains-of-command-necromancer/" })).unwrap();
    let character = import(&current, &pobb_code(link.as_str().unwrap()));
    println!("{link}: {} {}", character["level"], character["className"]);
}

#[test]
#[ignore = "live guide directories; no export requests"]
fn live_guide_directories() {
    pob_engine::install_tls_provider();
    let mut failures = Vec::new();
    for (game, source, prefix) in [
        (Game::Poe1, "app1", "https://poebuilds.app/poe1/builds/"),
        (Game::Poe2, "app2", "https://poebuilds.app/builds/"),
        (Game::Poe2, "vault2", "https://www.poe2vault.com/builds/"),
        (Game::Poe1, "vault1", "https://www.poe-vault.com/guides/"),
    ] {
        let catalogue = match PLUGIN.command(&Live(game), "catalogue", json!({ "source": source })) {
            Ok(value) => value,
            Err(error) => {
                failures.push(format!("{source}: {error}"));
                continue;
            }
        };
        assert_eq!(catalogue["snapshot"], false);
        let rows = catalogue["builds"].as_array().unwrap();
        assert!(!rows.is_empty());
        let mut seen = std::collections::HashSet::new();
        for row in rows {
            let url = row["url"].as_str().unwrap();
            assert!(url.starts_with(prefix) && seen.insert(url));
            assert_eq!(row["buildUrl"], url);
            assert_eq!(row["guideOnly"], true);
        }
        println!("{source}: {} unique guides; first: {}", rows.len(), rows[0]);
    }
    assert!(failures.is_empty(), "{failures:?}");
}
