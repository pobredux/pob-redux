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

fn stored(engine: &Engine, label: &str) -> Vec<i64> {
    let lua = r#"local build, out = launch.main.modes.BUILD, {}
        for _, group in ipairs(build.skillsTab.socketGroupList) do
            for set = 1, group.label == "LABEL" and build.itemsTab:GetWeaponSetCount() or 0 do
                if group["set" .. set] then out[#out + 1] = set end
            end
        end
        return table.concat(out, ",")"#;
    let list = engine.eval(&lua.replace("LABEL", label)).unwrap();
    list.as_str().unwrap().split(',').map(|set| set.parse().unwrap()).collect()
}

#[test]
fn a_changed_skill_drops_the_weapon_sets_it_cannot_use() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    call(&engine, "set_config", json!({ "var": "customMods", "value": "Gain an additional Weapon Set" }));
    longsword(&engine, "Weapon 1");

    let blade = add_skill(&engine, "added", "Bloodied Blade");
    assert_eq!(stored(&engine, "added"), [1]);
    call(&engine, "set_socket_group", json!({ "index": blade, "weaponSets": [1] }));
    let gem = labelled(&call(&engine, "get_skills", json!({})), "added")["gems"][0]["gemId"].clone();

    let spell = add_skill(&engine, "replaced", "Spark");
    assert_eq!(stored(&engine, "replaced"), [1, 2, 3], "a spell fits every set");
    let copied = call(&engine, "copy_socket_group", json!({ "index": spell }))["text"].as_str().unwrap().to_string();
    call(&engine, "set_gem", json!({ "groupIndex": spell, "gemIndex": 1, "gemId": gem }));
    assert_eq!(stored(&engine, "replaced"), [1]);
    call(&engine, "paste_socket_group", json!({ "text": copied.replace("replaced", "pasted").replace("Spark", "Bloodied Blade") }));
    assert_eq!(stored(&engine, "pasted"), [1]);

    let off = call(&engine, "add_socket_group", json!({ "label": "enabled" }))["groupIndex"].clone();
    call(&engine, "set_socket_group", json!({ "index": off, "enabled": false }));
    call(&engine, "add_gem", json!({ "groupIndex": off, "nameSpec": "Bloodied Blade" }));
    call(&engine, "set_socket_group", json!({ "index": off, "enabled": true }));
    assert_eq!(stored(&engine, "enabled"), [1]);

    let pair = add_skill(&engine, "selected", "Spark");
    call(&engine, "add_gem", json!({ "groupIndex": pair, "nameSpec": "Bloodied Blade" }));
    assert_eq!(stored(&engine, "selected"), [1, 2, 3], "the first skill is the one in use");
    call(&engine, "set_main_skill_options", json!({ "groupIndex": pair, "mainActiveSkill": 2 }));
    assert_eq!(stored(&engine, "selected"), [1]);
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
    let all = || ["blade", "chosen", "spell"].map(|label| stored(&engine, label));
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
fn an_opened_build_shows_only_the_sets_its_skills_can_use() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    call(&engine, "set_config", json!({ "var": "customMods", "value": "Gain an additional Weapon Set" }));
    longsword(&engine, "Weapon 1");
    add_skill(&engine, "blade", "Bloodied Blade");
    let xml = call(&engine, "save_build_xml", json!({}))["xml"].as_str().unwrap().replace(r#"set2="false" set3="false""#, r#"set2="true" set3="true""#);
    std::fs::create_dir_all(&user_dir).unwrap();
    let path = user_dir.join("stuck.xml");
    std::fs::write(&path, xml).unwrap();

    let opened = call(&engine, "load_build_file", json!({ "path": path }));
    assert_eq!(stored(&engine, "blade"), [1, 2, 3]);
    assert_eq!(sets(&engine, "blade"), [1]);
    assert_eq!(opened["unsaved"], false);
    assert_eq!(call(&engine, "get_build", json!({}))["unsaved"], false);

    longsword(&engine, "Weapon 1 Swap");
    let blade = add_skill(&engine, "two sets", "Bloodied Blade");
    call(&engine, "set_socket_group", json!({ "index": blade, "weaponSets": [1, 2] }));
    let code = call(&engine, "save_build_xml", json!({}))["xml"].as_str().unwrap().replace(r#"set3="false""#, r#"set3="true""#);
    call(&engine, "load_build_xml", json!({ "xml": code }));
    assert_eq!((stored(&engine, "two sets"), sets(&engine, "two sets")), (vec![1, 2, 3], vec![1, 2]));
    let index = labelled(&call(&engine, "get_skills", json!({})), "two sets")["index"].clone();
    call(&engine, "set_socket_group", json!({ "index": index, "weaponSets": [2] }));
    assert_eq!(stored(&engine, "two sets"), [2], "switching set 1 off sends the other sets that show as on");
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn looking_at_another_item_set_keeps_the_chosen_weapon_sets() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon sets" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    let first = call(&engine, "list_item_sets", json!({}))["activeItemSet"].clone();
    let one_weapon = call(&engine, "create_item_set", json!({}))["activeItemSet"].clone();
    longsword(&engine, "Weapon 1");
    call(&engine, "select_item_set", json!({ "id": first }));
    longsword(&engine, "Weapon 1");
    longsword(&engine, "Weapon 1 Swap");
    add_skill(&engine, "blade", "Bloodied Blade");
    assert_eq!(sets(&engine, "blade"), [1, 2]);

    call(&engine, "select_item_set", json!({ "id": one_weapon }));
    assert_eq!(sets(&engine, "blade"), [1]);
    call(&engine, "select_item_set", json!({ "id": first }));
    assert_eq!(sets(&engine, "blade"), [1, 2]);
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

#[test]
fn a_trap_weapon_can_use_skills_for_any_martial_weapon() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Trap weapon" }));
    call(&engine, "set_level", json!({ "level": 90 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Normal\nJaw Trap" }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Normal\nGlass Shank" }));
    for name in ["Herald of Ice", "Wind Dancer"] {
        add_skill(&engine, name, name);
        assert_eq!(sets(&engine, name), [1, 2], "{name}");
    }
    add_skill(&engine, "trap", "Fire Trap");
    assert_eq!(sets(&engine, "trap"), [1], "Fire Trap needs a trap weapon");
    let unreserved = engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.SpiritUnreserved").unwrap();
    assert_eq!(unreserved.as_f64(), Some(-60.0));
    let _ = std::fs::remove_dir_all(user_dir);
}
