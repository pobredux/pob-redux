use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig, Game};
use serde_json::{json, Value};

fn boot(name: &str, game: Game) -> Option<Engine> {
    let (var, dir) = if game == Game::Poe2 { ("POB_ROOT", "pob") } else { ("POB1_ROOT", "pob1") };
    let pob_root = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    if !pob_root.join("Launch.lua").is_file() {
        eprintln!("skipping {}: no vendored PoB", game.id());
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-redux-compare-{name}-{}", game.id()));
    let engine = Engine::boot(EngineConfig { pob_root, user_dir, cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({ "name": "Compare", "level": 60 })).unwrap();
    Some(engine)
}

/// Reads stats after a change of Ring 1. PoB has `own` before and `pob` after it; `answer` also counts PoB's calculations.
fn after(engine: &Engine, own: &str, pob: &str, base: &str, change: &str, reads: &str) -> Value {
    engine
        .eval(&format!(
            "local C, tab = __bridge._compare, launch.main.modes.BUILD.calcsTab
            local kept, calculate = tab.mainOutput, C.pobCalculator
            C.calculations = 0
            tab.mainOutput = setmetatable({own}, {{ __index = kept }})
            C.pobCalculator = function() return function() return {pob} end end
            local lists = {{ changed = {{}}, lost = {{}}, same = {{}}, gone = {{}}, leftOut = {{}}, scaled = {{}} }}
            local change = {change}
            if type(change) == 'table' then for name, list in pairs(lists) do change[name] = change[name] or list end change = {{ player = change }} end
            local ok, out = pcall(function()
                local result, out = C.after({{ repSlotName = 'Ring 1' }}, false, {{ player = {base} }}, change), {{}}
                for _, stat in ipairs({reads}) do out[stat] = result[stat] == nil and 'none' or result[stat] end
                out.calculations = C.calculations
                return out
            end)
            tab.mainOutput, C.pobCalculator = kept, calculate
            if not ok then error(out, 0) end
            return out"
        ))
        .unwrap()
}

#[test]
fn a_native_number_counts_only_where_both_engines_start_from_the_same() {
    let Some(engine) = boot("agree", Game::Poe2) else { return };
    let change = "{ changed = { Life = 1100, Mana = 900 } }";
    let got = after(&engine, "{ Life = 1000, Mana = 500 }", "{ Life = 1111, Mana = 555 }", "{ Life = 1000, Mana = 800 }", change, "{ 'Life' }");
    assert_eq!(got, json!({ "Life": 1100, "calculations": 0 }));
    let got = after(&engine, "{ Life = 1000, Mana = 500 }", "{ Life = 1111, Mana = 555 }", "{ Life = 1000, Mana = 800 }", change, "{ 'Mana' }");
    assert_eq!(got, json!({ "Mana": 555, "calculations": 1 }));
}

#[test]
fn a_difference_never_mixes_two_engines() {
    let Some(engine) = boot("shift", Game::Poe2) else { return };
    let (own, pob, base) = ("{ Life = 1000 }", "{ Life = 1200 }", "{ Life = 1004 }");
    let shown = engine.eval(&format!("return __bridge._compare.start({own}, {base}).Life")).unwrap();
    assert_eq!(shown, 1004);
    assert_eq!(after(&engine, own, pob, base, "{ lost = { 'Life' } }", "{ 'Life' }")["Life"], 1204);
    assert_eq!(after(&engine, own, pob, base, "'refused'", "{ 'Life' }")["Life"], 1204);
    assert_eq!(after(&engine, own, pob, base, "{}", "{ 'Life' }"), json!({ "Life": 1004, "calculations": 0 }));
}

#[test]
fn stats_pob_has_equal_stay_equal() {
    let Some(engine) = boot("equal", Game::Poe2) else { return };
    let (own, pob, base) = ("{ TotalDPS = 1000, CombinedDPS = 1000 }", "{ TotalDPS = 1200, CombinedDPS = 1200 }", "{ TotalDPS = 1004, CombinedDPS = 1000 }");
    let got = after(&engine, own, pob, base, "'refused'", "{ 'CombinedDPS', 'TotalDPS' }");
    assert_eq!(got["CombinedDPS"], got["TotalDPS"], "{got}");
}

#[test]
fn a_skill_that_cannot_be_used_keeps_no_number() {
    let Some(engine) = boot("gone", Game::Poe2) else { return };
    let got = after(&engine, "{ TotalDPS = 1000 }", "{}", "{ TotalDPS = 1000 }", "{ gone = { 'TotalDPS' } }", "{ 'TotalDPS' }");
    assert_eq!(got, json!({ "TotalDPS": "none", "calculations": 0 }));
}

#[test]
fn a_skill_on_an_item_can_reserve_spirit() {
    let Some(engine) = boot("spirit", Game::Poe2) else { return };
    let (own, pob, base) = ("{ Spirit = 100, SpiritUnreserved = 100 }", "{ Spirit = 130, SpiritUnreserved = 70 }", "{ Spirit = 100 }");
    let change = "{ changed = { Spirit = 130 }, same = { 'SpiritReservations' } }";
    assert_eq!(after(&engine, own, pob, base, change, "{ 'SpiritUnreserved' }"), json!({ "SpiritUnreserved": 130, "calculations": 0 }));
    engine.eval("__grants = __bridge._compare.grantsSkill __bridge._compare.grantsSkill = function() return true end return true").unwrap();
    assert_eq!(after(&engine, own, pob, base, change, "{ 'SpiritUnreserved' }"), json!({ "SpiritUnreserved": 70, "calculations": 1 }));
    engine.eval("__bridge._compare.grantsSkill = __grants return true").unwrap();
    let found = "local C = __bridge._compare return { C.grantsSkill('Ring 1', nil), C.grantsSkill('Ring 1', { grantedSkills = { {} } }) }";
    assert_eq!(engine.eval(found).unwrap(), json!([false, true]));
}

#[test]
fn a_stat_the_game_lacks_is_not_calculated() {
    for (game, stat) in [(Game::Poe1, "Spirit"), (Game::Poe2, "ImpaleDPS")] {
        let Some(engine) = boot("lacks", game) else { continue };
        let got = after(&engine, "{}", "{}", "{}", "{}", &format!("{{ '{stat}' }}"));
        assert_eq!(got, json!({ stat: "none", "calculations": 0 }));
    }
}

#[test]
fn a_stat_that_only_the_native_engine_sees_arrive_is_kept() {
    let Some(engine) = boot("arrives", Game::Poe2) else { return };
    let got = after(&engine, "{}", "{}", "{ ArrivingCost = 0 }", "{ changed = { ArrivingCost = 92 } }", "{ 'ArrivingCost' }");
    assert_eq!(got, json!({ "ArrivingCost": 92, "calculations": 0 }));
}
