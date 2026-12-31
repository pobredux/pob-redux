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

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-item-{game}-{}-{:?}", std::process::id(), std::thread::current().id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    engine.call("new_build", &json!({})).unwrap();
    Some((engine, user_dir))
}

fn a_ring_is_compared_with_both_worn_rings(game: &str) {
    let Some((engine, user_dir)) = boot(game) else { return };
    let ring = |name: &str, life: u32| format!("Rarity: RARE\n{name}\nIron Ring\nImplicits: 0\n+{life} to maximum Life");
    engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": ring("First", 10) })).unwrap();
    engine.call("equip_item_raw", &json!({ "slot": "Ring 2", "text": ring("Second", 20) })).unwrap();
    let headers = |params: Value| {
        let tooltip = engine.call("item_tooltip", &params).unwrap();
        let text: Vec<&str> = tooltip["lines"].as_array().unwrap().iter().filter_map(|l| l["text"].as_str()).collect();
        let text = text.join("\n");
        [text.contains("item in Ring 1 will"), text.contains("item in Ring 2 will")]
    };
    let raw = ring("Third", 90);
    assert_eq!(headers(json!({ "raw": raw })), [true, true], "{game}");
    assert_eq!(headers(json!({ "raw": raw, "slotName": "Ring 2" })), [false, true], "{game}");
    assert_eq!(headers(json!({ "raw": raw, "slotName": false, "statDifferences": false })), [false, false], "{game}");
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_ring_is_compared_with_both_worn_rings_in_poe2() {
    a_ring_is_compared_with_both_worn_rings("pob");
}

#[test]
fn a_ring_is_compared_with_both_worn_rings_in_poe1() {
    a_ring_is_compared_with_both_worn_rings("pob1");
}

#[test]
fn the_crafting_bench_lists_suffixes_after_a_long_run_of_prefixes() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    let raw = "Rarity: RARE\nTest\nVaal Axe\nCrafted: true\nItem Level: 86";
    let options = engine.call("item_modifier_options", &json!({ "raw": raw, "source": "MASTER" })).unwrap();
    let list = options["options"].as_array().unwrap();
    assert_eq!(options["total"], list.len());
    let suffix = list.iter().rev().find(|o| o["label"].as_str().unwrap().contains("(Suffix)")).expect("a bench suffix");
    let edit = json!({ "raw": raw, "operation": "add_modifier", "source": "MASTER", "modId": suffix["id"], "label": suffix["label"] });
    let crafted = engine.call("item_customize", &edit).unwrap();
    assert!(crafted["raw"].as_str().unwrap().contains("{crafted}"));
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn tattooed_runes_count_once_the_passive_is_allocated() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    engine.call("new_build", &json!({ "ascendancy": "Martial Artist", "level": 60 })).unwrap();
    let slots = || engine.call("body_runes", &Value::Null).unwrap()["slots"].as_array().unwrap().clone();
    let life = || engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.Life").unwrap().as_f64().unwrap();
    let rune = json!({ "slot": "Helmet Rune #1", "name": "Perfect Body Rune" });
    assert!(slots().is_empty());
    assert!(engine.call("set_body_rune", &rune).is_err());

    engine.call("alloc_node", &json!({ "id": 39552 })).unwrap();
    let names: Vec<_> = slots().iter().map(|slot| slot["slot"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["Helmet Rune #1", "Body Armour Rune #1", "Body Armour Rune #2", "Gloves Rune #1", "Boots Rune #1"]);

    let before = life();
    let tip = engine.call("body_rune_tooltip", &rune).unwrap().to_string();
    assert!(tip.contains("Adding this mod will give"), "{tip}");
    engine.call("set_body_rune", &rune).unwrap();
    assert!(life() > before);
    assert!(engine.call("set_body_rune", &json!({ "slot": "Helmet Rune #1", "name": "Not a rune" })).is_err());

    let xml = engine.call("save_build_xml", &Value::Null).unwrap();
    let xml = xml["xml"].as_str().unwrap();
    engine.call("load_build_xml", &json!({ "xml": xml, "name": "Reloaded" })).unwrap();
    assert_eq!(slots()[0]["rune"], "Perfect Body Rune");

    engine.call("set_body_rune", &json!({ "slot": "Helmet Rune #1", "name": "None" })).unwrap();
    assert_eq!(life(), before);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_has_no_tattooed_rune_sockets() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    assert_eq!(engine.call("body_runes", &Value::Null).unwrap()["slots"], json!([]));
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn essences_are_offered_on_every_base_type_they_work_on() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    let missing = engine
        .eval(
            "local out, seen = {}, {} \
             for _, base in pairs(data.itemBases) do if not base.hidden then seen[base.type] = seen[base.type] or base.name end end \
             for _, kind in ipairs({ 'Quarterstaff', 'Trap', 'Tower Shield', 'Crest Shield', 'Bow', 'Targe' }) do \
                 local item = new('Item'):Item('Rarity: RARE\\nTest\\n' .. seen[kind] .. '\\nItem Level: 82') \
                 local found = false \
                 for _, s in ipairs(__bridge._modifierSources(item) or {}) do found = found or s.id == 'ESSENCE' end \
                 if not found then out[#out + 1] = kind end \
             end return table.concat(out, ', ')",
        )
        .unwrap();
    assert_eq!(missing, "");
    let _ = std::fs::remove_dir_all(&user_dir);
}
