use std::cell::Cell;
use std::path::PathBuf;

use pob_engine::hybrid::Hybrid;
use pob_engine::{Engine, EngineConfig, Game};
use redux_core::parse_build_xml;
use serde_json::{json, Value};

struct Pair {
    alone: Engine,
    beside: Engine,
    native: Hybrid,
    saves: Cell<usize>,
    corrected: Cell<bool>,
}

impl Pair {
    fn start(name: &str, game: Game) -> Option<Self> {
        let (var, dir) = if game == Game::Poe2 { ("POB_ROOT", "pob") } else { ("POB1_ROOT", "pob1") };
        let root = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if !root.join("Launch.lua").is_file() {
            eprintln!("skipping {}: no vendored PoB", game.id());
            return None;
        }
        let boot = |side: &str| {
            let user_dir = std::env::temp_dir().join(format!("pob-redux-put-off-{name}-{side}-{}", game.id()));
            Engine::boot(EngineConfig { pob_root: root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap()
        };
        let native = Hybrid::start(game, &root);
        assert!(native.wait_ready());
        let pair = Self { alone: boot("alone"), beside: boot("beside"), native, saves: Cell::new(0), corrected: Cell::new(false) };
        pair.both("new_build", json!({ "name": "Put off", "level": 60 }));
        let helmet = if game == Game::Poe2 { "Rusted Greathelm" } else { "Iron Hat" };
        for (slot, base, line) in [("Weapon 1", "Crude Bow", "Adds 10 to 20 Physical Damage"), ("Helmet", helmet, "+50 to maximum Life")] {
            let text = format!("Rarity: RARE\nTest Item\n{base}\nImplicits: 0\n{line}");
            pair.both("equip_item_raw", json!({ "slot": slot, "text": text }));
        }
        Some(pair)
    }

    fn pob(&self, method: &str, params: &Value) -> pob_engine::Result<Value> {
        self.saves.set(self.saves.get() + usize::from(method == "save_build_xml"));
        let mut answer = self.beside.call(method, params)?;
        if method == "finish_calculation" && self.corrected.get() {
            answer["changed"] = json!(true);
        }
        Ok(answer)
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        self.native.call(method, &params, |m, p| self.pob(m, p)).unwrap()
    }

    fn both(&self, method: &str, params: Value) {
        self.alone.call(method, &params).unwrap();
        self.ask(method, params);
    }

    fn put_off(&self) -> bool {
        self.beside.eval("return rawget(launch.main.modes.BUILD.calcsTab, 'calcsOutput') == nil").unwrap() == true
    }
}

fn games() -> [Game; 2] {
    [Game::Poe2, Game::Poe1]
}

#[test]
fn a_put_off_calculation_is_finished_before_anything_reads_it() {
    for game in games() {
        let Some(pair) = Pair::start("finish", game) else { continue };
        let read = "local out = {} for k, v in pairs(launch.main.modes.BUILD.calcsTab.calcsOutput) do if type(v) == 'number' then out[k] = v end end return out";
        for level in [30, 80] {
            pair.both("set_level", json!({ "level": level }));
            assert!(pair.put_off(), "{}: the edit calculated everything", game.id());
            pair.ask("get_sidebar", Value::Null);
            assert!(pair.put_off(), "{}: the sidebar finished the calculation", game.id());
            assert_eq!(pair.alone.eval(read).unwrap(), pair.beside.eval(read).unwrap(), "{}: a direct read is stale", game.id());

            pair.both("set_level", json!({ "level": level + 1 }));
            let reads = pair.beside.call("finish_calculation", &Value::Null).unwrap()["reads"].clone();
            pair.both("set_level", json!({ "level": level + 2 }));
            pair.ask("list_config_options", Value::Null);
            assert!(!pair.put_off() && !pair.native.has_put_off(), "{}: a method outside the list ran before the calculation", game.id());
            assert_eq!(pair.beside.call("finish_calculation", &Value::Null).unwrap()["reads"], reads, "{}: something read a put-off value", game.id());
            assert_eq!(pair.alone.eval(read).unwrap(), pair.beside.eval(read).unwrap());
        }
    }
}

#[test]
fn a_tooltip_right_after_an_edit_shows_the_edited_build() {
    let rows = |tooltip: &Value| -> Vec<String> {
        tooltip["lines"].as_array().unwrap().iter().filter_map(|line| line["text"].as_str().map(String::from)).collect()
    };
    for game in games() {
        let Some(pair) = Pair::start("tooltip", game) else { continue };
        pair.beside.eval("local C = __bridge._compare local after = C.after C.after = function(o, f, b) return after(o, f, b, 'refused') end return true").unwrap();
        let item = json!({ "raw": "Rarity: RARE\nTest Loop\nIron Ring\nImplicits: 0\n+40 to maximum Life", "slot": "Ring 1" });
        for level in [30, 80] {
            pair.both("set_level", json!({ "level": level }));
            assert!(pair.put_off());
            let shown = rows(&pair.ask("item_tooltip", item.clone()));
            assert_eq!(shown, rows(&pair.alone.call("item_tooltip", &item).unwrap()), "{}: level {level}", game.id());
            assert!(shown.iter().any(|row| row.contains("Life")), "{shown:?}");
        }
    }
}

#[test]
fn a_correction_by_the_put_off_pass_reaches_the_native_engine() {
    for game in games() {
        let Some(pair) = Pair::start("correction", game) else { continue };
        for (corrected, saves) in [(false, 0), (true, 1)] {
            pair.both("set_level", json!({ "level": 40 }));
            pair.ask("get_sidebar", Value::Null);
            pair.corrected.set(corrected);
            pair.native.finish_calculation(|m, p| pair.pob(m, p));
            let before = pair.saves.get();
            pair.ask("get_sidebar", Value::Null);
            assert_eq!(pair.saves.get() - before, saves, "{}: corrected {corrected}", game.id());
        }
    }
}

#[test]
fn a_new_selection_counts_as_a_correction() {
    for game in games() {
        let Some(pair) = Pair::start("selection", game) else { continue };
        pair.ask("add_socket_group", json!({ "label": "Test" }));
        let forget = "launch.main.modes.BUILD.calcsTab.input.skill_number = 9 return true";
        pair.ask("set_level", json!({ "level": 41 }));
        pair.beside.eval(forget).unwrap();
        assert_eq!(pair.beside.call("finish_calculation", &Value::Null).unwrap()["changed"], true, "{}", game.id());
        pair.ask("set_level", json!({ "level": 42 }));
        assert_eq!(pair.beside.call("finish_calculation", &Value::Null).unwrap()["changed"], false, "{}", game.id());

        pair.ask("set_level", json!({ "level": 43 }));
        pair.beside.eval(forget).unwrap();
        pair.beside.eval("return launch.main.modes.BUILD.calcsTab.calcsOutput.Life").unwrap();
        assert_eq!(pair.beside.call("finish_calculation", &Value::Null).unwrap()["changed"], true, "{}: a direct read hid the correction", game.id());
    }
}

#[test]
fn the_short_save_and_sidebar_hold_the_same_build() {
    for game in games() {
        let Some(pair) = Pair::start("save", game) else { continue };
        let edits = [("set_level", json!({ "level": 50 })), ("set_level", json!({ "level": 20 })), ("unequip_item", json!({ "slot": "Helmet" })), ("set_enemy", json!({ "boss": "Pinnacle" })), ("set_enemy", json!({ "boss": "None", "penalty": 0 }))];
        for (method, params) in edits {
            pair.both(method, params);
            let short = pair.pob("save_build_xml", &json!({ "reuseItems": true, "native": true })).unwrap();
            let read = |xml: &Value| {
                let mut build = parse_build_xml(xml["xml"].as_str().unwrap()).unwrap();
                build.player_stats.clear();
                format!("{build:?}")
            };
            assert_eq!(read(&short), read(&pair.alone.call("save_build_xml", &Value::Null).unwrap()), "{} {method}", game.id());
            let (a, b) = (pair.alone.call("get_sidebar", &Value::Null).unwrap(), pair.pob("get_sidebar", &json!({ "native": true })).unwrap());
            assert_eq!((&a["rows"], &a["enemy"], &a["notCounted"]), (&b["rows"], &b["enemy"], &b["notCounted"]), "{} {method}", game.id());
        }
    }
}

#[test]
fn an_edit_keeps_the_item_limit_warnings() {
    let Some(pair) = Pair::start("warnings", Game::Poe2) else { return };
    pair.both("add_socket_group", json!({ "label": "Crowded" }));
    let index = pair.alone.eval("return #launch.main.modes.BUILD.skillsTab.socketGroupList").unwrap();
    for gem in ["Spark", "Aftershock I", "Brutality I", "Heft", "Close Combat I", "Bleed I", "Maim", "Rage I", "Magnified Area I"] {
        pair.both("add_gem", json!({ "groupIndex": index, "nameSpec": gem }));
    }
    for level in [61, 62] {
        pair.both("set_level", json!({ "level": level }));
        let warnings = |sidebar: Value| sidebar["warnings"].clone();
        let expected = warnings(pair.alone.call("get_sidebar", &Value::Null).unwrap());
        assert!(expected.to_string().contains("too many gems"), "{expected}");
        assert_eq!(warnings(pair.ask("get_sidebar", Value::Null)), expected);
    }
}

#[test]
fn a_build_opened_after_a_put_off_edit_shows_its_own_numbers() {
    for game in games() {
        let Some(pair) = Pair::start("open", game) else { continue };
        let rows = |sidebar: Value| -> Vec<Value> { sidebar["rows"].as_array().unwrap().iter().map(|row| json!([row["stat"], row["rhs"]])).collect() };
        let first = pair.alone.call("save_build_xml", &Value::Null).unwrap()["xml"].clone();
        pair.both("set_level", json!({ "level": 90 }));
        let second = pair.alone.call("save_build_xml", &Value::Null).unwrap()["xml"].clone();
        for xml in [&first, &second, &first] {
            pair.both("set_level", json!({ "level": 30 }));
            assert!(pair.put_off());
            pair.both("load_build_xml", json!({ "xml": xml, "name": "Opened" }));
            assert!(!pair.put_off());
            assert_eq!(rows(pair.ask("get_sidebar", Value::Null)), rows(pair.alone.call("get_sidebar", &Value::Null).unwrap()), "{}", game.id());
        }
    }
}

#[test]
fn repeated_edits_keep_no_more_memory_than_pob_alone() {
    for game in games() {
        let Some(pair) = Pair::start("heap", game) else { continue };
        let grown = |engine: &Engine, edit: &dyn Fn(&str, Value)| {
            let heap = || engine.eval("collectgarbage() collectgarbage() return collectgarbage('count')").unwrap().as_f64().unwrap();
            engine.call("idle_step", &json!({ "hold": true })).unwrap();
            let run = |times: u32| {
                (0..times).for_each(|n| {
                    edit("set_level", json!({ "level": 40 + n % 2 }));
                    edit("get_sidebar", Value::Null);
                })
            };
            run(10);
            let before = heap();
            run(100);
            heap() - before
        };
        let alone = grown(&pair.alone, &|method, params| drop(pair.alone.call(method, &params).unwrap()));
        let beside = grown(&pair.beside, &|method, params| drop(pair.ask(method, params)));
        assert!(beside < alone.max(0.0) + 1024.0, "{}: {beside} KB, PoB alone {alone} KB", game.id());
    }
}
