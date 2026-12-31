use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-rewards-{game}-{}-{:?}", std::process::id(), std::thread::current().id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    engine.call("new_build", &json!({})).unwrap();
    Some((engine, user_dir))
}

fn taken(engine: &Engine) -> (usize, usize) {
    let state: Value = engine.call("get_campaign_rewards", &json!({})).unwrap();
    let rewards = state["rewards"].as_array().unwrap();
    (rewards.iter().filter(|r| r["taken"] == true).count(), rewards.len())
}

fn reward(engine: &Engine, name: &str) -> Value {
    let state: Value = engine.call("get_campaign_rewards", &json!({})).unwrap();
    state["rewards"].as_array().unwrap().iter().find(|r| r["name"] == name).cloned().unwrap()
}

fn spirit(engine: &Engine) -> f64 {
    engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.Spirit").unwrap().as_f64().unwrap()
}

#[test]
fn a_default_set_of_rewards_starts_every_new_build_and_tree() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    assert_eq!(taken(&engine).0, 0);
    let bare = spirit(&engine);

    let all: Value = engine.call("set_campaign_rewards", &json!({ "taken": "all" })).unwrap();
    let (count, total) = taken(&engine);
    assert_eq!(count, total);
    assert!(all["taken"].as_str().unwrap().starts_with("all "));
    assert_eq!(spirit(&engine) - bare, 110.0);
    assert_eq!(engine.call("get_tree_state", &json!({})).unwrap()["pointsUsed"], 0);

    let relics = reward(&engine, "Clan Relics");
    let second = relics["options"][1]["effect"].as_i64().unwrap();
    assert_ne!(relics["effect"], second);
    let picked = all["taken"].as_str().unwrap().replace(&format!("{}:{}", relics["id"], relics["effect"]), &format!("{}:{second}", relics["id"]));
    engine.call("set_campaign_rewards", &json!({ "taken": picked })).unwrap();
    engine.call("set_app_options", &json!({ "campaignRewards": picked })).unwrap();

    let info: Value = engine.call("new_build", &json!({ "class": "Witch", "level": 1 })).unwrap();
    assert_eq!(info["className"], "Witch");
    assert_eq!(taken(&engine), (total, total));
    assert_eq!(reward(&engine, "Clan Relics")["effect"], second);

    let blank: Value = engine.call("new_build", &json!({})).unwrap();
    assert_eq!(blank["unsaved"], false);
    engine.call("select_class", &json!({ "classId": 1, "ascendClassId": 1 })).unwrap();
    assert_eq!(taken(&engine), (total, total));
    let xml: Value = engine.call("save_build_xml", &json!({})).unwrap();

    engine.call("set_campaign_rewards", &json!({ "taken": "" })).unwrap();
    assert_eq!(taken(&engine).0, 0);
    engine.call("tree_undo", &json!({})).unwrap();
    assert_eq!(taken(&engine), (total, total));
    assert_eq!(reward(&engine, "Clan Relics")["effect"], second);
    engine.call("set_campaign_rewards", &json!({ "taken": "" })).unwrap();

    engine.call("create_spec", &json!({})).unwrap();
    assert_eq!(taken(&engine), (total, total));

    engine.call("set_app_options", &json!({ "campaignRewards": "" })).unwrap();
    engine.call("new_build", &json!({})).unwrap();
    assert_eq!(taken(&engine).0, 0);
    engine.call("load_build_xml", &json!({ "xml": xml["xml"] })).unwrap();
    assert_eq!(taken(&engine), (total, total));
    assert_eq!(reward(&engine, "Clan Relics")["effect"], second);
    let _ = std::fs::remove_dir_all(&user_dir);
}

#[test]
fn opening_a_build_never_adds_the_default_rewards() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    let xml: Value = engine.call("save_build_xml", &json!({})).unwrap();
    engine.call("set_app_options", &json!({ "campaignRewards": "all" })).unwrap();
    engine.call("load_build_xml", &json!({ "xml": xml["xml"] })).unwrap();
    assert_eq!(taken(&engine).0, 0);
    let _ = std::fs::remove_dir_all(&user_dir);
}

#[test]
fn poe1_has_no_reward_nodes() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    engine.call("set_app_options", &json!({ "campaignRewards": "all" })).unwrap();
    engine.call("new_build", &json!({})).unwrap();
    assert_eq!(taken(&engine), (0, 0));
    let _ = std::fs::remove_dir_all(&user_dir);
}
