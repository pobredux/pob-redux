use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const TREE: &str = "1_0";

fn boot(name: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");
    if !root.join("TreeData").join(TREE).join("timeless.lua").is_file() {
        eprintln!("skipping: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-timeless-{name}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

#[test]
fn seeds_match_the_in_game_records() {
    let Some((engine, user_dir)) = boot("records") else { return };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trees/poe2").join(TREE).join("timeless-records.json");
    let records: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let eval = |lua: String| -> Value { engine.eval(&lua).unwrap_or_else(|e| panic!("{lua}: {e}")) };
    let setup = format!(r#"local T = LoadModule("Modules/TimelessJewel"); local tree = main:LoadTree("{TREE}"); local data = tree.timeless;"#);

    for r in records["hidden"].as_array().unwrap() {
        let got = eval(format!("{setup} return T.hiddenValue(data.jewels[{}], data.sockets[{}], {})", r["jewel"], r["socket"], r["seed"]));
        let want = r["value"].as_i64().unwrap().rem_euclid(65536);
        assert_eq!(got.as_f64(), Some(want as f64), "{r}");
    }
    for r in records["notables"].as_array().unwrap() {
        let got = eval(format!(
            "{setup} local out = {{}} for id, to in pairs(T.conquest(data, {}, {}, {})) do if tree.nodes[id].dn == {} then out[#out + 1] = tree.legion.nodesById[to].dn end end return out",
            r["socket"], r["jewel"], r["seed"], r["from"]
        ));
        assert_eq!(got, json!([r["to"]]), "{r}");
    }
    for r in records["overrides"].as_array().unwrap() {
        let placed = r["placed"].as_array().unwrap();
        let names: Vec<String> = placed.iter().map(|p| p[0].to_string().to_lowercase()).collect();
        let got = eval(format!(
            r#"{setup} local out = {{}} for id, to in pairs(T.conquest(data, {}, "abyss", {}, {{ {} }})) do if to:find("Override", 1, true) then out[tree.legion.nodesById[to].dn] = tree.nodes[id].dn end end return out"#,
            r["socket"],
            r["seed"],
            names.join(", ")
        ));
        let want: serde_json::Map<String, Value> = placed.iter().map(|p| (p[0].as_str().unwrap().into(), p[1].clone())).collect();
        assert_eq!(got, Value::Object(want), "{r}");
    }
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn every_notable_a_jewel_makes_has_readable_stats() {
    let Some((engine, user_dir)) = boot("stats") else { return };
    let missing = engine
        .eval(&format!(
            r#"local tree, out = main:LoadTree("{TREE}"), {{}}
            local function check(id)
                local node = tree.legion.nodesById[id]
                if not node or not node.sd[1] or node.sd[1] == "" then out[#out + 1] = id end
            end
            for _, jewel in pairs(tree.timeless.jewels) do for _, entry in ipairs(jewel.pool) do check(entry.id) end end
            for _, override in ipairs(tree.timeless.overrides) do check(override.id) end
            return {{ missing = table.concat(out, ","), overrides = #tree.timeless.overrides }}"#
        ))
        .unwrap();
    assert_eq!(missing, json!({ "missing": "", "overrides": 25 }));
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn a_socketed_jewel_changes_the_tree_and_the_numbers() {
    let Some((engine, user_dir)) = boot("socketed") else { return };
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    call("set_level", json!({ "level": 90 }));
    let result = engine
        .eval(
            r#"local build = launch.main.modes.BUILD
            local spec = build.spec
            spec:AllocNode(spec.nodes[61834])
            local item = new("Item"):Item("Rarity: Unique\nUndying Hate\nTimeless Jewel\nRadius: Very Large\nImplicits: 0\nGlorifying the defilement of 8205 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\n{desecrated}One Conquered Notable Passive Skill becomes Grand Tribute\n{desecrated}One Conquered Notable Passive Skill becomes Ephemeral Contact")
            build.itemsTab:AddItem(item, true)
            build.itemsTab.sockets[61834]:SetSelItemId(item.id)
            spec:BuildAllDependsAndPaths()
            spec:AllocNode(spec.nodes[63659])
            spec:BuildAllDependsAndPaths()
            build.buildFlag = true
            runCallback("OnFrame")
            local tribute = 0
            for _, node in pairs(spec.allocNodes) do tribute = tribute + node.modList:Sum("BASE", nil, "Tribute") end
            return { first = spec.nodes[63659].dn, second = spec.nodes[37688].dn, onNodes = tribute, total = build.calcsTab.mainOutput.Tribute }"#,
        )
        .unwrap();
    assert_eq!(result["first"], "Grand Tribute");
    assert_eq!(result["second"], "Ephemeral Contact");
    assert!(result["onNodes"].as_f64().unwrap() > 0.0, "{result}");
    assert_eq!(result["onNodes"].as_f64(), result["total"].as_f64());
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn tribute_conditions_are_read() {
    let Some((engine, user_dir)) = boot("tribute") else { return };
    let got = engine
        .eval(
            r#"local out = {}
            for i, line in ipairs({ "20% increased Damage if you have at least 100 Tribute", "1% increased Damage per 10 Tribute" }) do
                local mods, rest = modLib.parseMod(line)
                out[i] = { count = mods and #mods or 0, rest = rest or "" }
            end
            return out"#,
        )
        .unwrap();
    assert_eq!(got, json!([{ "count": 1, "rest": "" }, { "count": 1, "rest": "" }]));
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn the_search_agrees_with_a_full_calculation_and_leaves_the_build_alone() {
    let Some((engine, user_dir)) = boot("search") else { return };
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    call("set_level", json!({ "level": 90 }));
    let state = |edit: &str| {
        engine
            .eval(&format!(
                r#"local build = launch.main.modes.BUILD
                {edit}
                build.buildFlag = true
                runCallback("OnFrame")
                local out = build.calcsTab.mainOutput
                local nodes = {{}}
                for id in pairs(build.spec.allocNodes) do nodes[#nodes + 1] = id end
                table.sort(nodes)
                return {{ ehp = out.TotalEHP, life = out.Life, nodes = table.concat(nodes, ","), items = #build.itemsTab.itemOrderList }}"#
            ))
            .unwrap()
    };
    let before = state("build.spec:AllocNode(build.spec.nodes[61834]) build.spec:AllocNode(build.spec.nodes[63659]) build.spec:BuildAllDependsAndPaths()");

    let request = json!({ "jewelType": 1, "socket": 61834, "conqueror": 1, "extra": [] });
    let mut measured = call("timeless_measure_start", request.clone());
    while measured["done"] != true {
        measured = call("timeless_measure_step", json!({ "budgetMs": 200 }));
    }
    let weights = |list: &str, key: &str| -> Vec<Value> {
        measured[list].as_array().unwrap().iter().map(|e| json!({ "id": e["id"], key: e["ehp"] })).collect()
    };
    let mut search = request.clone();
    search["desired"] = Value::Array(weights("effects", "weight"));
    search["loss"] = Value::Array(weights("loss", "weight"));
    search["socketFilter"] = json!(true);
    let mut step = call("timeless_search_start", search);
    while step["done"] != true {
        step = call("timeless_search_step", json!({ "budgetMs": 200 }));
    }
    let found = call("timeless_search_result", json!({ "limit": 3 }));
    let results = found["results"].as_array().unwrap();
    assert!(!results.is_empty(), "{found}");

    let mut exact = request;
    exact["seeds"] = results.iter().map(|r| r["seed"].clone()).collect();
    let exact = call("timeless_measure_seeds", exact);
    for (r, e) in results.iter().zip(exact["results"].as_array().unwrap()) {
        assert_eq!(r["count"].as_u64().unwrap().min(100), r["seeds"].as_array().unwrap().len() as u64, "{r}");
        let (estimate, gain) = (r["weight"].as_f64().unwrap(), e["ehp"].as_f64().unwrap());
        assert!((estimate - gain).abs() < 0.1, "estimate {estimate}, exact {gain}: {r}");
    }
    assert!(results[0]["weight"].as_f64().unwrap() > 0.0, "{found}");
    assert_eq!(state(""), before);
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn abyss_jewels_show_what_the_tree_gets() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1");
    if !root.with_file_name("pob1-data").join("Data/TimelessJewelData/AbyssUlaman.zip.part0").is_file() {
        eprintln!("skipping: no PoE1 timeless jewel data");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-timeless-abyss-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    let call = |method: &str, params: Value| engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"));
    call("new_build", json!({}));
    call("set_level", json!({ "level": 90 }));
    engine
        .eval("local spec = launch.main.modes.BUILD.spec for _, id in ipairs({ 61834, 25411 }) do spec:AllocNode(spec.nodes[id]) end spec:BuildAllDependsAndPaths() return true")
        .unwrap();
    for (jewel, seed) in [(7, 100), (8, 101), (9, 101), (10, 100), (11, 100)] {
        let request = json!({ "jewelType": jewel, "socket": 61834, "conqueror": 1, "seed": seed, "equip": true });
        let shown = call("timeless_seed", request.clone());
        let added = call("timeless_add_seed", request);
        assert_eq!(added["socketed"], true, "{added}");
        let mut changed = 0;
        for node in shown["nodes"].as_array().unwrap().iter().filter(|n| n["allocated"] == true) {
            let text = engine
                .eval(&format!("return table.concat(launch.main.modes.BUILD.spec.nodes[{}].sd, '\\n')", node["id"]))
                .unwrap();
            for line in node["stats"].as_array().unwrap() {
                let line = line.as_str().unwrap();
                assert!(text.as_str().unwrap().contains(line), "jewel {jewel}: {line} is not in {text}");
                assert!(!line.contains("-1") || !line.contains("reduced"), "{line}");
            }
            changed += 1;
        }
        assert!(changed > 3, "jewel {jewel}: {shown}");
    }
    let _ = std::fs::remove_dir_all(user_dir);
}
