use std::time::{Duration, Instant};

use redux_calc::{CalcOutput, ItemChange};
use redux_core::{Error, Result};
use serde_json::{json, Map, Value};

use super::{Ask, Handler, RESYNC};
use crate::ReduxEngine;

pub const METHODS: &[(&str, Handler)] = &[("gear_opt_step", Handler::Asking(step)), ("optimise_gear", Handler::Asking(run))];

/// Stats the optimiser scores that a saved build does not hold.
fn scored(out: &CalcOutput) -> [(&'static str, f64); 4] {
    let mut hits = [out.physical_max_hit, out.fire_max_hit, out.cold_max_hit, out.lightning_max_hit, out.chaos_max_hit];
    hits.sort_by(f64::total_cmp);
    [
        ("SecondMinimalMaximumHitTaken", hits[1]),
        ("Accuracy", out.accuracy),
        ("MovementSpeedMod", out.movement_speed_mod),
        ("SpellSuppressionChance", out.spell_suppression),
    ]
}

/// Each candidate's stats; null for one the native engine cannot calculate, which PoB then scores.
fn scores(engine: &ReduxEngine, request: &Value) -> Result<Vec<Value>> {
    let slot = request["slot"].as_str().ok_or_else(|| Error::InvalidData("no slot to score items for".into()))?;
    let items: Vec<&str> = request["items"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let changes: Vec<ItemChange> = items.iter().map(|&item| ItemChange::Replace { slot, item: Some(item), edits: true }).collect();
    let calculated = engine.outputs_with(&changes, request["fullDps"] == true)?;
    let score = |(numbers, out): (redux_core::SavedNumbers, CalcOutput)| {
        let extra = scored(&out).into_iter().filter(|(_, value)| value.is_finite());
        let player: Map<String, Value> = numbers.player.iter().copied().chain(extra).map(|(name, value)| (name.into(), json!(value))).collect();
        let minion: Map<String, Value> = numbers.minion.iter().map(|&(name, value)| (name.into(), json!(value))).collect();
        json!({ "player": player, "minion": minion })
    };
    Ok(calculated.into_iter().map(|result| result.map_or(Value::Null, score)).collect())
}

/// PoB picks the candidates and writes the result; the native engine scores each batch it hands over.
fn step(engine: &ReduxEngine, params: &Value, ask: Ask) -> Result<Value> {
    let budget = Duration::from_millis(params["budgetMs"].as_u64().unwrap_or(150));
    let started = Instant::now();
    let mut results = Value::Null;
    loop {
        let left = budget.saturating_sub(started.elapsed()).as_millis().max(1) as u64;
        let mut answer = ask("gear_opt_step", &json!({ "budgetMs": left, "native": true, "results": results }))?;
        let request = answer.as_object_mut().and_then(|answer| answer.remove("request")).unwrap_or(Value::Null);
        if answer["done"] == true || started.elapsed() >= budget {
            return Ok(answer);
        }
        results = Value::Null;
        if !request.is_null() {
            ask(RESYNC, &Value::Null)?;
            results = json!(scores(engine, &request)?);
        }
    }
}

fn run(engine: &ReduxEngine, params: &Value, ask: Ask) -> Result<Value> {
    ask("gear_opt_start", params)?;
    while step(engine, &json!({ "budgetMs": 1000 }), ask)?["done"] != true {}
    ask("gear_opt_result", &Value::Null)
}
