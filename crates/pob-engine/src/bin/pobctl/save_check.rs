use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pob_engine::{EngineConfig, EngineHandle, Error};
use redux_core::{parse_build_xml, share_code, write_build_xml, Build, SavedNumbers};
use serde_json::{json, Value};

use crate::saved_xml::differences;

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: Option<usize>,
    pub jobs: usize,
    pub full: bool,
}

pub fn failed(e: redux_core::Error) -> Error {
    Error::Other(e.to_string())
}

pub fn chosen_stages(o: &Opts) -> Result<(Vec<Value>, PathBuf), Error> {
    let index = crate::read_json(&o.index)?;
    let corpus_dir = std::path::absolute(&o.index)?.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = crate::corpus_selection(&index, None);
    stages.retain(|stage| {
        let id = stage["id"].as_str().unwrap_or_default();
        if o.ids.is_empty() { o.full || stage["core"] == true } else { o.ids.iter().any(|want| id.starts_with(want.as_str())) }
    });
    if let Some(limit) = o.limit.filter(|&limit| limit > 0 && limit < stages.len()) {
        let step = stages.len() / limit;
        stages = stages.into_iter().step_by(step).take(limit).collect();
    }
    Ok((stages, corpus_dir))
}

/// Runs `check` on every stage, each worker with what `boot` made for it. A failed build gets a fresh one.
pub fn each_stage<T>(
    stages: &[Value],
    jobs: usize,
    boot: impl Fn() -> Result<T, Error> + Sync,
    check: impl Fn(&T, &Value) -> Result<Vec<String>, Error> + Sync,
) -> Result<Value, Error> {
    let next = AtomicUsize::new(0);
    let rows = Mutex::new(Vec::<(String, Vec<String>)>::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, 16).min(stages.len().max(1)) {
            let _ = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(scope, || {
                let mut own = boot();
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let checked = match &own {
                        Ok(own) => check(own, stage),
                        Err(e) => Err(Error::Other(e.to_string())),
                    };
                    let broken = checked.is_err();
                    let diffs = checked.unwrap_or_else(|e| vec![format!("error: {e}")]);
                    rows.lock().unwrap_or_else(|e| e.into_inner()).push((stage["id"].as_str().unwrap_or_default().into(), diffs));
                    if broken {
                        own = boot();
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap_or_else(|e| e.into_inner());
    rows.sort();
    let matching = rows.iter().filter(|(_, diffs)| diffs.is_empty()).count();
    let differing: serde_json::Map<String, Value> = rows.iter().filter(|(_, diffs)| !diffs.is_empty()).map(|(id, diffs)| (id.clone(), json!(diffs))).collect();
    Ok(json!({ "builds": rows.len(), "wanted": stages.len(), "matching": matching, "differing": differing }))
}

pub fn stage_file(stage: &Value, corpus_dir: &Path) -> PathBuf {
    match stage["xml"].as_str() {
        Some(path) => corpus_dir.join(path),
        None => corpus_dir.join("xml").join(format!("{}.xml", stage["source"].as_str().unwrap_or_default())),
    }
}

fn read_natively(xml: &str) -> Result<Build, Error> {
    let mut build = parse_build_xml(xml).map_err(failed)?;
    build.player_stats.clear();
    // A save repeats the weapon set of the open item set here, also for a file that left it out.
    if let Some(items) = build.unread.get_mut("Items") {
        items.attrs.retain(|(name, _)| name != "weaponSet" && name != "useSecondWeaponSet");
    }
    Ok(build)
}

pub fn stats(engine: &EngineHandle) -> Result<Value, Error> {
    Ok(engine.call("get_stats", Value::Null)?.result["stats"].take())
}

pub fn stat_differences(what: &str, a: &Value, b: &Value) -> Vec<String> {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else { return vec![format!("{what}: no stats")] };
    let same = |x: &Value, y: &Value| match (x.as_f64(), y.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()),
        _ => x == y,
    };
    let keys = a.keys().chain(b.keys().filter(|key| !a.contains_key(*key)));
    let differing = keys.filter(|key| !same(a.get(*key).unwrap_or(&Value::Null), b.get(*key).unwrap_or(&Value::Null)));
    differing.map(|key| format!("{what} {key}: {} / {}", a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null))).collect()
}

/// What PoB holds and calculates for a build it opens.
fn opened_by_pob(engine: &EngineHandle, method: &str, params: Value) -> Result<(String, Value), Error> {
    engine.call(method, params)?;
    let stats = stats(engine)?;
    let xml = engine.call("save_build_xml", json!({ "native": true }))?.result["xml"].as_str().unwrap_or_default().to_string();
    Ok((xml, stats))
}

fn first_difference(a: &Build, b: &Build) -> Option<String> {
    let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
    let (mut a, mut b): (Vec<&str>, Vec<&str>) = (a.lines().map(str::trim).collect(), b.lines().map(str::trim).collect());
    a.sort_unstable();
    b.sort_unstable();
    let at = (0..a.len().max(b.len())).find(|&at| a.get(at) != b.get(at))?;
    Some(format!("{:?} / {:?}", a.get(at), b.get(at)))
}

fn check(engine: &EngineHandle, stage: &Value, corpus_dir: &Path) -> Result<Vec<String>, Error> {
    let file = std::fs::read_to_string(stage_file(stage, corpus_dir))?;
    // PoB calculates some builds differently the first time it opens them.
    opened_by_pob(engine, "load_build_xml", json!({ "xml": file }))?;
    let from_file = opened_by_pob(engine, "load_build_xml", json!({ "xml": file }))?;
    let from_save = opened_by_pob(engine, "load_build_xml", json!({ "xml": from_file.0 }))?;
    let mut out = Vec::new();
    for (from, xml, (held, own_stats)) in [("file", &file, &from_file), ("PoB's save", &from_file.0, &from_save)] {
        let build = read_natively(xml)?;
        let saved = write_build_xml(&build, &SavedNumbers::default()).map_err(failed)?;
        let again = read_natively(&saved)?;
        let second = write_build_xml(&again, &SavedNumbers::default()).map_err(failed)?;
        if let Some((a, b)) = saved.lines().zip(second.lines()).find(|(a, b)| a != b) {
            out.push(format!("{from}: a second native save differs: {} / {}", a.trim(), b.trim()));
        }
        out.extend(first_difference(&build, &again).map(|at| format!("{from}: the native engine reads its own save differently: {at}")));
        out.extend(differences(&format!("{from}: native text"), xml, &saved)?.into_iter().filter(|_| from != "file"));
        let code = share_code::encode(&saved).map_err(failed)?;
        if share_code::decode(&code).map_err(failed)? != saved {
            out.push(format!("{from}: the code gives another build back"));
        }
        let (reheld, stats) = opened_by_pob(engine, "load_build_code", json!({ "code": code }))?;
        out.extend(differences(&format!("{from}: PoB holds"), held, &reheld)?);
        out.extend(stat_differences(&format!("{from}: PoB calculates"), own_stats, &stats).into_iter().take(5));
    }
    let code = engine.call("save_build_code", Value::Null)?.result["code"].as_str().unwrap_or_default().to_string();
    read_natively(&share_code::decode(&code).map_err(failed)?)?;
    Ok(out)
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (stages, corpus_dir) = chosen_stages(&o)?;
    let boot = || {
        let engine = EngineHandle::spawn(cfg.clone());
        engine.wait_ready()?;
        engine.call("idle_step", json!({ "hold": true }))?;
        Ok(engine)
    };
    each_stage(&stages, o.jobs, boot, |engine, stage| check(engine, stage, &corpus_dir))
}
