use std::path::{Path, PathBuf};

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn each_game(test: &str, run: impl Fn(&Engine, &Path, &str)) {
    for (env, dir, skill) in [("POB_ROOT", "pob", "Spark"), ("POB_ROOT_POE1", "pob1", "Fireball")] {
        let root = std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {dir}: run pob-sync or set {env}");
            continue;
        }
        let user_dir = std::env::temp_dir().join(format!("pob-revision-{test}-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&user_dir).unwrap();
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
        run(&engine, &user_dir, skill);
        drop(engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn revision(engine: &Engine) -> i64 {
    let rev = call(engine, "get_build", json!({}))["rev"].as_i64().unwrap();
    for method in ["build_rev", "get_sidebar", "get_tree_state", "get_stats"] {
        assert_eq!(call(engine, method, json!({}))["rev"], rev, "{method}");
    }
    rev
}

#[test]
fn every_opened_build_has_a_new_revision() {
    each_game("opened", |engine, dir, _| {
        call(engine, "new_build", json!({ "name": "A" }));
        let path = dir.join("A.xml").to_string_lossy().into_owned();
        call(engine, "save_build_file", json!({ "path": path }));
        let xml = call(engine, "save_build_xml", json!({}))["xml"].clone();
        let character = json!({ "name": "Tester", "class": "Witch", "level": 40, "league": "Standard", "passives": { "hashes": [], "hashes_ex": [] }, "equipment": [], "jewels": [], "skills": [] }).to_string();

        let mut last = revision(engine);
        for (method, params) in [
            ("new_build", json!({ "name": "B" })),
            ("load_build_xml", json!({ "xml": xml, "name": "B" })),
            ("load_build_file", json!({ "path": path })),
            ("load_build_file", json!({ "path": path })),
            ("import_character", json!({ "data": character, "name": "B" })),
            ("refresh", json!({})),
        ] {
            call(engine, method, params);
            let rev = revision(engine);
            assert!(rev > last, "{method}: {rev} after {last}");
            last = rev;
        }

        assert!(engine.call("load_build_xml", &json!({ "xml": "<Broken" })).is_err());
        let restored = revision(engine);
        assert!(restored > last, "failed open: {restored} after {last}");
    });
}

#[test]
fn the_gem_picker_scores_the_build_that_is_open() {
    each_game("picker", |engine, _, skill| {
        let [weak, strong] = [5, 90].map(|level| {
            call(engine, "new_build", json!({ "name": level.to_string() }));
            call(engine, "set_level", json!({ "level": level }));
            let index = call(engine, "add_socket_group", json!({}))["groupIndex"].clone();
            call(engine, "add_gem", json!({ "groupIndex": index, "nameSpec": skill }));
            call(engine, "set_main_skill", json!({ "index": index }));
            (call(engine, "save_build_xml", json!({}))["xml"].clone(), index)
        });
        assert_eq!(weak.1, strong.1, "the picker must be open on the same group in both builds");

        let base = || call(engine, "gem_search", json!({ "groupIndex": weak.1, "query": "damage", "limit": 1, "sortByDps": true }))["baseDps"].as_f64().unwrap();
        call(engine, "load_build_xml", json!({ "xml": weak.0 }));
        let first = base();
        call(engine, "load_build_xml", json!({ "xml": strong.0 }));
        assert_eq!(call(engine, "gem_dps_candidates", json!({ "groupIndex": weak.1 }))["cached"], false);
        let second = base();
        call(engine, "refresh", json!({}));
        assert_eq!(second, base(), "scores must be the open build's own");
        assert!(second > first, "{second} at level 90, {first} at level 5");
    });
}
