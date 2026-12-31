//! The current value of the stats that the passive tree and the optimiser can rank by.

use redux_core::Result;
use redux_data::display_stats::Answered;
use serde_json::{json, Map, Value};

use super::calcs::Tab;
use super::items::Numbers;
use super::{Answer, Read};
use crate::bridge::power::ranked_stat;

pub(super) const METHODS: &[(&str, Answer)] = &[("power_stat_values", power_stat_values)];

fn power_stat_values(read: &Read) -> Result<Value> {
    let listed = &read.engine.words().sidebar()?.power_stats;
    let tab = Tab::of(read, read.build.clone())?;
    let (panel, view) = (tab.panel(), tab.view());
    let outputs = &view.outputs;
    let of_tab = |is_minion: bool| {
        let known = |name: &str| if let Answered::Number(own) = panel.number(is_minion, name) { Some(own) } else { None };
        tab.own_numbers(read, is_minion, &known).map(|own| own.numbers)
    };
    let (own, own_minion) = (of_tab(false)?, if panel.has_minion() { of_tab(true)? } else { Default::default() });
    let of_hands = |name: &str| {
        let hands: Vec<f64> = ["MainHand", "OffHand"].iter().filter_map(|hand| outputs.player.get(&format!("{hand}.{name}"))).collect();
        (!hands.is_empty()).then(|| hands.iter().sum::<f64>() / hands.len() as f64)
    };
    let player = |name: &str| match panel.number(false, name) {
        Answered::Number(own) => Some(own),
        _ => outputs.player.get(name).or_else(|| of_hands(name)).or_else(|| own.get(name).copied()),
    };
    let minion = |name: &str| match panel.number(true, name) {
        Answered::Number(own) => Some(own),
        _ => outputs.minion.as_ref().and_then(|own| own.get(name)).or_else(|| own_minion.get(name).copied()),
    };
    let ranked = |name: &str| ranked_stat(read.engine, read.build, &view.out, name);
    let of_ailment = |name: &str| {
        let share = own.get(name).copied()?;
        let dealt = player(&name.replace("Chance", "DPS")).unwrap_or(0.0);
        Some(if dealt > 0.0 { share * 100.0 } else { 0.0 })
    };
    let value_of = |name: &str| match name {
        "FullDPS" => read.engine.full_dps(read.build).map(|full| full.total),
        "EffectiveLootRarityMod" => Some(Numbers::new(read.engine, view, read.build).scaled(&["LootRarity"])),
        "BleedChance" | "IgniteChance" if of_ailment(name).is_some() => of_ailment(name),
        "EnemyStunDuration" if view.base.skill.is_attack => None,
        "AverageDamage" | "TotalDot" => Some(player(name).unwrap_or(0.0) + minion(name).unwrap_or(0.0)),
        _ if name.contains("DPS") && !name.starts_with("Minion") => Some(player(name).unwrap_or(0.0) + minion(name).unwrap_or(0.0)),
        _ => name.strip_prefix("Minion").map_or_else(|| player(name), minion).or_else(|| ranked(name)),
    };
    let asked = read.params["stats"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let values: Map<String, Value> = asked.map(|name| {
        let is_listed = listed.iter().any(|own| own.stat.as_deref() == Some(name));
        (name.to_string(), json!(is_listed.then(|| value_of(name).unwrap_or(0.0)).filter(|value| value.is_finite())))
    }).collect();
    Ok(json!({ "values": values }))
}
