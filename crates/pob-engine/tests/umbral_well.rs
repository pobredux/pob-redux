use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn umbral_souls_grant_the_1_0_bonuses() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: no PoB data (run pob-sync)");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-umbral-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    for (gem, stat, kind, bonus) in [
        // The sceptre has Spirit for two warriors.
        ("Skeletal Warrior", "BlockChance", "INC", 20.0),
        ("Skeletal Sniper", "PierceCount", "BASE", 0.25),
        ("Skeletal Cleric", "EnergyShield", "INC", 15.0),
        ("Skeletal Arsonist", "AilmentMagnitude", "INC", 20.0),
        ("Skeletal Storm Mage", "ManaRegen", "INC", 20.0),
        ("Skeletal Frost Mage", "DamageGainAsCold", "BASE", 10.0),
        ("Skeletal Brute", "EnemyImmobilisationBuildup", "INC", 25.0),
        ("Skeletal Reaver", "ImpaleEffect", "INC", 20.0),
    ] {
        call("new_build", json!({}));
        call("set_level", json!({ "level": 90 }));
        call("set_config", json!({ "var": "customMods", "value": "Skeletal Minions you would create instead grant you Umbral Souls for each Minion you would have created" }));
        if gem == "Skeletal Warrior" {
            call("equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Normal\nRattling Sceptre\nImplicits: 1\nGrants Skill: Level 20 Skeletal Warrior Minion" }));
        } else {
            let group = call("add_socket_group", json!({}))["groupIndex"].clone();
            call("add_gem", json!({ "groupIndex": group, "nameSpec": gem }));
        }
        let lua = format!(
            r#"local out = {{}}
            for _, row in ipairs(launch.main.modes.BUILD.calcsTab.mainEnv.modDB:Tabulate("{kind}", {{ keywordFlags = KeywordFlag.Ignite }}, "{stat}")) do
                if tostring(row.mod.source):find("Umbral Well", 1, true) then out[#out + 1] = row.value end
            end
            return out"#
        );
        let found: Value = engine.eval(&lua).unwrap();
        let found: Vec<f64> = found.as_array().unwrap_or(&vec![]).iter().filter_map(Value::as_f64).collect();
        assert_eq!(found, [bonus], "{gem}");
    }
    let _ = std::fs::remove_dir_all(user_dir);
}
