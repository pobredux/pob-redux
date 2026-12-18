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

#[test]
fn poe1_skills_have_no_weapon_sets() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    let skills = call(&engine, "add_socket_group", json!({}));
    assert_eq!(group(&skills, 1)["weaponSets"], Value::Null);
    assert!(engine.call("set_socket_group", &json!({ "index": 1, "weaponSets": [1] })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
