use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

use pob_engine::{EngineConfig, EngineHandle, Error};
use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

use crate::edit_check::without_mechanics;
use crate::save_check::{chosen_stages, each_stage, failed, stage_file, stat_differences, stats};
use crate::saved_xml::{base_lines_sorted, entries, entry_differences};

const RANDOM_LUA: &str = include_str!("random_edit.lua");

pub struct Opts {
    pub stages: crate::save_check::Opts,
    pub steps: usize,
    pub seed: u64,
    pub answers: bool,
    pub sidebar: bool,
    pub only: Vec<String>,
    pub keep: Option<std::path::PathBuf>,
    pub data: Option<std::path::PathBuf>,
}

/// PoB and a build that the native engine owns, given the same edits.
pub struct Pair {
    pub pob: EngineHandle,
    pub session: RefCell<Session>,
    pub keep: Option<std::path::PathBuf>,
}

/// PoB adds the skills of passives in the order of its hash table.
fn passive_groups_sorted(all: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut sets: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for (key, source) in all.iter().filter(|(_, source)| source.starts_with("Tree:")) {
        let Some((set, index)) = key.strip_suffix(".source").and_then(|key| key.rsplit_once("/Skill#")) else { continue };
        let Ok(index) = index.parse() else { continue };
        sets.entry(set.into()).or_default().push((source.clone(), index));
    }
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    for (set, mut groups) in sets {
        let mut places: Vec<usize> = groups.iter().map(|(_, index)| *index).collect();
        places.sort_unstable();
        groups.sort();
        moved.extend(groups.iter().zip(places).map(|((_, from), to)| (format!("{set}/Skill#{from}"), format!("{set}/Skill#{to}"))));
    }
    let renamed = |key: String| {
        let end = key.find("/Skill#").map(|at| key[at + 7..].find(|c: char| !c.is_ascii_digit()).map_or(key.len(), |end| at + 7 + end));
        match end.and_then(|end| Some((moved.get(&key[..end])?, end))) {
            Some((to, end)) => format!("{to}{}", &key[end..]),
            None => key,
        }
    };
    all.into_iter().map(|(key, value)| (renamed(key), value)).collect()
}

pub fn saved(what: &str, xml: &str) -> Result<BTreeMap<String, String>, Error> {
    let mut all = passive_groups_sorted(entries(&without_mechanics(xml)).map_err(|e| Error::Other(format!("{what}: {e}")))?);
    // Group ids are the engine's own, and an empty slot says nothing.
    let unset = |key: &str, all: &BTreeMap<String, String>| key.contains("/Slot[") && all.get(&format!("{key}.itemId")).is_none_or(|id| id == "0");
    let ours = |key: &str| {
        let own = key.rsplit('/').next().unwrap_or_default();
        own.starts_with("Skill#") && own.ends_with(".id")
    };
    // PoB does not save an input that says the same as its placeholder.
    let same: Vec<String> = all.iter().filter(|(key, value)| key.contains("/Input[") && all.get(&key.replace("/Input[", "/Placeholder[")) == Some(value)).filter_map(|(key, _)| Some(key.rsplit_once("].")?.0.to_string() + "]")).collect();
    all.retain(|key, _| !same.iter().any(|own| key.starts_with(own.as_str())));
    // Placeholders are the defaults that PoB works out each time it opens a build.
    all.retain(|key, _| !key.contains("/Placeholder["));
    let preset = [("Items.weaponSet", "1"), ("Items.useSecondWeaponSet", "false")];
    all.retain(|key, value| {
        let folded = key.contains("/Calcs/Section[") || key.contains("/SocketIdURL[") && !value.starts_with("http");
        let spelled = key.ends_with(".secondaryAscendClassId") || key.ends_with(".socketFilterDistance") || key.contains("/TradeSearchWeights") || key.ends_with("Skills.defaultGemQuality") || key.ends_with(".skillMinionItemSetCalcs");
        !folded && !spelled && !key.ends_with(".skillMinionCalcs") && !(key.ends_with("].title") && value == "Default") && !preset.iter().any(|(own, usual)| key.ends_with(own) && value == usual)
    });
    // Taking a default choice away says the same as keeping it.
    let usual = |key: &str, value: &str| key.contains("/Input[") && matches!((key.rsplit('.').next(), value), (Some("boolean"), "false") | (Some("number"), "0") | (Some("string"), "")) || key.contains("/Input[enemyIsBoss]") && value == "Pinnacle";
    let unsaid: Vec<String> = all.iter().filter(|(key, value)| usual(key, value)).filter_map(|(key, _)| Some(key.rsplit_once('.')?.0.to_string())).collect();
    all.retain(|key, _| !unsaid.iter().any(|own| key == own || key.starts_with(&format!("{own}."))));
    // PoB works out the defences of armour again when it reads an item.
    for text in all.iter_mut().filter(|(key, _)| key.contains("/Items/Item[")).map(|(_, text)| text) {
        let kept: Vec<&str> = text.lines().filter(|line| !["Armour: ", "Evasion: ", "Energy Shield: ", "Ward: "].iter().any(|own| line.starts_with(own))).collect();
        *text = kept.join("\n");
    }
    // PoB names the skill that calls a Mercenary only after a calculation with one.
    all.iter_mut().filter(|(key, name)| key.ends_with(".nameSpec") && name.starts_with("Order: ")).for_each(|(_, name)| name.clear());
    // An item can hold its own skill below its level, and PoB works that out again each time.
    let from_items: Vec<String> = all.iter().filter(|(key, source)| key.ends_with(".source") && source.starts_with("Item:")).map(|(key, _)| key.replace(".source", "/Gem#1.level")).collect();
    all.retain(|key, value| !from_items.contains(key) && !(value.is_empty() && key.ends_with(".label")));
    let middle: Vec<String> = all.iter().filter(|(key, range)| key.contains("/ModRange[") && key.ends_with(".range") && *range == "0.5").map(|(key, _)| key.trim_end_matches(".range").to_string()).collect();
    all.retain(|key, _| !middle.iter().any(|own| key == own || key.starts_with(&format!("{own}."))));
    let empty: Vec<String> = all.keys().filter(|key| !key.contains('.') && unset(key, &all)).cloned().collect();
    all.retain(|key, _| !ours(key) && !empty.iter().any(|slot| key == slot || key.starts_with(&format!("{slot}."))));
    // A choice of attribute for a passive that is not taken counts for nothing.
    let taken: BTreeMap<String, Vec<String>> = all.iter().filter(|(key, _)| key.contains("/Tree/Spec#") && key.ends_with(".nodes")).map(|(key, nodes)| (key.replace(".nodes", "/"), nodes.split(',').map(String::from).collect())).collect();
    for (key, nodes) in all.iter_mut().filter(|(key, _)| key.contains("/Overrides/AttributeOverride.")) {
        let Some((_, taken)) = taken.iter().find(|(spec, _)| key.starts_with(spec.as_str())) else { continue };
        *nodes = nodes.split(',').filter(|id| taken.iter().any(|own| own == id)).collect::<Vec<_>>().join(",");
    }
    all.retain(|key, nodes| !(nodes.is_empty() && key.contains("/Overrides/AttributeOverride.")));
    if !all.keys().any(|key| key.contains("LevellingPath/")) {
        all.retain(|key, _| !key.contains("LevellingPath"));
    }
    Ok(all)
}

/// One line for each part of the build that differs. A part only one side has is shown with what it holds.
pub fn by_element(pob: &BTreeMap<String, String>, native: &BTreeMap<String, String>) -> Vec<String> {
    let element = |key: &str| key.rsplit_once('.').filter(|(_, name)| !name.contains(['/', ']'])).map_or(key, |(own, _)| own).to_string();
    let short = |own: &str| own.split('/').skip(2).collect::<Vec<_>>().join("/");
    let mut out = Vec::new();
    let mut alone: Vec<String> = Vec::new();
    for (key, text) in pob.iter().map(|entry| (entry, native)).chain(native.iter().map(|entry| (entry, pob))).filter(|((key, _), other)| !other.contains_key(*key)).map(|(entry, _)| entry) {
        let own = element(key);
        let (side, held, other) = if pob.contains_key(key) { ("PoB", pob, native) } else { ("native", native, pob) };
        // PoB writes the first minion and part of a skill once a calculation reached it.
        if side == "PoB" && (key.contains(".skillMinion") || key.contains(".skillPart") && text == "1") {
            continue;
        }
        if own != *key && other.contains_key(&own) {
            out.push(format!("{}: only {side} has {} = {text}", short(&own), &key[own.len()..]));
        } else if own == *key && !alone.iter().any(|above| own.starts_with(&format!("{above}/"))) {
            let inside = held.range(own.clone()..).take_while(|(key, _)| key.starts_with(&own)).filter(|(_, text)| !text.is_empty());
            let inside: Vec<String> = inside.map(|(key, text)| format!("{}={text}", &key[own.len()..])).collect();
            out.push(format!("{}: only {side} has it: {}", short(&own), inside.join(" ").chars().take(260).collect::<String>()));
            alone.push(own);
        }
    }
    let shared = pob.iter().filter(|(key, text)| native.get(*key).is_some_and(|own| own != *text)).map(|(key, text)| (key.clone(), text.clone()));
    let shared: BTreeMap<String, String> = shared.collect();
    let theirs = shared.keys().filter_map(|key| Some((key.clone(), native.get(key)?.clone()))).collect();
    out.extend(entry_differences("", &shared, &theirs));
    out
}

const UNORDERED: &[&str] = &[".dynamicNodes", ".dynamicGroups", ".links", ".depends", ".reveal", ".findings", ".warnings", ".uniqueSlots"];

pub fn answer_paths(at: &str, a: &Value, b: &Value, out: &mut BTreeMap<String, String>) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            let counted = |key: &&String| !["rev", "generation", "checkpointScope", "findingsRev"].contains(&key.as_str());
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))).filter(counted) {
                answer_paths(&format!("{at}.{key}"), a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() && UNORDERED.iter().any(|own| at.ends_with(own)) => {
            let sorted = |list: &[Value]| {
                let mut list = list.to_vec();
                list.sort_by_cached_key(|own| if own["id"].is_null() { own.to_string() } else { own["id"].to_string() });
                list
            };
            sorted(a).iter().zip(&sorted(b)).for_each(|(a, b)| answer_paths(&format!("{at}[]"), a, b, out));
        }
        (Value::String(a), Value::String(b)) if a.contains("{base:") && base_lines_sorted(a) == base_lines_sorted(b) => {}
        (Value::String(a), Value::String(b)) if at.ends_with(".summary") && [a, b].iter().all(|own| own.trim_matches(['^', '7', '-', '\n']).is_empty()) => {}
        (Value::Null, Value::Number(one)) if at.ends_with(".mainActiveSkill") && one.as_f64() == Some(1.0) => {}
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).for_each(|(a, b)| answer_paths(&format!("{at}[]"), a, b, out)),
        _ if a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-9) => {}
        _ => {
            let short = |value: &Value| value.to_string().chars().take(160).collect::<String>();
            out.entry(at.into()).or_insert_with(|| format!("{} / {}", short(a), short(b)));
        }
    }
}

impl Pair {
    pub fn pob_xml(&self) -> Result<String, Error> {
        let answer = self.pob.call("save_build_xml", json!({ "native": true }))?.result;
        Ok(answer["xml"].as_str().unwrap_or_default().into())
    }

    pub fn open(&self, xml: &str) -> Result<(), Error> {
        // The bridge keeps the ignored findings of the build before.
        self.pob.eval("local own = main and main.modes and main.modes.BUILD if own then own.__reduxIgnored, own.__reduxFirst = nil, nil end")?;
        self.pob.call("load_build_xml", json!({ "xml": xml }))?;
        self.pob.call("load_build_xml", json!({ "xml": xml }))?;
        self.session.borrow_mut().call("load_build_xml", &json!({ "xml": xml })).map_err(failed)?;
        Ok(())
    }

    pub fn difference(&self) -> Result<Vec<String>, Error> {
        let (pob, native) = (self.pob_xml()?, self.session.borrow().saved_xml().map_err(failed)?);
        if let Some(folder) = &self.keep {
            std::fs::write(folder.join("pob.xml"), &pob)?;
            std::fs::write(folder.join("native.xml"), &native)?;
        }
        let (pob, native) = (saved("PoB", &pob)?, saved("native", &native)?);
        Ok(by_element(&pob, &native))
    }

    /// The numbers PoB gives for the native save, against those for its own.
    fn numbers(&self) -> Result<Vec<String>, Error> {
        let (pob, native) = (self.pob_xml()?, self.session.borrow().saved_xml().map_err(failed)?);
        let of = |xml: &str| {
            self.pob.call("load_build_xml", json!({ "xml": xml }))?;
            self.pob.call("load_build_xml", json!({ "xml": xml }))?;
            stats(&self.pob)
        };
        let (a, b) = (of(&pob)?, of(&native)?);
        Ok(stat_differences("PoB calculates", &a, &b).into_iter().take(5).collect())
    }

    /// Sidebar numbers of the native session that are not PoB's, by name.
    pub fn sidebar(&self) -> Result<BTreeMap<String, String>, Error> {
        let theirs = stats(&self.pob)?;
        let session = self.session.borrow();
        let outputs = session.engine().outputs().map_err(failed)?;
        let number = |name: &str| match name.strip_prefix("Minion.") {
            Some(name) => outputs.minion.as_ref().and_then(|minion| minion.get(name)),
            None => outputs.player.get(name),
        };
        let pairs = theirs.as_object().into_iter().flatten().filter_map(|(name, value)| Some((name, value.as_f64()?, number(name)?)));
        let differing = pairs.filter(|(_, a, b)| (a - b).abs() > (1e-6 * a.abs().max(b.abs())).max(0.01));
        Ok(differing.map(|(name, a, b)| (name.clone(), format!("{a} / {b}"))).collect())
    }

    fn steps_back(&self) -> Result<Option<String>, Error> {
        let mut session = self.session.borrow_mut();
        let before = session.saved_xml().map_err(failed)?;
        for method in ["undo", "redo"] {
            for _ in 0..5 {
                session.call(method, &Value::Null).map_err(failed)?;
            }
        }
        let after = session.saved_xml().map_err(failed)?;
        Ok((after != before).then(|| "undo and redo do not come back to the same build".into()))
    }

    fn next_edit(&self, seed: u64, only: &[String]) -> Result<Option<Value>, Error> {
        for turn in 0..200 {
            let seed = (seed + turn * 7919) % (1 << 31);
            let call = self.pob.eval(&format!("return (function(...)\n{RANDOM_LUA}\nend)({seed})"))?;
            let method = call[0].as_str().unwrap_or_default();
            if (only.is_empty() || only.iter().any(|own| own == method)) && Session::methods().any(|own| own == method) {
                return Ok(Some(call));
            }
        }
        Ok(None)
    }

    fn check(&self, stage: &Value, corpus_dir: &Path, o: &Opts) -> Result<Vec<String>, Error> {
        let file = std::fs::read_to_string(stage_file(stage, corpus_dir))?;
        self.open(&file)?;
        let mut out: Vec<String> = self.difference()?.into_iter().map(|at| format!("open: {at}")).collect();
        if !out.is_empty() {
            self.open(&self.pob_xml()?)?;
        }
        // PoB writes the text of its items anew when it opens a build. The save check compares what both read from it.
        out.retain(|at| !at.contains("/Items/Item["));
        out.truncate(6);
        let id = stage["id"].as_str().unwrap_or_default();
        let mut known = if o.sidebar { self.sidebar()? } else { BTreeMap::new() };
        out.extend(known.iter().take(4).map(|(name, values)| format!("open: sidebar {name}: {values}")));
        let own = id.bytes().fold(o.seed, |seed, byte| seed.wrapping_mul(31).wrapping_add(u64::from(byte)));
        for step in 0..o.steps {
            let roll = own.wrapping_add(step as u64 * 104_729).wrapping_mul(6_364_136_223_846_793_005) >> 34;
            let Some(call) = self.next_edit(roll, &o.only)? else { break };
            let method = call[0].as_str().unwrap_or_default();
            let params = if call[1].is_array() { json!({}) } else { call[1].clone() };
            if let Some(folder) = &self.keep {
                std::fs::write(folder.join(format!("edit-{step}.txt")), format!("{method} {params}"))?;
            }
            let theirs = self.pob.call(method, params.clone());
            // PoB takes an item off after the calculation that still counted it.
            self.pob.eval("local build = main.modes.BUILD; build.buildFlag = true; runCallback('OnFrame'); return true")?;
            let ours = self.session.borrow_mut().call(method, &params);
            let mut found = Vec::new();
            match (&theirs, &ours) {
                (Ok(theirs), Ok(ours)) if o.answers => {
                    let mut paths = BTreeMap::new();
                    answer_paths("", &theirs.result, ours, &mut paths);
                    found.extend(paths.into_iter().map(|(at, values)| format!("answer {method}{at}: {values}")));
                }
                (Ok(_), Err(e)) => found.push(format!("only the native engine refuses: {e}")),
                (Err(e), Ok(_)) => found.push(format!("only PoB refuses: {e}")),
                _ => {}
            }
            out.extend(found.into_iter().map(|at| format!("{step} {method}: {at}")));
            let differing = self.difference()?;
            if !differing.is_empty() {
                if let Some(folder) = &self.keep {
                    std::fs::copy(folder.join("pob.xml"), folder.join("pob-differs.xml"))?;
                    std::fs::copy(folder.join("native.xml"), folder.join("native-differs.xml"))?;
                }
                out.extend(differing.iter().take(6).map(|at| format!("{step} {method} {params}: {at}")));
                self.open(&self.pob_xml()?)?;
            } else if method == "import_tree_url" {
                // PoB keeps marks of the tree before a link, and a click on them does nothing.
                self.open(&self.pob_xml()?)?;
            }
            if o.sidebar {
                let now = self.sidebar()?;
                if differing.is_empty() {
                    let new = now.iter().filter(|(name, _)| !known.contains_key(*name));
                    out.extend(new.take(4).map(|(name, values)| format!("{step} {method} {params}: sidebar {name}: {values}")));
                }
                known = now;
            }
        }
        out.extend(self.steps_back()?);
        out.extend(self.numbers()?);
        Ok(out)
    }
}

pub fn boot(cfg: &EngineConfig, data: Option<&Path>, keep: Option<&Path>) -> Result<Pair, Error> {
    let pob = EngineHandle::spawn(cfg.clone());
    pob.wait_ready()?;
    pob.call("idle_step", json!({ "hold": true }))?;
    pob.call("fixed_routes", json!({ "on": true }))?;
    let game = if pob.call("build_rev", Value::Null)?.result["game"] == "poe2" { Game::Poe2 } else { Game::Poe1 };
    let engine = data.map_or_else(|| ReduxEngine::boot_from_pob_root(game, &cfg.pob_root), |own| ReduxEngine::boot_from_data_files(game, own)).map_err(failed)?;
    Ok(Pair { keep: keep.map(Path::to_path_buf), pob, session: RefCell::new(Session::new(engine).map_err(failed)?) })
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (stages, corpus_dir) = chosen_stages(&o.stages)?;
    each_stage(&stages, o.stages.jobs, || boot(&cfg, o.data.as_deref(), o.keep.as_deref()), |pair, stage| pair.check(stage, &corpus_dir, &o))
}
