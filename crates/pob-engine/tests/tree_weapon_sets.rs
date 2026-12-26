use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-tree-weapon-sets-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn lua_i64(engine: &Engine, code: &str) -> i64 {
    engine.eval(code).unwrap().as_i64().unwrap()
}

fn list_contains(v: &Value, id: i64) -> bool {
    v.as_array().is_some_and(|arr| arr.iter().any(|x| x.as_i64() == Some(id)))
}

#[test]
fn alloc_node_and_trace_support_weapon_set_passives() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon set passives" }));
    call(&engine, "set_level", json!({ "level": 60 }));

    let first = lua_i64(
        &engine,
        r#"local spec = launch.main.modes.BUILD.spec
        for id, node in pairs(spec.nodes) do
            if not node.alloc and node.path and #node.path == 1 and node.type ~= "Keystone" and node.type ~= "Socket" and not node.containJewelSocket and not node.ascendancyName and not node.isMultipleChoiceVariant and not node.isCampaignReward then
                return id
            end
        end
        error("no adjacent node found")"#,
    );
    let second = lua_i64(
        &engine,
        &format!(
            r#"local spec = launch.main.modes.BUILD.spec
            for id, node in pairs(spec.nodes) do
                if id ~= {first} and not node.alloc and node.path and #node.path == 1 and node.type ~= "Keystone" and node.type ~= "Socket" and not node.containJewelSocket and not node.ascendancyName and not node.isMultipleChoiceVariant and not node.isCampaignReward then
                    return id
                end
            end
            error("no second adjacent node found")"#
        ),
    );

    let cost1 = call(&engine, "alloc_cost", json!({ "id": first, "weaponSet": 1 }));
    assert_eq!(cost1["weaponSet"], 1);
    assert_eq!(cost1["main"], 0);
    assert_eq!(cost1["weaponSetMode"], 1);
    assert!(cost1["blocked"].is_null());

    let path1 = call(&engine, "node_path", json!({ "id": first, "weaponSet": 1 }));
    assert_eq!(path1["weaponSet"], 1);
    assert_eq!(path1["cost"], 1);

    let state = call(&engine, "alloc_node", json!({ "id": first, "weaponSet": 1 }));
    assert!(list_contains(&state["weaponSet1Nodes"], first));
    assert_eq!(state["weaponSet1PointsUsed"], 1);
    assert_eq!(state["weaponSet2PointsUsed"], 0);
    assert_eq!(state["passivePointsSpent"], 1);

    let state = call(&engine, "alloc_trace", json!({ "ids": [second], "weaponSet": 2 }));
    assert!(list_contains(&state["weaponSet2Nodes"], second));
    assert_eq!(state["weaponSet1PointsUsed"], 1);
    assert_eq!(state["weaponSet2PointsUsed"], 1);
    assert_eq!(state["passivePointsSpent"], 1, "a passive point buys a node in each weapon set");

    let keystone = lua_i64(
        &engine,
        r#"local spec = launch.main.modes.BUILD.spec
        for id, node in pairs(spec.nodes) do
            if not node.alloc and node.path and node.type == "Keystone" then
                return id
            end
        end
        error("no keystone found")"#,
    );
    assert!(engine.call("alloc_node", &json!({ "id": keystone, "weaponSet": 1 })).is_err());
    assert!(call(&engine, "alloc_cost", json!({ "id": keystone, "weaponSet": 1 }))["blocked"].is_string());

    for bad in [json!(-1), json!(3), json!(4)] {
        assert!(engine.call("alloc_node", &json!({ "id": first, "weaponSet": bad })).is_err(), "{bad}");
        assert!(engine.call("alloc_cost", &json!({ "id": first, "weaponSet": bad })).is_err(), "{bad}");
        assert!(engine.call("node_path", &json!({ "id": first, "weaponSet": bad })).is_err(), "{bad}");
    }

    // Cross-weapon-set root in alloc_trace is refused (cannot path from set 2 into set 1).
    let next_from_second = lua_i64(
        &engine,
        &format!(
            r#"local spec = launch.main.modes.BUILD.spec
            local s2 = spec.nodes[{second}]
            for _, other in ipairs(s2.linked or {{}}) do
                if not other.alloc and other.pathRoot and other.pathRoot.id == {second} and other.type ~= "Keystone" and other.type ~= "Socket" and not other.containJewelSocket and not other.ascendancyName and not other.isCampaignReward then
                    local only_s2 = true
                    for _, adj in ipairs(other.linked or {{}}) do
                        if adj.alloc and adj.id ~= {second} then only_s2 = false break end
                    end
                    if only_s2 then return other.id end
                end
            end
            error("no neighbor rooted only on second node")"#
        ),
    );
    assert!(engine.call("alloc_trace", &json!({ "ids": [second, next_from_second], "weaponSet": 1 })).is_err());
    assert!(engine.call("alloc_trace", &json!({ "ids": [next_from_second], "weaponSet": 1 })).is_err());
    assert!(call(&engine, "alloc_cost", json!({ "ids": [second, next_from_second], "weaponSet": 1 }))["blocked"].is_string());

    // Promoting a weapon-set node into the main tree raises passivePointsSpent by more than 1 when the other set matches it.
    let next_from_first = lua_i64(
        &engine,
        &format!(
            r#"local spec = launch.main.modes.BUILD.spec
            local s1 = spec.nodes[{first}]
            for _, other in ipairs(s1.linked or {{}}) do
                if not other.alloc and other.pathRoot and other.pathRoot.id == {first} and other.type ~= "Keystone" and other.type ~= "Socket" and not other.containJewelSocket and not other.ascendancyName and not other.isCampaignReward then
                    return other.id
                end
            end
            error("no neighbor rooted on first node")"#
        ),
    );
    let prom_cost = call(&engine, "alloc_cost", json!({ "id": next_from_first, "promote": true }));
    assert_eq!(prom_cost["main"], 1);
    assert_eq!(prom_cost["weaponSetPassivesMoved"], 1);
    assert_eq!(prom_cost["promoteDelta"], 2, "moving set 1 node to main keeps set 2 at 1, raising spent from 1 to 3");
    let promoted = call(&engine, "alloc_node", json!({ "id": next_from_first, "promote": true }));
    assert_eq!(promoted["passivePointsSpent"], 3);

    // Campaign reward nodes stay on the main tree and cannot be assigned to a weapon set.
    let reward = lua_i64(
        &engine,
        r#"local spec = launch.main.modes.BUILD.spec
        for id, node in pairs(spec.nodes) do
            if node.isCampaignReward then return id end
        end
        error("no campaign reward node found")"#,
    );
    assert!(engine.call("alloc_node", &json!({ "id": reward, "weaponSet": 1 })).is_err());
    assert!(call(&engine, "alloc_cost", json!({ "id": reward, "weaponSet": 1 }))["blocked"].is_string());
    assert!(call(&engine, "node_path", json!({ "id": reward, "weaponSet": 1 }))["blocked"].is_string());
    assert_eq!(call(&engine, "node_path", json!({ "id": reward, "weaponSet": 1 }))["path"], json!([]));

    // Asking for an already-allocated node in a different weapon set must fail clearly instead of succeeding as a no-op.
    let err_main_to_1 = engine.call("alloc_node", &json!({ "id": next_from_first, "weaponSet": 1 })).unwrap_err().to_string();
    assert!(err_main_to_1.contains("already allocated in the main tree"), "{err_main_to_1}");
    assert!(engine.call("alloc_trace", &json!({ "ids": [next_from_first], "weaponSet": 1 })).unwrap_err().to_string().contains("the main tree"));
    assert!(call(&engine, "alloc_cost", json!({ "id": next_from_first, "weaponSet": 1 }))["blocked"].as_str().unwrap().contains("the main tree"));
    assert!(call(&engine, "alloc_cost", json!({ "ids": [next_from_first], "weaponSet": 1 }))["blocked"].as_str().unwrap().contains("the main tree"));
    assert!(call(&engine, "node_path", json!({ "id": next_from_first, "weaponSet": 1 }))["blocked"].as_str().unwrap().contains("the main tree"));
    assert!(call(&engine, "alloc_cost", json!({ "id": next_from_first, "weaponSet": 0 }))["blocked"].is_null());

    let err_2_to_1 = engine.call("alloc_node", &json!({ "id": second, "weaponSet": 1 })).unwrap_err().to_string();
    assert!(err_2_to_1.contains("already allocated in weapon set 2"), "{err_2_to_1}");
    assert!(engine.call("alloc_trace", &json!({ "ids": [second], "weaponSet": 1 })).unwrap_err().to_string().contains("weapon set 2"));
    assert!(call(&engine, "alloc_cost", json!({ "id": second, "weaponSet": 1 }))["blocked"].as_str().unwrap().contains("weapon set 2"));
    assert!(call(&engine, "node_path", json!({ "id": second, "weaponSet": 1 }))["blocked"].as_str().unwrap().contains("weapon set 2"));

    let err_2_to_main = engine.call("alloc_node", &json!({ "id": second, "weaponSet": 0 })).unwrap_err().to_string();
    assert!(err_2_to_main.contains("already allocated in weapon set 2"), "{err_2_to_main}");
    assert!(call(&engine, "alloc_cost", json!({ "id": second, "weaponSet": 0 }))["blocked"].as_str().unwrap().contains("weapon set 2"));
    assert!(call(&engine, "alloc_cost", json!({ "ids": [second], "weaponSet": 0 }))["blocked"].as_str().unwrap().contains("weapon set 2"));
    assert!(call(&engine, "node_path", json!({ "id": second, "weaponSet": 0 }))["blocked"].as_str().unwrap().contains("weapon set 2"));
    assert!(call(&engine, "alloc_cost", json!({ "id": second, "weaponSet": 2 }))["blocked"].is_null());
    assert!(call(&engine, "node_path", json!({ "id": second, "weaponSet": 2 }))["blocked"].is_null());

    let state = call(&engine, "get_tree_state", Value::Null);
    assert!(list_contains(&state["weaponSet2Nodes"], second));
    assert!(!list_contains(&state["weaponSet1Nodes"], second));
    assert!(!list_contains(&state["weaponSet1Nodes"], next_from_first));

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn poe1_rejects_weapon_set_node_allocation() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 weapon set check" }));
    let node = lua_i64(
        &engine,
        r#"local spec = launch.main.modes.BUILD.spec
        for id, node in pairs(spec.nodes) do
            if not node.alloc and node.path and #node.path == 1 and not node.ascendancyName then
                return id
            end
        end
        error("no adjacent node found")"#,
    );
    assert!(engine.call("alloc_node", &json!({ "id": node, "weaponSet": 1 })).is_err());
    assert!(engine.call("alloc_trace", &json!({ "ids": [node], "weaponSet": 1 })).is_err());
    assert!(engine.call("alloc_cost", &json!({ "id": node, "weaponSet": 1 })).is_err());
    assert!(engine.call("node_path", &json!({ "id": node, "weaponSet": 1 })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
