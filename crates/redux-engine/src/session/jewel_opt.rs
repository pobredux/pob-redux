use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_calc::{ItemChange, SwapBase};
use redux_core::{Error, Result};
use redux_items::bench::{unique_jewels, UniqueJewel, Unscored};
use redux_items::data::ItemData;
use redux_items::item::Item;
use serde_json::{json, Map, Value};

use super::{failed, number, Method, Session};
use crate::reads::gear_goals::{bench_of, goals, measure, settled, GearGoals, Measured};
use crate::reads::jewel_needs::jewel_needs;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("suggest_unique_jewels", suggest),
    ("jewel_opt_start", start),
    ("jewel_opt_step", step),
    ("jewel_opt_cancel", cancel),
    ("jewel_opt_result", result),
];

const PARTNERS: usize = 24;
const ALTERNATIVES: usize = 3;
const PER_THREAD: usize = 2;
const USUAL_BUDGET: f64 = 150.0;
const USUAL_RANGE: f64 = 0.5;
const USUAL_LIMIT: f64 = 20.0;
const LEAST_GAIN: f64 = 1e-9;

struct Place {
    slot: String,
    label: String,
    current: Option<String>,
    holds_cluster: bool,
}

struct Scored {
    option: Option<u32>,
    score: f64,
    after: Measured,
}

/// One jewel in one socket.
struct Job {
    jewel: usize,
    place: usize,
    singles: Vec<Scored>,
}

/// A jewel whose further choices are being filled.
struct Filling {
    chosen: Vec<u32>,
    pool: Vec<u32>,
    score: f64,
    after: Measured,
    alternatives: Vec<Value>,
}

struct Suggestion {
    score: f64,
    row: Value,
}

pub(super) struct JewelRun {
    goals: Option<GearGoals>,
    preset: String,
    range: f64,
    limit: usize,
    rows: Vec<Value>,
    places: Vec<Place>,
    jewels: Vec<UniqueJewel>,
    /// The sockets each jewel fits.
    fitting: Vec<Vec<usize>>,
    jobs: Vec<Job>,
    tries: Vec<(usize, Option<u32>)>,
    tried: usize,
    finished: usize,
    filling: Option<Filling>,
    best: Vec<Option<(Suggestion, Vec<u32>)>>,
    swaps: Arc<SwapBase>,
    before: Measured,
    base_score: f64,
    dead_pools: Vec<&'static str>,
    skipped: usize,
    suggestions: Vec<Suggestion>,
    not_scored: Vec<Unscored>,
    errors: Vec<Value>,
    evaluations: usize,
    started: Instant,
    outcome: Option<Value>,
    is_cancelled: bool,
}

fn thousandths(value: f64) -> f64 {
    (value * 1000.0 + 0.5).floor() / 1000.0
}

fn wanted_places(params: &Value, all: &[(Place, u32, bool)]) -> Result<Vec<usize>> {
    let asked = params["sockets"].as_array().map_or(&[][..], Vec::as_slice);
    if asked.is_empty() {
        return Ok((0..all.len()).collect());
    }
    let (mut out, mut unknown) = (Vec::new(), Vec::new());
    for own in asked {
        let text = own.as_str().map_or_else(|| own.to_string(), str::to_string);
        let name = text.trim().to_ascii_lowercase();
        let is_named = |at: usize, (place, node, _): &(Place, u32, bool)| {
            let number = at + 1;
            name == place.slot.to_ascii_lowercase() || name == place.label.to_ascii_lowercase() || name == node.to_string() || name == number.to_string()
                || name == format!("#{number}") || name == format!("socket {number}") || name == format!("socket #{number}") || name == format!("jewel {node}")
        };
        match all.iter().enumerate().position(|(at, own)| is_named(at, own)) {
            Some(at) => out.push(at),
            None => unknown.push(text),
        }
    }
    if unknown.is_empty() {
        return Ok(out);
    }
    let known: Vec<String> = all.iter().map(|(own, _, _)| format!("{} ({})", own.label, own.slot)).collect();
    Err(failed(format!("unknown socket {}; allocated sockets: {}", unknown.join(", "), known.join(", "))))
}

impl JewelRun {
    fn new(session: &Session, params: &Value) -> Result<Self> {
        let started = Instant::now();
        let (engine, known) = (&session.engine, session.known());
        let data = engine.words().items(engine.game())?;
        let build = settled(engine, &known, &session.build);
        let bench = bench_of(engine, &known, &build)?;
        let before = measure(engine, &known, &build, false)?;
        let mut all = Vec::new();
        let mut rows = Vec::new();
        for slot in bench.slots.iter().filter(|slot| !slot.inactive) {
            let Some(node) = slot.node_id else { continue };
            let item = bench.items.get(&slot.item);
            let label = slot.label.clone().unwrap_or_else(|| slot.name.clone());
            let is_sinister = slot.socket.is_some_and(|own| own.sinister);
            rows.push(json!({
                "socket": label, "slot": slot.name, "nodeId": node, "item": item.map(|own| &own.name), "itemRarity": item.map(|own| &own.rarity), "sinister": is_sinister,
            }));
            let holds_cluster = item.is_some_and(|own| own.cluster.is_table());
            all.push((Place { slot: slot.name.clone(), label, current: item.map(|own| own.name.clone()), holds_cluster }, node, is_sinister));
        }
        let picked = wanted_places(params, &all)?;
        let mut all: Vec<Option<Place>> = all.into_iter().map(|(place, _, is_sinister)| Some(place).filter(|_| !is_sinister)).collect();
        let places: Vec<Place> = picked.into_iter().filter_map(|at| all[at].take()).collect();
        let preset = params["preset"].as_str().unwrap_or("balanced").to_string();
        let mut out = Self {
            goals: None,
            preset,
            range: number(&params["range"]).unwrap_or(USUAL_RANGE).clamp(0.0, 1.0),
            limit: number(&params["limit"]).unwrap_or(USUAL_LIMIT).max(0.0) as usize,
            rows,
            places,
            jewels: Vec::new(),
            fitting: Vec::new(),
            jobs: Vec::new(),
            tries: Vec::new(),
            tried: 0,
            finished: 0,
            filling: None,
            best: Vec::new(),
            swaps: Arc::new(engine.swaps_of(&build)),
            before,
            base_score: 0.0,
            dead_pools: Vec::new(),
            skipped: 0,
            suggestions: Vec::new(),
            not_scored: Vec::new(),
            errors: Vec::new(),
            evaluations: 0,
            started,
            outcome: None,
            is_cancelled: false,
        };
        if out.places.is_empty() {
            let why = if out.rows.is_empty() {
                "No jewel socket is allocated on the tree, so no jewel can be socketed; allocate a socket node first."
            } else {
                "Every allocated socket is a Sinister socket, which takes no unique jewel."
            };
            out.outcome = Some(json!({ "summary": why, "sockets": out.rows, "suggestions": [], "notScored": [], "errors": [], "evaluations": 0 }));
            return Ok(out);
        }
        let texts = params["names"].as_array().into_iter().flatten().map(|own| own.as_str().map_or_else(|| own.to_string(), str::to_string));
        let words: Vec<String> = texts.map(|own| own.to_ascii_lowercase()).collect();
        let listed = unique_jewels(data, &words);
        if listed.is_empty() {
            return Err(failed(format!("no unique jewel matches {}", words.join(", "))));
        }
        let asked = json!({ "preset": params["preset"], "resist": params["resist"], "chaos": params["chaos"] });
        let goals = goals(engine, &known, &asked, &build, &bench, &out.before)?;
        let needs = jewel_needs(engine, &known, &build, &bench, &out.before, &goals)?;
        out.base_score = goals.score(&out.before, &out.before);
        for item in listed {
            match UniqueJewel::new(data, item, out.range, &needs, &mut out.skipped) {
                Ok(jewel) => out.add(session, data, jewel),
                Err(why) => out.not_scored.push(why),
            }
        }
        out.best = out.jewels.iter().map(|_| None).collect();
        out.dead_pools = needs.dead_pools;
        out.goals = Some(goals);
        Ok(out)
    }

    fn add(&mut self, session: &Session, data: &ItemData, jewel: UniqueJewel) {
        let item = redux_core::parse_item_text(0, &jewel.item.settled_text(data), Default::default());
        let fitting: Vec<usize> = (0..self.places.len()).filter(|at| session.fits(&item, &self.places[*at].slot)).collect();
        if fitting.is_empty() {
            let mods = jewel.item.shown_lines(data).into_iter().map(str::to_string).collect();
            self.not_scored.push(Unscored { name: jewel.name, reason: "fits none of these sockets".into(), mods });
            return;
        }
        let places = if jewel.has_radius { fitting.len() } else { 1 };
        for &place in &fitting[..places] {
            let job = self.jobs.len();
            if jewel.options.is_empty() {
                self.tries.push((job, None));
            }
            self.tries.extend(jewel.options.iter().map(|own| (job, Some(*own))));
            self.jobs.push(Job { jewel: self.jewels.len(), place, singles: Vec::new() });
        }
        self.fitting.push(fitting);
        self.jewels.push(jewel);
    }

    fn state(&self) -> Value {
        let mut out = json!({
            "done": self.outcome.is_some() || self.is_cancelled,
            "progress": { "done": self.tried + self.finished, "total": self.tries.len() + self.jobs.len() },
        });
        if self.is_cancelled {
            out["cancelled"] = true.into();
        }
        out
    }

    /// The score of the build with each set of choices of a jewel in a socket.
    fn score_all(&self, session: &Session, swaps: &SwapBase, tries: &[(usize, usize, Vec<u32>)]) -> Result<Vec<Result<(f64, Measured)>>> {
        let (engine, known) = (&session.engine, session.known());
        let data = engine.words().items(engine.game())?;
        let goals = self.goals.as_ref().ok_or_else(|| failed("no jewel search is running"))?;
        let score = |(jewel, place, picks): &(usize, usize, Vec<u32>)| {
            let jewel = &self.jewels[*jewel];
            let item = if picks.is_empty() { None } else { Some(jewel.with(data, picks).ok_or_else(|| Error::InvalidData("the choices do not go together".into()))?) };
            let text = item.as_ref().unwrap_or(&jewel.item).settled_text(data);
            let build = engine.changed_from(swaps, ItemChange::Replace { slot: &self.places[*place].slot, item: Some(&text), edits: false })?;
            let after = measure(engine, &known, &build, false)?;
            Ok((goals.score(&after, &self.before) - self.base_score, after))
        };
        engine.with_calc_threads(|| tries.par_iter().map(score).collect())
    }

    fn row(&self, session: &Session, jewel: usize, picks: &[u32], score: f64, after: &Measured) -> Result<Map<String, Value>> {
        let data = session.engine.words().items(session.engine.game())?;
        let jewel = &self.jewels[jewel];
        let picked: Option<Item> = if picks.is_empty() { None } else { jewel.with(data, picks) };
        let item = picked.as_ref().unwrap_or(&jewel.item);
        let own = json!({
            "name": item.name,
            "item": item.title.as_ref().unwrap_or(&item.name),
            "base": item.base_name,
            "socket": "any",
            "slot": null,
            "replaces": null,
            "variants": jewel.option_names(picks),
            "mods": item.shown_lines(data),
            "delta": self.moved(after),
            "score": thousandths(score),
            "raw": item.raw,
        });
        Ok(if let Value::Object(own) = own { own } else { Map::new() })
    }

    fn moved(&self, after: &Measured) -> Map<String, Value> {
        self.before.delta(after).into_iter().filter(|(name, _)| !name.starts_with("Req")).collect()
    }

    fn refuse(&mut self, jewel: usize, why: &Error) {
        let name = &self.jewels[jewel].name;
        if !self.errors.iter().any(|own| own["name"] == **name) {
            self.errors.push(json!({ "name": name, "error": why.to_string() }));
        }
    }

    fn score_singles(&mut self, session: &Session) -> Result<()> {
        let to = (self.tried + PER_THREAD * session.engine.thread_count()?).min(self.tries.len());
        let tries = self.tries[self.tried..to].to_vec();
        let asked: Vec<_> = tries.iter().map(|&(job, option)| (self.jobs[job].jewel, self.jobs[job].place, option.into_iter().collect())).collect();
        let scored = self.score_all(session, &self.swaps, &asked)?;
        for ((job, option), own) in tries.into_iter().zip(scored) {
            self.evaluations += 1;
            match own {
                Ok((score, after)) => self.jobs[job].singles.push(Scored { option, score, after }),
                Err(why) => self.refuse(self.jobs[job].jewel, &why),
            }
        }
        self.tried = to;
        Ok(())
    }

    fn begin(&mut self, at: usize) -> Option<Filling> {
        let mut singles = std::mem::take(&mut self.jobs[at].singles);
        let jewel = &self.jewels[self.jobs[at].jewel];
        singles.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.option.cmp(&b.option)));
        let first = singles.iter().position(|own| own.option.is_none_or(|option| !jewel.is_required(option)))?;
        let Some(option) = singles[first].option else {
            let own = singles.swap_remove(first);
            return Some(Filling { chosen: Vec::new(), pool: Vec::new(), score: own.score, after: own.after, alternatives: Vec::new() });
        };
        let others = singles.iter().filter(|own| own.option.is_some_and(|other| other != option && jewel.is_same_kind(other, option)));
        let alternative = |own: &Scored| json!({ "variants": jewel.option_names(&own.option.into_iter().collect::<Vec<_>>()), "score": thousandths(own.score), "delta": self.moved(&own.after) });
        let alternatives = others.take(ALTERNATIVES).map(alternative).collect();
        let of_required = |own: &u32| jewel.is_required(*own);
        let options: Vec<u32> = singles.iter().filter_map(|own| own.option).collect();
        let (top, rest) = options.split_at(PARTNERS.min(options.len()));
        let pool = top.iter().chain(rest.iter().filter(|own| of_required(own))).copied().collect();
        let own = singles.swap_remove(first);
        Some(Filling { chosen: vec![option], pool, score: own.score, after: own.after, alternatives })
    }

    /// Adds the best further choice. False once the jewel is full or nothing helps.
    fn fill(&mut self, session: &Session, own: &mut Filling) -> Result<bool> {
        let (at, place) = (self.jobs[self.finished].jewel, self.jobs[self.finished].place);
        let jewel = &self.jewels[at];
        if own.chosen.is_empty() || own.chosen.len() >= jewel.places() {
            return Ok(false);
        }
        let (owes, takes_any) = (jewel.owes(&own.chosen), jewel.fills_every_place());
        let open = own.pool.iter().copied().filter(|option| jewel.allows(&own.chosen, *option) && (!owes || jewel.is_required(*option)));
        let data = session.engine.words().items(session.engine.game())?;
        let with = |option: u32| own.chosen.iter().copied().chain([option]).collect::<Vec<u32>>();
        let options: Vec<u32> = open.filter(|option| jewel.with(data, &with(*option)).is_some()).collect();
        let asked: Vec<_> = options.iter().map(|option| (at, place, with(*option))).collect();
        let mut best: Option<(u32, f64, Measured)> = None;
        for (option, scored) in options.into_iter().zip(self.score_all(session, &self.swaps, &asked)?) {
            self.evaluations += 1;
            let (score, after) = scored?;
            let counts = score > own.score + LEAST_GAIN || owes || takes_any;
            if counts && best.as_ref().is_none_or(|best| score > best.1) {
                best = Some((option, score, after));
            }
        }
        let Some((option, score, after)) = best else { return Ok(false) };
        own.chosen.push(option);
        own.score = score;
        own.after = after;
        Ok(true)
    }

    fn close(&mut self, session: &Session, own: &Filling) -> Result<()> {
        let job = &self.jobs[self.finished];
        let (at, place) = (job.jewel, &self.places[job.place]);
        let mut row = self.row(session, at, &own.chosen, own.score, &own.after)?;
        if !own.chosen.is_empty() {
            row.insert("alternatives".into(), own.alternatives.clone().into());
        }
        if self.jewels[at].has_radius {
            row.insert("socket".into(), place.label.clone().into());
            row.insert("slot".into(), place.slot.clone().into());
            row.insert("replaces".into(), json!(place.current));
            self.suggestions.push(Suggestion { score: own.score, row: row.into() });
        } else {
            self.best[at] = Some((Suggestion { score: own.score, row: row.into() }, own.chosen.clone()));
        }
        Ok(())
    }

    /// Copies of a jewel that more than one socket may hold. A cluster jewel stays, because its passives would be lost.
    fn stack(&mut self, session: &Session, at: usize, picks: &[u32]) -> Result<()> {
        let most = self.jewels[at].item.limit.unwrap_or(1.0) as usize;
        let open: Vec<usize> = self.fitting[at].iter().enumerate().filter(|(index, place)| *index == 0 || !self.places[**place].holds_cluster).map(|(_, place)| *place).collect();
        let engine = &session.engine;
        let data = engine.words().items(engine.game())?;
        let jewel = &self.jewels[at];
        let picked = if picks.is_empty() { None } else { jewel.with(data, picks) };
        let text = picked.as_ref().unwrap_or(&jewel.item).settled_text(data);
        let mut swaps = Arc::clone(&self.swaps);
        for copies in 2..=most.min(open.len()) {
            let slot = &self.places[open[copies - 1]].slot;
            let build = engine.changed_from(&swaps, ItemChange::Replace { slot, item: Some(&text), edits: false })?;
            swaps = Arc::new(engine.swaps_of(&build));
            self.evaluations += 1;
            let (score, after) = self.score_all(session, &swaps, &[(at, open[0], picks.to_vec())])?.swap_remove(0)?;
            let mut row = self.row(session, at, picks, score, &after)?;
            row.insert("copies".into(), copies.into());
            row.insert("socket".into(), format!("{copies} sockets").into());
            row.insert("note".into(), format!("{copies} copies, one per socket").into());
            self.suggestions.push(Suggestion { score, row: row.into() });
        }
        Ok(())
    }

    fn turn(&mut self, session: &Session) -> Result<()> {
        if self.tried < self.tries.len() {
            return self.score_singles(session);
        }
        if self.finished < self.jobs.len() {
            let filling = self.filling.take().or_else(|| self.begin(self.finished));
            let at = self.jobs[self.finished].jewel;
            if let Some(mut own) = filling {
                let more = match self.fill(session, &mut own) {
                    Ok(more) => more,
                    Err(why) => {
                        self.refuse(at, &why);
                        self.finished += 1;
                        return Ok(());
                    }
                };
                if more {
                    self.filling = Some(own);
                    return Ok(());
                }
                self.close(session, &own)?;
            }
            self.finished += 1;
            if let Some((own, picks)) = self.best[at].take() {
                self.suggestions.push(own);
                if let Err(why) = self.stack(session, at, &picks) {
                    self.refuse(at, &why);
                }
            }
            return Ok(());
        }
        self.finish();
        Ok(())
    }

    fn finish(&mut self) {
        let mut all = std::mem::take(&mut self.suggestions);
        all.sort_by(|a, b| b.score.total_cmp(&a.score));
        let gains = all.iter().filter(|own| own.score > 1e-6).count();
        let text = |own: &Value| own.as_str().unwrap_or_default().to_string();
        let describe = |own: &Suggestion| {
            let row = &own.row;
            let moved = ["Life", "TotalEHP", "CombinedDPS"].iter().filter_map(|name| Some(format!("{name} {:+}", (row["delta"][*name].as_f64()? + 0.5).floor() as i64)));
            let moved: Vec<String> = moved.collect();
            let variants: Vec<String> = row["variants"].as_array().into_iter().flatten().map(text).collect();
            let variants = if variants.is_empty() { String::new() } else { format!(" ({})", variants.join(", ")) };
            let copies = row["copies"].as_u64().map_or_else(String::new, |own| format!(" x{own}"));
            let place = if row["slot"].is_null() { String::new() } else { format!(" in {}", text(&row["socket"])) };
            let moved = if moved.is_empty() { String::new() } else { format!(": {}", moved.join(", ")) };
            format!("{}{variants}{copies}{place}{moved}", text(&row["item"]))
        };
        let best: Vec<String> = all.iter().take(3).filter(|own| own.score > 1e-6).map(describe).collect();
        let summary = if gains == 0 {
            format!("No unique jewel improves this build by PoB's numbers ({} options scored, {} not scored).", all.len(), self.not_scored.len())
        } else {
            format!("{gains} of {} jewel options improve the build. Best: {}. Nothing is equipped.", all.len(), best.join("; "))
        };
        let mut notes = Vec::new();
        if !self.dead_pools.is_empty() {
            notes.push(format!(
                "Lines about {} do nothing on this build (no such pool, or life fixed at 1 by Chaos Inoculation), so {} variants naming them were skipped, including \"while not on Low ...\" conditions.",
                self.dead_pools.join(" or "),
                self.skipped
            ));
        }
        let unscored: Vec<Value> = self.not_scored.iter().map(|own| json!({ "name": own.name, "reason": own.reason, "mods": own.mods })).collect();
        let base = |name: &str| self.before.get(name);
        self.outcome = Some(json!({
            "summary": summary,
            "notes": notes,
            "preset": self.preset,
            "range": self.range,
            "sockets": self.rows,
            "baseline": { "Life": base("Life"), "TotalEHP": base("TotalEHP"), "CombinedDPS": base("CombinedDPS"), "Armour": base("Armour") },
            "suggestions": all.into_iter().take(self.limit).map(|own| own.row).collect::<Vec<_>>(),
            "notScored": unscored,
            "errors": self.errors,
            "evaluations": self.evaluations,
            "ms": self.started.elapsed().as_secs_f64() * 1000.0,
        }));
    }
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.jewel_run = None;
    let run = JewelRun::new(session, params)?;
    let state = run.state();
    session.jewel_run = Some(run);
    Ok(state)
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.jewel_run.take().ok_or_else(|| failed("no jewel search is running"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let started = Instant::now();
    while run.outcome.is_none() && !run.is_cancelled && started.elapsed() < budget {
        run.turn(session)?;
    }
    let state = run.state();
    session.jewel_run = Some(run);
    Ok(state)
}

fn cancel(session: &mut Session, _: &Value) -> Result<Value> {
    if let Some(run) = session.jewel_run.as_mut().filter(|run| run.outcome.is_none()) {
        run.is_cancelled = true;
        run.jobs.clear();
        run.tries.clear();
    }
    Ok(json!({ "cancelled": true }))
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let outcome = session.jewel_run.as_ref().and_then(|run| run.outcome.clone());
    outcome.ok_or_else(|| failed("no jewel search result"))
}

fn suggest(session: &mut Session, params: &Value) -> Result<Value> {
    let mut state = start(session, params)?;
    while state["done"] != true {
        state = step(session, &json!({ "budgetMs": 1000 }))?;
    }
    let out = result(session, params);
    session.jewel_run = None;
    out
}
