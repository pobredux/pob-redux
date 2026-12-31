use std::cell::Cell;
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
    pub random: usize,
    pub seed: u64,
}

const RANDOM_LUA: &str = include_str!("random_edit.lua");

/// What the app asks after each edit; the answers must not depend on what PoB put off.
const READS: &[&str] = &["get_build", "get_sidebar", "get_stats", "get_tree_state", "get_skills", "list_specs"];
/// Answers that need PoB's whole calculation.
const LATER: &[&str] = &["get_skills", "calc_sections", "list_slots", "get_config", "config_visibility", "save_build_xml", "item_outputs"];

/// One PoB alone, one PoB behind the native engine, and a native engine that loads every build afresh.
struct Trio {
    alone: EngineHandle,
    followed: EngineHandle,
    native: Hybrid,
    fresh: ReduxEngine,
    /// True until the first edit of an opened build.
    opened: Cell<bool>,
}

fn failed(e: redux_core::Error) -> Error {
    Error::Other(e.to_string())
}

/// PoB lists cluster jewel passives in the order of their memory addresses, which two engines never share.
fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                if !matches!(key.as_str(), "rev" | "generation" | "file" | "path" | "fileModified" | "checkpointScope" | "dynamicGroups" | "dynamicNodes") {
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
        let xml = without_mechanics(xml);
        // PoB numbers a skill group it adds again after each calculation, and reads a missing choice as the first.
        let kept = xml.lines().map(|line| {
            let line = line.replace("mainActiveSkill=\"nil\"", "mainActiveSkill=\"1\"");
            let group = line.trim_start().starts_with("<Skill ");
            line.split(' ').filter(|part| !(part.starts_with("lastSocketGroupId=") || group && part.starts_with("id="))).collect::<Vec<_>>().join(" ")
        });
        answer["xml"] = Value::String(kept.collect::<Vec<_>>().join("\n"));
    }
    answer
}

fn attribute<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.split_once(&format!(" {name}=\""))?.1.split('"').next()
}

/// A saved build without the groups PoB drops and adds again to show a mechanic, and with the main skill counted without them.
pub fn without_mechanics(xml: &str) -> String {
    let active = xml.lines().find(|line| line.contains("<Skills ") && line.contains(" activeSkillSet=")).and_then(|line| attribute(line, "activeSkillSet"));
    let (mut kept, mut in_active, mut dropping, mut groups, mut left_out) = (Vec::new(), false, false, 0, Vec::new());
    for line in xml.lines() {
        if line.contains("<SkillSet ") {
            in_active = attribute(line, "id") == active;
        }
        if line.trim_start().starts_with("<Skill ") {
            dropping = matches!(attribute(line, "source"), Some("Thorns" | "Explode"));
            groups += usize::from(in_active);
            if dropping && in_active {
                left_out.push(groups);
            }
        }
        if !dropping {
            kept.push(line);
        }
        dropping &= !(line.contains("</Skill>") || line.ends_with("/>") && line.trim_start().starts_with("<Skill "));
    }
    let counted = |line: &str, name: &str| {
        let Some(index) = attribute(line, name).and_then(|n| n.parse::<usize>().ok()) else { return line.to_string() };
        let before = left_out.iter().filter(|&&own| own < index).count();
        line.replace(&format!(" {name}=\"{index}\""), &format!(" {name}=\"{}\"", index - before))
    };
    let counted = kept.into_iter().map(|line| {
        if line.contains("<Build ") {
            counted(line, "mainSocketGroup")
        } else if line.contains("name=\"skill_number\"") {
            counted(line, "number")
        } else {
            line.to_string()
        }
    });
    counted.collect::<Vec<_>>().join("\n")
}

/// PoB lists the skills of the weapon set not in use, and of default attacks, only once another calculation reached them.
fn unlisted(a: &mut Value, b: &mut Value, settled: bool) {
    let groups = |answer: &mut Value| answer.get_mut("socketGroups").and_then(Value::as_array_mut).map(std::mem::take);
    let (Some(mut left), Some(mut right)) = (groups(a), groups(b)) else { return };
    for (left, right) in left.iter_mut().zip(&mut right) {
        let none = |group: &Value| group["skills"].as_array().is_some_and(Vec::is_empty);
        if none(left) != none(right) && !(settled && none(right)) {
            left["skills"] = Value::Null;
            right["skills"] = Value::Null;
        }
    }
    a["socketGroups"] = left.into();
    b["socketGroups"] = right.into();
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

/// The whole save, twice in a row, must be the same from both; a save for the native engine must not change the next.
fn saves(trio: &Trio, diffs: &mut Vec<String>) -> Result<(), Error> {
    for save in ["save", "second save"] {
        let a = trio.alone.call("save_build_xml", Value::Null)?.result;
        let b = trio.native.call("save_build_xml", &Value::Null, |m, p| trio.ask(m, p))?;
        differences(save, &settled(a), &settled(b), diffs);
        trio.ask("save_build_xml", &json!({ "native": true }))?;
    }
    Ok(())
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
            (Ok(mut a), Ok(mut b)) => {
                unlisted(&mut a, &mut b, false);
                self.opened.set(method == "rollback" || self.opened.get() && matches!(method, "checkpoint" | "set_notes"));
                differences(method, &a, &b, diffs);
            }
            (Err(_), Err(_)) => {}
            (a, b) => diffs.push(format!("{method}: {:?} / {:?}", a.err().map(|e| e.to_string()), b.err().map(|e| e.to_string()))),
        }
        Ok(())
    }

    fn compare(&self, diffs: &mut Vec<String>) -> Result<(), Error> {
        for method in READS {
            let a = self.alone.call(method, Value::Null)?.result;
            let params = if *method == "get_sidebar" { json!({ "native": true }) } else { Value::Null };
            let (mut a, mut b) = (settled(a), settled(self.ask(method, &params)?));
            unlisted(&mut a, &mut b, !self.opened.get());
            differences(method, &a, &b, diffs);
        }
        self.native.call("get_sidebar", &Value::Null, |m, p| self.ask(m, p))?;
        let whole = self.alone.call("save_build_xml", json!({ "native": true }))?.result;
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
        let for_native = self.ask("save_build_xml", &json!({ "native": true }))?;
        let mut whole = Value::Null;
        for method in LATER {
            let a = self.alone.call(method, Value::Null)?.result;
            // The native answers differ from PoB's by design; what counts here is PoB's own state behind them.
            self.native.finish_calculation(|m, p| self.ask(m, p));
            let b = self.ask(method, &Value::Null)?;
            if *method == "save_build_xml" {
                whole = b.clone();
            }
            let (mut a, mut b) = (settled(a), settled(b));
            unlisted(&mut a, &mut b, !self.opened.get());
            differences(&format!("later {method}"), &a, &b, diffs);
        }
        self.fresh.set_build(parse_build_xml(whole["xml"].as_str().unwrap_or_default()).map_err(failed)?).map_err(failed)?;
        let engine = self.native.engine().ok_or_else(|| Error::Other("the native engine is not ready".into()))?;
        if let (Ok(fresh), Ok(followed)) = (self.fresh.outputs(), engine.outputs()) {
            diffs.extend(same_numbers(&numbers(&fresh), &numbers(&followed)).map(|e| format!("native, from the whole save {e}")));
        }
        // PoB drops the rolls of rune lines, which have none, when it reads an item again.
        let read = |xml: Value| {
            let mut xml = settled(xml);
            xml["xml"] = xml["xml"].as_str().unwrap_or_default().lines().filter(|line| !line.trim_start().starts_with("<ModRange ")).collect::<Vec<_>>().join("\n").into();
            without_stats(&xml).map(|build| Value::String(format!("{build:?}")))
        };
        differences("the save for the native engine", &read(whole)?, &read(for_native)?, diffs);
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

impl Trio {
    /// Edits, reads, saves, files and reopened builds in any order, each edit chosen from the build as it then is.
    fn random_run(&self, seed: &mut u64, files: &[PathBuf; 2], made: &mut Vec<String>, diffs: &mut Vec<String>) -> Result<(), Error> {
        let mut roll = |n: u64| {
            *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mixed = (*seed ^ (*seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            ((mixed ^ (mixed >> 27)) >> 8) % n
        };
        for _ in 0..2 + roll(9) {
            let known = diffs.len();
            let step = roll(26);
            let name = match step {
                0..=3 => {
                    let read = ["get_sidebar", "get_tree_state", "get_skills", "finish_calculation"][step as usize];
                    self.alone.call(read, Value::Null)?;
                    self.native.call(read, &Value::Null, |m, p| self.ask(m, p))?;
                    read.to_string()
                }
                4 => {
                    saves(self, diffs)?;
                    "save twice".into()
                }
                5 => {
                    let save = |file: &PathBuf| json!({ "path": file });
                    self.alone.call("save_build_file", save(&files[0]))?;
                    self.native.call("save_build_file", &save(&files[1]), |m, p| self.ask(m, p))?;
                    let read = |file: &PathBuf| std::fs::read_to_string(file).map(|xml| settled(json!({ "xml": xml })));
                    differences("file", &read(&files[0])?, &read(&files[1])?, diffs);
                    if roll(2) == 0 {
                        self.alone.call("load_build_file", save(&files[0]))?;
                        self.native.call("load_build_file", &save(&files[1]), |m, p| self.ask(m, p))?;
                        self.opened.set(true);
                        "save to a file and open it".into()
                    } else {
                        "save to a file".into()
                    }
                }
                6 => {
                    let xml = self.alone.call("save_build_xml", Value::Null)?.result["xml"].take();
                    self.alone.call("load_build_xml", json!({ "xml": xml, "name": "reopened" }))?;
                    let xml = self.native.call("save_build_xml", &Value::Null, |m, p| self.ask(m, p))?["xml"].take();
                    self.native.call("load_build_xml", &json!({ "xml": xml, "name": "reopened" }), |m, p| self.ask(m, p))?;
                    self.opened.set(true);
                    "reopen".into()
                }
                7 | 8 => {
                    let worn = "local t, out = launch.main.modes.BUILD.itemsTab, {} for _, s in ipairs(t.orderedSlots) do local i = t.items[s.selItemId or 0] if i and i.grantedSkills and i.grantedSkills[1] then out[#out + 1] = { s.slotName, s.selItemId } end end return out";
                    let worn = self.alone.eval(worn)?;
                    let Some(worn) = worn.as_array().filter(|worn| !worn.is_empty()) else { continue };
                    let item = &worn[roll(worn.len() as u64) as usize];
                    self.both(&json!(["unequip_item", { "slot": item[0] }]), diffs)?;
                    self.both(&json!(["equip_item", { "slot": item[0], "itemId": item[1] }]), diffs)?;
                    format!("take off and put back {}", item[0])
                }
                _ => {
                    let call = self.alone.eval(&format!("return (function(...)\n{RANDOM_LUA}\nend)({})", roll(1 << 31)))?;
                    self.both(&call, diffs).map_err(|e| Error::Other(format!("{call}: {e}")))?;
                    call.to_string()
                }
            };
            made.push(name);
            if diffs.len() > known {
                break;
            }
        }
        Ok(())
    }
}

fn check_random(trio: &Trio, stage: &Value, corpus_dir: &std::path::Path, o: &Opts) -> Result<Vec<String>, Error> {
    let id = stage["id"].as_str().unwrap_or_default();
    let dirs = ["alone", "followed"].map(|side| std::env::temp_dir().join(format!("pobctl-edit-check-{}-{side}", std::process::id())));
    let files = dirs.map(|dir| std::fs::create_dir_all(&dir).map(|()| dir.join(format!("{id}.xml"))));
    let [Ok(a), Ok(b)] = files else { return Err(Error::Other("no folder for saved builds".into())) };
    let files = [a, b];
    let mut out = Vec::new();
    let mut seed = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64 ^ o.seed, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    for n in 0..o.random {
        if n % 4 == 0 || !out.is_empty() {
            crate::load_stage(&trio.alone, stage, corpus_dir)?;
            trio.native.finish_calculation(|m, p| trio.ask(m, p));
            crate::load_stage(&trio.followed, stage, corpus_dir)?;
            trio.opened.set(true);
        }
        let (mut made, mut diffs) = (Vec::new(), Vec::new());
        let checked = trio.random_run(&mut seed, &files, &mut made, &mut diffs).and_then(|()| {
            trio.compare(&mut diffs)?;
            if n % 2 == 0 {
                trio.compare_later(&mut diffs)?;
            }
            saves(trio, &mut diffs)
        });
        let made = made.join(", ");
        checked.map_err(|e| Error::Other(format!("run {n}: {made}: {e}")))?;
        diffs.dedup();
        if !diffs.is_empty() {
            out.push(format!("run {n}: {made}"));
            out.extend(diffs.into_iter().take(12));
        }
    }
    for file in &files {
        let _ = std::fs::remove_file(file);
    }
    Ok(out)
}

fn check_build(trio: &Trio, stage: &Value, corpus_dir: &std::path::Path) -> Result<Vec<String>, Error> {
    let mut out = Vec::new();
    crate::load_stage(&trio.alone, stage, corpus_dir)?;
    trio.native.finish_calculation(|m, p| trio.ask(m, p));
    crate::load_stage(&trio.followed, stage, corpus_dir)?;
    trio.opened.set(true);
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
    let (next, o) = (AtomicUsize::new(0), &o);
    let rows = Mutex::new(Vec::<(String, Vec<String>)>::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            let _ = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(s, || {
                let boot = || {
                let (alone, followed) = (EngineHandle::spawn(cfg.clone()), EngineHandle::spawn(cfg.clone()));
                let ready = alone.wait_ready().and_then(|()| followed.wait_ready());
                for engine in [&alone, &followed] {
                    let _ = engine.call("idle_step", json!({ "hold": true }));
                    let _ = engine.call("fixed_routes", json!({ "on": true }));
                }
                let is_poe2 = alone.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let game = if is_poe2 { Game::Poe2 } else { Game::Poe1 };
                let native = Hybrid::start(game, &cfg.pob_root);
                let (true, true, Ok(fresh)) = (ready.is_ok(), native.wait_ready(), ReduxEngine::boot_from_pob_root(game, &cfg.pob_root)) else { return None };
                Some(Trio { alone, followed, native, fresh, opened: Cell::new(true) })
                };
                let Some(mut trio) = boot() else { return };
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let checked = if o.random > 0 { check_random(&trio, stage, &corpus_dir, o) } else { check_build(&trio, stage, &corpus_dir) };
                    let broken = checked.is_err();
                    let diffs = checked.unwrap_or_else(|e| vec![format!("error: {e}")]);
                    rows.lock().unwrap().push((stage["id"].as_str().unwrap_or_default().into(), diffs));
                    if broken {
                        let Some(fresh) = boot() else { return };
                        trio = fresh;
                    }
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
