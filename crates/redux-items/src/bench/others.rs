use serde_json::{json, Value};

use super::tooltip::mod_text;
use super::{as_number, as_text, answer, Answer, Bench, Change, Fit};
use crate::data::ItemData;
use crate::item::Item;

/// The item commands that also read the build beside the open one.
pub fn answer_beside(data: &ItemData, mine: &Bench, theirs: Option<&Bench>, method: &str, params: &Value) -> Option<Result<Answer, String>> {
    if !matches!(method, "compare_items" | "compare_item_text" | "compare_copy_item") {
        return None;
    }
    let Some(theirs) = theirs else {
        return Some(Err("no comparison build is loaded; call compare_add first".into()));
    };
    Some(match method {
        "compare_items" => Ok(Answer::from(rows(mine, theirs, params["onlyDifferences"] == true))),
        "compare_item_text" => text(data, if params["side"] == "mine" { mine } else { theirs }, params).map(Answer::from),
        _ => copy(data, mine, theirs, params),
    })
}

fn rows(mine: &Bench, theirs: &Bench, different: bool) -> Value {
    let shown = |item: Option<&Item>| item.map(|i| json!({ "name": i.name, "rarity": i.rarity }));
    let rows: Vec<Value> = mine
        .slots
        .iter()
        .filter(|s| s.shown && !s.inactive)
        .filter_map(|slot| {
            let (own, other) = (mine.items.get(&slot.item), theirs.item_in(&slot.name));
            let same = own.map(|i| &i.name) == other.map(|i| &i.name);
            (!same || !different).then(|| json!({ "slot": slot.name, "label": slot.label, "nodeId": slot.node_id, "mine": shown(own), "theirs": shown(other), "same": same }))
        })
        .collect();
    json!({ "rows": rows })
}

fn stored(data: &ItemData, item: &Item) -> String {
    if item.raw.is_empty() {
        item.text(data)
    } else {
        item.raw.clone()
    }
}

fn text(data: &ItemData, side: &Bench, params: &Value) -> Result<Value, String> {
    let name = as_text(&params["slot"]).unwrap_or_default();
    side.slot(&name).ok_or_else(|| format!("unknown slot {name}"))?;
    let item = side.item_in(&name);
    Ok(json!({ "text": item.map(|i| stored(data, i)), "name": item.map(|i| &i.name) }))
}

fn copy(data: &ItemData, mine: &Bench, theirs: &Bench, params: &Value) -> Result<Answer, String> {
    let name = as_text(&params["slot"]).unwrap_or_default();
    theirs.slot(&name).ok_or_else(|| format!("unknown slot {name}"))?;
    let item = theirs.item_in(&name).ok_or_else(|| format!("the comparison build has nothing in {name}"))?;
    let mut item = Item::from_raw(data, &stored(data, item));
    item.base.as_ref().ok_or("could not read that item")?;
    if !Fit::item(&item).is_some_and(|fit| mine.fits(data, fit, &name)) {
        return Err(format!("{} does not fit {name}", item.name));
    }
    item.id = Some(mine.next_id());
    let value = json!({ "ok": true, "slot": name, "itemName": item.name });
    Ok(Answer { value, change: Change::Equip { item: Box::new(item), slot: name } })
}

/// What tells a worn item from another: its name and the modifiers that count.
fn key(data: &ItemData, item: &Item) -> (String, i64, Option<u32>, Vec<String>) {
    let lists = [&item.enchant_lines, &item.rune_lines, &item.implicit_lines, &item.explicit_lines];
    let active = lists.into_iter().flatten().filter(|line| item.line_active(data.is_poe2(), line));
    let mut lines: Vec<String> = active.map(|line| mod_text(data, line, false).unwrap_or_else(|| line.line.clone())).collect();
    lines.sort();
    (item.name.clone(), item.quality.unwrap_or(0.0) as i64, item.variant, lines)
}

/// The slots in which the builds wear different items, with the text of the other build's item.
pub fn worn_differences(data: &ItemData, mine: &Bench, theirs: &Bench) -> Value {
    let worn = |bench: &Bench| -> Vec<String> { bench.slots.iter().filter(|s| s.shown && !s.inactive && bench.items.contains_key(&s.item)).map(|s| s.name.clone()).collect() };
    let (own, other) = (worn(mine), worn(theirs));
    let all = own.iter().chain(other.iter().filter(|name| !own.contains(name)));
    let rows = all.filter_map(|name| {
        let a = mine.item_in(name).filter(|_| own.contains(name));
        let b = theirs.item_in(name).filter(|_| other.contains(name));
        (a.map(|item| key(data, item)) != b.map(|item| key(data, item))).then(|| {
            let text = b.map(|item| stored(data, item).split_inclusive('\n').filter(|line| !line.starts_with("Unique ID: ")).collect::<String>());
            json!({ "slot": name, "mine": a.map(|i| &i.name), "theirs": b.map(|i| &i.name), "theirsText": text })
        })
    });
    rows.collect()
}

pub enum SharedChange {
    None,
    Add(Box<Item>),
    Remove(usize),
}

/// The commands of the item list that every build shares.
pub fn answer_shared(data: &ItemData, bench: &Bench, shared: &[Item], method: &str, params: &Value) -> Option<Result<(Answer, SharedChange), String>> {
    let listed = |items: &[&Item]| {
        let row = |(at, item): (usize, &&Item)| json!({ "index": at + 1, "name": item.name, "baseName": item.base_name, "rarity": item.rarity, "raw": item.text(data) });
        Answer::from(json!({ "items": items.iter().enumerate().map(row).collect::<Vec<_>>() }))
    };
    let all: Vec<&Item> = shared.iter().collect();
    let picked = || as_number(&params["index"]).and_then(|at| (at as usize).checked_sub(1)).filter(|at| *at < shared.len()).ok_or_else(|| "unknown shared item index".to_string());
    Some(match method {
        "get_shared_items" => Ok((listed(&all), SharedChange::None)),
        "add_shared_item" => added(data, bench, params).map(|item| {
            let row = listed(&all.iter().copied().chain([&item]).collect::<Vec<_>>());
            (row, SharedChange::Add(Box::new(item)))
        }),
        "remove_shared_item" => picked().map(|at| {
            let left: Vec<&Item> = all.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, item)| *item).collect();
            (listed(&left), SharedChange::Remove(at))
        }),
        "equip_shared_item" => picked().and_then(|at| {
            let params = json!({ "text": shared[at].text(data), "slot": params["slotName"] });
            answer(data, bench, "equip_item_raw", &params).unwrap_or_else(|| Err("no answer".into())).map(|a| (a, SharedChange::None))
        }),
        _ => return None,
    })
}

fn added(data: &ItemData, bench: &Bench, params: &Value) -> Result<Item, String> {
    let raw = if params["itemId"].is_null() {
        params["raw"].as_str().ok_or("params.itemId or params.raw is required")?.to_string()
    } else {
        let id = as_number(&params["itemId"]).map(|id| id as i64);
        let item = id.and_then(|id| bench.items.get(&id)).ok_or_else(|| format!("unknown item id {}", as_text(&params["itemId"]).unwrap_or_default()))?;
        item.text(data)
    };
    Some(Item::from_raw(data, &raw)).filter(|i| i.base.is_some()).ok_or_else(|| "unrecognised item text".into())
}
