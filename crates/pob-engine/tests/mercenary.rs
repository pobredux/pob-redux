use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const RING: &str = "Rarity: Rare\nWorn Loop\nIron Ring\nImplicits: 0\n+30 to maximum Life";
const SPARE: &str = "Rarity: Rare\nSpare Loop\nIron Ring\nImplicits: 0\n+20 to maximum Life";

fn boot(name: &str) -> Option<Engine> {
    let root = std::env::var_os("POB_REDUX_POB1_ROOT").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1")
    });
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-mercenary-{name}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir, cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({ "name": "Mercenary test" })).unwrap();
    Some(engine)
}

fn slot<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["slots"].as_array().unwrap().iter().find(|s| s["slot"] == name).unwrap()
}

fn mercenary(engine: &Engine) -> Value {
    engine.call("get_mercenary", &Value::Null).unwrap()
}

fn set_titles(engine: &Engine) -> Vec<String> {
    let sets = engine.call("list_item_sets", &Value::Null).unwrap();
    sets["itemSets"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap().to_string()).collect()
}

fn saved(engine: &Engine) -> (String, bool) {
    let save = engine.call("save_build_xml", &Value::Null).unwrap();
    (save["xml"].as_str().unwrap().to_string(), save["unsaved"] == true)
}

#[test]
fn worn_items_are_listed_apart_from_the_free_ones() {
    let Some(engine) = boot("worn") else { return };
    let worn = engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": RING })).unwrap()["itemId"].clone();
    let own = engine.call("add_mercenary", &Value::Null).unwrap();
    for name in ["Ring 1", "Ring 2"] {
        assert_eq!(slot(&own, name)["itemId"], 0, "{name}");
        assert_eq!(slot(&own, name)["options"], json!([]), "{name}");
        assert_eq!(slot(&own, name)["worn"], json!([worn]), "{name}");
    }
    assert_eq!(slot(&own, "Helmet")["worn"], json!([]));
    assert!(engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "itemId": worn })).is_err());

    let equipped = engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "text": SPARE })).unwrap();
    let spare = slot(&equipped, "Ring 1")["itemId"].clone();
    assert_eq!(slot(&equipped, "Ring 1")["options"], json!([spare]));
    assert_eq!(slot(&equipped, "Ring 2")["options"], json!([]));

    engine.call("equip_item", &json!({ "slot": "Ring 1", "itemId": 0 })).unwrap();
    let freed = mercenary(&engine);
    assert_eq!(slot(&freed, "Ring 2")["options"], json!([worn]));
    assert_eq!(slot(&freed, "Ring 2")["worn"], json!([]));
}

#[test]
fn a_mercenary_always_has_an_item_set_of_its_own() {
    let Some(engine) = boot("own-set") else { return };
    engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": RING })).unwrap();
    let added = engine.call("add_mercenary", &Value::Null).unwrap();
    assert_eq!(added["sharesItemSet"], false);
    assert_eq!(added["itemSet"], json!({ "id": 2, "title": "Mercenary" }));
    assert_eq!(added["itemSets"], json!([{ "id": 2, "title": "Mercenary" }]));
    assert!(engine.call("set_mercenary", &json!({ "itemSetId": 1 })).is_err());
    assert_eq!(mercenary(&engine)["itemSet"]["id"], 2);

    engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "text": SPARE })).unwrap();
    let (xml, _) = saved(&engine);
    assert!(xml.contains("skillMinionItemSet=\"2\""));
    engine.call("load_build_xml", &json!({ "xml": xml })).unwrap();
    assert_eq!(mercenary(&engine)["itemSet"]["id"], 2);
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);

    engine.call("select_item_set", &json!({ "id": 2 })).unwrap();
    assert_eq!(mercenary(&engine)["sharesItemSet"], true);
    let (editing, _) = saved(&engine);
    engine.call("load_build_xml", &json!({ "xml": editing })).unwrap();
    assert_eq!(mercenary(&engine)["itemSet"]["id"], 2);
    assert_eq!(slot(&mercenary(&engine), "Ring 1")["itemName"], "Spare Loop, Iron Ring");
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);

    engine.call("select_item_set", &json!({ "id": 1 })).unwrap();
    engine.call("delete_item_set", &json!({ "id": 2 })).unwrap();
    let again = mercenary(&engine);
    assert_eq!(again["sharesItemSet"], false);
    assert_eq!(slot(&again, "Ring 1")["itemId"], 0);
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);
}

#[test]
fn opening_a_build_replaces_the_shared_default() {
    let Some(engine) = boot("shared") else { return };
    engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": RING })).unwrap();
    engine.call("add_mercenary", &Value::Null).unwrap();
    let shared = saved(&engine).0.replace("skillMinionItemSet=\"2\"", "skillMinionItemSet=\"1\"").replace("skillMinionItemSetCalcs=\"2\"", "skillMinionItemSetCalcs=\"1\"");
    assert!(shared.contains("skillMinionItemSet=\"1\""));
    engine.call("load_build_xml", &json!({ "xml": shared, "unsaved": false })).unwrap();
    let opened = mercenary(&engine);
    assert_eq!(opened["itemSet"]["id"], 2, "an unused Mercenary set is taken before a new one is made");
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);
    assert!(!saved(&engine).1);

    let unnamed = shared.replace("title=\"Mercenary\"", "title=\"Bossing\"");
    engine.call("load_build_xml", &json!({ "xml": unnamed })).unwrap();
    assert_eq!(slot(&mercenary(&engine), "Ring 1")["itemId"], 0);
    assert_eq!(set_titles(&engine), ["Default", "Bossing", "Mercenary"]);

    let other_open = unnamed.replace("activeItemSet=\"1\"", "activeItemSet=\"2\"");
    engine.call("load_build_xml", &json!({ "xml": other_open })).unwrap();
    let kept = mercenary(&engine);
    assert_eq!(kept["itemSet"]["id"], 1, "a first set the character does not wear may be the Mercenary's on purpose");
}

#[test]
fn an_unused_empty_set_goes_with_the_mercenary() {
    let Some(engine) = boot("cleanup") else { return };
    let order = |engine: &Engine| {
        let state = engine.call("add_mercenary", &Value::Null).unwrap();
        state["sourceGroup"].clone()
    };
    let group = order(&engine);
    engine.call("remove_socket_group", &json!({ "index": group })).unwrap();
    assert_eq!(set_titles(&engine), ["Default"]);
    let none = mercenary(&engine);
    assert_eq!((&none["slots"], &none["itemSet"], &none["sharesItemSet"]), (&json!([]), &Value::Null, &json!(false)));

    let group = order(&engine);
    engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "text": SPARE })).unwrap();
    engine.call("remove_socket_group", &json!({ "index": group })).unwrap();
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);
    order(&engine);
    assert_eq!(slot(&mercenary(&engine), "Ring 1")["itemName"], "Spare Loop, Iron Ring");
    assert_eq!(set_titles(&engine), ["Default", "Mercenary"]);
}

#[test]
fn an_older_trees_loadout_keeps_answering_to_its_name() {
    let Some(engine) = boot("loadout") else { return };
    let (xml, _) = saved(&engine);
    engine.call("load_build_xml", &json!({ "xml": xml.replace("treeVersion=\"3_30\"", "treeVersion=\"3_29\"") })).unwrap();
    assert_eq!(engine.call("get_loadouts", &Value::Null).unwrap()["loadouts"], json!(["[3.29] Default"]));
    engine.call("add_mercenary", &Value::Null).unwrap();
    engine.call("select_loadout", &json!({ "name": "[3.29] Default" })).unwrap();
    assert!(engine.call("select_loadout", &json!({ "name": "[3.29] Other" })).is_err());
}
