use std::cell::RefCell;
#[path = "timeless_check.rs"]
mod timeless_check;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use pob_engine::{EngineConfig, EngineHandle, Error};
use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

use crate::save_check::{chosen_stages, each_stage, failed};

pub struct Opts {
    pub stages: crate::save_check::Opts,
    pub area: String,
    pub data: PathBuf,
    /// Parameters for every call, in place of the usual ones.
    pub params: Option<Value>,
    pub every: usize,
    pub skip: usize,
    pub keep: Option<PathBuf>,
    /// Asks only this engine, to measure it alone.
    pub alone: Option<String>,
}

struct Pair {
    pob: EngineHandle,
    session: Option<RefCell<Session>>,
}

struct Case {
    method: &'static str,
    params: Value,
}

fn turn(id: &str) -> usize {
    id.bytes().fold(7usize, |own, byte| own.wrapping_mul(31).wrapping_add(byte.into()))
}

const STATS: &[&str] = &[
    "FullDPS", "TotalDPS", "AverageDamage", "Speed", "TotalDot", "IgniteDPS", "LifeRegen", "Armour", "Evasion", "EnergyShield", "Mana", "Str", "TotalAttr", "TotalEHP",
    "SecondMinimalMaximumHitTaken", "PhysicalTakenHit", "CritChance", "CritMultiplier", "EffectiveMovementSpeedMod", "BlockChance", "MeleeAvoidChance", "AreaOfEffectMod",
    "LightRadiusMod", "PoisonDPS",
];

const GEAR: &[&str] = &["Helmet", "Body Armour", "Gloves", "Boots", "Belt", "Amulet", "Ring 1", "Ring 2", "Weapon 1", "Weapon 2"];

fn cases(area: &str, id: &str) -> Vec<Case> {
    let of = |method: &'static str, all: Vec<Value>| all.into_iter().map(|params| Case { method, params }).collect::<Vec<_>>();
    match area {
        "power" => {
            let at = turn(id);
            let own = json!({ "stat": STATS[at % STATS.len()], "maxDepth": 12 });
            of("tree_power", vec![json!({}), json!({ "stat": "CombinedDPS" }), json!({ "stat": "Identity", "maxDepth": 6 }), own])
        }
        "gear" => {
            let at = turn(id);
            let preset = ["balanced", "defence", "damage"][at % 3];
            of("optimise_gear", vec![json!({ "slots": [GEAR[at % GEAR.len()], GEAR[(at / 7 + 5) % GEAR.len()]], "preset": preset, "withScore": true, "replaceUniques": at.is_multiple_of(2) })])
        }
        "skills" => {
            let (kinds, levels) = (["ALL", "NORMAL"][turn(id) % 2], ["match", "max", "default"][turn(id) / 2 % 3]);
            of("optimise_skills", vec![json!({ "supportTypes": kinds, "gemLevelMode": levels, "respectAttributes": turn(id).is_multiple_of(4), "preserveUtility": turn(id).is_multiple_of(5), "passes": 1 + turn(id) / 6 % 2 })])
        }
        "jewels" => {
            let at = turn(id);
            let preset = ["balanced", "defence", "damage"][at % 3];
            let range = [0.5, 1.0, 0.25][at / 3 % 3];
            of("suggest_unique_jewels", vec![json!({ "preset": preset, "range": range, "limit": 10000 })])
        }
        "socketed" => of("suggest_unique_jewels", vec![json!({ "limit": 10000 })]),
        "timeless" => of("timeless_info", vec![Value::Null]),
        "clusters" => {
            let preset = ["balanced", "defence", "damage"][turn(id) % 3];
            of("suggest_cluster_jewels", vec![json!({ "preset": preset, "limit": 100 })])
        }
        "clusters-applied" => of("apply_cluster_jewel", vec![Value::Null]),
        "applied" => of("apply_skill_swaps", vec![Value::Null]),
        "bases" => of("power_stats", vec![Value::Null]),
        _ => Vec::new(),
    }
}

fn near(a: f64, b: f64, scale: f64) -> bool {
    (a - b).abs() <= (1e-3 * a.abs().max(b.abs())).max(2e-6 * scale.abs()).max(1e-6)
}

fn is_same(a: &Value, b: &Value) -> bool {
    let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

fn gear_differences(pob: &Value, own: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["preset", "dpsStat", "weights", "itemLevel", "slots", "unmatchedMods"] {
        if pob[name] != own[name] && !(pob[name].is_number() && near(pob[name].as_f64().unwrap_or(0.0), own[name].as_f64().unwrap_or(0.0), 1.0)) && name != "weights" {
            out.push(format!("{name}: {} / {}", pob[name], own[name]));
        }
    }
    let list = |own: &Value, name: &str| -> BTreeMap<String, Value> {
        own[name].as_array().into_iter().flatten().map(|row| (row["slot"].as_str().unwrap_or_default().to_string(), row.clone())).collect()
    };
    let score = format!("score {:.4} / {:.4}", pob["score"].as_f64().unwrap_or(0.0), own["score"].as_f64().unwrap_or(0.0));
    let (a, b) = (list(pob, "proposals"), list(own, "proposals"));
    let (skipped, ours_skipped) = (list(pob, "skipped"), list(own, "skipped"));
    for slot in pob["slots"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let why = |skipped: &BTreeMap<String, Value>| skipped.get(slot).map(|row| row["reason"].as_str().unwrap_or_default().to_string());
        match (a.get(slot), b.get(slot)) {
            (Some(theirs), Some(ours)) => {
                let groups = |own: &Value| own["affixes"].as_array().into_iter().flatten().map(|own| own["modId"].as_str().unwrap_or_default().to_string()).collect::<std::collections::BTreeSet<_>>();
                let (x, y) = (groups(theirs), groups(ours));
                if theirs["base"] != ours["base"] {
                    out.push(format!("{slot} base: {} / {}", theirs["base"], ours["base"]));
                } else if x != y {
                    let only = |a: &std::collections::BTreeSet<String>, b: &std::collections::BTreeSet<String>| a.difference(b).cloned().collect::<Vec<_>>().join(" ");
                    out.push(format!("{slot} affixes: {} / {} ({score})", only(&x, &y), only(&y, &x)));
                } else {
                    for field in ["type", "title", "replaces", "baseReason", "implicit", "carried", "runes", "lookFor", "requirements"] {
                        let sorted = |own: &Value| {
                            let mut own: Vec<String> = own.as_array().map_or_else(|| vec![own.to_string()], |own| own.iter().map(Value::to_string).collect());
                            own.sort();
                            own
                        };
                        if sorted(&theirs[field]) != sorted(&ours[field]) {
                            out.push(format!("{slot} {field}: {} / {}", theirs[field], ours[field]));
                        }
                    }
                    for (name, value) in theirs["output"].as_object().into_iter().flatten() {
                        let (x, y) = (value.as_f64().unwrap_or(0.0), ours["output"][name].as_f64().unwrap_or(0.0));
                        if !near(x, y, x) {
                            out.push(format!("{slot} output {name}: {x} / {y}"));
                        }
                    }
                }
            }
            (theirs, ours) if theirs.is_some() != ours.is_some() => out.push(format!("{slot} proposed: {:?} / {:?} ({score})", why(&skipped), why(&ours_skipped))),
            _ if why(&skipped) != why(&ours_skipped) => out.push(format!("{slot} skipped: {:?} / {:?}", why(&skipped), why(&ours_skipped))),
            _ => {}
        }
    }
    out
}

fn skill_differences(pob: &Value, own: &Value) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(at: &str, pob: &Value, own: &Value, out: &mut Vec<String>) {
        match (pob, own) {
            (Value::Object(a), Value::Object(b)) => {
                for name in a.keys().chain(b.keys().filter(|name| !a.contains_key(*name))).filter(|name| *name != "ms") {
                    walk(&format!("{at}.{name}"), a.get(name).unwrap_or(&Value::Null), b.get(name).unwrap_or(&Value::Null), out);
                }
            }
            (Value::Array(a), Value::Array(b)) if at.ends_with(".alternatives") => {
                let gains = |own: &[Value]| own.iter().map(|own| (name_of(own), own["metricDelta"].to_string())).collect::<BTreeMap<_, _>>();
                let (a, b) = (gains(a), gains(b));
                for name in a.keys().chain(b.keys().filter(|name| !a.contains_key(*name))) {
                    let close = a.get(name).zip(b.get(name)).is_some_and(|(x, y)| x == y || near(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0), 1000.0));
                    if !close {
                        out.push(format!("{at} {name}: {:?} / {:?}", a.get(name), b.get(name)));
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                for index in 0..a.len().max(b.len()) {
                    walk(&format!("{at}[{index}]"), a.get(index).unwrap_or(&Value::Null), b.get(index).unwrap_or(&Value::Null), out);
                }
            }
            (Value::Number(a), Value::Number(b)) if near(a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0), a.as_f64().unwrap_or(0.0).abs().max(1.0)) => {}
            _ if pob == own => {}
            _ => out.push(format!("{at}: {} / {}", name_of(pob), name_of(own))),
        }
    }
    let name_of_swaps = |own: &Value| own["swaps"].as_array().into_iter().flatten().map(|swap| format!("{}>{}", swap["id"], swap["to"]["name"])).collect::<Vec<_>>().join(" ");
    let (a, b) = (name_of_swaps(pob), name_of_swaps(own));
    if a != b {
        out.push(format!("picks: {a} / {b} ({} / {})", pob["groups"][0]["metricPct"], own["groups"][0]["metricPct"]));
        return out;
    }
    for name in ["metric", "supportTypes", "gemLevelMode", "groups", "preserved", "skipped", "evaluations"] {
        walk(name, &pob[name], &own[name], &mut out);
    }
    out
}

/// Jewels whose own passives PoB's trial leaves on the tree when another takes their socket.
const HOLDS_PASSIVES: [&str; 7] = ["Cluster Jewel", "Timeless Jewel", "Impossible Escape", "Intuitive Leap", "Thread of Hope", "From Nothing", "Unnatural Instinct"];

/// PoB orders equal cluster jewels at random, so a row only has to have a partner of the same worth.
fn cluster_differences(pob: &Value, own: &Value) -> Vec<String> {
    let mut out: Vec<String> = ["before", "sockets", "evaluations", "errors"].iter().flat_map(|name| all_differences(&pob[*name], &own[*name]).into_iter().map(move |own| format!("{name}{own}"))).collect();
    let rows = |own: &Value| own["suggestions"].as_array().cloned().unwrap_or_default();
    let mut open = rows(own);
    let told = |row: &Value| format!("{} {} {} score {} points {}", row["base"], row["enchant"], row["notables"], row["score"], row["points"]);
    for row in rows(pob) {
        let is_even = |other: &Value| {
            let score = |own: &Value| own["score"].as_f64().unwrap_or(0.0);
            row["base"] == other["base"] && row["points"] == other["points"] && (score(&row) - score(other)).abs() <= 0.0015
        };
        match open.iter().position(is_even) {
            Some(at) => drop(open.remove(at)),
            None => out.push(format!("only in PoB: {}", told(&row))),
        }
    }
    out.extend(open.iter().map(|row| format!("only native: {}", told(row))));
    out
}

fn jewel_differences(pob: &Value, own: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["preset", "range", "sockets", "baseline", "notes", "evaluations"] {
        out.extend(all_differences(&pob[name], &own[name]).into_iter().map(|own| format!("{name}{own}")));
    }
    let sockets = || pob["sockets"].as_array().into_iter().flatten().filter(|own| own["sinister"] != true);
    let holds = |own: &Value| HOLDS_PASSIVES.iter().any(|name| own["item"].as_str().is_some_and(|item| item.contains(name)));
    let is_unsure = |row: &Value| match row["slot"].as_str() {
        _ if !row["copies"].is_null() => sockets().any(holds),
        Some(slot) => sockets().any(|own| own["slot"] == slot && holds(own)),
        None => sockets().next().is_some_and(holds),
    };
    let listed = |own: &Value, list: &str, fields: &[&str]| -> BTreeMap<String, Value> {
        let key = |row: &Value| fields.iter().map(|field| row[*field].to_string()).collect::<Vec<_>>().join(" ");
        own[list].as_array().into_iter().flatten().map(|row| (key(row), row.clone())).collect()
    };
    for (list, fields) in [("suggestions", &["name", "slot", "copies"][..]), ("notScored", &["name"]), ("errors", &["name"])] {
        let (a, b) = (listed(pob, list, fields), listed(own, list, fields));
        for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
            let (Some(theirs), Some(ours)) = (a.get(key), b.get(key)) else {
                let row = a.get(key).or(b.get(key)).cloned().unwrap_or_default();
                out.push(format!("{list} {key}: only {} {} {}", if a.contains_key(key) { "in PoB" } else { "native" }, row["score"], row["reason"]));
                continue;
            };
            if list == "suggestions" && is_unsure(theirs) {
                continue;
            }
            let names_none = !theirs["copies"].is_null() && theirs["variants"].as_array().is_some_and(Vec::is_empty);
            if list == "suggestions" && !names_none && theirs["variants"] != ours["variants"] {
                out.push(format!("{list} {key} variants: {} {} / {} {}", theirs["variants"], theirs["score"], ours["variants"], ours["score"]));
                continue;
            }
            if list != "errors" {
                out.extend(all_differences(theirs, ours).into_iter().filter(|own| !(names_none && own.starts_with(".variants"))).map(|own| format!("{list} {key} {own}")));
            }
        }
    }
    out
}

fn name_of(own: &Value) -> String {
    own.get("name").map_or_else(|| own.to_string(), Value::to_string)
}

fn base_differences(pob: &EngineHandle, session: &mut Session) -> Result<Vec<String>, Error> {
    let stats = pob.call("power_stats", Value::Null)?.result;
    let names: Vec<&str> = stats["stats"].as_array().into_iter().flatten().filter_map(|own| own["stat"].as_str()).collect();
    let values = pob.call("power_stat_values", json!({ "stats": names }))?.result;
    let mut out = Vec::new();
    for name in names {
        session.call("tree_power_start", &json!({ "stat": name, "maxDepth": 0 })).map_err(failed)?;
        let own = session.call("tree_power_result", &Value::Null).map_err(failed)?["base"].as_f64().unwrap_or(0.0).abs();
        let theirs = values["values"][name].as_f64().unwrap_or(0.0).abs();
        if !near(theirs, own, theirs) {
            out.push(format!("{name}: {theirs} / {own}"));
        }
    }
    Ok(out)
}

/// Rows where PoB is known to be wrong: it keeps the last stat's scores of cluster passives, leaves a mastery out of what hangs on a passive,
/// cannot switch auras off in a trial, and does not read what a recovery mastery gives.
fn is_pob_slip(stat: &Value, theirs: &Value, ours: &Value) -> bool {
    let is_cluster = theirs["pathDist"] == "Cluster";
    let hangs_more = theirs["allocated"] == true && ours["pathDist"].as_f64() > theirs["pathDist"].as_f64();
    is_cluster && (stat == "Identity" || theirs["name"] == "Lone Messenger") || hangs_more
}

/// One effect of these turns regeneration into recovery every 4 seconds, which PoB does not count.
const RECOVERY_MASTERIES: [&str; 7] = ["10141", "10414", "24481", "27193", "27235", "53517", "61529"];

fn power_differences(pob: &Value, own: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let scale = pob["base"].as_f64().unwrap_or(1.0);
    for name in ["stat", "label"] {
        if pob[name] != own[name] {
            out.push(format!("{name}: {} / {}", pob[name], own[name]));
        }
    }
    if !near(pob["base"].as_f64().unwrap_or(0.0), own["base"].as_f64().unwrap_or(0.0), scale) {
        out.push(format!("base: {} / {}", pob["base"], own["base"]));
    }
    let rows = |own: &Value| -> BTreeMap<String, Value> {
        own["report"].as_array().into_iter().flatten().map(|row| (format!("{} {} {}", row["id"], row["name"], row["pathDist"] == "Cluster"), row.clone())).collect()
    };
    let (rows_pob, rows_own) = (rows(pob), rows(own));
    let slips: std::collections::BTreeSet<String> = rows_pob
        .iter()
        .filter(|(key, theirs)| rows_own.get(*key).is_some_and(|ours| is_pob_slip(&pob["stat"], theirs, ours)))
        .map(|(_, theirs)| theirs["id"].to_string())
        .collect();
    let (a, b) = (&pob["nodes"], &own["nodes"]);
    let empty = serde_json::Map::new();
    let (a, b) = (a.as_object().unwrap_or(&empty), b.as_object().unwrap_or(&empty));
    let mut counts: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut add = |what: &str, sample: String| counts.entry(what.into()).or_insert((0, sample)).0 += 1;
    let mut recovers = false;
    for (id, theirs) in a {
        let Some(ours) = b.get(id) else {
            add("node only in PoB", format!("{id} {theirs}"));
            continue;
        };
        for field in ["s", "o", "d", "p", "dist"] {
            match (theirs[field].as_f64(), ours[field].as_f64()) {
                (Some(x), Some(y)) if near(x, y, if matches!(field, "o" | "d" | "dist") { 1.0 } else { scale }) => {}
                (None, None) => {}
                (None, Some(_)) if field == "dist" => {}
                (Some(x), Some(y)) if field == "d" && y > x && RECOVERY_MASTERIES.contains(&id.as_str()) => recovers = true,
                _ if field == "p" && slips.contains(id) => {}
                (x, y) => add(&format!("node {field}"), format!("{id} {x:?} / {y:?}")),
            }
        }
    }
    let own_rows = || own["report"].as_array().into_iter().flatten();
    let is_mastery: std::collections::BTreeSet<String> = own_rows().filter(|row| row["type"] == "Mastery").map(|row| row["id"].to_string()).collect();
    for (id, ours) in b.iter().filter(|(id, _)| !a.contains_key(*id)) {
        if pob["stat"] == "Identity" || !is_mastery.contains(id) {
            add("node only native", format!("{id} {ours}"));
        }
    }
    let (a, b) = (rows_pob, rows_own);
    for (key, theirs) in &a {
        let Some(ours) = b.get(key) else {
            add("row only in PoB", format!("{key} {}", theirs["power"]));
            continue;
        };
        if is_pob_slip(&pob["stat"], theirs, ours) {
            continue;
        }
        for field in ["power", "pathPower"] {
            if !near(theirs[field].as_f64().unwrap_or(0.0), ours[field].as_f64().unwrap_or(0.0), scale) {
                add(&format!("row {field}"), format!("{key} {} / {}", theirs[field], ours[field]));
            } else if is_same(&theirs[field], &ours[field]) && theirs[format!("{field}Str")] != ours[format!("{field}Str")] {
                add(&format!("row {field}Str"), format!("{key} {} / {} ({} / {})", theirs[format!("{field}Str")], ours[format!("{field}Str")], theirs[field], ours[field]));
            }
        }
        for field in ["allocated", "pathDist", "type", "stats"] {
            if theirs[field] != ours[field] {
                add(&format!("row {field}"), format!("{key} {} / {}", theirs[field], ours[field]));
            }
        }
    }
    for (key, ours) in b.iter().filter(|(key, _)| !a.contains_key(*key)) {
        if pob["stat"] != "Identity" || ours["type"] != "Mastery" {
            add("row only native", format!("{key} {}", ours["power"]));
        }
    }
    for name in ["singleStat", "offence", "defence", "offencePerPoint", "defencePerPoint"] {
        if recovers && name.starts_with("defence") {
            continue;
        }
        let (x, y) = (pob["max"][name].as_f64().unwrap_or(0.0), own["max"][name].as_f64().unwrap_or(0.0));
        if !near(x, y, if name == "singleStat" { scale } else { 1.0 }) {
            out.push(format!("max {name}: {x} / {y}"));
        }
    }
    out.extend(counts.into_iter().map(|(what, (count, sample))| format!("{count}x {what}: {sample}")));
    out
}

const SOCKETED: usize = 24;

/// Compares what a jewel does natively with PoB's build after it holds that jewel, which counts passives that PoB's own trial leaves as they were.
fn socketed_differences(pob: &EngineHandle, own: &Value, seed: usize, reload: &dyn Fn() -> Result<(), Error>) -> Result<Vec<String>, Error> {
    let sockets: Vec<&Value> = own["sockets"].as_array().into_iter().flatten().filter(|own| own["sinister"] != true).collect();
    let every: Vec<&Value> = sockets.iter().map(|own| &own["slot"]).collect();
    let holds = |slot: &str| sockets.iter().any(|own| own["slot"] == slot && HOLDS_PASSIVES.iter().any(|name| own["item"].as_str().is_some_and(|item| item.contains(name))));
    let rows: Vec<&Value> = own["suggestions"].as_array().into_iter().flatten().filter(|row| row["copies"].is_null()).collect();
    let step = (rows.len() / SOCKETED).max(1);
    let mut out = Vec::new();
    for row in rows.iter().skip(seed % step).step_by(step) {
        let slots = if row["slot"].is_null() { every.clone() } else { vec![&row["slot"]] };
        let names: Vec<&str> = row["delta"].as_object().into_iter().flatten().map(|(name, _)| name.as_str()).chain(["CombinedDPS", "TotalEHP", "Life", "EnergyShield"]).collect();
        let code = format!(
            "local B=__bridge; local b=launch.main.modes.BUILD; local p={}; local slot, held; local function read() local o=b.calcsTab.mainOutput; local r={{}}; for _,k in ipairs(p.names) do r[k]=o[k] or 0 end; r.MinionDPS=o.Minion and o.Minion.CombinedDPS or 0; return r end; local before=read(); local item=new('Item'):Item(p.raw); b.itemsTab:AddItem(item,true); local ok,why; for _,own in ipairs(p.slots) do slot=own; held=b.itemsTab.slots[own].selItemId; ok,why=pcall(B.equip_item,{{slot=own,itemId=item.id}}); if ok then break end end; local after=ok and read(); if ok then B.equip_item({{slot=slot,itemId=held}}) end; b.itemsTab:DeleteItem(item,true); if not ok then error(why,0) end; local d={{}}; for k,v in pairs(after) do d[k]=v-before[k] end; return {{slot=slot,change=d}}",
            lua_table(&json!({ "slots": slots, "raw": row["raw"], "names": names }))
        );
        let what = format!("{} {} {}", row["item"], row["variants"], row["slot"]);
        match pob.eval(&code) {
            Err(why) => out.push(format!("{what}: {}", why.to_string().lines().next().unwrap_or_default())),
            Ok(theirs) => {
                if theirs["slot"].as_str().is_some_and(holds) {
                    reload()?;
                }
                for (name, theirs) in theirs["change"].as_object().into_iter().flatten() {
                    let (x, y) = (theirs.as_f64().unwrap_or(0.0), row["delta"][name].as_f64().unwrap_or(0.0));
                    let base = own["baseline"][name].as_f64().unwrap_or(0.0);
                    if (x - y).abs() > 0.011 && !near(x, y, base) {
                        out.push(format!("{what} {name}: {x:.2} / {y}"));
                    }
                }
            }
        }
    }
    Ok(out)
}

fn lua_table(value: &Value) -> String {
    match value {
        Value::Object(own) => format!("{{{}}}", own.iter().map(|(name, own)| format!("[{name:?}]={}", lua_table(own))).collect::<Vec<_>>().join(",")),
        Value::Array(own) => format!("{{{}}}", own.iter().map(lua_table).collect::<Vec<_>>().join(",")),
        Value::String(own) => format!("[==[\n{own}]==]"),
        other => other.to_string(),
    }
}

fn picked_swaps(pob: &EngineHandle) -> Result<Value, Error> {
    let found = pob.call("optimise_skills", json!({ "supportTypes": "ALL", "gemLevelMode": "match" }))?.result;
    let groups = found["groups"].as_array().into_iter().flatten();
    let swaps = groups.flat_map(|group| group["swaps"].as_array().into_iter().flatten()).filter_map(|swap| {
        let (group, gem) = swap["id"].as_str()?.split_once(':')?;
        let to = &swap["to"];
        Some(json!({ "groupIndex": group.parse::<u32>().ok()?, "gemIndex": gem.parse::<u32>().ok()?, "gemId": to["gemId"], "level": to["level"], "quality": to["quality"] }))
    });
    Ok(json!({ "swaps": swaps.collect::<Vec<_>>() }))
}

fn all_differences(pob: &Value, own: &Value) -> Vec<String> {
    fn walk(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let names: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
                names.into_iter().for_each(|name| walk(&format!("{at}.{name}"), &a[name], &b[name], out));
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                x.iter().zip(y).enumerate().for_each(|(index, (x, y))| walk(&format!("{at}[{index}]"), x, y, out));
            }
            _ => {
                let close = a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| near(x, y, 1.0));
                if a != b && !close {
                    out.push(format!("{at}: {a} / {b}"));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk("", pob, own, &mut out);
    out
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    if cases(&o.area, "0").is_empty() {
        return Err(Error::Other(format!("no area {}", o.area)));
    }
    let (stages, corpus_dir) = chosen_stages(&o.stages)?;
    let stages: Vec<Value> = stages.into_iter().skip(o.skip).step_by(o.every.max(1)).collect();
    let boot = || {
        let pob = EngineHandle::spawn(cfg.clone());
        pob.wait_ready()?;
        pob.call("idle_step", json!({ "hold": true }))?;
        pob.call("fixed_routes", json!({ "on": true }))?;
        let game = if pob.call("build_rev", Value::Null)?.result["game"] == "poe2" { Game::Poe2 } else { Game::Poe1 };
        let session = match o.alone.as_deref() {
            Some("pob") => None,
            _ => Some(RefCell::new(Session::new(ReduxEngine::boot_from_data_files(game, &o.data).map_err(failed)?).map_err(failed)?)),
        };
        Ok(Pair { pob, session })
    };
    let times = std::sync::Mutex::new(Vec::<(f64, f64)>::new());
    let mut out = each_stage(&stages, o.stages.jobs, boot, |pair, stage| {
        let id = stage["id"].as_str().unwrap_or_default();
        crate::load_stage(&pair.pob, stage, &corpus_dir)?;
        let xml = pair.pob.call("save_build_xml", json!({ "native": true }))?.result;
        if let Some(session) = &pair.session {
            session.borrow_mut().call("load_build_xml", &json!({ "xml": xml["xml"] })).map_err(failed)?;
        }
        let mut found = Vec::new();
        for mut case in cases(&o.area, id) {
            if let Some(own) = &o.params {
                case.params = own.clone();
            }
            if o.area == "timeless" {
                let session = pair.session.as_ref().ok_or_else(|| Error::Other("needs both engines".into()))?;
                let only = o.params.as_ref().and_then(|own| own["jewelType"].as_u64());
                found.extend(timeless_check::differences(&pair.pob, &mut session.borrow_mut(), id, only, &|| crate::load_stage(&pair.pob, stage, &corpus_dir))?);
                continue;
            }
            if o.area == "socketed" {
                let session = pair.session.as_ref().ok_or_else(|| Error::Other("needs both engines".into()))?;
                let own = session.borrow_mut().call(case.method, &case.params).map_err(failed)?;
                found.extend(socketed_differences(&pair.pob, &own, turn(id), &|| crate::load_stage(&pair.pob, stage, &corpus_dir))?);
                continue;
            }
            if case.method == "power_stats" {
                let session = pair.session.as_ref().ok_or_else(|| Error::Other("needs both engines".into()))?;
                found.extend(base_differences(&pair.pob, &mut session.borrow_mut())?);
                continue;
            }
            if case.method == "apply_cluster_jewel" {
                let session = pair.session.as_ref().ok_or_else(|| Error::Other("needs both engines".into()))?;
                let mut session = session.borrow_mut();
                let own = session.call("suggest_cluster_jewels", &json!({ "limit": 40 })).map_err(failed)?;
                let Some(row) = own["suggestions"].as_array().and_then(|rows| rows.get(turn(id) % rows.len().max(1))) else { continue };
                let asked = json!({ "socket": row["socket"], "raw": row["raw"], "notables": row["notables"] });
                let answers = (pair.pob.call(case.method, asked.clone())?.result, session.call(case.method, &asked).map_err(failed)?);
                found.extend(all_differences(&answers.0, &answers.1));
                let shown = |own: &Value| -> Value {
                    let rows = own["rows"].as_array().into_iter().flatten().filter(|row| row["stat"].is_string() && row["value"].is_number());
                    rows.map(|row| (format!("{} {}", row["actor"], row["stat"]), row["value"].clone())).collect::<serde_json::Map<_, _>>().into()
                };
                let (theirs, ours) = (pair.pob.call("get_sidebar", Value::Null)?.result, session.call("get_sidebar", &Value::Null).map_err(failed)?);
                let theirs = shown(&theirs);
                found.extend(all_differences(&theirs, &shown(&ours)).into_iter().filter(|own| !own.contains("null")));
                continue;
            }
            let mut known = Vec::new();
            if case.method == "apply_skill_swaps" {
                if let Some(session) = &pair.session {
                    let own = session.borrow_mut().call("get_skills", &Value::Null).map_err(failed)?;
                    known = all_differences(&pair.pob.call("get_skills", Value::Null)?.result, &own);
                }
                case.params = picked_swaps(&pair.pob)?;
            }
            let started = Instant::now();
            let theirs = if o.alone.as_deref() == Some("native") { Ok(Value::Null) } else { pair.pob.call(case.method, case.params.clone()).map(|own| own.result) };
            let pob_s = started.elapsed().as_secs_f64();
            let started = Instant::now();
            let ours = pair.session.as_ref().map(|session| session.borrow_mut().call(case.method, &case.params));
            times.lock().unwrap_or_else(|e| e.into_inner()).push((pob_s, started.elapsed().as_secs_f64()));
            if o.alone.is_some() {
                continue;
            }
            let mut differences = match (&theirs, &ours) {
                (Ok(theirs), Some(Ok(ours))) => match o.area.as_str() {
                    "power" => power_differences(theirs, ours),
                    "gear" => gear_differences(theirs, ours),
                    "skills" => skill_differences(theirs, ours),
                    "jewels" => jewel_differences(theirs, ours),
                    "clusters" => {
                        cluster_differences(theirs, ours)
                    }
                    "applied" => all_differences(theirs, ours),
                    _ => Vec::new(),
                },
                (Err(theirs), Some(Err(ours))) if theirs.to_string().contains(&ours.to_string()) => Vec::new(),
                (theirs, ours) => vec![format!("{:?} / {:?}", theirs.as_ref().err().map(ToString::to_string), ours.as_ref().and_then(|own| own.as_ref().err()).map(ToString::to_string))],
            };
            differences.retain(|own| !known.contains(own));
            if let (Some(folder), false) = (&o.keep, differences.is_empty()) {
                let mut name = case.params.to_string().replace(|c: char| !c.is_ascii_alphanumeric(), "");
                name.truncate(80);
                let both = json!({ "params": case.params, "pob": theirs.as_ref().ok(), "native": ours.as_ref().and_then(|own| own.as_ref().ok()) });
                std::fs::write(folder.join(format!("{}-{id}-{name}.json", case.method)), both.to_string())?;
            }
            found.extend(differences.into_iter().map(|own| format!("{} {}: {own}", case.method, case.params)));
        }
        Ok(found)
    })?;
    if o.area == "timeless" {
        out["times"] = timeless_check::times();
    }
    let times = times.into_inner().unwrap_or_else(|e| e.into_inner());
    let calls = times.len().max(1) as f64;
    out["pobSecondsPerCall"] = json!(times.iter().map(|own| own.0).sum::<f64>() / calls);
    out["nativeSecondsPerCall"] = json!(times.iter().map(|own| own.1).sum::<f64>() / calls);
    Ok(out)
}
