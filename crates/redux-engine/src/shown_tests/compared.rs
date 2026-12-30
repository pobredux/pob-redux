use redux_core::Game;
use serde_json::Value;

use super::{engine, Sample, POE1};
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
