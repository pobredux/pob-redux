use std::path::PathBuf;

use pob_engine::hybrid::Hybrid;
use pob_engine::{Engine, EngineConfig, Game};
use serde_json::{json, Value};

fn root(var: &str, dir: &str) -> Option<PathBuf> {
    let path = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    path.join("Launch.lua").is_file().then_some(path)
}

fn life(sidebar: &Value) -> (f64, String, bool) {
    let row = sidebar["rows"].as_array().unwrap().iter().find(|row| row["stat"] == "Life").expect("a Life row");
    (row["value"].as_f64().unwrap(), row["rhs"].as_str().unwrap().into(), row["native"] == true)
}

/// A short budget stops the run at every batch it hands to the native engine.
fn proposes_the_same_gear(game: Game, pob_root: PathBuf) {
    let user_dir = std::env::temp_dir().join(format!("pob-redux-native-gear-{}", game.id()));
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(game, &pob_root);
    assert!(native.wait_ready());
    let pob = |method: &str, params: &Value| engine.call(method, params);
    let run = json!({ "slots": ["Helmet", "Gloves"], "maxEhpDrop": false });
    engine.call("new_build", &json!({ "name": "Native gear", "level": 60 })).unwrap();
    if game == Game::Poe1 {
        for (slot, base) in [("Helmet", "Iron Hat"), ("Gloves", "Iron Gauntlets")] {
            engine.call("equip_item_raw", &json!({ "slot": slot, "text": format!("Rarity: NORMAL\n{base}") })).unwrap();
        }
    }
    let mut expected = engine.call("optimise_gear", &run).unwrap();

    engine.call("gear_opt_start", &run).unwrap();
    loop {
        let step = native.call_strict("gear_opt_step", &json!({ "budgetMs": 1 }), pob).unwrap();
        assert!(step.get("request").is_none());
        if step["done"] == true {
            break;
        }
    }
    let mut result = engine.call("gear_opt_result", &Value::Null).unwrap();
    assert!(!expected["proposals"].as_array().unwrap().is_empty());
    (expected["ms"], result["ms"]) = (Value::Null, Value::Null);
    assert_eq!(result, expected);
}

fn follows_edits(game: Game, pob_root: PathBuf) {
    let user_dir = std::env::temp_dir().join(format!("pob-redux-native-follow-{}", game.id()));
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(game, &pob_root);
    assert!(native.wait_ready());
    let pob = |method: &str, params: &Value| engine.call(method, params);
    let ask = |method: &str, params: Value| native.call(method, &params, pob).unwrap();

    ask("new_build", json!({ "name": "Native follow", "level": 20 }));
    let native_sidebar = || native.call_strict("get_sidebar", &Value::Null, pob).unwrap();
    let before = life(&native_sidebar());
    ask("set_level", json!({ "level": 60 }));
    let after = life(&native_sidebar());
    assert_eq!(ask("get_sidebar", Value::Null)["rows"], engine.call("get_sidebar", &Value::Null).unwrap()["rows"]);
    let (value, text, _) = life(&engine.call("get_sidebar", &Value::Null).unwrap());
    assert!(before.2 && after.2 && after.0 > before.0, "{before:?} {after:?}");
    assert_eq!(after, (value, text, true));
}

#[test]
fn the_native_engine_follows_edits_and_optimises_gear_in_both_games() {
    for (game, var, dir) in [(Game::Poe2, "POB_ROOT", "pob"), (Game::Poe1, "POB1_ROOT", "pob1")] {
        match root(var, dir) {
            Some(path) => {
                follows_edits(game, path.clone());
                proposes_the_same_gear(game, path);
            }
            None => eprintln!("skipping {}: no vendored PoB", game.id()),
        }
    }
}

#[test]
fn a_charm_keeps_its_own_charge_gain() {
    let Some(pob_root) = root("POB_ROOT", "pob") else { return };
    let user_dir = std::env::temp_dir().join("pob-redux-native-charm");
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(Game::Poe2, &pob_root);
    assert!(native.wait_ready());
    let pob = |method: &str, params: &Value| engine.call(method, params);
    engine.call("new_build", &json!({ "name": "Native charm", "level": 60 })).unwrap();
    let belt = "Rarity: RARE\nTest Belt\nRawhide Belt\nImplicits: 0\nHas 1 Charm Slot";
    let charm = "Rarity: UNIQUE\nSanguis Heroum\nStaunching Charm\nImplicits: 0\nGains 0.18 Charges per Second";
    for (slot, text) in [("Belt", belt), ("Charm 1", charm)] {
        engine.call("equip_item_raw", &json!({ "slot": slot, "text": text })).unwrap();
    }
    let flasks = |tab: Value| tab["sections"].as_array().unwrap().iter().find(|s| s["id"] == "Flasks").expect("a Flasks section")["subSections"].clone();
    let expected = flasks(engine.call("calc_sections", &Value::Null).unwrap());
    let answer = flasks(native.call_strict("calc_sections", &Value::Null, pob).unwrap());
    let texts = |parts: &Value| -> Vec<Value> {
        let rows = parts.as_array().unwrap().iter().flat_map(|part| part["rows"].as_array().unwrap());
        rows.flat_map(|row| row["cells"].as_array().unwrap()).map(|cell| cell["text"].clone()).collect()
    };
    assert_eq!(texts(&answer), texts(&expected));
}

#[test]
fn a_weapon_swap_moves_the_skill_and_empties_the_off_hand_as_a_real_change_does() {
    let Some(pob_root) = root("POB_ROOT", "pob") else { return };
    let user_dir = std::env::temp_dir().join("pob-redux-native-weapon-sets");
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(Game::Poe2, &pob_root);
    assert!(native.wait_ready());
    let item = |base: &str, line: &str| format!("Rarity: RARE\nTest Item\n{base}\nImplicits: 0\n{line}");
    let bow = item("Crude Bow", "Adds 10 to 20 Physical Damage");
    let quarterstaff = item("Wrapped Quarterstaff", "+30 to maximum Life");
    let quiver = item("Broadhead Quiver", "+50 to maximum Life");
    engine.call("new_build", &json!({ "name": "Weapon sets", "level": 60 })).unwrap();
    for (slot, text) in [("Weapon 1", &bow), ("Weapon 2", &quiver), ("Weapon 1 Swap", &bow)] {
        engine.call("equip_item_raw", &json!({ "slot": slot, "text": text })).unwrap();
    }
    engine.call("add_socket_group", &json!({ "label": "Main" })).unwrap();
    let group = engine.eval("return #launch.main.modes.BUILD.skillsTab.socketGroupList").unwrap();
    engine.call("add_gem", &json!({ "groupIndex": group, "nameSpec": "Lightning Arrow" })).unwrap();
    engine.call("set_main_skill", &json!({ "index": group })).unwrap();

    let pob = |method: &str, params: &Value| engine.call(method, params);
    let swaps = json!({ "swaps": [{ "slot": "Weapon 1", "raw": quarterstaff }] });
    let answer = native.call_strict("item_outputs", &swaps, pob).unwrap();
    let shown = |stat: &str| answer["outputs"][0]["stats"]["player"][stat].as_f64().unwrap_or(0.0);
    let tooltip = native.call_strict("item_tooltip", &json!({ "raw": quarterstaff, "slotName": "Weapon 1" }), pob).unwrap().to_string();
    assert!(!tooltip.contains("-100.0%"), "{tooltip}");

    engine.call("equip_item_raw", &json!({ "slot": "Weapon 1", "text": quarterstaff })).unwrap();
    let real = |stat: &str| engine.eval(&format!("return launch.main.modes.BUILD.calcsTab.mainOutput.{stat}")).unwrap().as_f64().unwrap();
    for stat in ["TotalDPS", "CritChance", "Speed", "Life"] {
        assert!(real(stat) > 0.0 && (shown(stat) - real(stat)).abs() <= 1e-6 * real(stat), "{stat}: {} shown, {} real", shown(stat), real(stat));
    }
}

#[test]
fn gloves_that_make_room_for_a_shield_take_it_with_them() {
    let Some(pob_root) = root("POB_ROOT", "pob") else { return };
    let user_dir = std::env::temp_dir().join("pob-redux-native-giants-blood");
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let native = Hybrid::start(Game::Poe2, &pob_root);
    assert!(native.wait_ready());
    engine.call("new_build", &json!({ "name": "Giant's Blood", "level": 60 })).unwrap();
    for (slot, base, line) in [("Gloves", "Stocky Mitts", "Giant's Blood"), ("Weapon 1", "Felled Greatclub", "+10 to Strength"), ("Weapon 2", "Splintered Tower Shield", "+90 to maximum Life")] {
        let text = format!("Rarity: RARE\nTest Item\n{base}\nImplicits: 0\n{line}");
        engine.call("equip_item_raw", &json!({ "slot": slot, "text": text })).unwrap();
    }
    let off_hand = || engine.eval("local tab = launch.main.modes.BUILD.itemsTab tab:PopulateSlots() return tab.slots['Weapon 2'].selItemId").unwrap();
    assert_ne!(off_hand(), 0, "the gloves make room for the shield");
    let answer = native.call_strict("item_outputs", &json!({ "swaps": [{ "slot": "Gloves" }] }), |method, params| engine.call(method, params)).unwrap();
    engine.call("unequip_item", &json!({ "slot": "Gloves" })).unwrap();
    assert_eq!(off_hand(), 0);
    engine.call("unequip_item", &json!({ "slot": "Weapon 2" })).unwrap();
    let life = engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.Life").unwrap();
    assert_eq!(answer["outputs"][0]["stats"]["player"]["Life"].as_f64(), life.as_f64());
}
