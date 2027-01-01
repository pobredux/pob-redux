use std::path::Path;

use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

const HELMET: &str = "Rarity: RARE\nTest Crown\nRusted Greathelm\nImplicits: 0\n+50 to maximum Life";

/// `REDUX_DATA` names a folder that `reduxctl data-write` made. Without it the tests read PoB's files.
fn session(game: Game) -> Option<Session> {
    if let Some(root) = std::env::var_os("REDUX_DATA") {
        return Some(Session::new(ReduxEngine::boot_from_data_files(game, &Path::new(&root).join(game.id())).unwrap()).unwrap());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(if game == Game::Poe2 { "pob" } else { "pob1" });
    root.join("Launch.lua").is_file().then(|| Session::new(ReduxEngine::boot_from_pob_root(game, &root).unwrap()).unwrap())
}

fn opened() -> Option<Session> {
    let mut session = session(Game::Poe2)?;
    let xml = format!(
        "<PathOfBuilding2><Build level=\"40\" className=\"Warrior\" ascendClassName=\"None\" targetVersion=\"0_1\" mainSocketGroup=\"1\"/>\
         <Tree activeSpec=\"1\"><Spec treeVersion=\"1_0\" classId=\"6\" ascendClassId=\"0\" nodes=\"\"/></Tree>\
         <Items activeItemSet=\"1\"><Item id=\"1\">{HELMET}</Item><ItemSet id=\"1\" title=\"Default\"><Slot name=\"Helmet\" itemId=\"1\"/></ItemSet></Items>\
         <Later kept=\"yes\"/></PathOfBuilding2>"
    );
    session.call("load_build_xml", &json!({ "xml": xml })).unwrap();
    Some(session)
}

#[test]
fn undo_and_redo_step_through_the_same_builds() {
    let Some(mut session) = opened() else { return };
    let start = session.saved_xml().unwrap();
    assert!(!session.is_unsaved());
    session.call("set_level", &json!({ "level": 55 })).unwrap();
    session.call("unequip_item", &json!({ "slot": "Helmet" })).unwrap();
    let end = session.saved_xml().unwrap();
    assert!(session.is_unsaved() && end != start);
    session.call("undo", &Value::Null).unwrap();
    session.call("undo", &Value::Null).unwrap();
    assert_eq!(session.saved_xml().unwrap(), start);
    session.call("redo", &Value::Null).unwrap();
    session.call("redo", &Value::Null).unwrap();
    assert_eq!(session.saved_xml().unwrap(), end);
}

#[test]
fn a_failed_edit_changes_nothing() {
    let Some(mut session) = opened() else { return };
    let (start, revision) = (session.saved_xml().unwrap(), session.revision());
    assert!(session.call("equip_item", &json!({ "slot": "Helmet", "itemId": 99 })).is_err());
    assert!(session.call("set_gem", &json!({ "groupIndex": 40, "gemIndex": 1 })).is_err());
    assert_eq!((session.saved_xml().unwrap(), session.revision()), (start, revision));
}

#[test]
fn a_section_the_engine_does_not_know_is_kept() {
    let Some(session) = opened() else { return };
    assert!(session.saved_xml().unwrap().contains("<Later kept=\"yes\"/>"));
}

#[test]
fn another_build_lends_its_items_and_skills() {
    let Some(mut session) = opened() else { return };
    let other = "<PathOfBuilding2><Build level=\"62\" className=\"Warrior\" targetVersion=\"0_1\" mainSocketGroup=\"1\"/>\
         <Skills activeSkillSet=\"1\"><SkillSet id=\"1\"><Skill enabled=\"true\"><Gem skillId=\"SparkPlayer\" gemId=\"Metadata/Items/Gem/SkillGemSpark\" nameSpec=\"Spark\" level=\"9\" enabled=\"true\"/></Skill></SkillSet></Skills>\
         <Items activeItemSet=\"1\"><Item id=\"1\">Rarity: RARE\nBattle: Gloves\nStocky Mitts\nImplicits: 0\n+20 to Strength</Item>\
         <ItemSet id=\"1\" title=\"Default\"><Slot name=\"Gloves\" itemId=\"1\"/></ItemSet></Items></PathOfBuilding2>";
    assert!(session.call("merge_build", &json!({ "xml": other })).is_err());
    session.call("merge_build", &json!({ "xml": other, "gear": true })).unwrap();
    let build = session.build();
    let slots = &build.active_item_set_ref().unwrap().slots;
    let gloves = &build.items[&slots["Gloves"]];
    assert_eq!((build.level, slots["Helmet"], gloves.id, gloves.base_name.as_str()), (62, 1, 2, "Stocky Mitts"));
    assert!(build.active_skill_set_ref().unwrap().groups.iter().any(|group| group.gems.iter().any(|gem| gem.name_spec == "Spark" && gem.level == 9)));
}

#[test]
fn a_tree_moves_to_another_version_and_keeps_the_old_one() {
    let Some(mut session) = opened() else { return };
    assert!(session.call("convert_tree", &json!({ "version": "9_9" })).is_err());
    session.call("convert_tree", &json!({ "version": "0_5" })).unwrap();
    let build = session.build();
    let versions: Vec<_> = build.specs.iter().map(|spec| spec.tree_version.as_deref().unwrap_or_default()).collect();
    assert_eq!((versions, build.active_spec), (vec!["1_0", "0_5"], 2));
    let trees = session.call("convert_tree", &json!({ "version": "0_1" })).unwrap();
    assert!(trees["specs"].as_array().unwrap().iter().all(|spec| spec["className"] == "Warrior"));
}

#[test]
fn a_pasted_item_is_worn_saved_and_undone() {
    let Some(mut session) = opened() else { return };
    let start = session.saved_xml().unwrap();
    let answer = session.call("equip_item_raw", &json!({ "text": "Rarity: RARE\nTest Mitts\nStocky Mitts\nImplicits: 0\n+20 to Strength" })).unwrap();
    assert_eq!((&answer["slot"], &answer["itemId"]), (&json!("Gloves"), &json!(2)));
    session.call("set_item_props", &json!({ "itemId": 2, "quality": 12 })).unwrap();
    let worn = session.saved_xml().unwrap();
    assert!(worn.contains("Test Mitts") && worn.contains("Quality: 12"));
    session.call("load_build_xml", &json!({ "xml": worn })).unwrap();
    assert_eq!(session.build().active_item_set_ref().unwrap().slots["Gloves"], 2);
    session.call("load_build_xml", &json!({ "xml": start })).unwrap();
    session.call("equip_item_raw", &json!({ "text": "Rarity: NORMAL\nStocky Mitts" })).unwrap();
    session.call("undo", &Value::Null).unwrap();
    assert_eq!(session.build().items.len(), 1);
    assert!(session.call("equip_item_raw", &json!({ "text": "no item at all" })).is_err());
}

#[test]
fn a_chosen_boss_stays_after_the_build_is_saved() {
    let Some(mut session) = opened() else { return };
    let bosses = session.call("list_bosses", &Value::Null).unwrap();
    let boss = bosses["bosses"][0]["id"].clone();
    session.call("set_enemy", &json!({ "monster": boss })).unwrap();
    let xml = session.saved_xml().unwrap();
    session.call("load_build_xml", &json!({ "xml": xml })).unwrap();
    assert_eq!(session.call("get_sidebar", &Value::Null).unwrap()["enemy"]["monster"]["id"], boss);
}

#[test]
fn the_damage_type_of_a_boss_skill_leaves_with_it() {
    let Some(mut session) = opened() else { return };
    let kind = |session: &Session| session.build().active_config_set_ref().unwrap().inputs.get("enemyDamageType").map(|own| format!("{own:?}"));
    session.call("set_config", &json!({ "var": "presetBossSkills", "value": "Shaper Beam" })).unwrap();
    assert_eq!(kind(&session), Some("String(\"DamageOverTime\")".to_string()));
    session.call("set_config", &json!({ "var": "presetBossSkills", "value": "None" })).unwrap();
    assert_eq!(kind(&session), Some("String(\"Average\")".to_string()));
    assert!(!session.saved_xml().unwrap().contains("enemyDamageType"));
}

#[test]
fn a_kept_build_comes_back_with_its_state() {
    let Some(mut session) = opened() else { return };
    let start = session.saved_xml().unwrap();
    session.call("checkpoint", &json!({ "label": "before" })).unwrap();
    session.call("unequip_item", &json!({ "slot": "Helmet" })).unwrap();
    assert_eq!(session.call("rollback", &Value::Null).unwrap()["restored"], "before");
    assert_eq!((session.build().active_item_set_ref().unwrap().slots["Helmet"], session.is_unsaved()), (1, false));
    session.call("open_for_tool", &json!({ "method": "new_build", "params": {} })).unwrap();
    session.call("rollback", &json!({ "label": "before" })).unwrap();
    assert_eq!(session.build().level, 40);
    session.call("load_build_xml", &json!({ "xml": start })).unwrap();
    assert!(session.call("rollback", &json!({ "label": "before" })).is_err());
}

#[test]
fn options_come_over_from_another_build() {
    let Some(mut session) = opened() else { return };
    let other = "<PathOfBuilding2><Build level=\"1\" className=\"Warrior\" targetVersion=\"0_1\"/>\
         <Config activeConfigSet=\"1\"><ConfigSet id=\"1\"><Input name=\"usePowerCharges\" boolean=\"true\"/></ConfigSet></Config></PathOfBuilding2>";
    let changes = session.call("copy_config", &json!({ "xml": other })).unwrap();
    assert_eq!(changes["changes"], json!([{ "var": "usePowerCharges", "label": "Do you use Power Charges?", "from": null, "to": true }]));
    assert_eq!(session.call("copy_config", &json!({ "xml": other })).unwrap()["changes"], json!([]));
    assert!(session.call("copy_config", &Value::Null).is_err());
}

#[test]
fn a_method_without_a_native_answer_says_so() {
    let Some(mut session) = opened() else { return };
    let error = session.call("no_such_method", &Value::Null).unwrap_err();
    assert_eq!(error.to_string(), "the native engine does not answer no_such_method yet");
}

#[test]
fn a_tattoo_takes_the_place_of_a_passive() {
    let Some(mut session) = session(Game::Poe1) else { return };
    session.call("new_build", &json!({ "class": "Marauder" })).unwrap();
    let nodes: Vec<u32> = session.engine().tree().nodes().iter().map(|node| node.id).collect();
    let options = |session: &mut Session, node: u32| session.call("node_tattoos", &json!({ "node": node })).ok().filter(|own| own["available"] == true);
    let (node, choices) = nodes.into_iter().find_map(|node| Some((node, options(&mut session, node)?))).unwrap();
    session.call("set_node_tattoo", &json!({ "node": node, "tattoo": choices["options"][0]["id"] })).unwrap();
    assert!(session.saved_xml().unwrap().contains(&format!("nodeId=\"{node}\"")));
    session.call("set_node_tattoo", &json!({ "node": node, "remove": true })).unwrap();
    assert!(!session.saved_xml().unwrap().contains(&format!("nodeId=\"{node}\"")));
}

#[test]
fn app_options_shape_the_next_new_build() {
    for game in [Game::Poe1, Game::Poe2] {
        let Some(mut session) = session(game) else { return };
        assert_eq!(session.call("get_app_options", &Value::Null).unwrap()["options"]["thousandsSeparator"], ",");
        assert!(session.call("set_app_options", &json!({ "defaultCharLevel": "90" })).is_err());
        let set = session.call("set_app_options", &json!({ "defaultCharLevel": 90, "defaultGemQuality": 20, "decimalSeparator": null })).unwrap();
        assert_eq!((&set["options"]["defaultCharLevel"], &set["options"]["decimalSeparator"]), (&json!(90.0), &json!(".")));
        assert_eq!(session.call("new_build", &json!({})).unwrap()["level"], 90);
        assert!(!session.is_unsaved());
        assert!(session.saved_xml().unwrap().contains("defaultGemQuality=\"20\""));
        assert_eq!(session.call("new_build", &json!({ "level": 5 })).unwrap()["level"], 5);
    }
}

#[test]
fn a_planner_file_comes_back_as_it_was_written() {
    let Some(mut session) = session(Game::Poe2) else { return };
    let nova = "Metadata/Items/Gems/SkillGemIceNova";
    let file = json!({
        "name": "Test build", "ascendancy": "Monk2", "author": "Tester",
        "passives": [{ "id": "unknown_passive" }],
        "skills": [{ "id": nova, "level_interval": [1, 40] }, { "id": "Metadata/Items/Gems/SkillGemSpark", "level_interval": [41, 100] }],
        "inventory_slots": [
            { "inventory_id": "Helm1", "additional_text": "<b>{Rusted Greathelm}\n+# to maximum Life\n#% to Fire Resistance" },
            { "inventory_id": "Ring1", "additional_text": "No such base" },
        ],
    });
    let answer = session.call("import_game_build", &json!({ "json": file.to_string() })).unwrap();
    assert_eq!((&answer["loadouts"], &answer["gearItems"], &answer["gearHints"]), (&json!(2), &json!(1), &json!(1)), "{answer}");
    assert_eq!(answer["missingPassives"], json!(["unknown_passive"]));
    assert_eq!(answer["info"]["ascendClassName"], "Invoker", "{answer}");
    let out = session.call("export_game_build", &json!({ "mode": "levelling" })).unwrap();
    let written: Value = serde_json::from_str(out["files"][0]["json"].as_str().unwrap()).unwrap();
    assert_eq!(written["ascendancy"], "Monk2");
    let skills: Vec<&Value> = written["skills"].as_array().unwrap().iter().collect();
    assert_eq!(skills[0], &json!({ "id": nova, "level_interval": skills[0]["level_interval"] }), "{written}");
    assert_eq!(skills.len(), 2);
    assert_eq!(written["inventory_slots"][0]["inventory_id"], "Helm1");
}

#[test]
fn a_planner_of_another_kind_is_refused() {
    let Some(mut session) = opened() else { return };
    let start = session.saved_xml().unwrap();
    assert!(session.call("import_game_build", &json!({ "json": "[1]" })).is_err());
    assert!(session.call("import_maxroll_planner", &json!({ "json": "{}" })).is_err());
    assert!(session.call("export_game_build", &json!({ "mode": "all" })).is_err());
    assert_eq!(session.saved_xml().unwrap(), start);
}

fn searched(session: &mut Session, place: Value) -> Value {
    session.call("trade_search_start", &place).unwrap();
    while session.call("trade_search_step", &json!({ "steps": 400 })).unwrap()["done"] != true {}
    let result = session.call("trade_search_result", &json!({})).unwrap();
    serde_json::from_str(result["query"].as_str().unwrap()).unwrap()
}

#[test]
fn a_trade_search_weighs_what_a_slot_and_a_jewel_can_give() {
    let Some(mut session) = opened() else { return };
    let weights = json!([{ "stat": "Life", "weightMult": 1 }]);
    let helmet = searched(&mut session, json!({ "slotName": "Helmet", "statWeights": weights }));
    let listed = helmet["query"]["stats"][0]["filters"].as_array().unwrap();
    assert!(listed.iter().any(|own| own["id"] == "explicit.stat_3299347043" && own["value"]["weight"].as_f64() > Some(0.0)), "{helmet}");
    session.call("alloc_node", &json!({ "id": 21984 })).unwrap();
    // No way on the tree leads to these passives, and they still count.
    let jewel = searched(&mut session, json!({ "special": "Megalomaniac", "statWeights": weights }));
    assert!(!jewel["query"]["stats"][0]["filters"].as_array().unwrap().is_empty(), "{jewel}");
}

#[test]
fn leagues_and_rates_come_from_the_page_reader_of_the_host() {
    let Some(mut session) = opened() else { return };
    assert!(session.call("trade_leagues", &json!({})).is_err());
    let rates = session.call("trade_rates", &json!({ "league": "Test" })).unwrap();
    assert!(rates["rates"].is_null() && rates["notice"].is_string(), "{rates}");
    session.set_fetch(Box::new(|_| Ok(json!({ "result": [{ "id": "Test", "realm": "poe2", "text": "Test league" }] }).to_string())));
    assert_eq!(session.call("trade_leagues", &json!({})).unwrap()["leagues"][0]["text"], "Test league");
}
