use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_core::{Build, Error, Game, Item, NodeId, Result};
use redux_items::bench::{cluster_notables, ClusterEnchant, ClusterKind, CLUSTER_KINDS};
use serde_json::{json, Map, Value};

use super::{failed, number, whole, Method, Session};
use crate::reads::gear_goals::{bench_of, goals, measure, settled, GearGoals, Measured};


pub(super) const METHODS: &[(&str, Method)] = &[
    ("suggest_cluster_jewels", suggest),
    ("cluster_opt_start", start),
    ("cluster_opt_step", step),
    ("cluster_opt_cancel", cancel),
    ("cluster_opt_result", result),
    ("apply_cluster_jewel", apply),
];

/// Only the enchants with the best notables get a trial, because each trial is a whole tree.
const TRIALS_PER_SIZE: usize = 6;
const PER_THREAD: usize = 2;
const USUAL_BUDGET: f64 = 150.0;
const USUAL_LIMIT: f64 = 8.0;

struct Socket {
    id: NodeId,
    size: u8,
    is_allocated: bool,
    cost: usize,
}

struct Notable {
    name: String,
    node: NodeId,
    score: f64,
}

struct Candidate {
    kind: ClusterKind,
    enchant: ClusterEnchant,
    notables: Vec<String>,
    socket: usize,
}

pub(super) struct ClusterRun {
    goals: Option<GearGoals>,
    build: Build,
    before: Measured,
    base_score: f64,
    sockets: Vec<Socket>,
    notables: Vec<Notable>,
    scored: usize,
    candidates: Option<Vec<Candidate>>,
    tried: usize,
    suggestions: Vec<Value>,
    errors: Vec<String>,
    evaluations: usize,
    limit: usize,
    started: Instant,
    outcome: Option<Value>,
    is_cancelled: bool,
}

fn thousandths(value: f64) -> f64 {
    (value * 1000.0 + 0.5).floor() / 1000.0
}

impl Session {
    fn only_poe1(&self) -> Result<()> {
        if self.game() == Game::Poe1 { Ok(()) } else { Err(failed("cluster jewels are a Path of Exile 1 item")) }
    }

    fn open_cluster_sockets(&self) -> Vec<Socket> {
        let (Some(spec), Some(routes)) = (self.build.active_spec_ref(), self.routes()) else { return Vec::new() };
        let sockets = self.tree().nodes().iter().filter_map(|node| Some((node.id, node.expansion_jewel?.size)));
        let mut out: Vec<Socket> = sockets
            .filter(|(id, _)| spec.jewel_sockets.get(id).is_none_or(|item| *item == 0))
            .filter_map(|(id, size)| {
                let is_allocated = self.has(id);
                let cost = if is_allocated { 0 } else { routes.path(id)?.len() };
                Some(Socket { id, size, is_allocated, cost })
            })
            .collect();
        out.sort_by_key(|own| (own.cost, own.id));
        out
    }

    /// Sockets a cluster jewel and allocates what leads to its notables. The caller decides whether the build stays so.
    fn place_cluster(&mut self, socket: NodeId, raw: &str, notables: &[String]) -> Result<Vec<NodeId>> {
        let held = self.spec()?.allocated.clone();
        if !held.contains(&socket) {
            self.allocate(socket, 0)?;
        }
        let id = self.build.items.keys().max().map_or(1, |last| last + 1);
        self.build.items.insert(id, redux_core::parse_item_text(id, raw, Default::default()));
        self.build.item_order.push(id);
        self.put(&format!("Jewel {socket}"), id);
        for name in notables {
            let tree = self.tree();
            let parts = redux_calc::cluster_parts(&self.build, tree, Some(self.engine.bases()));
            let own = parts.iter().find(|own| own.parent == socket);
            let place = own.and_then(|own| Some(own.first_id + own.notables.iter().find(|(_, node)| tree.node_by_id(*node).is_some_and(|node| node.name == *name))?.0));
            let node = place.ok_or_else(|| failed(format!("the jewel did not add {name}")))?;
            if !self.has(node) {
                self.allocate(node, 0)?;
            }
        }
        let mut added: Vec<NodeId> = self.spec()?.allocated.difference(&held).copied().collect();
        added.sort_unstable();
        Ok(added)
    }

    /// The build with a cluster jewel in it and the passives it took. The open build stays as it was.
    fn with_cluster(&mut self, socket: NodeId, raw: &str, notables: &[String]) -> Result<(Build, Vec<NodeId>)> {
        let before = self.build.clone();
        let added = self.place_cluster(socket, raw, notables);
        let after = std::mem::replace(&mut self.build, before);
        Ok((after, added?))
    }
}

impl ClusterRun {
    fn new(session: &Session, params: &Value) -> Result<Self> {
        session.only_poe1()?;
        let started = Instant::now();
        let (engine, known) = (&session.engine, session.known());
        let data = engine.words().items(engine.game())?;
        let build = settled(engine, &known, &session.build);
        let sockets = session.open_cluster_sockets();
        let before = measure(engine, &known, &build, false)?;
        let mut out = Self {
            goals: None,
            before,
            build,
            base_score: 0.0,
            sockets,
            notables: Vec::new(),
            scored: 0,
            candidates: None,
            tried: 0,
            suggestions: Vec::new(),
            errors: Vec::new(),
            evaluations: 0,
            limit: number(&params["limit"]).unwrap_or(USUAL_LIMIT).max(1.0) as usize,
            started,
            outcome: None,
            is_cancelled: false,
        };
        if out.sockets.is_empty() {
            out.outcome = Some(json!({ "summary": "No empty cluster jewel socket is allocated or reachable on this tree.", "suggestions": [], "sockets": [], "evaluations": 0, "ms": 0 }));
            return Ok(out);
        }
        let asked = json!({ "preset": params["preset"], "resist": params["resist"], "chaos": params["chaos"] });
        let bench = bench_of(engine, &known, &out.build)?;
        let goals = goals(engine, &known, &asked, &out.build, &bench, &out.before)?;
        out.base_score = goals.score(&out.before, &out.before);
        out.goals = Some(goals);
        let tree = session.tree();
        let kinds: Vec<_> = CLUSTER_KINDS.iter().filter(|kind| out.socket_for(kind).is_some()).map(|kind| (kind, kind.enchants(data))).collect();
        let wanted = cluster_notables(data).into_iter().filter(|own| kinds.iter().any(|(kind, enchants)| kind.can_roll(data, enchants, own)));
        out.notables = wanted.filter_map(|own| Some(Notable { name: own.name.to_string(), node: tree.notable_by_name(own.name)?.id, score: 0.0 })).collect();
        Ok(out)
    }

    fn socket_for(&self, kind: &ClusterKind) -> Option<usize> {
        self.sockets.iter().position(|own| own.size >= kind.size)
    }

    fn state(&self) -> Value {
        let trials = self.candidates.as_ref().map_or(CLUSTER_KINDS.len() * TRIALS_PER_SIZE, Vec::len);
        let mut out = json!({
            "done": self.outcome.is_some() || self.is_cancelled,
            "progress": { "done": self.scored + self.tried, "total": self.notables.len() + trials },
        });
        if self.is_cancelled {
            out["cancelled"] = true.into();
        }
        out
    }

    fn score_all(&mut self, session: &Session, builds: &[Build]) -> Result<Vec<(f64, Measured)>> {
        self.evaluations += builds.len();
        let (engine, known) = (&session.engine, session.known());
        let goals = self.goals.as_ref().ok_or_else(|| failed("no cluster jewel search is running"))?;
        let score = |build: &Build| {
            let after = measure(engine, &known, build, false)?;
            Ok((goals.score(&after, &self.before) - self.base_score, after))
        };
        engine.with_calc_threads(|| builds.par_iter().map(score).collect::<Result<Vec<_>>>())?
    }

    fn turn(&mut self, session: &mut Session) -> Result<()> {
        let step = PER_THREAD * session.engine.thread_count()?;
        if self.scored < self.notables.len() {
            let to = (self.scored + step).min(self.notables.len());
            let with = |own: &Notable| {
                let mut build = self.build.clone();
                let index = build.active_spec.saturating_sub(1);
                let index = if index < build.specs.len() { index } else { 0 };
                build.specs[index].allocated.insert(own.node);
                build
            };
            let builds: Vec<Build> = self.notables[self.scored..to].iter().map(with).collect();
            let scores = self.score_all(session, &builds)?;
            for (own, (score, _)) in self.notables[self.scored..to].iter_mut().zip(scores) {
                own.score = score;
            }
            self.scored = to;
            return Ok(());
        }
        let Some(candidates) = self.candidates.take() else {
            self.candidates = Some(self.choose(session)?);
            return Ok(());
        };
        let to = (self.tried + step).min(candidates.len());
        let tried = self.try_all(session, &candidates[self.tried..to]);
        self.tried = to;
        let total = candidates.len();
        self.candidates = Some(candidates);
        tried?;
        if to == total {
            self.finish(total);
        }
        Ok(())
    }

    fn choose(&self, session: &Session) -> Result<Vec<Candidate>> {
        let data = session.engine.words().items(session.engine.game())?;
        let listed = cluster_notables(data);
        let worth: Vec<f64> = listed.iter().map(|own| self.notables.iter().find(|known| known.name == own.name).map_or(0.0, |known| known.score)).collect();
        let mut out = Vec::new();
        for kind in CLUSTER_KINDS {
            let Some(socket) = self.socket_for(&kind) else { continue };
            let mut ranked: Vec<(f64, Candidate)> = Vec::new();
            for enchant in kind.enchants(data) {
                let (chosen, total) = kind.choose(data, &enchant, &listed, &worth);
                let notables = chosen.into_iter().map(|at| listed[at].name.to_string()).collect();
                ranked.push((total, Candidate { kind, enchant, notables, socket }));
            }
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
            out.extend(ranked.into_iter().take(TRIALS_PER_SIZE).map(|(_, own)| own));
        }
        Ok(out)
    }

    fn try_all(&mut self, session: &mut Session, candidates: &[Candidate]) -> Result<()> {
        let (mut builds, mut placed) = (Vec::new(), Vec::new());
        for own in candidates {
            let names: Vec<&str> = own.notables.iter().map(String::as_str).collect();
            let raw = own.kind.text(&own.enchant, &names);
            match session.with_cluster(self.sockets[own.socket].id, &raw, &own.notables) {
                Ok((build, nodes)) => {
                    builds.push(build);
                    placed.push((own, raw, nodes));
                }
                Err(why) => self.errors.push(format!("{} ({}): {why}", own.kind.base, own.enchant.name)),
            }
        }
        let scores = self.score_all(session, &builds)?;
        for ((own, raw, nodes), (score, after)) in placed.into_iter().zip(scores) {
            if score > 0.0 {
                self.suggestions.push(self.row(own, &raw, &nodes, score, &after));
            }
        }
        Ok(())
    }

    fn row(&self, own: &Candidate, raw: &str, nodes: &[NodeId], score: f64, after: &Measured) -> Value {
        let socket = &self.sockets[own.socket];
        let delta: Map<String, Value> = self.before.delta(after).into_iter().filter(|(name, _)| !name.starts_with("Req")).collect();
        json!({
            "base": own.kind.base,
            "size": own.kind.size,
            "enchant": own.enchant.name,
            "enchantText": own.enchant.lines,
            "notables": own.notables,
            "socket": socket.id,
            "slot": format!("Jewel {}", socket.id),
            "socketAllocated": socket.is_allocated,
            "points": nodes.len(),
            "score": thousandths(score),
            "perPoint": thousandths(score / nodes.len().max(1) as f64),
            "delta": delta,
            "raw": raw,
            "nodes": nodes,
            "alsoEnchants": [],
        })
    }

    fn finish(&mut self, trials: usize) {
        let mut all = std::mem::take(&mut self.suggestions);
        let value = |own: &Value, name: &str| own[name].as_f64().unwrap_or(0.0);
        all.sort_by(|a, b| value(b, "perPoint").total_cmp(&value(a, "perPoint")).then(value(b, "score").total_cmp(&value(a, "score"))));
        let mut kept: Vec<Value> = Vec::new();
        for own in all {
            let is_same = |other: &&mut Value| ["base", "notables", "score"].iter().all(|name| other[*name] == own[*name]);
            match kept.iter_mut().find(is_same).and_then(|other| other["alsoEnchants"].as_array_mut()) {
                Some(also) => also.push(own["enchant"].clone()),
                None => kept.push(own),
            }
        }
        kept.truncate(self.limit);
        let summary = if kept.is_empty() {
            "No cluster jewel gains anything for this build at the points it costs.".to_string()
        } else {
            format!("{} suggestion(s) from {trials} full trials; ranked by gain per point.", kept.len())
        };
        let sockets = self.sockets.iter().map(|own| json!({ "id": own.id, "slot": format!("Jewel {}", own.id), "size": own.size, "allocated": own.is_allocated, "points": own.cost }));
        self.outcome = Some(json!({
            "summary": summary,
            "before": self.before.shown(),
            "suggestions": kept,
            "sockets": sockets.collect::<Vec<_>>(),
            "errors": self.errors,
            "evaluations": self.evaluations,
            "ms": self.started.elapsed().as_millis() as u64,
        }));
    }
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.cluster_run = None;
    let run = ClusterRun::new(session, params)?;
    let state = run.state();
    session.cluster_run = Some(run);
    Ok(state)
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.cluster_run.take().ok_or_else(|| failed("no cluster jewel search is running"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let started = Instant::now();
    while run.outcome.is_none() && !run.is_cancelled && started.elapsed() < budget {
        run.turn(session)?;
    }
    let state = run.state();
    session.cluster_run = Some(run);
    Ok(state)
}

fn cancel(session: &mut Session, _: &Value) -> Result<Value> {
    if let Some(run) = session.cluster_run.as_mut().filter(|run| run.outcome.is_none()) {
        run.is_cancelled = true;
    }
    Ok(json!({ "cancelled": true }))
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let outcome = session.cluster_run.as_ref().and_then(|run| run.outcome.clone());
    outcome.ok_or_else(|| failed("no cluster jewel search result"))
}

fn suggest(session: &mut Session, params: &Value) -> Result<Value> {
    let mut state = start(session, params)?;
    while state["done"] != true {
        state = step(session, &json!({ "budgetMs": 1000 }))?;
    }
    let out = result(session, params);
    session.cluster_run = None;
    out
}

fn apply(session: &mut Session, params: &Value) -> Result<Value> {
    session.only_poe1()?;
    let socket = whole(&params["socket"]).filter(|id| session.tree().node_by_id(*id).is_some_and(|node| node.expansion_jewel.is_some()));
    let socket = socket.ok_or_else(|| failed("not a cluster jewel socket"))?;
    let slot = format!("Jewel {socket}");
    if session.spec()?.jewel_sockets.get(&socket).is_some_and(|item| *item != 0) {
        return Err(failed("that socket already holds a jewel"));
    }
    let raw = params["raw"].as_str().ok_or_else(|| failed("params.raw (the jewel's item text) is required"))?;
    let item: Item = redux_core::parse_item_text(0, raw, Default::default());
    if !item.base_name.contains("Cluster Jewel") {
        return Err(failed("the item text is not a cluster jewel"));
    }
    if !session.fits(&item, &slot) {
        return Err(failed(format!("{} does not fit that socket", item.base_name)));
    }
    let names: Vec<String> = params["notables"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let id = session.edit(|own| {
        let known = |name: &String| item.all_mod_lines().any(|line| line.text.trim().strip_prefix("1 Added Passive Skill is ") == Some(name.as_str()));
        let names: Vec<String> = names.into_iter().filter(known).collect();
        own.place_cluster(socket, raw, &names)?;
        own.refit = redux_calc::Refit::Every;
        own.build.item_order.last().copied().ok_or_else(|| Error::InvalidData("the jewel was not added".into()))
    })?;
    session.add_tree_step();
    Ok(json!({ "ok": true, "itemId": id, "slot": slot }))
}
