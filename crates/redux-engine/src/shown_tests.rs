use std::path::Path;
use std::sync::{Mutex, OnceLock};

use redux_core::{EngineBackend, Game};
use serde_json::json;

use crate::bridge::breakdown::{shown_steps, shown_table};
use crate::ReduxEngine;
use crate::outputs::ActorOutputs;

mod compared;

fn engine(game: Game) -> Option<&'static Mutex<ReduxEngine>> {
    static ENGINES: [OnceLock<Option<Mutex<ReduxEngine>>>; 2] = [OnceLock::new(), OnceLock::new()];
    let (slot, tree, data) = match game {
        Game::Poe1 => (0, "src-tauri/resources/pob1/TreeData/3_30/tree.json", "pob1"),
        Game::Poe2 => (1, "trees/poe2/1_0/tree.json", "pob"),
    };
    let booted = ENGINES[slot].get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bases = root.join("src-tauri/resources").join(data).join("Data/Bases");
        bases.is_dir().then(|| Mutex::new(ReduxEngine::boot_from_tree_and_bases(game, &root.join(tree), Some(&bases)).unwrap()))
    });
    booted.as_ref()
}

#[derive(Default)]
struct Sample<'a> {
    game: Option<Game>,
    lines: &'a [&'a str],
    items: &'a str,
    slots: &'a str,
    gems: &'a str,
    config: &'a str,
    skill: usize,
}

impl Sample<'_> {
    fn outputs(&self) -> Option<ActorOutputs> {
        self.read(|engine| engine.sidebar_view().unwrap().outputs.player.clone())
    }

    fn steps(&self, key: &str) -> Vec<String> {
        self.read(|engine| shown_steps(engine, key)).map_or_else(Vec::new, Option::unwrap)
    }

    fn read<T>(&self, answer: impl FnOnce(&ReduxEngine) -> T) -> Option<T> {
        let game = self.game.unwrap_or(Game::Poe2);
        let engine = engine(game)?.lock().unwrap_or_else(|broken| broken.into_inner());
        let (root, class) = if game == Game::Poe1 { ("PathOfBuilding", "Scion") } else { ("PathOfBuilding2", "Warrior") };
        let ring = format!("Rarity: RARE\nTest Loop\nIron Ring\nItem Level: 80\nImplicits: 0\n{}", self.lines.join("\n"));
        let xml = format!(
            r#"<{root}><Build level="90" className="{class}" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="{skill}">{gems}</Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">{ring}</Item>{items}<ItemSet id="1"><Slot name="Ring 1" itemId="1"/>{slots}</ItemSet></Items>
<Config>{config}</Config></{root}>"#,
            skill = self.skill.max(1),
            gems = self.gems,
            items = self.items,
            slots = self.slots,
            config = self.config,
        );
        engine.call("load_build_xml", &json!({ "xml": xml })).unwrap();
        Some(answer(&engine))
    }

    fn shows(&self, name: &str, expected: f64) {
        let Some(outputs) = self.outputs() else { return };
        let shown = outputs.get(name).unwrap_or(f64::NAN);
        assert!((shown - expected).abs() < 1e-6, "{name}: {shown} instead of {expected}");
    }
}

const POE1: Option<Game> = Some(Game::Poe1);

#[test]
fn damage_over_time_ignores_reduction_fixed_at_zero() {
    let lines = ["15% additional Physical Damage Reduction", "Physical Damage Reduction is zero"];
    Sample { game: POE1, lines: &lines[..1], ..Default::default() }.shows("PhysicalTakenDotMult", 0.85);
    Sample { game: POE1, lines: &lines, ..Default::default() }.shows("PhysicalTakenDotMult", 1.0);
}

#[test]
fn suppression_turned_into_dodge_counts_over_the_cap() {
    let lines = [
        "+180% chance to Suppress Spell Damage",
        "Modifiers to Chance to Suppress Spell Damage instead apply to Chance to Dodge Spell Hits at 50% of their Value",
    ];
    Sample { game: POE1, lines: &lines, ..Default::default() }.shows("SpellDodgeChanceOverCap", 15.0);
}

#[test]
fn absorption_charges_leave_no_power_charges_to_spend() {
    let config = r#"<Input name="usePowerCharges" boolean="true"/>"#;
    Sample { game: POE1, config, ..Default::default() }.shows("RemovablePowerCharges", 3.0);
    let lines = ["Gain Absorption Charges instead of Power Charges", "Count as having maximum number of Power Charges"];
    Sample { game: POE1, lines: &lines, config, ..Default::default() }.shows("RemovablePowerCharges", 0.0);
}

#[test]
fn reduced_fire_resistance_carries_over_to_the_shared_elements() {
    let lines = [
        "+200% to Fire Resistance",
        "50% reduced Fire Resistance",
        "Modifiers to Fire Resistance also apply to Cold and Lightning Resistances at 50% of their Value",
    ];
    Sample { game: POE1, lines: &lines, ..Default::default() }.shows("ColdResist", 30.0);
}

#[test]
fn quick_guard_avoids_bleeding() {
    let gems = r#"<Gem gemId="Metadata/Items/Gems/SkillGemQuickGuard" skillId="QuickGuard" nameSpec="Vigilant Strike" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#;
    Sample { game: POE1, gems, ..Default::default() }.shows("BleedAvoidChance", 100.0);
}

#[test]
fn eldritch_battery_does_not_count_energy_shield_twice() {
    let lines = ["20% of maximum Life Converted to Energy Shield", "+500 to maximum Mana", "100% of Damage is taken from Mana before Life"];
    let plain = Sample { lines: &lines, ..Default::default() }.outputs();
    let with = ["Eldritch Battery"].iter().chain(&lines).copied().collect::<Vec<_>>();
    let battery = Sample { lines: &with, ..Default::default() }.outputs();
    let (Some(plain), Some(battery)) = (plain, battery) else { return };
    assert!(battery.get("EnergyShieldRecoveryCap") > Some(0.0));
    assert_eq!(plain.get("PhysicalTotalPool"), battery.get("PhysicalTotalPool"));
}

#[test]
fn geofris_sanctuary_has_no_energy_shield_of_its_own() {
    let items = "<Item id=\"2\">Rarity: UNIQUE\nGeofri's Sanctuary\nRevered Vestments\nQuality: 20\nImplicits: 0\nZealot's Oath</Item>";
    let slots = r#"<Slot name="Body Armour" itemId="2"/>"#;
    Sample { items, slots, ..Default::default() }.shows("Gear:EnergyShield", 0.0);
}

const MACE: &str = "<Item id=\"2\">Rarity: RARE\nTest Song\nWooden Club\nItem Level: 80\nImplicits: 0\nACCURACY</Item>";
const MAIN_HAND: &str = r#"<Slot name="Weapon 1" itemId="2"/>"#;

#[test]
fn damage_from_weapon_accuracy_is_rounded_up() {
    let lines = ["Attacks using your Weapons have Added Physical Damage equal to 25% of the Accuracy Rating on the Weapon"];
    let gems = r#"<Gem gemId="Metadata/Items/Gems/SkillGemBoneshatter" skillId="BoneshatterPlayer" nameSpec="Boneshatter" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#;
    let least = |accuracy: u32| {
        let items = MACE.replace("ACCURACY", &format!("+{accuracy} to Accuracy Rating"));
        let shown = Sample { lines: &lines, items: &items, slots: MAIN_HAND, gems, ..Default::default() }.outputs()?;
        shown.get("MainHand.PhysicalMin")
    };
    let (Some(rounded), Some(whole), Some(next)) = (least(169), least(172), least(173)) else { return };
    assert!(rounded > 0.0);
    assert_eq!(rounded, whole);
    assert!(next > whole);
}

#[test]
fn a_support_that_adds_glory_counts_as_a_recent_glory_skill() {
    let lines = ["+15 maximum Rage if you've used a Skill that Requires Glory in the past 20 seconds", "Gain 1 Rage on Melee Hit"];
    let strike = r#"<Gem gemId="Metadata/Items/Gems/SkillGemBoneshatter" skillId="BoneshatterPlayer" nameSpec="Boneshatter" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#;
    let supported = format!(r#"{strike}<Gem gemId="ZERPHI" skillId="SupportZerphisLegacyPlayer" nameSpec="Zerphi's Infamy" level="1" quality="0" enabled="true" enableGlobal1="true"/>"#);
    let items = MACE.replace("ACCURACY", "+10 to Strength");
    let rage = |gems: &str| Sample { lines: &lines, items: &items, slots: MAIN_HAND, gems, ..Default::default() }.outputs()?.get("MaximumRage");
    let (Some(plain), Some(glory)) = (rage(strike), rage(&supported)) else { return };
    assert_eq!(glory, plain + 15.0);
}

fn gem(id: &str, skill: &str, quality: u32) -> String {
    format!(r#"<Gem gemId="Metadata/Items/Gems/SkillGem{id}" skillId="{skill}" nameSpec="{id}" level="20" quality="{quality}" enabled="true" enableGlobal1="true" enableGlobal2="true"/>"#)
}

#[test]
fn a_spell_cast_while_channelling_is_not_cast_by_the_player() {
    let lines = ["If you've Cast a Spell Recently, you and nearby Allies have +10% Chance to Block Spell Damage"];
    let block = |gems: &str| Sample { game: POE1, lines: &lines, gems, ..Default::default() }.outputs()?.get("SpellBlockChance");
    let own = gem("VolatileDead", "VolatileDead", 0);
    let triggered = [gem("SupportCastWhileChannelling", "SupportCastWhileChannelling", 0), own.clone(), gem("Cyclone", "Cyclone", 0)].concat();
    let (Some(own), Some(triggered)) = (block(&own), block(&triggered)) else { return };
    assert_eq!([own, triggered], [10.0, 0.0]);
}

#[test]
fn a_skill_from_a_support_has_the_quality_of_the_support() {
    let gems = [gem("Despair", "DespairPlayer", 20), gem("DoedresUndoingSupport", "SupportDoedresUndoingPlayer", 0)].concat();
    Sample { gems: &gems, ..Default::default() }.shows("GemQuality", 20.0);
    Sample { gems: &gems, skill: 2, ..Default::default() }.shows("GemQuality", 0.0);
}

#[test]
fn lightning_tendrils_list_their_stronger_pulses() {
    let gems = gem("LightningTendrilsAltX", "LightningTendrilsAltX", 0);
    let Some(shown) = (Sample { game: POE1, gems: &gems, ..Default::default() }).outputs() else { return };
    assert!(shown.inherent.iter().any(|bonus| bonus.source == "Average Pulse Damage" && bonus.value > 0.0));
}

#[test]
fn efficiency_of_one_herald_is_not_the_efficiency_of_every_skill() {
    let lines = ["Herald of Agony has 39% increased Mana Reservation Efficiency", "10% increased Mana Reservation Efficiency of Skills"];
    let gems = gem("HeraldOfAgony", "HeraldOfAgony", 0);
    Sample { game: POE1, lines: &lines, gems: &gems, ..Default::default() }.shows("ManaReservationEfficiency", 10.0);
}

#[test]
fn damage_added_to_attacks_against_you_counts_for_every_type() {
    let hit = |lines| Sample { game: POE1, lines, ..Sample::default() }.outputs().map(|outputs| outputs.get("StepFireEnemyIn").unwrap());
    let (Some(plain), Some(added)) = (hit(&[]), hit(&["Adds 14 to 26 Fire Damage to Attacks against you"])) else { return };
    assert_eq!(added - plain, 20.0);
}

#[test]
fn the_block_effect_is_shown_even_when_a_block_stops_everything() {
    let steps = Sample::default().steps("ConfiguredDamageChance");
    if !steps.is_empty() {
        assert_eq!(steps[1], "x 1.00 ^8(block effect)");
    }
}

#[test]
fn chaos_resistance_is_shown_with_chaos_inoculation() {
    let sample = Sample { game: POE1, lines: &["Chaos Inoculation", "+30% to Chaos Resistance"], ..Sample::default() };
    let steps = sample.steps("ChaosTakenHitMult");
    if !steps.is_empty() {
        assert!(steps[0].starts_with("Resistance: "), "{steps:?}");
    }
}

#[test]
fn damage_taken_as_another_type_is_listed_under_both() {
    let sample = Sample { lines: &["40% of Physical Damage from Hits taken as Fire Damage"], ..Sample::default() };
    let Some(Some(rows)) = sample.read(|engine| shown_table(engine, "FireTakenDamage")) else { return };
    let types: Vec<_> = rows.iter().map(|row| row["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["Fire", "Physical"]);
}

#[test]
fn zealots_oath_says_where_excess_recovery_goes() {
    let steps = Sample { lines: &["Life Regeneration is applied to Energy Shield instead"], ..Sample::default() }.steps("LifeRegenRecovery");
    if !steps.is_empty() {
        assert_eq!(steps.last().unwrap(), "Excess recovery applied to Energy Shield");
    }
}

#[test]
fn rage_from_life_flasks_counts_at_any_roll() {
    let rage = |line: &str| Sample { lines: &[line], ..Default::default() }.outputs()?.get("MaximumRage");
    let Some(rolled) = rage("Gain 7 Rage when any Life Flask effect ends if you have at least 5 Strength") else { return };
    assert_eq!(rolled, 30.0);
    assert_eq!(rage("Gain 7 Rage when any Life Flask effect ends if you have at least 5000 Strength"), Some(0.0));
}

#[test]
fn mana_on_kill_during_flasks_counts_at_any_roll() {
    let lines = ["Recover 7% of Mana when you Kill an Enemy during Effect"];
    let gained = |config: &str| Sample { game: POE1, lines: &lines, config, ..Default::default() }.outputs()?.get("ManaOnKill");
    let Some(gained) = gained(r#"<Input name="conditionUsingFlask" boolean="true"/>"#) else { return };
    assert!(gained > 0.0);
}

fn mace_attack<'a>(game: Option<Game>, lines: &'a [&'a str], gems: &'a str) -> Sample<'a> {
    let items = if game == POE1 { "<Item id=\"2\">Rarity: RARE\nTest Song\nDriftwood Club\nItem Level: 80\nImplicits: 0\n</Item>" } else { MACE };
    Sample { game, lines, items, slots: MAIN_HAND, gems, ..Default::default() }
}

#[test]
fn converted_damage_is_named_on_both_sides() {
    let gems = gem("Boneshatter", "BoneshatterPlayer", 0);
    let sample = mace_attack(None, &["40% of Physical Damage Converted to Fire Damage", "Damage Penetrates 10% Fire Resistance"], &gems);
    let [physical, fire, effect] = ["MainHand.Physical", "MainHand.Fire", "MainHand.FireEffMult"].map(|key| sample.steps(key));
    if physical.is_empty() {
        return;
    }
    assert!(physical.contains(&"x 0.6 ^8(40% converted to other damage types)".to_string()), "{physical:?}");
    assert!(fire[1].starts_with("+ ") && fire[1].ends_with("^8(damage converted from other damage types)"), "{fire:?}");
    assert!(fire.last().unwrap().starts_with("Portion of total damage: "), "{fire:?}");
    assert!(effect.contains(&"- 10% ^8(penetration)".to_string()), "{effect:?}");
}

#[test]
fn poe1_damage_keeps_the_modifiers_of_the_type_it_came_from() {
    let gems = gem("Cleave", "Cleave", 0);
    let lines = ["50% of Physical Damage Converted to Lightning Damage", "50% of Lightning Damage Converted to Cold Damage", "100% increased Lightning Damage"];
    let sample = mace_attack(POE1, &lines, &gems);
    let Some(Some(rows)) = sample.read(|engine| shown_table(engine, "MainHand.Cold")) else { return };
    let sources: Vec<_> = rows.iter().map(|row| row["source"].as_str().unwrap()).collect();
    assert_eq!(sources, ["Physical", "Lightning", "Cold"]);
    let increased = |row: &serde_json::Value| row["inc"].as_str().unwrap().trim_start_matches("x ").parse::<f64>().unwrap();
    let Some(Some(own)) = sample.read(|engine| shown_table(engine, "MainHand.Physical")) else { panic!("no physical damage") };
    let added = increased(&rows[0]) - own[0]["inc"].as_str().and_then(|text| text.trim_start_matches("x ").parse().ok()).unwrap_or(1.0);
    assert!((added - 1.0).abs() < 1e-9, "{rows:?} {own:?}");
    assert_eq!(rows[0]["convDst"], "50% to Lightning");
    assert_eq!(rows[0]["gainDst"], "false");
}

#[test]
fn unlucky_hits_say_which_roll_counts() {
    let gems = gem("Cleave", "Cleave", 0);
    let lines = ["Damage with Hits is Unlucky", "Your Damage with Hits is Lucky"];
    let [unlucky, lucky] = [0, 1].map(|at| mace_attack(POE1, &lines[at..=at], &gems).steps("MainHand.AverageHit"));
    if !unlucky.is_empty() {
        assert!(unlucky[0].starts_with("(2/3) x "), "{unlucky:?}");
        assert!(lucky[0].starts_with("(1/3) x "), "{lucky:?}");
    }
}

fn number_before(lines: &[String], note: &str) -> f64 {
    let line = lines.iter().find(|line| line.ends_with(note)).unwrap_or_else(|| panic!("no {note} in {lines:?}"));
    line.split(' ').find_map(|word| word.parse().ok()).unwrap()
}

#[test]
fn bleeding_of_a_moving_enemy_counts_in_the_source_damage() {
    let gems = gem("Cleave", "Cleave", 0);
    let lines = ["Attacks have 40% chance to cause Bleeding", "100% increased Physical Damage"];
    let [still, moving] = ["", r#"<Input name="conditionEnemyMoving" boolean="true"/>"#]
        .map(|config| Sample { config, ..mace_attack(POE1, &lines, &gems) }.steps("MainHand.BleedDPS"));
    if !still.is_empty() {
        let [still, moving] = [&still, &moving].map(|lines| number_before(lines, "^8(source damage from non-crits)"));
        assert!((moving / still - 3.0).abs() < 0.05, "{still} and {moving}");
    }
}

#[test]
fn a_critical_strike_brings_its_own_damage_over_time_multiplier() {
    let gems = gem("Cleave", "Cleave", 0);
    let lines = ["Attacks have 40% chance to cause Bleeding", "+50% to Damage over Time Multiplier for Ailments from Critical Strikes"];
    let steps = mace_attack(POE1, &lines, &gems).steps("MainHand.BleedDotMulti");
    if !steps.is_empty() {
        let [normal, crit] = ["^8(dot multiplier for non-crits)", "^8(dot multiplier for crits)"].map(|note| number_before(&steps, note));
        assert_eq!((normal, crit), (1.0, 2.0), "{steps:?}");
    }
}

#[test]
fn a_poison_that_overlaps_itself_uses_its_better_rolls() {
    let gems = gem("Mace Strike", "MeleeMaceMacePlayer", 0);
    let [often, seldom] = ["100% chance to Poison on Hit", "5% chance to Poison on Hit"]
        .map(|line| mace_attack(None, &[line], &gems).steps("PoisonRollAverage"));
    if !often.is_empty() {
        assert!(often.last().unwrap().starts_with("= "), "{often:?}");
        assert_eq!(seldom.last().unwrap(), "50% (averaging <= 1 applications)", "{seldom:?}");
    }
}

#[test]
fn chaos_damage_drains_twice_as_much_energy_shield() {
    let lines = ["+100000 to maximum Energy Shield", "+30% to Chaos Resistance"];
    let steps = |key: &str| Sample { lines: &lines, ..Default::default() }.steps(key);
    let (max_hit, all) = (steps("ChaosMaximumHitTaken"), steps("totalTakenHit"));
    if max_hit.is_empty() {
        return;
    }
    let used = number_before(&max_hit, "^8(used pool)");
    let lost = max_hit.iter().find(|line| line.contains("Energy Shield")).map(|line| number_before(&[line.trim_start().to_string()], "remaining)")).unwrap();
    let life = max_hit.iter().find(|line| line.contains("^xE05030Life ")).map(|line| number_before(&[line.trim_start().to_string()], "remaining)")).unwrap();
    assert!((lost / 2.0 + life - used).abs() < 3.0, "{max_hit:?}");
    assert!(all.iter().any(|line| line.contains("Energy Shield ^7(")), "{all:?}");
}

#[test]
fn a_hit_taken_as_another_type_is_split_over_both() {
    let lines = ["20% of Physical Damage from Hits taken as Fire Damage"];
    let rows = Sample { lines: &lines, ..Default::default() }.read(|engine| shown_table(engine, "PhysicalMaximumHitTaken"));
    if let Some(rows) = rows {
        let shares: Vec<_> = rows.unwrap().iter().map(|row| row["type"].as_str().unwrap().to_string()).collect();
        assert_eq!(shares, ["80% as Physical", "20% as Fire"]);
    }
}

fn percent(line: &str, prefix: &str) -> f64 {
    line.strip_prefix(prefix).unwrap().trim_end_matches('%').parse().unwrap()
}

#[test]
fn cold_damage_does_not_build_up_heavy_stun() {
    let gems = gem("Boneshatter", "BoneshatterPlayer", 0);
    if mace_attack(None, &[], &gems).outputs().is_none() {
        return;
    }
    let average = |lines: &[&str], key: &str| {
        let steps = mace_attack(None, lines, &gems).steps(key);
        percent(steps.last().unwrap(), "= ")
    };
    let cold = ["Adds 50000 to 50000 Cold Damage to Attacks"];
    let fire = ["Adds 50000 to 50000 Fire Damage to Attacks"];
    assert_eq!(average(&[], "HeavyStunBuildup"), average(&cold, "HeavyStunBuildup"));
    assert!(average(&fire, "HeavyStunBuildup") > average(&cold, "HeavyStunBuildup"));
    assert!(average(&cold, "FreezeBuildup") > average(&fire, "FreezeBuildup"));
}

#[test]
fn gloves_that_immobilise_early_lower_the_bar_to_the_share_they_name() {
    let gems = gem("Boneshatter", "BoneshatterPlayer", 0);
    let damage = "Adds 900000 to 900000 Fire Damage to Attacks";
    let average = |lines: &[&str]| {
        let steps = mace_attack(None, lines, &gems).steps("HeavyStunBuildup");
        percent(steps.iter().find(|line| line.starts_with("Avg: ")).unwrap(), "Avg: ")
    };
    if mace_attack(None, &[], &gems).outputs().is_none() {
        return;
    }
    let early = average(&[damage, "Immobilise enemies at 60% buildup instead of 100%"]);
    assert!((early * 0.6 / average(&[damage]) - 1.0).abs() < 0.02, "{early}");
}

#[test]
fn buildup_of_critical_hits_leaves_other_hits_alone() {
    let gems = gem("Boneshatter", "BoneshatterPlayer", 0);
    if mace_attack(None, &[], &gems).outputs().is_none() {
        return;
    }
    for (kind, damage, more) in [
        ("HeavyStunBuildup", "Adds 50000 to 50000 Fire Damage to Attacks", "100% more Stun Buildup with Critical Hits"),
        ("FreezeBuildup", "Adds 50000 to 50000 Cold Damage to Attacks", "100% increased Magnitude of Non-Damaging Ailments you inflict with Critical Hits"),
    ] {
        let average = |lines: &[&str], prefix: &str| {
            let steps = mace_attack(None, lines, &gems).steps(kind);
            percent(steps.iter().find(|line| line.starts_with(prefix)).unwrap(), prefix)
        };
        assert_eq!(average(&[damage], "Avg: "), average(&[damage, more], "Avg: "));
        assert!(average(&[damage, more], "Crit Avg: ") > average(&[damage], "Crit Avg: ") * 1.8, "{kind}");
    }
}

#[test]
fn a_gem_level_lists_what_items_add() {
    let gems = gem("Cleave", "Cleave", 0);
    let sample = mace_attack(POE1, &["+2 to Level of all Strength Skill Gems"], &gems);
    if sample.outputs().is_some() {
        let steps = sample.steps("GemLevel");
        assert_eq!(steps[1..], ["+ 2 ^8(level from global modifiers)", "= 22"], "{steps:?}");
    }
}

#[test]
fn a_cost_per_second_repeats_the_parts_of_the_cost() {
    let gems = gem("Cleave", "Cleave", 0);
    let sample = mace_attack(POE1, &["50% increased Mana Cost of Skills"], &gems);
    if sample.outputs().is_some() {
        let [mana, per_second] = ["ManaCost", "ManaPerSecondCost"].map(|key| sample.steps(key));
        assert!(mana.iter().any(|line| line == "x 1.50 ^8(increased/reduced mana cost)"), "{mana:?}");
        assert_eq!(per_second[..mana.len() - 1], mana[..mana.len() - 1]);
        assert!(per_second.last().unwrap().ends_with(" per second"), "{per_second:?}");
    }
}

#[test]
fn hit_chance_falls_with_distance() {
    let gems = gem("Boneshatter", "BoneshatterPlayer", 0);
    let far = Sample { config: r#"<Input name="enemyDistance" number="70"/>"#, ..mace_attack(None, &[], &gems) };
    if far.outputs().is_none() {
        return;
    }
    let steps = far.steps("MainHand.AccuracyHitChance");
    let chances: Vec<f64> = steps[4..]
        .iter()
        .map(|line| line.split_once("m: ").unwrap().1.split('%').next().unwrap().trim().parse().unwrap())
        .collect();
    assert_eq!(chances.len(), 4, "{steps:?}");
    assert!(chances.is_sorted_by(|near, far| near >= far) && chances[0] > chances[3], "{steps:?}");
    assert!(steps[6].trim_start().starts_with("7m: ") && steps[6].ends_with(" ^8(current config)"), "{steps:?}");
}

#[test]
fn a_line_for_the_off_hand_counts_nowhere_else() {
    let lines = ["+38% Chance to Block Spell Damage while in Off Hand"];
    let Some(outputs) = (Sample { game: POE1, lines: &lines, ..Default::default() }).outputs() else { return };
    assert_eq!(outputs.get("SpellBlockChance"), Some(0.0));
}

#[test]
fn an_empowered_attack_does_not_raise_the_stun_threshold_of_the_character() {
    let gems = [gem("Sunder", "SunderPlayer", 0), gem("FistOfWarSupport", "FistOfWarSupportPlayerTwo", 0)].concat();
    let threshold = |lines: &[&str]| mace_attack(None, lines, &gems).outputs()?.get("StunThreshold");
    let line = "100% increased Stun Threshold during Empowered Attacks";
    if let Some(plain) = threshold(&[]) {
        assert_eq!(threshold(&[line]), Some(plain));
    }
}

#[test]
fn an_aura_that_only_affects_you_leaves_enemies_alone() {
    let attack = gem("Cleave", "Cleave", 0);
    let with_pride = [attack.as_str(), &gem("Pride", "Pride", 0)].concat();
    let damage = |lines: &[&str], gems: &str| mace_attack(POE1, lines, gems).outputs()?.get("AverageDamage");
    let line = "Auras from your Skills can only affect you";
    let Some(plain) = damage(&[], &attack) else { return };
    assert!(damage(&[], &with_pride) > Some(plain * 1.05));
    assert_eq!(damage(&[line], &with_pride), Some(plain));
}

#[test]
fn a_mercenary_who_was_not_called_takes_no_damage_for_you() {
    let lines = ["If your Mercenary's Life is higher than your own, 20% of Damage from Hits is taken from your Mercenary's Life before you", "+500 to maximum Life"];
    let pool = |lines: &[&str]| Sample { game: POE1, lines, ..Default::default() }.outputs()?.get("PhysicalMaximumHitTaken");
    assert_eq!(pool(&lines), pool(&lines[1..]));
}

#[test]
fn guaranteed_scorch_grows_with_more_effect() {
    let base = "Drops Scorched Ground while moving, lasting 10 seconds";
    let config = r#"<Input name="conditionEnemyOnScorchedGround" boolean="true"/>"#;
    let lines = [base, "Non-Damaging Elemental Ailments you inflict have 100% more Effect"];
    let scorch = |lines: &[&str]| Sample { game: POE1, lines, config, ..Default::default() }.outputs()?.get("StepEnemyScorch");
    assert_eq!((scorch(&lines[..1]), scorch(&lines)), (Some(10.0), Some(20.0)));
}

#[test]
fn less_damage_and_less_elemental_damage_round_apart() {
    let lines = ["Nearby Enemies deal 4% less Damage", "Nearby Enemies deal 8% less Elemental Damage"];
    let damage = |lines: &[&str]| Sample { game: POE1, lines, ..Default::default() }.outputs()?.get("FireEnemyDamage");
    let Some(plain) = damage(&[]) else { return };
    let less = damage(&lines).unwrap();
    assert!((less / plain - 0.96 * 0.92).abs() < 1e-9, "{less} of {plain}");
}

#[test]
fn a_line_about_totems_does_not_move_the_character() {
    let gems = gem("FlameTotem", "FlameTotem", 0);
    let shown = |lines: &[&str]| Sample { game: POE1, lines, gems: &gems, ..Default::default() }.outputs();
    let Some(plain) = shown(&[]) else { return };
    let moved = shown(&["Totems have 100% increased Movement Speed"]).unwrap();
    assert!(plain.get("AverageDamage") > Some(0.0));
    assert_eq!(moved.get("MovementSpeedMod"), plain.get("MovementSpeedMod"));
}

#[test]
fn skills_used_through_totems_give_no_mana_on_kill() {
    let lines = ["Gain 20 Mana per Enemy Killed"];
    let gained = |gems: &str| Sample { game: POE1, lines: &lines, gems, ..Default::default() }.outputs()?.get("ManaOnKill");
    let Some(own) = gained(&gem("Fireball", "Fireball", 0)) else { return };
    assert_eq!((own, gained(&gem("FlameTotem", "FlameTotem", 0))), (20.0, Some(0.0)));
}

#[test]
fn an_arrow_that_only_poisons_keeps_its_damage_range() {
    let burst = r#"><StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/></Gem>"#;
    let gems = gem("PoisonBurstArrow", "PoisonBurstArrowPlayer", 0).replace("/>", burst);
    let bow = "<Item id=\"2\">Rarity: RARE\nTest Song\nCrude Bow\nItem Level: 80\nImplicits: 0\n</Item>";
    let Some(outputs) = (Sample { items: bow, slots: MAIN_HAND, gems: &gems, ..Default::default() }).outputs() else { return };
    assert_eq!(outputs.get("AverageHit"), Some(0.0));
    assert!(outputs.get("MainHand.TotalMax") > Some(0.0));
}
