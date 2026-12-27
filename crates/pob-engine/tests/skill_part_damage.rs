use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn each_part_of_a_poe1_skill_reports_what_picking_it_gives() {
    let root = std::env::var_os("POB_REDUX_POB1_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_REDUX_POB1_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-skill-parts-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    let add = |gem: &str| {
        let index = call("add_socket_group", json!({}))["groupIndex"].clone();
        call("add_gem", json!({ "groupIndex": index, "nameSpec": gem }));
        index
    };
    let other = add("Fireball");
    let index = add("Shock Nova");
    call("set_main_skill", json!({ "index": index }));
    call("set_main_skill_options", json!({ "groupIndex": index, "part": 2 }));
    call("set_main_skill", json!({ "index": other }));

    let measured = call("skill_choice_damage", json!({ "groupIndex": index }));
    assert_eq!(call("get_build", json!({}))["mainSocketGroup"], other);
    let skills = call("get_skills", json!({}));
    assert_eq!(skills["socketGroups"][index.as_u64().unwrap() as usize - 1]["skills"][0]["part"], 2);

    call("set_main_skill", json!({ "index": index }));
    let parts = measured["parts"].as_array().unwrap();
    assert!(parts.len() > 1);
    for part in parts {
        call("set_main_skill_options", json!({ "groupIndex": index, "part": part["index"] }));
        let real = call("get_stats", json!({ "fields": ["CombinedDPS"] }))["stats"]["CombinedDPS"].as_f64().unwrap();
        assert!(real > 0.0);
        assert!((real - part["damage"].as_f64().unwrap()).abs() < 1e-6 * real, "{part}");
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}
