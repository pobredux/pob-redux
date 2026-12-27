use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(resource: &str, root_env: &str) -> Option<(Engine, PathBuf)> {
    let root = std::env::var_os(root_env)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(resource));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: no PoB data at {}", root.display());
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-mod-filters-{resource}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot engine");
    Some((engine, user_dir))
}

fn ring(engine: &Engine, filters: Value) -> (String, Value) {
    let mut params = json!({ "slots": ["Ring 1"], "itemLevel": 82, "resist": 0, "keepAttributes": false });
    params.as_object_mut().unwrap().extend(filters.as_object().unwrap().clone());
    let out = engine.call("optimise_gear", &params).expect("optimise_gear");
    (out["proposals"][0]["mods"].to_string(), out["unmatchedMods"].clone())
}

fn check(resource: &str, root_env: &str) {
    let Some((engine, user_dir)) = boot(resource, root_env) else { return };
    engine.call("new_build", &json!({})).expect("new_build");
    for wanted in ["cold resistance", "+#% total to Cold Resistance"] {
        let (mods, unmatched) = ring(&engine, json!({ "requireMods": [wanted] }));
        assert!(mods.contains("Cold Resistance"), "{resource}: {wanted}: {mods}");
        assert_eq!(unmatched, json!([]), "{resource}: {wanted}");
    }
    let (mods, unmatched) = ring(&engine, json!({ "requireMods": ["zzz"], "blockMods": ["+# to maximum Life", "#"] }));
    assert!(!mods.contains("maximum Life"), "{resource}: {mods}");
    assert_eq!(unmatched, json!(["zzz", "#"]), "{resource}");
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn mod_filters_accept_trade_site_wording() {
    check("pob", "POB_ROOT");
    check("pob1", "POB1_ROOT");
}
