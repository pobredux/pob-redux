use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn pob_root() -> Option<PathBuf> {
    if let Ok(r) = std::env::var("POB_ROOT") {
        return Some(PathBuf::from(r));
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");

    (local.join("Launch.lua").is_file()).then_some(local)
}

fn limits(engine: &Engine) -> (i64, i64, i64) {
    let t: Value = engine.call("get_tree_state", &json!({})).expect("get_tree_state");
    let n = |k: &str| t[k].as_f64().unwrap() as i64;
    (n("pointsAvailableMin"), n("pointsAvailableMax"), n("weaponSetPointsAvailablePerSet"))
}

#[test]
fn optional_passive_points_change_the_limits() {
    let Some(root) = pob_root() else {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("pob-engine-points-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");
    let set = |var: &str, on: bool| engine.call("set_config", &json!({ "var": var, "value": on })).expect("set_config");

    engine.call("set_level", &json!({ "level": 100 })).unwrap();
    assert_eq!(limits(&engine), (123, 124, 24), "the Martyr point counts by default");
    assert_eq!(engine.call("get_build", &Value::Null).unwrap()["points"]["max"].as_f64(), Some(124.0));

    set("martyrPassivePoint", false);
    assert_eq!(limits(&engine), (123, 123, 24));
    set("logbookPassivePoint", true);
    assert_eq!(limits(&engine), (124, 124, 25));
    set("fishPassivePoint", true);
    assert_eq!(limits(&engine), (125, 125, 25));
    set("martyrPassivePoint", true);
    assert_eq!(limits(&engine), (125, 126, 25));

    set("logbookPassivePoint", false);
    set("fishPassivePoint", false);
    engine.call("set_level", &json!({ "level": 40 })).unwrap();
    let on = limits(&engine);
    set("martyrPassivePoint", false);
    assert_eq!(limits(&engine), on, "the Martyr point is out of reach before the endgame");

    drop(engine);
    let _ = std::fs::remove_dir_all(&tmp);
}
