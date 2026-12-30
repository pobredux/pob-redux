use redux_core::Game;
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::defence_steps::{whole, DAMAGE_TYPES};
use super::drain_steps::max_hit_rows;
use super::hit_steps::hit_rows;
use super::leech_steps::leech_rows;
use super::recovery_steps::degen_rows;
use super::reservation_rows::{efficiency_rows, reservation_rows};
use super::status_steps::status_rows;

/// The rows of a table that lists no modifiers; `None` when the engine cannot fill them all.
pub(super) fn rows(lists: &Lists, key: &str) -> Option<Vec<Value>> {
    match key {
        "totalEnemyDamage" => DAMAGE_TYPES.iter().map(|ty| from_enemy(lists, ty)).collect(),
        "totalTakenDamage" => DAMAGE_TYPES
            .iter()
            .map(|ty| Some(json!({ "type": ty, "value": whole(of_type(lists, ty, "TakenDamage")?).to_string() })))
            .collect(),
        "totalTakenHit" => DAMAGE_TYPES.iter().map(|ty| after_mitigation(lists, ty)).collect(),
        "TotalBuildDegen" | "NetLifeRegen" | "NetManaRegen" | "NetEnergyShieldRegen" => degen_rows(lists, key),
        "LifeReserved" | "ManaReserved" | "SpiritReserved" if !lists.of_minion => reservation_rows(lists, key),
        "LifeReservationEfficiency" | "ManaReservationEfficiency" if !lists.of_minion => efficiency_rows(lists, key),
        _ if key.ends_with("BuildDegen") => degen_rows(lists, key),
        _ if key.ends_with("MaximumHitTaken") => max_hit_rows(lists, key),
        _ if key.contains("LeechBase") => {
            let (hand, key) = key.split_once('.').map_or((None, key), |(hand, key)| (Some(hand), key));
            leech_rows(lists, hand, key)
        }
        _ if key.ends_with("DPS") => {
            let (hand, key) = key.split_once('.').map_or((None, key), |(hand, key)| (Some(hand), key));
            status_rows(lists, hand, key)
        }
        _ if DAMAGE_TYPES.contains(&key) => hit_rows(lists, None, key),
        _ if key.starts_with("MainHand.") || key.starts_with("OffHand.") => {
            let (hand, key) = key.split_once('.')?;
            hit_rows(lists, Some(hand), key)
        }
        _ => taken_from(lists, key.strip_suffix("TakenDamage")?),
    }
}

/// In tenths of a metre.
pub(super) fn radius(lists: &Lists, key: &str) -> Option<f64> {
    match key {
        "PresenceRadius" | "SurroundedRadius" if lists.base.game == Game::Poe2 => {
            Some((lists.actor.get(&format!("{key}Metres"))? * 10.0).round())
        }
        _ => None,
    }
}

fn of_type(lists: &Lists, ty: &str, number: &str) -> Option<f64> {
    lists.actor.get(&format!("{ty}{number}"))
}

fn step(lists: &Lists, ty: &str, part: &str) -> Option<f64> {
    lists.actor.get(&format!("Step{ty}{part}"))
}

fn from_enemy(lists: &Lists, ty: &str) -> Option<Value> {
    let [own, multiplier, unlucky] = ["EnemyIn", "EnemyMult", "Unlucky"].map(|part| step(lists, ty, part));
    let (own, multiplier) = (own?, multiplier?);
    let (crit, total) = (lists.actor.get("EnemyCritEffect")?, of_type(lists, ty, "EnemyDamage")?);
    let converted = total / unlucky? - own * multiplier * crit;
    let converted = if converted.abs() > 1e-6 { converted } else { 0.0 };
    let sign = if converted > 0.0 {
        "+"
    } else if converted < 0.0 {
        "-"
    } else {
        ""
    };
    Some(json!({
        "type": ty,
        "value": whole(own).to_string(),
        "mult": format!("{multiplier:.2}"),
        "crit": format!("{crit:.2}"),
        "convMult": format!("{sign}{}", whole(converted.abs())),
        "final": whole(total).to_string(),
        "from": if lists.is_configured(&format!("enemy{ty}Damage")) { "Config" } else { "Default" },
    }))
}

fn after_mitigation(lists: &Lists, ty: &str) -> Option<Value> {
    let [damage, multiplier] = ["TakenDamage", "TakenHitMult"].map(|number| of_type(lists, ty, number));
    let (damage, multiplier, taken) = (damage?, multiplier?, step(lists, ty, "TakenHit")?);
    Some(json!({
        "type": ty,
        "incoming": format!("{damage:.1} incoming damage"),
        "mult": format!("x {multiplier:.3} damage mult"),
        "value": whole((taken - 1e-9).ceil()).to_string(),
    }))
}

fn taken_from(lists: &Lists, ty: &str) -> Option<Vec<Value>> {
    let share = |source: &str| Some(of_type(lists, source, "EnemyDamage")? * step(lists, source, &format!("TakenAs{ty}"))?);
    let row = |source: &str, damage: f64| json!({ "type": source, "value": whole(damage).to_string() });
    let mut rows = vec![row(ty, share(ty)?)];
    for source in DAMAGE_TYPES.iter().filter(|source| **source != ty) {
        let damage = share(source)?;
        if damage > 0.0 {
            rows.push(row(source, damage));
        }
    }
    Some(rows)
}
