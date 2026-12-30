use redux_calc::ItemChange;
use redux_core::{Error, Result};
use serde_json::{json, Value};

use super::{Ask, Handler};
use crate::ReduxEngine;

pub const METHODS: &[(&str, Handler)] = &[
    ("item_outputs", Handler::Asking(|engine, params, ask| compared(engine, "item_outputs", params, ask))),
    ("item_stat_names", Handler::Native(stat_names)),
    ("item_tooltip", Handler::Asking(|engine, params, ask| compared(engine, "item_tooltip", params, ask))),
    ("preview_item", Handler::Asking(|engine, params, ask| compared(engine, "preview_item", params, ask))),
];

fn change(request: &Value) -> Result<ItemChange<'_>> {
    let slot = request["slot"].as_str();
    let item = request["raw"].as_str();
    if request["toggle"] == true {
        let item = item.ok_or_else(|| Error::InvalidData("a flask to switch has no text".into()))?;
        return Ok(ItemChange::Toggle { slot, item });
    }
    let slot = slot.ok_or_else(|| Error::InvalidData("PoB asked for a change that is not an item".into()))?;
    Ok(ItemChange::Replace { slot, item, edits: false })
}

/// PoB says which changes it would calculate, then writes its answer from the native numbers.
/// It calculates a change itself only when it reads a stat the engine cannot name.
fn compared(engine: &ReduxEngine, method: &str, params: &Value, ask: Ask) -> Result<Value> {
    let mut asked = ask("compare_requests", &json!({ "method": method, "params": params }))?;
    let requests = asked["requests"].as_array().map_or(&[][..], Vec::as_slice);
    let mut answer = if requests.is_empty() {
        asked["answer"].take()
    } else {
        let wanted: Vec<_> = requests.iter().map(|request| Ok((change(request)?, request["fullDps"] == true))).collect::<Result<_>>()?;
        let now = engine.shown_now(wanted.iter().any(|(_, full_dps)| *full_dps))?;
        let changes: Vec<_> = engine.shown_with(&wanted)?.into_iter().map(|after| after.ok().map(|after| now.changes(&after))).collect();
        ask("compare_with", &json!({ "method": method, "params": params, "base": now.all(), "changes": changes }))?
    };
    answer["native"] = json!(true);
    Ok(answer)
}

/// The stats `item_outputs` overlays; PoB's numbers stay in the others.
fn stat_names(engine: &ReduxEngine, _params: &Value) -> Result<Value> {
    let numbers = engine.numbers()?;
    let names = |list: &[(&'static str, f64)]| list.iter().map(|&(name, _)| name).collect::<Vec<_>>();
    Ok(json!({ "player": names(&numbers.player), "minion": names(&numbers.minion) }))
}
