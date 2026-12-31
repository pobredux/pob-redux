//! Searches of the trade site for items like one that is worn or looked at.

use redux_core::{Game, Result};
use redux_data::trade_words::OptionId;
use redux_items::bench::{mod_text, Bench};
use redux_items::data::ItemData;
use redux_items::item::{Item, ModLine};
use redux_items::pattern::capture;
use redux_items::range::{apply_range, Range};
use serde_json::{json, Map, Value};

use super::search::{in_link, link_state, POE2_SITE};
use super::{category, failed, lua_number, not_native, number, sockets, text, Method, Session};
use crate::reads::Words;
use crate::trade_ids::SiteStats;
use crate::ReduxEngine;

pub(in crate::session) const METHODS: &[(&str, Method)] = &[("buy_similar_info", info), ("buy_similar_url", url)];

const LISTED: [(&str, &str); 4] = [("securable", "Instant Buyout"), ("available", "Instant Buyout & In Person"), ("online", "In Person (Online)"), ("any", "Any")];
const REALMS: [(&str, &str); 3] = [("PC", ""), ("PS4", "sony/"), ("Xbox", "xbox/")];
const POE1_SITE: &str = "https://www.pathofexile.com/trade/search/";
const DEFENCES: [(&str, &str, &str); 4] = [("Armour", "Armour", "ar"), ("Evasion", "Evasion", "ev"), ("EnergyShield", "Energy Shield", "es"), ("Ward", "Ward", "ward")];

/// One row to search by. Lines with the same stat share a row.
struct Row {
    kind: &'static str,
    lines: Vec<String>,
    found: SiteStats,
}

struct Rows {
    is_unique: bool,
    mods: Vec<Row>,
    defences: Vec<(&'static str, f64, &'static str)>,
}

fn sum(own: &Option<OptionId>, more: f64) -> Option<OptionId> {
    let before = if let Some(OptionId::Number(own)) = own { *own } else { 0.0 };
    Some(OptionId::Number(before + more))
}

fn rows(engine: &ReduxEngine, words: &Words, data: &ItemData, item: &Item) -> Result<Rows> {
    let game = engine.game();
    let ids = words.site_ids(game)?;
    let mut sources: Vec<(&str, &Vec<ModLine>)> = vec![("enchant", &item.enchant_lines), ("implicit", &item.implicit_lines), ("explicit", &item.explicit_lines)];
    if game == Game::Poe1 {
        sources.push(("scourge", &item.scourge_lines));
    }
    let mut mods: Vec<Row> = Vec::new();
    for (kind, line) in sources.into_iter().flat_map(|(kind, lines)| lines.iter().map(move |line| (kind, line))) {
        if !item.line_active(data.is_poe2(), line) {
            continue;
        }
        let Some(shown) = mod_text(data, &ModLine { extra: None, ..line.clone() }, false) else { continue };
        let text = line.range.map_or_else(|| line.line.clone(), |range| apply_range(data, &line.line, &Range::One(range), line.value_scalar, None));
        let found = ids.find(data, &text, kind, |skill| engine.skills().effects.contains_key(skill));
        let same = mods.iter_mut().find(|own| !found.is_option && !found.ids.is_empty() && own.kind == kind && own.found.ids == found.ids);
        match same {
            Some(own) => {
                if let Some(OptionId::Number(value)) = found.value {
                    own.found.value = sum(&own.found.value, if own.found.inverted == found.inverted { value } else { -value });
                }
                own.lines.push(shown);
            }
            None => mods.push(Row { kind, lines: vec![shown], found }),
        }
    }
    let is_unique = item.is_unique();
    let is_armour = !is_unique && item.base.as_ref().is_some_and(|base| base.has("armour"));
    let defences = DEFENCES.iter().filter(|_| is_armour).filter_map(|(key, label, id)| {
        let value = item.armour.get(*key).and_then(|own| own.as_num()).filter(|own| *own > 0.0)?;
        Some((if *key == "Ward" && game == Game::Poe2 { "Runic Ward" } else { label }, value, *id))
    });
    Ok(Rows { is_unique, mods, defences: defences.collect() })
}

/// The item that is asked about and the slot it goes in.
fn asked_item(bench: &Bench, data: &ItemData, method: &str, params: &Value) -> Result<(Item, String)> {
    let slot = text(params, "slot").unwrap_or_default();
    let known = |slot: &str| bench.slot(slot).map(|_| ()).ok_or_else(|| failed(format!("unknown slot {slot}")));
    if let Some(raw) = text(params, "raw") {
        known(slot)?;
        let item = Item::from_raw(data, raw);
        return if item.base.is_some() { Ok((item, slot.into())) } else { Err(failed("could not read that item")) };
    }
    match text(params, "side") {
        Some("mine") => {
            known(slot)?;
            let item = bench.item_in(slot).ok_or_else(|| failed(format!("nothing is equipped in {slot}")))?;
            return Ok((item.clone(), slot.into()));
        }
        Some("theirs") => return Err(not_native(method)),
        _ => {}
    }
    let item = number(&params["itemId"]).and_then(|id| bench.items.get(&(id as i64))).ok_or_else(|| failed(format!("unknown item {}", params["itemId"])))?;
    if let Some(slot) = bench.slots.iter().find(|own| own.item != 0 && bench.items.get(&own.item).is_some_and(|own| std::ptr::eq(own, item))) {
        return Ok((item.clone(), slot.name.clone()));
    }
    // An item that is not worn has the category of the slot its type goes in.
    let slot = match item.kind() {
        own @ ("Body Armour" | "Helmet" | "Gloves" | "Boots" | "Amulet" | "Belt" | "Jewel") => own,
        "Ring" => "Ring 1",
        "Flask" => "Flask 1",
        own if own.contains("Jewel") => "Jewel",
        _ => "Weapon 1",
    };
    Ok((item.clone(), slot.into()))
}

fn plain(value: &Option<OptionId>) -> Value {
    match value {
        None => Value::Null,
        Some(OptionId::Number(own)) => lua_number(*own),
        Some(OptionId::Text(own)) => json!(own),
    }
}

fn info(session: &mut Session, params: &Value) -> Result<Value> {
    let bench = session.bench()?;
    let data = session.item_data()?;
    let (item, slot) = asked_item(&bench, data, "buy_similar_info", params)?;
    let own = rows(&session.engine, session.engine.words(), data, &item)?;
    let in_slot = bench.slot(&slot).map(|own| own.name.clone()).or_else(|| sockets(&bench).first().filter(|_| slot == "Jewel").map(|own| own.name.clone()));
    let mods = own.mods.iter().map(|row| {
        json!({
            "lines": row.lines, "type": row.kind, "searchable": !row.found.ids.is_empty(), "value": plain(&row.found.value),
            "ranged": !row.found.is_option && row.found.value.is_some(),
        })
    });
    Ok(json!({
        "name": item.name,
        "compareSlot": in_slot,
        "unique": own.is_unique,
        "category": item.base.as_ref().map_or("Item", |base| base.kind.as_str()),
        "baseName": item.base_name,
        "realms": if data.is_poe2() { json!(["PoE2"]) } else { json!(REALMS.map(|own| own.0)) },
        "listed": LISTED.map(|own| own.1),
        "listedStatus": LISTED.map(|own| own.0),
        "defences": own.defences.iter().map(|(label, value, _)| json!({ "label": label, "value": value.floor() as i64 })).collect::<Vec<_>>(),
        "mods": mods.collect::<Vec<_>>(),
    }))
}

fn between(least: Option<f64>, most: Option<f64>) -> Option<Value> {
    let own: Map<String, Value> = [("min", least), ("max", most)].into_iter().filter_map(|(name, own)| Some((name.to_string(), lua_number(own?)))).collect();
    (!own.is_empty()).then_some(Value::Object(own))
}

fn stat_filter(game: Game, id: &str, found: &SiteStats, asked: &Value) -> Value {
    let mut out = json!({ "id": id });
    let value = if found.is_option {
        let own = plain(&found.value);
        match game {
            _ if own.is_null() => Some(json!([])),
            Game::Poe1 if !id.contains("timeless") => Some(json!({ "option": own })),
            _ => Some(json!({ "min": own, "max": own })),
        }
    } else if found.value.is_some() {
        let (least, most) = (number(&asked["min"]), number(&asked["max"]));
        if found.inverted { between(most.map(|own| -own), least.map(|own| -own)) } else { between(least, most) }
    } else {
        None
    };
    if let Some(value) = value {
        out["value"] = value;
    }
    out
}

/// The unique's name as the site has it.
fn unique_name(data: &ItemData, item: &Item) -> Option<String> {
    let own = item.title.as_deref().unwrap_or(&item.name);
    let own = own.strip_prefix("Foulborn ").map_or(own, str::trim_start).trim_end();
    let own = capture(own, "^(.-)%s+%d+$").unwrap_or(own).to_lowercase();
    let titles = data.uniques().values().filter_map(|unique| unique.title.as_deref());
    titles.filter(|title| own.contains(&title.to_lowercase())).max_by_key(|title| title.len()).map(str::to_string)
}

fn url(session: &mut Session, params: &Value) -> Result<Value> {
    let game = session.game();
    let bench = session.bench()?;
    let data = session.item_data()?;
    let (item, slot) = asked_item(&bench, data, "buy_similar_url", params)?;
    let own = rows(&session.engine, session.engine.words(), data, &item)?;
    let mut query = Map::new();
    let mut filters = Map::new();
    if own.is_unique {
        query.extend(unique_name(data, &item).map(|own| ("name".to_string(), own.into())));
        query.extend(item.base_name.as_ref().map(|own| ("type".to_string(), own.as_str().into())));
        if item.foulborn {
            filters.insert("misc_filters".into(), json!({ "filters": { "foulborn_item": { "option": "true" } } }));
        }
    } else {
        if let Some((kind, _)) = category(game, &slot, item.kind.as_deref()) {
            filters.insert("type_filters".into(), json!({ "filters": { "category": { "option": kind } } }));
        }
        if params["baseType"] == true {
            query.extend(item.base_name.as_ref().map(|own| ("type".to_string(), own.as_str().into())));
        }
        if let Some(level) = between(number(&params["ilvlMin"]), number(&params["ilvlMax"])) {
            filters.insert("misc_filters".into(), json!({ "filters": { "ilvl": level } }));
        }
        let asked = |at: usize| &params["defences"][at];
        let chosen = own.defences.iter().enumerate().filter(|(at, _)| asked(*at)["checked"] == true);
        let chosen: Map<String, Value> = chosen.filter_map(|(at, own)| Some((own.2.to_string(), between(number(&asked(at)["min"]), number(&asked(at)["max"]))?))).collect();
        if !chosen.is_empty() {
            filters.insert(if game == Game::Poe2 { "equipment_filters" } else { "armour_filters" }.into(), json!({ "filters": chosen }));
        }
    }
    let mut needed = Vec::new();
    let mut either = Vec::new();
    for (at, row) in own.mods.iter().enumerate().filter(|(at, _)| params["mods"][*at]["checked"] == true) {
        let mut own: Vec<Value> = row.found.ids.iter().map(|id| stat_filter(game, id, &row.found, &params["mods"][at])).collect();
        match own.len() {
            0 => {}
            1 => needed.append(&mut own),
            _ => either.push(json!({ "type": "count", "value": { "min": 1 }, "filters": own })),
        }
    }
    let listed = number(&params["listed"]).unwrap_or(1.0);
    let status = LISTED.iter().zip(1..).find(|(_, at)| f64::from(*at) == listed).map_or("available", |(own, _)| own.0);
    query.insert("status".into(), json!({ "option": status }));
    query.insert("stats".into(), std::iter::once(json!({ "type": "and", "filters": needed })).chain(either).collect());
    if !filters.is_empty() {
        query.insert("filters".into(), Value::Object(filters));
    }
    let chosen = |name: &str| text(params, name).filter(|own| !own.is_empty());
    let site = match game {
        Game::Poe2 => format!("{POE2_SITE}poe2/"),
        Game::Poe1 => format!("{POE1_SITE}{}", REALMS.iter().find(|own| Some(own.0) == chosen("realm")).map_or("", |own| own.1)),
    };
    let league = in_link(chosen("league").unwrap_or("Standard"));
    Ok(json!({ "url": format!("{site}{league}/{}", link_state(&Value::Object(query))?) }))
}
