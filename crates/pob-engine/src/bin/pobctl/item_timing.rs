use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Instant;

use pob_engine::hybrid::Hybrid;
use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use serde_json::{json, Value};

use crate::edit_timing::{apply, edits, median, medians, ms, sized_stages, Times};

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: usize,
    pub rounds: usize,
    pub items: usize,
}

struct Timer<'a> {
    engine: &'a EngineHandle,
    native: &'a Hybrid,
    asked: RefCell<Vec<(String, f64)>>,
}

impl Timer<'_> {
    fn ask(&self, method: &str, params: &Value) -> Result<Value, Error> {
        let t = Instant::now();
        let answer = self.engine.call(method, params.clone()).map(|r| r.result);
        self.asked.borrow_mut().push((method.to_string(), ms(t)));
        answer
    }

    fn pob_alone(&self, name: &str, method: &str, params: &Value, times: &mut Times) -> bool {
        self.native.finish_calculation(|m, p| self.ask(m, p));
        let t = Instant::now();
        let answered = self.engine.call(method, params.clone()).is_ok();
        if answered {
            times.entry(format!("{name}: 1 PoB alone")).or_default().push(ms(t));
        }
        answered
    }

    fn switched_on(&self, name: &str, method: &str, params: &Value, times: &mut Times) -> Result<(), Error> {
        self.asked.borrow_mut().clear();
        let t = Instant::now();
        self.native.call(method, params, |m, p| self.ask(m, p))?;
        let whole = ms(t);
        times.entry(format!("{name}: 2 switch on")).or_default().push(whole);
        let mut in_pob = 0.0;
        for (method, time) in self.asked.borrow().iter() {
            in_pob += time;
            times.entry(format!("{name}: 2a PoB {method}")).or_default().push(*time);
        }
        times.entry(format!("{name}: 2b native part")).or_default().push(whole - in_pob);
        Ok(())
    }

    fn build(&self, cases: &[(&'static str, &'static str, Value)], rounds: usize, times: &mut Times) -> Result<(), Error> {
        self.engine.call("idle_step", json!({ "hold": true }))?;
        self.native.call("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
        for round in 0..=rounds {
            let mut skipped = Times::new();
            let times = if round == 0 { &mut skipped } else { &mut *times };
            for (name, method, params) in cases {
                if self.pob_alone(name, method, params, times) {
                    self.switched_on(name, method, params, times)?;
                }
            }
            let found = edits(self.engine)?;
            let (Some(level), Some((_, _, item))) = (found.iter().find(|e| e["name"] == "level"), cases.first()) else { continue };
            apply(self.engine, &level["there"])?;
            self.engine.call("get_sidebar", Value::Null)?;
            self.pob_alone("first tooltip after an edit", "item_tooltip", item, times);
            self.native.call(level["back"][0].as_str().unwrap_or_default(), &level["back"][1], |m, p| self.ask(m, p))?;
            self.native.call("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
            self.switched_on("first tooltip after an edit", "item_tooltip", item, times)?;
        }
        Ok(())
    }
}

/// Evenly spaced picks, so a few items stand for every kind of slot.
fn some<T: Clone>(all: Vec<T>, count: usize) -> Vec<T> {
    let step = (all.len() / count.max(1)).max(1);
    all.into_iter().step_by(step).take(count).collect()
}

fn cases(stage: &Value, all: &[Value], corpus_dir: &Path, count: usize) -> Vec<(&'static str, &'static str, Value)> {
    let ask = |(slot, raw): &(String, String)| json!({ "raw": raw, "text": raw, "slot": slot, "slotName": slot, "statDifferences": true });
    let worn = some(crate::stage_items(stage, corpus_dir).unwrap_or_default(), count);
    let next = some(crate::next_items(stage, all, corpus_dir), count);
    let tooltips = worn.iter().chain(&next).map(|item| ("item_tooltip", "item_tooltip", ask(item)));
    let previews = next.iter().map(|item| ("preview_item", "preview_item", ask(item)));
    tooltips.chain(previews).chain([("item_outputs", "item_outputs", Value::Null)]).collect()
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let index = crate::read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index)?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let all = index["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let stages = sized_stages(&index, &corpus_dir, &o.ids, o.limit);
    let engine = EngineHandle::spawn(cfg.clone());
    engine.wait_ready()?;
    let is_poe2 = engine.call("build_rev", Value::Null)?.result["game"] == "poe2";
    let native = Hybrid::start(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root);
    if !native.wait_ready() {
        return Err(Error::Other("the native engine did not start".into()));
    }
    let timer = Timer { engine: &engine, native: &native, asked: RefCell::default() };
    let (mut medians_of, mut builds, mut errors) = (Times::new(), Vec::new(), Vec::new());
    for (size, stage) in &stages {
        let mut times = Times::new();
        let cases = cases(stage, all, &corpus_dir, o.items);
        if let Err(e) = crate::load_stage(&engine, stage, &corpus_dir).and_then(|()| timer.build(&cases, o.rounds, &mut times)) {
            errors.push(json!({ "id": stage["id"], "error": e.to_string() }));
            continue;
        }
        builds.push(json!({ "id": stage["id"], "xmlKb": size / 1024, "medianMs": medians(&times) }));
        for (step, values) in times {
            medians_of.entry(step).or_default().push(median(&values));
        }
    }
    Ok(json!({ "builds": builds, "medianMs": medians(&medians_of), "errors": errors }))
}
