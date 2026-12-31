use std::sync::Arc;
use std::time::{Duration, Instant};

use redux_core::Result;
use serde_json::{json, Value};

use super::{failed, number, Method, Session};
use crate::bridge::power::{score, Phase, Request};
use crate::reads::power::{plan, report, Plan};

pub(super) const METHODS: &[(&str, Method)] =
    &[("tree_power", tree_power), ("tree_power_start", start), ("tree_power_step", step), ("tree_power_result", result)];

const USUAL_BUDGET: f64 = 150.0;
const MOST_AT_ONCE: usize = 512;

/// Passives that are scored a few at a time, so that the caller can stop in between.
pub(super) struct PowerRun {
    plan: Arc<Plan>,
    next: usize,
    at_once: usize,
    scores: Vec<Value>,
    started: Instant,
}

impl PowerRun {
    fn is_done(&self) -> bool {
        self.next >= self.plan.ids.len()
    }

    fn state(&self) -> Value {
        json!({ "done": self.is_done(), "progress": if self.is_done() { 100 } else { self.next * 100 / self.plan.ids.len() } })
    }

    /// Passives that calculate the same stay together.
    fn end(&self) -> usize {
        let mut end = (self.next + self.at_once).min(self.plan.ids.len());
        while self.plan.same_as_last.get(end) == Some(&true) {
            end += 1;
        }
        end
    }

    fn step(&mut self, engine: &crate::ReduxEngine, budget: Duration) -> Result<()> {
        let started = Instant::now();
        while !self.is_done() && started.elapsed() < budget {
            let (from, to) = (self.next, self.end());
            let plan = &self.plan;
            let request = Request {
                ids: &plan.ids[from..to],
                distances: &plan.distances[from..to],
                paths: &plan.paths[from..to],
                same_as_last: &plan.same_as_last[from..to],
                phase: Phase::Both,
                effects: true,
            };
            let turn = Instant::now();
            let rows = score(engine, (&plan.build, Some(plan.generation)), engine.scored_changes(), &plan.goal, &request, &[])?;
            self.scores.extend(rows);
            self.next = to;
            let fits = budget.as_secs_f64() / 4.0 / turn.elapsed().as_secs_f64().max(1e-6);
            self.at_once = ((self.at_once as f64 * fits.clamp(0.5, 2.0)) as usize).clamp(1, MOST_AT_ONCE);
        }
        Ok(())
    }
}

impl Session {
    fn power_run(&mut self) -> Result<PowerRun> {
        self.power.take().ok_or_else(|| failed("no node power run; call tree_power_start first"))
    }
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.power = None;
    let plan = plan(&session.engine, &session.known(), params)?;
    let run = PowerRun { plan, next: 0, at_once: 8, scores: Vec::new(), started: Instant::now() };
    let state = run.state();
    session.power = Some(run);
    Ok(state)
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let budget = number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).max(0.0);
    let mut run = session.power_run()?;
    run.step(&session.engine, Duration::from_secs_f64(budget.min(600_000.0) / 1000.0))?;
    let state = run.state();
    session.power = Some(run);
    Ok(state)
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let run = session.power_run()?;
    let out = report(&session.engine, &run.plan, &run.scores, run.started.elapsed().as_secs_f64() * 1000.0);
    session.power = Some(run);
    out
}

fn tree_power(session: &mut Session, params: &Value) -> Result<Value> {
    let mut state = start(session, params)?;
    while state["done"] != true {
        state = step(session, &json!({ "budgetMs": 1000 }))?;
    }
    result(session, params)
}
