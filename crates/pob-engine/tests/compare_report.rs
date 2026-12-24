use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn each_game(test: fn(&Engine)) {
    for game in ["pob", "pob1"] {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {game}: no PoB data (run pob-sync)");
            continue;
        }
        let name = std::thread::current().name().unwrap_or("test").replace("::", "-");
        let user_dir = std::env::temp_dir().join(format!("pob-engine-{name}-{game}-{}", std::process::id()));
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
        test(&engine);
        drop(engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn stats(engine: &Engine) -> Value {
    call(engine, "get_stats", json!({ "fields": ["Life", "Mana", "FireResist", "TotalEHP", "CombinedDPS"] }))["stats"].clone()
}

const RING: &str = "Rarity: RARE\nTest Loop\nIron Ring\nImplicits: 0\n+50 to maximum Life";

/// A build with a ring, Fireball and the Boss preset, then the open one: blank, with its own buff.
fn source_then_target(engine: &Engine) -> String {
    call(engine, "new_build", json!({ "name": "Source" }));
    call(engine, "set_level", json!({ "level": 60 }));
    call(engine, "equip_item_raw", json!({ "text": RING, "slot": "Ring 1" }));
    let group = call(engine, "add_socket_group", json!({}))["groupIndex"].clone();
    call(engine, "add_gem", json!({ "groupIndex": group, "nameSpec": "Fireball" }));
    call(engine, "set_config", json!({ "var": "enemyIsBoss", "value": "Boss" }));
    let xml = call(engine, "save_build_xml", json!({}))["xml"].as_str().unwrap().to_string();
    call(engine, "new_build", json!({ "name": "Target" }));
    call(engine, "set_level", json!({ "level": 60 }));
    call(engine, "set_config", json!({ "var": "buffOnslaught", "value": true }));
    xml
}

#[test]
fn a_report_finds_the_differences_and_changes_nothing() {
    each_game(|engine| {
        let xml = source_then_target(engine);
        let (stats_before, config_before) = (stats(engine), call(engine, "get_config", json!({})));
        let build_before = call(engine, "get_build", json!({}));

        let report = call(engine, "compare_report", json!({ "xml": xml, "label": "Source" }));
        assert_eq!(report["theirs"]["label"], "Source");
        assert_eq!(report["theirs"]["mainSkill"], "Fireball");
        assert!(report["stats"].as_array().unwrap().iter().any(|r| r["stat"] == "Life" && r["better"] == true), "{}", report["stats"]);
        let items = report["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!((&items[0]["slot"], &items[0]["mine"]), (&json!("Ring 1"), &Value::Null));
        assert!(items[0]["theirsText"].as_str().unwrap().contains("+50 to maximum Life"));
        assert!(report["skills"]["onlyTheirs"][0]["gems"][0].as_str().unwrap().starts_with("Fireball"));
        assert_eq!(report["skills"]["onlyMine"], json!([]));
        let vars: Vec<&str> = report["config"].as_array().unwrap().iter().filter_map(|r| r["var"].as_str()).collect();
        assert_eq!(vars, ["buffOnslaught", "enemyIsBoss"]);

        call(engine, "compare_report", json!({ "xml": xml, "tree": 1, "sections": ["tree"] }));
        assert_eq!(call(engine, "get_build", json!({})), build_before);
        assert_eq!(stats(engine), stats_before);
        assert_eq!(call(engine, "get_config", json!({})), config_before);
        assert_eq!(call(engine, "compare_list", json!({}))["entries"], json!([]));
    });
}

#[test]
fn a_report_matches_the_compare_tab_and_keeps_its_builds() {
    each_game(|engine| {
        let xml = source_then_target(engine);
        call(engine, "compare_add", json!({ "xml": xml, "label": "Tab" }));
        let tab = call(engine, "compare_summary", json!({ "onlyDifferences": true }));
        let texts = |rows: &Value, a: &str, b: &str| -> Vec<Value> { rows.as_array().unwrap().iter().map(|r| json!([r["stat"], r[a], r[b]])).collect() };
        let own = call(engine, "compare_report", json!({ "xml": xml, "sections": ["stats"] }));
        assert_eq!(texts(&own["stats"], "mine", "theirs"), texts(&tab["rows"], "mineText", "theirsText"));
        assert!(own.get("items").is_none());
        assert_eq!(call(engine, "compare_report", json!({ "sections": ["stats"] }))["stats"], own["stats"]);

        assert!(engine.call("compare_report", &json!({ "xml": xml, "tree": 9 })).is_err());
        assert!(engine.call("compare_report", &json!({ "xml": "<nonsense/>" })).is_err());
        assert_eq!(call(engine, "compare_list", json!({}))["entries"][0]["label"], "Tab");
    });
}

#[test]
fn the_same_item_with_other_rolls_is_a_difference() {
    each_game(|engine| {
        let xml = source_then_target(engine);
        call(engine, "equip_item_raw", json!({ "text": RING, "slot": "Ring 1" }));
        assert_eq!(call(engine, "compare_report", json!({ "xml": xml, "sections": ["items"] }))["items"], json!([]));
        call(engine, "equip_item_raw", json!({ "text": RING.replace("+50", "+20"), "slot": "Ring 1" }));
        assert_eq!(call(engine, "compare_report", json!({ "xml": xml, "sections": ["items"] }))["items"][0]["slot"], "Ring 1");
    });
}

#[test]
fn copied_config_replaces_the_open_builds() {
    each_game(|engine| {
        let xml = source_then_target(engine);
        let copied = call(engine, "copy_config", json!({ "xml": xml }));
        let changes: Vec<Value> = copied["changes"].as_array().unwrap().iter().map(|c| json!([c["var"], c["from"], c["to"]])).collect();
        assert_eq!(changes, [json!(["buffOnslaught", true, null]), json!(["enemyIsBoss", "Pinnacle", "Boss"])]);
        assert_eq!(call(engine, "compare_report", json!({ "xml": xml, "sections": ["config"] }))["config"], json!([]));
        assert_eq!(call(engine, "copy_config", json!({ "xml": xml }))["changes"], json!([]));
        assert!(engine.call("copy_config", &json!({})).unwrap_err().to_string().contains("Compare tab"));
    });
}
