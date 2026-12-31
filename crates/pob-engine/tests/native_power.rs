use std::path::PathBuf;

use pob_engine::hybrid::Hybrid;
use pob_engine::pool::{plan_points, power_scan};
use pob_engine::{EngineConfig, EngineHandle, EnginePool};
use serde_json::{json, Value};

fn root(var: &str, dir: &str) -> Option<PathBuf> {
    let path = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    path.join("Launch.lua").is_file().then_some(path)
}

fn gains(plan: &Value) -> Vec<(i64, f64)> {
    let round = |v: &Value| (v.as_f64().unwrap() * 100.0).round() / 100.0;
    plan["picks"].as_array().unwrap().iter().map(|pick| (pick["cost"].as_i64().unwrap(), round(&pick["gain"]))).collect()
}

#[test]
fn a_native_scan_and_plan_match_pob_in_both_games() {
    std::env::set_var("POB_REDUX_ENGINE", "native");
    for (var, dir) in [("POB_ROOT", "pob"), ("POB1_ROOT", "pob1")] {
        let Some(pob_root) = root(var, dir) else {
            eprintln!("skipping {dir}: no vendored PoB");
            continue;
        };
        let config = EngineConfig { pob_root, user_dir: std::env::temp_dir().join(format!("pob-redux-native-power-{dir}")), cache_dir: None, data_dir: None };
        let (pob, app) = (EngineHandle::spawn(config.clone()), EngineHandle::spawn_with_idle_work(config.clone()));
        for engine in [&pob, &app] {
            engine.wait_ready().unwrap();
            engine.call("new_build", json!({ "name": "Native power", "level": 60 })).unwrap();
        }
        assert!(app.native().is_some_and(|native| native.wait_ready()));

        let pools = [EnginePool::new(config.clone(), 1), EnginePool::new(config, 1)];
        let scans = [(&pob, &pools[0]), (&app, &pools[1])].map(|(engine, pool)| power_scan(engine, pool, Some("Life"), Some(6.0)).unwrap());
        assert!(scans[0]["report"].as_array().is_some_and(|rows| !rows.is_empty()));
        assert_eq!(scans[0]["report"].as_array().map(Vec::len), scans[1]["report"].as_array().map(Vec::len));

        let plans = [(&pob, &pools[0]), (&app, &pools[1])].map(|(engine, pool)| plan_points(engine, pool, "Life", 6).unwrap());
        assert!(!gains(&plans[0]).is_empty());
        assert_eq!(gains(&plans[0]), gains(&plans[1]), "{dir}");
    }
}
