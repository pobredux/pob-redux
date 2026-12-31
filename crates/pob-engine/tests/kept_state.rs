use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(dir: &str, test: &str) -> Option<(Engine, PathBuf)> {
    let env = if dir == "pob" { "POB_ROOT" } else { "POB_REDUX_POB1_ROOT" };
    let root = std::env::var_os(env)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {dir}: run pob-sync or set {env}");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-kept-{test}-{dir}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({})).unwrap();
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

const ONE_STEP: &str = "local main = launch.main or main; local spec = main.modes.BUILD.spec
    for id, node in pairs(spec.nodes) do if not node.alloc and node.type == 'Normal' and node.path and #node.path == 1 then return id end end";

fn is_taken(engine: &Engine, id: &Value) -> bool {
    engine.eval(&format!("return (launch.main or main).modes.BUILD.spec.nodes[{id}].alloc == true")).unwrap() == json!(true)
}

#[test]
fn a_picked_boss_survives_a_save() {
    let Some((engine, user_dir)) = boot("pob", "boss") else { return };
    let bosses = call(&engine, "list_bosses", json!({}))["bosses"].as_array().unwrap().clone();
    assert!(!bosses.is_empty());
    let same = |a: &Value, b: &Value| ["level", "armour", "evasion", "fire", "cold", "lightning", "chaos"].iter().all(|key| a[key] == b[key]);
    for boss in &bosses {
        let set = call(&engine, "set_enemy", json!({ "monster": boss["id"] }));
        let xml = call(&engine, "save_build_xml", json!({}));
        let xml = xml.get("xml").unwrap_or(&xml).clone();
        call(&engine, "load_build_xml", json!({ "xml": xml }));
        let kept = call(&engine, "get_sidebar", json!({}))["enemy"]["monster"].clone();
        let twin = bosses.iter().find(|own| own["id"] == kept["id"]);
        assert!(kept["id"] == set["monster"]["id"] && twin.is_some_and(|twin| same(twin, boss)), "{}: {kept}", boss["name"]);
    }
    call(&engine, "set_enemy", json!({ "boss": "None" }));
    assert!(call(&engine, "get_sidebar", json!({}))["enemy"]["monster"].is_null());
    call(&engine, "new_build", json!({}));
    assert!(call(&engine, "get_sidebar", json!({}))["enemy"]["monster"].is_null());
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn ignored_findings_and_overview_stats_stay_with_their_build() {
    for dir in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(dir, "finding") else { continue };
        let saved = || call(&engine, "save_build_xml", json!({})).to_string();
        call(&engine, "ignore_finding", json!({ "id": "res.elemental", "severity": "high" }));
        call(&engine, "set_overview_stats", json!({ "columns": { "offence": ["AverageDamage"] } }));
        let xml = call(&engine, "save_build_xml", json!({}));
        let xml = xml.get("xml").unwrap_or(&xml).clone();
        assert!(saved().contains("res.elemental") && saved().contains("<OverviewStats"), "{dir}");
        call(&engine, "new_build", json!({}));
        call(&engine, "get_overview_stats", json!({}));
        assert!(!saved().contains("res.elemental") && !saved().contains("<OverviewStats"), "{dir}");
        call(&engine, "load_build_xml", json!({ "xml": xml }));
        call(&engine, "sanity_check", json!({}));
        assert!(saved().contains("res.elemental"), "{dir}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

#[test]
fn a_tree_link_gives_every_passive_its_path() {
    for dir in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(dir, "link") else { continue };
        for _ in 0..12 {
            let next = engine.eval(ONE_STEP).unwrap();
            call(&engine, "alloc_node", json!({ "id": next }));
        }
        let url = call(&engine, "export_tree_url", json!({}))["url"].clone();
        call(&engine, "reset_tree", json!({}));
        call(&engine, "import_tree_url", json!({ "url": url }));
        let wrong = engine
            .eval(
                "local spec = (launch.main or main).modes.BUILD.spec
                local before, wrong = {}, 0
                for id, node in pairs(spec.nodes) do before[id] = node.path and #node.path or -1 end
                spec:BuildAllDependsAndPaths()
                for id, node in pairs(spec.nodes) do if before[id] ~= (node.path and #node.path or -1) then wrong = wrong + 1 end end
                return wrong",
            )
            .unwrap();
        assert_eq!(wrong, json!(0), "{dir}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

#[test]
fn the_first_edit_on_a_copied_or_new_tree_can_be_undone() {
    for dir in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(dir, "undo") else { continue };
        for add in ["copy_spec", "create_spec"] {
            call(&engine, add, json!({}));
            let id = engine.eval(ONE_STEP).unwrap();
            call(&engine, "alloc_node", json!({ "id": id }));
            assert!(is_taken(&engine, &id), "{dir} {add}");
            call(&engine, "tree_undo", json!({}));
            assert!(!is_taken(&engine, &id), "{dir} {add}");
        }
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

#[test]
fn a_two_handed_weapon_takes_the_off_hand_out() {
    for (dir, club, shield, bow) in [("pob", "Wooden Club", "Splintered Tower Shield", "Crude Bow"), ("pob1", "Driftwood Club", "Splintered Tower Shield", "Crude Bow")] {
        let Some((engine, user_dir)) = boot(dir, "off-hand") else { continue };
        let equip = |slot: &str, base: &str| call(&engine, "equip_item_raw", json!({ "slot": slot, "text": format!("Rarity: NORMAL\n{base}") }))["itemId"].clone();
        let worn = || engine.eval("return (launch.main or main).modes.BUILD.itemsTab.slots['Weapon 2'].selItemId").unwrap();
        equip("Weapon 1", club);
        let shield = equip("Weapon 2", shield);
        assert_eq!(worn(), shield, "{dir}");
        let bow = equip("Weapon 1", bow);
        assert_eq!(worn(), json!(0), "{dir}");
        call(&engine, "unequip_item", json!({ "slot": "Weapon 1" }));
        call(&engine, "equip_item", json!({ "slot": "Weapon 2", "itemId": shield }));
        assert_eq!(worn(), shield, "{dir}");
        call(&engine, "equip_item", json!({ "slot": "Weapon 1", "itemId": bow }));
        assert_eq!(worn(), json!(0), "{dir}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

#[test]
fn the_squire_gives_an_item_back_while_its_set_is_open() {
    let Some((engine, user_dir)) = boot("pob", "squire") else { return };
    let helmet = call(&engine, "craft_item", json!({ "type": "Helmet", "baseName": "Rusted Greathelm" }))["itemId"].clone();
    let held = |answer: Value| answer["slots"].as_array().unwrap().iter().find(|slot| slot["slot"] == "Helmet").unwrap()["itemId"].clone();
    assert_eq!(held(call(&engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": helmet }))), helmet);
    let sets = call(&engine, "list_item_sets", json!({}))["itemSets"].clone();
    let own = sets.as_array().unwrap().iter().find(|set| set["title"].as_str().unwrap().starts_with("Squire")).unwrap();
    call(&engine, "select_item_set", json!({ "id": own["id"] }));
    assert_eq!(held(call(&engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": 0 }))), json!(0));
    assert_eq!(held(call(&engine, "set_squire_item", json!({ "slot": "Helmet", "itemId": helmet }))), helmet);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_jewel_added_without_a_slot_only_goes_into_a_socket_the_tree_has() {
    for (dir, jewel) in [("pob", "Ruby"), ("pob1", "Crimson Jewel")] {
        let Some((engine, user_dir)) = boot(dir, "socket") else { continue };
        let worn = || {
            engine
                .eval(
                    "local tab, n = (launch.main or main).modes.BUILD.itemsTab, 0
                    for _, slot in pairs(tab.slots) do if slot.nodeId and (slot.selItemId or 0) ~= 0 then n = n + 1 end end
                    return n",
                )
                .unwrap()
        };
        let text = format!("Rarity: NORMAL\n{jewel}");
        let refused = engine.call("equip_item_raw", &json!({ "text": text })).unwrap_err().to_string();
        assert!(refused.contains("allocate a jewel socket first"), "{dir}: {refused}");
        assert_eq!(call(&engine, "get_items", json!({}))["items"].as_array().map(Vec::len), Some(0), "{dir}");
        call(&engine, "craft_item", json!({ "type": "Jewel", "baseName": jewel, "equip": true }));
        assert_eq!(worn(), json!(0), "{dir}");

        let socket = engine
            .eval(
                "local build = (launch.main or main).modes.BUILD
                local best
                for id in pairs(build.itemsTab.sockets) do
                    local node = build.spec.nodes[id]
                    if node and node.path and not node.expansionJewel and #node.path > 0 and (not best or #node.path < #best.path) then best = node end
                end
                return best.id",
            )
            .unwrap();
        call(&engine, "alloc_node", json!({ "id": socket }));
        let slot = call(&engine, "equip_item_raw", json!({ "text": text }))["slot"].clone();
        assert_eq!(slot, json!(format!("Jewel {socket}")), "{dir}");
        assert_eq!(worn(), json!(1), "{dir}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}

#[test]
fn a_levelling_path_brought_back_by_undo_is_saved() {
    for dir in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(dir, "path") else { continue };
        let xml = || {
            let answer = call(&engine, "save_build_xml", json!({}));
            answer.get("xml").unwrap_or(&answer).as_str().unwrap().to_string()
        };
        call(&engine, "start_levelling_path", json!({}));
        let id = engine
            .eval(
                "for id, node in pairs((launch.main or main).modes.BUILD.spec.nodes) do
                    if not node.alloc and not node.ascendancyName and node.type == 'Notable' and node.path and #node.path == 5 then return id end
                end",
            )
            .unwrap();
        call(&engine, "alloc_node", json!({ "id": id }));
        assert!(xml().contains("<LevellingPath"), "{dir}");
        call(&engine, "delete_levelling_path", json!({}));
        assert!(!xml().contains("<LevellingPath"), "{dir}");
        call(&engine, "tree_undo", json!({}));
        let kept = xml();
        assert!(kept.contains("<LevellingPath"), "{dir}");
        call(&engine, "tree_redo", json!({}));
        assert!(!xml().contains("<LevellingPath"), "{dir}");
        call(&engine, "load_build_xml", json!({ "xml": kept }));
        let steps = call(&engine, "get_levelling_path", json!({}))["path"]["steps"].clone();
        assert_eq!(steps.as_array().map(Vec::len), Some(5), "{dir}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
