use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn removed_supports_are_offered_only_as_legacy_gems() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-legacy-supports-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    let index = call("add_socket_group", json!({}))["groupIndex"].clone();
    call("add_gem", json!({ "groupIndex": index, "nameSpec": "Boneshatter" }));

    let names = |list: &Value| -> Vec<String> { list.as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap().to_owned()).collect() };
    let removed = ["Bleed I", "Bleed IV", "Poison III", "Armour Break II", "Alignment I", "Alignment II", "Brutus' Brain", "Catha's Brilliance"];
    let kept = ["Scouring Flame", "Runic Extraction", "Dialla's Desire", "Break Endurance", "Rage I"];
    let picker = || names(&call("gem_search", json!({ "groupIndex": index, "query": "", "limit": 5000 }))["gems"]);
    let tool = || names(&call("list_gems", json!({ "onlySupports": true, "maxLevel": 0, "limit": 5000 }))["gems"]);

    for (label, list) in [("picker", picker()), ("list_gems", tool())] {
        for name in removed {
            assert!(!list.iter().any(|n| n == name), "{label} offers {name}");
        }
        for name in kept {
            assert!(list.iter().any(|n| n == name), "{label} misses {name}");
        }
    }
    let supports = call("list_valid_supports", json!({ "groupIndex": index, "limit": 5000 }));
    assert!(!supports.to_string().contains("\"Bleed I"), "{supports}");

    call("set_skills_options", json!({ "showLegacyGems": true }));
    let all = picker();
    for name in removed {
        assert!(all.iter().any(|n| n == name), "the Legacy tick misses {name}");
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}
