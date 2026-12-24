use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-weapon-sets-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn group(skills: &Value, index: usize) -> &Value {
    &skills["socketGroups"][index - 1]
}

fn on(group: &Value) -> Vec<i64> {
    let sets = group["weaponSets"]["sets"].as_array().unwrap();
    sets.iter().filter(|s| s["on"] == true).map(|s| s["set"].as_i64().unwrap()).collect()
}

#[test]
fn a_skill_is_calculated_with_the_weapons_of_its_set() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Normal\nWooden Club" }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 50 to 100 Physical Damage" }));
    let index = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap() as usize;
    call(&engine, "add_gem", json!({ "groupIndex": index, "nameSpec": "Boneshatter" }));
    let skills = call(&engine, "set_main_skill", json!({ "index": index }));
    assert_eq!(on(group(&skills, index)), [1, 2]);

    let hit = || engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.AverageDamage").unwrap().as_f64().unwrap();
    let both = hit();
    let skills = call(&engine, "set_socket_group", json!({ "index": index, "weaponSets": [2] }));
    assert_eq!(on(group(&skills, index)), [2]);
    let second = hit();
    assert!(second > both * 2.0, "{second} should use the set 2 mace, {both} used set 1");

    let code = call(&engine, "save_build_code", json!({}));
    call(&engine, "load_build_code", json!({ "code": code["code"] }));
    assert_eq!(on(group(&call(&engine, "get_skills", json!({})), index)), [2]);
    assert_eq!(hit(), second);

    call(&engine, "set_socket_group", json!({ "index": index, "weaponSets": [1] }));
    assert_eq!(hit(), both);
    for bad in [json!([]), json!([4])] {
        assert!(engine.call("set_socket_group", &json!({ "index": index, "enabled": false, "weaponSets": bad })).is_err(), "{bad}");
    }
    let skills = call(&engine, "get_skills", json!({}));
    assert_eq!(on(group(&skills, index)), [1]);
    assert_eq!(group(&skills, index)["enabled"], true, "a rejected change must leave the group alone");

    let groups = skills["socketGroups"].as_array().unwrap();
    let granted = groups.iter().find(|g| g["source"] == "Default Attack").expect("the mace's default attack");
    assert_eq!(granted["weaponSets"]["lock"], "item");
    assert!(engine.call("set_socket_group", &json!({ "index": granted["index"], "weaponSets": [1, 2] })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}

fn longsword(engine: &Engine, slot: &str) -> Value {
    call(engine, "equip_item_raw", json!({ "slot": slot, "text": "Rarity: Normal\nCorroded Longsword" }))["itemId"].clone()
}

fn add_skill(engine: &Engine, label: &str, name: &str) -> usize {
    let index = call(engine, "add_socket_group", json!({ "label": label }))["groupIndex"].as_u64().unwrap() as usize;
    call(engine, "add_gem", json!({ "groupIndex": index, "nameSpec": name }));
    index
}

// A weapon's own skill groups come and go with it, which moves the index of the others.
fn labelled<'a>(skills: &'a Value, label: &str) -> &'a Value {
    skills["socketGroups"].as_array().unwrap().iter().find(|g| g["label"] == label).unwrap()
}

fn sets(engine: &Engine, label: &str) -> Vec<i64> {
    on(labelled(&call(engine, "get_skills", json!({})), label))
}

#[test]
fn a_changed_skill_drops_the_weapon_sets_it_cannot_use() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    call(&engine, "set_config", json!({ "var": "customMods", "value": "Gain an additional Weapon Set" }));
    longsword(&engine, "Weapon 1");

    let blade = add_skill(&engine, "added", "Bloodied Blade");
    assert_eq!(sets(&engine, "added"), [1]);
    call(&engine, "set_socket_group", json!({ "index": blade, "weaponSets": [1] }));
    let gem = labelled(&call(&engine, "get_skills", json!({})), "added")["gems"][0]["gemId"].clone();

    let spell = add_skill(&engine, "replaced", "Spark");
    assert_eq!(sets(&engine, "replaced"), [1, 2, 3], "a spell fits every set");
    let copied = call(&engine, "copy_socket_group", json!({ "index": spell }))["text"].as_str().unwrap().to_string();
    call(&engine, "set_gem", json!({ "groupIndex": spell, "gemIndex": 1, "gemId": gem }));
    assert_eq!(sets(&engine, "replaced"), [1]);
    call(&engine, "paste_socket_group", json!({ "text": copied.replace("replaced", "pasted").replace("Spark", "Bloodied Blade") }));
    assert_eq!(sets(&engine, "pasted"), [1]);

    let off = call(&engine, "add_socket_group", json!({ "label": "enabled" }))["groupIndex"].clone();
    call(&engine, "set_socket_group", json!({ "index": off, "enabled": false }));
    call(&engine, "add_gem", json!({ "groupIndex": off, "nameSpec": "Bloodied Blade" }));
    call(&engine, "set_socket_group", json!({ "index": off, "enabled": true }));
    assert_eq!(sets(&engine, "enabled"), [1]);

    let pair = add_skill(&engine, "selected", "Spark");
    call(&engine, "add_gem", json!({ "groupIndex": pair, "nameSpec": "Bloodied Blade" }));
    assert_eq!(sets(&engine, "selected"), [1, 2, 3], "the first skill is the one in use");
    call(&engine, "set_main_skill_options", json!({ "groupIndex": pair, "mainActiveSkill": 2 }));
    assert_eq!(sets(&engine, "selected"), [1]);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_removed_weapon_takes_its_set_from_the_skills_that_need_it() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    longsword(&engine, "Weapon 1");
    add_skill(&engine, "blade", "Bloodied Blade");
    add_skill(&engine, "chosen", "Bloodied Blade");
    add_skill(&engine, "spell", "Spark");
    let all = || ["blade", "chosen", "spell"].map(|label| sets(&engine, label));
    let index = |label| labelled(&call(&engine, "get_skills", json!({})), label)["index"].clone();
    let fill_second_set = || {
        let id = longsword(&engine, "Weapon 1 Swap");
        call(&engine, "set_socket_group", json!({ "index": index("blade"), "weaponSets": [1, 2] }));
        call(&engine, "add_gem", json!({ "groupIndex": index("chosen"), "nameSpec": "Brutality I" }));
        assert_eq!(all(), [vec![1, 2], vec![1], vec![1, 2]], "a set that is off stays off");
        id
    };

    fill_second_set();
    call(&engine, "unequip_item", json!({ "slot": "Weapon 1 Swap" }));
    assert_eq!(all(), [vec![1], vec![1], vec![1, 2]], "unequipped");

    let id = fill_second_set();
    call(&engine, "delete_item", json!({ "itemId": id }));
    assert_eq!(all(), [vec![1], vec![1], vec![1, 2]], "deleted");

    fill_second_set();
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Normal\nWooden Club" }));
    assert_eq!(all(), [vec![1], vec![1], vec![1, 2]], "replaced by a weapon the skill cannot use");
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_skills_have_no_weapon_sets() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    let skills = call(&engine, "add_socket_group", json!({}));
    assert_eq!(group(&skills, 1)["weaponSets"], Value::Null);
    assert!(engine.call("set_socket_group", &json!({ "index": 1, "weaponSets": [1] })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
