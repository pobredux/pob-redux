use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn pob_root(env: &str, resource: &str) -> Option<PathBuf> {
    if let Ok(r) = std::env::var(env) {
        return Some(PathBuf::from(r));
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(resource);

    (local.join("Launch.lua").is_file()).then_some(local)
}

#[test]
fn moved_file_keeps_unsaved_changes_poe2() {
    check_move("POB_ROOT", "pob");
}

#[test]
fn moved_file_keeps_unsaved_changes_poe1() {
    check_move("POB_ROOT_POE1", "pob1");
}

fn check_move(env: &str, resource: &str) {
    let Some(root) = pob_root(env, resource) else {
        eprintln!("skipping: no PoB data (run pob-sync or set {env})");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("pob-engine-move-{resource}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("old")).unwrap();
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");

    let old = tmp.join("old").join("moved.xml");
    engine.call("save_build_file", &json!({ "path": old })).expect("save_build_file");
    let saved = std::fs::read_to_string(&old).unwrap();
    engine.call("set_level", &json!({ "level": 42 })).unwrap();

    std::fs::rename(tmp.join("old"), tmp.join("new")).unwrap();
    let new = tmp.join("new").join("renamed.xml");
    std::fs::rename(tmp.join("new").join("moved.xml"), &new).unwrap();
    let info: Value = engine.call("set_build_file", &json!({ "path": new })).expect("set_build_file");
    assert_eq!(info["file"], json!(new.to_string_lossy()));
    assert_eq!(info["level"], json!(42), "the edit stays in memory");
    assert_eq!(info["name"], json!("renamed"));
    assert_eq!(info["unsaved"], json!(true));
    assert_eq!(std::fs::read_to_string(&new).unwrap(), saved, "the file is not written");

    engine.call("save_build_file", &Value::Null).expect("save_build_file");
    assert!(std::fs::read_to_string(&new).unwrap().contains("level=\"42\""), "Save writes the edit to the new path");
    assert!(!tmp.join("old").exists(), "Save does not recreate the old folder");

    assert!(engine.call("set_build_file", &json!({ "path": "relative.xml" })).is_err(), "relative paths are refused");
    assert_eq!(engine.call("get_build", &Value::Null).unwrap()["file"], json!(new.to_string_lossy()));

    let _ = std::fs::remove_dir_all(&tmp);
}
