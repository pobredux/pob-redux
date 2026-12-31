use std::collections::BTreeSet;

use redux_core::{Build, Game, Result};
use redux_data::display_stats::Answered;
use serde_json::{json, Map, Value};

use super::sidebar::Panel;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[
    ("overview_stat_catalog", overview_stat_catalog),
    ("get_stats", get_stats),
    ("list_stat_keys", list_stat_keys),
    ("get_overview_stats", get_overview_stats),
    ("power_stats", power_stats),
];

pub(crate) const COLUMNS: [&str; 4] = ["offence", "resources", "resists", "defences"];
const MOST_IN_A_COLUMN: usize = 6;
const NO_SUCH_KEYS: &str = "these keys do not exist; call list_stat_keys for the real names (Life, FireResist, ColdResist, LightningResist, ChaosResist, TotalEHP, CombinedDPS, Str, Dex, Int)";

fn power_stats(read: &Read) -> Result<Value> {
    let rows = &read.engine.words().sidebar()?.power_stats;
    Ok(json!({ "stats": rows.iter().map(|own| json!({ "stat": own.stat, "label": own.label })).collect::<Vec<_>>() }))
}

fn overview_stat_catalog(read: &Read) -> Result<Value> {
    let words = read.engine.words().sidebar()?;
    let mut seen = BTreeSet::new();
    let of_player = words.player.iter().map(|own| (own.stat.clone(), own, false));
    let of_minion = words.minion.iter().map(|own| (format!("Minion.{}", own.stat), own, true));
    let mut rows = Vec::new();
    for (key, own, minion) in of_player.chain(of_minion) {
        if seen.insert(key.clone()) {
            let format = own.format.as_deref().unwrap_or("d");
            rows.push(json!({ "key": key, "label": own.label, "fmt": format, "pc": own.is_percent, "mod": own.is_multiplier, "minion": minion }));
        }
    }
    Ok(json!({ "stats": rows }))
}

fn json_of(own: Answered) -> Option<Value> {
    match own {
        Answered::Number(own) => Some(json!(own)),
        Answered::Is(own) => Some(json!(own)),
        Answered::Text(own) => Some(json!(own)),
        Answered::Nothing => None,
    }
}

fn everything(panel: &Panel) -> Map<String, Value> {
    panel.names().into_iter().filter_map(|name| Some((name.clone(), json_of(panel.number(false, &name))?))).collect()
}

/// The real name of a stat that a caller may write as "life", "fire_resist" or "lightning resistance".
fn real_name<'s>(known: &'s Map<String, Value>, wanted: &str) -> Option<&'s String> {
    if let Some((name, _)) = known.get_key_value(wanted) {
        return Some(name);
    }
    let words = wanted.to_lowercase();
    let words = words.split(|letter: char| letter.is_whitespace() || letter == '_' || letter == '-').map(|word| match word {
        "resistance" | "res" => "resist",
        "ehp" => "totalehp",
        "hp" => "life",
        "strength" => "str",
        "dexterity" => "dex",
        "intelligence" => "int",
        word => word,
    });
    let wanted: String = words.collect();
    if wanted == "resist" {
        return None;
    }
    let with = |wanted: String| known.keys().find(|name| name.eq_ignore_ascii_case(&wanted));
    with(wanted.clone()).or_else(|| with(format!("{wanted}resist"))).or_else(|| with(format!("total{wanted}"))).or_else(|| with(format!("{wanted}mod")))
}

fn picked(panel: &Panel, fields: &[&str]) -> (Map<String, Value>, Vec<String>) {
    let known = everything(panel);
    let (mut out, mut unknown) = (Map::new(), Vec::new());
    for field in fields {
        if let Some(name) = field.strip_prefix("Minion.") {
            out.insert((*field).into(), json!(json_of(panel.number(true, name))));
        } else if let Some(name) = real_name(&known, field) {
            out.insert((*field).into(), known[name].clone());
            out.insert(name.clone(), known[name].clone());
        } else {
            out.insert((*field).into(), Value::Null);
            unknown.push((*field).to_string());
        }
    }
    (out, unknown)
}

fn get_stats(read: &Read) -> Result<Value> {
    let panel = Panel::new(read, &read.settled())?;
    let rev = read.session.rev;
    let Some(fields) = read.params["fields"].as_array() else {
        return Ok(json!({ "stats": everything(&panel), "rev": rev }));
    };
    let fields: Vec<&str> = fields.iter().filter_map(Value::as_str).collect();
    let (stats, unknown) = picked(&panel, &fields);
    if unknown.is_empty() {
        return Ok(json!({ "stats": stats, "rev": rev }));
    }
    Ok(json!({ "stats": stats, "rev": rev, "unknown": unknown, "hint": NO_SUCH_KEYS }))
}

fn list_stat_keys(read: &Read) -> Result<Value> {
    let panel = Panel::new(read, &read.settled())?;
    let mut keys: Vec<String> = everything(&panel).into_iter().map(|(name, _)| name).collect();
    keys.sort_unstable();
    Ok(json!({ "keys": keys }))
}

fn is_key(name: &str) -> bool {
    let own = name.strip_prefix("Minion.").unwrap_or(name);
    !own.is_empty() && own.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The names that a column of the overview can hold, each once.
pub(crate) fn column_of<'n>(game: Game, names: impl Iterator<Item = &'n str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = match name {
            "Darkness" if game == Game::Poe2 => "Nightguard",
            "ReservedDarkness" if game == Game::Poe2 => "ReservedNightguard",
            name => name,
        };
        if is_key(name) && out.len() < MOST_IN_A_COLUMN && !out.iter().any(|own| own == name) {
            out.push(name.into());
        }
    }
    out
}

/// The stats a player picked for a column of the overview.
pub(crate) fn picked_column(build: &Build, id: &str) -> Option<Vec<String>> {
    let sections = build.unread.get("")?.xml.iter().filter(|own| own.starts_with("<OverviewStats"));
    let column = sections.flat_map(|own| own.split("<Column ").skip(1)).filter(|own| own.contains(&format!("id=\"{id}\""))).last()?;
    let (_, stats) = column.split_once("stats=\"")?;
    Some(column_of(build.game, stats.split('"').next()?.split(',')))
}

fn get_overview_stats(read: &Read) -> Result<Value> {
    let panel = Panel::new(read, &read.settled())?;
    let columns: Vec<(&str, Option<Vec<String>>)> = COLUMNS.iter().map(|id| (*id, picked_column(read.build, id))).collect();
    let mut fields: Vec<&str> = read.params["fields"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    fields.extend(columns.iter().filter_map(|(_, own)| own.as_ref()).flatten().map(String::as_str));
    let columns: Map<String, Value> = columns.iter().map(|(id, own)| ((*id).to_string(), json!(own))).collect();
    Ok(json!({ "columns": columns, "stats": picked(&panel, &fields).0, "minion": panel.has_minion() }))
}
