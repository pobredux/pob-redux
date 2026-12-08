use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn pob_root(rel: &str) -> Option<PathBuf> {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    local.join("Launch.lua").is_file().then_some(local)
}

#[test]
fn item_regex_pool_poe2_slot_equipped_and_charm() {
    let Some(root) = pob_root("../../src-tauri/resources/pob") else {
        eprintln!("skipping: no PoE2 PoB data");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-regex-poe2-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");

    let empty_boots: Value = engine.call("item_regex_pool", &json!({ "slot": "Boots" })).expect("empty boots pool");
    assert_eq!(empty_boots["game"], "poe2");
    assert_eq!(empty_boots["magicOnly"], false);
    assert!(empty_boots["equipped"].is_null());
    let fams = empty_boots["families"].as_array().expect("families");
    assert!(fams.len() >= 15, "expected boots affix families, got {}", fams.len());
    let life = fams.iter().find(|f| f["group"] == "IncreasedLife").expect("IncreasedLife family");
    let life_tiers = life["tiers"].as_array().expect("tiers");
    assert!(life_tiers.len() >= 5);
    assert_eq!(life_tiers[0]["tier"], 1);
    assert!(life_tiers[0]["level"].as_i64().unwrap() >= life_tiers[1]["level"].as_i64().unwrap());
    assert!(!life_tiers[0]["affix"].as_str().unwrap().is_empty());

    let crafted: Value = engine
        .call(
            "craft_rare",
            &json!({
                "type": "Boots: Armour",
                "baseName": "Rough Greaves",
                "prefixes": ["IncreasedLife"],
                "suffixes": ["FireResistance"],
                "slot": "Boots",
                "itemLevel": 82
            }),
        )
        .expect("craft boots");
    let item_id = crafted["itemId"].as_i64().unwrap();

    let eq_pool: Value = engine.call("item_regex_pool", &json!({ "slot": "Boots", "itemId": item_id })).expect("equipped boots pool");
    assert_eq!(eq_pool["baseName"], "Rough Greaves");
    let eq_mods = eq_pool["equipped"]["mods"].as_array().expect("equipped mods");
    assert!(eq_mods.iter().any(|m| m["familyId"].as_str().unwrap_or("").contains("IncreasedLife") && m["tier"].is_number()));
    assert!(eq_mods.iter().any(|m| m["familyId"].as_str().unwrap_or("").contains("FireResistance") && m["tier"].is_number()));

    let charm: Value = engine.call("item_regex_pool", &json!({ "slot": "Charm 1" })).expect("charm pool");
    assert_eq!(charm["magicOnly"], true);
    assert!(charm["families"].as_array().unwrap().len() >= 5);

    let sources = empty_boots["availableSources"].as_array().expect("availableSources");
    let source_ids: Vec<&str> = sources.iter().filter_map(|s| s["id"].as_str()).collect();
    assert!(source_ids.contains(&"ESSENCE"), "expected ESSENCE in {:?}", source_ids);
    assert!(source_ids.contains(&"DESECRATED"), "expected DESECRATED in {:?}", source_ids);
    assert!(source_ids.contains(&"CORRUPTED"), "expected CORRUPTED in {:?}", source_ids);

    let extra: Value = engine
        .call(
            "item_regex_pool",
            &json!({ "slot": "Boots", "sources": ["ESSENCE", "DESECRATED", "CORRUPTED"] }),
        )
        .expect("poe2 boots with extra sources");
    let extra_fams = extra["families"].as_array().expect("extra families");
    assert!(extra_fams.len() > fams.len(), "expected extra families beyond explicit pool");
    assert!(extra_fams.iter().any(|f| f["source"] == "Essence"));
    assert!(extra_fams.iter().any(|f| f["source"] == "Desecrated"));
    assert!(extra_fams.iter().any(|f| f["source"] == "Corrupted" && f["affixType"] == "Implicit"));

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn item_regex_pool_poe1_slot_and_flask() {
    let Some(root) = pob_root("../../src-tauri/resources/pob1") else {
        eprintln!("skipping: no PoE1 PoB data");
        return;
    };
    let user_dir = std::env::temp_dir().join(format!("pob-engine-regex-poe1-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");

    let helmet: Value = engine.call("item_regex_pool", &json!({ "slot": "Helmet" })).expect("poe1 helmet pool");
    assert_eq!(helmet["game"], "poe1");
    assert_eq!(helmet["magicOnly"], false);
    let hfams = helmet["families"].as_array().unwrap();
    assert!(hfams.len() >= 15, "expected helmet families, got {}", hfams.len());

    let flask: Value = engine.call("item_regex_pool", &json!({ "slot": "Flask 1" })).expect("poe1 flask pool");
    assert_eq!(flask["magicOnly"], true);
    assert!(flask["families"].as_array().unwrap().len() >= 5);

    let poe1_sources: Vec<&str> = helmet["availableSources"]
        .as_array()
        .expect("poe1 sources")
        .iter()
        .filter_map(|s| s["id"].as_str())
        .collect();
    assert!(poe1_sources.contains(&"INFLUENCED"), "expected INFLUENCED in {:?}", poe1_sources);
    assert!(poe1_sources.contains(&"ESSENCE"), "expected ESSENCE in {:?}", poe1_sources);
    assert!(poe1_sources.contains(&"VEILED"), "expected VEILED in {:?}", poe1_sources);
    assert!(poe1_sources.contains(&"CORRUPTED"), "expected CORRUPTED in {:?}", poe1_sources);

    let helmet_extra: Value = engine
        .call(
            "item_regex_pool",
            &json!({ "slot": "Helmet", "sources": ["INFLUENCED", "VEILED", "CORRUPTED"] }),
        )
        .expect("poe1 helmet with extra sources");
    let extra_fams = helmet_extra["families"].as_array().expect("poe1 extra families");
    assert!(extra_fams.len() > hfams.len());
    assert!(extra_fams.iter().any(|f| f["source"] == "Shaper" || f["source"] == "Elder" || f["source"] == "Hunter"));
    assert!(extra_fams.iter().any(|f| f["source"] == "Veiled"));
    assert!(extra_fams.iter().any(|f| f["source"] == "Corrupted" && f["affixType"] == "Implicit"));

    let _ = std::fs::remove_dir_all(user_dir);
}
