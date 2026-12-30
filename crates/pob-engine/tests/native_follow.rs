use std::path::PathBuf;

use pob_engine::hybrid::Hybrid;
use pob_engine::{Engine, EngineConfig, Game};
use serde_json::{json, Value};

fn root(var: &str, dir: &str) -> Option<PathBuf> {
    let path = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    path.join("Launch.lua").is_file().then_some(path)
}

fn life(sidebar: &Value) -> (f64, String, bool) {
    let row = sidebar["rows"].as_array().unwrap().iter().find(|row| row["stat"] == "Life").expect("a Life row");
    (row["value"].as_f64().unwrap(), row["rhs"].as_str().unwrap().into(), row["native"] == true)
}

fn follows_edits(game: Game, pob_root: PathBuf) {
    let user_dir = std::env::temp_dir().join(format!("pob-redux-native-follow-{}", game.id()));
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(game, &pob_root);
    assert!(native.wait_ready());
    let pob = |method: &str, params: &Value| engine.call(method, params);
    let ask = |method: &str, params: Value| native.call(method, &params, pob).unwrap();

    ask("new_build", json!({ "name": "Native follow", "level": 20 }));
    let before = life(&ask("get_sidebar", Value::Null));
    ask("set_level", json!({ "level": 60 }));
    let after = life(&ask("get_sidebar", Value::Null));
    let (value, text, _) = life(&engine.call("get_sidebar", &Value::Null).unwrap());
    assert!(before.2 && after.2 && after.0 > before.0, "{before:?} {after:?}");
    assert_eq!(after, (value, text, true));
}

#[test]
fn the_native_engine_follows_edits_in_both_games() {
    for (game, var, dir) in [(Game::Poe2, "POB_ROOT", "pob"), (Game::Poe1, "POB1_ROOT", "pob1")] {
        match root(var, dir) {
            Some(path) => follows_edits(game, path),
            None => eprintln!("skipping {}: no vendored PoB", game.id()),
        }
    }
}
