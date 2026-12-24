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
fn poe2_gem_group_limit_updates_after_mcp_edits() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    let arc_group = r#"<Skill enabled="true" mainActiveSkill="1">
        <Gem nameSpec="Arc" level="15" quality="0" enabled="true" />
    </Skill>"#;
    let xml = format!(
        r#"<PathOfBuilding2>
        <Build className="Sorceress" level="90" mainSocketGroup="1" characterLevelAutoMode="false" targetVersion="0_1" />
        <Skills activeSkillSet="1"><SkillSet id="1">{}</SkillSet></Skills>
        </PathOfBuilding2>"#,
        arc_group.repeat(10)
    );
    engine.call("load_build_xml", &json!({ "xml": xml, "name": "Gem group limit" })).unwrap();

    let has_group_limit_warning = || {
        findings(&engine).iter().any(|finding| {
            finding["message"].as_str().is_some_and(|message| {
                message.contains("Max allowed is 9. You have 10 non-item/non-granted gem groups")
            })
        })
    };
    assert!(has_group_limit_warning(), "ten enabled groups should exceed the limit");

    engine.call("set_socket_group", &json!({ "index": 10, "enabled": false })).unwrap();
    assert!(!has_group_limit_warning(), "disabling the extra group should clear the warning");

    engine.call("set_socket_group", &json!({ "index": 10, "enabled": true })).unwrap();
    assert!(has_group_limit_warning(), "re-enabling the extra group should restore the warning");

    engine.call("remove_socket_group", &json!({ "index": 10 })).unwrap();
    let skills = engine.call("get_skills", &Value::Null).unwrap();
    let own = skills["socketGroups"].as_array().unwrap().iter().filter(|group| group["source"].is_null());
    assert_eq!(own.count(), 9);
    assert!(!has_group_limit_warning(), "removing the extra group should clear the warning");
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_add_socket_group_returns_the_created_group() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    reset_build(&engine, 70, "");
    let first = engine.call("add_socket_group", &json!({ "label": "First" })).unwrap();
    assert_eq!(first["socketGroups"][0]["source"], "Default Attack", "empty hands grant Punch");
    assert_eq!(first["groupIndex"], 2);
    assert_eq!(first["mainSocketGroup"], 2, "the first added group takes over from Punch");
    assert_eq!(first["socketGroups"][1]["label"], "First");

    let second = engine.call("add_socket_group", &json!({ "label": "Second" })).unwrap();
    assert_eq!(second["groupIndex"], 3);
    assert_eq!(second["mainSocketGroup"], 2);
    assert_eq!(second["socketGroups"][2]["label"], "Second");
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_changing_level_refreshes_automatic_boss_level() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    reset_build(&engine, 70, "");
    engine.call("set_config", &json!({ "var": "enemyIsBoss", "value": "Boss" })).unwrap();
    let get_config = || engine.call("get_config", &Value::Null).unwrap();
    let enemy_level = || engine.call("get_sidebar", &Value::Null).unwrap()["enemy"]["level"].clone();
    assert_eq!(get_config()["placeholder"]["enemyLevel"], 70);

    engine.call("set_level", &json!({ "level": 84 })).unwrap();
    assert_eq!(get_config()["placeholder"]["enemyLevel"], 84);
    assert_eq!(enemy_level(), 84);
    engine.call("set_level", &json!({ "level": 95 })).unwrap();
    assert_eq!(get_config()["placeholder"]["enemyLevel"], 95);
    assert_eq!(enemy_level(), 85);

    engine.call("set_config", &json!({ "var": "enemyLevel", "value": 79 })).unwrap();
    engine.call("set_level", &json!({ "level": 80 })).unwrap();
    assert_eq!(get_config()["config"]["enemyLevel"], 79);
    assert_eq!(enemy_level(), 79);
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_merging_a_build_refreshes_automatic_boss_level() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    reset_build(&engine, 70, "");
    engine.call("set_config", &json!({ "var": "enemyIsBoss", "value": "Boss" })).unwrap();
    let xml = r#"<PathOfBuilding2>
        <Build className="Sorceress" level="84" mainSocketGroup="1" characterLevelAutoMode="false" targetVersion="0_1" />
        <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
        <Gem nameSpec="Arc" level="15" quality="0" enabled="true" />
        </Skill></SkillSet></Skills>
        </PathOfBuilding2>"#;
    engine.call("merge_build", &json!({ "xml": xml, "gear": true })).unwrap();
    assert_eq!(engine.call("get_build", &Value::Null).unwrap()["level"], 84);
    let config = engine.call("get_config", &Value::Null).unwrap();
    assert_eq!(config["placeholder"]["enemyLevel"], 84);
    assert_eq!(engine.call("get_sidebar", &Value::Null).unwrap()["enemy"]["level"], 84);
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_item_preview_lists_equipped_items_that_lose_their_requirement() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    let xml = r#"<PathOfBuilding2>
        <Build className="Ranger" level="40" characterLevelAutoMode="false" targetVersion="0_1" />
        </PathOfBuilding2>"#;
    engine.call("load_build_xml", &json!({ "xml": xml, "name": "Requirement preview" })).unwrap();
    let dex_hood = "Rarity: Magic\nAgile Shabby Hood of the Fox\nShabby Hood\n+45 to Dexterity";
    engine.call("equip_item_raw", &json!({ "text": dex_hood, "slot": "Helmet" })).unwrap();
    engine.call("equip_item_raw", &json!({ "text": "Rarity: Normal\nSerpentscale Coat", "slot": "Body Armour" })).unwrap();

    let swap = engine.call("preview_item", &json!({ "text": "Rarity: Normal\nShabby Hood", "slot": "Helmet" })).unwrap();
    assert_eq!(swap["delta"]["Dex"]["from"], 60);
    assert_eq!(swap["delta"]["Dex"]["to"], 15);
    assert_eq!(
        swap["othersShort"],
        json!([{ "slot": "Body Armour", "item": "Serpentscale Coat", "attribute": "Dex", "required": 59, "have": 15 }])
    );
    let same = engine.call("preview_item", &json!({ "text": dex_hood, "slot": "Helmet" })).unwrap();
    assert_eq!(same["othersShort"], json!([]));
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

const POISON_RING: &str = "Rarity: Rare\nPoison Ring\nIron Ring\nItem Level: 80\nImplicits: 0\n100% chance to Poison on Hit\nAdds 10 to 20 Chaos Damage to Spells";

fn load_single_skill(engine: &Engine, game: &str, gem: &str) {
    let (root, class, target) = if game == "poe2" {
        ("PathOfBuilding2", "Sorceress", "0_1")
    } else {
        ("PathOfBuilding", "Shadow", "3_0")
    };
    let xml = format!(
        r#"<{root}>
        <Build className="{class}" level="90" mainSocketGroup="1" characterLevelAutoMode="false" targetVersion="{target}" />
        <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
            <Gem nameSpec="{gem}" level="15" quality="0" enabled="true" />
        </Skill></SkillSet></Skills>
        </{root}>"#
    );
    engine.call("load_build_xml", &json!({ "xml": xml, "name": gem })).unwrap();
}

fn equip_ring(engine: &Engine, text: &str) {
    engine.call("equip_item_raw", &json!({ "text": text, "slot": "Ring 1" })).unwrap();
}

fn preview_ring(engine: &Engine, text: &str) -> Value {
    let state = || {
        json!({
            "xml": engine.call("save_build_xml", &Value::Null).unwrap(),
            "stats": engine.call("get_stats", &Value::Null).unwrap(),
            "undo": engine.eval("return #launch.main.modes.BUILD.itemsTab.undo").unwrap(),
        })
    };
    let before = state();
    let preview = engine.call("preview_item", &json!({ "text": text, "slot": "Ring 1" })).unwrap();
    assert_eq!(state(), before, "a preview must leave the build unchanged");
    preview["delta"].clone()
}

fn damage_stats(engine: &Engine) -> [(&'static str, f64); 3] {
    let stats = engine.call("get_stats", &Value::Null).unwrap()["stats"].clone();
    let poison = stats["TotalPoisonDPS"].as_f64().or(stats["PoisonDPS"].as_f64());
    [
        ("TotalDotDPS", stats["TotalDotDPS"].as_f64().unwrap_or(0.0)),
        ("TotalPoisonDPS", poison.unwrap_or(0.0)),
        ("CombinedAvg", stats["CombinedAvg"].as_f64().unwrap_or(0.0)),
    ]
}

fn assert_preview_matches_equipping(engine: &Engine, text: &str) -> Value {
    let before = damage_stats(engine);
    let delta = preview_ring(engine, text);
    equip_ring(engine, text);
    for (side, stats) in [("from", before), ("to", damage_stats(engine))] {
        for (stat, want) in stats {
            let got = delta[stat][side].as_f64().unwrap_or_else(|| panic!("{stat} missing from {delta}"));
            assert!((got - want).abs() <= want.abs() * 1e-9, "{stat} {side}: {got}, get_stats has {want}");
        }
    }
    delta
}

fn check_damage_over_time_preview(engine: &Engine, game: &str, average_skill: &str) {
    let stronger = format!("{POISON_RING}\n100% increased Damage");

    load_single_skill(engine, game, average_skill);
    let gained = assert_preview_matches_equipping(engine, POISON_RING);
    assert_eq!(gained["TotalPoisonDPS"]["from"].as_f64(), Some(0.0), "{gained}");
    assert!(gained["TotalPoisonDPS"]["to"].as_f64().unwrap() > 0.0, "{gained}");
    assert_preview_matches_equipping(engine, &stronger);
    let lost = assert_preview_matches_equipping(engine, "Rarity: Normal\nIron Ring");
    assert_eq!(lost["TotalPoisonDPS"]["to"].as_f64(), Some(0.0), "{lost}");

    let life = preview_ring(engine, "Rarity: Rare\nLife Ring\nIron Ring\nImplicits: 0\n+50 to maximum Life");
    assert!(life["Life"].is_object(), "{life}");
    for stat in ["TotalDotDPS", "TotalPoisonDPS", "CombinedAvg"] {
        assert!(life.get(stat).is_none(), "{stat} did not change: {life}");
    }

    load_single_skill(engine, game, "Fireball");
    let ignite = preview_ring(engine, "Rarity: Rare\nFire Ring\nIron Ring\nImplicits: 0\n100% increased Fire Damage");
    assert!(ignite["TotalDotDPS"].is_object(), "{ignite}");
    assert!(ignite.get("TotalPoisonDPS").is_none(), "{ignite}");
    let poison = preview_ring(engine, POISON_RING);
    equip_ring(engine, POISON_RING);
    let (_, total) = damage_stats(engine)[1];
    assert!((poison["TotalPoisonDPS"]["to"].as_f64().unwrap() - total).abs() <= total * 1e-9, "{poison}, get_stats has {total}");
    assert!(poison.get("CombinedAvg").is_none(), "{poison}");
}

#[test]
fn poe1_item_preview_reports_damage_over_time() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };
    check_damage_over_time_preview(&engine, "poe1", "Bear Trap");
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_item_preview_reports_damage_over_time() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    check_damage_over_time_preview(&engine, "poe2", "Flameblast");

    load_single_skill(&engine, "poe2", "Flameblast");
    equip_ring(&engine, POISON_RING);
    let stacking = format!("{POISON_RING}\nTargets can be affected by +1 of your Poisons at the same time\n100% increased Damage");
    let stacked = assert_preview_matches_equipping(&engine, &stacking);
    assert!(stacked["TotalPoisonDPS"]["from"].as_f64().unwrap() > 0.0, "{stacked}");

    // A cooldown makes PoB show Flameblast as DPS instead of average damage.
    let cooldown = format!("{POISON_RING}\n+2 seconds to Flameblast and Incinerate Cooldown");
    assert_preview_matches_equipping(&engine, &cooldown);
    let still_rate = preview_ring(&engine, &format!("{cooldown}\n100% increased Damage"));
    assert!(still_rate["TotalDotDPS"].is_object(), "{still_rate}");
    assert!(still_rate.get("CombinedAvg").is_none(), "{still_rate}");
    assert_preview_matches_equipping(&engine, POISON_RING);
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

fn skill_selector_dps(engine: &Engine, group: &Value, field: &str, value: i64) -> (Value, f64) {
    engine.call("set_main_skill_options", &json!({ "groupIndex": group, field: value })).unwrap();
    let skills = engine.call("get_skills", &Value::Null).unwrap();
    let index = group.as_u64().unwrap() as usize - 1;
    let chosen = skills["socketGroups"][index]["skills"][0][field].clone();
    let dps = engine.call("get_stats", &Value::Null).unwrap()["stats"]["CombinedDPS"].as_f64().unwrap();
    (chosen, dps)
}

#[test]
fn poe2_skill_options_choose_a_stat_set_and_reject_out_of_range() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };
    reset_build(&engine, 60, "");
    engine.call("equip_item_raw", &json!({ "text": "Rarity: Normal\nCrude Bow", "slot": "Weapon 1" })).unwrap();
    let group = engine.call("add_socket_group", &json!({})).unwrap()["groupIndex"].clone();
    engine.call("add_gem", &json!({ "groupIndex": group, "nameSpec": "Gas Arrow", "level": 15 })).unwrap();
    engine.call("set_main_skill", &json!({ "index": group })).unwrap();

    let (arrow, arrow_dps) = skill_selector_dps(&engine, &group, "statSet", 1);
    let (explosion, explosion_dps) = skill_selector_dps(&engine, &group, "statSet", 3);
    assert_eq!((arrow, explosion), (json!(1), json!(3)));
    assert!(explosion_dps > arrow_dps, "Explosion {explosion_dps} should out-damage Arrow {arrow_dps}");
    for bad in [json!(4), json!(0), json!(1.5)] {
        let err = engine.call("set_main_skill_options", &json!({ "groupIndex": group, "statSet": bad })).unwrap_err();
        assert!(err.to_string().contains("from 1 to 3 for Gas Arrow"), "{bad}: {err}");
    }
    engine.call("set_main_skill_options", &json!({ "statSet": 2 })).unwrap();
    let skills = engine.call("get_skills", &Value::Null).unwrap();
    let index = group.as_u64().unwrap() as usize - 1;
    assert_eq!(skills["socketGroups"][index]["skills"][0]["statSet"], 2, "no groupIndex means the main skill's group");
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_skill_options_choose_a_skill_part() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };
    reset_build(&engine, 60, "");
    let group = engine.call("add_socket_group", &json!({})).unwrap()["groupIndex"].clone();
    engine.call("add_gem", &json!({ "groupIndex": group, "nameSpec": "Blade Vortex", "level": 15 })).unwrap();
    engine.call("set_main_skill", &json!({ "index": group })).unwrap();

    let (one, one_dps) = skill_selector_dps(&engine, &group, "part", 1);
    let (three, three_dps) = skill_selector_dps(&engine, &group, "part", 3);
    assert_eq!((one, three), (json!(1), json!(3)));
    assert!(three_dps > one_dps, "more blades {three_dps} should out-damage one {one_dps}");
    assert!(engine.call("set_main_skill_options", &json!({ "groupIndex": group, "part": 4 })).is_err());
    drop(engine);
    let _ = std::fs::remove_dir_all(user_dir);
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

#[test]
fn poe2_act1_level14_legality_gates_and_sanity_checks() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };

    reset_build(&engine, 14, "");

    let limits = engine.call("stage_limits", &Value::Null).expect("stage_limits");
    assert_eq!(limits["characterLevel"], 14);
    assert_eq!(limits["maxSkillGemTier"], 5);
    assert_eq!(limits["maxSupportTier"], 1);
    assert_eq!(limits["lineageSupportsAvailable"], false);
    assert_eq!(limits["baseSupportSockets"], 2);
    assert_eq!(limits["maxAscendancyPoints"], 0);
    assert_eq!(limits["expectedQuestSpirit"], 30);

    let sups = engine
        .call("list_gems", &json!({ "onlySupports": true, "limit": 500 }))
        .expect("list_gems supports");
    let sup_rows = sups["gems"].as_array().unwrap();
    assert!(!sup_rows.is_empty());
    for g in sup_rows {
        assert_ne!(g["lineage"], json!(true), "lineage support leaked at lv14: {g:?}");
        assert!(
            g["req_level"].as_i64().unwrap_or(0) <= 14,
            "over-level support leaked at lv14: {g:?}"
        );
        assert_eq!(g["tier"].as_i64(), Some(1), "non-tier-1 support leaked at lv14: {g:?}");
    }

    let grp = engine.call("add_socket_group", &json!({ "label": "Main" })).unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    engine
        .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Lightning Arrow", "strict": true }))
        .expect("tier 1 skill must be allowed at lv14");

    assert!(
        engine
            .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Brutality II", "strict": true }))
            .is_err(),
        "Tier 2 support (req lv16) must be rejected at lv14 in strict mode"
    );
    assert!(
        engine
            .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Atziri's Allure", "strict": true }))
            .is_err(),
        "Lineage support must be rejected at lv14 in strict mode"
    );
    assert!(
        engine
            .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Rain of Arrows", "strict": true }))
            .is_err(),
        "Tier 9 skill (req lv31) must be rejected at lv14 in strict mode"
    );

    let valid = engine
        .call("list_valid_supports", &json!({ "groupIndex": gi }))
        .expect("list_valid_supports");
    let valid_rows = valid["supports"].as_array().unwrap();
    assert!(!valid_rows.is_empty());
    for s in valid_rows {
        assert!(
            s["req_level"].as_i64().unwrap_or(0) <= 14,
            "over-level valid support leaked at lv14: {s:?}"
        );
        assert_eq!(s["tier"].as_i64(), Some(1), "non-tier-1 valid support leaked at lv14: {s:?}");
    }

    engine
        .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Brutality II" }))
        .expect("non-strict add for sanity_check test");
    engine
        .call("select_class", &json!({ "classId": 1, "ascendClassId": 1 }))
        .expect("set ascendancy for sanity_check test");
    let list = findings(&engine);
    assert!(
        find_area(&list, "requirements")
            .iter()
            .any(|f| f["severity"] == "high" && f["message"].as_str().unwrap_or("").contains("Brutality II")),
        "sanity_check must flag Tier 2 support at lv14: {list:?}"
    );
    assert!(
        find_area(&list, "ascendancy")
            .iter()
            .any(|f| f["severity"] == "high" && f["message"].as_str().unwrap_or("").contains("not obtainable")),
        "sanity_check must flag ascendancy chosen at lv14: {list:?}"
    );

    let bases = engine
        .call("list_bases", &json!({ "type": "Bow", "maxLevel": 14 }))
        .expect("list_bases");
    assert!(bases["hiddenByLevel"].as_i64().unwrap_or(0) > 0);
    for b in bases["bases"].as_array().unwrap() {
        let req_lv = b["req"]["level"].as_i64().unwrap_or(0);
        assert!(req_lv <= 14, "over-level base leaked at maxLevel 14: {b:?}");
    }
    let uniques = engine
        .call("item_db_list", &json!({ "db": "unique", "maxLevel": 14, "limit": 50 }))
        .expect("item_db_list");
    assert!(uniques["hiddenByLevel"].as_i64().unwrap_or(0) > 0);
    for u in uniques["items"].as_array().unwrap() {
        let req_lv = u["req"]["level"].as_i64().unwrap_or(0);
        assert!(req_lv <= 14, "over-level unique leaked at maxLevel 14: {u:?}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_act1_level14_legality_gates_and_sanity_checks() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };

    reset_build(&engine, 14, "");

    let limits = engine.call("stage_limits", &Value::Null).expect("stage_limits");
    assert_eq!(limits["characterLevel"], 14);
    assert_eq!(limits["maxAscendancyPoints"], 0);

    let grp = engine.call("add_socket_group", &json!({ "label": "Main" })).unwrap();
    let gi = grp["groupIndex"].as_i64().unwrap();
    assert!(
        engine
            .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Cyclone", "strict": true }))
            .is_err(),
        "PoE1 Cyclone (req lv28) must be rejected at lv14 in strict mode"
    );

    engine
        .call("add_gem", &json!({ "groupIndex": gi, "nameSpec": "Cyclone" }))
        .expect("non-strict add");
    engine
        .call("select_class", &json!({ "classId": 1, "ascendClassId": 1 }))
        .expect("set ascendancy");
    let list = findings(&engine);
    assert!(
        find_area(&list, "requirements")
            .iter()
            .any(|f| f["severity"] == "high" && f["message"].as_str().unwrap_or("").contains("Cyclone")),
        "sanity_check must flag PoE1 Cyclone at lv14: {list:?}"
    );
    assert!(
        find_area(&list, "ascendancy")
            .iter()
            .any(|f| f["severity"] == "high" && f["message"].as_str().unwrap_or("").contains("not obtainable")),
        "sanity_check must flag PoE1 ascendancy at lv14: {list:?}"
    );

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe2_identity_constraints_and_keystone_interactions() {
    let Some((engine, user_dir)) = boot_game("poe2", "POB2_ROOT", "pob") else {
        return;
    };

    reset_build(&engine, 85, "Chaos Inoculation\n+2000 to maximum Energy Shield");
    let sum = engine.call("build_summary", &json!({ "identity": true })).expect("build_summary");
    let dead: Vec<&str> = sum["identity"]["constraints"]["deadStats"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(dead.iter().any(|s| s.contains("Chaos Resistance")), "CI deadStats: {dead:?}");
    assert!(dead.iter().any(|s| s.contains("Bleeding")), "PoE2 CI must list bleeding dead: {dead:?}");
    assert!(dead.iter().any(|s| s.contains("Life Flask")), "pure CI marks life flask dead: {dead:?}");

    reset_build(
        &engine,
        85,
        "Chaos Inoculation\n+2000 to maximum Energy Shield\nLife Recovery from Flasks also applies to Energy Shield",
    );
    let sum_flask = engine.call("build_summary", &json!({ "identity": true })).expect("build_summary");
    let dead_flask: Vec<&str> = sum_flask["identity"]["constraints"]["deadStats"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        !dead_flask.iter().any(|s| s.contains("Life Flask")),
        "CI + Shavronne's Satchel must not mark Life Flask Recovery dead: {dead_flask:?}"
    );
    let rules_text = sum_flask["keystoneRules"].to_string();
    assert!(rules_text.contains("life flask recovery"), "CI rule must name life flask exception: {rules_text}");

    reset_build(
        &engine,
        85,
        "Chaos Inoculation\n+2000 to maximum Energy Shield\n25% of Damage taken bypasses Energy Shield",
    );
    let list = findings(&engine);
    assert!(
        list.iter().any(|f| f["id"] == "anti.ci-bypass" && f["severity"] == "high"),
        "CI + ES bypass without MoM must emit anti.ci-bypass: {list:?}"
    );

    reset_build(&engine, 85, "You have no Spirit");
    let sum_night = engine.call("build_summary", &json!({ "identity": true })).expect("build_summary");
    let dead_night = sum_night["identity"]["constraints"]["deadStats"].to_string();
    assert!(dead_night.contains("Spirit"), "You have no Spirit must mark Spirit dead: {dead_night}");
    let blind = sum_night["identity"]["constraints"]["blindSpots"].to_string();
    assert!(blind.contains("Nightguard"), "Embrace the Night / no Spirit must note Nightguard blind spot: {blind}");

    reset_build(&engine, 85, "Avatar of Fire");
    let avatar = engine.call("build_summary", &json!({ "identity": true })).unwrap();
    assert!(avatar["keystones"].as_array().unwrap().iter().any(|name| name == "Avatar of Fire"));
    let rules = avatar["keystoneRules"].to_string();
    assert!(rules.contains("conversion to Fire"), "Avatar of Fire guidance should account for conversion: {rules}");
    let dead = avatar["identity"]["constraints"]["deadStats"].to_string();
    assert!(dead.contains("Unconverted damage"), "Avatar of Fire dead stats should distinguish unconverted damage: {dead}");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_identity_constraints_and_keystone_interactions() {
    let Some((engine, user_dir)) = boot_game("poe1", "POB1_ROOT", "pob1") else {
        return;
    };

    reset_build(&engine, 90, "Chaos Inoculation\nZealot's Oath\n+4000 to maximum Energy Shield");
    let sum = engine.call("build_summary", &json!({ "identity": true })).expect("build_summary");
    let dead: Vec<&str> = sum["identity"]["constraints"]["deadStats"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(dead.iter().any(|s| s.contains("Chaos Resistance")), "CI deadStats: {dead:?}");
    assert!(dead.iter().any(|s| s.contains("Energy Shield Recharge")), "ZO disables ES recharge: {dead:?}");
    assert!(!dead.iter().any(|s| *s == "Life Regeneration"), "CI + ZO must keep Life Regeneration active: {dead:?}");
    let rules_text = sum["keystoneRules"].to_string();
    assert!(rules_text.contains("NOT bleeding"), "PoE1 CI rule must note bleed is not immune: {rules_text}");
    assert!(rules_text.contains("Zealot's Oath"), "PoE1 CI+ZO must name ZO exception: {rules_text}");

    reset_build(&engine, 90, "Precise Technique\n+4000 to maximum Life");
    let list = findings(&engine);
    assert!(
        list.iter().any(|f| f["id"] == "anti.precise-technique" && f["severity"] == "high"),
        "Precise Technique with Accuracy <= Life must emit anti.precise-technique: {list:?}"
    );

    for (keystone, element) in [
        ("Bitter Frost", "Cold"),
        ("Voracious Flame", "Fire"),
        ("Roiling Tempest", "Lightning"),
    ] {
        reset_build(&engine, 90, keystone);
        let summary = engine.call("build_summary", &json!({ "identity": true })).unwrap();
        assert!(summary["keystones"].as_array().unwrap().iter().any(|name| name == keystone));
        let rules = summary["keystoneRules"].to_string();
        assert!(
            rules.contains(&format!("Can only deal {element} damage:")) && rules.contains("damage types do nothing"),
            "{keystone} should retain the rule for an element restriction without conversion: {rules}"
        );
        let dead = summary["identity"]["constraints"]["deadStats"].to_string();
        assert!(dead.contains(&format!("Non-{element} flat damage and supports")), "{keystone} dead stats: {dead}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}
