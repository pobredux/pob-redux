use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn pob_root() -> Option<PathBuf> {
    if let Ok(root) = std::env::var("POB_ROOT") {
        return Some(PathBuf::from(root));
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");
    local.join("Launch.lua").is_file().then_some(local)
}

#[test]
fn items_report_only_the_slots_they_fit() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-slots-test-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");

    engine
        .call("equip_item_raw", &json!({ "text": "Rarity: NORMAL\nHunter Hood" }))
        .expect("add helmet");
    engine
        .call("equip_item_raw", &json!({ "text": "Rarity: NORMAL\nGlass Shank" }))
        .expect("add dagger");

    let result: Value = engine.call("get_items", &Value::Null).expect("get_items");
    let items = result["items"].as_array().expect("items array");
    let helmet = items.iter().find(|item| item["baseName"] == "Hunter Hood").expect("helmet");
    let dagger = items.iter().find(|item| item["baseName"] == "Glass Shank").expect("dagger");
    let helmet_slots = helmet["compatibleSlots"].as_array().expect("helmet slots");
    let dagger_slots = dagger["compatibleSlots"].as_array().expect("dagger slots");

    assert!(helmet_slots.contains(&json!("Helmet")));
    assert!(!helmet_slots.contains(&json!("Weapon 1")));
    assert!(dagger_slots.contains(&json!("Weapon 1")));
    assert!(!dagger_slots.contains(&json!("Helmet")));

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_gear_run_with_a_smaller_belt_keeps_the_charms() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-charms-test-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    engine.call("new_build", &json!({})).unwrap();
    let equip = |slot: &str, text: &str| engine.call("equip_item_raw", &json!({ "slot": slot, "text": text })).unwrap();
    let charms = || {
        engine
            .eval(
                "local t = launch.main.modes.BUILD.itemsTab; local n = 0; \
                 for i = 1, 6 do if t.slots['Charm ' .. i].selItemId ~= 0 then n = n + 1 end end; return n",
            )
            .unwrap()
    };
    equip("Belt", "Rarity: RARE\nWide Strap\nUtility Belt\nCharm Slots: 3\nImplicits: 1\nHas 3 Charm Slots\n+3 Charm Slots");
    for i in 1..=6 {
        equip(&format!("Charm {i}"), "Rarity: NORMAL\nThawing Charm");
    }
    assert_eq!(charms(), 6);
    let summary = engine.call("build_summary", &json!({})).unwrap();
    assert_eq!((&summary["charmLimit"], &summary["charmsEquipped"], &summary["emptyCharms"]), (&json!(6), &json!(6), &json!(0)));

    let run = json!({ "slots": ["Belt"], "bases": { "Belt": "Rawhide Belt" }, "range": 0, "maxEhpDrop": false });
    let result = engine.call("optimise_gear", &run).unwrap();
    assert_eq!(result["proposals"].as_array().unwrap().len(), 1, "{result}");
    assert_eq!(charms(), 6);

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn planner_files_place_charms_under_either_slot_name() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-trinket-test-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    for (id, first) in [("Trinket1", 2), ("Charm1", 0)] {
        let slot = |x: i32, text: &str| json!({ "inventory_id": id, "slot_x": first + x, "slot_y": 0, "additional_text": text });
        let file = json!({ "name": "charms", "passives": [], "skills": [], "inventory_slots": [slot(0, "Thawing Charm"), slot(1, "Ruby Charm")] });
        engine.call("new_build", &json!({})).unwrap();
        engine.call("import_game_build", &json!({ "json": file.to_string() })).unwrap();
        let charm = |n: i32| {
            engine
                .eval(&format!("local t = launch.main.modes.BUILD.itemsTab; local i = t.items[t.slots['Charm {n}'].selItemId]; return i and i.baseName"))
                .unwrap()
        };
        assert_eq!((charm(1), charm(2)), (json!("Thawing Charm"), json!("Ruby Charm")), "{id}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn the_third_ring_slot_reaches_planner_files_and_the_optimiser() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-ring-test-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    let ring = || {
        engine
            .eval("local t = launch.main.modes.BUILD.itemsTab; local i = t.items[t.slots['Ring 3'].selItemId]; return i and i.baseName")
            .unwrap()
    };
    let planner_slots = |file: &str| -> Vec<Value> {
        let file: Value = serde_json::from_str(file).unwrap();
        file["inventory_slots"].as_array().into_iter().flatten().map(|s| s["inventory_id"].clone()).collect()
    };
    let export = || engine.call("export_game_build", &json!({})).unwrap()["files"][0]["json"].as_str().unwrap().to_owned();
    let optimise = |slots: Value| engine.call("optimise_gear", &json!({ "slots": slots, "itemLevel": 60, "maxEhpDrop": false })).unwrap();

    engine.call("new_build", &json!({ "ascendancy": "Ritualist", "level": 60 })).unwrap();
    let node = engine
        .eval("for id, n in pairs(launch.main.modes.BUILD.spec.nodes) do if n.dn == 'Unfurled Finger' then return id end end")
        .unwrap();
    engine.call("alloc_node", &json!({ "id": node })).unwrap();
    engine.call("equip_item_raw", &json!({ "slot": "Ring 3", "text": "Rarity: NORMAL\nRuby Ring" })).unwrap();
    assert_eq!(ring(), json!("Ruby Ring"));

    let file = export();
    assert!(planner_slots(&file).contains(&json!("Ring3")), "{file}");
    let result = optimise(json!([]));
    let slots: Vec<&Value> = result["proposals"].as_array().unwrap().iter().map(|p| &p["slot"]).collect();
    assert!(slots.contains(&&json!("Ring 3")), "{result}");

    engine.call("new_build", &json!({})).unwrap();
    engine.call("import_game_build", &json!({ "json": file })).unwrap();
    assert_eq!(ring(), json!("Ruby Ring"));

    engine.call("dealloc_node", &json!({ "id": node })).unwrap();
    assert!(!planner_slots(&export()).contains(&json!("Ring3")));
    let result = optimise(json!(["Ring 3"]));
    assert!(result["proposals"].as_array().unwrap().is_empty(), "{result}");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn planner_gear_gets_its_rarity_from_the_listed_mods() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-rarity-test-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    for (mods, rarity) in [
        ("", "MAGIC"),
        ("\n+100 to maximum Life", "MAGIC"),
        ("\n+100 to maximum Life\n+31% to Fire Resistance", "MAGIC"),
        ("\n+31% to Cold Resistance\n+31% to Fire Resistance", "RARE"),
        ("\n+100 to maximum Life\n+31% to Fire Resistance\n+26% to Lightning Resistance", "RARE"),
        ("\n+# to maximum Life", "RARE"),
    ] {
        let slot = json!({ "inventory_id": "Ring1", "slot_x": 0, "slot_y": 0, "additional_text": format!("Sapphire Ring{mods}") });
        let file = json!({ "name": "rarity", "passives": [], "skills": [], "inventory_slots": [slot] });
        engine.call("new_build", &json!({})).unwrap();
        engine.call("import_game_build", &json!({ "json": file.to_string() })).unwrap();
        let got = engine.eval("local t = launch.main.modes.BUILD.itemsTab; return t.items[t.slots['Ring 1'].selItemId].rarity").unwrap();
        assert_eq!(got, json!(rarity), "{mods}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}
