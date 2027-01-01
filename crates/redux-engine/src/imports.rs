//! What planner files hold, read from text that is already fetched. Nothing here changes a build.

use std::collections::{BTreeMap, BTreeSet};

use redux_core::{Error, NodeId, Result};
use serde_json::{json, Map, Value};

const LAST_LEVEL: f64 = 100.0;
const ATTRIBUTES: [&str; 3] = ["Strength", "Dexterity", "Intelligence"];
const LISTS: [&str; 3] = ["passives", "skills", "inventory_slots"];

const MAXROLL_SLOTS: [(&str, &str); 22] = [
    ("Weapon", "Weapon 1"),
    ("Offhand", "Weapon 2"),
    ("Weapon2", "Weapon 1 Swap"),
    ("Offhand2", "Weapon 2 Swap"),
    ("Weapon3", "Weapon 1 Set 3"),
    ("Offhand3", "Weapon 2 Set 3"),
    ("Helm", "Helmet"),
    ("BodyArmour", "Body Armour"),
    ("Gloves", "Gloves"),
    ("Boots", "Boots"),
    ("Belt", "Belt"),
    ("Amulet", "Amulet"),
    ("Ring", "Ring 1"),
    ("Ring2", "Ring 2"),
    ("Ring3", "Ring 3"),
    ("Flask1", "Flask 1"),
    ("Flask2", "Flask 2"),
    ("Charm1", "Charm 1"),
    ("Charm2", "Charm 2"),
    ("Charm3", "Charm 3"),
    ("Coin1", "Prospero's Coin 1"),
    ("Coin2", "Prospero's Coin 2"),
];
const MAXROLL_CLASSES: [(&str, &str); 10] = [
    ("StrFourb", "Warrior"),
    ("StrDexFour", "Duelist"),
    ("StrDexFourb", "Mercenary"),
    ("DexFour", "Ranger"),
    ("DexFourb", "Huntress"),
    ("DexIntFour", "Shadow"),
    ("DexIntFourb", "Monk"),
    ("IntFour", "Witch"),
    ("IntFourb", "Sorceress"),
    ("StrIntFourb", "Druid"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub level: f64,
    pub file: Value,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub from: f64,
    pub to: f64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathStep {
    pub id: NodeId,
    pub weapon_set: u32,
    pub remove: bool,
}

fn wrong(text: impl Into<String>) -> Error {
    Error::InvalidData(text.into())
}

fn list<'v>(value: &'v Value, name: &str) -> &'v [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

fn filled_text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

fn is_filled(value: &Value) -> bool {
    value.as_array().is_some_and(|own| !own.is_empty()) || value.as_object().is_some_and(|own| !own.is_empty())
}

pub fn read_planner_file(text: &str, label: Option<&str>) -> Result<(Value, Vec<String>)> {
    let place = label.map(|label| format!("{label}: ")).unwrap_or_default();
    let mut file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| wrong(format!("{place}not a valid .build file: {e}")))?;
    let Some(fields) = file.as_object_mut() else {
        return Err(wrong(format!("{place}not a valid .build file: the top level must be a single Build object")));
    };
    if fields.get("name").is_some_and(|name| !name.is_string() && !name.is_null()) {
        return Err(wrong(format!("{place}not a valid .build file: \"name\" must be a string")));
    }
    let mut problems = Vec::new();
    for name in LISTS {
        let is_empty_object = |value: &Value| value.as_object().is_some_and(Map::is_empty);
        if fields.get(name).is_some_and(|value| !value.is_array() && !value.is_null() && !is_empty_object(value)) {
            problems.push(format!("\"{name}\" must be an array"));
            fields.remove(name);
        }
    }
    Ok((file, problems))
}

/// The levels an entry is for. One level counts from there on.
pub(crate) fn interval(entry: &Value) -> (f64, f64) {
    let own = &entry["level_interval"];
    match (own.as_f64(), number(&own[0])) {
        (Some(from), _) => (from, LAST_LEVEL),
        (None, Some(from)) => (from, number(&own[1]).unwrap_or(LAST_LEVEL)),
        _ => (0.0, LAST_LEVEL),
    }
}

pub fn final_level(file: &Value) -> f64 {
    let entries = list(file, "passives").iter().chain(list(file, "skills")).filter(|own| own.is_object());
    let most = entries.map(|own| interval(own).1).fold(0.0, f64::max);
    if most == 0.0 { LAST_LEVEL } else { most }
}

/// A levelling path gives nearly every passive its own level, while stages share a few.
pub(crate) fn follows_path(file: &Value) -> bool {
    let passives = list(file, "passives");
    let starts: BTreeSet<u64> = passives.iter().map(|own| (interval(own).0 + 0.0).to_bits()).collect();
    starts.len() > 2 && passives.len() < starts.len() * 4
}

pub fn path_in(file: &Value, level: f64, id_of: impl Fn(&str) -> Option<NodeId>) -> Option<Vec<PathStep>> {
    if !follows_path(file) {
        return None;
    }
    let mut events = Vec::new();
    for (order, entry) in list(file, "passives").iter().enumerate().filter(|(_, own)| !own["level_interval"].is_null()) {
        let Some(id) = entry["id"].as_str().and_then(&id_of) else { continue };
        let (from, to) = interval(entry);
        if from > level {
            continue;
        }
        let weapon_set = number(&entry["weapon_set"]).unwrap_or(0.0) as u32;
        events.push((from, order + 1, PathStep { id, weapon_set, remove: false }));
        if to < level {
            events.push((to + 1.0, 0, PathStep { id, weapon_set: 0, remove: true }));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.id.cmp(&b.2.id)));
    Some(events.into_iter().map(|(_, _, step)| step).collect())
}

pub fn stages(file: &Value) -> Vec<Stage> {
    let from = usize::from(follows_path(file));
    let mut entries = Vec::new();
    for name in &LISTS[from..] {
        for own in list(file, name) {
            entries.push(own);
            if *name == "skills" {
                entries.extend(list(own, "support_skills"));
            }
        }
    }
    let timed: Vec<(f64, f64)> = entries.iter().filter(|own| !own["level_interval"].is_null()).map(|own| interval(own)).collect();
    if timed.is_empty() {
        return Vec::new();
    }
    let mut cuts = BTreeSet::from([1]);
    for (from, to) in timed {
        cuts.extend((from > 1.0 && from <= LAST_LEVEL).then(|| from.floor() as i64));
        cuts.extend((1.0..LAST_LEVEL).contains(&to).then(|| to.floor() as i64 + 1));
    }
    let cuts: Vec<i64> = cuts.into_iter().collect();
    let mut found: Vec<(i64, i64, Vec<usize>)> = Vec::new();
    for (place, &from) in cuts.iter().enumerate() {
        let to = cuts.get(place + 1).copied().unwrap_or(LAST_LEVEL as i64 + 1) - 1;
        let is_active = |own: &Value| {
            let (first, last) = interval(own);
            first <= from as f64 && from as f64 <= last
        };
        let active: Vec<usize> = entries.iter().enumerate().filter(|(_, own)| is_active(own)).map(|(place, _)| place).collect();
        match found.last_mut() {
            Some(last) if last.2 == active => last.1 = to,
            _ if !active.is_empty() => found.push((from, to, active)),
            _ => {}
        }
    }
    let named = |(from, to, _): (i64, i64, _)| {
        let name = if from == to { format!("Level {from}") } else { format!("Level {from}-{to}") };
        Stage { from: from as f64, to: to as f64, name }
    };
    found.into_iter().map(named).collect()
}

fn shared_start(names: &[&str]) -> String {
    let mut shared = names.first().copied().unwrap_or_default();
    while !names.iter().all(|name| name.starts_with(shared)) {
        let end = shared.char_indices().next_back().map_or(0, |(at, _)| at);
        shared = &shared[..end];
    }
    shared.to_string()
}

fn before_separator(text: &str) -> Option<&str> {
    let own = text.trim_end().strip_suffix(['-', ':', '|'])?.trim_end();
    (!own.is_empty()).then_some(own)
}

fn split_at_dash(name: &str) -> Option<(&str, &str)> {
    name.match_indices('-').find_map(|(at, _)| {
        let (head, tail) = (&name[..at], &name[at + 1..]);
        let is_apart = head.ends_with(char::is_whitespace) && tail.starts_with(char::is_whitespace);
        let (head, tail) = (head.trim_end(), tail.trim_start());
        (is_apart && !head.is_empty() && !tail.is_empty()).then_some((head, tail))
    })
}

pub fn planner_files(files: &[(&str, Option<&str>)], name: Option<&str>) -> Result<(Vec<Part>, String)> {
    if files.is_empty() {
        return Err(wrong("params.files is required"));
    }
    let mut parts = Vec::with_capacity(files.len());
    for (place, (text, label)) in files.iter().enumerate() {
        let label = label.filter(|own| !own.trim().is_empty()).map_or_else(|| format!("file {}", place + 1), str::to_string);
        let (file, problems) = read_planner_file(text, Some(&label))?;
        let name = filled_text(&file["name"]).map_or(label, str::to_string);
        parts.push(Part { name, level: final_level(&file), file, problems });
    }
    let shared = if parts.len() > 1 { name_apart(&mut parts) } else { None };
    let name = name.filter(|own| !own.trim().is_empty()).map(str::to_string).or(shared).unwrap_or_else(|| parts[0].name.clone());
    Ok((parts, name))
}

fn name_apart(parts: &mut [Part]) -> Option<String> {
    let names: Vec<&str> = parts.iter().map(|part| part.name.as_str()).collect();
    let start = shared_start(&names);
    if let Some(shared) = before_separator(&start) {
        for part in parts.iter_mut() {
            let rest = part.name[start.len()..].trim().to_string();
            if !rest.is_empty() {
                part.name = rest;
            }
        }
        return Some(shared.to_string());
    }
    let split: Vec<(String, String)> = names.iter().map(|name| split_at_dash(name).map(|(head, tail)| (head.to_string(), tail.to_string()))).collect::<Option<_>>()?;
    let longest = split.iter().fold("", |longest, (_, tail)| if tail.len() > longest.len() { tail } else { longest }).to_string();
    // Guide sites cut long names, so a shorter end still counts as the same.
    if !split.iter().all(|(_, tail)| longest.starts_with(tail.as_str())) {
        return None;
    }
    for (part, (head, _)) in parts.iter_mut().zip(split) {
        part.name = head;
    }
    Some(longest)
}

#[derive(Clone, Copy)]
struct Taken {
    place: usize,
    weapon_set: u64,
}

fn maxroll_tree(history: &[Value]) -> (Vec<(u64, u64)>, Vec<Value>) {
    let (mut taken, mut order, mut path) = (BTreeMap::new(), Vec::new(), Vec::new());
    let mut add = |entry: &Value, taken: &mut BTreeMap<u64, Taken>, path: &mut Vec<Value>| {
        let Some(id) = entry.as_u64().or_else(|| entry["id"].as_u64()) else { return };
        let weapon_set = entry["set"].as_u64().unwrap_or(0);
        taken.insert(id, Taken { place: order.len(), weapon_set });
        order.push(id);
        path.push(json!({ "id": id, "set": weapon_set }));
    };
    for step in history {
        if step.is_object() && step["id"].is_null() {
            list(step, "add").iter().for_each(|own| add(own, &mut taken, &mut path));
            for id in list(step, "remove").iter().filter_map(Value::as_u64) {
                taken.remove(&id);
                path.push(json!({ "id": id, "remove": true }));
            }
        } else {
            add(step, &mut taken, &mut path);
        }
    }
    let last = |(place, id): (usize, u64)| taken.get(&id).filter(|own| own.place == place).map(|own| (id, own.weapon_set));
    (order.into_iter().enumerate().filter_map(last).collect(), path)
}

fn named<'t>(table: &[(&str, &'t str)], name: &str) -> Option<&'t str> {
    table.iter().find(|(own, _)| *own == name).map(|(_, value)| *value)
}

fn maxroll_part(planner: &Value, profile: &Value, tree: &Value, step: &Value, gear: &Value, link: Option<&str>) -> Value {
    let mut part = Map::new();
    let mut put = |name: &str, value: Option<Value>| {
        if let Some(value) = value.filter(|own| !own.is_null()) {
            part.insert(name.into(), value);
        }
    };
    let class = profile["class"].as_str().and_then(|class| named(&MAXROLL_CLASSES, class));
    put("ascendancy", Some(profile["ascendancy"].clone()).filter(|own| !own.is_null()).or(class.map(Value::from)));
    put("link", link.map(Value::from));
    let (nodes, path) = maxroll_tree(list(tree, "history"));
    put("path", (!path.is_empty()).then(|| path.into()));
    let passive = |(id, weapon_set): (u64, u64)| {
        let choice = tree["attributes"][id.to_string()].as_u64().and_then(|choice| ATTRIBUTES.get(choice as usize));
        let mut own = json!({ "id": id.to_string(), "node": id });
        if weapon_set > 0 {
            own["weapon_set"] = weapon_set.into();
        }
        if let Some(choice) = choice {
            own["attribute"] = (*choice).into();
        }
        own
    };
    put("passives", Some(nodes.into_iter().map(passive).collect()));
    let least = &step["buildMetadata"]["minLevel"];
    put("gemOrder", step["gemOrder"].is_array().then(|| json!({ "gems": step["gemOrder"], "level": least })));
    // A planner shows 100 until its author sets a level.
    let level = number(&profile["level"]).filter(|level| *level < LAST_LEVEL);
    put("characterLevel", level.map(Value::from));
    let skill = |own: &Value| {
        let (first, supports) = list(own, "gems").split_first()?;
        let supports: Vec<Value> = supports.iter().map(|gem| json!({ "id": gem["id"] })).collect();
        let mut out = json!({ "id": first["id"], "support_skills": supports });
        for name in ["level", "quality"] {
            if level.is_some() && !first[name].is_null() {
                out[name] = first[name].clone();
            }
        }
        Some(out)
    };
    put("skills", Some(list(step, "skills").iter().filter_map(skill).collect()));
    let item = |slot: String, id: &Value| {
        let id = id.as_u64().map(|id| id.to_string()).or_else(|| id.as_str().map(str::to_string))?;
        let own = planner["items"].get(&id)?;
        Some(json!({ "slot": slot, "item": own, "uid": format!("maxroll-{id}-{slot}") }))
    };
    let pairs = |value: &Value| value.as_object().into_iter().flatten().map(|(key, id)| (key.clone(), id.clone())).collect::<BTreeMap<_, _>>();
    let mut items: Vec<Value> = pairs(&gear["items"]).iter().filter_map(|(key, id)| item(named(&MAXROLL_SLOTS, key)?.to_string(), id)).collect();
    items.sort_by(|a, b| a["slot"].as_str().cmp(&b["slot"].as_str()));
    items.extend(pairs(&tree["jewels"]).iter().filter_map(|(node, id)| item(format!("Jewel {node}"), id)));
    put("items", Some(items.into()));
    Value::Object(part)
}

pub fn maxroll_planner(text: &str, link: Option<&str>, only: Option<usize>, name: Option<&str>) -> Result<(Vec<Part>, String)> {
    let planner: Value = serde_json::from_str(text).map_err(|_| wrong("not a Maxroll planner"))?;
    let profiles = list(&planner, "profiles");
    if profiles.is_empty() {
        return Err(wrong("not a Maxroll planner"));
    }
    let mut parts = Vec::new();
    for (_, profile) in profiles.iter().enumerate().filter(|(place, _)| only.is_none_or(|own| own == *place)) {
        // Authors leave blank sets behind, which add nothing to a loadout.
        let filled = |own: &'_ str, sets: &str, holds: &str| -> Vec<Value> { list(&profile[own], sets).iter().filter(|set| is_filled(&set[holds])).cloned().collect() };
        let trees = filled("passives", "variants", "history");
        let steps = filled("skills", "steps", "skills");
        let gears = filled("equipment", "variants", "items");
        let count = trees.len().max(steps.len()).max(gears.len()).max(1);
        for place in 0..count {
            let at = |sets: &[Value]| sets.get(place.min(sets.len().saturating_sub(1))).cloned().unwrap_or_default();
            let (tree, step) = (at(&trees), at(&steps));
            let by_name = || gears.iter().find(|own| own["name"] == step["name"]).filter(|_| !step.is_null());
            let by_level = || {
                let level = step["buildMetadata"]["minLevel"].as_f64()?;
                gears.iter().rev().find(|own| own["buildMetadata"].is_object() && own["buildMetadata"]["minLevel"].as_f64().unwrap_or(0.0) <= level)
            };
            let gear = by_name().or_else(by_level).cloned().unwrap_or_else(|| at(&gears));
            let named_after = [(&steps, &step), (&gears, &gear), (&trees, &tree)].into_iter().find(|(sets, own)| sets.len() == count && own["name"].is_string());
            let title = named_after.and_then(|(_, own)| own["name"].as_str()).map(str::trim);
            let own_name = if count == 1 {
                profile["name"].as_str().map(str::to_string)
            } else if only.is_none() && profiles.len() > 1 {
                let title = title.map_or_else(|| (place + 1).to_string(), str::to_string);
                Some(format!("{}: {title}", profile["name"].as_str().unwrap_or_default()))
            } else {
                title.map(str::to_string)
            };
            let name = own_name.filter(|own| !own.trim().is_empty()).unwrap_or_else(|| format!("Build {}", parts.len() + 1));
            parts.push(Part { name, level: LAST_LEVEL, file: maxroll_part(&planner, profile, &tree, &step, &gear, link), problems: Vec::new() });
        }
    }
    let Some(first) = parts.first() else { return Err(wrong("the planner has no such build")) };
    let name = name.filter(|own| !own.trim().is_empty()).unwrap_or(&first.name).to_string();
    Ok((parts, name))
}

/// A character of an account, as pathofexile.com gives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Character {
    pub name: String,
    pub class: String,
    pub league: String,
    pub level: Option<u32>,
    pub passives: Vec<NodeId>,
    /// The passives of one weapon set only, which `passives` lists as well.
    pub weapon_set_passives: BTreeMap<NodeId, u32>,
    pub masteries: BTreeMap<NodeId, u32>,
    /// The name of the attribute, choice or tattoo a passive has.
    pub choices: BTreeMap<NodeId, String>,
    /// PoE1 gives the bloodline by name or by number.
    pub bloodline: Option<Value>,
    pub cluster_passives: Vec<NodeId>,
    pub jewel_data: Value,
    pub quest_stats: Vec<String>,
    pub equipment: Vec<Value>,
    pub jewels: Vec<Value>,
    pub skills: Vec<Value>,
}

pub fn character(text: &str) -> Result<Character> {
    let unread = || wrong("the character data from pathofexile.com could not be read");
    let all: Value = serde_json::from_str(text).map_err(|_| unread())?;
    let own = all.get("passives").filter(|own| own.is_object() || own.is_array()).ok_or_else(unread)?;
    let ids = |list: &[Value]| -> Vec<NodeId> { list.iter().filter_map(|id| id.as_u64()?.try_into().ok()).collect() };
    let by_node = |name: &str| own[name].as_object().into_iter().flatten().filter_map(|(id, value)| Some((id.parse::<NodeId>().ok()?, value)));
    let mut passives = ids(list(own, "hashes"));
    let mut weapon_set_passives = BTreeMap::new();
    for (name, taken) in own["specialisations"].as_object().into_iter().flatten() {
        let set = name.strip_prefix("set").and_then(|rest| rest.chars().next()?.to_digit(10));
        for id in ids(taken.as_array().map_or(&[], Vec::as_slice)) {
            passives.push(id);
            weapon_set_passives.extend(set.map(|set| (id, set)));
        }
    }
    let said = |name: &str| all[name].as_str().unwrap_or_default().to_string();
    Ok(Character {
        name: said("name"),
        class: said("class"),
        league: said("league"),
        level: all["level"].as_u64().and_then(|level| level.try_into().ok()),
        passives,
        weapon_set_passives,
        // Larger numbers are codes of the website, not effects.
        masteries: by_node("mastery_effects").filter_map(|(id, effect)| Some((id, number(effect).filter(|effect| *effect < 65536.0)? as u32))).collect(),
        choices: by_node("skill_overrides").filter_map(|(id, choice)| Some((id, choice["name"].as_str()?.to_string()))).collect(),
        bloodline: own.get("alternate_ascendancy").filter(|own| !own.is_null()).cloned(),
        cluster_passives: ids(list(own, "hashes_ex")),
        jewel_data: own["jewel_data"].clone(),
        quest_stats: list(own, "quest_stats").iter().filter_map(|own| own.as_str().map(str::to_string)).collect(),
        equipment: list(&all, "equipment").to_vec(),
        jewels: list(&all, "jewels").to_vec(),
        skills: list(&all, "skills").to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_keeps_what_each_weapon_set_takes() {
        let text = json!({
            "name": "Tester", "class": "Sorceress", "level": 40, "league": "Standard", "skills": [{ "typeLine": "Spark" }],
            "passives": {
                "hashes": [1, 2], "specialisations": { "set1": [3], "set2": [4], "other": [5] }, "hashes_ex": [70000],
                "skill_overrides": { "2": { "name": "Intelligence" } }, "mastery_effects": { "9": 1234, "10": 70000 }, "alternate_ascendancy": "Aul"
            }
        });
        let own = character(&text.to_string()).unwrap();
        assert_eq!(own.passives.iter().copied().collect::<BTreeSet<_>>(), BTreeSet::from([1, 2, 3, 4, 5]));
        assert_eq!(own.weapon_set_passives, BTreeMap::from([(3, 1), (4, 2)]));
        assert_eq!((own.masteries, own.choices), (BTreeMap::from([(9, 1234)]), BTreeMap::from([(2, "Intelligence".to_string())])));
        assert_eq!((own.bloodline, own.cluster_passives, own.level), (Some(json!("Aul")), vec![70000], Some(40)));
        assert_eq!((own.skills.len(), own.equipment.len()), (1, 0));
    }

    #[test]
    fn text_that_is_no_character_gives_an_error() {
        for text in ["", "[]", "{}", "{\"passives\":4}", "{\"error\":{\"code\":1}}"] {
            assert!(character(text).is_err(), "{text}");
        }
        assert!(character("{\"passives\":{}}").is_ok());
    }
}
