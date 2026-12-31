use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_core::{Game, NodeId, NodeKind, Result};
use redux_data::{AbyssRows, LegionPassive, LegionStat, SeedPart, SeedRows, SeededNotable, TimelessData};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Value};

use super::kinds::{extra_lines, kind_of, named_kind, Kind, FOLLOWS_PATH};
use super::{desecrated_names, full_name, is_attribute, trade_link, Made, NO_ARCHIVE};
use crate::session::{failed, number, whole, Session};

const USUAL_BUDGET: f64 = 150.0;
const SEEDS_PER_THREAD: usize = 256;
const KEEP_RESULTS: usize = 500;
const KEEP_SEEDS: usize = 100;
const TOTAL: &str = "totalStat";
/// Passives that count towards the total of an attribute or of Devotion.
const TOTAL_MEMBERS: [&str; 9] = [
    "karui_notable_add_strength", "karui_attribute_strength", "karui_small_strength", "maraketh_notable_add_dexterity", "maraketh_attribute_dex",
    "maraketh_small_dex", "templar_notable_devotion", "templar_devotion_node", "templar_small_devotion",
];

struct Wanted {
    id: String,
    name: String,
    weight: f64,
    second: f64,
}

#[derive(Default)]
struct Credit {
    weight: f64,
    targets: Vec<NodeId>,
}

struct Outcome {
    seed: u32,
    weight: f64,
    hits: Vec<(usize, Credit)>,
}

struct Kept {
    first: Outcome,
    key: String,
    seeds: Vec<u32>,
    count: usize,
}

pub(in crate::session) struct Search {
    pub(super) kind: &'static Kind,
    game: Game,
    version: String,
    socket: NodeId,
    path: Vec<NodeId>,
    ascendancy: String,
    targets: Vec<(NodeId, bool)>,
    names: FxHashMap<NodeId, String>,
    wanted: Vec<Wanted>,
    by_id: FxHashMap<String, usize>,
    minimums: Vec<(usize, f64, usize)>,
    smalls: f64,
    attributes: f64,
    step: u32,
    next: u32,
    last: u32,
    total: u32,
    least: f64,
    loss: Option<FxHashMap<NodeId, f64>>,
    desecrated: Vec<String>,
    checked: u32,
    found: usize,
    kept: Vec<Kept>,
    places: FxHashMap<String, usize>,
}

enum Rows<'a> {
    Radius(SeedRows<'a>),
    Abyss(AbyssRows<'a>),
    Formula(&'a TimelessData),
}

fn by_order(passive: &LegionPassive, place: usize) -> Option<&LegionStat> {
    let mut stats: Vec<&LegionStat> = passive.stats.iter().collect();
    stats.sort_by_key(|stat| stat.order);
    stats.get(place).copied()
}

fn by_index(passive: &LegionPassive, index: usize) -> Option<&LegionStat> {
    passive.stats.iter().find(|stat| stat.index == index)
}

impl Search {
    fn new(session: &Session, params: &Value) -> Result<Self> {
        session.tree_seeds()?;
        let game = session.game();
        let usual = Value::from(1);
        let kind = kind_of(game, if params["jewelType"].is_null() { &usual } else { &params["jewelType"] })?;
        let socket = whole(&params["socket"]).ok_or_else(|| failed("params.socket is required"))?;
        if !session.is_jewel_socket(socket) {
            return Err(failed(format!("node {socket} is not a jewel socket")));
        }
        let data = session.timeless();
        let total = kind.total.map(|total| format!("total_{}", total.to_lowercase()));
        let (mut wanted, mut by_id, mut minimums): (Vec<Wanted>, FxHashMap<String, usize>, Vec<_>) = Default::default();
        for own in params["desired"].as_array().into_iter().flatten() {
            let given = own["id"].as_str().unwrap_or_default();
            let is_total = total.as_deref() == Some(given);
            let id = if is_total { TOTAL } else { given };
            if by_id.contains_key(id) {
                continue;
            }
            let known = data.passives().nodes.iter().chain(&data.passives().additions).find(|passive| passive.id == id);
            let desecrated = || session.tree_seeds().ok().flatten()?.desecrated().find(|own| own.id == id).map(|own| own.name.to_string());
            let name = match (is_total, known) {
                (true, _) => format!("Total {}", kind.total.unwrap_or_default()),
                (_, Some(passive)) => full_name(data, passive, game),
                _ => desecrated().unwrap_or_else(|| id.to_string()),
            };
            by_id.insert(id.to_string(), wanted.len());
            let (weight, count) = (number(&own["minWeight"]).unwrap_or(0.0), number(&own["minCount"]).unwrap_or(0.0));
            if weight > 0.0 || count > 0.0 {
                minimums.push((wanted.len(), weight, count as usize));
            }
            wanted.push(Wanted { id: id.into(), name, weight: number(&own["weight"]).unwrap_or(1.0), second: number(&own["weight2"]).unwrap_or(0.0) });
        }
        if wanted.is_empty() {
            return Err(failed("params.desired needs at least one node"));
        }
        let path = session.path_from(kind, socket);
        if game == Game::Poe1 && kind.id == FOLLOWS_PATH && path.is_empty() {
            return Err(failed(format!("{} changes the allocated path to the class start: allocate the socket first", kind.label)));
        }
        let range = session.in_range(kind, socket);
        if kind.is_abyss() && data.abyss_seeds(kind.id).is_none() {
            return Err(failed(NO_ARCHIVE));
        }
        let (filter, far) = (params["socketFilter"] == true, number(&params["socketFilterDistance"]).unwrap_or(0.0));
        let routes = session.routes();
        let is_near = |id: NodeId| session.has(id) || far > 0.0 && routes.as_ref().and_then(|routes| routes.path(id)).is_some_and(|path| path.len() as f64 <= far);
        let granted = if filter { session.granted_passives()? } else { FxHashSet::default() };
        let counted = range.into_iter().filter(|node| kind.is_abyss() || node.kind != NodeKind::Keystone).filter(|node| !filter || granted.contains(&node.id) || is_near(node.id));
        let protect: FxHashSet<&str> = params["protect"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let (mut targets, mut names, mut smalls, mut attributes) = (Vec::new(), FxHashMap::default(), 0.0, 0.0);
        for node in counted {
            if node.kind == NodeKind::Notable || kind.is_abyss() || kind.name == "vaal" {
                targets.push((node.id, protect.contains(node.name.as_str())));
                names.insert(node.id, node.name.clone());
            } else if by_id.contains_key(TOTAL) {
                *if is_attribute(node) { &mut attributes } else { &mut smalls } += 1.0;
            }
        }
        if targets.is_empty() {
            return Err(failed("no passives this jewel can change match the filter"));
        }
        targets.sort_unstable();
        if kind.name == "templar" && !by_id.contains_key(TOTAL) && targets.iter().any(|(_, protected)| *protected) {
            by_id.insert(TOTAL.into(), wanted.len());
            wanted.push(Wanted { id: TOTAL.into(), name: "Devotion".into(), weight: 0.1, second: 0.0 });
        }
        let loss = params["loss"].as_array().map(|own| own.iter().filter_map(|own| Some((whole(&own["id"])?, number(&own["weight"]).unwrap_or(0.0)))).collect());
        let (first, last, step) = session.seed_range(kind)?;
        Ok(Self {
            kind,
            game,
            version: session.spec()?.tree_version.clone().unwrap_or_default(),
            socket,
            path,
            ascendancy: session.build.ascend_class_name.clone(),
            targets,
            names,
            wanted,
            by_id,
            minimums,
            smalls,
            attributes,
            step,
            next: first,
            last,
            total: (last - first) / step + 1,
            least: number(&params["totalMinWeight"]).unwrap_or(0.0),
            loss,
            desecrated: desecrated_names(&extra_lines(params)),
            checked: 0,
            found: 0,
            kept: Vec::new(),
            places: FxHashMap::default(),
        })
    }

    fn state(&self) -> Value {
        json!({ "done": self.next > self.last, "progress": (f64::from(self.checked) / f64::from(self.total)).min(1.0), "checked": self.checked, "found": self.found, "total": self.total })
    }

    fn rows<'a>(&self, data: &'a TimelessData) -> Option<Rows<'a>> {
        if self.game == Game::Poe2 {
            return Some(Rows::Formula(data));
        }
        if self.kind.is_abyss() {
            return data.abyss_rows(self.kind.id, self.socket, &self.path, &self.ascendancy).map(Rows::Abyss);
        }
        let targets: Vec<NodeId> = self.targets.iter().map(|(id, _)| *id).collect();
        data.seed_rows(self.kind.id, &targets).map(Rows::Radius)
    }

    fn scan(&mut self, session: &Session, budget: Option<Duration>) -> Result<()> {
        let Some(rows) = self.rows(session.timeless()) else {
            self.next = self.last + 1;
            return Ok(());
        };
        let started = Instant::now();
        let at_once = SEEDS_PER_THREAD * session.engine.thread_count()?;
        while self.next <= self.last && budget.is_none_or(|budget| self.checked == 0 || started.elapsed() < budget) {
            let seeds: Vec<u32> = (self.next..=self.last).step_by(self.step as usize).take(at_once).collect();
            let own = &*self;
            let outcomes: Vec<Option<Outcome>> = session.engine.with_calc_threads(|| seeds.par_iter().map(|seed| own.score(&rows, *seed)).collect())?;
            self.checked += seeds.len() as u32;
            self.next += seeds.len() as u32 * self.step;
            outcomes.into_iter().flatten().for_each(|own| self.keep(own));
        }
        Ok(())
    }

    fn credit(&self, hits: &mut Vec<(usize, Credit)>, wanted: usize, amount: f64, target: NodeId) {
        let at = hits.iter().position(|(own, _)| *own == wanted).unwrap_or_else(|| {
            hits.push((wanted, Credit::default()));
            hits.len() - 1
        });
        hits[at].1.weight += amount;
        hits[at].1.targets.push(target);
    }

    fn score(&self, rows: &Rows, seed: u32) -> Option<Outcome> {
        let (hits, weight) = match rows {
            Rows::Formula(data) => self.formula_score(data, seed),
            Rows::Abyss(rows) => self.abyss_score(rows, seed)?,
            Rows::Radius(rows) => self.radius_score(rows, seed)?,
        };
        let is_met = |(wanted, least, count): &(usize, f64, usize)| hits.iter().any(|(own, hit)| own == wanted && hit.weight >= *least && hit.targets.len() >= *count);
        let passes = self.loss.is_some() || !hits.is_empty() && weight > 0.0 && weight >= self.least;
        (passes && self.minimums.iter().all(is_met)).then_some(Outcome { seed, weight, hits })
    }

    fn formula_score(&self, data: &TimelessData, seed: u32) -> (Vec<(usize, Credit)>, f64) {
        let made = data.seeded.notables(&self.version, self.kind.name, seed, self.socket, &self.desecrated);
        let (mut hits, mut weight) = (Vec::new(), 0.0);
        let own_id = |own: &str| data.seeded.tree(&self.version)?.desecrated().find(|known| known.name.eq_ignore_ascii_case(own)).map(|known| known.id.to_string());
        for (target, _) in &self.targets {
            let id = match made.get(target) {
                Some(SeededNotable::Legion(id)) => Some(id.clone()),
                Some(SeededNotable::Desecrated(name, _)) => own_id(name),
                None => None,
            };
            if let Some(&wanted) = id.and_then(|id| self.by_id.get(&id)) {
                let amount = self.wanted[wanted].weight;
                self.credit(&mut hits, wanted, amount, *target);
                weight += amount;
            }
        }
        (hits, weight)
    }

    fn abyss_score(&self, rows: &AbyssRows, seed: u32) -> Option<(Vec<(usize, Credit)>, f64)> {
        let (mut hits, mut weight) = (Vec::new(), 0.0);
        let mut changed = rows.parts(seed);
        changed.sort_by_key(|(node, _)| *node);
        for (target, parts) in changed {
            let Ok(at) = self.targets.binary_search_by_key(&target, |(id, _)| *id) else { continue };
            for part in parts {
                if part.replaces {
                    if self.targets[at].1 {
                        return None;
                    }
                    weight -= self.loss_of(target);
                }
                let Some(&wanted) = self.by_id.get(&part.passive.id) else { continue };
                let own = &self.wanted[wanted];
                let roll = |index: usize| by_index(part.passive, index).and_then(|stat| part.roll(stat.index));
                let amount = own.weight * roll(1).unwrap_or(1.0) + own.second * roll(2).unwrap_or(0.0);
                self.credit(&mut hits, wanted, amount, target);
                weight += amount;
            }
        }
        Some((hits, weight))
    }

    fn loss_of(&self, target: NodeId) -> f64 {
        self.loss.as_ref().and_then(|loss| loss.get(&target)).copied().unwrap_or(0.0)
    }

    fn radius_score(&self, rows: &SeedRows, seed: u32) -> Option<(Vec<(usize, Credit)>, f64)> {
        let (mut hits, mut weight) = (Vec::new(), 0.0);
        let total = self.by_id.get(TOTAL).copied();
        let (is_vaal, is_templar) = (self.kind.name == "vaal", self.kind.name == "templar");
        for (target, protected) in &self.targets {
            for part in rows.parts(seed / self.step, *target) {
                let protected = *protected && is_templar;
                if part.replaces {
                    if protected {
                        return None;
                    }
                    weight -= self.loss_of(*target);
                }
                let counts = protected || TOTAL_MEMBERS.contains(&part.passive.id.as_str());
                let Some(wanted) = total.filter(|_| counts).or_else(|| self.by_id.get(&part.passive.id).copied()) else { continue };
                let amount = if is_vaal { self.vaal_amount(wanted, &part) } else { self.wanted[wanted].weight };
                self.credit(&mut hits, wanted, amount, *target);
                weight += amount;
            }
        }
        if let Some(total) = total {
            let at = hits.iter().position(|(own, _)| *own == total).unwrap_or_else(|| {
                hits.push((total, Credit::default()));
                hits.len() - 1
            });
            let own = &mut hits[at].1;
            let (small, attribute, times) = if is_templar { (5.0, 10.0, 4.0) } else { (4.0, 2.0, 19.0) };
            let more = self.wanted[total].weight * (small * self.smalls + attribute * self.attributes) + own.weight * times;
            own.weight += more;
            weight += more;
        }
        Some((hits, weight))
    }

    fn vaal_amount(&self, wanted: usize, part: &SeedPart) -> f64 {
        let own = &self.wanted[wanted];
        if !part.replaces {
            return own.weight * part.rolls.first().copied().unwrap_or(0.0);
        }
        let roll = |place: usize| by_order(part.passive, place).and_then(|stat| part.roll(stat.index));
        own.weight * roll(0).unwrap_or(0.0) + own.second * roll(1).unwrap_or(0.0)
    }

    /// Only a measured search weighs everything a seed does, so only there do equal hits and weight mean equal seeds.
    fn key(&self, own: &Outcome) -> String {
        if self.loss.is_none() {
            return own.seed.to_string();
        }
        let mut parts: Vec<String> = own.hits.iter().map(|(wanted, hit)| format!("{}*{}", self.wanted[*wanted].id, hit.targets.len())).collect();
        parts.sort_unstable();
        parts.push(format!("{:.4}", own.weight));
        parts.join("|")
    }

    fn keep(&mut self, own: Outcome) {
        self.found += 1;
        let key = self.key(&own);
        if let Some(at) = self.places.get(&key) {
            let same = &mut self.kept[*at];
            same.count += 1;
            if same.seeds.len() < KEEP_SEEDS {
                same.seeds.push(own.seed);
            }
            return;
        }
        self.places.insert(key.clone(), self.kept.len());
        self.kept.push(Kept { key, seeds: vec![own.seed], count: 1, first: own });
        if self.kept.len() >= KEEP_RESULTS * 8 {
            self.sort();
        }
    }

    fn sort(&mut self) {
        self.kept.sort_by(|a, b| b.first.weight.total_cmp(&a.first.weight).then(a.first.seed.cmp(&b.first.seed)));
        self.kept.truncate(KEEP_RESULTS);
        self.places = self.kept.iter().enumerate().map(|(at, own)| (own.key.clone(), at)).collect();
    }

    fn result(&mut self, limit: usize, seed_limit: usize) -> Value {
        self.sort();
        let results = self.kept.iter().take(limit).map(|own| {
            let nodes = self.wanted.iter().enumerate().filter_map(|(at, wanted)| {
                let hit = own.first.hits.iter().find(|(own, _)| *own == at).map(|(_, hit)| hit)?;
                let targets: Vec<&str> = hit.targets.iter().filter_map(|id| self.names.get(id)).map(String::as_str).collect();
                Some(json!({ "id": wanted.id, "name": wanted.name, "weight": hit.weight, "targets": targets }))
            });
            json!({
                "seed": own.first.seed, "seeds": own.seeds.iter().take(seed_limit).collect::<Vec<_>>(), "count": own.count, "weight": own.first.weight,
                "nodes": nodes.collect::<Vec<_>>(),
            })
        });
        json!({
            "results": results.collect::<Vec<_>>(),
            "found": self.found,
            "checked": self.checked,
            "total": self.total,
            "jewelType": self.kind.id,
            "jewelName": self.kind.label,
            "socket": self.socket,
            "desired": self.wanted.iter().zip(1..).map(|(own, order)| json!({ "id": own.id, "name": own.name, "order": order })).collect::<Vec<_>>(),
        })
    }
}

pub(super) fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.timeless_search = None;
    let run = Search::new(session, params)?;
    let state = run.state();
    session.timeless_search = Some(run);
    Ok(state)
}

pub(super) fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.timeless_search.take().ok_or_else(|| failed("no search is running; call timeless_search_start first"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let done = run.scan(session, Some(budget));
    let state = run.state();
    session.timeless_search = Some(run);
    done.map(|()| state)
}

pub(super) fn result(session: &mut Session, params: &Value) -> Result<Value> {
    let run = session.timeless_search.as_mut().ok_or_else(|| failed("no search has been run"))?;
    Ok(run.result(number(&params["limit"]).unwrap_or(100.0).clamp(1.0, 500.0) as usize, usize::MAX))
}

fn wanted_id(made: &[Made], wanted: &Value, kind: &Kind) -> Result<String> {
    let wanted = wanted.as_str().ok_or_else(|| failed("each wanted entry needs a node"))?;
    let word = wanted.to_lowercase();
    if let Some(own) = made.iter().find(|own| own.id.to_lowercase() == word || own.name.to_lowercase() == word) {
        return Ok(own.id.clone());
    }
    let words: Vec<&str> = word.split(|c: char| !c.is_ascii_alphanumeric()).filter(|own| !own.is_empty()).collect();
    let is_close = |own: &&Made| {
        let text = format!("{} {}", own.name, own.stats.join(" ")).to_lowercase();
        words.iter().all(|word| text.contains(word))
    };
    let close: Vec<&str> = made.iter().filter(is_close).take(5).map(|own| own.name.as_str()).collect();
    let hint = if close.is_empty() {
        "; wanted takes what the jewel makes (list_timeless_options `nodes`), not a passive in range".to_string()
    } else {
        format!("; names that match: {}", close.join(", "))
    };
    Err(failed(format!("'{wanted}' is not a node or stat {} can make{hint}", kind.label)))
}

/// One whole search of its own, so it leaves the one the Tree view steps through alone.
pub(super) fn find(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let game = session.game();
    let kind = named_kind(game, &params["jewel"])?;
    let conqueror = kind.conqueror_named(&params["conqueror"])?;
    let made = session.made_by(kind)?;
    let wanted = params["wanted"].as_array().into_iter().flatten().map(|own| {
        Ok(json!({ "id": wanted_id(&made, &own["node"], kind)?, "weight": own["weight"], "weight2": own["weight2"], "minWeight": own["min"] }))
    });
    let asked = json!({
        "jewelType": kind.id, "socket": params["socket"], "desired": wanted.collect::<Result<Vec<Value>>>()?, "protect": params["keep"],
        "socketFilter": params["takenOnly"], "socketFilterDistance": params["reach"],
    });
    let mut run = Search::new(session, &asked)?;
    run.scan(session, None)?;
    let mut out = run.result(number(&params["limit"]).unwrap_or(10.0).clamp(1.0, 50.0) as usize, 10);
    let targets: Vec<NodeId> = run.targets.iter().map(|(id, _)| *id).filter(|id| !kind.is_abyss() || session.has(*id)).collect();
    let mut seeds: Vec<Value> = Vec::new();
    for row in out["results"].as_array_mut().into_iter().flatten() {
        let seed = whole(&row["seed"]).unwrap_or_default();
        let changes = session.changes(kind, run.socket, seed, &[], &targets)?;
        let shown = changes.iter().map(|own| {
            let mut shown = own.shown();
            if kind.is_abyss() {
                shown["allocated"] = true.into();
            }
            shown
        });
        row["changes"] = shown.collect::<Vec<_>>().into();
        row["itemText"] = kind.item_text(game, kind.label, conqueror, seed, &[]).into();
        seeds.extend(row["seeds"].as_array().into_iter().flatten().cloned());
    }
    seeds.truncate(10);
    out["slot"] = format!("Jewel {}", run.socket).into();
    let radius = session.range_shown(kind, run.socket).into_iter().filter(|own| own["notable"] == true || own["keystone"] == true);
    out["radius"] = radius.collect::<Vec<_>>().into();
    out["conqueror"] = kind.conquerors.get(conqueror - 1).copied().into();
    if !seeds.is_empty() {
        let league = params["league"].as_str().unwrap_or("Standard");
        let trade = trade_link(game, &json!({ "conqueror": conqueror, "seeds": seeds, "league": league }), kind)?;
        out["tradeUrl"] = trade["url"].clone();
        out["tradeLeague"] = league.into();
    }
    Ok(out)
}
