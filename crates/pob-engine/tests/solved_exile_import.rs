use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const BOOTS: &str = r#"<Items activeItemSet="1"><Item id="1">
Rarity: RARE
Carrion Slippers
Sekhema Sandals
Item Level: 82
Sockets: S
Rune ID: Metadata/Items/SoulCores/RuneColdGreater
LevelReq: 80
Implicits: 1
{enchant}{rune}{augment:Rune}{stats:{&quot;base_cold_damage_resistance_%&quot;:18}}+18% to Cold Resistance
+35% to Cold Resistance
</Item><ItemSet id="1"><Slot name="Boots" itemId="1"/></ItemSet></Items>"#;

#[test]
fn runes_in_a_solved_exile_code_count() {
    let root = std::env::var("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: no PoB data (run pob-sync or set POB_ROOT)");
        return;
    }
    let tmp = std::env::temp_dir().join(format!("pob-engine-test-solved-exile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");
    let xml = format!(r#"<PathOfBuilding2><Build level="90" className="Monk" ascendClassName="None" targetVersion="0_1"/>{BOOTS}</PathOfBuilding2>"#);
    engine.call("load_build_xml", &json!({ "xml": xml })).expect("load");

    let boots: Value = engine
        .eval(
            "local b = launch.main.modes.BUILD.itemsTab; local i = b.items[b.slots.Boots.selItemId]
             local total = 0
             for _, m in ipairs(i.modList) do if m.name == 'ColdResist' then total = total + m.value end end
             return { cold = total, rune = i.runes[1], explicits = #i.explicitModLines }",
        )
        .expect("eval");
    assert_eq!(boots, json!({ "cold": 53, "rune": "Greater Glacial Rune", "explicits": 1 }));
    let _ = std::fs::remove_dir_all(&tmp);
}
