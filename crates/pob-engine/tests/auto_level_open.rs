use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn an_opened_build_is_calculated_at_its_auto_level() {
    for (env, dir) in [("POB_ROOT", "pob"), ("POB_ROOT_POE1", "pob1")] {
        let root = std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {dir}: run pob-sync or set {env}");
            continue;
        }
        let user_dir = std::env::temp_dir().join(format!("pob-auto-level-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&user_dir).unwrap();
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
        let path = user_dir.join("build.xml");
        let stats = || call(&engine, "get_stats", Value::Null)["stats"].clone();

        // No passives are allocated, so the auto level is 1 whatever level the file holds.
        for (auto, level) in [(true, 1), (false, 90)] {
            call(&engine, "new_build", json!({ "name": "Auto level" }));
            call(&engine, "set_level", json!({ "level": 90 }));
            let xml = call(&engine, "save_build_xml", json!({}))["xml"].as_str().unwrap().to_owned();
            let manual = r#"characterLevelAutoMode="false""#;
            assert!(xml.contains(manual) && xml.contains(r#"level="90""#), "{dir}: {xml}");
            std::fs::write(&path, xml.replace(manual, &format!(r#"characterLevelAutoMode="{auto}""#))).unwrap();

            let opened = call(&engine, "load_build_file", json!({ "path": path }));
            assert_eq!((&opened["level"], &opened["unsaved"]), (&json!(level), &json!(false)), "{dir}, auto {auto}");
            let shown = stats();
            assert!(shown["Life"].is_number(), "{dir}: {shown}");
            call(&engine, "refresh", json!({}));
            assert_eq!(shown, stats(), "{dir}, auto {auto}: the stats changed without an edit");
        }

        drop(engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
