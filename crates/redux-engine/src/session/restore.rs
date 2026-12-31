//! Whole builds kept in memory to come back to, and the options taken over from another build.

use std::collections::BTreeSet;
use std::path::PathBuf;

use redux_core::{parse_build_xml, share_code, Build, ConfigValue, Game, Result};
use serde_json::{json, Value};

use super::config::{as_json, follow_enemy};
use super::{failed, place, whole, Method, Session};
use crate::reads::without_colours;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("ping", |_, _| Ok(json!({ "ok": true, "buildLoaded": true }))),
    ("build_rev", |s, _| Ok(json!({ "rev": s.revision, "build": s.generation.to_string(), "game": if s.game() == Game::Poe2 { "poe2" } else { "poe1" } }))),
    ("checkpoint", checkpoint),
    ("rollback", rollback),
    ("list_checkpoints", |s, _| Ok(json!({ "checkpoints": s.checkpoints.iter().map(|own| own.shown("label")).collect::<Vec<_>>() }))),
    ("copy_config", copy_config),
    ("open_for_tool", open_for_tool),
];

#[derive(Clone, Debug)]
pub(super) struct Checkpoint {
    label: String,
    xml: String,
    name: String,
    file: Option<PathBuf>,
    file_stamp: Option<u64>,
    unsaved: bool,
    saves: u64,
    generation: u64,
    root: u64,
    numbers: [f64; 3],
}

impl Checkpoint {
    fn shown(&self, label: &str) -> Value {
        let [life, dps, ehp] = self.numbers;
        json!({ label: self.label, "life": life, "dps": dps, "ehp": ehp })
    }
}

fn checkpoint(session: &mut Session, params: &Value) -> Result<Value> {
    let label = match &params["label"] {
        Value::Null | Value::Bool(false) => format!("checkpoint {}", session.checkpoints.len() + 1),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let outputs = session.engine.outputs()?.player.own;
    let number = |name: &str| outputs.get(name).copied();
    let own = Checkpoint {
        label: label.clone(),
        xml: session.saved_xml()?,
        name: session.name.clone(),
        file: session.file.clone(),
        file_stamp: session.file_stamp,
        unsaved: session.unsaved,
        saves: session.saves,
        generation: session.generation,
        root: session.root,
        numbers: [number("Life"), number("CombinedDPS").or_else(|| number("TotalDPS")), number("TotalEHP")].map(Option::unwrap_or_default),
    };
    match session.checkpoints.iter_mut().find(|known| known.label == label) {
        Some(known) => *known = own,
        None => session.checkpoints.push(own),
    }
    Ok(json!({ "label": label, "checkpoints": session.checkpoints.iter().map(|own| &own.label).collect::<Vec<_>>() }))
}

fn rollback(session: &mut Session, params: &Value) -> Result<Value> {
    let known = || session.checkpoints.iter().map(|own| own.label.as_str()).collect::<Vec<_>>().join(", ");
    let own = match &params["label"] {
        Value::Null | Value::Bool(false) => {
            let last = session.checkpoints.iter().rfind(|own| own.generation == session.generation);
            last.ok_or_else(|| failed(format!("the open build has no checkpoint; existing: {}", known())))?
        }
        label => {
            let label = label.as_str().map_or_else(|| label.to_string(), str::to_string);
            session.checkpoints.iter().find(|own| own.label == label).ok_or_else(|| failed(format!("no checkpoint {label}; existing: {}", known())))?
        }
    };
    if own.root != session.root {
        return Err(failed(format!("checkpoint {} is from another build, and restoring it would replace the open build", own.label)));
    }
    let own = own.clone();
    let saved_since = own.file.is_some() && session.file == own.file && session.saves != own.saves;
    let stamp = if saved_since { session.file_stamp } else { own.file_stamp };
    session.open(&own.xml, &own.name, own.file.clone())?;
    session.unsaved = own.unsaved || saved_since;
    session.file_stamp = stamp;
    (session.generation, session.root) = (own.generation, own.root);
    Ok(own.shown("restored"))
}

/// Opens a build that the user did not pick, so a rollback still reaches the one it replaces.
fn open_for_tool(session: &mut Session, params: &Value) -> Result<Value> {
    let method = params["method"].as_str().ok_or_else(|| failed("params.method is required"))?;
    let root = session.root;
    let answer = session.call(method, &params["params"]);
    session.root = root;
    let mut answer = answer?;
    if let Some(answer) = answer.as_object_mut() {
        answer.insert("checkpointScope".into(), root.into());
    }
    Ok(answer)
}

/// The build of a share code or a file's text, for this game.
fn other_build(session: &Session, params: &Value) -> Result<Build> {
    let given = |name: &str| params[name].as_str().filter(|text| !text.is_empty());
    let xml = match (given("xml"), given("code")) {
        (Some(xml), _) => xml.to_string(),
        (None, Some(code)) => share_code::decode(code)?,
        (None, None) => return Err(failed("no build is open in the Compare tab; pass a source")),
    };
    let mut other = parse_build_xml(&xml).map_err(|e| failed(format!("could not read that build: {e}")))?;
    if other.game != session.game() {
        return Err(failed("that build is for the other game"));
    }
    super::file::fill_gaps(&mut other, session.engine.latest_tree_version());
    super::calcs::take_gods(&mut other);
    follow_enemy(&mut other, session.engine.bases(), session.engine.words().config()?);
    let picked = |name: &str, what: &str, has: &dyn Fn(u32) -> bool| match &params[name] {
        Value::Null => Ok(()),
        own if whole(own).is_some_and(has) => Ok(()),
        own => Err(failed(format!("that build has no {what} {own}"))),
    };
    picked("tree", "tree", &|own| place(&own.into(), other.specs.len()).is_some())?;
    picked("itemSet", "item set", &|own| other.item_sets.iter().any(|set| set.id == own))?;
    picked("skillSet", "skill set", &|own| other.skill_sets.iter().any(|set| set.id == own))?;
    Ok(other)
}

fn copy_config(session: &mut Session, params: &Value) -> Result<Value> {
    let other = other_build(session, params)?;
    let theirs = other.active_config_set_ref().map(|set| set.inputs.clone()).unwrap_or_default();
    let words = session.engine.words().config()?;
    let mine = &session.config_set()?.inputs;
    let held = |own: Option<&ConfigValue>, name: &str| own.map(as_json).or_else(|| words.default_of(name).cloned());
    let same = |a: &Option<Value>, b: &Option<Value>| a == b || a.as_ref().and_then(Value::as_f64).zip(b.as_ref().and_then(Value::as_f64)).is_some_and(|(a, b)| a == b);
    let label = |name: &str| {
        let row = words.0.iter().rfind(|row| row.get("var").and_then(Value::as_str) == Some(name));
        let label = row.and_then(|row| row.get("label")?.as_str()).unwrap_or(name);
        without_colours(label.trim_end().trim_end_matches(':'))
    };
    // The Impale source names a skill group of the build it was set in.
    let names: BTreeSet<&String> = mine.keys().chain(theirs.keys()).filter(|name| *name != "impaleSource").collect();
    let mut changed = Vec::new();
    let mut changes = Vec::new();
    for name in names {
        let (from, to) = (held(mine.get(name), name), held(theirs.get(name), name));
        if !same(&from, &to) {
            changes.push(json!({ "var": name, "label": label(name), "from": from, "to": to }));
            changed.push(name.clone());
        }
    }
    if changed.is_empty() {
        return Ok(json!({ "changes": changes }));
    }
    session.edit(|own| {
        for name in changed {
            let value = theirs.get(&name).cloned();
            let god = || Some(match &value {
                Some(ConfigValue::String(god)) => god.clone(),
                _ => "None".into(),
            });
            match name.as_str() {
                "pantheonMajorGod" => own.build.pantheon_major = god(),
                "pantheonMinorGod" => own.build.pantheon_minor = god(),
                _ => {}
            }
            let inputs = &mut own.config_set_mut()?.inputs;
            match value {
                Some(value) => inputs.insert(name, value),
                None => inputs.remove(&name),
            };
        }
        Ok(())
    })?;
    Ok(json!({ "changes": changes }))
}
