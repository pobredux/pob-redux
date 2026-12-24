use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn a_planner_opens_with_its_tree_gear_and_stages() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-maxroll-planner-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    engine.call("new_build", &json!({ "class": "Monk" })).unwrap();
    let path = engine
        .eval(
            "local spec = launch.main.modes.BUILD.spec; \
             local id; for cid, c in pairs(spec.tree.classes) do if c.name == 'Monk' then id = c.startNodeId end end; \
             local start = spec.nodes[id]; local parent, queue = { [start.id] = 0 }, { start }; \
             while #queue > 0 do local node = table.remove(queue, 1); \
             for _, other in ipairs(node.linked) do if not parent[other.id] and not other.ascendancyName and other.type ~= 'ClassStart' then \
             parent[other.id] = node.id; \
             if other.isAttribute then local out, at = {}, other.id; while at ~= start.id do table.insert(out, 1, at); at = parent[at] end; return out end; \
             queue[#queue + 1] = other end end end",
        )
        .unwrap();
    let path: Vec<u64> = path.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let (attribute, before) = path.split_last().unwrap();

    let mut history = vec![json!(path[0]), json!({ "remove": [path[0]] }), json!({ "add": before })];
    history.push(json!({ "id": attribute, "set": 0 }));
    let planner = json!({
        "profiles": [{
            "name": "Campaign", "class": "DexIntFourb", "level": 100,
            "passives": { "variants": [{ "name": "Tree", "history": history, "jewels": {}, "attributes": { attribute.to_string(): 2 } }] },
            "skills": { "steps": [
                { "name": "Act 1", "gemOrder": ["Metadata/Items/Gems/SkillGemIceNova"], "skills": [{ "gems": [{ "id": "Metadata/Items/Gems/SkillGemIceNova", "level": 20 }] }] },
                { "name": "Act 2", "buildMetadata": { "minLevel": 16 }, "skills": [{ "gems": [{ "id": "Metadata/Items/Gems/SkillGemIceNova", "level": 20 }] }] },
                { "name": "Blank", "skills": [] }
            ] },
            "equipment": { "variants": [{ "name": "Gear", "items": { "Ring": 1, "Helm": 2 } }, { "name": "Blank", "items": {} }] }
        }],
        "items": {
            "1": { "base": "Metadata/Items/Rings/FourRing6", "rarity": "rare", "ilvl": 74, "quality": 0, "flags": 1, "name": "Grim Coil", "sockets": [],
                   "stats": { "rune": {} }, "mods": { "explicit": { "Dexterity7": { "additional_dexterity": 30 } } } },
            "2": { "base": "Metadata/Items/Armours/Helmets/FourHelmetDexInt1", "rarity": "normal", "ilvl": 10, "quality": 0, "flags": 0,
                   "sockets": [null, "Metadata/Items/SoulCores/RuneEnhancePerfect"],
                   "stats": { "rune": { "local_armour_and_evasion_and_energy_shield_+%": 20 } }, "mods": {} }
        }
    });
    let result = engine.call("import_maxroll_planner", &json!({ "json": planner.to_string(), "name": "Test", "link": "https://example.com" })).unwrap();
    assert_eq!(result["loadouts"], 2, "{result}");
    assert_eq!(result["allocated"], path.len(), "{result}");
    assert_eq!(result["gearItems"], 2, "{result}");
    assert_eq!(result["info"]["className"], "Monk", "{result}");

    let read = |lua: &str| engine.eval(&format!("local b = launch.main.modes.BUILD; {lua}")).unwrap();
    assert_eq!(read(&format!("return b.spec.hashOverrides[{attribute}].dn")), "Intelligence");
    assert_eq!(read("return b.treeTab.specList[2].title"), "Act 2");
    let ring = read("return b.itemsTab.items[b.itemsTab.slots['Ring 1'].selItemId].raw");
    assert!(ring.as_str().unwrap().contains("to Dexterity") && ring.as_str().unwrap().contains("Corrupted"), "{ring}");
    let helmet = read("return b.itemsTab.items[b.itemsTab.slots.Helmet.selItemId].raw");
    assert!(helmet.as_str().unwrap().contains("Rune: Perfect Iron Rune"), "{helmet}");

    let levelling = || engine.call("get_levelling_path", &json!({})).unwrap()["path"].clone();
    let steps = levelling()["steps"].clone();
    let taken: Vec<(u64, bool)> = steps.as_array().unwrap().iter().map(|s| (s["id"].as_u64().unwrap(), s["remove"] == true)).collect();
    let mut expected = vec![(path[0], false), (path[0], true)];
    expected.extend(path.iter().map(|id| (*id, false)));
    assert_eq!(taken, expected, "{steps}");
    assert_eq!(steps[0]["level"], 2);
    assert_eq!(steps[taken.len() - 1]["level"], path.len() + 1);

    engine.call("select_loadout", &json!({ "name": "Act 1" })).unwrap();
    let own_groups = || -> Vec<(usize, Option<u64>)> {
        let skills = engine.call("get_skills", &json!({})).unwrap();
        let groups = skills["socketGroups"].as_array().unwrap().iter().enumerate();
        groups.filter(|(_, g)| g["source"].is_null()).map(|(i, g)| (i + 1, g["gems"][0]["pickup"].as_u64())).collect()
    };
    let first = own_groups()[0];
    assert_eq!(first.1, Some(1));
    let (first, second) = (first.0, engine.call("add_socket_group", &json!({ "label": "Second" })).unwrap()["groupIndex"].clone());
    engine.call("add_gem", &json!({ "groupIndex": second, "gemId": "Metadata/Items/Gems/SkillGemIceNova" })).unwrap();
    let order = json!([{ "group": second, "gem": 1 }, { "group": first, "gem": 1 }]);
    engine.call("set_gem_order", &json!({ "order": order })).unwrap();
    let places = || {
        let own = own_groups();
        [own[0].1, own[1].1]
    };
    assert_eq!(places(), [Some(2), Some(1)]);
    engine.call("move_socket_group", &json!({ "from": second, "to": first })).unwrap();
    assert_eq!(places(), [Some(1), Some(2)]);
    engine.call("copy_spec", &json!({})).unwrap();
    assert_eq!(levelling()["steps"], steps);
    let xml = engine.call("save_build_xml", &json!({})).unwrap()["xml"].clone();
    assert!(xml.as_str().unwrap().contains("<LevellingPath"), "{xml}");
    engine.call("load_build_xml", &json!({ "xml": xml, "name": "Again" })).unwrap();
    assert_eq!(levelling()["steps"], steps);

    assert_eq!(places(), [Some(1), Some(2)]);
    engine.call("copy_skill_set", &json!({ "id": 1, "title": "Copy" })).unwrap();
    engine.call("set_gem_order", &json!({ "order": [] })).unwrap();
    assert_eq!(places(), [None, None]);
    engine.call("tree_click", &json!({ "id": attribute })).unwrap();
    assert_eq!(levelling()["steps"].as_array().unwrap().len(), taken.len() - 1);
    engine.call("tree_undo", &json!({})).unwrap();
    assert_eq!(levelling()["steps"], steps);
    engine.call("new_build", &json!({ "class": "Monk" })).unwrap();
    assert!(levelling().is_null());
    assert!(!engine.call("save_build_xml", &json!({})).unwrap()["xml"].as_str().unwrap().contains("LevellingPath"));

    let ids = || -> Vec<(u64, bool)> {
        levelling()["steps"].as_array().unwrap().iter().map(|s| (s["id"].as_u64().unwrap(), s["remove"] == true)).collect()
    };
    let taken = |list: &[u64]| -> Vec<(u64, bool)> { list.iter().map(|id| (*id, false)).collect() };
    engine.call("start_levelling_path", &json!({})).unwrap();
    assert!(ids().is_empty());
    let last = path[path.len() - 1];
    engine.call("tree_click", &json!({ "id": last, "attribute": 1 })).unwrap();
    assert_eq!(ids(), taken(&path));
    engine.call("record_path_refunds", &json!({ "on": true })).unwrap();
    engine.call("tree_click", &json!({ "id": last })).unwrap();
    let mut refunded = taken(&path);
    refunded.push((last, true));
    assert_eq!(ids(), refunded);
    engine.call("tree_undo", &json!({})).unwrap();
    assert_eq!(ids(), taken(&path));
    engine.call("record_path_refunds", &json!({ "on": false })).unwrap();

    let branch = engine
        .eval(
            "local spec = launch.main.modes.BUILD.spec; local best; \
             for id in pairs(spec.allocNodes) do for _, o in ipairs(spec.nodes[id].linked) do \
             if not o.alloc and o.type == 'Normal' and not o.isAttribute and o.path and #o.path == 1 and (not best or o.id < best) then best = o.id end end end; return best",
        )
        .unwrap()
        .as_u64()
        .unwrap();
    engine.call("tree_click", &json!({ "id": branch })).unwrap();
    assert_eq!(ids().last(), Some(&(branch, false)));
    let moved = engine.call("path_take_next", &json!({ "id": branch, "after": 0 })).unwrap();
    let after = moved["after"].as_u64().unwrap() as usize;
    assert_eq!(ids()[after - 1], (branch, false));
    assert_eq!(ids().len(), path.len() + 1);
    engine.call("tree_undo", &json!({})).unwrap();
    assert_eq!(ids().last(), Some(&(branch, false)));

    engine
        .eval(
            "local B, spec = __bridge, launch.main.modes.BUILD.spec; local far; \
             for _, n in pairs(spec.nodes) do if n.type == 'Notable' and not n.ascendancyName and n.path and #n.path > 12 and #n.path < 20 and (not far or n.id < far) then far = n.id end end \
             B.tree_click({ id = far, attribute = 1 }); B.record_path_refunds({ on = true }); B.tree_click({ id = far }); B.record_path_refunds({ on = false }); return far",
        )
        .unwrap();
    let steps = levelling()["steps"].clone();
    let refund = steps.as_array().unwrap().last().unwrap().clone();
    assert_eq!(refund["remove"], true);
    let export = |levels: bool| -> serde_json::Value {
        let out = engine.call("export_game_build", &json!({ "levels": levels })).unwrap();
        serde_json::from_str(out["files"][0]["json"].as_str().unwrap()).unwrap()
    };
    assert!(export(false)["passives"].as_array().unwrap().iter().all(|p| p.get("level_interval").is_none()));
    let file = export(true);
    let spans: Vec<_> = file["passives"].as_array().unwrap().iter().filter_map(|p| p.get("level_interval")).collect();
    let added: Vec<_> = steps.as_array().unwrap().iter().filter(|s| s["remove"] == false).collect();
    assert!(spans.windows(2).all(|w| w[0][0].as_u64() <= w[1][0].as_u64()), "{spans:?}");
    assert!(added.len() - spans.len() <= 1, "{} of {}", spans.len(), added.len());
    let back = engine.call("import_game_build", &json!({ "json": file.to_string(), "name": "Back" })).unwrap();
    assert_eq!(back["loadouts"], 1);
    let kept: Vec<_> = levelling()["steps"].as_array().unwrap().iter().filter(|s| s["remove"] == false).map(|s| s["id"].clone()).collect();
    let mut want: Vec<_> = added.iter().map(|s| s["id"].clone()).collect();
    want.truncate(spans.len());
    assert_eq!(kept, want);
    engine.call("delete_levelling_path", &json!({})).unwrap();
    assert!(levelling().is_null());
    let _ = std::fs::remove_dir_all(&user_dir);
}
