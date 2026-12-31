mod common;

use common::{call, xml};
use redux_core::Game;
use redux_engine::session::Session;
use serde_json::{json, Value};

const RING: &str = "Rarity: Rare\nWorn Loop\nIron Ring\nImplicits: 0\n+30 to maximum Life";
const SPARE: &str = "Rarity: Rare\nSpare Loop\nIron Ring\nImplicits: 0\n+20 to maximum Life";

fn boot(game: Game) -> Option<Session> {
    let mut session = common::session(game)?;
    call(&mut session, "new_build", json!({ "name": "Companion test" }));
    Some(session)
}

fn slot<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["slots"].as_array().unwrap().iter().find(|s| s["slot"] == name).unwrap()
}

fn mercenary(engine: &mut Session) -> Value {
    call(engine, "get_mercenary", Value::Null)
}

fn set_titles(engine: &mut Session) -> Vec<String> {
    let sets = call(engine, "list_item_sets", Value::Null);
    sets["itemSets"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap().to_string()).collect()
}

fn saved(engine: &mut Session) -> (String, bool) {
    let text = xml(engine).as_str().unwrap().to_string();
    (text, engine.is_unsaved())
}

#[test]
fn worn_items_are_listed_apart_from_the_free_ones() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    let worn = call(&mut engine, "equip_item_raw", json!({ "slot": "Ring 1", "text": RING }))["itemId"].clone();
    let own = call(&mut engine, "add_mercenary", Value::Null);
    for name in ["Ring 1", "Ring 2"] {
        assert_eq!(slot(&own, name)["itemId"], 0, "{name}");
        assert_eq!(slot(&own, name)["options"], json!([]), "{name}");
        assert_eq!(slot(&own, name)["worn"], json!([worn]), "{name}");
    }
    assert_eq!(slot(&own, "Helmet")["worn"], json!([]));
    assert!(engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "itemId": worn })).is_err());

    let equipped = call(&mut engine, "set_mercenary_item", json!({ "slot": "Ring 1", "text": SPARE }));
    let spare = slot(&equipped, "Ring 1")["itemId"].clone();
    assert_eq!(slot(&equipped, "Ring 1")["options"], json!([spare]));
    assert_eq!(slot(&equipped, "Ring 2")["options"], json!([]));

    call(&mut engine, "equip_item", json!({ "slot": "Ring 1", "itemId": 0 }));
    let freed = mercenary(&mut engine);
    assert_eq!(slot(&freed, "Ring 2")["options"], json!([worn]));
    assert_eq!(slot(&freed, "Ring 2")["worn"], json!([]));
}

#[test]
fn a_mercenary_always_has_an_item_set_of_its_own() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    call(&mut engine, "equip_item_raw", json!({ "slot": "Ring 1", "text": RING }));
    let added = call(&mut engine, "add_mercenary", Value::Null);
    assert_eq!(added["sharesItemSet"], false);
    assert_eq!(added["itemSet"], json!({ "id": 2, "title": "Mercenary" }));
    assert_eq!(added["itemSets"], json!([{ "id": 2, "title": "Mercenary" }]));
    assert!(engine.call("set_mercenary", &json!({ "itemSetId": 1 })).is_err());
    assert_eq!(mercenary(&mut engine)["itemSet"]["id"], 2);

    call(&mut engine, "set_mercenary_item", json!({ "slot": "Ring 1", "text": SPARE }));
    let (xml, _) = saved(&mut engine);
    assert!(xml.contains("skillMinionItemSet=\"2\""));
    call(&mut engine, "load_build_xml", json!({ "xml": xml }));
    assert_eq!(mercenary(&mut engine)["itemSet"]["id"], 2);
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);

    call(&mut engine, "select_item_set", json!({ "id": 2 }));
    assert_eq!(mercenary(&mut engine)["sharesItemSet"], true);
    let (editing, _) = saved(&mut engine);
    call(&mut engine, "load_build_xml", json!({ "xml": editing }));
    assert_eq!(mercenary(&mut engine)["itemSet"]["id"], 2);
    assert_eq!(slot(&mercenary(&mut engine), "Ring 1")["itemName"], "Spare Loop, Iron Ring");
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);

    call(&mut engine, "select_item_set", json!({ "id": 1 }));
    call(&mut engine, "delete_item_set", json!({ "id": 2 }));
    let again = mercenary(&mut engine);
    assert_eq!(again["sharesItemSet"], false);
    assert_eq!(slot(&again, "Ring 1")["itemId"], 0);
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);
}

#[test]
fn opening_a_build_replaces_the_shared_default() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    call(&mut engine, "equip_item_raw", json!({ "slot": "Ring 1", "text": RING }));
    call(&mut engine, "add_mercenary", Value::Null);
    let shared = saved(&mut engine).0.replace("skillMinionItemSet=\"2\"", "skillMinionItemSet=\"1\"").replace("skillMinionItemSetCalcs=\"2\"", "skillMinionItemSetCalcs=\"1\"");
    assert!(shared.contains("skillMinionItemSet=\"1\""));
    call(&mut engine, "load_build_xml", json!({ "xml": shared, "unsaved": false }));
    let opened = mercenary(&mut engine);
    assert_eq!(opened["itemSet"]["id"], 2, "an unused Mercenary set is taken before a new one is made");
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);
    assert!(!saved(&mut engine).1);

    let unnamed = shared.replace("title=\"Mercenary\"", "title=\"Bossing\"");
    call(&mut engine, "load_build_xml", json!({ "xml": unnamed }));
    assert_eq!(slot(&mercenary(&mut engine), "Ring 1")["itemId"], 0);
    assert_eq!(set_titles(&mut engine), ["Default", "Bossing", "Mercenary"]);

    let other_open = unnamed.replace("activeItemSet=\"1\"", "activeItemSet=\"2\"");
    call(&mut engine, "load_build_xml", json!({ "xml": other_open }));
    let kept = mercenary(&mut engine);
    assert_eq!(kept["itemSet"]["id"], 1, "a first set the character does not wear may be the Mercenary's on purpose");
}

#[test]
fn an_unused_empty_set_goes_with_the_mercenary() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    let order = |engine: &mut Session| {
        let state = call(engine, "add_mercenary", Value::Null);
        state["sourceGroup"].clone()
    };
    let group = order(&mut engine);
    call(&mut engine, "remove_socket_group", json!({ "index": group }));
    assert_eq!(set_titles(&mut engine), ["Default"]);
    let none = mercenary(&mut engine);
    assert_eq!((&none["slots"], &none["itemSet"], &none["sharesItemSet"]), (&json!([]), &Value::Null, &json!(false)));

    let group = order(&mut engine);
    call(&mut engine, "set_mercenary_item", json!({ "slot": "Ring 1", "text": SPARE }));
    call(&mut engine, "remove_socket_group", json!({ "index": group }));
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);
    order(&mut engine);
    assert_eq!(slot(&mercenary(&mut engine), "Ring 1")["itemName"], "Spare Loop, Iron Ring");
    assert_eq!(set_titles(&mut engine), ["Default", "Mercenary"]);
}

#[test]
fn an_older_trees_loadout_keeps_answering_to_its_name() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    let (xml, _) = saved(&mut engine);
    call(&mut engine, "load_build_xml", json!({ "xml": xml.replace("treeVersion=\"3_30\"", "treeVersion=\"3_29\"") }));
    assert_eq!(call(&mut engine, "get_loadouts", Value::Null)["loadouts"], json!(["[3.29] Default"]));
    call(&mut engine, "add_mercenary", Value::Null);
    call(&mut engine, "select_loadout", json!({ "name": "[3.29] Default" }));
    assert!(engine.call("select_loadout", &json!({ "name": "[3.29] Other" })).is_err());
}

#[test]
fn the_squire_gives_an_item_back_while_its_set_is_open() {
    let Some(mut engine) = boot(Game::Poe2) else { return };
    let helmet = call(&mut engine, "craft_item", json!({ "type": "Helmet", "baseName": "Rusted Greathelm" }))["itemId"].clone();
    let held = |answer: Value| slot(&answer, "Helmet")["itemId"].clone();
    assert_eq!(held(call(&mut engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": helmet }))), helmet);
    let sets = call(&mut engine, "list_item_sets", json!({}))["itemSets"].clone();
    let own = sets.as_array().unwrap().iter().find(|set| set["title"].as_str().unwrap().starts_with("Squire")).unwrap().clone();
    call(&mut engine, "select_item_set", json!({ "id": own["id"] }));
    assert_eq!(held(call(&mut engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": 0 }))), json!(0));
    assert_eq!(held(call(&mut engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": helmet }))), helmet);
}

#[test]
fn shared_items_stay_between_builds() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    let added = call(&mut engine, "add_shared_item", json!({ "raw": RING }));
    assert_eq!((&added["items"][0]["name"], &added["items"][0]["index"]), (&json!("Worn Loop, Iron Ring"), &json!(1)));
    call(&mut engine, "new_build", json!({}));
    let worn = call(&mut engine, "equip_shared_item", json!({ "index": 1, "slotName": "Ring 2" }))["itemId"].clone();
    let slots = call(&mut engine, "list_slots", json!({}));
    assert_eq!(slot(&slots, "Ring 2")["itemId"], worn);
    call(&mut engine, "add_shared_item", json!({ "itemId": worn }));
    assert_eq!(call(&mut engine, "remove_shared_item", json!({ "index": 1 }))["items"].as_array().unwrap().len(), 1);
    assert!(engine.call("remove_shared_item", &json!({ "index": 2 })).is_err());
    assert!(engine.call("add_shared_item", &json!({ "raw": "Rarity: Rare\nNothing" })).is_err());
}

#[test]
fn a_mercenary_learns_skills_of_its_type() {
    let Some(mut engine) = boot(Game::Poe1) else { return };
    assert!(engine.call("set_mercenary", &json!({ "level": 80 })).is_err());
    call(&mut engine, "add_mercenary", json!({}));
    assert!(engine.call("add_mercenary_skill", &json!({ "gemId": "Spark" })).is_err(), "a type comes first");
    let chosen = call(&mut engine, "set_mercenary", json!({ "type": "Stormhand", "level": 80 }));
    assert_eq!((&chosen["type"], &chosen["level"], &chosen["effectiveLevel"]), (&json!("ElementalWitchLightning"), &json!(80.0), &json!(80)));
    let learnt = call(&mut engine, "add_mercenary_skill", json!({ "gemId": "Spark" }));
    let own = &learnt["groups"][0];
    assert_eq!((&own["gems"][0]["gemId"], &own["usable"]), (&json!("Mercenary/SparkMercenary"), &json!(true)));
    assert!(learnt["stats"]["TotalDPS"].as_f64().unwrap() > 0.0);
    assert!(engine.call("add_mercenary_skill", &json!({ "gemId": "SparkMercenary" })).is_err());

    let (group, support) = (own["index"].clone(), own["supportOptions"][0]["gemId"].clone());
    let helped = call(&mut engine, "add_mercenary_support", json!({ "group": group, "gemId": support }));
    assert_eq!(helped["groups"][0]["gems"][1]["gemId"], support);
    let alone = call(&mut engine, "remove_mercenary_support", json!({ "group": group, "gemIndex": 2 }));
    assert_eq!(alone["groups"][0]["gems"].as_array().unwrap().len(), 1);

    let other = chosen["types"].as_array().unwrap().last().unwrap()["id"].clone();
    let changed = call(&mut engine, "set_mercenary", json!({ "type": other }));
    assert_eq!(changed["groups"][0]["usable"], false);
    assert_eq!(changed["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(call(&mut engine, "set_mercenary_group", json!({ "group": group, "enabled": false }))["groups"][0]["enabled"], false);
    assert_eq!(call(&mut engine, "remove_mercenary_skill", json!({ "group": group }))["groups"], json!([]));
}
