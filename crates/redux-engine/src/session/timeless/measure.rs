use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_core::{Build, Game, NodeId, NodeKind, Result};
use redux_data::{LegionPassive, LegionStat};
use serde_json::{json, Value};

use super::kinds::{extra_lines, kind_of, Kind};
use super::Session;
use crate::reads::gear_goals::{measure, settled, Measured};
use crate::reads::scaling::with_line;
use crate::session::{failed, number, whole};

const USUAL_BUDGET: f64 = 250.0;
const PER_THREAD: usize = 2;

#[derive(Default)]
struct Job {
    id: String,
    second: bool,
    /// What one point of the roll gives.
    per: f64,
    lines: Vec<String>,
    /// The two rolls of a line with two numbers, which share its worth.
    split: Option<[f64; 2]>,
    /// A passive of the tree that the jewel would take away.
    target: Option<NodeId>,
}

pub(in crate::session) struct MeasureRun {
    jobs: Vec<Job>,
    next: usize,
    build: Build,
    base: Option<(f64, f64)>,
    dps_stat: String,
    /// An Abyss jewel is measured on top of the tree. The others replace what they reach.
    marginal: bool,
    effects: Vec<Value>,
    loss: Vec<Value>,
}

struct Asked {
    kind: &'static Kind,
    socket: NodeId,
    conqueror: usize,
    extra: Vec<String>,
    dps_stat: String,
}

fn asked(session: &Session, params: &Value) -> Result<Asked> {
    session.tree_seeds()?;
    let kind = kind_of(session.game(), &params["jewelType"])?;
    let socket = whole(&params["socket"]).filter(|own| session.is_jewel_socket(*own)).ok_or_else(|| failed("params.socket is not a jewel socket"))?;
    if !session.has(socket) {
        return Err(failed("allocate the socket before measuring a jewel in it"));
    }
    let held = session.spec()?.jewel_sockets.get(&socket).and_then(|id| session.build.items.get(id));
    if held.is_some_and(|item| item.base_name.contains("Cluster Jewel")) {
        return Err(failed("take the cluster jewel out of the socket before measuring a timeless jewel in it"));
    }
    let conqueror = number(&params["conqueror"]).unwrap_or(1.0) as usize;
    Ok(Asked { kind, socket, conqueror, extra: extra_lines(params), dps_stat: params["dpsStat"].as_str().unwrap_or_default().to_string() })
}

fn numbers(own: &Measured, dps_stat: &str) -> (f64, f64) {
    let usual = || own.get("CombinedDPS").max(own.get("MinionDPS"));
    let dps = match dps_stat {
        "FullDPS" if own.get("FullDPS") > 0.0 => own.get("FullDPS"),
        "AverageDamage" | "TotalDot" => own.get(dps_stat),
        _ => usual(),
    };
    (dps, own.get("TotalEHP"))
}

fn percent(now: f64, base: f64) -> f64 {
    if base > 0.0 { (now / base - 1.0) * 100.0 } else { 0.0 }
}

impl Session {
    /// The build with a jewel in a socket, or none, and every other Historic jewel out.
    fn with_historic(&self, socket: NodeId, text: Option<&str>) -> Result<Build> {
        let mut build = self.build.clone();
        let id = self.free_item_id();
        let historic: Vec<NodeId> = self.spec()?.jewel_sockets.keys().copied().filter(|own| *own == socket || self.timeless_in(*own).is_some()).collect();
        let index = self.active_spec_index();
        let spec = build.specs.get_mut(index).ok_or_else(|| failed("this build has no passive tree"))?;
        for own in historic {
            spec.jewel_sockets.remove(&own);
        }
        if let Some(text) = text {
            spec.jewel_sockets.insert(socket, id);
            build.items.insert(id, redux_core::parse_item_text(id, text, Default::default()));
        }
        Ok(build)
    }

    fn jobs(&self, own: &Asked) -> Result<(Vec<Job>, Vec<NodeId>)> {
        let kind = own.kind;
        let passives = self.timeless().passives();
        let mut jobs: Vec<Job> = if kind.is_abyss() {
            let prefix = format!("{}_", kind.name);
            passives.nodes.iter().chain(&passives.additions).filter(|passive| passive.id.starts_with(&prefix)).flat_map(abyss_jobs).collect()
        } else {
            let made = self.made_by(kind)?.into_iter().filter(|own| !own.total);
            made.map(|own| Job { id: own.id, lines: own.stats, per: 1.0, ..Job::default() }).collect()
        };
        if let Some(total) = kind.total {
            jobs.push(Job { id: format!("total_{}", total.to_lowercase()), lines: vec![format!("+20 to {total}")], per: 20.0, ..Job::default() });
        }
        if let Some(seeds) = self.tree_seeds()? {
            let named = |line: &String| line.strip_prefix("One Conquered Notable Passive Skill becomes ").map(str::to_string);
            let wanted: Vec<String> = own.extra.iter().filter_map(named).collect();
            let made = seeds.desecrated().filter(|own| wanted.iter().any(|name| name == own.name));
            jobs.extend(made.map(|own| Job { id: own.id.into(), lines: own.lines.to_vec(), per: 1.0, ..Job::default() }));
        }
        if kind.name == "vaal" {
            let known = |id: &str| passives.additions.iter().chain(&passives.nodes).find(|own| own.id == id);
            jobs = jobs.iter().filter_map(|job| known(&job.id)).flat_map(vaal_jobs).collect();
        }
        let adds = matches!(kind.name, "karui" | "maraketh" | "templar") && self.game() == Game::Poe1;
        let taken = self.in_range(kind, own.socket).into_iter().filter(|node| (kind.is_abyss() || node.kind == NodeKind::Notable) && self.has(node.id));
        let taken: Vec<NodeId> = taken.map(|node| node.id).collect();
        if adds || kind.is_abyss() {
            let lines = |id: NodeId| self.tree().node_by_id(id).map(|node| node.stats.clone()).unwrap_or_default();
            jobs.extend(taken.iter().map(|id| Job { target: Some(*id), lines: lines(*id), per: if kind.is_abyss() { -1.0 } else { 1.0 }, ..Job::default() }));
        }
        Ok((jobs, if kind.is_abyss() { Vec::new() } else { taken }))
    }
}

fn most(passive: &LegionPassive) -> Vec<String> {
    passive.with_rolls(|stat| Some(stat.max))
}

fn abyss_jobs(passive: &LegionPassive) -> Vec<Job> {
    let stat = |index: usize| passive.stats.iter().find(|stat| stat.index == index);
    let Some(first) = stat(1) else { return Vec::new() };
    let lines = most(passive);
    let job = |per: f64, lines: Vec<String>| Job { id: passive.id.clone(), per, lines, ..Job::default() };
    match stat(2) {
        Some(second) if lines.len() == 2 => vec![job(first.max, vec![lines[0].clone()]), Job { second: true, ..job(second.max, vec![lines[1].clone()]) }],
        Some(second) => vec![Job { split: Some([first.max, second.max]), ..job(first.max + second.max, lines) }],
        None => vec![job(first.max, lines)],
    }
}

fn vaal_jobs(passive: &LegionPassive) -> Vec<Job> {
    let mut stats: Vec<&LegionStat> = passive.stats.iter().collect();
    stats.sort_by_key(|stat| stat.order);
    let own = most(passive).into_iter().enumerate().take(2).filter_map(|(at, line)| {
        let stat = stats.get(at).or(stats.first())?;
        Some(Job { id: passive.id.clone(), second: at == 1, per: if stat.max == 0.0 { 1.0 } else { stat.max }, lines: vec![line], ..Job::default() })
    });
    own.collect()
}

impl MeasureRun {
    fn state(&self) -> Value {
        json!({ "done": self.next >= self.jobs.len(), "checked": self.next, "total": self.jobs.len(), "effects": self.effects, "loss": self.loss })
    }

    fn turn(&mut self, session: &Session) -> Result<()> {
        let (engine, known) = (&session.engine, session.known());
        let full = self.dps_stat == "FullDPS";
        let run = |build: &Build| Ok(numbers(&measure(engine, &known, build, full)?, &self.dps_stat));
        let to = (self.next + PER_THREAD * engine.thread_count()?).min(self.jobs.len());
        let base = match self.base {
            Some(base) => base,
            None => engine.with_calc_threads(|| run(&self.build))??,
        };
        let index = session.active_spec_index();
        let of = |job: &Job| {
            if let Some(target) = job.target.filter(|_| self.marginal) {
                let mut build = self.build.clone();
                build.specs[index].allocated.remove(&target);
                return run(&build);
            }
            run(&with_line(&self.build, job.lines.join("\n")))
        };
        let jobs = &self.jobs[self.next..to];
        let found: Vec<(f64, f64)> = engine.with_calc_threads(|| jobs.par_iter().map(of).collect::<Result<_>>())??;
        for (job, now) in jobs.iter().zip(found) {
            let (dps, ehp) = (percent(now.0, base.0) / job.per, percent(now.1, base.1) / job.per);
            match (job.split, job.target) {
                (Some(split), _) => self.effects.extend(split.iter().zip([false, true]).map(|(per, second)| json!({ "id": job.id, "second": second, "per": per, "dps": dps, "ehp": ehp }))),
                (_, Some(target)) => self.loss.push(json!({ "id": target, "dps": dps, "ehp": ehp })),
                _ => self.effects.push(json!({ "id": job.id, "second": job.second, "per": job.per, "dps": dps, "ehp": ehp })),
            }
        }
        self.base = Some(base);
        self.next = to;
        Ok(())
    }
}

pub(super) fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.timeless_measure = None;
    let own = asked(session, params)?;
    let (jobs, removed) = session.jobs(&own)?;
    let text = own.kind.item_text(session.game(), own.kind.label, own.conqueror, session.seed_range(own.kind)?.0, &own.extra);
    let mut build = session.with_historic(own.socket, (!own.kind.is_abyss()).then_some(&text))?;
    build = settled(&session.engine, &session.known(), &build);
    build = redux_calc::with_settled_passives(&build, session.engine.tree_for_build(&build), session.engine.bases());
    let index = session.active_spec_index();
    if let Some(spec) = build.specs.get_mut(index) {
        spec.allocated.retain(|id| !removed.contains(id));
    }
    let run = MeasureRun { jobs, next: 0, build, base: None, dps_stat: own.dps_stat, marginal: own.kind.is_abyss(), effects: Vec::new(), loss: Vec::new() };
    let state = run.state();
    session.timeless_measure = Some(run);
    Ok(state)
}

pub(super) fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.timeless_measure.take().ok_or_else(|| failed("call timeless_measure_start first"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let started = Instant::now();
    let mut done = Ok(());
    while done.is_ok() && run.next < run.jobs.len() {
        done = run.turn(session);
        if started.elapsed() >= budget {
            break;
        }
    }
    let state = run.state();
    session.timeless_measure = Some(run);
    done.map(|()| state)
}

pub(super) fn seeds(session: &mut Session, params: &Value) -> Result<Value> {
    let own = asked(session, params)?;
    let seeds: Vec<u32> = params["seeds"].as_array().into_iter().flatten().filter_map(whole).collect();
    if seeds.is_empty() {
        return Err(failed("params.seeds needs at least one seed"));
    }
    let (engine, known, full) = (&session.engine, session.known(), own.dps_stat == "FullDPS");
    let shown = |own: &Measured, dps_stat: &str| (numbers(own, dps_stat), own.get("Tribute"));
    let run = |build: &Build| -> Result<((f64, f64), f64)> {
        Ok(shown(&measure(engine, &known, &settled(engine, &known, build), full)?, &own.dps_stat))
    };
    let (before, tribute) = engine.with_calc_threads(|| run(&session.build))??;
    let of = |seed: &u32| {
        let text = own.kind.item_text(session.game(), own.kind.label, own.conqueror, *seed, &own.extra);
        let (now, tribute) = run(&session.with_historic(own.socket, Some(&text))?)?;
        Ok(json!({ "seed": seed, "dps": percent(now.0, before.0), "ehp": percent(now.1, before.1), "tribute": tribute }))
    };
    let results: Vec<Value> = engine.with_calc_threads(|| seeds.par_iter().map(of).collect::<Result<_>>())??;
    Ok(json!({ "before": { "dps": before.0, "ehp": before.1, "tribute": tribute }, "results": results }))
}
