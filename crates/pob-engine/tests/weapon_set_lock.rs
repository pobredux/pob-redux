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

    // XML round-trip keeps the shared itemId, infers lockedToAllSets automatically, and writes no custom tags.
    let xml = call(&engine, "save_build_xml", Value::Null)["xml"].as_str().unwrap().to_string();
    assert!(!xml.contains("lockedToAllSets") && !xml.contains("unlockedWeapons"), "XML must remain pure PoB2 format");
    call(&engine, "load_build_xml", json!({ "xml": xml, "name": "Reloaded" }));
    let reloaded = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&reloaded, "Weapon 1")["itemId"], find_slot(&reloaded, "Weapon 1 Swap")["itemId"]);
    assert_eq!(find_slot(&reloaded, "Weapon 1")["lockedToAllSets"], true);

    // Unlock keeps the item in the clicked slot and clears the shared peer slot(s).
    let unlocked = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": false }));
    assert_eq!(find_slot(&unlocked, "Weapon 1")["lockedToAllSets"], false);
    assert_eq!(find_slot(&unlocked, "Weapon 1")["itemId"], bow2_id);
    assert_eq!(find_slot(&unlocked, "Weapon 1 Swap")["itemId"], 0, "unlock must remove shared item from peer slot");
    assert_eq!(unlocked["cleared"], json!(["Weapon 1 Swap"]));

    // Reloading XML after unlock stays unlocked naturally because the peer slot is empty.
    let unlocked_xml = call(&engine, "save_build_xml", Value::Null)["xml"].as_str().unwrap().to_string();
    call(&engine, "load_build_xml", json!({ "xml": unlocked_xml, "name": "Reloaded Unlocked" }));
    let reloaded_unlocked = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&reloaded_unlocked, "Weapon 1")["itemId"], bow2_id);
    assert_eq!(find_slot(&reloaded_unlocked, "Weapon 1 Swap")["itemId"], 0);
    assert_eq!(find_slot(&reloaded_unlocked, "Weapon 1")["lockedToAllSets"], false);

    // Re-lock and unlock from Weapon 1 Swap -> keeps Weapon 1 Swap, clears Weapon 1.
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    let unlocked_swap = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1 Swap", "locked": false }));
    assert_eq!(find_slot(&unlocked_swap, "Weapon 1")["itemId"], 0);
    assert_eq!(find_slot(&unlocked_swap, "Weapon 1 Swap")["itemId"], bow2_id);
    assert_eq!(find_slot(&unlocked_swap, "Weapon 1 Swap")["lockedToAllSets"], false);

    let set2_bow = call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Rare\nSet2 Bow\nCrude Bow\nImplicits: 0\nAdds 5 to 12 Physical Damage" }),
    );
    let after_split = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_split, "Weapon 1")["itemId"], 0);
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

    // Regression: dragging a locked Weapon 1 onto Weapon 1 Swap must NOT unequip both sets.
    let drag_bow = call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nDrag Bow\nCrude Bow\nImplicits: 0\nAdds 12 to 20 Physical Damage" }),
    );
    let drag_id = drag_bow["itemId"].as_i64().unwrap();
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    let after_drag = call(&engine, "move_item", json!({ "itemId": drag_id, "from": "Weapon 1", "to": "Weapon 1 Swap", "copy": false }));
    assert_eq!(find_slot(&after_drag, "Weapon 1")["itemId"], drag_id);
    assert_eq!(find_slot(&after_drag, "Weapon 1 Swap")["itemId"], drag_id);
    assert_eq!(find_slot(&after_drag, "Weapon 1")["lockedToAllSets"], true);

    // Regression: copy-dragging (Ctrl+drag) within a locked family must NOT duplicate the item or replace both sets.
    let items_before = call(&engine, "get_items", Value::Null)["items"].as_array().unwrap().len();
    let after_copy_drag = call(&engine, "move_item", json!({ "itemId": drag_id, "from": "Weapon 1", "to": "Weapon 1 Swap", "copy": true }));
    let items_after = call(&engine, "get_items", Value::Null)["items"].as_array().unwrap().len();
    assert_eq!(items_after, items_before, "copy-drag inside locked family must not duplicate item");
    assert_eq!(find_slot(&after_copy_drag, "Weapon 1")["itemId"], drag_id);
    assert_eq!(find_slot(&after_copy_drag, "Weapon 1 Swap")["itemId"], drag_id);

    // Regression: optimise_gear skips locked Weapon 1 Swap even when both Weapon 1 and Weapon 1 Swap are passed.
    let opt = call(&engine, "optimise_gear", json!({ "slots": ["Weapon 1", "Weapon 1 Swap"], "aim": "damage", "range": 0.5 }));
    let skipped = opt["skipped"].as_array().unwrap();
    assert!(
        skipped.iter().any(|s| s["slot"] == "Weapon 1 Swap" && s["reason"].as_str().unwrap_or("").contains("locked")),
        "expected optimise_gear to skip locked swap slot: {opt}"
    );

    // Regression: copying an item set preserves explicit unlock state (both active and non-active copy).
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": false }));

    // Regression: failed load_build_xml rollback must preserve explicit unlock state.
    assert!(engine.call("load_build_xml", &json!({ "xml": "<PathOfBuilding2><BROKEN" })).is_err());
    let after_bad_xml = call(&engine, "list_slots", Value::Null);
    assert_eq!(
        find_slot(&after_bad_xml, "Weapon 1")["lockedToAllSets"],
        false,
        "failed XML load rollback must preserve unlockedWeapons"
    );

    let copy_info = call(&engine, "copy_item_set", json!({ "title": "Copy Unlocked" }));
    let copy_id = copy_info["activeItemSet"].as_i64().unwrap();
    let copied_slots = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&copied_slots, "Weapon 1")["lockedToAllSets"], false, "copy must preserve unlocked state");
    call(&engine, "select_item_set", json!({ "id": 1 }));
    call(&engine, "delete_item_set", json!({ "id": copy_id }));

    // Unequipping a locked slot clears both Weapon 1 and Weapon 1 Swap.
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    call(&engine, "unequip_item", json!({ "slot": "Weapon 1" }));
    let after_unequip = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_unequip, "Weapon 1")["itemId"], 0);
    assert_eq!(find_slot(&after_unequip, "Weapon 1 Swap")["itemId"], 0);

    // R1: Locking an incompatible offhand (shield) onto a bow swap errors cleanly and preserves state.
    let mace_a = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 1",
        "text": "Rarity: Rare\nMace A\nWooden Club\nImplicits: 0\nAdds 6 to 10 Physical Damage"
    }))["itemId"].as_i64().unwrap();
    let shield_a = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 2",
        "text": "Rarity: Rare\nShield A\nSplintered Tower Shield\nImplicits: 0\n+20 to maximum Life"
    }))["itemId"].as_i64().unwrap();
    let swap_bow = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 1 Swap",
        "text": "Rarity: Rare\nSwap Bow\nCrude Bow\nImplicits: 0\nAdds 8 to 14 Physical Damage"
    }))["itemId"].as_i64().unwrap();
    assert!(engine.call("set_weapon_set_lock", &json!({ "slot": "Weapon 2", "locked": true })).is_err());
    let after_r1 = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_r1, "Weapon 1")["itemId"], mace_a);
    assert_eq!(find_slot(&after_r1, "Weapon 1 Swap")["itemId"], swap_bow);
    assert_eq!(find_slot(&after_r1, "Weapon 2")["itemId"], shield_a);
    assert_eq!(find_slot(&after_r1, "Weapon 2")["lockedToAllSets"], false);

    // R6: Deleting a locked item clears both Weapon 1 and Weapon 1 Swap.
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    let locked_mace_res = call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    assert_eq!(find_slot(&locked_mace_res, "Weapon 1")["itemId"], mace_a, "re-locking must be idempotent");
    assert_eq!(find_slot(&locked_mace_res, "Weapon 1 Swap")["itemId"], mace_a);
    call(&engine, "delete_item", json!({ "itemId": mace_a }));
    let after_del = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&after_del, "Weapon 1")["itemId"], 0);
    assert_eq!(find_slot(&after_del, "Weapon 1 Swap")["itemId"], 0);
    assert_eq!(find_slot(&after_del, "Weapon 1")["lockedToAllSets"], false);

    // R8: Switching active weapon set 1 -> 2 -> 1 preserves lock state and item IDs.
    let keep_bow = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 1",
        "text": "Rarity: Rare\nKeep Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 16 Physical Damage"
    }))["itemId"].as_i64().unwrap();
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    call(&engine, "set_weapon_set", json!({ "set": 2 }));
    let on_set2 = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&on_set2, "Weapon 1")["itemId"], keep_bow);
    assert_eq!(find_slot(&on_set2, "Weapon 1 Swap")["itemId"], keep_bow);
    assert_eq!(find_slot(&on_set2, "Weapon 1")["lockedToAllSets"], true);
    call(&engine, "set_weapon_set", json!({ "set": 1 }));

    // R13/R14: Copying a non-active unlocked item set preserves unlock state; deleting cleans up.
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": false }));
    let set2_id = call(&engine, "create_item_set", json!({ "title": "Set Two Locked" }))["activeItemSet"].as_i64().unwrap();
    call(&engine, "equip_item", json!({ "slot": "Weapon 1", "itemId": keep_bow }));
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    let copy_from_1 = call(&engine, "copy_item_set", json!({ "id": 1, "title": "Copy Non-Active" }));
    let copy_non_active_id = copy_from_1["activeItemSet"].as_i64().unwrap();
    let copied_non_active = call(&engine, "list_slots", Value::Null);
    assert_eq!(find_slot(&copied_non_active, "Weapon 1")["lockedToAllSets"], false);
    call(&engine, "select_item_set", json!({ "id": set2_id }));
    call(&engine, "delete_item_set", json!({ "id": copy_non_active_id }));

    // R16: Dual-wield locked swap on Set 2 updates both sets cleanly.
    let dw_a = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 1",
        "text": "Rarity: Rare\nDW Mace A\nWooden Club\nImplicits: 0\nAdds 7 to 11 Physical Damage"
    }))["itemId"].as_i64().unwrap();
    let dw_b = call(&engine, "equip_item_raw", json!({
        "slot": "Weapon 2",
        "text": "Rarity: Rare\nDW Mace B\nWooden Club\nImplicits: 0\nAdds 9 to 13 Physical Damage"
    }))["itemId"].as_i64().unwrap();
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 1", "locked": true }));
    call(&engine, "set_weapon_set_lock", json!({ "slot": "Weapon 2", "locked": true }));
    call(&engine, "set_weapon_set", json!({ "set": 2 }));
    let after_dw = call(&engine, "move_item", json!({ "itemId": dw_a, "from": "Weapon 1 Swap", "to": "Weapon 2 Swap", "copy": false }));
    assert_eq!(find_slot(&after_dw, "Weapon 1")["itemId"], dw_b);
    assert_eq!(find_slot(&after_dw, "Weapon 1 Swap")["itemId"], dw_b);
    assert_eq!(find_slot(&after_dw, "Weapon 2")["itemId"], dw_a);
    assert_eq!(find_slot(&after_dw, "Weapon 2 Swap")["itemId"], dw_a);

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
