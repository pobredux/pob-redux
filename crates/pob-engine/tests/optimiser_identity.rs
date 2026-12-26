use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot_game(game: &str, root_env: &str, resource: &str) -> Option<(Engine, PathBuf)> {
    let root = std::env::var_os(root_env).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources")
            .join(resource)
    });
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data at {}", root.display());
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!(
        "pob-opt-id-{game}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let engine = Engine::boot(EngineConfig {
        pob_root: root,
        user_dir: user_dir.clone(),
        cache_dir: None,
        data_dir: None,
    })
    .expect("boot engine");
    Some((engine, user_dir))
}

fn find_node_id(engine: &Engine, query: &str, node_type: Option<&str>) -> i64 {
    let mut params = json!({ "query": query, "limit": 20 });
    if let Some(t) = node_type {
        params["node_type"] = json!(t);
    }
    let res = engine.call("search_tree", &params).expect("search_tree");
    res["nodes"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|n| n["name"].as_str() == Some(query))
                .or_else(|| arr.first())
        })
        .and_then(|n| n["id"].as_i64())
        .unwrap_or_else(|| panic!("node not found: {query} ({res})"))
}

fn find_gem_id(engine: &Engine, query: &str, support_only: bool) -> String {
    let res = engine
        .call("list_gems", &json!({ "query": query, "limit": 50 }))
        .expect("list_gems");
    res["gems"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .filter(|g| g["support"].as_bool() == Some(support_only) && g["granted"].is_null())
                .find(|g| g["name"].as_str().map(|s| s.eq_ignore_ascii_case(query)).unwrap_or(false))
                .or_else(|| {
                    arr.iter()
                        .find(|g| g["support"].as_bool() == Some(support_only) && g["granted"].is_null())
                })
        })
        .and_then(|g| g["gemId"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("gem not found: {query} ({res})"))
}

fn reset_build(engine: &Engine, level: i64, custom_mods: &str) {
    engine.call("new_build", &json!({ "name": "Opt Identity Test" })).unwrap();
    engine.call("set_level", &json!({ "level": level })).unwrap();
    if !custom_mods.is_empty() {
        engine
            .call("set_config", &json!({ "var": "customMods", "value": custom_mods }))
            .unwrap();
    }
}

#[test]
fn poe2_optimisers_respect_identity_constraints() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB_ROOT", "pob") else {
        return;
    };

    // 0. list_classes works before any build is open, and new_build accepts class/ascendancy/level + checkpoint rollback.
    let classes = engine.call("list_classes", &Value::Null).expect("list_classes before open build");
    assert!(
        classes["classes"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "list_classes must work without an open build: {classes}"
    );
    let created = engine
        .call(
            "new_build",
            &json!({ "name": "Stormweaver Test", "class": "Sorceress", "ascendancy": "Stormweaver", "level": 82 }),
        )
        .expect("new_build with class and ascendancy");
    assert_eq!(created["className"].as_str(), Some("Sorceress"));
    assert_eq!(created["ascendClassName"].as_str(), Some("Stormweaver"));
    assert_eq!(created["level"].as_i64(), Some(82));
    // Invalid class name must fail without replacing the open build.
    assert!(
        engine.call("new_build", &json!({ "name": "Bad", "class": "NotAClass" })).is_err(),
        "unknown class must fail"
    );
    let still = engine.call("get_build", &Value::Null).expect("get_build after failed new_build");
    assert_eq!(still["name"].as_str(), Some("Stormweaver Test"));
    // Checkpoint + rollback restores the previous build after a tool's new_build replaces it.
    engine.call("checkpoint", &json!({ "label": "before-replace" })).unwrap();
    let replaced = engine
        .call(
            "open_for_tool",
            &json!({ "method": "new_build", "params": { "name": "Invoker Replace", "ascendancy": "Invoker", "level": 75 } }),
        )
        .expect("new_build resolving class from ascendancy");
    assert_eq!(replaced["ascendClassName"].as_str(), Some("Invoker"));
    assert_eq!(replaced["level"].as_i64(), Some(75));
    engine.call("rollback", &json!({ "label": "before-replace" })).expect("rollback after new_build");
    let restored = engine.call("get_build", &Value::Null).expect("get_build after rollback");
    assert_eq!(restored["name"].as_str(), Some("Stormweaver Test"));
    assert_eq!(restored["ascendClassName"].as_str(), Some("Stormweaver"));

    // 1. Hollow Palm Technique: skip Weapon 1 and Weapon 2, choose Evasion/ES body armour.
    reset_build(&engine, 80, "");
    let hp_id = find_node_id(&engine, "Hollow Palm Technique", Some("Keystone"));
    engine.call("alloc_node", &json!({ "id": hp_id })).unwrap();
    let gear_hp = engine
        .call(
            "optimise_gear",
            &json!({ "slots": ["Weapon 1", "Weapon 2", "Body Armour"], "budget": "mid", "preset": "balanced" }),
        )
        .expect("optimise_gear hollow palm");
    let skipped = gear_hp["skipped"].as_array().cloned().unwrap_or_default();
    assert!(
        skipped.iter().any(|s| s["slot"].as_str() == Some("Weapon 1")
            && s["reason"].as_str().unwrap_or("").contains("Hollow Palm")),
        "Hollow Palm must skip Weapon 1: {gear_hp}"
    );
    assert!(
        skipped.iter().any(|s| s["slot"].as_str() == Some("Weapon 2")
            && s["reason"].as_str().unwrap_or("").contains("Hollow Palm")),
        "Hollow Palm must skip Weapon 2: {gear_hp}"
    );

    // 2. Pure CI spell build: Helmet must not roll Life or Chaos Resistance.
    reset_build(&engine, 85, "+100% to Fire Resistance\n+100% to Cold Resistance\n+100% to Lightning Resistance\n+200 to Intelligence");
    let spark_id = find_gem_id(&engine, "Spark", false);
    let grp = engine.call("add_socket_group", &json!({ "label": "Main" })).unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "gemId": spark_id, "level": 18, "quality": 0 }))
        .unwrap();
    engine.call("set_main_skill", &json!({ "index": gi })).unwrap();
    let ci_id = find_node_id(&engine, "Chaos Inoculation", Some("Keystone"));
    engine.call("alloc_node", &json!({ "id": ci_id })).unwrap();
    let gear_ci = engine
        .call(
            "optimise_gear",
            &json!({ "slots": ["Helmet"], "budget": "mid", "preset": "balanced" }),
        )
        .expect("optimise_gear ci");
    let helm = gear_ci["proposals"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["slot"].as_str() == Some("Helmet")));
    assert!(helm.is_some(), "CI build should get a Helmet proposal: {gear_ci}");
    let helm_raw = helm.unwrap()["raw"].as_str().unwrap_or("").to_lowercase();
    assert!(
        helm_raw.contains("energy shield:"),
        "Pure CI Helmet must pick an Energy Shield base:\n{helm_raw}"
    );
    assert!(
        !helm_raw.contains("to chaos resistance") && !helm_raw.contains("prefix: {range:1}increasedlife"),
        "Pure CI Helmet must not pick pure Life or Chaos Resistance:\n{helm_raw}"
    );

    // 3. Skill optimizer: utility/coverage support is flagged and protected by preserveUtility.
    let pierce_id = find_gem_id(&engine, "Pierce", true);
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "gemId": pierce_id, "level": 1, "quality": 0 }))
        .unwrap();
    let skill_preserved = engine
        .call(
            "optimise_skills",
            &json!({ "groups": [gi], "passes": 1, "preserveUtility": true }),
        )
        .expect("optimise_skills preserveUtility");
    let preserved = skill_preserved["preserved"].as_array().cloned().unwrap_or_default();
    assert!(
        preserved.iter().any(|p| p["role"].as_str() == Some("coverage")),
        "Pierce support should be preserved as coverage when preserveUtility=true: {skill_preserved}"
    );
    assert!(
        skill_preserved["swaps"].as_array().map(|a| a.is_empty()).unwrap_or(true),
        "Preserved support must not be swapped: {skill_preserved}"
    );

    let skill_default = engine
        .call(
            "optimise_skills",
            &json!({ "groups": [gi], "passes": 1, "preserveUtility": false, "minGainPct": 0 }),
        )
        .expect("optimise_skills default");
    if let Some(swap) = skill_default["swaps"].as_array().and_then(|a| a.first()) {
        assert_eq!(
            swap["fromRole"].as_str(),
            Some("coverage"),
            "Swapping a coverage support must label fromRole: {swap}"
        );
        assert!(
            swap["utilityWarning"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
            "Swapping a coverage support must include utilityWarning: {swap}"
        );
    }

    // 4. Tree power with Identity combined stat and keystone stats text.
    let tp = engine
        .call("tree_power", &json!({ "stat": "Identity", "maxDepth": 6 }))
        .expect("tree_power Identity");
    assert_eq!(tp["stat"].as_str(), Some("Identity"));
    let report = tp["report"].as_array().cloned().unwrap_or_default();
    assert!(!report.is_empty(), "Identity tree_power report must be non-empty");
    let keystone_row = report.iter().find(|r| r["type"].as_str() == Some("Keystone"));
    assert!(keystone_row.is_some(), "report should contain keystones");
    assert!(
        keystone_row.unwrap()["stats"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "Keystone row in power report must include stats text: {:?}",
        keystone_row
    );

    // 5. item_db_list exposes notCounted array for unique inspection.
    let db_res = engine
        .call("item_db_list", &json!({ "query": "Ghostwrithe", "maxLevel": 0, "limit": 5 }))
        .expect("item_db_list");
    let first_item = db_res["items"].as_array().and_then(|a| a.first()).expect("Ghostwrithe in item DB");
    assert!(
        first_item["notCounted"].is_array(),
        "item_db_list must expose notCounted array: {first_item}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_optimisers_respect_identity_constraints() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };

    // 0. list_classes works before any build is open, and new_build accepts class/ascendancy/level.
    let classes = engine.call("list_classes", &Value::Null).expect("poe1 list_classes before open build");
    assert!(
        classes["classes"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "PoE 1 list_classes must work without an open build: {classes}"
    );
    let created = engine
        .call(
            "new_build",
            &json!({ "name": "Trickster Test", "class": "Shadow", "ascendancy": "Trickster", "level": 90 }),
        )
        .expect("poe1 new_build with class and ascendancy");
    assert_eq!(created["className"].as_str(), Some("Shadow"));
    assert_eq!(created["ascendClassName"].as_str(), Some("Trickster"));
    assert_eq!(created["level"].as_i64(), Some(90));

    // 1. Doryani's Prototype: Ring optimisation must not add Lightning Resistance.
    reset_build(
        &engine,
        90,
        "+135% to Fire Resistance\n+135% to Cold Resistance\n+200 to Strength\n+200 to Intelligence",
    );
    let arc_id = find_gem_id(&engine, "Arc", false);
    let grp = engine.call("add_socket_group", &json!({ "label": "Main" })).unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "gemId": arc_id, "level": 20, "quality": 0 }))
        .unwrap();
    engine.call("set_main_skill", &json!({ "index": gi })).unwrap();
    let doryani_raw = "Rarity: UNIQUE\nDoryani's Prototype\nSaint's Hauberk\nArmour also applies to Lightning Damage taken from Hits\nLightning Resistance does not affect Lightning Damage taken\nNearby Enemies have Lightning Resistance equal to yours\n";
    let added = engine
        .call("equip_item_raw", &json!({ "text": doryani_raw, "slot": "Body Armour" }))
        .expect("equip Doryani's Prototype");
    assert!(added["id"].is_number() || added["itemId"].is_number() || added["slot"].is_string());
    let summary_dp = engine.call("build_summary", &json!({ "identity": true })).unwrap();
    let dp_dead: Vec<&str> = summary_dp["identity"]["constraints"]["deadStats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        dp_dead.iter().any(|s| s.contains("Lightning Resistance")),
        "Doryani's Prototype must mark Lightning Resistance as dead: {dp_dead:?}"
    );
    let gear_dp = engine
        .call(
            "optimise_gear",
            &json!({ "slots": ["Ring 1"], "budget": "mid", "preset": "balanced", "resist": 75 }),
        )
        .expect("optimise_gear doryani");
    if let Some(ring) = gear_dp["proposals"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["slot"].as_str() == Some("Ring 1")))
    {
        let raw = ring["raw"].as_str().unwrap_or("").to_lowercase();
        assert!(
            !raw.contains("to lightning resistance") && !raw.contains("to all elemental resistances"),
            "Doryani's Prototype Ring 1 must not add Lightning Resistance:\n{raw}"
        );
    }

    // 2. Skill optimizer: Chain Support is flagged as coverage and protected when preserveUtility=true.
    let chain_id = find_gem_id(&engine, "Chain", true);
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "gemId": chain_id, "level": 20, "quality": 0 }))
        .unwrap();
    let skill_preserved = engine
        .call(
            "optimise_skills",
            &json!({ "groups": [gi], "passes": 1, "preserveUtility": true }),
        )
        .expect("poe1 optimise_skills preserveUtility");
    let preserved = skill_preserved["preserved"].as_array().cloned().unwrap_or_default();
    assert!(
        preserved.iter().any(|p| p["role"].as_str() == Some("coverage")),
        "Chain Support should be preserved as coverage when preserveUtility=true: {skill_preserved}"
    );

    let skill_default = engine
        .call(
            "optimise_skills",
            &json!({ "groups": [gi], "passes": 1, "preserveUtility": false, "minGainPct": 0 }),
        )
        .expect("poe1 optimise_skills default");
    let swap = skill_default["swaps"].as_array().and_then(|a| a.first());
    assert!(swap.is_some(), "Chain Support should have a higher single-target DPS swap");
    assert_eq!(
        swap.unwrap()["fromRole"].as_str(),
        Some("coverage"),
        "Swapping Chain Support must label fromRole=coverage: {swap:?}"
    );
    assert!(
        swap.unwrap()["utilityWarning"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
        "Swapping Chain Support must emit utilityWarning: {swap:?}"
    );

    // 3. Tree power with Identity combined stat.
    let tp = engine
        .call("tree_power", &json!({ "stat": "Identity", "maxDepth": 6 }))
        .expect("poe1 tree_power Identity");
    assert_eq!(tp["stat"].as_str(), Some("Identity"));
    let report = tp["report"].as_array().cloned().unwrap_or_default();
    assert!(!report.is_empty(), "PoE 1 Identity tree_power report must be non-empty");
    let keystone_row = report.iter().find(|r| r["type"].as_str() == Some("Keystone"));
    assert!(keystone_row.is_some(), "PoE 1 report should contain keystones");
    assert!(
        keystone_row.unwrap()["stats"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "PoE 1 keystone row in power report must include stats text: {:?}",
        keystone_row
    );

    // 4. item_db_list exposes notCounted array for unique inspection.
    let db_res = engine
        .call("item_db_list", &json!({ "query": "Doryani's Prototype", "maxLevel": 0, "limit": 5 }))
        .expect("poe1 item_db_list");
    let first_item = db_res["items"].as_array().and_then(|a| a.first()).expect("Doryani's Prototype in item DB");
    assert!(
        first_item["notCounted"].is_array(),
        "item_db_list must expose notCounted array: {first_item}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}
