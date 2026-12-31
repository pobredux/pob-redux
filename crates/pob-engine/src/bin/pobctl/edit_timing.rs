use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use pob_engine::hybrid::Hybrid;
use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

const EDITS_LUA: &str = include_str!("edits.lua");

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: usize,
    pub rounds: usize,
}

pub type Times = BTreeMap<String, Vec<f64>>;

pub fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

pub fn median(values: &[f64]) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).map_or(0.0, |ms| (ms * 100.0).round() / 100.0)
}

pub fn medians(times: &Times) -> Value {
    times.iter().map(|(step, values)| (step.clone(), json!(median(values)))).collect::<serde_json::Map<_, _>>().into()
}

/// The largest build, the smallest, and the rest at even steps between.
fn spread(mut stages: Vec<(u64, Value)>, limit: usize) -> Vec<(u64, Value)> {
    stages.sort_by_key(|(size, _)| *size);
    let last = stages.len().saturating_sub(1);
    let count = limit.clamp(1, stages.len().max(1));
    (0..count).filter_map(|n| stages.get(if count == 1 { last / 2 } else { n * last / (count - 1) }).cloned()).collect()
}

/// Core builds, or the named ones, with their file sizes.
pub fn sized_stages(index: &Value, corpus_dir: &Path, ids: &[String], limit: usize) -> Vec<(u64, Value)> {
    let sized = crate::corpus_selection(index, None)
        .into_iter()
        .filter(|s| s["core"] == true || !ids.is_empty())
        .filter(|s| ids.is_empty() || ids.iter().any(|want| s["id"].as_str().is_some_and(|id| id.starts_with(want.as_str()))))
        .filter_map(|s| Some((std::fs::metadata(corpus_dir.join(s["xml"].as_str()?)).ok()?.len(), s)))
        .collect();
    spread(sized, limit)
}

pub fn edits(engine: &EngineHandle) -> Result<Vec<Value>, Error> {
    let found = engine.eval(&format!("return (function()\n{EDITS_LUA}\nend)()"))?;
    Ok(found.as_array().cloned().unwrap_or_default())
}

pub fn apply(engine: &EngineHandle, call: &Value) -> Result<Value, Error> {
    engine.call(call[0].as_str().unwrap_or_default(), call[1].clone()).map(|r| r.result)
}

/// The native work with nothing kept from the build before.
fn native_steps(engine: &ReduxEngine, xml: &str, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
    let failed = |e: redux_core::Error| Error::Other(e.to_string());
    let mut t = Instant::now();
    let mut done = |step: &str| {
        row.push((format!("2{step}"), ms(t)));
        t = Instant::now();
    };
    let build = redux_core::parse_build_xml(xml).map_err(failed)?;
    done("b nothing put off: native parse");
    engine.set_build(build).map_err(failed)?;
    engine.with_base(|_| ()).map_err(failed)?;
    done("c nothing put off: native compile and calculate");
    engine.numbers().map_err(failed)?;
    done("d nothing put off: native Full DPS");
    engine.outputs().map_err(failed)?;
    done("e nothing put off: native record and derive");
    Ok(())
}

struct Timer<'a> {
    engine: &'a EngineHandle,
    native: &'a Hybrid,
    fresh: Arc<ReduxEngine>,
    asked: RefCell<Vec<(String, f64)>>,
    session: RefCell<Session>,
}

impl Timer<'_> {
    fn ask(&self, method: &str, params: &Value) -> Result<Value, Error> {
        let t = Instant::now();
        let answer = self.engine.call(method, params.clone()).map(|r| r.result);
        self.asked.borrow_mut().push((method.to_string(), ms(t)));
        answer
    }

    fn pob_alone(&self, edit: &Value, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
        let start = Instant::now();
        apply(self.engine, edit)?;
        row.push(("1a PoB alone: edit".into(), ms(start)));
        let t = Instant::now();
        self.engine.call("get_sidebar", Value::Null)?;
        row.push(("1b PoB alone: sidebar".into(), ms(t)));
        row.push(("1 PoB alone: edit and sidebar".into(), ms(start)));
        Ok(())
    }

    /// Native beside a PoB that puts nothing off and saves everything.
    fn nothing_put_off(&self, edit: &Value, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
        let start = Instant::now();
        apply(self.engine, edit)?;
        self.engine.call("get_sidebar", Value::Null)?;
        self.engine.call("build_rev", Value::Null)?;
        let t = Instant::now();
        let saved = self.engine.call("save_build_xml", json!({ "native": true }))?.result;
        row.push(("2a nothing put off: save".into(), ms(t)));
        native_steps(&self.fresh, saved["xml"].as_str().unwrap_or_default(), row)?;
        row.push(("2 nothing put off: edit and sidebar".into(), ms(start)));
        Ok(())
    }

    fn put_off(&self, edit: &Value, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
        self.asked.borrow_mut().clear();
        let start = Instant::now();
        self.native.call(edit[0].as_str().unwrap_or_default(), &edit[1], |m, p| self.ask(m, p))?;
        let t = Instant::now();
        self.native.call_strict("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
        let sidebar = ms(t);
        row.push(("3 put off: edit and sidebar".into(), ms(start)));
        let mut waited = 0.0;
        for (method, time) in self.asked.borrow().iter() {
            if method != "edit_sidebar_first" {
                waited += time;
            }
            row.push((format!("3a put off: PoB {method}"), *time));
        }
        row.push(("3b put off: native part".into(), sidebar - waited));
        let t = Instant::now();
        self.native.finish_calculation(|m, p| self.ask(m, p));
        row.push(("3c put off: finished when idle".into(), ms(t)));
        Ok(())
    }

    fn pob_sidebar(&self, edit: &Value, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
        let start = Instant::now();
        self.native.call(edit[0].as_str().unwrap_or_default(), &edit[1], |m, p| self.ask(m, p))?;
        self.native.call("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
        row.push(("4 put off, PoB's sidebar: edit and sidebar".into(), ms(start)));
        self.native.finish_calculation(|m, p| self.ask(m, p));
        Ok(())
    }

    fn session(&self, edit: &Value, row: &mut Vec<(String, f64)>) -> Result<(), Error> {
        let failed = |e: redux_core::Error| Error::Other(e.to_string());
        let mut session = self.session.borrow_mut();
        let start = Instant::now();
        session.call(edit[0].as_str().unwrap_or_default(), &edit[1]).map_err(failed)?;
        row.push(("5a session without PoB: edit".into(), ms(start)));
        session.engine().numbers().map_err(failed)?;
        session.engine().outputs().map_err(failed)?;
        row.push(("5 session without PoB: edit and sidebar".into(), ms(start)));
        Ok(())
    }

    fn build(&self, rounds: usize, times: &mut Times, totals: &mut Times) -> Result<(), Error> {
        self.engine.call("idle_step", json!({ "hold": true }))?;
        let saved = self.engine.call("save_build_xml", json!({ "native": true }))?.result;
        self.session.borrow_mut().call("load_build_xml", &saved).map_err(|e| Error::Other(e.to_string()))?;
        for round in 0..=rounds {
            for edit in &edits(self.engine)? {
                let name = edit["name"].as_str().unwrap_or_default();
                if !["node", "level", "item", "gem", "config"].contains(&name) {
                    continue;
                }
                for way in 0..5 {
                    for step in ["there", "back"] {
                        let mut row = Vec::new();
                        match (way + round) % 5 {
                            0 => self.pob_alone(&edit[step], &mut row)?,
                            1 => self.nothing_put_off(&edit[step], &mut row)?,
                            2 => self.pob_sidebar(&edit[step], &mut row)?,
                            3 => self.put_off(&edit[step], &mut row)?,
                            _ => self.session(&edit[step], &mut row)?,
                        }
                        if round == 0 {
                            continue;
                        }
                        for (step, time) in row {
                            if !step[1..].starts_with(|c: char| c.is_ascii_lowercase()) {
                                totals.entry(format!("{name}, {step}")).or_default().push(time);
                            }
                            times.entry(step).or_default().push(time);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let index = crate::read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index)?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let stages = sized_stages(&index, &corpus_dir, &o.ids, o.limit);
    let engine = EngineHandle::spawn(cfg.clone());
    engine.wait_ready()?;
    let is_poe2 = engine.call("build_rev", Value::Null)?.result["game"] == "poe2";
    let native = Hybrid::start(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root);
    if !native.wait_ready() {
        return Err(Error::Other("the native engine did not start".into()));
    }
    let fresh = native.engine().ok_or_else(|| Error::Other("the native engine is not ready".into()))?;
    let own = ReduxEngine::boot_from_pob_root(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root).and_then(Session::new).map_err(|e| Error::Other(e.to_string()))?;
    let timer = Timer { engine: &engine, native: &native, fresh, asked: RefCell::default(), session: RefCell::new(own) };
    let (mut all, mut by_edit) = (Times::new(), Times::new());
    let mut builds = Vec::new();
    let mut errors = Vec::new();
    for (size, stage) in &stages {
        let mut times = Times::new();
        let timed = crate::load_stage(&engine, stage, &corpus_dir).and_then(|()| timer.build(o.rounds, &mut times, &mut by_edit));
        if let Err(e) = timed {
            errors.push(json!({ "id": stage["id"], "error": e.to_string() }));
            continue;
        }
        builds.push(json!({ "id": stage["id"], "xmlKb": size / 1024, "medianMs": medians(&times) }));
        for (step, values) in times {
            all.entry(step).or_default().push(median(&values));
        }
    }
    Ok(json!({ "builds": builds, "medianMs": medians(&all), "byEdit": medians(&by_edit), "errors": errors }))
}
