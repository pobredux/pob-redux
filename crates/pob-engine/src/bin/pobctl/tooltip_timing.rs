use std::path::PathBuf;
use std::time::{Duration, Instant};

use pob_engine::{EngineConfig, EngineHandle, Error};
use serde_json::{json, Value};

use crate::edit_timing::{apply, edits, median, medians, ms, sized_stages, Times};

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: usize,
    pub rounds: usize,
}

const DELAYS: [u64; 4] = [0, 100, 300, 1000];

/// What the app asks for after each edit.
const READS: [&str; 5] = ["get_build", "get_sidebar", "get_tree_state", "get_skills", "list_specs"];

fn settle(engine: &EngineHandle) -> Result<(), Error> {
    for method in READS {
        engine.call(method, Value::Null)?;
    }
    std::thread::sleep(Duration::from_millis(1200));
    engine.call("ping", Value::Null).map(|_| ())
}

fn timed(engine: &EngineHandle, name: &str, edit: &Value, delay: u64, item: &Value, times: &mut Times) -> Result<Value, Error> {
    let start = Instant::now();
    apply(engine, edit)?;
    for method in READS {
        engine.call(method, Value::Null)?;
    }
    let edited = ms(start);
    std::thread::sleep(Duration::from_millis(delay));
    let asked = Instant::now();
    let answer = engine.call("item_tooltip", item.clone())?.result;
    let tooltip = ms(asked);
    times.entry(format!("after {delay:04} ms: tooltip, {name}")).or_default().push(tooltip);
    times.entry(format!("after {delay:04} ms: edit and tooltip without the pause, {name}")).or_default().push(edited + tooltip);
    std::thread::sleep(Duration::from_millis(400));
    Ok(answer)
}

/// Times the first tooltip some time after an edit, with the engine's idle work running as in the app.
pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let index = crate::read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index)?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let stages = sized_stages(&index, &corpus_dir, &o.ids, o.limit);
    let engines = [("1 PoB alone", false), ("2 native on", true)].map(|(name, native)| (name, EngineHandle::spawn_for_app(cfg.clone(), native)));
    for (_, engine) in &engines {
        engine.wait_ready()?;
        engine.call("ping", Value::Null)?;
        engine.native().map(|native| native.wait_ready());
    }
    std::thread::sleep(Duration::from_secs(8));
    let (mut all, mut wrong, mut errors) = (Times::new(), Vec::new(), Vec::new());
    for (_, stage) in &stages {
        let mut times = Times::new();
        let Some((slot, raw)) = crate::stage_items(stage, &corpus_dir).unwrap_or_default().into_iter().next() else { continue };
        let item = json!({ "raw": raw, "text": raw, "slot": slot, "slotName": slot, "statDifferences": true });
        let mut build = || -> Result<(), Error> {
            for (_, engine) in &engines {
                crate::load_stage(engine, stage, &corpus_dir)?;
                settle(engine)?;
            }
            let found = edits(&engines[0].1)?;
            for round in 0..=o.rounds {
                for edit in found.iter().filter(|edit| ["level", "gem", "node"].iter().any(|name| edit["name"] == *name)) {
                    for (at, delay) in DELAYS.into_iter().enumerate() {
                        let step = if at % 2 == 0 { "there" } else { "back" };
                        let mut skipped = Times::new();
                        let times = if round == 0 { &mut skipped } else { &mut times };
                        let mut order = [0, 1];
                        order.rotate_left((round + at) % 2);
                        let mut answers = [Value::Null, Value::Null];
                        for which in order {
                            let (name, engine) = &engines[which];
                            answers[which] = timed(engine, name, &edit[step], delay, &item, times)?["lines"].take();
                        }
                        if answers[0] != answers[1] {
                            wrong.push(json!({ "id": stage["id"], "edit": edit["name"], "delay": delay }));
                        }
                    }
                }
            }
            Ok(())
        };
        if let Err(e) = build() {
            errors.push(json!({ "id": stage["id"], "error": e.to_string() }));
            continue;
        }
        for (step, values) in times {
            all.entry(step).or_default().push(median(&values));
        }
    }
    Ok(json!({ "builds": stages.len(), "medianMs": medians(&all), "different": wrong, "errors": errors }))
}
