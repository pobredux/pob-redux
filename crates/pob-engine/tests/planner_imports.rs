use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use redux_engine::imports::{self, Part};
use serde_json::{Value, json};

const KEEP_PARTS: &str = r#"
local util
for i = 1, 60 do
    local name, value = debug.getupvalue(__bridge.import_maxroll_planner, i)
    if name == "plannerUtil" then util = value end
end
__planner_util = util
util.importAll = function(parts, name)
    for _, part in ipairs(parts) do
        local order = part.dat.gemOrder
        if order then
            local gems = {}
            for i, id in ipairs(order) do gems[i] = id end
            part.dat.gemOrder = { gems = gems, level = order.level }
        end
    end
    return { parts = parts, name = name }
end
return util ~= nil
"#;

/// An empty Lua table does not say whether it is a list.
fn plain(value: &Value) -> Value {
    match value {
        Value::Array(own) if own.is_empty() => Value::Null,
        Value::Array(own) => own.iter().map(plain).collect(),
        Value::Object(own) => {
            let own: serde_json::Map<_, _> = own.iter().map(|(key, value)| (key.clone(), plain(value))).filter(|(_, value)| !value.is_null()).collect();
            if own.is_empty() { Value::Null } else { own.into() }
        }
        Value::Number(own) => json!(own.as_f64()),
        own => own.clone(),
    }
}

fn shown((parts, name): (Vec<Part>, String)) -> Value {
    let parts: Vec<Value> = parts.into_iter().map(|part| json!({ "name": part.name, "level": part.level, "dat": part.file, "problems": part.problems })).collect();
    plain(&json!({ "parts": parts, "name": name }))
}

fn timed(ids: &[(&str, Value)]) -> Vec<Value> {
    ids.iter().map(|(id, levels)| json!({ "id": id, "level_interval": levels })).collect()
}

fn files() -> Vec<Value> {
    let gem = "Metadata/Items/Gems/SkillGemIceNova";
    let path: Vec<Value> = (1..12).map(|at| json!({ "id": format!("n{at}"), "level_interval": [at * 2, if at == 3 { 10 } else { 100 }], "weapon_set": at % 3 })).collect();
    vec![
        json!({ "name": "Act 1 - Titan Warr", "passives": ["n1", "n2"], "skills": [gem] }),
        json!({ "name": "Endgame - Titan Warrior", "passives": timed(&[("n1", json!([1, 40])), ("n2", json!([41, 90]))]), "skills": [{ "id": gem, "level_interval": 12, "support_skills": [{ "id": "s", "level_interval": [30, 60] }] }] }),
        json!({ "name": "Titan: Early", "passives": path, "skills": timed(&[(gem, json!([1, 1])), ("b", json!([2, 50]))]) }),
        json!({ "name": "Titan: Late", "passives": { "wrong": true }, "skills": [], "inventory_slots": [{ "inventory_id": "Helm", "level_interval": [5, 8] }] }),
        json!({ "description": "no name" }),
    ]
}

#[test]
fn planner_files_are_read_as_the_bridge_reads_them() {
    let root = std::env::var_os("POB_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob"));
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping: run pob-sync or set POB_ROOT");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-planner-imports-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    if engine.call("version", &Value::Null).unwrap()["game"] == "poe1" {
        return;
    }
    assert_eq!(engine.eval(KEEP_PARTS).unwrap(), json!(true));
    let lua_text = |text: &str| format!("[==[{text}]==]");

    let files = files();
    let texts: Vec<String> = files.iter().map(Value::to_string).collect();
    for places in [vec![0], vec![4], vec![0, 1], vec![2, 3], vec![0, 2], vec![0, 1, 2, 3, 4]] {
        let labels: Vec<String> = places.iter().map(|at| format!("File {at}")).collect();
        let given: Vec<Value> = places.iter().zip(&labels).map(|(at, label)| json!({ "json": texts[*at], "name": label })).collect();
        let theirs = engine.call("import_game_builds", &json!({ "files": given })).unwrap();
        let own: Vec<(&str, Option<&str>)> = places.iter().zip(&labels).map(|(at, label)| (texts[*at].as_str(), Some(label.as_str()))).collect();
        assert_eq!(shown(imports::planner_files(&own, None).unwrap()), plain(&theirs), "{places:?}");
    }

    let number_of = |id: &str| id.strip_prefix('n')?.parse().ok();
    for text in &texts {
        let (file, _) = imports::read_planner_file(text, None).unwrap();
        let read = format!("local u = __planner_util; local dat = u.parse({}); local ids = {{}}; for i = 1, 20 do ids['n' .. i] = i end; ", lua_text(text));
        let theirs = engine.eval(&format!("{read} local out = {{}}; for i, s in ipairs(u.stages(dat)) do out[i] = {{ from = s.lo, to = s.hi, name = s.name }} end; return out")).unwrap();
        let own: Vec<Value> = imports::stages(&file).into_iter().map(|own| json!({ "from": own.from, "to": own.to, "name": own.name })).collect();
        assert_eq!(plain(&own.into()), plain(&theirs), "{text}");
        for level in [1.0, 9.0, 11.0, 100.0] {
            let theirs = engine.eval(&format!("{read} local path = u.pathFrom(dat, {level}, ids); return {{ found = path ~= nil, path = path }}")).unwrap();
            let own = imports::path_in(&file, level, number_of);
            let steps: Option<Vec<Value>> = own.as_ref().map(|path| {
                let step = |own: &imports::PathStep| if own.remove { json!({ "id": own.id, "remove": true }) } else { json!({ "id": own.id, "set": own.weapon_set }) };
                path.iter().map(step).collect()
            });
            assert_eq!(plain(&json!({ "found": own.is_some(), "path": steps })), plain(&theirs), "{level} {text}");
        }
    }

    let gem = |level: u32| json!({ "gems": [{ "id": "a", "level": level, "quality": 20 }, { "id": "b", "level": 1 }] });
    let planner = json!({
        "profiles": [
            { "name": "Campaign", "class": "DexIntFourb", "level": 100,
              "passives": { "variants": [{ "name": "Tree", "history": [5, { "remove": [5] }, { "add": [6, 7, { "id": 8, "set": 2 }] }, { "id": 9, "set": 1 }, 6], "jewels": { "9": 3 }, "attributes": { "7": 2 } }, { "name": "Blank", "history": [] }] },
              "skills": { "steps": [{ "name": " Act 1 ", "gemOrder": ["a", "b"], "skills": [gem(20)] }, { "name": "Act 2", "buildMetadata": { "minLevel": 16 }, "gemOrder": ["b"], "skills": [gem(20), { "gems": [] }] }, { "name": "Blank", "skills": [] }] },
              "equipment": { "variants": [{ "name": "Early", "buildMetadata": {}, "items": { "Ring": 1, "Helm": 2, "Nothing": 1 } }, { "name": "Later", "buildMetadata": { "minLevel": 14 }, "items": { "Ring2": 1 } }, { "name": "Last", "buildMetadata": { "minLevel": 60 }, "items": { "Coin1": 1 } }, { "name": "Blank", "items": {} }] } },
            { "name": "Endgame", "class": "StrFourb", "ascendancy": "Titan", "level": 92, "skills": { "steps": [{ "name": "Main", "skills": [gem(19)] }] } },
            { "class": "None" }
        ],
        "items": { "1": { "base": "ring" }, "2": { "base": "helmet" }, "3": { "base": "jewel" } }
    });
    let text = planner.to_string();
    for only in [None, Some(0), Some(1), Some(2)] {
        for name in [None, Some("Mine")] {
            let theirs = engine.call("import_maxroll_planner", &json!({ "json": text, "profile": only, "name": name, "link": "https://example.com" })).unwrap();
            assert_eq!(shown(imports::maxroll_planner(&text, Some("https://example.com"), only, name).unwrap()), plain(&theirs), "{only:?} {name:?}");
        }
    }
    assert!(imports::maxroll_planner("{}", None, None, None).is_err());
    assert!(imports::maxroll_planner(&text, None, Some(7), None).is_err());
    assert!(imports::read_planner_file("[1]", None).is_err());
    assert!(imports::read_planner_file("{\"name\":4}", None).is_err());
    let _ = std::fs::remove_dir_all(&user_dir);
}
