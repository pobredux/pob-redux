use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn coin(inventory: &str, x: u32, suffix: &str) -> Value {
    json!({
        "id": format!("{inventory}{x}"), "inventoryId": inventory, "x": x, "y": 0, "w": 1, "h": 1, "name": "",
        "typeLine": format!("Prospero's Coin - {suffix}"), "baseType": "Prospero's Coin", "frameType": 1, "ilvl": 60,
        "identified": true, "corrupted": true, "explicitMods": ["20% increased [Attack] Damage"]
    })
}

#[test]
fn an_account_import_equips_both_coins() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-coin-import-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    let equipped = |equipment: Value, jewels: Value| {
        let data = json!({
            "name": "Tester", "class": "Assassin", "level": 60, "league": "Standard",
            "passives": {}, "equipment": equipment, "jewels": jewels, "skills": []
        });
        engine.call("import_character", &json!({ "data": data.to_string(), "name": "Tester" })).unwrap();
        engine
            .eval(
                "local tab = launch.main.modes.BUILD.itemsTab; local out = {}; \
                 for i = 1, 2 do local item = tab.items[tab.slots[\"Prospero's Coin \" .. i].selItemId]; out[i] = item and item.name:match(' %- (.+)') or '' end; return out",
            )
            .unwrap()
    };
    let both = json!(["Back Stab", "Ruin"]);
    assert_eq!(equipped(json!([coin("AssassinCoins", 0, "Back Stab"), coin("AssassinCoins", 1, "Ruin")]), json!([])), both);
    assert_eq!(equipped(json!([coin("AssassinCoin2", 0, "Ruin"), coin("AssassinCoin1", 0, "Back Stab")]), json!([])), both);
    assert_eq!(equipped(json!([]), json!([coin("AssassinCoins", 1, "Ruin"), coin("AssassinCoins", 0, "Back Stab")])), both);
    assert_eq!(equipped(json!([coin("AssassinCoins", 1, "Ruin")]), json!([])), json!(["", "Ruin"]));
    let _ = std::fs::remove_dir_all(&user_dir);
}
