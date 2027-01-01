use std::sync::{Arc, OnceLock};

use rayon::prelude::*;
use redux_calc::CalcOutput;
use redux_core::{Build, Error, Game, NodeId, NodeKind, PassiveTree, Result};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Map, Value};

use super::Handler;
use crate::ReduxEngine;

pub const METHODS: &[(&str, Handler)] =
    &[("score_nodes", Handler::Native(score_nodes)), ("power_stat_values", Handler::Overlay(power_stat_values))];

const UNREACHABLE: f64 = 1000.0;

type Read = fn(&CalcOutput) -> f64;

#[derive(Clone, Copy)]
struct Stat {
    name: &'static str,
    read: Read,
    scope: Scope,
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Player,
    /// PoB also lists the stat for the minion alone, as "Minion<name>".
    Either,
    /// The minion's value is added to the player's.
    Both,
}

const fn stat(name: &'static str, scope: Scope, read: Read) -> Stat {
    Stat { name, read, scope }
}

const STATS: &[Stat] = &[
    stat("CombinedDPS", Scope::Both, |o| o.combined_dps),
    stat("TotalDPS", Scope::Both, |o| o.hit_dps),
    stat("BleedDPS", Scope::Both, |o| o.bleed_dps),
    stat("IgniteDPS", Scope::Both, |o| o.ignite_dps),
    stat("PoisonDPS", Scope::Both, |o| o.poison_dps),
    stat("WithImpaleDPS", Scope::Both, |o| o.hit_dps + o.impale_dps),
    stat("AverageDamage", Scope::Both, |o| o.average_hit),
    stat("TotalDot", Scope::Both, |o| o.skill_dot_dps),
    stat("Speed", Scope::Either, |o| o.speed),
    stat("Life", Scope::Either, |o| o.life),
    stat("LifeRegen", Scope::Either, |o| o.life_regen_rate),
    stat("Armour", Scope::Either, |o| o.armour),
    stat("Evasion", Scope::Either, |o| o.evasion),
    stat("EnergyShield", Scope::Either, |o| o.energy_shield),
    stat("EnergyShieldRecoveryCap", Scope::Either, |o| o.es_recovery_cap),
    stat("EnergyShieldRegen", Scope::Either, |o| o.es_regen_rate),
    stat("Mana", Scope::Player, |o| o.mana),
    stat("ManaRegen", Scope::Player, |o| o.mana_regen_rate),
    stat("Ward", Scope::Either, |o| o.ward),
    stat("Spirit", Scope::Player, |o| o.spirit),
    stat("Str", Scope::Player, |o| o.str_stat),
    stat("Dex", Scope::Player, |o| o.dex_stat),
    stat("Int", Scope::Player, |o| o.int_stat),
    stat("TotalAttr", Scope::Either, |o| o.str_stat + o.dex_stat + o.int_stat),
    stat("TotalEHP", Scope::Either, |o| o.total_ehp),
    stat("PhysicalMaximumHitTaken", Scope::Either, |o| o.physical_max_hit),
    stat("LightningMaximumHitTaken", Scope::Either, |o| o.lightning_max_hit),
    stat("ColdMaximumHitTaken", Scope::Either, |o| o.cold_max_hit),
    stat("FireMaximumHitTaken", Scope::Either, |o| o.fire_max_hit),
    stat("ChaosMaximumHitTaken", Scope::Either, |o| o.chaos_max_hit),
    stat("SecondMinimalMaximumHitTaken", Scope::Either, |o| {
        let mut hits = [o.physical_max_hit, o.lightning_max_hit, o.cold_max_hit, o.fire_max_hit, o.chaos_max_hit];
        hits.sort_unstable_by(f64::total_cmp);
        hits[1]
    }),
    stat("CritChance", Scope::Either, |o| o.crit_chance),
    stat("CritMultiplier", Scope::Either, |o| o.crit_multiplier),
    stat("EffectiveMovementSpeedMod", Scope::Either, |o| o.effective_movement_speed_mod),
    stat("BlockChance", Scope::Either, |o| o.block_chance),
    stat("SpellBlockChance", Scope::Either, |o| o.spell_block_chance),
    stat("SpellSuppressionChance", Scope::Either, |o| o.spell_suppression),
];

#[derive(Clone, Copy)]
enum Goal {
    OffenceAndDefence,
    FullDps,
    Stat(Stat),
    Minion(Read),
}

impl Goal {
    fn find(name: Option<&str>, game: Game) -> Option<Self> {
        let Some(name) = name else { return Some(Goal::OffenceAndDefence) };
        if name == "FullDPS" {
            return Some(Goal::FullDps);
        }
        match (name, game) {
            // PoB lists one poison here, and the native engine has only the total.
            ("PoisonDPS", Game::Poe1) => return None,
            // PoB leaves the number out while nothing impales.
            ("WithImpaleDPS", Game::Poe1) => {
                let read: Read = |o| if o.impales { o.hit_dps + o.impale_dps } else { 0.0 };
                return Some(Goal::Stat(stat("WithImpaleDPS", Scope::Both, read)));
            }
            _ => {}
        }
        let named = |name: &str| STATS.iter().find(|stat| stat.name == name).copied();
        named(name).map(Goal::Stat).or_else(|| {
            let own = named(name.strip_prefix("Minion")?).filter(|stat| stat.scope == Scope::Either)?;
            Some(Goal::Minion(own.read))
        })
    }

    /// The goal's value in one calculation; both halves of Offence/Defence are read later.
    fn read(self, engine: &ReduxEngine, build: &Build, calced: &Calced) -> f64 {
        let out = || calced.output(engine, build);
        let minion = |read: Read| out().minion.as_deref().map_or(0.0, read);
        match self {
            Goal::OffenceAndDefence => 0.0,
            Goal::FullDps => {
                calced.full_dps(engine, build).unwrap_or_else(|| out().combined_dps + minion(|o| o.combined_dps))
            }
            Goal::Minion(read) => minion(read),
            Goal::Stat(Stat { read, scope: Scope::Both, .. }) => read(out()) + minion(read),
            Goal::Stat(Stat { read, .. }) => read(out()),
        }
    }

    /// The numbers PoB's `tree_power_partition` lists as its own base.
    fn base(self, engine: &ReduxEngine, build: &Build, calced: &Calced) -> Vec<f64> {
        if !matches!(self, Goal::OffenceAndDefence) {
            return vec![self.read(engine, build, calced)];
        }
        let o = calced.output(engine, build);
        vec![total_dps(o), o.life_unreserved, o.life, o.armour, o.evasion, o.es_recovery_cap, o.life_regen, o.es_regen]
    }

    fn gain(self, engine: &ReduxEngine, (build, base): (&Build, &Calced), (changed, new): (&Build, &Calced)) -> Gain {
        match self {
            Goal::OffenceAndDefence => offence_and_defence(new.output(engine, changed), base.output(engine, build)),
            _ => Gain::Stat(self.read(engine, changed, new) - self.read(engine, build, base)),
        }
    }
}

/// Whether nodes can be scored by a power stat; `None` is Offence/Defence.
pub fn scores_stat(name: Option<&str>, game: Game) -> bool {
    Goal::find(name, game).is_some()
}

/// What one version of the passive tree calculates to, worked out on first use.
#[derive(Default)]
struct Calced {
    output: OnceLock<CalcOutput>,
    full_dps: OnceLock<Option<f64>>,
}

impl Calced {
    fn output(&self, engine: &ReduxEngine, build: &Build) -> &CalcOutput {
        self.output.get_or_init(|| engine.calculate_build(build))
    }

    fn full_dps(&self, engine: &ReduxEngine, build: &Build) -> Option<f64> {
        *self.full_dps.get_or_init(|| engine.full_dps(build).map(|full| full.total))
    }
}

/// Every tree change scored for the open build, so another stat costs no new calculation.
#[derive(Default)]
pub struct ScoredChanges {
    generation: Option<u64>,
    outcomes: FxHashMap<Change, Arc<Calced>>,
}

#[derive(Clone, Copy)]
enum Gain {
    Stat(f64),
    Both { offence: f64, defence: f64 },
}

/// PoB's CalculateCombinedOffDefStat.
fn offence_and_defence(new: &CalcOutput, old: &CalcOutput) -> Gain {
    let share = |new: f64, old: f64, least: f64| (new - old) / old.max(least);
    let defence = (new.life_unreserved - old.life_unreserved) / old.life.max(3000.0)
        + share(new.armour, old.armour, 10000.0)
        + share(new.es_recovery_cap, old.es_recovery_cap, 3000.0)
        + share(new.evasion, old.evasion, 10000.0)
        + (new.life_regen - old.life_regen) / 500.0
        + (new.es_regen - old.es_regen) / 1000.0;
    Gain::Both { offence: (total_dps(new) - total_dps(old)) / total_dps(old), defence }
}

fn total_dps(out: &CalcOutput) -> f64 {
    out.combined_dps + out.minion.as_deref().map_or(0.0, |minion| minion.combined_dps)
}

#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub(crate) struct Change {
    pub(crate) add: Vec<NodeId>,
    pub(crate) remove: Vec<NodeId>,
    pub(crate) mastery: Option<(NodeId, u32)>,
}

impl Change {
    fn of(node: &Candidate, nodes: &[NodeId], effect: Option<u32>) -> Self {
        let mut nodes = nodes.to_vec();
        nodes.sort_unstable();
        nodes.dedup();
        let (add, remove) = if node.allocated { (Vec::new(), nodes) } else { (nodes, Vec::new()) };
        Self { add, remove, mastery: effect.map(|effect| (node.id, effect)) }
    }

    pub(crate) fn apply(&self, build: &Build) -> Build {
        let mut changed = build.clone();
        let index = changed.active_spec.saturating_sub(1);
        let index = if index < changed.specs.len() { index } else { 0 };
        let Some(spec) = changed.specs.get_mut(index) else { return changed };
        for id in &self.remove {
            spec.weapon_set_nodes.iter_mut().for_each(|set| {
                set.remove(id);
            });
        }
        spec.allocated.extend(self.add.iter().copied());
        self.remove.iter().for_each(|id| {
            spec.allocated.remove(id);
        });
        if let Some((node, effect)) = self.mastery {
            spec.allocated.insert(node);
            spec.mastery_effects.insert(node, effect);
        }
        changed
    }
}

struct Candidate {
    id: NodeId,
    distance: f64,
    path: Vec<NodeId>,
    allocated: bool,
    has_path: bool,
    in_ascendancy: bool,
    reports_path: bool,
    is_open_mastery: bool,
    effects: Vec<u32>,
}

impl Candidate {
    fn read(build: &Build, tree: &PassiveTree, id: NodeId, distance: f64, path: Vec<NodeId>) -> Self {
        let spec = build.active_spec_ref();
        let node = tree.node_by_id(id);
        let allocated = spec.is_some_and(|spec| spec.allocated.contains(&id));
        let in_ascendancy = node.is_some_and(|node| node.ascendancy.is_some());
        let listed = |kind| matches!(kind, NodeKind::Normal | NodeKind::Keystone | NodeKind::Notable);
        let mut effects = Vec::new();
        let replaced = spec.is_some_and(|spec| spec.node_overrides.contains_key(&id));
        let is_open_mastery = build.game == Game::Poe1 && !allocated && !replaced && node.is_some_and(|node| node.kind == NodeKind::Mastery);
        if let (true, Some(node), Some(spec)) = (is_open_mastery, node, spec) {
            let taken: FxHashSet<u32> = spec.mastery_effects.values().copied().collect();
            effects.extend(node.effect_options.keys().filter(|effect| !taken.contains(effect)));
            effects.sort_unstable();
        }
        Self {
            id,
            distance,
            allocated,
            has_path: !path.is_empty(),
            in_ascendancy,
            reports_path: !in_ascendancy && (build.game == Game::Poe1 || node.is_some_and(|node| listed(node.kind))),
            is_open_mastery,
            effects,
            path,
        }
    }

    /// Whether PoB scores the way to the node (or everything that hangs on it) apart from the node.
    fn wants_path(&self, single: f64, game: Game) -> bool {
        if self.allocated {
            return self.reports_path && self.path.len() > 1;
        }
        self.has_path && !self.in_ascendancy && self.distance > 1.0 && (game == Game::Poe1 || single > 0.0 && self.reports_path)
    }
}

fn floats(params: &Value, field: &str) -> Vec<f64> {
    params[field].as_array().into_iter().flatten().map(|v| v.as_f64().unwrap_or(UNREACHABLE)).collect()
}

fn node_ids(list: &Value) -> Vec<NodeId> {
    list.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|id| id as NodeId).collect()
}

/// PoB's node scores for the nodes `tree_power_partition` lists, in its order and with its paths.
/// They are for the open build, or for the one in `xml`.
fn score_nodes(engine: &ReduxEngine, params: &Value) -> Result<Value> {
    let name = params["stat"].as_str();
    let goal = Goal::find(name, engine.game()).ok_or_else(|| Error::Backend(format!("no native node power for {}", name.unwrap_or_default())))?;
    let ids = node_ids(&params["ids"]);
    let distances = floats(params, "dists");
    let paths: Vec<Vec<NodeId>> = params["paths"].as_array().into_iter().flatten().map(node_ids).collect();
    if distances.len() != ids.len() || paths.len() != ids.len() {
        return Err(Error::InvalidData("native node power needs the distance and path of every node".into()));
    }
    let (build, generation) = match params["xml"].as_str() {
        Some(xml) => (redux_core::parse_build_xml(xml).map_err(|e| Error::InvalidData(e.to_string()))?, None),
        None => engine.build_generation().map(|(build, generation)| (build, Some(generation)))?,
    };
    let tree = engine.tree_for_build(&build);
    let build = &redux_calc::with_settled_passives(&build, tree, engine.item_bases());
    let only_paths = params["phase"] == "path";
    let defer_paths = params["phase"] == "single";

    let candidates: Vec<Candidate> = ids
        .iter()
        .zip(distances)
        .zip(paths)
        .map(|((&id, distance), path)| Candidate::read(build, tree, id, distance, path))
        .collect();
    let same_as_last: Vec<bool> = params["fresh"].as_array().into_iter().flatten().map(|fresh| *fresh == false).collect();
    let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
    for at in 0..candidates.len() {
        match groups.last_mut() {
            Some(group) if same_as_last.get(at) == Some(&true) && candidates[at].allocated == candidates[group.start].allocated => {
                group.end = at + 1;
            }
            _ => groups.push(at..at + 1),
        }
    }

    let own_changes = std::sync::Mutex::default();
    let scored_changes = if generation.is_some() { engine.scored_changes() } else { &own_changes };
    let calced = |change: Change| {
        let mut known = scored_changes.lock().unwrap_or_else(|e| e.into_inner());
        if known.generation != generation {
            *known = ScoredChanges { generation, ..Default::default() };
        }
        known.outcomes.entry(change).or_default().clone()
    };
    let base = calced(Change::default());
    let own_base = engine.with_calc_threads(|| goal.base(engine, build, &base))?;
    let pob_base = params["base"].as_array().map_or(&[][..], Vec::as_slice);
    // A build the native engine reads differently keeps PoB's scores.
    if let Some((own, pob)) = own_base.iter().zip(pob_base).map(|(own, pob)| (*own, pob.as_f64().unwrap_or(0.0))).find(|&(own, pob)| !same_base(own, pob)) {
        return Err(Error::Backend(format!("the native engine starts from {own}, PoB from {pob}")));
    }
    let gain = |node: &Candidate, nodes: &[NodeId], effect: Option<u32>| {
        let change = Change::of(node, nodes, effect);
        let changed = change.apply(build);
        goal.gain(engine, (build, &base), (&changed, &calced(change)))
    };
    let scored: Vec<Vec<Value>> = engine.with_calc_threads(|| {
        groups
            .par_iter()
            .map(|group| {
                let first = &candidates[group.start];
                let singles: Vec<Gain> = match (only_paths, first.is_open_mastery) {
                    (true, _) => Vec::new(),
                    (_, true) => first.effects.iter().map(|&effect| gain(first, &[], Some(effect))).collect(),
                    _ => vec![gain(first, &[first.id], None)],
                };
                let nodes: Vec<&Candidate> = candidates[group.clone()].iter().collect();
                nodes
                    .into_par_iter()
                    .map(|node| {
                        let path = |effect: Option<u32>| match gain(node, &node.path, effect) {
                            Gain::Stat(gain) => gain,
                            Gain::Both { offence, .. } => offence,
                        };
                        if only_paths {
                            let best = if !node.is_open_mastery {
                                path(None)
                            } else {
                                node.effects.iter().map(|&effect| path(Some(effect))).fold(0.0, f64::max)
                            };
                            return json!({ "id": node.id, "p": best });
                        }
                        node_score(node, &singles, build.game, defer_paths, &path)
                    })
                    .collect()
            })
            .collect()
    })?;
    Ok(json!({ "nodes": scored.into_iter().flatten().collect::<Vec<_>>() }))
}

fn same_base(own: f64, pob: f64) -> bool {
    (own - pob).abs() <= (1e-3 * pob.abs()).max(0.11)
}

fn node_score(node: &Candidate, singles: &[Gain], game: Game, defer_paths: bool, path: &(dyn Fn(Option<u32>) -> f64 + Sync)) -> Value {
    let mut row = Map::new();
    row.insert("id".into(), json!(node.id));
    row.insert("dist".into(), json!(node.distance));
    let ranked = !node.allocated && node.has_path && !node.in_ascendancy && !singles.is_empty();
    if ranked {
        row.insert("rank".into(), json!(true));
    }
    // PoB floors a mastery at 0, since taking none of its effects is an option.
    let mut best = |field: &str, value: f64| {
        let floor = if node.is_open_mastery { row.get(field).and_then(Value::as_f64).unwrap_or(0.0) } else { f64::NEG_INFINITY };
        row.insert(field.into(), json!(value.max(floor)));
    };
    let mut deferred = false;
    for (at, single) in singles.iter().enumerate() {
        match *single {
            Gain::Both { .. } if node.allocated => {}
            Gain::Both { offence, defence } => {
                best("o", offence);
                best("d", defence);
                best("s", offence);
            }
            Gain::Stat(single) => {
                best("s", single);
                if node.wants_path(single, game) {
                    if defer_paths {
                        deferred = true;
                    } else {
                        best("p", path(node.effects.get(at).copied()));
                    }
                } else if node.is_open_mastery || ranked && node.distance <= 1.0 || node.allocated && node.reports_path {
                    best("p", single);
                }
            }
        }
    }
    if deferred {
        row.insert("wantPath".into(), json!(true));
    }
    Value::Object(row)
}

/// A stat the tree can be ranked by, read from a finished calculation.
pub(crate) fn ranked_stat(engine: &ReduxEngine, build: &Build, output: &CalcOutput, name: &str) -> Option<f64> {
    let calced = Calced { output: OnceLock::from(output.clone()), ..Default::default() };
    Some(Goal::find(Some(name), build.game)?.read(engine, build, &calced))
}

fn power_stat_values(engine: &ReduxEngine, _params: &Value, mut answer: Value) -> Result<Value> {
    let build = engine.current_build()?;
    let calced = Calced { output: OnceLock::from(engine.current_output()?), ..Default::default() };
    if let Some(values) = answer["values"].as_object_mut() {
        for (name, value) in values.iter_mut().filter(|(_, value)| value.is_number()) {
            if let Some(goal) = Goal::find(Some(name), build.game) {
                *value = json!(goal.read(engine, &build, &calced));
            }
        }
    }
    Ok(answer)
}
