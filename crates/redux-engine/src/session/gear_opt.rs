use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_calc::{ItemChange, SwapBase};
use redux_core::{Build, Error, Result};
use redux_items::bench::{base_name, Bench, Pick, PickedBase, Workpiece};
use redux_items::item::Item;
use serde_json::{json, Value};

use super::{failed, number, Method, Session};
use crate::reads::gear_goals::{bench_of, goals, measure, settled, GearGoals, Measured};
use crate::ReduxEngine;

pub(super) const METHODS: &[(&str, Method)] =
    &[("optimise_gear", optimise), ("gear_opt_start", start), ("gear_opt_step", step), ("gear_opt_cancel", cancel), ("gear_opt_result", result)];

const SLOTS: [&str; 11] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Belt", "Amulet", "Ring 1", "Ring 2", "Ring 3"];
const SUMMED_UP: [&str; 4] = ["Life", "TotalEHP", "CombinedDPS", "Armour"];
const USUAL_BUDGET: f64 = 150.0;
const PER_THREAD: usize = 2;
const UNIQUE_KEPT: &str = "unique kept";

/// The best affix of a round, with what the build then has.
struct Winner {
    pick: Pick,
    /// The score with the bonus for a wanted modifier.
    picked: f64,
    score: f64,
}

/// One item that is filled affix by affix.
struct SlotRun {
    slot: String,
    title: String,
    base: PickedBase,
    current: Option<Item>,
    piece: Workpiece,
    met: BTreeSet<usize>,
    score: f64,
    round: usize,
    picks: Vec<Pick>,
    next: usize,
    best: Option<Winner>,
    scored: usize,
}

enum Turn {
    Going,
    Proposed,
    Skipped(String),
}

pub(super) struct GearRun {
    goals: GearGoals,
    item_level: f64,
    range: f64,
    prefix: String,
    preset: Value,
    with_score: bool,
    slots: Vec<String>,
    at: usize,
    bench: Bench,
    swaps: Arc<SwapBase>,
    before: Measured,
    now: Measured,
    working: Option<SlotRun>,
    proposals: Vec<Value>,
    skipped: Vec<(String, String)>,
    matched: BTreeSet<String>,
    note: String,
    started: Instant,
    outcome: Option<Value>,
    is_cancelled: bool,
}

fn with_item(engine: &ReduxEngine, swaps: &SwapBase, slot: &str, item: &str) -> Result<Build> {
    engine.changed_from(swaps, ItemChange::Replace { slot, item: Some(item), edits: false })
}

fn flat(slots: &[(String, String)]) -> String {
    slots.iter().map(|(slot, reason)| format!("{slot} ({reason})")).collect::<Vec<_>>().join(", ")
}

impl GearRun {
    fn new(session: &Session, params: &Value) -> Result<Self> {
        let (engine, known) = (&session.engine, session.known());
        let build = settled(engine, &known, &session.build);
        let bench = bench_of(engine, &known, &build)?;
        let before = measure(engine, &known, &build, true)?;
        let goals = goals(engine, &known, params, &build, &bench, &before)?;
        let level = f64::from(build.level);
        let top = if engine.game() == redux_core::Game::Poe2 { 82.0 } else { 86.0 };
        let mut skipped = Vec::new();
        let asked: Vec<&Value> = params["slots"].as_array().into_iter().flatten().collect();
        let slots = if asked.is_empty() {
            let wearer = goals.wearer("", &before);
            let is_used = |name: &str| {
                let Some(slot) = bench.slots.iter().find(|slot| slot.name == name).filter(|slot| slot.is_available()) else { return false };
                wearer.leaves(name).is_none() && (slot.item != 0 || name != "Weapon 2" || goals.wants_off_hand)
            };
            SLOTS.into_iter().filter(|name| is_used(name)).map(str::to_string).collect()
        } else {
            let mut slots = Vec::new();
            for own in asked {
                let name = own.as_str().map_or_else(|| own.to_string(), str::to_string);
                match bench.slot_named(&name) {
                    Ok(slot) => slots.push(slot),
                    Err(_) => skipped.push((name, "not a gear slot".to_string())),
                }
            }
            slots
        };
        let preset = params["preset"].as_str().unwrap_or(if params["weights"].is_object() { "custom" } else { "balanced" });
        Ok(Self {
            item_level: number(&params["itemLevel"]).unwrap_or(level.min(top)),
            range: number(&params["range"]).unwrap_or(1.0).clamp(0.0, 1.0),
            prefix: params["titlePrefix"].as_str().unwrap_or("Optimized").to_string(),
            preset: preset.into(),
            with_score: params["withScore"] == true,
            swaps: Arc::new(engine.swaps_of(&build)),
            now: before.clone(),
            goals,
            slots,
            at: 0,
            bench,
            before,
            working: None,
            proposals: Vec::new(),
            skipped,
            matched: BTreeSet::new(),
            note: "starting".into(),
            started: Instant::now(),
            outcome: None,
            is_cancelled: false,
        })
    }

    fn state(&self) -> Value {
        let slot = self.working.as_ref().map(|own| own.slot.as_str());
        let mut out = json!({
            "done": self.outcome.is_some() || self.is_cancelled,
            "progress": { "done": self.at, "total": self.slots.len(), "slot": slot, "note": self.note },
        });
        if self.is_cancelled {
            out["cancelled"] = true.into();
        }
        out
    }

    fn full(&self) -> bool {
        self.goals.dps_stat == "FullDPS"
    }

    fn picked_base(&self, session: &Session, slot: &str, current: Option<&Item>) -> std::result::Result<PickedBase, String> {
        let data = session.engine.words().items(session.engine.game()).map_err(|e| e.to_string())?;
        let main_hand = self.bench.item_in("Weapon 1");
        let fresh = || self.goals.wearer(slot, &self.now).base_for(data, slot, main_hand);
        let wanted = &self.goals.bases[slot];
        if !wanted.is_null() {
            let worn = current.and_then(|item| item.base.as_deref()).map_or(slot, |base| base.kind.as_str());
            let kind = wanted["type"].as_str().unwrap_or(worn);
            let name = wanted["name"].as_str().or(wanted.as_str()).unwrap_or_default();
            return self.bench.base_named(data, kind, name);
        }
        let Some(current) = current else { return fresh() };
        if current.is_unique() && !self.goals.replaces_uniques {
            return Err(UNIQUE_KEPT.into());
        }
        match self.bench.base_of(data, current) {
            Err(_) if self.goals.replaces_uniques => fresh(),
            Err(e) => Err(format!("base not found: {e}")),
            own => own,
        }
    }

    fn begin(&mut self, session: &Session, slot: &str) -> Result<std::result::Result<SlotRun, String>> {
        let data = session.engine.words().items(session.engine.game())?;
        if !self.bench.slots.iter().any(|own| own.name == slot && own.is_available()) {
            return Ok(Err("no such slot".into()));
        }
        if let Some(why) = self.goals.wearer(slot, &self.now).leaves(slot) {
            return Ok(Err(why.into()));
        }
        let current = self.bench.item_in(slot).cloned();
        let base = match self.picked_base(session, slot, current.as_ref()) {
            Ok(base) => base,
            Err(why) => return Ok(Err(why)),
        };
        let title = format!("{} {slot}", self.prefix);
        let Some(mut piece) = Workpiece::new(data, &base, &title, self.item_level, self.range, current.as_ref()).map_err(Error::InvalidData)? else {
            return Ok(Err("base takes no affixes".into()));
        };
        piece.retain(self.goals.tries(slot, &self.before, &mut self.matched));
        let mut met = BTreeSet::new();
        if let Some(pick) = piece.find_prefix("MovementVelocity").filter(|_| slot == "Boots" && self.goals.move_speed > 0.0) {
            met.extend(self.goals.met_by(piece.family(pick)));
            piece.take(data, pick);
        }
        let mut out = SlotRun { slot: slot.into(), title, base, current, piece, met, score: 0.0, round: 0, picks: Vec::new(), next: 0, best: None, scored: 0 };
        out.score = match self.score_of(session, &out, &[None])?.swap_remove(0) {
            Ok(score) => score,
            Err(why) => return Ok(Err(why)),
        };
        out.picks = out.piece.next(data);
        Ok(Ok(out))
    }

    /// The score of the build with each affix added, or why it cannot wear the item.
    fn score_of(&self, session: &Session, own: &SlotRun, picks: &[Option<Pick>]) -> Result<Vec<std::result::Result<f64, String>>> {
        let (engine, known) = (&session.engine, session.known());
        let data = engine.words().items(engine.game())?;
        engine.with_calc_threads(|| {
            let score = |pick: &Option<Pick>| {
                let item = own.piece.with(data, *pick).text(data);
                let build = with_item(engine, &self.swaps, &own.slot, &item).map_err(|e| e.to_string())?;
                let measured = measure(engine, &known, &build, self.full()).map_err(|e| e.to_string())?;
                Ok(self.goals.score(&measured, &self.before))
            };
            picks.par_iter().map(score).collect()
        })
    }

    fn try_affixes(&mut self, session: &Session, own: &mut SlotRun) -> Result<Turn> {
        let engine = &session.engine;
        let data = engine.words().items(engine.game())?;
        if own.next < own.picks.len() && own.round < own.piece.places() {
            let to = (own.next + PER_THREAD * engine.thread_count()?).min(own.picks.len());
            let picks: Vec<Option<Pick>> = own.picks[own.next..to].iter().copied().map(Some).collect();
            for (pick, score) in picks.iter().flatten().zip(self.score_of(session, own, &picks)?) {
                own.scored += 1;
                let Ok(score) = score else { continue };
                let picked = score + self.goals.bonus(own.piece.family(*pick), &own.met);
                if self.goals.beats(picked, own.best.as_ref().map_or(own.score, |best| best.picked)) {
                    own.best = Some(Winner { pick: *pick, picked, score });
                }
            }
            own.next = to;
            self.note = format!("{}: affix {} of {}, {} candidates scored", own.slot, own.round + 1, own.piece.places(), own.scored);
            return Ok(Turn::Going);
        }
        if let Some(best) = own.best.take() {
            own.met.extend(self.goals.met_by(own.piece.family(best.pick)));
            own.piece.take(data, best.pick);
            own.score = best.score;
            own.round += 1;
            own.picks = own.piece.next(data);
            own.next = 0;
            return Ok(Turn::Going);
        }
        self.propose(session, own)
    }

    fn propose(&mut self, session: &Session, own: &SlotRun) -> Result<Turn> {
        let (engine, known) = (&session.engine, session.known());
        let data = engine.words().items(engine.game())?;
        if own.piece.is_empty() {
            return Ok(Turn::Skipped("no affix improved the build".into()));
        }
        let worn: Vec<String> = own.current.iter().flat_map(|item| &item.explicit_lines).map(|line| line.line.clone()).collect();
        let gain = self.goals.preferred_gain(&own.met, &worn);
        if own.current.is_some() && !self.goals.beats(own.score + gain, self.goals.score(&self.now, &self.before)) {
            return Ok(Turn::Skipped("the current item scores higher".into()));
        }
        let item = own.piece.with(data, None);
        let build = with_item(engine, &self.swaps, &own.slot, &item.text(data))?;
        let after = measure(engine, &known, &build, true)?;
        if !self.goals.beats(self.goals.score(&after, &self.before) + gain, self.goals.score(&self.now, &self.before)) {
            return Ok(Turn::Skipped("the current item scores higher once the new one is equipped".into()));
        }
        let mut out = own.piece.describe(&item);
        out["slot"] = own.slot.clone().into();
        out["base"] = base_name(data, &own.base).into();
        out["type"] = own.base.kind.clone().into();
        out["title"] = own.title.clone().into();
        out["replaces"] = json!(own.current.as_ref().map(|item| item.name.clone()));
        out["baseReason"] = json!(own.base.why);
        out["evaluations"] = own.scored.into();
        out["delta"] = self.now.delta(&after).into();
        out["output"] = after.shown();
        self.proposals.push(out);
        self.bench = bench_of(engine, &known, &build)?;
        self.swaps = Arc::new(engine.swaps_of(&build));
        self.now = after;
        Ok(Turn::Proposed)
    }

    fn turn(&mut self, session: &Session) -> Result<()> {
        let Some(mut own) = self.working.take() else {
            let Some(slot) = self.slots.get(self.at).cloned() else {
                self.finish();
                return Ok(());
            };
            self.note.clone_from(&slot);
            match self.begin(session, &slot)? {
                Ok(own) => self.working = Some(own),
                Err(why) => {
                    self.skipped.push((slot, why));
                    self.at += 1;
                }
            }
            return Ok(());
        };
        match self.try_affixes(session, &mut own)? {
            Turn::Going => self.working = Some(own),
            Turn::Proposed => self.at += 1,
            Turn::Skipped(why) => {
                self.skipped.push((own.slot, why));
                self.at += 1;
            }
        }
        Ok(())
    }

    fn finish(&mut self) {
        let delta = self.before.delta(&self.now);
        let moved = SUMMED_UP.iter().filter_map(|name| Some(format!("{name} {:+}", (delta.get(*name)?.as_f64()? + 0.5).floor() as i64)));
        let moved: Vec<String> = moved.collect();
        let summary = if self.proposals.is_empty() {
            format!("No items proposed. Skipped: {}", flat(&self.skipped))
        } else {
            let (count, more) = (self.proposals.len(), if self.proposals.len() == 1 { "" } else { "s" });
            let moved = if moved.is_empty() { "no change".to_string() } else { moved.join(", ") };
            let skipped = if self.skipped.is_empty() { String::new() } else { format!(" Skipped: {}", flat(&self.skipped)) };
            format!("{count} item{more} proposed, not equipped yet: {moved}.{skipped}")
        };
        let goals = &self.goals;
        let unmatched: Vec<&String> = goals.wanted.iter().chain(&goals.blocked).filter(|own| !self.matched.contains(*own)).collect();
        let skipped: Vec<Value> = self.skipped.iter().map(|(slot, reason)| json!({ "slot": slot, "reason": reason })).collect();
        let mut out = json!({
            "summary": summary,
            "preset": self.preset,
            "dpsStat": goals.dps_stat,
            "weights": goals.worth.shown(),
            "itemLevel": self.item_level,
            "range": self.range,
            "slots": self.slots,
            "before": self.before.shown(),
            "after": self.now.shown(),
            "delta": delta,
            "proposals": std::mem::take(&mut self.proposals),
            "skipped": skipped,
            "unmatchedMods": unmatched,
            "ms": self.started.elapsed().as_secs_f64() * 1000.0,
        });
        if self.with_score {
            out["score"] = json!(goals.score(&self.now, &self.before));
        }
        self.note = "done".into();
        self.outcome = Some(out);
    }
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.gear_run = None;
    let run = GearRun::new(session, params)?;
    let mut state = run.state();
    state["done"] = false.into();
    session.gear_run = Some(run);
    Ok(state)
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.gear_run.take().ok_or_else(|| failed("no gear optimization is running"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let started = Instant::now();
    while run.outcome.is_none() && !run.is_cancelled && started.elapsed() < budget {
        run.turn(session)?;
    }
    let state = run.state();
    session.gear_run = Some(run);
    Ok(state)
}

fn cancel(session: &mut Session, _: &Value) -> Result<Value> {
    if let Some(run) = session.gear_run.as_mut().filter(|run| run.outcome.is_none()) {
        run.is_cancelled = true;
        run.working = None;
    }
    Ok(json!({ "cancelled": true }))
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let outcome = session.gear_run.as_ref().and_then(|run| run.outcome.clone());
    outcome.ok_or_else(|| failed("no gear optimization result"))
}

fn optimise(session: &mut Session, params: &Value) -> Result<Value> {
    let mut state = start(session, params)?;
    while state["done"] != true {
        state = step(session, &json!({ "budgetMs": 1000 }))?;
    }
    result(session, params)
}
