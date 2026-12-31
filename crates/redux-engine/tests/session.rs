use std::path::Path;

use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

const HELMET: &str = "Rarity: RARE\nTest Crown\nRusted Greathelm\nImplicits: 0\n+50 to maximum Life";

/// `REDUX_DATA` names a folder that `reduxctl data-write` made. Without it the tests read PoB's files.
fn session(game: Game) -> Option<Session> {
    if let Some(root) = std::env::var_os("REDUX_DATA") {
        return Some(Session::new(ReduxEngine::boot_from_data_files(game, Path::new(&root)).unwrap()).unwrap());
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
