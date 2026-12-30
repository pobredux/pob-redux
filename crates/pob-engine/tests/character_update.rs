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

fn poe2_engine(name: &str) -> Option<(Engine, PathBuf)> {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-{name}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    (engine.call("version", &Value::Null).unwrap()["game"] != "poe1").then_some((engine, user_dir))
}

fn archer(skills: Vec<Value>) -> String {
    let bow = json!({
        "id": "bow", "inventoryId": "Weapon", "name": "Test", "typeLine": "Warmonger Bow", "baseType": "Warmonger Bow",
        "frameType": 2, "rarity": "Rare", "ilvl": 80, "identified": true, "explicitMods": [], "properties": [], "requirements": []
    });
    json!({
        "name": "Tester", "class": "Ranger", "level": 87, "league": "Standard",
        "passives": {}, "equipment": [bow], "jewels": [], "skills": skills
    })
    .to_string()
}

fn main_skill(engine: &Engine) -> Value {
    engine
        .eval(
            "local b = launch.main.modes.BUILD; local g = b.skillsTab.socketGroupList[b.mainSocketGroup]; \
             return { group = g.gemList[1].nameSpec, skill = g.displaySkillList[g.mainActiveSkill or 1].activeEffect.grantedEffect.name, \
             dps = b.calcsTab.mainOutput.CombinedDPS or 0, calcs = b.calcsTab.input.skill_number == b.mainSocketGroup, \
             calcsSkill = (g.mainActiveSkillCalcs or 1) == (g.mainActiveSkill or 1) }",
        )
        .unwrap()
}

fn select_main_skill(engine: &Engine, group: &str, active: u32) {
    engine
        .eval(&format!(
            "for i, g in ipairs(launch.main.modes.BUILD.skillsTab.socketGroupList) do if g.gemList[1].nameSpec == '{group}' then \
             __bridge.set_main_skill({{ index = i }}); __bridge.set_main_skill_options({{ groupIndex = i, mainActiveSkill = {active} }}) end end; return true"
        ))
        .unwrap();
}

fn update_character(engine: &Engine, data: String) -> Value {
    let all = json!({ "data": data, "gear": true, "deleteEquipment": true, "deleteSkills": true });
    engine.call("import_character_into", &all).unwrap();
    main_skill(engine)
}

#[track_caller]
fn assert_main_skill(now: &Value, group: &str, skill: &str) {
    assert_eq!((&now["group"], &now["skill"]), (&json!(group), &json!(skill)), "{now}");
    assert_eq!((&now["calcs"], &now["calcsSkill"]), (&json!(true), &json!(true)), "{now}");
}

#[test]
fn an_account_update_without_the_old_main_skill_picks_one_that_deals_damage() {
    let Some((engine, user_dir)) = poe2_engine("character-main-skill") else { return };
    // Mirage Deadeye ties with the attack for the most gems, comes first, and lists two skills without damage before the socketed one.
    let bow_skills = |attack: &str| {
        let mirage = json!([
            gem(attack, false, json!([])),
            gem("Elemental Armament II", true, json!([])),
            gem("Deliberation", true, json!([])),
            gem("Rapid Attacks II", true, json!([]))
        ]);
        archer(vec![
            gem("Mirage Deadeye", false, mirage),
            skill(attack, &["Elemental Armament II", "Ice Bite II", "Heavy Projectiles II", "Fork"]),
        ])
    };
    let deals_damage = |now: &Value| assert!(now["dps"].as_f64().unwrap() > 0.0, "{now}");
    engine.call("import_character", &json!({ "data": bow_skills("Lightning Arrow"), "name": "Tester" })).unwrap();

    // The old main skill is gone.
    select_main_skill(&engine, "Lightning Arrow", 1);
    let now = update_character(&engine, bow_skills("Ice Shot"));
    assert_main_skill(&now, "Ice Shot", "Ice Shot");
    deals_damage(&now);

    // The old main skill sat inside a meta gem that stays.
    select_main_skill(&engine, "Mirage Deadeye", 3);
    assert_main_skill(&main_skill(&engine), "Mirage Deadeye", "Ice Shot");
    let now = update_character(&engine, bow_skills("Lightning Arrow"));
    assert_main_skill(&now, "Mirage Deadeye", "Lightning Arrow");
    deals_damage(&now);

    // A choice that still exists is kept, damage or not.
    select_main_skill(&engine, "Mirage Deadeye", 1);
    let kept = update_character(&engine, bow_skills("Lightning Arrow"));
    assert_main_skill(&kept, "Mirage Deadeye", "Mirage Deadeye");
    assert_eq!(kept["dps"].as_f64(), Some(0.0), "{kept}");
    let _ = std::fs::remove_dir_all(&user_dir);
}

#[test]
fn a_default_attack_can_become_the_main_skill() {
    let Some((engine, user_dir)) = poe2_engine("character-default-attack") else { return };
    let skills = vec![
        skill("Bow Shot", &["Elemental Armament II", "Rapid Attacks II", "Heavy Projectiles II", "Fork"]),
        skill("Gas Arrow", &["Fork"]),
    ];
    engine.call("import_character", &json!({ "data": archer(skills), "name": "Tester" })).unwrap();
    assert_main_skill(&main_skill(&engine), "Bow Shot", "Bow Shot");
    let _ = std::fs::remove_dir_all(&user_dir);
}

#[test]
fn an_account_update_keeps_a_main_skill_whose_group_changed() {
    let Some((engine, user_dir)) = poe2_engine("character-changed-group") else { return };
    let cast_on_critical = |other: &str| {
        character(vec![gem("Cast on Critical", false, json!([gem("Spark", false, json!([])), gem(other, false, json!([]))]))])
    };
    engine.call("import_character", &json!({ "data": cast_on_critical("Frostbolt"), "name": "Tester" })).unwrap();
    select_main_skill(&engine, "Cast on Critical", 2);
    assert_main_skill(&main_skill(&engine), "Cast on Critical", "Spark");
    assert_main_skill(&update_character(&engine, cast_on_critical("Comet")), "Cast on Critical", "Spark");
    let _ = std::fs::remove_dir_all(&user_dir);
}
