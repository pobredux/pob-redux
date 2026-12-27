use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn a_saved_character_build_reopens_with_its_choices() {
    for (env, dir, skills) in [("POB_ROOT", "pob", ["Spark", "Arc"]), ("POB_ROOT_POE1", "pob1", ["Fireball", "Arc"])] {
        let root = std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {dir}: run pob-sync or set {env}");
            continue;
        }
        let user_dir = std::env::temp_dir().join(format!("pob-saved-character-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&user_dir).unwrap();
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
        let character = json!({ "name": "Tester", "class": "Witch", "level": 40, "league": "Standard", "passives": { "hashes": [], "hashes_ex": [] }, "equipment": [], "jewels": [], "skills": [] }).to_string();
        call(&engine, "import_character", json!({ "data": character, "name": "Account - Tester" }));
        let mut index = Value::Null;
        for skill in skills {
            index = call(&engine, "add_socket_group", json!({}))["groupIndex"].clone();
            call(&engine, "add_gem", json!({ "groupIndex": index, "nameSpec": skill }));
            call(&engine, "set_socket_group", json!({ "index": index, "includeInFullDPS": true }));
        }
        call(&engine, "set_main_skill", json!({ "index": index }));
        call(&engine, "copy_loadout", json!({ "source": call(&engine, "get_loadouts", json!({}))["active"], "name": "Plan" }));

        let state = || {
            let skills = call(&engine, "get_skills", json!({}));
            let ticks: Vec<Value> = skills["socketGroups"].as_array().unwrap().iter().map(|g| g["includeInFullDPS"].clone()).collect();
            (skills["mainSocketGroup"].clone(), ticks, call(&engine, "get_loadouts", json!({})))
        };
        let before = state();
        assert_eq!((&before.0, before.2["loadouts"].as_array().unwrap().len()), (&index, 2), "{dir}");
        assert!(before.1.iter().filter(|t| **t == json!(true)).count() >= 2, "{dir}: {:?}", before.1);

        let path = user_dir.join("saved.xml");
        call(&engine, "save_build_file", json!({ "path": path }));
        call(&engine, "new_build", json!({}));
        call(&engine, "load_build_file", json!({ "path": path }));
        assert_eq!(state(), before, "{dir}");

        let hash = call(&engine, "character_hashes", json!({ "names": ["Tester"] }))["hashes"]["Tester"].as_str().unwrap().to_owned();
        assert!(std::fs::read_to_string(&path).unwrap().contains(&format!("lastCharacterHash=\"{hash}\"")), "{dir}");
        drop(engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
