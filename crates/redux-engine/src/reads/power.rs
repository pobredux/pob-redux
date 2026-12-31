//! What scoring the passives of a build starts from, and the report of the scores.

use std::sync::Arc;

use redux_core::{Build, Game, NodeId, Result};
use redux_data::display_stats::Answered;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Map, Value};

use super::items::Numbers;
use super::nodes::Shown;
use super::sidebar::{number_text, Panel};
use super::tree_words::NodeType;
use super::{wrong, Read, Session};
use crate::bridge::power::Goal;
use crate::ReduxEngine;

const UNREACHABLE: f64 = 1000.0;
/// Stats that the native engine has no number for.
const UNREAD_POE1: [&str; 4] = ["IgniteChance", "ShockChance", "FreezeChance", "BleedChance"];
const UNREAD_OF_MINIONS: [&str; 7] = ["IgniteChance", "ShockChance", "FreezeChance", "BleedChance", "Mana", "ManaRegen", "LifeLeechRate"];
/// Too small to read as plain differences.
const RELATIVE: &[&str] = &["AreaOfEffectMod", "HeavyStunBuildupAvg", "FreezeBuildupAvg", "ElectrocuteBuildupAvg", "PinBuildupAvg", "EnemyStunDuration"];
pub(crate) const IDENTITY: &str = "Identity";

/// A number of the sidebar for the player and the minion, 0 where there is none.
pub(crate) fn shown_numbers(engine: &ReduxEngine, build: &Build, name: &str) -> Result<(f64, f64)> {
    let view = engine.view_of(build)?;
    if name == "EffectiveLootRarityMod" {
        return Ok((Numbers::new(engine, &view, build).scaled(&["LootRarity"]), 0.0));
    }
    let shown = engine.shown(build, &view)?;
    let of = |minion: bool, name: &str| match shown.stat(minion, name) {
        Answered::Number(own) => own,
        _ if shown.knows(minion, name) => 0.0,
        _ => (if minion { view.outputs.minion.as_ref() } else { Some(&view.outputs.player) }).and_then(|own| own.get(name)).unwrap_or(0.0),
    };
    let per_hit = matches!(name, "BleedChance" | "IgniteChance").then(|| format!("{name}PerHit"));
    let name = per_hit.as_deref().unwrap_or(name);
    Ok((of(false, name), of(true, name)))
}

struct Row {
    id: NodeId,
    name: String,
    kind: NodeType,
    lines: Vec<String>,
    distance: usize,
    is_taken: bool,
    is_loose: bool,
    /// What each effect of a mastery is called in the report.
    effects: Vec<(u32, String)>,
}

/// The passives to score, those that calculate the same next to each other.
pub(crate) struct Plan {
    pub build: Build,
    pub generation: u64,
    pub goal: Goal,
    pub ids: Vec<NodeId>,
    pub distances: Vec<f64>,
    pub paths: Vec<Vec<NodeId>>,
    pub same_as_last: Vec<bool>,
    stat: Option<String>,
    label: String,
    base: Option<f64>,
    rev: u64,
    rows: Vec<Row>,
    hidden: FxHashSet<NodeId>,
}

struct Listed {
    id: NodeId,
    distance: f64,
    path: Vec<NodeId>,
    key: String,
}

fn split_lines(lines: &[String]) -> Vec<String> {
    lines.iter().flat_map(|own| own.lines()).map(str::to_string).collect()
}

fn is_reported(node: &Shown) -> bool {
    node.ascendancy.is_none() && matches!(node.kind, NodeType::Normal | NodeType::Keystone | NodeType::Notable)
}

impl Read<'_> {
    fn power_plan(&self, build: Build, generation: u64) -> Result<Plan> {
        let wanted = self.param_text("stat");
        let stats = &self.engine.words().sidebar()?.power_stats;
        let row = stats.iter().find(|own| own.stat.as_deref() == wanted).or(stats.first()).ok_or_else(|| wrong("no stats to score passives by"))?;
        let is_unread = |name: &str| !self.is_poe2() && UNREAD_POE1.contains(&name) || name.strip_prefix("Minion").is_some_and(|own| UNREAD_OF_MINIONS.contains(&own));
        if let Some(name) = wanted.filter(|name| is_unread(name)) {
            return Err(wrong(&format!("passives cannot be scored by {name} yet")));
        }
        let (stat, label, goal) = if wanted == Some(IDENTITY) {
            (Some(IDENTITY.to_string()), "Identity (Offence + Defence)".to_string(), Goal::Identity(self.weights(&self.settled())?))
        } else {
            let needs_area = row.stat.as_deref() == Some("AreaOfEffectMod");
            let has_none = needs_area && !self.main_skill_is(&self.settled(), &["Area"]) && !Panel::new(self, &self.settled())?.has_skill_flag("area");
            (row.stat.clone(), row.label.clone(), if has_none { Goal::Nothing } else { Goal::any(row.stat.as_deref(), self.game()) })
        };
        let most = self.param_number("maxDepth").unwrap_or(f64::INFINITY);
        let walk = self.walk()?;
        let (on, poe2) = (&walk.on, self.is_poe2());
        let tree = on.tree;
        let build = redux_calc::with_settled_passives(&build, tree, self.engine.bases());
        let mods = self.engine.words().passive_mods()?;
        let granted = self.granted_passives(tree)?;
        let near_jewels = redux_calc::near_radius_jewels(&build, tree);
        let leapt = redux_calc::allocation(&build, tree, Some(self.engine.bases())).map(|own| own.leapt).unwrap_or_default();
        let mut has_mods: FxHashMap<Vec<String>, bool> = FxHashMap::default();
        let mut hidden = FxHashSet::default();
        let mut listed = Vec::new();
        let mut rows = Vec::new();
        for id in on.ids() {
            let Some(node) = on.node(id) else { continue };
            let is_taken = walk.is_taken(id);
            let own = on.words.nodes.get(&id);
            let is_open = !poe2 && node.kind == NodeType::Mastery && node.lists_choices && !is_taken;
            let lines = own.filter(|_| node.lists_choices).map_or(&node.lines, |own| &own.stats);
            let counts = *has_mods.entry(lines.clone()).or_insert_with(|| !mods.of_lines(lines).is_empty());
            let path = if is_taken {
                let mut lost = redux_calc::lost_without(self.build, tree, self.engine.bases(), id);
                lost.insert(id);
                while let Some(&locked) = walk.on.taken.iter().find(|own| !lost.contains(own) && tree.node_by_id(**own).is_some_and(|own| own.unlocked_by.iter().any(|key| lost.contains(key)))) {
                    lost.insert(locked);
                }
                lost.into_iter().collect()
            } else {
                walk.routes.path(id).unwrap_or_default()
            };
            let is_locked = on.locks(id).any(|lock| on.tree.node_by_id(lock).is_some_and(|lock| lock.ascendancy.is_some()));
            let has_effect = || own.is_some_and(|own| own.mastery_effects.iter().any(|own| !mods.of_lines(&split_lines(&own.stats)).is_empty()));
            let is_scored = (if is_open { has_effect() } else { counts }) && !granted.contains(&id) && !is_locked;
            if on.is_other_option(id) {
                hidden.insert(id);
            }
            let mut distance = walk.routes.cost(id).map_or(UNREACHABLE, f64::from);
            if leapt.contains(&id) && !is_open {
                distance = 1.0;
            }
            let names = |own: &super::tree_words::MasteryEffect, lines: &[String]| (own.effect, format!("{}: {}", node.name, lines.join("\n").replace('\n', " / ")));
            let effects = match own.filter(|_| !poe2 && node.kind == NodeType::Mastery && node.ascendancy.is_none()) {
                Some(own) if is_open => own.mastery_effects.iter().filter(|own| !mods.of_lines(&split_lines(&own.stats)).is_empty()).map(|own| names(own, &own.stats)).collect(),
                Some(own) if is_taken => {
                    let held = on.spec.mastery_effects.get(&id);
                    own.mastery_effects.iter().filter(|own| Some(&own.effect) == held).map(|own| names(own, &node.lines)).collect()
                }
                _ => Vec::new(),
            };
            if is_reported(&node) || !effects.is_empty() {
                let is_known = is_scored && !is_taken && !is_open;
                let distance = if is_known { distance as usize } else if granted.contains(&id) && !is_taken { 1 } else { path.len().max(1) };
                let lines = if node.kind == NodeType::Keystone { node.lines.clone() } else { Vec::new() };
                rows.push(Row { id, name: node.name.clone(), kind: node.kind, lines, distance, is_taken: is_taken || granted.contains(&id), is_loose: false, effects });
            }
            let is_out_of_reach = poe2 && distance == UNREACHABLE && node.ascendancy.is_some();
            if !is_scored || is_out_of_reach || distance > most {
                continue;
            }
            let starts_here = || tree.node_by_id(id).is_none_or(|own| own.neighbors.iter().any(|&at| tree.node(at).kind == redux_core::NodeKind::ClassStart));
            let is_alone = is_open || near_jewels.contains(&id) || node.added_effect.is_some() || tree.node_by_id(id).is_none_or(|own| own.pos.is_none()) || starts_here();
            let key = if is_alone {
                format!("~{id}")
            } else {
                let is_attribute = own.is_some_and(|own| own.is_attribute);
                let ascendancy = node.ascendancy.as_deref().unwrap_or_default();
                format!("{}|{}|{is_attribute}|{ascendancy}|{}|{}|{is_taken}", node.lines.join("\n"), node.kind.name(), on.weapon_set(id), node.overridden)
            };
            listed.push(Listed { id, distance, path, key });
        }
        listed.sort_by(|a, b| a.key.cmp(&b.key).then(a.id.cmp(&b.id)));
        let mut loose_names = FxHashSet::default();
        let mut off_the_tree: Vec<_> = on.words.nodes.iter().filter(|(id, own)| own.group.is_none() && tree.node_by_id(**id).is_some() && matches!(own.kind, NodeType::Notable | NodeType::Keystone)).collect();
        off_the_tree.sort_by_key(|(id, _)| **id);
        for (id, own) in off_the_tree {
            let shown = on.words.plain(*id, own, poe2);
            if !loose_names.insert(shown.name.clone()) {
                continue;
            }
            if !granted.contains(id) && !mods.of_lines(&shown.lines).is_empty() {
                listed.push(Listed { id: *id, distance: UNREACHABLE, path: Vec::new(), key: format!("~{id}") });
            }
            let lines = if shown.kind == NodeType::Keystone { shown.lines } else { Vec::new() };
            rows.push(Row { id: *id, name: shown.name, kind: shown.kind, lines, distance: 0, is_taken: false, is_loose: true, effects: Vec::new() });
        }
        if stat.is_none() {
            let loose: Vec<NodeId> = rows.iter().filter(|row| row.is_loose).map(|row| row.id).collect();
            listed.retain(|own| !loose.contains(&own.id));
        }
        let same_as_last = listed.iter().enumerate().map(|(at, own)| at > 0 && listed[at - 1].key == own.key).collect();
        let base = match &goal {
            Goal::OffenceAndDefence | Goal::Identity(_) => None,
            goal => Some(self.engine.with_calc_threads(|| goal.shown(self.engine, &build))?),
        };
        let mut plan = Plan { build, generation, goal, ids: Vec::new(), distances: Vec::new(), paths: Vec::new(), same_as_last, stat, label, base, rev: self.session.rev, rows, hidden };
        for own in listed {
            plan.ids.push(own.id);
            plan.distances.push(own.distance);
            plan.paths.push(own.path);
        }
        Ok(plan)
    }
}

pub(crate) fn plan(engine: &ReduxEngine, session: &Session, params: &Value) -> Result<Arc<Plan>> {
    let (build, generation) = engine.build_generation()?;
    let read = Read { engine, build: &build, session, method: "tree_power", params };
    read.power_plan(build.clone(), generation).map(Arc::new)
}

/// How the report writes the values of a stat.
struct Style<'a> {
    format: &'a str,
    times: f64,
    lower_is_better: bool,
    /// The value that a gain is a share of.
    share_of: Option<Option<f64>>,
    colours: [&'a str; 2],
}

fn gain_text(gain: f64, base: Option<f64>) -> String {
    match base.filter(|base| *base > 0.0) {
        Some(base) => format!("{:+.1}%", gain / base * 100.0),
        None => {
            let digits = (2 - gain.abs().log10().floor() as i32).max(0) as usize;
            let text = format!("{gain:+.digits$}");
            if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
        }
    }
}

impl Style<'_> {
    fn text(&self, value: f64) -> String {
        if let Some(base) = self.share_of {
            let colour = if value > 0.0 { self.colours[0] } else { self.colours[1] };
            return if value == 0.0 { "0".into() } else { format!("{colour}{}", gain_text(value, base)) };
        }
        let text = number_text(Game::Poe2, self.format, value, false);
        match value {
            0.0 => text,
            value if (value > 0.0) != self.lower_is_better => format!("{}{text}", self.colours[0]),
            _ => format!("{}{text}", self.colours[1]),
        }
    }
}

/// The scores so far, in the shape of the bridge's `tree_power_result`.
pub(crate) fn report(engine: &ReduxEngine, plan: &Plan, scores: &[Value], ms: f64) -> Result<Value> {
    let words = engine.words().sidebar()?;
    let loose: FxHashSet<NodeId> = plan.rows.iter().filter(|row| row.is_loose).map(|row| row.id).collect();
    let id_of = |own: &Value| own["id"].as_u64().unwrap_or_default() as NodeId;
    let known: FxHashMap<NodeId, &Value> = scores.iter().map(|own| (id_of(own), own)).collect();
    let mut nodes = Map::new();
    let mut max = [0.0f64; 5];
    for own in scores.iter().filter(|own| !loose.contains(&id_of(own))) {
        let number = |name: &str| own[name].as_f64();
        if number("s").is_some() && !plan.hidden.contains(&id_of(own)) {
            nodes.insert(own["id"].to_string(), json!({ "s": own["s"], "o": own["o"], "d": own["d"], "p": own["p"], "dist": own["dist"] }));
        }
        if own["rank"] == true {
            let distance = number("dist").unwrap_or(1.0);
            let (offence, defence) = (number("o"), number("d").unwrap_or(0.0));
            let found = match offence {
                Some(offence) => [0.0, offence, defence, offence / distance, defence / distance],
                None => [number("s").unwrap_or(0.0), 0.0, 0.0, 0.0, 0.0],
            };
            max.iter_mut().zip(found).for_each(|(max, own)| *max = max.max(own));
        }
    }
    let mut out = Vec::new();
    if let Some(stat) = &plan.stat {
        let row = words.player_rows.iter().find(|row| row.stat.as_ref() == Some(stat));
        let colour = |name: &str| words.colours.get(name).map_or("", String::as_str);
        let style = Style {
            format: row.map_or(".1f", |row| &row.format),
            times: if row.is_some_and(|row| row.is_percent || row.is_multiplier) { 100.0 } else { 1.0 },
            lower_is_better: row.is_some_and(|row| row.lower_is_better),
            share_of: RELATIVE.contains(&stat.as_str()).then_some(plan.base),
            colours: [colour("POSITIVE"), colour("NEGATIVE")],
        };
        for row in &plan.rows {
            let own = known.get(&row.id).copied().unwrap_or(&Value::Null);
            let mut add = |name: &str, single: f64, way: f64| {
                let power = single * style.times;
                let way = if row.is_loose { 0.0 } else { way / row.distance.max(1) as f64 * style.times };
                out.push(json!({
                    "id": row.id,
                    "name": name,
                    "power": power,
                    "powerStr": style.text(power),
                    "pathPower": way,
                    "pathPowerStr": if row.is_loose && style.share_of.is_none() { "--".into() } else { style.text(way) },
                    "allocated": row.is_taken,
                    "pathDist": if row.is_loose { json!("Cluster") } else { json!(row.distance) },
                    "type": row.kind.name(),
                    "stats": (row.kind == NodeType::Keystone).then_some(&row.lines),
                }));
            };
            let number = |own: &Value, name: &str| own[name].as_f64().unwrap_or(0.0);
            match own["effects"].as_array() {
                Some(effects) => {
                    for own in effects {
                        let name = row.effects.iter().find(|(effect, _)| own["effect"] == *effect).map(|(_, name)| name);
                        name.into_iter().for_each(|name| add(name, number(own, "s"), number(own, "p")));
                    }
                }
                None if row.kind == NodeType::Mastery => {
                    if let (Some((_, name)), true) = (row.effects.first(), own["s"].is_number()) {
                        add(name, number(own, "s"), own["p"].as_f64().unwrap_or(number(own, "s")));
                    }
                }
                None => add(&row.name, number(own, "s"), number(own, "p")),
            }
        }
        let power = |own: &Value| own["power"].as_f64().unwrap_or(0.0);
        out.sort_by(|a, b| {
            let order = power(b).total_cmp(&power(a));
            if style.lower_is_better { order.reverse() } else { order }.then_with(|| a["id"].as_u64().cmp(&b["id"].as_u64()))
        });
    }
    Ok(json!({
        "stat": plan.stat,
        "label": plan.label,
        "base": plan.base,
        "nodes": nodes,
        "max": { "singleStat": max[0], "offence": max[1], "defence": max[2], "offencePerPoint": max[3], "defencePerPoint": max[4] },
        "report": out,
        "ms": ms,
        "rev": plan.rev,
    }))
}
