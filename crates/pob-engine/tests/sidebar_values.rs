use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-sidebar-values-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn sidebar_exposes_raw_numbers_and_save_keeps_generation() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Sidebar raw values" }));
        let sidebar = call(&engine, "get_sidebar", Value::Null);
        let rows = sidebar["rows"].as_array().expect("rows array");
        let life = rows
            .iter()
            .find(|r| r["stat"].as_str() == Some("Life") && r["actor"].as_str() != Some("minion"))
            .unwrap_or_else(|| panic!("{game}: missing Life row in sidebar"));
        let life_val = life["value"].as_f64().unwrap_or_else(|| panic!("{game}: Life row missing numeric value: {life}"));
        assert!(life_val.is_finite() && life_val > 0.0, "{game}: unexpected Life value {life_val}");

        let before_gen = call(&engine, "get_build", Value::Null)["generation"].as_i64().expect("generation");
        let first_path = user_dir.join("first.xml");
        let second_path = user_dir.join("renamed.xml");
        call(&engine, "save_build_file", json!({ "path": first_path.to_string_lossy() }));
        let after_save_gen = call(&engine, "get_build", Value::Null)["generation"].as_i64().expect("generation after save");
        assert_eq!(after_save_gen, before_gen, "{game}: save changed build generation");

        call(&engine, "save_build_file", json!({ "path": second_path.to_string_lossy() }));
        let after_save_as_gen = call(&engine, "get_build", Value::Null)["generation"].as_i64().expect("generation after save as");
        assert_eq!(after_save_as_gen, before_gen, "{game}: save as changed build generation");

        let _ = std::fs::remove_dir_all(user_dir);
    }
}
