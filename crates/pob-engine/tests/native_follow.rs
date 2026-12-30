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
    let before = life(&ask("get_sidebar", Value::Null));
    ask("set_level", json!({ "level": 60 }));
    let after = life(&ask("get_sidebar", Value::Null));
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
