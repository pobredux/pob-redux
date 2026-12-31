use redux_core::Game;
use redux_mods::{EvalContext, ModFlags, ModType, StatId};

use super::breakdown::{Lists, Row};

/// The modifiers on the enemy, with what its settings and its ailments give.
pub(super) fn enemy_rows(lists: &Lists, names: &[String], types: &[ModType], context: &EvalContext) -> Vec<Row> {
    let store = lists.base.mod_db.overlay(&[]);
    let stats: Vec<Vec<StatId>> = names.iter().map(|name| own_stats(lists, name)).collect();
    // "ElementalResist" is stored under each element, where "FireResist" finds it too.
    let own = |stat: &StatId| stats.iter().any(|named| named[..] == [*stat]);
    let mut read: Vec<StatId> = Vec::new();
    let mut rows = Vec::new();
    for (name, stats) in names.iter().zip(&stats) {
        let first = stats.first().filter(|_| stats.len() == 1 || !stats.iter().any(own)).copied();
        if let Some(stat) = first.filter(|stat| !read.contains(stat)) {
            read.push(stat);
            for &ty in types {
                store.each_modifier(stat, ty, context, |own, value| {
                    if value != 0.0 {
                        rows.push(Row { name: name.clone(), ty, value, source: own.source_id, own: Some(Box::new(own.clone())), cause: None });
                    }
                });
            }
        }
        let given = given(lists, name, context).into_iter().filter(|(ty, value, _)| *value != 0.0 && types.contains(ty));
        rows.extend(given.map(|(ty, value, cause)| Row { name: name.clone(), ty, value, source: 0, own: None, cause: Some(cause) }));
        let element = name.strip_suffix("Resist").filter(|_| types.contains(&ModType::Base));
        if let Some(value) = element.and_then(|element| lists.actor.get(&format!("StepEnemy{element}Exposure"))).filter(|value| *value != 0.0) {
            let element = element.unwrap_or_default();
            let source = match lists.actor.get(&format!("Step{element}ExposureKind")) {
                Some(1.0) => 350_000,
                Some(2.0) => inflicted_by(lists, element, context),
                _ => 0,
            };
            rows.push(Row { name: name.clone(), ty: ModType::Base, value, source, own: None, cause: None });
        }
    }
    rows
}

/// Where the strongest exposure that hits inflict comes from.
fn inflicted_by(lists: &Lists, element: &str, context: &EvalContext) -> u32 {
    let mut strongest = (0.0, 0);
    let store = lists.base.mod_db.overlay(&[]);
    for stat in lists.engine.stats_named(&format!("Enemy:{element}Exposure")) {
        store.for_each_matching(stat, ModType::Base, context, |value, source| {
            if value.abs() > strongest.0 {
                strongest = (value.abs(), source);
            }
        });
    }
    strongest.1
}

/// Whether each name has a place of its own in the engine.
pub(super) fn tells_apart(lists: &Lists, names: &[String]) -> bool {
    let stats: Vec<Vec<StatId>> = names.iter().map(|name| own_stats(lists, name)).collect();
    stats.iter().enumerate().all(|(at, own)| own.len() < 2 && (own.is_empty() || !stats[..at].contains(own)))
}

/// The engine keeps these together with what the character has.
const OF_CHARACTER_TOO: &[&str] = &["CannotEvade", "CurseEffectOnSelf"];

fn own_stats(lists: &Lists, name: &str) -> Vec<StatId> {
    match name {
        "SelfCritChance" => vec![lists.base.stats.enemy_crit_chance_taken],
        "SelfCritMultiplier" => vec![lists.base.stats.enemy_crit_multi_taken],
        _ if OF_CHARACTER_TOO.contains(&name) => Vec::new(),
        _ => lists.engine.stats_named(&format!("Enemy:{name}")),
    }
}

fn given(lists: &Lists, name: &str, context: &EvalContext) -> Vec<(ModType, f64, &'static str)> {
    let enemy = &lists.base.enemy;
    let poe2 = lists.base.game == Game::Poe2;
    let from = |cause: &str| lists.actor.get(&format!("StepEnemy{cause}")).unwrap_or(0.0);
    let hits_with = |flag: ModFlags| context.flags.contains(flag);
    let maddened = if lists.base.combat.enemy_malignant_madness { -10.0 } else { 0.0 };
    let base = |value: f64| vec![(ModType::Base, value, "EnemyConfig")];
    match name {
        "FireResist" => base(enemy.fire_resist),
        "ColdResist" => base(enemy.cold_resist),
        "LightningResist" => base(enemy.lightning_resist),
        "ChaosResist" => base(enemy.chaos_resist),
        "ElementalResist" => vec![(ModType::Base, -from("Scorch"), "Scorch")],
        "Armour" => vec![(ModType::Base, enemy.armour, "Base")],
        "Accuracy" => vec![(ModType::Base, enemy.accuracy, "Base"), (ModType::More, from("Blind"), "Blind")],
        "Evasion" => vec![(ModType::Base, enemy.evasion, "Base"), (ModType::More, from("Blind"), "Blind")],
        "ActionSpeed" => vec![(ModType::Inc, -from("ChillSlow"), "Chill"), (ModType::Inc, -from("FreezeSlow"), "Freeze"), (ModType::Inc, maddened, "Malignant Madness")],
        "ColdDamageTaken" if !poe2 => vec![(ModType::Inc, from("ChillCold"), "Chill")],
        "DamageTakenOverTime" if poe2 => vec![(ModType::Inc, from("Wither"), "Withered")],
        "ChaosDamageTaken" if !poe2 => vec![(ModType::Inc, from("Wither"), "Withered")],
        "CurseEffectOnSelf" if poe2 && enemy.is_boss => vec![(ModType::More, -50.0, "Unique")],
        "PoiseThreshold" if enemy.is_boss => {
            let of_boss = (enemy.poise_threshold_more / 6.0 - 1.0) * 100.0;
            vec![(ModType::More, 500.0, "Unique"), (ModType::More, of_boss, "Boss")]
        }
        "Damage" => vec![
            (ModType::Inc, -from("Malediction"), "Malediction"),
            (ModType::Inc, if poe2 { -from("Intimidate") } else { 0.0 }, "Intimidate"),
            (ModType::More, -from("Debilitate"), "Debilitate"),
            (ModType::More, -from("Sap"), "Sap"),
            (ModType::More, maddened, "Malignant Madness"),
        ],
        "DamageTaken" => vec![
            (ModType::Inc, from("Shock"), "Shock"),
            (ModType::Inc, from("Malediction"), "Malediction"),
            (ModType::Inc, from("Consecrated"), "Consecrated Ground"),
            (ModType::Inc, if poe2 || hits_with(ModFlags::ATTACK) { from("Intimidate") } else { 0.0 }, "Intimidate"),
            (ModType::Inc, if hits_with(ModFlags::SPELL) { from("Unnerve") } else { 0.0 }, "Unnerve"),
            (ModType::More, from("OpenWeakness"), "Open Weakness"),
        ],
        _ => Vec::new(),
    }
}
