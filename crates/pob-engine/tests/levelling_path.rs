use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn a_poe1_tree_records_the_level_of_each_passive() {
    let root = std::env::var_os("POB_REDUX_POB1_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_REDUX_POB1_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-levelling-path-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    assert_eq!(call("start_levelling_path", json!({}))["path"]["steps"].as_array().unwrap().len(), 0);

    const RESOLUTE_TECHNIQUE: u32 = 31961;
    const POINT_BLANK: u32 = 63425;
    for id in [RESOLUTE_TECHNIQUE, POINT_BLANK] {
        call("alloc_node", json!({ "id": id }));
    }
    let path = call("get_levelling_path", json!({}));
    let levels: Vec<u64> = path["path"]["steps"].as_array().unwrap().iter().map(|step| step["level"].as_u64().unwrap()).collect();
    // Act 2 starts at level 12 and brings two quest points.
    assert_eq!(levels[..15], [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 12, 12, 13, 14], "{levels:?}");
    let _ = std::fs::remove_dir_all(user_dir);
}
