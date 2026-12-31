use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pob_engine::hybrid::Hybrid;
use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use redux_core::{parse_build_xml, Build};
use redux_engine::{Outputs, ReduxEngine};
use serde_json::{json, Value};

use crate::edit_timing::{apply, edits};

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: Option<usize>,
    pub jobs: usize,
}

/// What the app asks after each edit; the answers must not depend on what PoB put off.
const READS: &[&str] = &["get_build", "get_sidebar", "get_stats", "get_tree_state", "get_skills", "list_specs"];
/// Answers that need PoB's whole calculation.
const LATER: &[&str] = &["calc_sections", "list_slots", "get_config", "config_visibility", "item_outputs", "save_build_xml"];

/// One PoB alone, one PoB behind the native engine, and a native engine that loads every build afresh.
struct Trio {
    alone: EngineHandle,
    followed: EngineHandle,
    native: Hybrid,
    fresh: ReduxEngine,
}

fn failed(e: redux_core::Error) -> Error {
    Error::Other(e.to_string())
}

/// PoB lists cluster jewel passives in the order of their memory addresses, which two engines never share.
fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                if !matches!(key.as_str(), "rev" | "generation" | "checkpointScope" | "dynamicGroups" | "dynamicNodes") {
                    differences(&format!("{path}.{key}"), a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null), out);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).for_each(|(a, b)| differences(&format!("{path}[]"), a, b, out));
        }
        (Value::Array(a), Value::Array(b)) => {
            let label = |entry: &Value| if let Some(text) = entry.as_str() { text.to_string() } else { ["displayLabel", "source", "slot"].map(|key| entry[key].as_str().unwrap_or("-").to_string()).join(" ") };
            let (a, b): (Vec<_>, Vec<_>) = (a.iter().map(label).collect(), b.iter().map(label).collect());
            let only = |x: &[String], y: &[String]| x.iter().filter(|e| x.iter().filter(|o| o == e).count() != y.iter().filter(|o| o == e).count()).cloned().collect::<Vec<_>>();
            out.push(format!("{path}: {} / {} entries, {:?} / {:?}", a.len(), b.len(), only(&a, &b), only(&b, &a)));
        }
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or_default(), b.as_f64().unwrap_or_default());
            if (a - b).abs() > 1e-9 * a.abs().max(b.abs()) {
                out.push(format!("{path}: {a} / {b}"));
            }
        }
        _ if a == b => {}
        (Value::String(a), Value::String(b)) if in_any_order(a) == in_any_order(b) => {}
        (Value::String(a), Value::String(b)) => {
            let at = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(a.len().min(b.len()));
            let near = |text: &str| String::from_utf8_lossy(text.as_bytes().get(at.saturating_sub(40)..).unwrap_or_default()).chars().take(80).collect::<String>();
            out.push(format!("{path}: {:?} / {:?}", near(a), near(b)));
        }
        _ => out.push(format!("{path}: {} / {}", short(a), short(b))),
    }
}

/// Listing Impale sources makes PoB drop its Thorns group until the next edit, and warnings follow table order.
fn settled(mut answer: Value) -> Value {
    if let Some(groups) = answer.get_mut("socketGroups").and_then(Value::as_array_mut) {
        groups.retain(|group| group["source"] != "Thorns");
        for (n, group) in groups.iter_mut().enumerate() {
            group["index"] = json!(n);
            if group["mainActiveSkill"].is_null() {
                group["mainActiveSkill"] = json!(1);
            }
        }
    }
    if let Some(warnings) = answer.get_mut("warnings").and_then(Value::as_array_mut) {
        warnings.sort_by_key(Value::to_string);
    }
    if let Some(xml) = answer.get("xml").and_then(Value::as_str) {
        let kept = xml.split_inclusive(' ').filter(|part| !part.starts_with("lastSocketGroupId="));
        answer["xml"] = Value::String(kept.collect());
    }
    answer
}

fn in_any_order(text: &str) -> Vec<Vec<&str>> {
    let mut lines: Vec<Vec<&str>> = text
        .lines()
        .map(|line| {
            let mut parts: Vec<&str> = line.split([',', '"']).collect();
            parts.sort_unstable();
            parts
        })
        .collect();
    lines.sort_unstable();
    lines
}

fn short(value: &Value) -> String {
    value.to_string().chars().take(120).collect()
}

fn numbers(outputs: &Outputs) -> BTreeMap<String, f64> {
    let minion = outputs.minion.iter().flat_map(|minion| minion.iter().map(|(name, value)| (format!("Minion.{name}"), value)));
    outputs.player.iter().chain(minion).collect()
}

fn same_numbers(a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>) -> Option<String> {
    let differs = |name: &&String| a.get(*name).map(|v| v.to_bits()) != b.get(*name).map(|v| v.to_bits());
    a.keys().chain(b.keys()).find(differs).map(|name| format!("{name}: {:?} / {:?}", a.get(name), b.get(name)))
}

fn without_stats(xml: &Value) -> Result<Build, Error> {
    let mut build = parse_build_xml(xml["xml"].as_str().unwrap_or_default()).map_err(failed)?;
    build.player_stats.clear();
    Ok(build)
}

impl Trio {
    fn ask(&self, method: &str, params: &Value) -> Result<Value, Error> {
        self.followed.call(method, params.clone()).map(|r| r.result)
    }

    fn both(&self, call: &Value, diffs: &mut Vec<String>) -> Result<(), Error> {
        let (method, params) = (call[0].as_str().unwrap_or_default(), &call[1]);
        let alone = apply(&self.alone, call);
        let followed = self.native.call(method, params, |m, p| self.ask(m, p));
        match (alone, followed) {
            (Ok(a), Ok(b)) => differences(method, &a, &b, diffs),
            (Err(_), Err(_)) => {}
            (a, b) => diffs.push(format!("{method}: {:?} / {:?}", a.err().map(|e| e.to_string()), b.err().map(|e| e.to_string()))),
        }
        Ok(())
    }

    fn compare(&self, diffs: &mut Vec<String>) -> Result<(), Error> {
        for method in READS {
            let a = self.alone.call(method, Value::Null)?.result;
            let params = if *method == "get_sidebar" { json!({ "native": true }) } else { Value::Null };
            differences(method, &settled(a), &settled(self.ask(method, &params)?), diffs);
        }
        self.native.call("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
        let whole = self.alone.call("save_build_xml", Value::Null)?.result;
        self.fresh.set_build(parse_build_xml(whole["xml"].as_str().unwrap_or_default()).map_err(failed)?).map_err(failed)?;
        let engine = self.native.engine().ok_or_else(|| Error::Other("the native engine is not ready".into()))?;
        match (self.fresh.outputs(), engine.outputs()) {
            (Ok(fresh), Ok(followed)) => diffs.extend(same_numbers(&numbers(&fresh), &numbers(&followed)).map(|e| format!("native {e}"))),
            (Err(_), Err(_)) => {}
            _ => diffs.push("native: one engine failed".into()),
        }
        let reads = self.ask("finish_calculation", &Value::Null)?;
        if reads["reads"] != 0 {
            diffs.push(format!("PoB finished its calculation {} times during an edit or a sidebar read", reads["reads"]));
        }
        Ok(())
    }

    fn compare_later(&self, diffs: &mut Vec<String>) -> Result<(), Error> {
        for method in LATER {
            let a = self.alone.call(method, Value::Null)?.result;
            // The native answers differ from PoB's by design; what counts here is PoB's own state behind them.
            self.native.finish_calculation(|m, p| self.ask(m, p));
            differences(method, &settled(a), &settled(self.ask(method, &Value::Null)?), diffs);
        }
        let (a, b) = (self.ask("save_build_xml", &Value::Null)?, self.ask("save_build_xml", &json!({ "reuseItems": true, "native": true }))?);
        if format!("{:?}", without_stats(&a)?) != format!("{:?}", without_stats(&b)?) {
            diffs.push("the native save holds another build".into());
        }
        Ok(())
    }
}

/// Every edit on its own, then runs of edits with nothing read between them, then undo, redo and set changes.
fn steps(trio: &Trio) -> Result<Vec<(String, Vec<Value>)>, Error> {
    let edits = edits(&trio.alone)?;
    let mut steps = Vec::new();
    for edit in &edits {
        for way in ["there", "back"] {
            steps.push((format!("{} {way}", edit["name"].as_str().unwrap_or_default()), vec![edit[way].clone()]));
        }
    }
    steps.push(("all there".into(), edits.iter().map(|edit| edit["there"].clone()).collect()));
    steps.push(("undo tree".into(), vec![json!(["tree_undo", null])]));
    steps.push(("redo tree".into(), vec![json!(["tree_redo", null])]));
    steps.push(("undo twice, redo".into(), vec![json!(["tree_undo", null]), json!(["tree_undo", null]), json!(["tree_redo", null])]));
    steps.push(("all back".into(), edits.iter().rev().map(|edit| edit["back"].clone()).collect()));
    let sets = trio.alone.eval(include_str!("sets.lua"))?;
    for call in sets.as_array().into_iter().flatten() {
        steps.push((call[0].as_str().unwrap_or_default().into(), vec![call.clone()]));
    }
    Ok(steps)
}

fn check_build(trio: &Trio, stage: &Value, corpus_dir: &std::path::Path) -> Result<Vec<String>, Error> {
    let mut out = Vec::new();
    crate::load_stage(&trio.alone, stage, corpus_dir)?;
    trio.native.finish_calculation(|m, p| trio.ask(m, p));
    crate::load_stage(&trio.followed, stage, corpus_dir)?;
    for (n, (name, calls)) in steps(trio)?.into_iter().enumerate() {
        let mut diffs = Vec::new();
        for call in &calls {
            trio.both(call, &mut diffs)?;
        }
        trio.compare(&mut diffs)?;
        if n % 3 == 0 {
            trio.compare_later(&mut diffs)?;
        }
        diffs.dedup();
        out.extend(diffs.into_iter().take(12).map(|diff| format!("{name}: {diff}")));
    }
    Ok(out)
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let index = crate::read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index)?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = crate::corpus_selection(&index, None);
    stages.retain(|s| {
        let id = s["id"].as_str().unwrap_or_default();
        if o.ids.is_empty() { s["core"] == true } else { o.ids.iter().any(|want| id.starts_with(want.as_str())) }
    });
    if let Some(limit) = o.limit.filter(|&limit| limit > 0 && limit < stages.len()) {
        let step = stages.len() / limit;
        stages = stages.into_iter().step_by(step).take(limit).collect();
    }
    let next = AtomicUsize::new(0);
    let rows = Mutex::new(Vec::<(String, Vec<String>)>::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            let _ = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(s, || {
                let (alone, followed) = (EngineHandle::spawn(cfg.clone()), EngineHandle::spawn(cfg.clone()));
                let ready = alone.wait_ready().and_then(|()| followed.wait_ready());
                for engine in [&alone, &followed] {
                    let _ = engine.call("idle_step", json!({ "hold": true }));
                    let _ = engine.call("fixed_routes", json!({ "on": true }));
                }
                let is_poe2 = alone.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let game = if is_poe2 { Game::Poe2 } else { Game::Poe1 };
                let native = Hybrid::start(game, &cfg.pob_root);
                let (true, true, Ok(fresh)) = (ready.is_ok(), native.wait_ready(), ReduxEngine::boot_from_pob_root(game, &cfg.pob_root)) else { return };
                let trio = Trio { alone, followed, native, fresh };
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let diffs = check_build(&trio, stage, &corpus_dir).unwrap_or_else(|e| vec![format!("error: {e}")]);
                    rows.lock().unwrap().push((stage["id"].as_str().unwrap_or_default().into(), diffs));
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort();
    let matching = rows.iter().filter(|(_, diffs)| diffs.is_empty()).count();
    let differing: serde_json::Map<String, Value> = rows.iter().filter(|(_, diffs)| !diffs.is_empty()).map(|(id, diffs)| (id.clone(), json!(diffs))).collect();
    Ok(json!({ "builds": rows.len(), "wanted": stages.len(), "matching": matching, "differing": differing }))
}
