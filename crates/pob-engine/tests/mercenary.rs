use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const RING: &str = "Rarity: Rare\nWorn Loop\nIron Ring\nImplicits: 0\n+30 to maximum Life";
const SPARE: &str = "Rarity: Rare\nSpare Loop\nIron Ring\nImplicits: 0\n+20 to maximum Life";

fn slot<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["slots"].as_array().unwrap().iter().find(|s| s["slot"] == name).unwrap()
}

#[test]
fn worn_items_are_listed_apart_from_the_free_ones() {
    let root = std::env::var_os("POB_REDUX_POB1_ROOT").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1")
    });
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-mercenary-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir, cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({ "name": "Mercenary test" })).unwrap();
    engine.call("add_mercenary", &Value::Null).unwrap();
    let worn = engine.call("equip_item_raw", &json!({ "slot": "Ring 1", "text": RING })).unwrap()["itemId"].clone();
    let shared = engine.call("get_mercenary", &Value::Null).unwrap();
    assert_eq!(shared["sharesItemSet"], true);
    assert_eq!(slot(&shared, "Ring 1")["worn"], json!([]));

    let own = engine.call("set_mercenary", &json!({ "newItemSet": "Mercenary" })).unwrap();
    for name in ["Ring 1", "Ring 2"] {
        assert_eq!(slot(&own, name)["options"], json!([]), "{name}");
        assert_eq!(slot(&own, name)["worn"], json!([worn]), "{name}");
    }
    assert_eq!(slot(&own, "Helmet")["worn"], json!([]));
    assert!(engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "itemId": worn })).is_err());

    let equipped = engine.call("set_mercenary_item", &json!({ "slot": "Ring 1", "text": SPARE })).unwrap();
    let spare = slot(&equipped, "Ring 1")["itemId"].clone();
    assert_eq!(slot(&equipped, "Ring 1")["options"], json!([spare]));
    assert_eq!(slot(&equipped, "Ring 2")["options"], json!([]));

    engine.call("equip_item", &json!({ "slot": "Ring 1", "itemId": 0 })).unwrap();
    let freed = engine.call("get_mercenary", &Value::Null).unwrap();
    assert_eq!(slot(&freed, "Ring 2")["options"], json!([worn]));
    assert_eq!(slot(&freed, "Ring 2")["worn"], json!([]));
}
