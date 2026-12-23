use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const STR: &str = "<rgb(200, 103, 110)>";
const DEX: &str = "<rgb(134, 189, 163)>";
const INT: &str = "<rgb(162, 207, 251)>";

fn maxroll_note(next: &str, recommended: &str) -> String {
    format!(
        "<b>{{<m>{{Allocation Step #3}}}}\r\n<s>{{- }}<i>{{<s>{{Next node: Attribute ({next}{{Attribute}})}}}}\r\n\r\n<b>{{<m>{{Option:}}}}\r\n<s>{{{recommended}{{Attribute}} is recommended}}"
    )
}

#[test]
fn maxroll_colour_notes_choose_the_attribute() {
    let root = std::env::var_os("POB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-game-build-import-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    engine.call("new_build", &json!({})).unwrap();
    let id = engine
        .eval(
            "local spec = launch.main.modes.BUILD.spec; \
             local start = spec.nodes[spec.tree.classes[spec.curClassId].startNodeId]; \
             local seen, queue = { [start.id] = true }, { start }; \
             while #queue > 0 do local node = table.remove(queue, 1); \
             for _, other in ipairs(node.linked) do if not seen[other.id] and not other.ascendancyName then \
             if other.isAttribute then return other.id end; seen[other.id] = true; queue[#queue + 1] = other end end end",
        )
        .unwrap();
    assert!(id.is_number(), "no attribute passive near the class start");
    engine.call("alloc_node", &json!({ "id": id })).unwrap();
    let string_id = engine
        .eval(&format!("return launch.main.modes.BUILD.spec.tree.nodes[{id}].stringId"))
        .unwrap();
    let exported = engine.call("export_game_build", &json!({})).unwrap();
    let file: Value = serde_json::from_str(exported["files"][0]["json"].as_str().unwrap()).unwrap();

    for (next, recommended, expected) in [(INT, DEX, "Dexterity"), (DEX, INT, "Intelligence"), (DEX, STR, "Strength")] {
        let mut file = file.clone();
        let passive = file["passives"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["id"] == string_id)
            .expect("the exported file lists the attribute passive");
        passive["additional_text"] = json!(maxroll_note(next, recommended));
        engine.call("import_game_build", &json!({ "json": file.to_string() })).unwrap();
        let chosen = engine
            .eval(&format!("local o = launch.main.modes.BUILD.spec.hashOverrides[{id}]; return o and o.dn"))
            .unwrap();
        assert_eq!(chosen, expected, "note recommending {expected}");
    }

    let _ = std::fs::remove_dir_all(user_dir);
}
