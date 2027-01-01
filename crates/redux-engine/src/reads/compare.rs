//! What the Compare tab shows of two builds, each open in an engine of its own.

use std::collections::{BTreeMap, BTreeSet};

use redux_core::{Build, Result};
use redux_data::display_stats::Answered;
use redux_items::bench::{answer_beside, worn_differences};
use serde_json::{json, Map, Value};

use super::skills::ShownGroup;
use super::sidebar::{full_number_text, Panel};
use super::tree_words::NodeType;
use super::{without_colours, wrong, ItemState, Read, Session};
use crate::ReduxEngine;

/// The Impale source names a skill group of the build it was set in.
const OF_ONE_BUILD: &str = "impaleSource";

type Report = fn(&Side, &Side) -> Result<Value>;

const SECTIONS: [(&str, Report); 5] =
    [("stats", report_stats), ("tree", report_tree), ("items", report_items), ("skills", report_skills), ("config", report_config)];

pub(crate) struct Side<'a> {
    pub engine: &'a ReduxEngine,
    pub session: &'a Session,
    pub build: &'a Build,
    pub label: &'a str,
}

/// Answers a command about both builds, or None for one that is not of this kind.
pub(crate) fn answer(mine: &Side, theirs: &Side, method: &str, params: &Value) -> Option<Result<Value>> {
    let different = params["onlyDifferences"] == true;
    Some(match method {
        "compare_summary" => summary(mine, theirs, different),
        "compare_loadouts" => loadouts(mine, theirs),
        "compare_config" => config(mine, theirs, different || params["onlyDifferences"].is_null()),
        "compare_items" | "compare_item_text" => items(mine, theirs, method, params),
        "compare_skills" => skills(mine, theirs, different),
        "compare_tree" => tree(mine, theirs),
        "compare_report" => report(mine, theirs, params),
        _ => return None,
    })
}

impl Side<'_> {
    fn read(&self) -> Read<'_> {
        Read { engine: self.engine, build: self.build, session: self.session, method: "", params: &Value::Null }
    }

    pub(crate) fn meta(&self) -> Result<Value> {
        let read = self.read();
        let (class, ascendancy) = read.class_names(read.spec()?)?;
        Ok(json!({ "label": self.label, "className": class, "ascendClassName": (ascendancy != "None").then_some(ascendancy), "level": self.build.level }))
    }

    fn loadout(&self) -> Result<Value> {
        let read = self.read();
        let named = |title: &str| if title.is_empty() { "Default".to_string() } else { title.to_string() };
        let specs = self.build.specs.iter().zip(1..).map(|(spec, index)| {
            let title = spec.title.as_deref().unwrap_or("Default");
            Ok(json!({ "index": index, "title": title, "pointsUsed": read.points_used(spec)?.used, "active": index == self.build.active_spec }))
        });
        let item_sets = self.build.item_sets.iter().map(|set| json!({ "id": set.id, "title": named(&set.title), "active": set.id == self.build.active_item_set }));
        let skill_sets = self.build.skill_sets.iter().map(|set| json!({ "id": set.id, "title": set.title.as_deref().unwrap_or("Default"), "active": set.id == self.build.active_skill_set }));
        let build = read.settled();
        let groups = read.groups(&build)?;
        let groups = groups.list.iter().map(|own| json!({ "index": own.index + 1, "label": own.display_label(), "active": own.index == groups.main }));
        Ok(json!({
            "specs": specs.collect::<Result<Vec<_>>>()?,
            "itemSets": item_sets.collect::<Vec<_>>(),
            "skillSets": skill_sets.collect::<Vec<_>>(),
            "socketGroups": groups.collect::<Vec<_>>(),
        }))
    }

    /// What every option is set to, also those that nobody changed.
    pub(crate) fn config(&self) -> Result<Map<String, Value>> {
        match super::sets::get_config(&self.read())?["config"].take() {
            Value::Object(own) => Ok(own),
            _ => Err(wrong("the build has no options")),
        }
    }

    fn main_skill(&self) -> Result<String> {
        let read = self.read();
        let build = read.settled();
        let groups = read.groups(&build)?;
        let chosen = groups.list.get(groups.main).and_then(|shown| {
            let place = (shown.group.main_active_skill.max(1) as usize - 1).min(shown.skills.len().saturating_sub(1));
            shown.skills.get(place)
        });
        Ok(match chosen {
            Some(own) => read.skill_name(own),
            None if read.is_poe2() => "Punch".into(),
            None => "Default Attack".into(),
        })
    }
}

impl Panel<'_> {
    /// The number of a row, where the sidebar of its build shows the row.
    fn shown_number(&self, row: &redux_data::display_stats::DisplayStat) -> Option<f64> {
        if row.is_hidden || !self.applies(row) {
            return None;
        }
        let stat = row.stat.as_deref().filter(|name| *name != "SkillDPS")?;
        let name = row.child.as_ref().map_or_else(|| stat.to_string(), |child| format!("{stat}.{child}"));
        let Answered::Number(value) = self.number(false, &name) else { return None };
        let shows = row.shown_if.as_ref().map_or(value != 0.0, |rule| rule.answer(Some(value), &|name: &str| self.number(false, name)).holds());
        shows.then_some(value)
    }
}

fn stat_rows(mine: &Side, theirs: &Side, different: bool) -> Result<Vec<Value>> {
    let (own, other) = (mine.read(), theirs.read());
    let (own, other) = (Panel::new(&own, &own.settled())?, Panel::new(&other, &other.settled())?);
    let mut rows = Vec::new();
    for row in own.rows(false) {
        let (a, b) = (own.shown_number(row), other.shown_number(row));
        let same = a == b;
        if a.is_none() && b.is_none() || different && same {
            continue;
        }
        let scale = if row.is_percent || row.is_multiplier { 100.0 } else { 1.0 };
        let from = if row.is_multiplier { 100.0 } else { 0.0 };
        let text = |value: f64| full_number_text(&row.format, value * scale - from, false);
        let delta = a.zip(b).map(|(a, b)| b - a);
        let stat = row.stat.as_deref().unwrap_or_default();
        rows.push(json!({
            "stat": row.child.as_ref().map_or_else(|| stat.to_string(), |child| format!("{stat}.{child}")),
            "label": if row.label.is_empty() { stat } else { &row.label },
            "mine": a,
            "theirs": b,
            "mineText": a.map(text),
            "theirsText": b.map(text),
            "delta": delta,
            "deltaText": delta.map(|own_delta| full_number_text(&row.format, own_delta * scale, own_delta > 0.0)),
            "percent": delta.zip(a).filter(|(_, a)| *a != 0.0).map(|(delta, a)| delta / a.abs() * 100.0),
            "better": delta.filter(|delta| *delta != 0.0).map(|delta| (delta < 0.0) == row.lower_is_better),
            "same": same,
        }));
    }
    Ok(rows)
}

fn summary(mine: &Side, theirs: &Side, different: bool) -> Result<Value> {
    let rows = stat_rows(mine, theirs, different)?;
    Ok(json!({ "rows": rows, "mine": { "label": mine.label, "level": mine.build.level }, "theirs": theirs.meta()? }))
}

fn loadouts(mine: &Side, theirs: &Side) -> Result<Value> {
    Ok(json!({ "mine": mine.loadout()?, "theirs": theirs.loadout()? }))
}

fn config(mine: &Side, theirs: &Side, different: bool) -> Result<Value> {
    let (own, other) = (mine.config()?, theirs.config()?);
    let words = mine.engine.words().config()?;
    let label = |name: &str| {
        let row = words.0.iter().rfind(|row| row.get("var").and_then(Value::as_str) == Some(name));
        let label = row.and_then(|row| row.get("label")?.as_str()).unwrap_or(name);
        let short = label.trim_end();
        short.strip_suffix(':').unwrap_or(label).to_string()
    };
    let names: BTreeSet<&String> = own.keys().chain(other.keys()).filter(|name| *name != OF_ONE_BUILD).collect();
    let rows = names.into_iter().filter_map(|name| {
        let (a, b) = (own.get(name), other.get(name));
        let same = same_choice(a, b);
        (!different || !same).then(|| json!({ "var": name, "label": label(name), "mine": a, "theirs": b, "same": same }))
    });
    Ok(json!({ "rows": rows.collect::<Vec<_>>() }))
}

fn same_choice(a: Option<&Value>, b: Option<&Value>) -> bool {
    a == b || a.and_then(Value::as_f64).zip(b.and_then(Value::as_f64)).is_some_and(|(a, b)| a == b)
}

/// The options to change for the own build to have the choices of the other.
pub(crate) fn config_to_copy(mine: &Side, theirs: &Side) -> Result<Vec<(String, Option<Value>)>> {
    let (own, mut other) = (mine.config()?, theirs.config()?);
    let names: BTreeSet<String> = own.keys().chain(other.keys()).filter(|name| *name != OF_ONE_BUILD).cloned().collect();
    let changed = names.into_iter().filter(|name| !same_choice(own.get(name), other.get(name))).collect::<Vec<_>>();
    Ok(changed.into_iter().map(|name| { let value = other.remove(&name); (name, value) }).collect())
}

fn items(mine: &Side, theirs: &Side, method: &str, params: &Value) -> Result<Value> {
    let data = mine.engine.words().items(mine.engine.game())?;
    let (own, other) = (ItemState::of(mine.engine, mine.session)?, ItemState::of(theirs.engine, theirs.session)?);
    let answer = answer_beside(data, &own.bench, Some(&other.bench), method, params).ok_or_else(|| wrong(format!("no item command is called {method}")))?;
    answer.map(|own| own.value).map_err(wrong)
}

type GemKey = (String, u32, u32);

fn gem_keys(group: &ShownGroup) -> Vec<GemKey> {
    group.gems.iter().map(|(_, gem, own)| (own.name.clone(), gem.level, gem.quality)).collect()
}

fn group_row(group: &ShownGroup) -> Value {
    let gems = group.gems.iter().map(|(_, gem, own)| json!({ "name": own.name, "level": gem.level, "quality": gem.quality, "enabled": gem.enabled }));
    json!({ "label": group.display_label(), "slot": group.group.slot, "enabled": group.group.enabled, "gems": gems.collect::<Vec<_>>() })
}

fn skills(mine: &Side, theirs: &Side, different: bool) -> Result<Value> {
    let (own, other) = (mine.read(), theirs.read());
    let builds = (own.settled(), other.settled());
    let (own, other) = (own.groups(&builds.0)?, other.groups(&builds.1)?);
    let rows = (0..own.list.len().max(other.list.len())).filter_map(|index| {
        let (a, b) = (own.list.get(index), other.list.get(index));
        let same = a.map(gem_keys).unwrap_or_default() == b.map(gem_keys).unwrap_or_default();
        (!different || !same).then(|| json!({ "index": index + 1, "mine": a.map(group_row), "theirs": b.map(group_row), "same": same }))
    });
    Ok(json!({ "rows": rows.collect::<Vec<_>>() }))
}

fn title_of(side: &Side) -> Value {
    side.build.active_spec_ref().and_then(|spec| spec.title.as_deref()).unwrap_or("Default").into()
}

fn tree(mine: &Side, theirs: &Side) -> Result<Value> {
    let taken = |side: &Side| -> Result<(BTreeSet<u32>, BTreeSet<String>)> {
        let read = side.read();
        let tree = read.shown_tree()?;
        let ids: BTreeSet<u32> = tree.taken.iter().copied().collect();
        let keystones = ids.iter().filter_map(|id| tree.node(*id)).filter(|node| node.kind == NodeType::Keystone).map(|node| node.name).collect();
        Ok((ids, keystones))
    };
    let ((own, own_keys), (other, other_keys)) = (taken(mine)?, taken(theirs)?);
    let side = |side: &Side, count: usize| -> Result<Value> {
        let read = side.read();
        Ok(json!({ "nodes": count, "title": title_of(side), "className": read.class_names(read.spec()?)?.0 }))
    };
    Ok(json!({
        "mine": side(mine, own.len())?,
        "theirs": side(theirs, other.len())?,
        "gained": other.difference(&own).collect::<Vec<_>>(),
        "lost": own.difference(&other).collect::<Vec<_>>(),
        "keystonesGained": other_keys.difference(&own_keys).collect::<Vec<_>>(),
        "keystonesLost": own_keys.difference(&other_keys).collect::<Vec<_>>(),
    }))
}

fn report(mine: &Side, theirs: &Side, params: &Value) -> Result<Value> {
    let asked: Vec<String> = params["sections"].as_array().into_iter().flatten().map(|own| own.as_str().map_or_else(|| own.to_string(), str::to_string)).collect();
    let asked = if asked.is_empty() { SECTIONS.iter().map(|(name, _)| name.to_string()).collect() } else { asked };
    let section = |name: &String| SECTIONS.iter().find(|(own, _)| own == name).ok_or_else(|| wrong(format!("no section {name}; use stats, tree, items, skills or config")));
    let chosen = asked.iter().map(section).collect::<Result<Vec<_>>>()?;
    let side = |side: &Side| -> Result<Value> {
        let mut meta = side.meta()?;
        meta["mainSkill"] = side.main_skill()?.into();
        Ok(meta)
    };
    let mut out = json!({ "mine": side(mine)?, "theirs": side(theirs)? });
    let mut sets = theirs.loadout()?;
    for (from, to) in [("specs", "trees"), ("itemSets", "itemSets"), ("skillSets", "skillSets"), ("socketGroups", "socketGroups")] {
        if sets[from].as_array().is_some_and(|own| own.len() > 1) {
            out["theirs"][to] = sets[from].take();
        }
    }
    for (name, answer) in chosen {
        out[*name] = answer(mine, theirs)?;
    }
    Ok(out)
}

/// Fails for a section that no report has.
pub(crate) fn check_sections(params: &Value) -> Result<()> {
    let unknown = params["sections"].as_array().into_iter().flatten().find(|own| !SECTIONS.iter().any(|(name, _)| *own == name));
    unknown.map_or(Ok(()), |own| Err(wrong(format!("no section {}; use stats, tree, items, skills or config", own.as_str().map_or_else(|| own.to_string(), str::to_string)))))
}

fn report_stats(mine: &Side, theirs: &Side) -> Result<Value> {
    let rows = stat_rows(mine, theirs, true)?.into_iter().map(|own| {
        let mut row = json!({ "stat": own["stat"], "label": without_colours(own["label"].as_str().unwrap_or_default()), "mine": own["mineText"], "theirs": own["theirsText"] });
        if !own["deltaText"].is_null() {
            row["delta"] = own["deltaText"].clone();
            if own["mine"].as_f64() != Some(0.0) {
                row["percent"] = json!(own["percent"].as_f64().map(|percent| (percent * 10.0 + 0.5).floor() / 10.0));
            }
        }
        if !own["better"].is_null() {
            row["better"] = own["better"].clone();
        }
        row
    });
    Ok(rows.collect())
}

/// Tells a passive with another option or mastery effect from the plain one.
type NodeKey = (u32, String, Option<u32>);

fn report_tree(mine: &Side, theirs: &Side) -> Result<Value> {
    let taken = |side: &Side| -> Result<BTreeMap<NodeKey, super::nodes::Shown>> {
        let read = side.read();
        let tree = read.shown_tree()?;
        let key = |node: &super::nodes::Shown| (node.id, node.name.clone(), tree.spec.mastery_effects.get(&node.id).copied());
        Ok(tree.taken.iter().filter_map(|id| tree.node(*id)).map(|node| (key(&node), node)).collect())
    };
    let (own, other) = (taken(mine)?, taken(theirs)?);
    let without = |list: &BTreeMap<NodeKey, super::nodes::Shown>, other: &BTreeMap<NodeKey, super::nodes::Shown>| {
        let (mut named, mut small) = (Vec::new(), 0);
        for (_, node) in list.iter().filter(|(key, _)| !other.contains_key(*key)) {
            if matches!(node.kind, NodeType::Keystone | NodeType::Notable | NodeType::Mastery) {
                named.push(node);
            } else {
                small += 1;
            }
        }
        named.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        let rows = named.into_iter().map(|node| {
            let mut row = json!({ "id": node.id, "name": node.name, "type": node.kind.name() });
            if let Some(ascendancy) = &node.ascendancy {
                row["ascendancy"] = json!(ascendancy);
            }
            if node.kind == NodeType::Mastery {
                row["stats"] = json!(node.lines);
            }
            row
        });
        json!({ "nodes": rows.collect::<Vec<_>>(), "otherNodes": small })
    };
    Ok(json!({
        "mine": { "title": title_of(mine), "allocated": own.len() },
        "theirs": { "title": title_of(theirs), "allocated": other.len() },
        "onlyMine": without(&own, &other),
        "onlyTheirs": without(&other, &own),
    }))
}

fn report_items(mine: &Side, theirs: &Side) -> Result<Value> {
    let data = mine.engine.words().items(mine.engine.game())?;
    let (own, other) = (ItemState::of(mine.engine, mine.session)?, ItemState::of(theirs.engine, theirs.session)?);
    Ok(worn_differences(data, &own.bench, &other.bench))
}

fn report_skills(mine: &Side, theirs: &Side) -> Result<Value> {
    let (own, other) = (mine.read(), theirs.read());
    let builds = (own.settled(), other.settled());
    let (own, other) = (own.groups(&builds.0)?, other.groups(&builds.1)?);
    let rows = |groups: &super::skills::Groups| -> Vec<((Vec<String>, bool), Value)> {
        let row = |group: &ShownGroup| {
            let gem = |(_, gem, own): &(usize, &redux_core::Gem, super::gems::Socketed)| {
                format!("{} (level {}, quality {}){}", own.name, gem.level, gem.quality, if gem.enabled { "" } else { " [off]" })
            };
            let gems: Vec<String> = group.gems.iter().map(gem).collect();
            let row = json!({ "index": group.index + 1, "label": without_colours(&group.display_label()), "slot": group.group.slot, "enabled": group.group.enabled, "gems": gems });
            ((gems, group.group.enabled), row)
        };
        groups.list.iter().map(row).collect()
    };
    let (own, other) = (rows(&own), rows(&other));
    let without = |list: &[((Vec<String>, bool), Value)], other: &[((Vec<String>, bool), Value)]| {
        let mut left: Vec<_> = other.iter().map(|(key, _)| key).collect();
        let mut rows = Vec::new();
        for (key, row) in list {
            match left.iter().position(|own| *own == key) {
                Some(at) => drop(left.swap_remove(at)),
                None => rows.push(row.clone()),
            }
        }
        rows
    };
    Ok(json!({ "onlyMine": without(&own, &other), "onlyTheirs": without(&other, &own) }))
}

fn report_config(mine: &Side, theirs: &Side) -> Result<Value> {
    let mut rows = config(mine, theirs, true)?["rows"].take();
    for row in rows.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        row.remove("same");
        let label = without_colours(row["label"].as_str().unwrap_or_default());
        row.insert("label".into(), label.into());
    }
    Ok(rows)
}
