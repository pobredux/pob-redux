use std::path::{Path, PathBuf};

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn each_game(test: &str, run: impl Fn(&Engine, &Path)) {
    for (env, dir) in [("POB_ROOT", "pob"), ("POB_ROOT_POE1", "pob1")] {
        let root = std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {dir}: run pob-sync or set {env}");
            continue;
        }
        let user_dir = std::env::temp_dir().join(format!("pob-rollback-{test}-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&user_dir).unwrap();
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
        run(&engine, &user_dir);
        drop(engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// Name, level, whether it has unsaved changes, and file of the open build.
fn open(engine: &Engine) -> Value {
    let b = call(engine, "get_build", json!({}));
    json!([b["name"], b["level"], b["unsaved"], b["file"]])
}

fn saved(engine: &Engine, dir: &Path, name: &str) -> String {
    let path = dir.join(format!("{name}.xml")).to_string_lossy().into_owned();
    call(engine, "new_build", json!({ "name": name }));
    call(engine, "save_build_file", json!({ "path": path }));
    path
}

fn set_level(engine: &Engine, level: i64) {
    call(engine, "set_level", json!({ "level": level }));
}

fn refused(engine: &Engine, params: Value) {
    let before = open(engine);
    let result = engine.call("rollback", &params);
    assert_eq!(open(engine), before, "rollback {params} changed the open build");
    let error = result.expect_err("rollback must fail").to_string();
    assert!(error.contains("open build"), "{error}");
}

#[test]
fn rollback_leaves_a_build_the_user_opened_alone() {
    each_game("other", |engine, dir| {
        let b = saved(engine, dir, "B");
        let character = json!({ "name": "Tester", "class": "Witch", "level": 40, "league": "Standard", "passives": { "hashes": [], "hashes_ex": [] }, "equipment": [], "jewels": [], "skills": [] }).to_string();
        let xml = call(engine, "save_build_xml", json!({}))["xml"].clone();
        for (method, params) in [
            ("load_build_file", json!({ "path": b })),
            ("load_build_xml", json!({ "xml": xml, "name": "B" })),
            ("new_build", json!({ "name": "B" })),
            ("import_character", json!({ "data": character, "name": "B" })),
        ] {
            saved(engine, dir, "A");
            set_level(engine, 50);
            call(engine, "checkpoint", json!({ "label": method }));
            call(engine, method, params);
            set_level(engine, 71);
            refused(engine, json!({}));
            refused(engine, json!({ "label": method }));
        }
    });
}

#[test]
fn a_build_opened_again_is_not_the_one_that_was_checkpointed() {
    each_game("reopened", |engine, dir| {
        let a = saved(engine, dir, "A");
        call(engine, "checkpoint", json!({ "label": "a" }));
        saved(engine, dir, "B");
        call(engine, "load_build_file", json!({ "path": a }));
        set_level(engine, 60);
        refused(engine, json!({ "label": "a" }));
    });
}

#[test]
fn every_checkpoint_of_a_build_survives_a_rollback_and_a_failed_open() {
    each_game("same", |engine, dir| {
        let a = saved(engine, dir, "A");
        for level in [30, 40, 50] {
            set_level(engine, level);
            call(engine, "checkpoint", json!({ "label": level.to_string() }));
        }
        set_level(engine, 60);
        assert!(engine.call("load_build_xml", &json!({ "xml": "<Broken" })).is_err());
        call(engine, "rollback", json!({}));
        assert_eq!(open(engine), json!(["A", 50, true, a]));
        call(engine, "rollback", json!({ "label": "30" }));
        assert_eq!(open(engine), json!(["A", 30, true, a]));
        call(engine, "rollback", json!({ "label": "40" }));
        assert_eq!(open(engine), json!(["A", 40, true, a]));
    });
}

#[test]
fn a_named_checkpoint_brings_back_the_build_a_tool_replaced() {
    each_game("tool", |engine, dir| {
        let b = saved(engine, dir, "B");
        for (method, params) in [("new_build", json!({ "name": "B" })), ("load_build_file", json!({ "path": b }))] {
            let a = saved(engine, dir, "A");
            set_level(engine, 50);
            call(engine, "checkpoint", json!({ "label": "a" }));
            let scope = call(engine, "get_build", json!({}))["checkpointScope"].clone();
            let opened = call(engine, "open_for_tool", json!({ "method": method, "params": params }));
            assert_eq!((&opened["name"], &opened["checkpointScope"]), (&json!("B"), &scope));
            set_level(engine, 71);
            refused(engine, json!({}));
            call(engine, "rollback", json!({ "label": "a" }));
            assert_eq!(open(engine), json!(["A", 50, true, a]));
        }

        call(engine, "open_for_tool", json!({ "method": "new_build", "params": {} }));
        call(engine, "load_build_file", json!({ "path": b }));
        refused(engine, json!({ "label": "a" }));
    });
}
