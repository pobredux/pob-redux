use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pob_engine::{EngineConfig, Error};
use serde_json::{json, Value};

use crate::import_check::{compare, difference};
use crate::save_check::{chosen_stages, each_stage, failed, stage_file};
use crate::session_check::{answer_paths, boot, Pair};

pub struct Opts {
    pub stages: crate::save_check::Opts,
    /// Planner files to import, each a .build file or a Maxroll planner.
    pub files: Option<PathBuf>,
    pub keep: Option<PathBuf>,
    pub data: Option<PathBuf>,
}

fn files_of(answer: &Value) -> Vec<(String, Value)> {
    let own = |file: &Value| Some((file["name"].as_str()?.to_string(), serde_json::from_str(file["json"].as_str()?).ok()?));
    answer["files"].as_array().into_iter().flatten().filter_map(own).collect()
}

/// Exports in both engines and compares the files they write.
fn exports(pair: &Pair, params: &Value, label: &str) -> Result<(Vec<String>, Option<Value>), Error> {
    let theirs = pair.pob.call("export_game_build", params.clone());
    let ours = pair.session.borrow_mut().call("export_game_build", params);
    let theirs = match theirs {
        Ok(own) => own.result,
        Err(e) => return Ok((if ours.is_ok() { vec![format!("{label}: only PoB refuses: {e}")] } else { Vec::new() }, None)),
    };
    let ours = match ours {
        Ok(own) => own,
        Err(e) => return Ok((vec![format!("{label}: only the native engine refuses: {e}")], Some(theirs))),
    };
    let without_text = |own: &Value| {
        let mut own = own.clone();
        own["files"].as_array_mut().into_iter().flatten().for_each(|file| file["json"] = Value::Null);
        own
    };
    let mut paths = BTreeMap::new();
    answer_paths("", &without_text(&theirs), &without_text(&ours), &mut paths);
    for ((name, theirs), (_, ours)) in files_of(&theirs).iter().zip(files_of(&ours)) {
        answer_paths(&format!(" {name}"), theirs, &ours, &mut paths);
    }
    Ok((paths.into_iter().take(8).map(|(at, values)| format!("{label}:{at}: {values}")).collect(), Some(theirs)))
}

fn import(pair: &Pair, method: &str, params: &Value, label: &str) -> Result<Vec<String>, Error> {
    pair.pob.call("new_build", json!({}))?;
    pair.session.borrow_mut().call("new_build", &json!({})).map_err(failed)?;
    let known = difference(pair)?;
    let is_empty_block = |own: &String| own.ends_with("CustomModifierBlock#1: only PoB has it: .enabled=true .title=Default");
    let mut out = compare(pair, method, params, label, &known)?;
    out.retain(|own| !is_empty_block(own));
    Ok(out)
}

fn check(pair: &Pair, stage: &Value, corpus_dir: &Path) -> Result<Vec<String>, Error> {
    if let Some(path) = stage["planner"].as_str() {
        let text = std::fs::read_to_string(path)?;
        let is_maxroll = serde_json::from_str::<Value>(&text).is_ok_and(|own| own["profiles"].is_array());
        let method = if is_maxroll { "import_maxroll_planner" } else { "import_game_build" };
        return import(pair, method, &json!({ "json": text }), "file");
    }
    pair.open(&std::fs::read_to_string(stage_file(stage, corpus_dir))?)?;
    let mut out = Vec::new();
    let mut written = Vec::new();
    for (label, params) in [
        ("current", json!({ "mode": "current", "author": "Tester", "notes": true })),
        ("each", json!({ "mode": "each" })),
        ("levelling", json!({ "mode": "levelling", "levels": true })),
    ] {
        let (differing, answer) = exports(pair, &params, label)?;
        out.extend(differing);
        if let Some(folder) = pair.keep.as_ref().filter(|_| !out.is_empty()) {
            let ours = pair.session.borrow_mut().call("export_game_build", &params).unwrap_or_default();
            for (name, own) in [("pob", answer.as_ref().unwrap_or(&Value::Null)), ("native", &ours)] {
                std::fs::write(folder.join(format!("{label}-{name}.json")), files_of(own).iter().map(|(_, file)| format!("{file:#}\n")).collect::<String>())?;
            }
        }
        written.push(answer.unwrap_or_default());
    }
    let first = |answer: &Value| answer["files"][0]["json"].clone();
    out.extend(import(pair, "import_game_build", &json!({ "json": first(&written[0]) }), "import")?);
    let is_new = |own: &Value| own["files"].as_array().is_some_and(|files| files.len() > 1);
    if is_new(&written[1]) {
        out.extend(import(pair, "import_game_builds", &json!({ "files": written[1]["files"] }), "import each")?);
        out.extend(import(pair, "import_game_build", &json!({ "json": first(&written[2]) }), "import levelling")?);
    }
    Ok(out)
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (mut stages, corpus_dir) = chosen_stages(&o.stages)?;
    if let Some(folder) = &o.files {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)?.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| path.is_file()).collect();
        paths.sort();
        stages = paths.iter().enumerate().map(|(at, path)| json!({ "id": format!("file {}", at + 1), "planner": path })).collect();
    }
    each_stage(&stages, o.stages.jobs, || boot(&cfg, o.data.as_deref(), o.keep.as_deref()), |pair, stage| check(pair, stage, &corpus_dir))
}
