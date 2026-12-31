use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn resources() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources")
}

fn each_game(test: fn(&Engine)) {
    for game in ["pob", "pob1"] {
        let root = resources().join(game);
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {game}: no PoB data (run pob-sync)");
            continue;
        }
        let name = std::thread::current().name().unwrap_or("test").replace("::", "-");
        let user_dir = std::env::temp_dir().join(format!("pob-engine-{name}-{game}-{}", std::process::id()));
        let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
        test(&engine);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn uses(engine: &Engine, kind: &str) -> Vec<(String, Option<i64>)> {
    let table = call(engine, "loadout_table", json!({}));
    table["trees"].as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap().to_string(), t[kind].as_i64())).collect()
}

fn pairs(list: &[(&str, i64)]) -> Vec<(String, Option<i64>)> {
    list.iter().map(|(name, id)| (name.to_string(), Some(*id))).collect()
}

#[test]
fn a_new_set_leaves_every_loadout_whole() {
    each_game(|engine| {
        call(engine, "create_spec", json!({ "title": "Boss" }));
        call(engine, "create_item_set", json!({ "title": "Boss gear" }));
        assert_eq!(uses(engine, "items"), pairs(&[("Default", 1), ("Boss", 1)]));
        assert_eq!(call(engine, "get_loadouts", json!({}))["loadouts"].as_array().unwrap().len(), 2);

        call(engine, "manage_loadouts", json!({ "ops": [{ "op": "link", "tree": 2, "kind": "items", "set": 2 }] }));
        assert_eq!(uses(engine, "items"), pairs(&[("Default", 1), ("Boss", 2)]));

        call(engine, "select_item_set", json!({ "id": 1 }));
        assert_eq!(call(engine, "list_specs", json!({}))["activeSpec"], 1);
    });
}

#[test]
fn copying_or_renaming_a_shared_set_moves_no_loadout() {
    each_game(|engine| {
        call(engine, "create_spec", json!({ "title": "Boss" }));
        call(engine, "create_item_set", json!({ "title": "Spare" }));
        call(engine, "copy_item_set", json!({ "id": 1 }));
        let rev = call(engine, "build_rev", json!({}))["rev"].as_i64();
        call(engine, "rename_item_set", json!({ "id": 1, "title": "Shared gear" }));
        assert!(call(engine, "build_rev", json!({}))["rev"].as_i64() > rev, "the views reload on a new revision");
        call(engine, "rename_spec", json!({ "index": 2, "title": "Pinnacle" }));
        assert_eq!(uses(engine, "items"), pairs(&[("Default", 1), ("Pinnacle", 1)]));
    });
}

#[test]
fn deleting_a_loadout_keeps_the_sets_another_one_uses() {
    each_game(|engine| {
        call(engine, "copy_loadout", json!({ "source": "Default", "name": "Boss" }));
        call(engine, "manage_loadouts", json!({ "ops": [{ "op": "link", "tree": 2, "kind": "items", "set": 1 }] }));
        let boss = call(engine, "get_loadouts", json!({}))["active"].as_str().expect("Boss is open").to_string();
        call(engine, "delete_loadout", json!({ "name": boss }));
        assert_eq!(uses(engine, "items"), pairs(&[("Default", 1)]));
        let table = call(engine, "loadout_table", json!({}));
        assert_eq!(table["skills"].as_array().unwrap().len(), 1, "Boss's own skill set goes with it");
        assert_eq!(table["items"].as_array().unwrap().len(), 2, "the item set Boss stopped using stays");
    });
}

#[test]
fn links_survive_a_save_and_a_rejected_change() {
    each_game(|engine| {
        call(engine, "create_spec", json!({ "title": "Boss" }));
        call(engine, "create_skill_set", json!({ "title": "Boss skills" }));
        call(engine, "manage_loadouts", json!({ "ops": [{ "op": "link", "tree": 2, "kind": "skills", "set": 2 }] }));
        let before = call(engine, "loadout_table", json!({}));
        let bad = json!({ "ops": [{ "op": "rename", "tree": 1, "name": "Map" }, { "op": "drop", "kind": "skills", "set": 2 }] });
        assert!(engine.call("manage_loadouts", &bad).is_err());
        assert_eq!(call(engine, "loadout_table", json!({})), before);

        let xml = call(engine, "save_build_xml", json!({}))["xml"].as_str().expect("xml").to_string();
        call(engine, "load_build_xml", json!({ "xml": xml, "name": "links" }));
        assert_eq!(uses(engine, "skills"), pairs(&[("Default", 1), ("Boss", 2)]));
    });
}

#[test]
fn the_tree_list_counts_only_the_points_a_tree_uses() {
    each_game(|engine| {
        call(engine, "select_class", json!({ "classId": 1, "ascendClassId": 1 }));
        let found = call(engine, "search_tree", json!({ "type": "Notable", "ascendancyName": false, "limit": 5000 }));
        let reachable = found["nodes"].as_array().unwrap().iter().find(|n| n["pathCost"].as_i64().is_some_and(|cost| cost < 20));
        call(engine, "alloc_node", json!({ "id": reachable.expect("a notable near the start")["id"] }));
        call(engine, "create_spec", json!({ "title": "Empty" }));
        call(engine, "select_spec", json!({ "index": 1 }));

        let tree = call(engine, "get_tree_state", json!({}));
        let specs = call(engine, "list_specs", json!({}))["specs"].clone();
        assert!(tree["pointsUsed"].as_i64().unwrap() > 0);
        assert!(tree["allocatedNodeCount"].as_i64() > tree["pointsUsed"].as_i64());
        assert_eq!(specs[0]["pointsUsed"], tree["pointsUsed"]);
        for index in [1, 2] {
            assert_eq!(specs[index - 1]["pointsUsed"], call(engine, "spec_compare", json!({ "index": index }))["points"]);
        }
    });
}

#[test]
fn a_set_listed_twice_opens_once_and_can_be_deleted() {
    each_game(|engine| {
        call(engine, "create_item_set", json!({ "title": "Second" }));
        let xml = call(engine, "save_build_xml", json!({}))["xml"].as_str().unwrap().to_string();
        let start = xml.find("<ItemSet id=\"2\"").or_else(|| xml.match_indices("<ItemSet ").nth(1).map(|(at, _)| at)).unwrap();
        let end = start + xml[start..].find("</ItemSet>").unwrap() + "</ItemSet>".len();
        let twice = format!("{}{}{}", &xml[..end], &xml[start..end], &xml[end..]);
        call(engine, "load_build_xml", json!({ "xml": twice }));
        let sets = call(engine, "list_item_sets", json!({}));
        assert_eq!(sets["itemSets"].as_array().unwrap().len(), 2, "{sets}");
        call(engine, "delete_item_set", json!({ "id": 2 }));
        call(engine, "save_build_xml", json!({}));
        call(engine, "load_build_xml", json!({ "xml": xml }));
    });
}
