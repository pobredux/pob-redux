use redux_calc::ItemChange;
use redux_core::{Error, Result, SavedNumbers};
use serde_json::{json, Value};

use super::{Ask, Handler};
use crate::ReduxEngine;

pub const METHODS: &[(&str, Handler)] = &[
    ("item_outputs", Handler::Overlay(item_outputs)),
    ("item_stat_names", Handler::Native(stat_names)),
    ("item_tooltip", Handler::Asking(|engine, params, ask| with_native_numbers(engine, "item_tooltip", params, ask))),
    ("preview_item", Handler::Asking(|engine, params, ask| with_native_numbers(engine, "preview_item", params, ask))),
];

fn change(request: &Value) -> Result<ItemChange<'_>> {
    let slot = request["slot"].as_str();
    let item = request["raw"].as_str();
    if request["toggle"] == true {
        let item = item.ok_or_else(|| Error::InvalidData("a flask to switch has no text".into()))?;
        return Ok(ItemChange::Toggle { slot, item });
    }
    let slot = slot.ok_or_else(|| Error::InvalidData("PoB asked for a change that is not an item".into()))?;
    Ok(ItemChange::Replace { slot, item })
}

fn changes(requests: &Value) -> Result<Vec<ItemChange<'_>>> {
    requests.as_array().into_iter().flatten().map(change).collect()
}

fn as_json(numbers: &SavedNumbers) -> Value {
    let stats = |list: &[(&'static str, f64)]| Value::Object(list.iter().map(|&(name, value)| (name.to_string(), json!(value))).collect());
    json!({ "player": stats(&numbers.player), "minion": stats(&numbers.minion) })
}

/// PoB says which changes it would calculate, then writes its answer with the native numbers in place of its own.
fn with_native_numbers(engine: &ReduxEngine, method: &str, params: &Value, ask: Ask) -> Result<Value> {
    let asked = ask("calc_requests", &json!({ "method": method, "params": params }))?;
    let changed = engine.numbers_with(&changes(&asked["requests"])?, asked["fullDps"] == true)?;
    let results = changed.into_iter().map(|numbers| Ok(as_json(&numbers?))).collect::<Result<Vec<Value>>>()?;
    let base = as_json(&engine.numbers()?);
    let mut answer = ask("calc_with", &json!({ "method": method, "params": params, "base": base, "results": results }))?;
    answer["native"] = json!(true);
    Ok(answer)
}

/// `before` holds PoB's stats ahead of the change, which name what a skill PoB switched off would have.
fn overlay(stats: &mut Value, numbers: &SavedNumbers, before: Option<&Value>) {
    for (part, list) in [("player", &numbers.player), ("minion", &numbers.minion)] {
        let Some(stats) = stats[part].as_object_mut() else { continue };
        for (name, value) in stats.iter_mut() {
            let native = list.iter().find(|(stat, _)| stat == name).map(|&(_, native)| native);
            // PoB leaves out a stat the skill does not have.
            let known = |native: &f64| !value.is_null() || *native != 0.0 && before.is_some_and(|before| !before[part][name].is_null());
            if let Some(native) = native.filter(known) {
                *value = json!(native);
            }
        }
    }
}

/// The stats `item_outputs` overlays; PoB's numbers stay in the others.
fn stat_names(engine: &ReduxEngine, _params: &Value) -> Result<Value> {
    let numbers = engine.numbers()?;
    let names = |list: &[(&'static str, f64)]| list.iter().map(|&(name, _)| name).collect::<Vec<_>>();
    Ok(json!({ "player": names(&numbers.player), "minion": names(&numbers.minion) }))
}

fn item_outputs(engine: &ReduxEngine, _params: &Value, mut answer: Value) -> Result<Value> {
    let calculated = engine.numbers_with(&changes(&answer["outputs"])?, answer["fullDps"] == true)?;
    let before = answer["base"].clone();
    overlay(&mut answer["base"], &engine.numbers()?, None);
    for (output, numbers) in answer["outputs"].as_array_mut().into_iter().flatten().zip(calculated) {
        // PoB keeps the answers the native engine does not have.
        let Ok(numbers) = numbers else { continue };
        overlay(&mut output["stats"], &numbers, Some(&before));
        output["native"] = json!(true);
    }
    Ok(answer)
}
