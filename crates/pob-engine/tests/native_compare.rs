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

/// Which of `stats` PoB is asked for when `item` goes on Ring 1 and the native engine calls every one of them the same.
fn asked_with(engine: &Engine, own: &str, item: &str, stats: &str) -> Value {
    engine
        .eval(&format!(
            "local C, tab, asked = __bridge._compare, launch.main.modes.BUILD.calcsTab, {{}}
            local kept = tab.mainOutput
            tab.mainOutput = setmetatable({own}, {{ __index = kept }})
            local to = {{ changed = {{}}, lost = {{}}, same = {stats}, gone = {{}}, leftOut = {stats}, scaled = {{}} }}
            local item = {item}
            local out = C.output(tab.mainOutput, {{}}, to, function(stat) asked[stat] = true return 1 end, function() return false end, 'Ring 1', false, item)
            for _, stat in ipairs({stats}) do local _ = out[stat] end
            tab.mainOutput = kept
            return asked"
        ))
        .unwrap()
}

fn item_with(name: &str) -> String {
    format!("{{ modList = {{ {{ name = '{name}' }} }} }}")
}

#[test]
fn an_item_the_native_engine_may_misread_asks_pob() {
    let Some(engine) = boot("unread", Game::Poe2) else { return };
    let plain = "{ modList = { { name = 'LightRadius' } } }";
    for (name, stat) in [("ActiveMinionLimit", "ActiveMinionLimit"), ("LifeFlaskAppliesToEnergyShield", "EnergyShieldRecovery"), ("ManaRegenerationRecoversWard", "WardRecovery"), ("LifeFlaskRecoveryAppliesToWard", "WardRecovery"), ("UnarmedRangeMetre", "AreaOfEffectRadiusMetres"), ("ProjectileCount", "KineticFusilladeMaxEffectiveAPS")] {
        let stats = format!("{{ '{stat}' }}");
        assert_eq!(asked_with(&engine, "{}", &item_with(name), &stats)[stat], true, "{name}");
        assert_ne!(asked_with(&engine, "{}", plain, &stats)[stat], true, "{name}");
    }
}

#[test]
fn degeneration_is_never_taken_as_the_same() {
    let Some(engine) = boot("degen", Game::Poe1) else { return };
    let item = "{ modList = {} }";
    assert_eq!(asked_with(&engine, "{ TotalBuildDegen = 50, NetLifeRegen = -50 }", item, "{ 'NetLifeRegen' }")["NetLifeRegen"], true);
    assert_ne!(asked_with(&engine, "{}", item, "{ 'NetLifeRegen' }")["NetLifeRegen"], true);
}

#[test]
fn a_minion_stat_is_asked_for_when_the_item_changes_minions() {
    let Some(engine) = boot("minion", Game::Poe2) else { return };
    let read = |name: &str| {
        let code = format!("return __bridge._compare.unread('Ring 1', {}, {{}}, true) == true", item_with(name));
        engine.eval(&code).unwrap()
    };
    assert_eq!((read("MinionModifier"), read("Life")), (json!(true), json!(false)));
}

#[test]
fn a_requirement_counts_what_the_item_adds_to_it() {
    let Some(engine) = boot("requirement", Game::Poe1) else { return };
    let got = engine
        .eval(
            "local C, tab = __bridge._compare, launch.main.modes.BUILD.calcsTab
            local kept, calculate = tab.mainOutput, C.pobCalculator
            local rows = tab.mainEnv.requirementsTable
            tab.mainOutput = setmetatable({ Str = 100, ReqStr = 50 }, { __index = kept })
            tab.mainEnv.requirementsTable = { { source = 'Item', sourceSlot = 'Ring 2', Str = 50 }, { source = 'Item', sourceSlot = 'Ring 1', Str = 20 } }
            C.pobCalculator = function() return function() return { ReqStr = 'asked' } end end
            local change = { player = { changed = {}, lost = {}, same = {}, gone = {}, leftOut = {}, scaled = {} }, sameRequirements = true }
            local function required(item) return C.after({ repSlotName = 'Ring 1', repItem = item }, false, { player = { Str = 100 } }, change).ReqStr end
            local out = { required({ requirements = { str = 50, strMod = 750 } }), required({ requirements = { str = 40, strMod = 40 } }) }
            tab.mainEnv.requirementsTable = {}
            out[3] = required({ requirements = { str = 40, strMod = 40 } })
            tab.mainOutput, C.pobCalculator, tab.mainEnv.requirementsTable = kept, calculate, rows
            return out",
        )
        .unwrap();
    assert_eq!(got, json!([750, 50, "asked"]));
}

#[test]
fn requirements_follow_the_weapons_pob_counts() {
    let Some(engine) = boot("weapon-requirement", Game::Poe1) else { return };
    let got = engine
        .eval(
            "local C, tab = __bridge._compare, launch.main.modes.BUILD.calcsTab
            local rows, second = tab.mainEnv.requirementsTable, launch.main.modes.BUILD.itemsTab.activeItemSet.useSecondWeaponSet
            local function row(slot, str) return { source = 'Item', sourceSlot = slot, Str = str } end
            tab.mainEnv.requirementsTable = { row('Weapon 1', 40), row('Weapon 2', 70), row('Ring 1', 30) }
            launch.main.modes.BUILD.itemsTab.activeItemSet.useSecondWeaponSet = false
            local function required(slot, type)
                local item = { base = { type = type, weapon = {} }, requirements = { strMod = 60 } }
                local known, value = C.required('Str', 70, slot, item, {}, {})
                return known and value
            end
            local out = { required('Weapon 1', 'Staff'), required('Weapon 1', 'Claw'), required('Weapon 1 Swap', 'Claw') }
            tab.mainEnv.requirementsTable, launch.main.modes.BUILD.itemsTab.activeItemSet.useSecondWeaponSet = rows, second
            return out",
        )
        .unwrap();
    assert_eq!(got, json!([60, 70, 70]));
}

#[test]
fn a_combo_shows_no_change_on_an_item() {
    let Some(engine) = boot("combo", Game::Poe2) else { return };
    let got = engine
        .eval(
            "local C, tab = __bridge._compare, launch.main.modes.BUILD.calcsTab
            local kept, calculate, before, after = tab.mainOutput, C.pobCalculator
            tab.mainOutput = setmetatable({ ComboDPS = 1000 }, { __index = kept })
            C.pobCalculator = function() error('asked') end
            __bridge.combo_probe = function()
                local _, base = tab:GetMiscCalculator()
                before = base.ComboDPS
                return {}
            end
            C.run(function() end, 'combo_probe', {}, { player = {} })
            local change = { player = { changed = {}, lost = {}, same = {}, gone = {}, leftOut = {}, scaled = {} } }
            after = C.after({ repSlotName = 'Ring 1' }, false, { player = {} }, change).ComboDPS
            tab.mainOutput, C.pobCalculator, __bridge.combo_probe = kept, calculate, nil
            return { before == nil, after == nil }",
        )
        .unwrap();
    assert_eq!(got, json!([true, true]));
}

#[test]
fn a_stat_the_open_build_proves_too_little_about_is_left_to_pob() {
    let Some(engine) = boot("unproven", Game::Poe1) else { return };
    let got = engine
        .eval(
            "local C, player = __bridge._compare, launch.main.modes.BUILD.calcsTab.mainEnv.player
            local kept = player.mainSkill
            player.mainSkill = { socketGroup = { slot = 'Gloves' }, skillModList = new('ModList'):ModList() }
            local own = { LifeLeechGainRate = 0, ManaLeechGainRate = 100, EnergyShieldLeechGainRate = 100, AreaOfEffectRadiusMetres = 2 }
            local from = { LifeLeechGainRate = 0, ManaLeechGainRate = 100, EnergyShieldLeechGainRate = 100.5 }
            local changed = { LifeLeechGainRate = 5, ManaLeechGainRate = 110, EnergyShieldLeechGainRate = 110 }
            local out = { C.unproven(own, from, changed, 'Helmet'), C.unproven(own, from, {}, 'Gloves') }
            player.mainSkill = kept
            return out",
        )
        .unwrap();
    assert_eq!(got, json!([["LifeLeechGainRate", "EnergyShieldLeechGainRate"], ["HitSpeed", "AreaOfEffectRadiusMetres"]]));
}

#[test]
fn a_granted_skill_loses_its_supports_with_its_item() {
    let Some(engine) = boot("granted-supports", Game::Poe2) else { return };
    let got = engine
        .eval(
            "local C, build = __bridge._compare, launch.main.modes.BUILD
            local tab, skills = build.itemsTab, build.skillsTab
            local slot, groups = tab.slots['Weapon 1'], skills.socketGroupList
            local worn = slot.selItemId
            slot.selItemId, tab.items[9001] = 9001, { id = 9001 }
            local granted = { skillId = 'PurityOfFirePlayer' }
            local group = { slot = 'Weapon 1', source = 'Item:9001:Sceptre', gemList = { granted, {} } }
            skills.socketGroupList = { group }
            local out = { C.losesSupports('Weapon 1', { grantedSkills = { granted } }), C.losesSupports('Weapon 1', { grantedSkills = {} }) }
            group.gemList[2] = nil
            out[3] = C.losesSupports('Weapon 1', { grantedSkills = { granted } })
            slot.selItemId, tab.items[9001], skills.socketGroupList = worn, nil, groups
            return out",
        )
        .unwrap();
    assert_eq!(got, json!([true, false, false]));
}

#[test]
fn a_stat_equal_to_another_in_the_native_numbers_stays_equal() {
    let Some(engine) = boot("beside", Game::Poe1) else { return };
    let shown = |hit: f64| {
        let own = format!("{{ TotalDPS = {hit}, CombinedDPS = 1100, WithImpaleDPS = 1100 }}");
        after(&engine, &own, "{}", "{ TotalDPS = 1000, CombinedDPS = 1100, WithImpaleDPS = 1100 }", "{ changed = { CombinedDPS = 1000, WithImpaleDPS = 1000 }, same = { 'TotalDPS' } }", "{ 'CombinedDPS' }")["CombinedDPS"].as_f64()
    };
    assert_eq!((shown(1000.0005), shown(2000.0)), (Some(1000.0005), Some(1000.0)));
}

#[test]
fn an_unusable_skill_leaves_no_minion() {
    let Some(engine) = boot("nominion", Game::Poe1) else { return };
    let read = |minion: &str| {
        engine
            .eval(&format!(
                "local C, tab = __bridge._compare, launch.main.modes.BUILD.calcsTab
                local kept, calculate = tab.mainOutput, C.pobCalculator
                tab.mainOutput = setmetatable({{ Minion = {{ TotalDPS = 5 }} }}, {{ __index = kept }})
                C.pobCalculator = function() return function() return {{ Minion = {{ TotalDPS = 7 }} }} end end
                local player = {{ changed = {{}}, lost = {{}}, same = {{}}, gone = {{}}, leftOut = {{}}, scaled = {{}} }}
                local ok, out = pcall(function() return C.after({{ repSlotName = 'Ring 1' }}, false, {{ player = {{}} }}, {{ player = player, minion = {minion} }}).Minion == nil end)
                tab.mainOutput, C.pobCalculator = kept, calculate
                if not ok then error(out, 0) end
                return out"
            ))
            .unwrap()
    };
    assert_eq!((read("false"), read("nil")), (json!(true), json!(false)));
}
