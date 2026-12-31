use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn pob_root(env: &str, resource: &str) -> Option<PathBuf> {
    if let Ok(r) = std::env::var(env) {
        return Some(PathBuf::from(r));
    }
    // pob-sync output, checked out beside this crate.
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(resource);

    (local.join("Launch.lua").is_file()).then_some(local)
}

/// Every save by PoB of this chest turns one more of its modifiers into an implicit one.
const DRIFTING_ITEM: &str = "Rarity: UNIQUE\nMorior Invictus\nGrand Regalia\nQuality: 20\nSockets: S S\nRune: Idol of Maxarius\nRune: Carved Cunning\nLevelReq: 65\nImplicits: 0\n\
    300% increased Armour, Evasion and Energy Shield\n+10% to Chaos Resistance per Socket filled\n+45 to maximum Life per Socket filled\n+8% to all Elemental Resistances per Socket filled";

#[test]
fn a_save_for_the_native_engine_leaves_items_alone() {
    let Some(root) = pob_root("POB_ROOT", "pob") else { return };
    let tmp = std::env::temp_dir().join(format!("pob-engine-test-native-save-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");
    engine.call("equip_item_raw", &json!({ "text": DRIFTING_ITEM, "slot": "Body Armour" })).expect("equip_item_raw");
    let item = || {
        let lua = "local item = launch.main.modes.BUILD.itemsTab.items[1] return { item.raw, item:BuildRaw(), #item.implicitModLines, #item.explicitModLines }";
        engine.eval(lua).unwrap()
    };
    let before = item();
    let first = engine.call("save_build_xml", &json!({ "native": true })).unwrap();
    for _ in 0..3 {
        assert_eq!(engine.call("save_build_xml", &json!({ "native": true })).unwrap(), first);
    }
    assert_eq!(item(), before);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn save_after_code_import() {
    check_save("POB_ROOT", "pob");
}

#[test]
fn save_after_code_import_poe1() {
    check_save("POB_ROOT_POE1", "pob1");
}

fn check_save(env: &str, resource: &str) {
    let Some(root) = pob_root(env, resource) else {
        eprintln!("skipping: no PoB data (run pob-sync or set {env})");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("pob-engine-test-{resource}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: tmp.clone(), cache_dir: None, data_dir: None }).expect("boot");

    // The contract is `file: string | null`; an unsaved build reports null.
    let info: Value = engine.call("get_build", &json!(null)).expect("get_build");
    
    assert_eq!(info["file"], json!(null), "unsaved build must report file: null, got {}", info["file"]);

    // Round-trip through PoB code, the way ImportView does.
    let code = engine
        .call("save_build_code", &json!(null))
        .expect("save_build_code")["code"]
        .as_str()
        .expect("code")
        .to_string();

    engine.call("load_build_code", &json!({ "code": code })).expect("load_build_code");

    let info: Value = engine.call("get_build", &json!(null)).expect("get_build");

    assert_eq!(info["file"], json!(null), "a code import leaves the build unsaved, got {}", info["file"]);

    // The Save button's target: write to a path.
    let out = tmp.join("saved.xml");
    let r: Value = engine
        .call("save_build_file", &json!({ "path": out.to_string_lossy(), "snapshot": true }))
        .expect("save_build_file");
    assert_eq!(r["ok"], json!(true), "save_build_file failed: {r}");
    let written = std::fs::read_to_string(&out).expect("saved build file on disk");
    assert_eq!(r["snapshot"]["xml"], written);
    assert_eq!(r["snapshot"]["unsaved"], false);
    assert!(r["snapshot"]["fileModified"].is_number());

    assert!(written.contains("<PathOfBuilding"), "not a PoB document: {written}");

    let before = engine.call("get_build", &Value::Null).unwrap();
    assert_eq!(r["generation"], before["generation"]);
    assert_eq!(r["rev"], before["rev"]);
    let failed_path = tmp.join("missing").join("failed.xml");
    assert!(engine.call("save_build_file", &json!({ "path": failed_path })).is_err());
    let after = engine.call("get_build", &Value::Null).unwrap();
    assert_eq!(after["file"], before["file"]);
    assert_eq!(after["name"], before["name"]);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), written);

    engine.call("set_level", &json!({ "level": 42 })).unwrap();
    let expected = engine.call("get_build", &Value::Null).unwrap();
    assert_ne!(expected["level"], before["level"]);
    let saved = engine.call("save_build_file", &Value::Null).unwrap();
    assert!(saved.get("snapshot").is_none(), "ordinary saves keep the small response");
    let stamp = engine.call("save_build_xml", &Value::Null).unwrap()["fileModified"].clone();
    assert!(stamp.is_number(), "a saved build reports its file stamp, got {stamp}");
    let restore = |file_modified: &Value, unsaved: bool| {
        engine.call("load_build_xml", &json!({
            "xml": written, "path": out, "fileModified": file_modified, "unsaved": unsaved
        })).unwrap()
    };
    assert_eq!(restore(&json!(0), false)["level"], expected["level"], "a clean snapshot gives way to a changed file");
    let kept = restore(&stamp, false);
    assert_eq!(kept["level"], before["level"], "an unchanged file keeps the snapshot");
    assert_eq!(kept["unsaved"], json!(false), "a clean snapshot restores as saved");
    let next = engine.call("save_build_xml", &Value::Null).unwrap();
    assert_eq!((&next["unsaved"], &next["fileModified"]), (&json!(false), &stamp), "the next snapshot stays clean");
    let kept = restore(&json!(0), true);
    assert_eq!(kept["level"], before["level"], "unsaved edits win over a changed file");
    assert_eq!(kept["unsaved"], json!(true), "restored edits stay unsaved");
    let code = engine.call("build_file_code", &json!({ "path": out })).expect("build_file_code")["code"].as_str().expect("code").to_string();
    assert_eq!(engine.call("load_build_code", &json!({ "code": code })).unwrap()["level"], expected["level"], "a saved file's code carries that file");
    std::fs::write(&out, "not a build").unwrap();
    assert!(engine.call("build_file_code", &json!({ "path": out })).is_err(), "a file that is not a build has no code");
    assert_eq!(restore(&json!(0), false)["level"], before["level"], "a broken file falls back to the snapshot");
    assert!(engine.call("save_build_file", &json!({ "path": "relative.xml" })).is_err(), "relative paths are refused");

    let _ = std::fs::remove_dir_all(&tmp);
}
