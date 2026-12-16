use std::path::PathBuf;
use std::sync::Barrier;

use pob_engine::{EngineConfig, EngineHandle, EnginePool, pool::{power_scan, power_scan_with_fallback}};
use serde_json::json;

#[test]
fn overlapping_power_scans_keep_their_own_stat() {
    let pob_root = std::env::var_os("POB2_ROOT").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob")
    });
    if !pob_root.join("Launch.lua").is_file() {
        eprintln!("skipping: no PoE 2 data at {}", pob_root.display());
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-tree-power-{}", std::process::id()));
    let config = EngineConfig { pob_root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None };
    let engine = EngineHandle::spawn(config.clone());
    engine.wait_ready().unwrap();
    engine.call("load_build_xml", json!({
        "xml": r#"<PathOfBuilding2>
        <Build className="Sorceress" level="90" mainSocketGroup="1" characterLevelAutoMode="false" targetVersion="0_1" />
        <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
        <Gem nameSpec="Arc" level="15" quality="0" enabled="true" />
        </Skill></SkillSet></Skills></PathOfBuilding2>"#
    })).unwrap();
    let pool = EnginePool::new(config.clone(), 2);
    let scan = |stat| power_scan(&engine, &pool, Some(stat), Some(2.0)).unwrap();
    let expected_ehp = scan("TotalEHP");
    let expected_dps = scan("CombinedDPS");

    for _ in 0..3 {
        let start = Barrier::new(2);
        let (ehp, dps) = std::thread::scope(|scope| {
            let ehp = scope.spawn(|| {
                start.wait();
                scan("TotalEHP")
            });
            start.wait();
            let dps = scan("CombinedDPS");
            (ehp.join().unwrap(), dps)
        });
        assert_eq!(ehp["stat"], "TotalEHP");
        assert_eq!(dps["stat"], "CombinedDPS");
        assert_eq!(ehp["report"], expected_ehp["report"]);
        assert_eq!(dps["report"], expected_dps["report"]);
    }

    let unavailable_workers = EnginePool::new(EngineConfig { pob_root: user_dir.join("missing-poe-data"), ..config }, 1);
    assert!(power_scan(&engine, &unavailable_workers, Some("CombinedDPS"), Some(2.0)).is_err());
    let fallback = power_scan_with_fallback(
        &engine, &unavailable_workers, Some("CombinedDPS"), Some(2.0), &|_, _| {}, &|_| {},
    ).unwrap();
    assert_eq!(fallback["stat"], "CombinedDPS");
    assert!(fallback["report"].as_array().is_some_and(|rows| !rows.is_empty()));
    engine.shutdown_and_join();
    drop(pool);
    let _ = std::fs::remove_dir_all(user_dir);
}
