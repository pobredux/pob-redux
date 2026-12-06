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
        "pob-sanity-{game}-{}-{}",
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

fn findings(engine: &Engine) -> Vec<Value> {
    let res = engine.call("sanity_check", &Value::Null).expect("sanity_check");
    res["findings"].as_array().cloned().unwrap_or_default()
}

fn find_area<'a>(list: &'a [Value], area: &str) -> Vec<&'a Value> {
    list.iter().filter(|f| f["area"].as_str() == Some(area)).collect()
}

fn reset_build(engine: &Engine, level: i64, custom_mods: &str) {
    engine.call("new_build", &json!({ "name": "Sanity Test" })).unwrap();
    engine.call("set_level", &json!({ "level": level })).unwrap();
    if !custom_mods.is_empty() {
        engine
            .call("set_config", &json!({ "var": "customMods", "value": custom_mods }))
            .unwrap();
    }
}

#[test]
fn poe1_damage_taken_as_and_resistance_mechanics() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };

    // 100% Cold and Lightning taken as Fire (Sublime Vision + Tempered by War + Watcher's Eye)
    reset_build(
        &engine,
        90,
        "+135% to Fire Resistance\n\
         50% of Cold and Lightning Damage taken as Fire Damage\n\
         30% of Cold and Lightning Damage taken as Fire Damage\n\
         20% of Cold and Lightning Damage taken as Fire Damage",
    );
    let list = findings(&engine);
    let res_findings = find_area(&list, "resistances");
    assert!(
        !res_findings.iter().any(|f| f["message"].as_str().unwrap_or("").contains("cold")
            || f["message"].as_str().unwrap_or("").contains("lightning")),
        "100% converted elements must not warn: {res_findings:?}"
    );
    let summary = engine.call("build_summary", &Value::Null).unwrap();
    let rules = summary["keystoneRules"].as_array().unwrap();
    assert!(
        rules.iter().any(|r| r.as_str().unwrap_or("").contains("100% of cold and lightning")),
        "keystoneRules should explain 100% conversion: {rules:?}"
    );

    // 100% Hit conversion with 20% DoT left (Dawnbreaker style)
    reset_build(
        &engine,
        90,
        "+135% to Fire Resistance\n\
         80% of Cold and Lightning Damage taken as Fire Damage\n\
         20% of Cold and Lightning Damage from Hits taken as Fire Damage",
    );
    let list = findings(&engine);
    let res_findings = find_area(&list, "resistances");
    assert!(
        !res_findings.iter().any(|f| f["severity"] == "high" || f["severity"] == "medium"),
        "100% hit-converted elements must not emit high/medium res warnings: {res_findings:?}"
    );
    assert!(
        res_findings.iter().any(|f| f["severity"] == "low"
            && f["message"].as_str().unwrap_or("").contains("damage over time")),
        "negative DoT-only resistance should emit a low DoT note: {res_findings:?}"
    );

    // Doryani's Prototype: Lightning resistance ignored
    reset_build(
        &engine,
        90,
        "+135% to Fire Resistance\n\
         +135% to Cold Resistance\n\
         -140% to Lightning Resistance\n\
         Lightning Resistance does not affect Lightning Damage taken",
    );
    let list = findings(&engine);
    let res_findings = find_area(&list, "resistances");
    assert!(
        !res_findings.iter().any(|f| f["message"].as_str().unwrap_or("").contains("lightning")),
        "Doryani's Prototype must not warn on lightning resistance: {res_findings:?}"
    );

    // Lowered max resistance cap (Transcendence 60% / Replica Loreweave 70%)
    reset_build(
        &engine,
        90,
        "+130% to all Elemental Resistances\n\
         Your Maximum Resistances are 70%",
    );
    let list = findings(&engine);
    let res_findings = find_area(&list, "resistances");
    assert!(
        !res_findings.iter().any(|f| f["message"].as_str().unwrap_or("").contains("fire")
            || f["message"].as_str().unwrap_or("").contains("cold")
            || f["message"].as_str().unwrap_or("").contains("lightning")),
        "character capped at Replica Loreweave 70% must not warn: {res_findings:?}"
    );

    // Divine Flesh: 50% Elemental taken as Chaos escalates uncapped Chaos resistance
    reset_build(
        &engine,
        90,
        "+135% to all Elemental Resistances\n\
         +80% to Chaos Resistance\n\
         50% of Elemental Damage taken as Chaos Damage",
    );
    let list = findings(&engine);
    let res_findings = find_area(&list, "resistances");
    assert!(
        res_findings.iter().any(|f| f["severity"] == "high"
            && f["message"].as_str().unwrap_or("").contains("taken as chaos")),
        "Divine Flesh with +20% chaos res should escalate chaos warning: {res_findings:?}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_rf_chieftain_keystones_flasks_and_pantheon() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };

    // Pohx RF Chieftain: pseudo-link Elder helmet + negative vs positive net regen + imported pantheon
    reset_build(
        &engine,
        90,
        "+200% to Fire Resistance\n\
         +15% to maximum Fire Resistance\n\
         Modifiers to Fire Resistance also apply to Cold and Lightning Resistances at 50% of their Value\n\
         Modifiers to Maximum Fire Resistance also apply to Maximum Cold and Lightning Resistances",
    );
    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": "Helmet",
                "text": "Rarity: RARE\nElder Crown\nRoyal Burgonet\nElder Item\nSockets: R-R-B-B\nImplicits: 0\n+100 to maximum Life\nSocketed Gems are Supported by Level 20 Burning Damage\nSocketed Gems are Supported by Level 20 Concentrated Effect\nSocketed Gems deal 30% more Elemental Damage"
            }),
        )
        .unwrap();
    let grp = engine
        .call("add_socket_group", &json!({ "slot": "Helmet", "label": "RF" }))
        .unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    for gem in ["Righteous Fire", "Lifetap", "Elemental Focus", "Swift Affliction"] {
        engine
            .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": gem }))
            .unwrap();
    }
    engine.call("set_main_skill", &json!({ "index": gi })).unwrap();

    // Simulate imported XML pantheon field on build without configTab.input set
    engine
        .eval("local b = launch.main.modes.BUILD; b.pantheonMajorGod = 'TheBrineKing'; return true")
        .unwrap();

    let list = findings(&engine);
    assert!(
        find_area(&list, "supports").is_empty(),
        "Elder helmet pseudo-6L RF must not warn about missing supports: {list:?}"
    );
    assert!(
        find_area(&list, "pantheon").is_empty(),
        "Imported build.pantheonMajorGod must satisfy pantheon check: {list:?}"
    );
    assert!(
        find_area(&list, "survivability")
            .iter()
            .any(|f| f["message"].as_str().unwrap_or("").contains("Righteous Fire outburns")),
        "RF with zero regen should warn about net life degen: {list:?}"
    );

    // Add strong regen so RF sustains cleanly
    engine
        .call(
            "set_config",
            &json!({
                "var": "customMods",
                "value": "+200% to Fire Resistance\n+15% to maximum Fire Resistance\nRegenerate 20% of Life per second"
            }),
        )
        .unwrap();
    let list = findings(&engine);
    assert!(
        !find_area(&list, "survivability")
            .iter()
            .any(|f| f["message"].as_str().unwrap_or("").contains("Righteous Fire")),
        "Sustained RF must not warn about degen: {list:?}"
    );

    // The Traitor: empty flask slots are intentional
    reset_build(
        &engine,
        90,
        "Flasks gain 4 Charges per empty Flask Slot every 5 seconds",
    );
    let list = findings(&engine);
    assert!(
        find_area(&list, "flasks").is_empty(),
        "The Traitor must not warn about empty flask slots: {list:?}"
    );

    // Micro-Distillery Belt: 4 flasks filled, Flask 5 disabled
    reset_build(&engine, 90, "");
    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": "Belt",
                "text": "Rarity: RARE\nTest Belt\nMicro-Distillery Belt\nImplicits: 2\nFlasks applied to you have 30% increased Effect\nCan't use Flask in fifth slot"
            }),
        )
        .unwrap();
    for i in 1..=4 {
        engine
            .call(
                "equip_item_raw",
                &json!({
                    "slot": format!("Flask {i}"),
                    "text": "Rarity: NORMAL\nDivine Life Flask"
                }),
            )
            .unwrap();
    }
    let list = findings(&engine);
    assert!(
        find_area(&list, "flasks").is_empty(),
        "Micro-Distillery Belt with 4 flasks filled must not warn about Flask 5: {list:?}"
    );

    // Chaos Inoculation: no chaos warning, ES-only survivability, no life-flask advice
    reset_build(&engine, 80, "Maximum Life becomes 1, Immune to Chaos Damage");
    let list = findings(&engine);
    assert!(
        !find_area(&list, "resistances")
            .iter()
            .any(|f| f["message"].as_str().unwrap_or("").contains("chaos")),
        "CI must not warn about chaos res: {list:?}"
    );
    let surv = find_area(&list, "survivability");
    assert!(
        surv.iter().any(|f| f["message"].as_str().unwrap_or("").contains("Chaos Inoculation")),
        "CI low ES should mention Chaos Inoculation, not life 1: {surv:?}"
    );
    let flasks = find_area(&list, "flasks");
    assert!(
        flasks.iter().all(|f| !f["fix"].as_str().unwrap_or("").to_lowercase().contains("life flask")),
        "CI flask advice must not suggest a life flask: {flasks:?}"
    );

    // Level-gated ascendancy: level 25 must not warn about ascendancy
    reset_build(&engine, 25, "");
    let list = findings(&engine);
    assert!(
        find_area(&list, "ascendancy").is_empty(),
        "Level 25 PoE1 character must not warn about ascendancy: {list:?}"
    );

    // Unique item with reduced attribute requirements must not trigger dead-affix warning
    reset_build(&engine, 80, "");
    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": "Amulet",
                "text": "Rarity: UNIQUE\nAtziri's Foible\nPaua Amulet\nImplicits: 1\n25% increased Mana Regeneration Rate\n+100 to maximum Mana\n100% increased Mana Regeneration Rate\nItems and Gems have 25% reduced Attribute Requirements"
            }),
        )
        .unwrap();
    let list = findings(&engine);
    assert!(
        find_area(&list, "gear").is_empty(),
        "Unique item with reduced attribute requirements must not be flagged as dead affix: {list:?}"
    );

    // Eldritch Battery without MoM: high ES must not hide low life
    reset_build(
        &engine,
        60,
        "Energy Shield protects Mana instead of Life\n\
         +1500 to maximum Energy Shield\n\
         50% less Maximum Life",
    );
    let list = findings(&engine);
    assert!(
        find_area(&list, "survivability")
            .iter()
            .any(|f| f["message"].as_str().unwrap_or("").contains("Eldritch Battery")),
        "EB without MoM and low life must warn: {list:?}"
    );

    // Mind Over Matter with high unreserved mana satisfies survivability pool
    reset_build(
        &engine,
        60,
        "40% of Damage is taken from Mana before Life\n\
         +1200 to maximum Mana\n\
         50% less Maximum Life",
    );
    let list = findings(&engine);
    assert!(
        find_area(&list, "survivability").is_empty(),
        "MoM with high unreserved mana must pass survivability: {list:?}"
    );

    // Optimiser must not force Cold/Lightning res when 100% shifted to Fire
    reset_build(
        &engine,
        90,
        "+135% to Fire Resistance\n\
         +4000 to maximum Life\n\
         50% of Cold and Lightning Damage taken as Fire Damage\n\
         30% of Cold and Lightning Damage taken as Fire Damage\n\
         20% of Cold and Lightning Damage taken as Fire Damage",
    );
    let summary = engine.call("build_summary", &Value::Null).unwrap();
    assert!(
        summary["keystoneRules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.as_str().unwrap_or("").contains("100% of cold and lightning")),
        "build_summary must expose 100% conversion rule: {summary:?}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_campaign_spirit_charms_and_resistances() {
    let Some((engine, user_dir)) = boot_game("poe2", "POE2_ROOT", "pob") else {
        return;
    };

    // Early campaign character (level 18): no ascendancy, supports, spirit, or charm noise
    reset_build(&engine, 18, "");
    let list = findings(&engine);
    assert!(
        find_area(&list, "ascendancy").is_empty(),
        "Level 18 PoE2 character must not warn about ascendancy: {list:?}"
    );
    assert!(
        find_area(&list, "supports").is_empty(),
        "Level 18 PoE2 character must not warn about 4 supports: {list:?}"
    );

    // Endgame single-set character: no weapon-set warning; empty charm scaling skips charm warning;
    // Doryani's lightning resistance ignored; over-reserved spirit triggers high finding.
    reset_build(
        &engine,
        75,
        "+125% to Fire Resistance\n\
         +125% to Cold Resistance\n\
         -100% to Lightning Resistance\n\
         Lightning Resistance does not affect Lightning damage taken\n\
         +40 to Spirit for each of your empty Charm slots",
    );
    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": "Belt",
                "text": "Rarity: NORMAL\nRawhide Belt\nHas 2 Charm Slots"
            }),
        )
        .unwrap();
    let list = findings(&engine);
    assert!(
        find_area(&list, "weapon sets").is_empty(),
        "Single-set PoE2 build must not warn about unused weapon set points: {list:?}"
    );
    assert!(
        find_area(&list, "charms").is_empty(),
        "EmptyCharms scaling must suppress empty charm warning: {list:?}"
    );
    assert!(
        !find_area(&list, "resistances")
            .iter()
            .any(|f| f["message"].as_str().unwrap_or("").contains("lightning")),
        "PoE2 Doryani's must suppress lightning resistance warning: {list:?}"
    );

    // Over-reserved spirit in PoE2 triggers a high-severity finding
    reset_build(&engine, 75, "-80 to Spirit");
    let grp = engine.call("add_socket_group", &json!({ "label": "Spirit" })).unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Herald of Ash" }))
        .unwrap();
    let grp2 = engine.call("add_socket_group", &json!({ "label": "Spirit2" })).unwrap();
    let gi2 = grp2["groupIndex"].as_i64().unwrap();
    engine
        .call("add_gem", &json!({ "groupIndex": gi2, "nameSpec": "Herald of Ice" }))
        .unwrap();
    let list = findings(&engine);
    assert!(
        find_area(&list, "spirit")
            .iter()
            .any(|f| f["severity"] == "high" && f["message"].as_str().unwrap_or("").contains("over-reserved")),
        "Over-reserved spirit must emit a high-severity spirit finding: {list:?}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}
