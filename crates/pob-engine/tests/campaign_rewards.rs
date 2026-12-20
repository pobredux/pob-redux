use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

#[test]
fn small_passive_bonuses_leave_campaign_rewards_alone() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-campaign-rewards-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    engine.call("new_build", &json!({})).unwrap();
    let spirit = || engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.Spirit").unwrap();
    let id = engine
        .eval("for _, n in ipairs(launch.main.modes.BUILD.spec.tree.campaignRewards) do if n.dn == 'Gemcrust Skull' then return n.id end end")
        .unwrap();
    engine.call("alloc_node", &json!({ "id": id })).unwrap();
    assert_eq!(spirit(), 40);

    let taken = engine
        .eval(
            "local spec = launch.main.modes.BUILD.spec; \
             for id, n in pairs(spec.nodes) do if n.dn == 'Hulking Form' then \
             n.alloc, n.allocMode, spec.allocNodes[id] = true, 0, n; return true end end",
        )
        .unwrap();
    assert_eq!(taken, true);
    engine.call("refresh", &Value::Null).unwrap();
    assert_eq!(spirit(), 40);

    let _ = std::fs::remove_dir_all(user_dir);
}
