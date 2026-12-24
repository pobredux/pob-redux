use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::json;

fn pob_root() -> Option<PathBuf> {
    if let Ok(r) = std::env::var("POB_ROOT") {
        return Some(PathBuf::from(r));
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");

    (local.join("Launch.lua").is_file()).then_some(local)
}

const CALCULATE_IN_SET_2: &str = r#"
local build = launch.main.modes.BUILD
local calcs = build.calcsTab.calcs
local env = calcs.initEnv(build, "MAIN", { mainSocketGroup = INDEX, weaponSet = 2 })
local main, listed = env.player.mainSkill, 0
for _, skill in ipairs(env.player.activeSkillList) do
	if skill == main then listed = listed + 1 end
end
local ok, err = pcall(calcs.perform, env)
return { set = env.weaponSet, groupSet = main.socketGroup.usingSkillSet, minion = main.minion ~= nil, listed = listed, error = not ok and tostring(err) or "" }
"#;

#[test]
fn a_minion_main_skill_of_another_weapon_set_calculates() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("pob-engine-other-set-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");
    let call = |method: &str, params| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));

    call("new_build", json!({ "name": "Other set" }));
    call("set_level", json!({ "level": 60 }));
    let index = call("add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call("add_gem", json!({ "groupIndex": index, "nameSpec": "Raging Spirits" }));
    call("set_main_skill", json!({ "index": index }));
    call("set_socket_group", json!({ "index": index, "weaponSets": [1] }));

    let result = engine.eval(&CALCULATE_IN_SET_2.replace("INDEX", &index.to_string())).expect("eval");
    assert_eq!(result, json!({ "set": 2, "groupSet": 1, "minion": true, "listed": 1, "error": "" }));

    drop(engine);
    let _ = std::fs::remove_dir_all(&tmp);
}
