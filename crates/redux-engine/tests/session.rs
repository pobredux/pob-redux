use std::path::Path;

use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

const HELMET: &str = "Rarity: RARE\nTest Crown\nRusted Greathelm\nImplicits: 0\n+50 to maximum Life";

fn session(game: Game) -> Option<Session> {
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
