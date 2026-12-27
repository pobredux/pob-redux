use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn supports_are_checked_against_the_skill_in_the_squire() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-squire-supports-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    call("set_level", json!({ "level": 90 }));
    let esteemed_mentor = 52006;
    call("select_class", json!({ "classId": 3, "ascendClassId": 2 }));
    call("alloc_node", json!({ "id": esteemed_mentor }));
    let groups = call("get_skills", json!({}))["socketGroups"].clone();
    let squire = groups.as_array().unwrap().iter().position(|g| g["gems"][0]["nameSpec"] == "Summon Squire").expect("the passive grants a Squire");
    let index = json!(squire + 1);
    call("set_main_skill", json!({ "index": index }));

    let valid = |name: &str| {
        let found = call("gem_search", json!({ "groupIndex": index, "query": name, "limit": 50 }));
        let gem = found["gems"].as_array().unwrap().iter().find(|g| g["name"] == name).unwrap_or_else(|| panic!("{name} not found")).clone();
        gem["valid"].as_bool().unwrap()
    };
    assert!(valid("Feeding Frenzy I"));
    assert!(!valid("Heavy Swing"));

    call("add_gem", json!({ "groupIndex": index, "nameSpec": "Sunder" }));
    for name in ["Feeding Frenzy I", "Heavy Swing", "Xoph's Pyre", "Rapid Attacks I"] {
        assert!(valid(name), "{name}");
    }
    assert!(!valid("Chain I"));
    let listed = call("list_valid_supports", json!({ "groupIndex": index })).to_string();
    assert!(listed.contains("\"Heavy Swing\"") && !listed.contains("\"Chain I\""));

    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}
