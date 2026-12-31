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

    fn native_sidebar(&self) -> Value {
        self.native.call_strict("get_sidebar", &Value::Null, |m, p| self.pob(m, p)).unwrap()
    }

    fn both(&self, method: &str, params: Value) {
        self.alone.call(method, &params).unwrap();
        self.ask(method, params);
    }

    fn group(&self, gem: &str) -> Value {
        self.both("add_socket_group", json!({ "label": gem }));
        let index = self.alone.eval("return #launch.main.modes.BUILD.skillsTab.socketGroupList").unwrap();
        self.both("add_gem", json!({ "groupIndex": index, "nameSpec": gem, "level": 1 }));
        index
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
            let expected = rows(&pair.alone.call("item_tooltip", &item).unwrap());
            assert!(expected.iter().any(|row| row.contains("Life")), "{expected:?}");
            let native = pair.native.call_strict("item_tooltip", &item, |m, p| pair.pob(m, p)).unwrap();
            for shown in [native, pair.ask("item_tooltip", item.clone())] {
                assert_eq!(rows(&shown), expected, "{}: level {level}", game.id());
                assert!(pair.put_off(), "{}: the tooltip finished the calculation", game.id());
            }
            let preview = json!({ "text": item["raw"], "slot": "Ring 1" });
            assert_eq!(pair.ask("preview_item", preview.clone()), pair.alone.call("preview_item", &preview).unwrap(), "{}: level {level}", game.id());
            assert!(pair.put_off(), "{}: the preview finished the calculation", game.id());
            pair.ask("list_config_options", Value::Null);
            assert_eq!(rows(&pair.ask("item_tooltip", item.clone())), expected, "{}: level {level}, finished", game.id());
        }
    }
}

#[test]
fn a_correction_by_the_put_off_pass_reaches_the_native_engine() {
    for game in games() {
        let Some(pair) = Pair::start("correction", game) else { continue };
        for (corrected, saves) in [(false, 0), (true, 1)] {
            pair.both("set_level", json!({ "level": 40 }));
            pair.native_sidebar();
            pair.corrected.set(corrected);
            pair.native.finish_calculation(|m, p| pair.pob(m, p));
            let before = pair.saves.get();
            pair.native_sidebar();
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
            let short = pair.pob("save_build_xml", &json!({ "native": true })).unwrap();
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
fn the_thorns_group_keeps_its_place_and_stays_the_main_skill() {
    let Some(pair) = Pair::start("thorns", Game::Poe2) else { return };
    let groups = |engine: &Engine| {
        engine.eval("local b, out = launch.main.modes.BUILD, {} for i, g in ipairs(b.skillsTab.socketGroupList) do out[i] = g.source or g.label end return { b.mainSocketGroup, out }").unwrap()
    };
    for index in 0..2 {
        pair.group(["Spark", "Fireball"][index]);
    }
    let plain = pair.put_off();
    pair.both("equip_item", json!({ "slot": "Helmet", "itemId": 0 }));
    assert!(!plain && pair.put_off(), "an edit without Thorns is put off");
    pair.both("equip_item_raw", json!({ "slot": "Body Armour", "text": "Rarity: RARE\nTest Coat\nRusted Cuirass\nImplicits: 0\n20 to 30 Physical Thorns damage" }));
    pair.both("add_socket_group", json!({ "label": "Empty" }));
    let thorns = 1 + groups(&pair.alone)[1].as_array().unwrap().iter().position(|group| group == "Thorns").expect("a Thorns group");
    for (method, params) in [
        ("set_level", json!({ "level": 61 })),
        ("set_main_skill", json!({ "index": thorns })),
        ("set_level", json!({ "level": 62 })),
        ("unequip_item", json!({ "slot": "Body Armour" })),
        ("tree_undo", Value::Null),
        ("equip_item", json!({ "slot": "Body Armour", "itemId": 3 })),
    ] {
        pair.both(method, params);
        assert_eq!(groups(&pair.beside), groups(&pair.alone), "{method}");
        pair.alone.call("get_sidebar", &Value::Null).unwrap();
        pair.ask("get_sidebar", Value::Null);
        assert_eq!(groups(&pair.beside), groups(&pair.alone), "sidebar after {method}");
    }
}

#[test]
fn the_calcs_tab_keeps_the_skill_pob_moved_it_to() {
    for game in games() {
        let Some(pair) = Pair::start("moved", game) else { continue };
        for gem in ["Fireball", "Spark"] {
            pair.group(gem);
        }
        pair.alone.eval("local c = launch.main.modes.BUILD.calcsTab c.input.skill_number = #launch.main.modes.BUILD.skillsTab.socketGroupList return true").unwrap();
        pair.beside.eval("local c = launch.main.modes.BUILD.calcsTab c.input.skill_number = #launch.main.modes.BUILD.skillsTab.socketGroupList return true").unwrap();
        let hide = "local b = launch.main.modes.BUILD held = table.remove(b.skillsTab.socketGroupList) return true";
        let show = "local b = launch.main.modes.BUILD table.insert(b.skillsTab.socketGroupList, held) return true";
        for (step, level) in [(hide, 31), (show, 32)] {
            pair.alone.eval(step).unwrap();
            pair.beside.eval(step).unwrap();
            pair.both("set_level", json!({ "level": level }));
        }
        let read = "local b = launch.main.modes.BUILD return { b.calcsTab.input.skill_number, #b.skillsTab.socketGroupList }";
        let (alone, beside) = (pair.alone.eval(read).unwrap(), pair.beside.eval(read).unwrap());
        assert_ne!(alone[0], alone[1], "{}: PoB moved nothing", game.id());
        assert_eq!(beside, alone, "{}", game.id());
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

fn skipped(pair: &Pair) -> usize {
    pair.beside.eval("local s = __bridge._later.cost.skipped return s and #s or 0").unwrap().as_u64().unwrap() as usize
}

#[test]
fn a_skill_is_left_out_only_while_its_pool_can_pay() {
    for game in games() {
        let Some(pair) = Pair::start("costs", game) else { continue };
        let index = pair.group("Fireball");
        pair.both("set_main_skill", json!({ "index": index }));
        let index = pair.group("Spark");
        let warnings = |edit: &str, params: Value| {
            pair.both(edit, params);
            let expected = pair.alone.call("get_sidebar", &Value::Null).unwrap()["warnings"].clone();
            assert_eq!(pair.ask("get_sidebar", Value::Null)["warnings"], expected, "{}: {edit}", game.id());
            expected.to_string()
        };
        for level in [89, 90] {
            assert!(!warnings("set_level", json!({ "level": level })).contains("Spark"));
        }
        assert!(skipped(&pair) > 0, "{}: every skill was calculated", game.id());
        let lines: &[&str] = if game == Game::Poe2 {
            &["10000% increased Mana Cost of Skills", "+5000 to Total Mana Cost of Skills", "99% reduced Mana Cost Efficiency", "Skills Cost Life instead of 1000000% of Mana Cost"]
        } else {
            &["10000% increased Mana Cost of Skills", "+5000 to Total Mana Cost of Skills", "Skills Cost Life instead of 1000000% of Mana Cost", "10000% increased Cost of Skills"]
        };
        let base = if game == Game::Poe2 { "Rusted Greathelm" } else { "Iron Hat" };
        let mut warned = 0;
        for line in lines {
            let text = format!("Rarity: RARE\nTest Item\n{base}\nImplicits: 0\n{line}");
            pair.both("equip_item_raw", json!({ "slot": "Helmet", "text": text }));
            warned += usize::from(warnings("set_level", json!({ "level": 89 })).contains("Spark"));
            warnings("set_level", json!({ "level": 90 }));
        }
        assert!(warned >= 2, "{}: {warned} of the lines make Spark too expensive", game.id());
        pair.both("unequip_item", json!({ "slot": "Helmet" }));
        pair.both("set_gem", json!({ "groupIndex": index, "gemIndex": 1, "level": 20 }));
        assert!(warnings("set_level", json!({ "level": 1 })).contains("Spark"), "{}: level 1 pays for a level 20 gem", game.id());
    }
}

#[test]
fn impale_sources_are_the_same_after_an_edit_that_left_skills_out() {
    let Some(pair) = Pair::start("impale", Game::Poe2) else { return };
    let text = "Rarity: RARE\nTest Item\nRusted Greathelm\nImplicits: 0\n100% chance to Impale Enemies on Hit";
    pair.both("equip_item_raw", json!({ "slot": "Helmet", "text": text }));
    pair.ask("get_sidebar", Value::Null);
    for gem in ["Lightning Arrow", "Spark", "Ice Shot"] {
        pair.group(gem);
    }
    let read = "local out = {} for i, e in ipairs(launch.main.modes.BUILD.configTab.varControls.impaleSource.list) do out[i] = e.label end return out";
    for level in [70, 80] {
        pair.both("set_level", json!({ "level": level }));
        assert!(skipped(&pair) > 0);
        pair.both("list_config_options", Value::Null);
        let expected = pair.alone.eval(read).unwrap();
        assert!(expected.as_array().unwrap().len() > 2, "{expected}");
        assert_eq!(pair.beside.eval(read).unwrap(), expected);
        assert_eq!(pair.ask("get_skills", Value::Null), pair.alone.call("get_skills", &Value::Null).unwrap());
    }
}

#[test]
fn an_edit_lists_the_skills_of_the_other_weapon_set() {
    let Some(pair) = Pair::start("other-set", Game::Poe2) else { return };
    let main = pair.group("Fireball");
    pair.both("equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": "Rarity: RARE\nTest Swap\nCrude Bow\nImplicits: 0" }));
    let other = pair.group("Berserk").as_f64().unwrap() as u64;
    pair.both("add_gem", json!({ "groupIndex": other, "nameSpec": "Scavenged Plating", "level": 1 }));
    pair.both("set_socket_group", json!({ "index": other, "weaponSets": [2] }));
    pair.both("set_main_skill", json!({ "index": main }));
    let listed = |skills: &Value| skills["socketGroups"].as_array().unwrap().iter().find(|group| group["index"] == other).unwrap()["skills"].as_array().unwrap().len();
    for enabled in [false, true, false] {
        pair.both("set_gem", json!({ "groupIndex": other, "gemIndex": 2, "enabled": enabled }));
        pair.both("get_sidebar", Value::Null);
        let expected = pair.alone.call("get_skills", &Value::Null).unwrap();
        assert_eq!(listed(&expected), 1 + usize::from(enabled));
        assert_eq!(pair.ask("get_skills", Value::Null), expected);
    }
}

#[test]
fn an_edit_ends_on_the_weapon_set_pob_ends_on() {
    let Some(pair) = Pair::start("last-set", Game::Poe2) else { return };
    let main = pair.group("Fireball");
    pair.both("equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": "Rarity: RARE\nTest Swap\nCrude Bow\nImplicits: 0" }));
    let other = pair.group("Berserk");
    pair.both("set_socket_group", json!({ "index": other, "weaponSets": [2] }));
    let last = pair.group("Spark");
    pair.both("set_socket_group", json!({ "index": last, "weaponSets": [1] }));
    pair.both("set_main_skill", json!({ "index": main }));
    let watch = "local calcs = launch.main.modes.BUILD.calcsTab.calcs local init = calcs.initEnv
        calcs.initEnv = function(owner, mode, ...) local out = { init(owner, mode, ...) } if mode == 'MAIN' then __last = out[1].weaponSet end return unpack(out, 1, 4) end return true";
    pair.alone.eval(watch).unwrap();
    pair.beside.eval(watch).unwrap();
    pair.both("set_level", json!({ "level": 70 }));
    assert!(skipped(&pair) > 0);
    assert_eq!(pair.alone.eval("return __last").unwrap(), 1);
    assert_eq!(pair.beside.eval("return __last").unwrap(), 1);
}

#[test]
fn a_skill_left_out_still_has_its_group_corrected() {
    let Some(pair) = Pair::start("chosen", Game::Poe2) else { return };
    let main = pair.group("Fireball");
    let plating = pair.group("Scavenged Plating");
    pair.both("set_main_skill", json!({ "index": main }));
    let chosen = "local out = {} for i, g in ipairs(launch.main.modes.BUILD.skillsTab.socketGroupList) do out[i] = (g.source or g.label) .. ' ' .. tostring(g.mainActiveSkill) end return out";
    for enabled in [false, true] {
        pair.both("set_gem", json!({ "groupIndex": plating, "gemIndex": 1, "enabled": enabled }));
        let expected = pair.alone.eval(chosen).unwrap();
        assert_eq!(expected.to_string().contains("Thorns 1"), enabled, "{expected}");
        assert_eq!(pair.beside.eval(chosen).unwrap(), expected);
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
            // LuaJIT counts its compiled traces, which come and go with timing.
            let heap = || engine.eval("jit.flush() collectgarbage() collectgarbage() return collectgarbage('count')").unwrap().as_f64().unwrap();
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
