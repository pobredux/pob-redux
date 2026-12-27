use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn a_skill_starts_on_a_part_that_deals_damage() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-default-stat-sets-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));

    let shown = |index: &Value| {
        let skills = call("get_skills", json!({}));
        let group = &skills["socketGroups"][index.as_u64().unwrap() as usize - 1];
        let skill = group["skills"].as_array().unwrap().iter().find(|s| s["statSets"].is_array()).unwrap();
        skill["statSets"][skill["statSet"].as_u64().unwrap() as usize - 1].as_str().unwrap().to_owned()
    };
    for (gem, part) in [
        ("Rolling Slam", "Second Slam"),
        ("Tempest Bell", "Impact"),
        ("Elemental Sundering", "Cold"),
        ("Herald of Ice", "Explosion"),
        ("Conductive Runes", "Explosion"),
        ("Boneshatter", "Initial Strike"),
        ("Gas Arrow", "Arrow"),
    ] {
        let index = call("add_socket_group", json!({}))["groupIndex"].clone();
        call("add_gem", json!({ "groupIndex": index, "nameSpec": gem }));
        call("set_main_skill", json!({ "index": index }));
        assert_eq!(shown(&index), part, "{gem}");
    }

    let index = call("add_socket_group", json!({}))["groupIndex"].clone();
    call("add_gem", json!({ "groupIndex": index, "nameSpec": "Conductive Runes" }));
    call("set_main_skill", json!({ "index": index }));
    let damage = || call("get_stats", json!({ "fields": ["AverageDamage"] })).to_string();
    let first = damage();
    call("set_main_skill_options", json!({ "groupIndex": index, "statSet": 1 }));
    assert_eq!(shown(&index), "Conductive Runes");
    assert_ne!(damage(), first);

    call("set_main_skill", json!({ "index": 1 }));
    let measured = call("skill_choice_damage", json!({ "groupIndex": index }));
    assert_eq!(call("get_build", json!({}))["mainSocketGroup"], 1);
    call("set_main_skill", json!({ "index": index }));
    assert_eq!(shown(&index), "Conductive Runes");
    let sets = measured["statSets"].as_array().unwrap();
    assert!(sets.len() > 1);
    for set in sets {
        call("set_main_skill_options", json!({ "groupIndex": index, "statSet": set["index"] }));
        let real = call("get_stats", json!({ "fields": ["CombinedDPS"] }))["stats"]["CombinedDPS"].as_f64().unwrap();
        assert!((real - set["damage"].as_f64().unwrap()).abs() < 1e-6 * real.max(1.0), "{set}");
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}
