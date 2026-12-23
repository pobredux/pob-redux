use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn gem(name: &str, support: bool, sockets: Value) -> Value {
    json!({
        "support": support, "typeLine": name, "socketedItems": sockets,
        "properties": [{ "name": "Level", "values": [["12", 0]] }, { "name": "Quality", "values": [["+0%", 0]] }]
    })
}

fn skill(name: &str, supports: &[&str]) -> Value {
    gem(name, false, supports.iter().map(|s| gem(s, true, json!([]))).collect())
}

fn character(skills: Vec<Value>) -> String {
    json!({
        "name": "Tester", "class": "Sorceress", "level": 40, "league": "Standard",
        "passives": {}, "equipment": [], "jewels": [], "skills": skills
    })
    .to_string()
}

#[test]
fn an_account_update_keeps_the_choices_made_for_each_skill() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-character-update-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    let state = || {
        engine
            .eval(
                "local b = launch.main.modes.BUILD; local list = b.skillsTab.socketGroupList; local out = { skills = {} }; \
                 for i, g in ipairs(list) do local gem = g.gemList[1]; \
                 out.skills[gem.nameSpec] = { gems = #g.gemList, full = g.includeInFullDPS == true, on = g.enabled, label = g.label or '', \
                 set = gem.statSet and gem.statSet[gem.skillId] or 1, pickup = gem.reduxPickup or 0 } end \
                 out.main = list[b.mainSocketGroup].gemList[1].nameSpec; out.calcs = list[b.calcsTab.input.skill_number].gemList[1].nameSpec; return out",
            )
            .unwrap()
    };
    let update = |skills: Vec<Value>| {
        let all = json!({ "data": character(skills), "tree": true, "gear": true, "deleteJewels": true, "deleteEquipment": true, "deleteSkills": true });
        engine.call("import_character_into", &all).unwrap();
        state()
    };
    let first = vec![skill("Spark", &["Magnified Area I"]), skill("Arc", &["Controlled Destruction"]), skill("Fireball", &["Rapid Casting I"])];
    engine.call("import_character", &json!({ "data": character(first.clone()), "name": "Tester" })).unwrap();
    engine
        .eval(
            "local b = launch.main.modes.BUILD; for i, g in ipairs(b.skillsTab.socketGroupList) do local gem = g.gemList[1]; \
             if gem.nameSpec == 'Fireball' then b.mainSocketGroup = i; g.includeInFullDPS = true; g.label = 'Boss'; gem.statSet = { [gem.skillId] = 2 }; gem.reduxPickup = 1 end \
             if gem.nameSpec == 'Arc' then b.calcsTab.input.skill_number = i; g.enabled = false; gem.reduxPickup = 2 end end; return true",
        )
        .unwrap();
    engine.call("get_build", &json!({})).unwrap();
    let before = state();
    assert_eq!(before["skills"]["Fireball"]["set"], 2);
    assert_eq!((&before["main"], &before["calcs"]), (&json!("Fireball"), &json!("Arc")));

    assert_eq!(update(first), before);

    let after = update(vec![skill("Comet", &[]), skill("Fireball", &["Controlled Destruction", "Magnified Area I"]), skill("Arc", &[]), skill("Spark", &["Magnified Area I"])]);
    assert_eq!((&after["main"], &after["calcs"]), (&json!("Fireball"), &json!("Arc")));
    let mut fireball = before["skills"]["Fireball"].clone();
    fireball["gems"] = json!(3);
    assert_eq!(after["skills"]["Fireball"], fireball);
    assert_eq!(after["skills"]["Arc"]["on"], false);
    assert_eq!(after["skills"]["Arc"]["pickup"], 2);
    assert_eq!(after["skills"]["Comet"]["full"], false);

    let gone = update(vec![skill("Spark", &["Magnified Area I"]), skill("Arc", &["Controlled Destruction"])]);
    assert!(gone["main"].is_string());
    assert_eq!(gone["calcs"], "Arc");
    let _ = std::fs::remove_dir_all(&user_dir);
}
