use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn what_a_gem_is_worth_stays_the_same_when_asked_again() {
    for (env, dir, gems) in [("POB_ROOT", "pob", ["Spark", "Controlled Destruction"]), ("POB_REDUX_POB1_ROOT", "pob1", ["Fireball", "Controlled Destruction"])] {
        let root = std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {dir}: run pob-sync or set {env}");
            continue;
        }
        let user_dir = std::env::temp_dir().join(format!("pob-gem-worth-{dir}-{}", std::process::id()));
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
        let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{dir} {method}: {e}"));
        call("new_build", json!({}));
        let index = call("add_socket_group", json!({}))["groupIndex"].clone();
        for gem in gems {
            call("add_gem", json!({ "groupIndex": index, "nameSpec": gem }));
        }
        call("set_main_skill", json!({ "index": index }));
        call("set_skills_options", json!({ "sortGemsByDPSField": "CombinedDPS" }));

        let ask = || {
            let answer = call("gem_toggle_dps", json!({ "groupIndex": index }));
            (answer["base"].as_f64().unwrap(), answer["gems"][0]["worth"].as_f64().unwrap())
        };
        let (base, first) = ask();
        assert!(base > 0.0 && first > 0.0, "{dir}: {base} {first}");
        for _ in 0..2 {
            assert_eq!(ask(), (base, first), "{dir}");
        }
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
