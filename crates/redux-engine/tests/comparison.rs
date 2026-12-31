use std::path::Path;

use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

const SWORD: &str = "Rarity: RARE\nTest Edge\nCorroded Longsword\nImplicits: 0\nAdds 5 to 9 Physical Damage";
const MAUL: &str = "Rarity: RARE\nTest Maul\nFelled Greatclub\nImplicits: 0\nAdds 9 to 20 Physical Damage";
const SHIELD: &str = "Rarity: RARE\nTest Wall\nSplintered Tower Shield\nImplicits: 0\n+30 to maximum Life";

fn build(level: u32, items: &[(&str, &str)]) -> String {
    let texts: String = items.iter().zip(1..).map(|((_, text), id)| format!("<Item id=\"{id}\">{}</Item>", text)).collect();
    let slots: String = items.iter().zip(1..).map(|((slot, _), id)| format!("<Slot name=\"{slot}\" itemId=\"{id}\"/>")).collect();
    format!(
        "<PathOfBuilding2><Build level=\"{level}\" className=\"Warrior\" ascendClassName=\"None\" targetVersion=\"0_1\" mainSocketGroup=\"1\"/>\
         <Tree activeSpec=\"1\"><Spec treeVersion=\"1_0\" classId=\"6\" ascendClassId=\"0\" nodes=\"\"/></Tree>\
         <Items activeItemSet=\"1\">{texts}<ItemSet id=\"1\" title=\"Default\">{slots}</ItemSet></Items></PathOfBuilding2>"
    )
}

/// As in `session.rs`: `REDUX_DATA` names a data folder, and without it the tests read PoB's files.
fn opened(xml: &str) -> Option<Session> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");
    let engine = match std::env::var_os("REDUX_DATA") {
        Some(data) => ReduxEngine::boot_from_data_files(Game::Poe2, &Path::new(&data).join("poe2")).unwrap(),
        None if root.join("Launch.lua").is_file() => ReduxEngine::boot_from_pob_root(Game::Poe2, &root).unwrap(),
        None => return None,
    };
    let mut session = Session::new(engine).unwrap();
    session.call("load_build_xml", &json!({ "xml": xml })).unwrap();
    Some(session)
}

fn worn(session: &Session, slot: &str) -> Option<String> {
    let build = session.build();
    let id = *build.active_item_set_ref()?.slots.get(slot)?;
    build.items.get(&id).map(|item| item.base_name.clone())
}

#[test]
fn copying_a_two_handed_weapon_takes_the_off_hand_out() {
    let Some(mut session) = opened(&build(40, &[("Weapon 1", SWORD), ("Weapon 2", SHIELD)])) else { return };
    session.call("compare_add", &json!({ "xml": build(40, &[("Weapon 1", MAUL)]), "label": "Other" })).unwrap();
    session.call("compare_copy_item", &json!({ "slot": "Weapon 1", "equip": true })).unwrap();
    assert_eq!((worn(&session, "Weapon 1").as_deref(), worn(&session, "Weapon 2")), (Some("Felled Greatclub"), None));
}

#[test]
fn a_report_changes_neither_build() {
    let Some(mut session) = opened(&build(40, &[("Weapon 1", SWORD)])) else { return };
    session.call("compare_add", &json!({ "xml": build(62, &[("Weapon 1", MAUL)]), "label": "Other" })).unwrap();
    let before = (session.saved_xml().unwrap(), session.call("compare_list", &Value::Null).unwrap());
    let first = session.call("compare_report", &Value::Null).unwrap();
    assert_eq!(session.call("compare_report", &Value::Null).unwrap(), first);
    assert_eq!((session.saved_xml().unwrap(), session.call("compare_list", &Value::Null).unwrap()), before);
}

#[test]
fn a_removed_comparison_build_is_gone() {
    let Some(mut session) = opened(&build(40, &[])) else { return };
    assert!(session.call("compare_summary", &Value::Null).is_err());
    session.call("compare_add", &json!({ "xml": build(62, &[]), "label": "Other" })).unwrap();
    session.call("compare_summary", &Value::Null).unwrap();
    session.call("compare_clear", &Value::Null).unwrap();
    assert!(session.call("compare_summary", &Value::Null).is_err());
}

#[test]
fn a_cell_of_the_calcs_tab_explains_its_number() {
    let Some(mut session) = opened(&build(40, &[("Weapon 1", SWORD), ("Weapon 2", SHIELD)])) else { return };
    let explained = session.call("stat_breakdown", &json!({ "stat": "Life" })).unwrap();
    let rows: Vec<&Value> = explained["sections"].as_array().unwrap().iter().filter_map(|own| own["rows"].as_array()).flatten().collect();
    assert!(rows.iter().any(|row| row["source"] == "Item" && row["sourceName"].as_str().is_some_and(|name| name.contains("Test Wall"))), "{explained}");
}

#[test]
fn a_ranked_stat_the_app_does_not_list_has_no_value() {
    let Some(mut session) = opened(&build(40, &[])) else { return };
    let answer = session.call("power_stat_values", &json!({ "stats": ["Life", "NoSuchStat"] })).unwrap();
    assert!(answer["values"]["Life"].as_f64().unwrap() > 0.0);
    assert!(answer["values"]["NoSuchStat"].is_null());
}
