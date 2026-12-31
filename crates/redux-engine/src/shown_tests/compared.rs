use redux_core::Game;
use serde_json::Value;

use super::{engine, gem, mace_attack, Sample, POE1};
use crate::derived::shown_stats;

fn changes(from: &Sample, to: &Sample) -> Option<Value> {
    let shown = |sample: &Sample| sample.read(|engine| engine.shown_now(false).unwrap());
    let (from, to) = (shown(from)?, shown(to)?);
    Some(from.changes(&to)["player"].clone())
}

fn has(changes: &Value, list: &str, stat: &str) -> bool {
    changes[list].as_array().unwrap().iter().any(|name| name == stat)
}

#[test]
fn a_kept_name_hides_no_multiplier() {
    for game in [Game::Poe1, Game::Poe2] {
        let Some(engine) = engine(game) else { continue };
        let engine = engine.lock().unwrap_or_else(|broken| broken.into_inner());
        let hidden: Vec<_> = shown_stats().filter(|name| engine.is_named_multiplier(name)).collect();
        assert!(hidden.is_empty(), "{hidden:?}");
    }
}

#[test]
fn a_stat_without_a_number_stands_only_while_its_modifiers_stay() {
    let plain = Sample { game: POE1, ..Default::default() };
    let light = Sample { game: POE1, lines: &["10% increased Light Radius"], ..Default::default() };
    let leech = Sample { game: POE1, lines: &["1% of Physical Attack Damage Leeched as Life"], ..Default::default() };
    let Some(unmoved) = changes(&plain, &light) else { return };
    assert!(has(&unmoved, "leftOut", "LifeLeechGainRate"));
    let moved = changes(&plain, &leech).unwrap();
    assert!(!has(&moved, "leftOut", "LifeLeechGainRate") && !has(&moved, "same", "LifeLeechGainRate"), "{moved}");
}

#[test]
fn a_cost_efficiency_moves_every_kind_of_cost() {
    let Some(moved) = changes(&Sample::default(), &Sample { lines: &["15% increased Cost Efficiency"], ..Default::default() }) else { return };
    assert!(!has(&moved, "same", "WardCost") && !has(&moved, "same", "LifePercentCost"), "{moved}");
    let light = changes(&Sample::default(), &Sample { lines: &["10% increased Light Radius"], ..Default::default() }).unwrap();
    assert!(has(&light, "same", "WardCost") && has(&light, "same", "LifePercentCost"), "{light}");
}

#[test]
fn a_modifier_that_follows_life_moves_with_it() {
    let follows = "1% increased Spirit Reservation Efficiency of Buff Skills per 100 Maximum Life";
    let Some(kept) = changes(&Sample::default(), &Sample { lines: &["+500 to maximum Life"], ..Default::default() }) else { return };
    assert!(has(&kept, "same", "SpiritReservations"), "{kept}");
    let moved = changes(&Sample { lines: &[follows], ..Default::default() }, &Sample { lines: &[follows, "+500 to maximum Life"], ..Default::default() }).unwrap();
    assert!(!has(&moved, "same", "SpiritReservations"), "{moved}");
}

#[test]
fn leech_can_wait_for_its_type_of_damage() {
    let leech = "1% of Physical Attack Damage Leeched as Life";
    let light = "10% increased Light Radius";
    let from = Sample { game: POE1, lines: &[leech], ..Default::default() };
    let Some(moved) = changes(&from, &Sample { game: POE1, lines: &[leech, light], ..Default::default() }) else { return };
    assert!(!has(&moved, "leftOut", "LifeLeechGainRate"), "{moved}");
}

#[test]
fn more_spirit_leaves_the_reservations_alone() {
    let more = Sample { lines: &["+30 to Spirit"], ..Default::default() };
    let Some(moved) = changes(&Sample::default(), &more) else { return };
    assert!(has(&moved, "same", "SpiritReservations") && !has(&moved, "same", "SpiritUnreserved"), "{moved}");
    let cheaper = Sample { lines: &["10% increased Spirit Reservation Efficiency"], ..Default::default() };
    let moved = changes(&Sample::default(), &cheaper).unwrap();
    assert!(!has(&moved, "same", "SpiritReservations"), "{moved}");
}

#[test]
fn a_skill_that_cannot_be_used_has_no_damage_left() {
    let gems = r#"<Gem gemId="Metadata/Items/Gems/SkillGemLightningArrow" skillId="LightningArrow" nameSpec="Lightning Arrow" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#;
    let items = "<Item id=\"2\">Rarity: RARE\nTest Bow\nCrude Bow\nItem Level: 80\nImplicits: 0\n</Item>";
    let armed = Sample { game: POE1, gems, items, slots: r#"<Slot name="Weapon 1" itemId="2"/>"#, ..Default::default() };
    let unarmed = Sample { game: POE1, gems, ..Default::default() };
    let Some(moved) = changes(&armed, &unarmed) else { return };
    assert!(has(&moved, "gone", "AverageDamage"), "{moved}");
    assert!(!has(&changes(&armed, &armed).unwrap(), "gone", "AverageDamage"));
}

fn number(sample: &Sample, stat: &str) -> Option<f64> {
    let shown = sample.read(|engine| engine.shown_now(false).unwrap().all())?;
    Some(shown["player"][stat].as_f64().unwrap_or(f64::NAN))
}

fn near(shown: f64, expected: f64) {
    assert!((shown - expected).abs() < 1e-6, "{shown} instead of {expected}");
}

#[test]
fn area_widens_the_radius_in_whole_units() {
    let gems = gem("IceNova", "IceNova", 0);
    let radius = |lines: &[&str]| number(&Sample { game: POE1, lines, gems: &gems, ..Default::default() }, "AreaOfEffectRadiusMetres");
    let (Some(plain), Some(wider)) = (radius(&[]), radius(&["21% increased Area of Effect"])) else { return };
    assert!(plain > 0.0);
    near(wider, (plain * 10.0 * 1.1 + 1e-9).floor() / 10.0);
}

#[test]
fn a_channelled_skill_has_a_radius_too() {
    let gems = gem("Blight", "Blight", 0);
    let radius = |lines: &[&str]| number(&Sample { game: POE1, lines, gems: &gems, ..Default::default() }, "AreaOfEffectRadiusMetres");
    let (Some(plain), Some(wider)) = (radius(&[]), radius(&["44% increased Area of Effect"])) else { return };
    near(wider, (plain * 10.0 * 1.2 + 1e-9).floor() / 10.0);
}

#[test]
fn only_a_spell_repeats_within_its_burst() {
    let hits = |skill: &str, support: &str, item: &str| {
        let gems = [gem(skill, skill, 0), gem(support, support, 0).replace(&format!("SkillGem{support}"), item)].concat();
        number(&Sample { game: POE1, gems: &gems, ..Default::default() }, "AverageBurstHits")
    };
    let spell = hits("Fireball", "SupportSpellEcho", "SupportGemMulticast");
    let attack = hits("Cleave", "SupportMultistrike", "SupportGemMultistrike");
    let (Some(spell), Some(attack)) = (spell, attack) else { return };
    near(spell, 2.0);
    near(attack, 1.0);
}

#[test]
fn a_faster_throw_shortens_the_throwing_time_and_costs_more_each_second() {
    let gems = gem("LightningTrap", "LightningTrap", 0);
    let trap = |lines: &[&str]| Sample { game: POE1, lines, gems: &gems, ..Default::default() }.read(|engine| engine.shown_now(false).unwrap().all());
    let (Some(plain), Some(faster)) = (trap(&[]), trap(&["20% increased Trap Throwing Speed"])) else { return };
    let read = |shown: &Value, stat: &str| shown["player"][stat].as_f64().unwrap_or(f64::NAN);
    near(read(&faster, "TrapThrowingTime"), read(&plain, "TrapThrowingTime") / 1.2);
    near(read(&plain, "TrapThrowCount"), 1.0);
    near(read(&faster, "ManaPerSecondCost"), read(&faster, "ManaCost") / read(&faster, "TrapThrowingTime"));
}

#[test]
fn a_repeated_spell_pays_once_for_all_its_casts() {
    let fireball = gem("Fireball", "Fireball", 0);
    let echoed = [fireball.clone(), gem("SupportSpellEcho", "SupportSpellEcho", 0).replace("SkillGemSupportSpellEcho", "SupportGemMulticast")].concat();
    let paid = |gems: &str| {
        let sample = Sample { game: POE1, gems, ..Default::default() };
        let read = |stat| number(&sample, stat);
        Some(read("ManaPerSecondCost")? / read("ManaCost")? / read("Speed")?)
    };
    let (Some(once), Some(twice)) = (paid(&fireball), paid(&echoed)) else { return };
    near(once, 1.0);
    near(twice, 0.5);
}

#[test]
fn one_poison_deals_its_damage_over_its_duration() {
    let gems = gem("HeavyStrike", "HeavyStrike", 0);
    let poison = |lines: &[&str]| {
        let sample = mace_attack(POE1, lines, &gems);
        Some(number(&sample, "PoisonDamage")? / number(&sample, "PoisonDPS")?)
    };
    let (Some(plain), Some(longer)) = (poison(&["100% chance to Poison on Hit"]), poison(&["100% chance to Poison on Hit", "50% increased Poison Duration"])) else { return };
    near(plain, 2.0);
    near(longer, 3.0);
}

#[test]
fn a_repeat_with_more_area_counts_for_its_share_of_the_casts() {
    let bomb = gem("FrostBomb", "FrostBombPlayer", 0);
    let echoed = [bomb.clone(), gem("SupportSpellEcho", "SupportSpellEchoPlayer", 0).replace("SkillGemSupport", "SupportGem")].concat();
    let area = |gems: &str| Sample { gems, ..Default::default() }.read(|engine| engine.sidebar_view().unwrap().outputs.player.get("AreaOfEffectMod"));
    let (Some(plain), Some(echoed)) = (area(&bomb), area(&echoed)) else { return };
    assert_eq!((plain, echoed), (Some(1.0), Some(1.2)));
}

#[test]
fn mana_pays_when_eldritch_battery_leaves_no_energy_shield() {
    let gems = r#"<Gem skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#;
    let lines = ["Eldritch Battery"];
    let Some(moved) = changes(&Sample::default(), &Sample { lines: &lines, gems, ..Default::default() }) else { return };
    assert!(moved["changed"]["ManaPerSecondCost"].as_f64() > Some(0.0), "{moved}");
    assert!(moved["changed"]["ESPerSecondCost"].is_null(), "{moved}");
}

fn poe1_gem(id: &str, name: &str) -> String {
    format!(r#"<Gem skillId="{id}" nameSpec="{name}" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#)
}

#[test]
fn the_uptime_of_a_pact_counts_cast_speed_that_a_later_aura_unlocks() {
    let [fireball, pact, zealotry] = [("Fireball", "Fireball"), ("PactOfBeidat", "Pact of Beidat"), ("Zealotry", "Zealotry")].map(|(id, name)| poe1_gem(id, name));
    let lines = ["60% increased Cast Speed while affected by Zealotry"];
    let read = |gems: String| {
        let sample = Sample { game: POE1, lines: &lines, gems: &gems, ..Default::default() };
        sample.read(|engine| engine.outputs().unwrap().player.get("AverageDamage").unwrap())
    };
    let Some(aura_first) = read(format!("{fireball}{zealotry}{pact}")) else { return };
    assert_eq!(read(format!("{fireball}{pact}{zealotry}")), Some(aura_first));
    assert_ne!(read(format!("{fireball}{zealotry}")), Some(aura_first));
}

#[test]
fn the_uptime_of_a_pact_counts_the_cast_speed_of_righteous_fire() {
    let [fireball, pact, fire] = [("Fireball", "Fireball"), ("PactOfBeidat", "Pact of Beidat"), ("RighteousFireAltX", "Righteous Fire of Arcane Devotion")].map(|(id, name)| poe1_gem(id, name));
    let read = |lines: &[&str], gems: String| {
        let sample = Sample { game: POE1, lines, gems: &gems, ..Default::default() };
        sample.read(|engine| ["AverageDamage", "Speed"].map(|stat| engine.outputs().unwrap().player.get(stat).unwrap()))
    };
    let Some([with_fire, fire_speed]) = read(&[], format!("{fireball}{pact}{fire}")) else { return };
    let [slower, slow_speed] = read(&[], format!("{fireball}{pact}")).unwrap();
    let [with_line, line_speed] = read(&[&format!("{:.0}% more Cast Speed", (fire_speed / slow_speed - 1.0) * 100.0)], format!("{fireball}{pact}")).unwrap();
    assert_eq!((with_fire, fire_speed), (with_line, line_speed));
    assert_ne!(with_fire, slower);
}

#[test]
fn a_skill_without_a_cost_pays_an_added_cost() {
    let gems = poe1_gem("EnemyExplode", "On Kill Monster Explosion");
    let lines = ["Non-Channelling Skills Cost +11 Mana"];
    let from = Sample { game: POE1, gems: &gems, ..Default::default() };
    let Some(moved) = changes(&from, &Sample { lines: &lines, ..from }) else { return };
    assert_eq!(moved["changed"]["ManaCost"].as_f64(), Some(11.0), "{moved}");
}

#[test]
fn a_spell_that_impales_without_impales_on_the_enemy_shows_its_damage_with_impale() {
    let gems = poe1_gem("Fireball", "Fireball");
    let lines = ["Critical Strikes with Spells inflict Impale"];
    let config = r#"<Input name="multiplierImpalesOnEnemy" number="0"/>"#;
    let from = Sample { game: POE1, gems: &gems, config, ..Default::default() };
    let Some(moved) = changes(&from, &Sample { lines: &lines, ..from }) else { return };
    assert!(moved["changed"]["WithImpaleDPS"].as_f64() > Some(0.0), "{moved}");
}

#[test]
fn a_poe2_skill_without_a_cost_has_no_cost_stat() {
    let gem = |id: &str, name: &str| format!(r#"<Gem skillId="{id}" nameSpec="{name}" level="20" quality="0" enabled="true" enableGlobal1="true"/>"#);
    let [fireball, herald] = [gem("FireballPlayer", "Fireball"), gem("HeraldOfThunderPlayer", "Herald of Thunder")];
    let Some(moved) = changes(&Sample { gems: &fireball, ..Default::default() }, &Sample { gems: &herald, ..Default::default() }) else { return };
    assert_eq!(moved["changed"]["ManaCost"], false, "{moved}");
}
