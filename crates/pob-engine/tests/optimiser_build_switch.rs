use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const SLOTS: [&str; 3] = ["Helmet", "Gloves", "Boots"];
const FIRST_GEAR: [&str; 3] = ["Rusted Greathelm", "Stocky Mitts", "Rough Greaves"];
const SECOND_GEAR: [&str; 3] = ["Twig Circlet", "Torn Gloves", "Straw Sandals"];
const DAMAGED: &str = "<PathOfBuilding2><Build";

fn boot(game: &str, test: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-{test}-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    Some((engine, user_dir))
}

fn equip(engine: &Engine, gear: [&str; 3]) {
    for (slot, base) in SLOTS.iter().zip(gear) {
        engine.call("equip_item_raw", &json!({ "slot": slot, "text": format!("Rarity: NORMAL\n{base}") })).unwrap();
    }
}

fn open_first_build(engine: &Engine) {
    engine.call("new_build", &json!({ "name": "First", "class": "Warrior", "level": 60 })).unwrap();
    equip(engine, FIRST_GEAR);
}

fn gear(engine: &Engine) -> Value {
    engine
        .eval(
            "local t = launch.main.modes.BUILD.itemsTab; local out = {}; \
             for i, s in ipairs({ 'Helmet', 'Gloves', 'Boots' }) do local item = t.items[t.slots[s].selItemId]; out[i] = item and item.name or '' end; return out",
        )
        .unwrap()
}

/// Leaves a run part way through, with a proposal equipped in the first slot.
fn start_gear_run(engine: &Engine) {
    let before = gear(engine);
    engine.call("gear_opt_start", &json!({ "slots": SLOTS, "maxEhpDrop": false })).unwrap();
    while gear(engine) == before {
        let step = engine.call("gear_opt_step", &json!({ "budgetMs": 1 })).unwrap();
        assert_eq!(step["done"], false, "the run ended before it equipped a proposal");
    }
}

fn finish(engine: &Engine, method: &str) -> Value {
    loop {
        let step = engine.call(method, &json!({ "budgetMs": 1000 })).unwrap();
        if step["done"] == true {
            return step;
        }
    }
}

fn gear_run_then_open(game: &str, class: &str, first: [&str; 3], second: [&str; 3]) {
    let Some((engine, user_dir)) = boot(game, "gear-run-switch") else {
        return;
    };
    // Unlike the first build's, this helmet, gloves and boots are items 2 to 4.
    engine.call("new_build", &json!({ "name": "Second", "class": class, "level": 60 })).unwrap();
    engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": "Rarity: NORMAL\nIron Ring" })).unwrap();
    equip(&engine, second);
    let xml = engine.call("save_build_xml", &Value::Null).unwrap()["xml"].clone();
    engine.call("new_build", &json!({ "name": "First", "class": class, "level": 60 })).unwrap();
    equip(&engine, first);
    start_gear_run(&engine);

    engine.call("load_build_xml", &json!({ "xml": xml, "name": "Second", "unsaved": false })).unwrap();
    let step = finish(&engine, "gear_opt_step");
    assert_eq!(gear(&engine), json!(second));
    assert_eq!(step["cancelled"], true, "{step}");
    assert!(engine.call("gear_opt_result", &Value::Null).is_err());
    assert_eq!(engine.call("get_build", &Value::Null).unwrap()["unsaved"], false);

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_gear_run_ends_when_another_build_opens() {
    gear_run_then_open("pob", "Warrior", FIRST_GEAR, SECOND_GEAR);
}

#[test]
fn a_poe1_gear_run_ends_when_another_build_opens() {
    gear_run_then_open("pob1", "Marauder", ["Iron Hat", "Iron Gauntlets", "Iron Greaves"], ["Vine Circlet", "Wool Gloves", "Wool Shoes"]);
}

#[test]
fn a_gear_run_ends_when_a_character_is_imported() {
    let Some((engine, user_dir)) = boot("pob", "gear-run-import") else {
        return;
    };
    let slot = |id: &str, base: &str| json!({ "inventoryId": id, "frameType": 0, "name": "", "typeLine": base, "baseType": base, "ilvl": 1, "id": id });
    let equipment = [slot("Ring", "Iron Ring"), slot("Helm", SECOND_GEAR[0]), slot("Gloves", SECOND_GEAR[1]), slot("Boots", SECOND_GEAR[2])];
    let character = json!({
        "name": "Tester", "class": "Warrior", "level": 40, "league": "Standard",
        "passives": {}, "equipment": equipment, "jewels": [], "skills": []
    });
    for method in ["import_character", "import_character_into"] {
        open_first_build(&engine);
        start_gear_run(&engine);
        engine.call(method, &json!({ "data": character.to_string(), "name": "Second", "gear": true, "deleteEquipment": true })).unwrap();
        let step = finish(&engine, "gear_opt_step");
        assert_eq!(gear(&engine), json!(SECOND_GEAR), "{method}");
        assert_eq!(step["cancelled"], true, "{method}: {step}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_rejected_build_gives_back_the_gear_from_before_the_run() {
    let Some((engine, user_dir)) = boot("pob", "gear-run-rejected") else {
        return;
    };
    open_first_build(&engine);
    start_gear_run(&engine);

    assert!(engine.call("load_build_xml", &json!({ "xml": DAMAGED, "name": "Damaged" })).is_err());
    finish(&engine, "gear_opt_step");
    assert_eq!(gear(&engine), json!(FIRST_GEAR));

    let _ = std::fs::remove_dir_all(user_dir);
}

/// What a gear run may not change: the skills in order, the main skill, the worn items and the stats.
fn worn_and_skills(engine: &Engine) -> Value {
    engine
        .eval(
            "local b = launch.main.modes.BUILD; local o = b.calcsTab.mainOutput; \
             local out = { main = b.mainSocketGroup, life = o.Life, dps = o.CombinedDPS, groups = {}, worn = {} }; \
             for i, g in ipairs(b.skillsTab.socketGroupList) do out.groups[i] = (g.source or 'own') .. ':' .. (g.gemList[1] and g.gemList[1].nameSpec or '') end; \
             for n, s in pairs(b.itemsTab.slots) do if (s.selItemId or 0) ~= 0 then out.worn[n] = s.selItemId end end; return out",
        )
        .unwrap()
}

fn keeps_the_build(engine: &Engine, slot: &str) {
    let before = worn_and_skills(engine);
    let params = json!({ "slots": [slot, "Boots"], "maxEhpDrop": false, "replaceUniques": true });
    let result = engine.call("optimise_gear", &params).unwrap();
    assert_eq!(result["proposals"][0]["slot"], slot, "{}", result["summary"]);
    assert_eq!(worn_and_skills(engine), before, "after a finished run");

    engine.call("gear_opt_start", &params).unwrap();
    while worn_and_skills(engine)["worn"] == before["worn"] {
        let step = engine.call("gear_opt_step", &json!({ "budgetMs": 1 })).unwrap();
        assert_eq!(step["done"], false, "the run ended before it equipped a proposal");
    }
    engine.call("gear_opt_cancel", &Value::Null).unwrap();
    assert_eq!(worn_and_skills(engine), before, "after a cancelled run");
}

#[test]
fn a_gear_run_keeps_the_order_of_skills_from_items() {
    let Some((engine, user_dir)) = boot("pob", "gear-run-item-skill") else {
        return;
    };
    engine.call("new_build", &json!({ "name": "First", "class": "Warrior", "level": 60 })).unwrap();
    let helmet = "Rarity: RARE\nTest Crown\nRusted Greathelm\nImplicits: 0\nGrants Skill: Level 10 Ice Nova";
    engine.call("equip_item_raw", &json!({ "slot": "Helmet", "text": helmet })).unwrap();
    engine.call("add_socket_group", &Value::Null).unwrap();
    let groups = worn_and_skills(&engine)["groups"].clone();
    let index = |start: &str| groups.as_array().unwrap().iter().position(|group| group.as_str().unwrap().starts_with(start)).map(|at| at + 1);
    let (from_item, own) = (index("Item:").expect("a skill from the helmet"), index("own:").expect("the added skill"));
    assert!(from_item < own, "{groups}");
    engine.call("set_main_skill", &json!({ "index": from_item })).unwrap();
    keeps_the_build(&engine, "Helmet");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_poe1_gear_run_keeps_jewels_in_abyssal_sockets() {
    let Some((engine, user_dir)) = boot("pob1", "gear-run-abyssal") else {
        return;
    };
    engine.call("new_build", &json!({ "name": "First", "class": "Marauder", "level": 60 })).unwrap();
    let helmet = "Rarity: RARE\nTest Crown\nIron Hat\nImplicits: 0\nHas 1 Abyssal Socket";
    let jewel = "Rarity: RARE\nTest Eye\nMurderous Eye Jewel\nImplicits: 0\n+30 to maximum Life";
    engine.call("equip_item_raw", &json!({ "slot": "Helmet", "text": helmet })).unwrap();
    engine.call("equip_item_raw", &json!({ "slot": "Helmet Abyssal Socket 1", "text": jewel })).unwrap();
    assert!(worn_and_skills(&engine)["worn"]["Helmet Abyssal Socket 1"].is_number());
    keeps_the_build(&engine, "Helmet");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_skill_run_ends_when_another_build_opens() {
    let Some((engine, user_dir)) = boot("pob", "skill-run-switch") else {
        return;
    };
    let group = |skill: &str| {
        format!(
            r#"<Skill enabled="true" mainActiveSkill="1"><Gem nameSpec="{skill}" level="15" quality="0" enabled="true" />
            <Gem nameSpec="Magnified Area I" level="1" quality="0" enabled="true" /></Skill>"#
        )
    };
    let xml = |skills: [&str; 2]| {
        format!(
            r#"<PathOfBuilding2><Build className="Sorceress" level="60" mainSocketGroup="1" characterLevelAutoMode="false" targetVersion="0_1" />
            <Skills activeSkillSet="1"><SkillSet id="1">{}{}</SkillSet></Skills></PathOfBuilding2>"#,
            group(skills[0]),
            group(skills[1])
        )
    };
    let skills = || {
        engine
            .eval(
                "local b = launch.main.modes.BUILD; local out = { main = b.mainSocketGroup, gems = {} }; \
                 for _, g in ipairs(b.skillsTab.socketGroupList) do for _, gem in ipairs(g.gemList) do out.gems[#out.gems + 1] = gem.nameSpec end end; return out",
            )
            .unwrap()
    };
    engine.call("load_build_xml", &json!({ "xml": xml(["Spark", "Arc"]), "name": "First" })).unwrap();
    let first = skills();
    let run = json!({ "groups": [1, 2], "passes": 1, "minGainPct": 0 });
    let start = engine.call("skill_opt_start", &run).unwrap();
    assert_eq!(start["done"], false, "{start}");
    while skills()["gems"] == first["gems"] {
        let step = engine.call("skill_opt_step", &json!({ "budgetMs": 1 })).unwrap();
        assert_eq!(step["done"], false, "the run ended before it swapped a gem");
    }
    assert!(engine.call("load_build_xml", &json!({ "xml": DAMAGED, "name": "Damaged" })).is_err());
    assert_eq!(skills(), first);

    engine.call("skill_opt_start", &run).unwrap();
    engine.call("load_build_xml", &json!({ "xml": xml(["Fireball", "Comet"]), "name": "Second" })).unwrap();
    let second = skills();
    let step = finish(&engine, "skill_opt_step");
    assert_eq!(skills(), second);
    assert_eq!(step["cancelled"], true, "{step}");
    assert!(engine.call("skill_opt_result", &Value::Null).is_err());

    let _ = std::fs::remove_dir_all(user_dir);
}
