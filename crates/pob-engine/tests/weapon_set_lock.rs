use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-ws-lock-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn find_slot<'a>(slots: &'a Value, name: &str) -> &'a Value {
    slots["slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slot"] == name)
        .unwrap_or_else(|| panic!("slot {name} not found"))
}

#[test]
fn weapon_set_lock_shares_propagates_unlocks_and_persists_in_poe2() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon lock test" }));
    call(&engine, "set_level", json!({ "level": 50 }));

    // Locking empty Weapon 1 or non-weapon slot must error clearly.
    assert!(engine.call("set_weapon_set_lock", &json!({ "slot": "Weapon 1", "locked": true })).is_err());
    assert!(engine.call("set_weapon_set_lock", &json!({ "slot": "Helmet", "locked": true })).is_err());

    // Equip a bow in Set 1 and a shield in Set 2 offhand (incompatible with a 2H mace when locked).
    let bow1 = call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nFirst Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage" }),
    );
    let bow1_id = bow1["itemId"].as_i64().unwrap();

    // Lock Weapon 1 -> both Weapon 1 and Weapon 1 Swap share the exact same itemId.
    let locked = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    let w1 = find_slot(&locked, "Weapon 1");
    let w1s = find_slot(&locked, "Weapon 1 Swap");
    assert_eq!(w1["itemId"], bow1_id);
    assert_eq!(w1s["itemId"], bow1_id);
    assert_eq!(w1["lockedToAllSets"], true);
    assert_eq!(w1s["lockedToAllSets"], true);

    // Replacing Weapon 1 while locked updates Weapon 1 Swap too.
    let bow2 = call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nSecond Bow\nShortbow\nImplicits: 0\nAdds 20 to 35 Physical Damage" }),
    );
    let bow2_id = bow2["itemId"].as_i64().unwrap();
    let after_replace = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_replace, "Weapon 1")["itemId"], bow2_id);
    assert_eq!(find_slot(&after_replace, "Weapon 1 Swap")["itemId"], bow2_id);
    assert_eq!(find_slot(&after_replace, "Weapon 1")["lockedToAllSets"], true);

    // XML round-trip keeps the shared itemId and infers lockedToAllSets automatically.
    let xml = call(&engine, "save_build_xml", Value::Null)["xml"].as_str().unwrap().to_string();
    call(&engine, "load_build_xml", json!({ "xml": xml, "name": "Reloaded" }));
    let reloaded = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&reloaded, "Weapon 1")["itemId"], find_slot(&reloaded, "Weapon 1 Swap")["itemId"]);
    assert_eq!(find_slot(&reloaded, "Weapon 1")["lockedToAllSets"], true);

    // Unlock keeps the same itemId initially, but swapping Set 2 no longer touches Set 1.
    let unlocked = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": false }));
    assert_eq!(find_slot(&unlocked, "Weapon 1")["lockedToAllSets"], false);
    let w1_before = find_slot(&unlocked, "Weapon 1")["itemId"].as_i64().unwrap();
    let set2_bow = call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Rare\nSet2 Bow\nCrude Bow\nImplicits: 0\nAdds 5 to 12 Physical Damage" }),
    );
    let after_split = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_split, "Weapon 1")["itemId"], w1_before);
    assert_eq!(find_slot(&after_split, "Weapon 1 Swap")["itemId"], set2_bow["itemId"]);

    // New build clears session unlock overrides cleanly.
    call(&engine, "new_build", json!({ "name": "Fresh build" }));
    let fresh = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&fresh, "Weapon 1")["lockedToAllSets"], false);

    // Locking a 2H mace in Weapon 1 clears an incompatible shield in Weapon 2 Swap.
    call(&engine, "set_level", json!({ "level": 50 }));
    call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nBig Club\nFelled Greatclub\nImplicits: 0\nAdds 25 to 40 Physical Damage" }),
    );
    call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 2 Swap", "text": "Rarity: Rare\nTest Shield\nSplintered Tower Shield\nImplicits: 0\n+20 to maximum Life" }),
    );
    let cleared_res = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    assert_eq!(find_slot(&cleared_res, "Weapon 2 Swap")["itemId"], 0, "expected incompatible offhand cleared");

    // Unequipping a locked slot clears both Weapon 1 and Weapon 1 Swap.
    call(&engine, "unequip_item", json!({ "slot": "Weapon 1" }));
    let after_unequip = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_unequip, "Weapon 1")["itemId"], 0);
    assert_eq!(find_slot(&after_unequip, "Weapon 1 Swap")["itemId"], 0);

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn weapon_set_lock_rejects_poe1() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 lock check" }));
    assert!(engine.call("set_weapon_set_lock", &json!({ "slot": "Weapon 1", "locked": true })).is_err());
    let slots = call(&engine, "list_slots", Value::Null);
    assert!(find_slot(&slots, "Weapon 1").get("lockedToAllSets").is_none());
    let _ = std::fs::remove_dir_all(user_dir);
}
