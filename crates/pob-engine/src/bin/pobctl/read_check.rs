use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use redux_core::{parse_build_xml, Build};
use redux_engine::reads::{answer, methods, Party, Session};
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

pub struct Opts {
    pub index: PathBuf,
    pub data: PathBuf,
    pub ids: Vec<String>,
    pub methods: Vec<String>,
    pub limit: Option<usize>,
    pub every: usize,
    pub full: bool,
    pub jobs: usize,
    /// Where the answers that differ are written.
    pub keep: Option<PathBuf>,
}

// PoB writes these in the order of a Lua hash table, which changes from run to run.
const UNORDERED: &[&str] = &[".gems", ".dynamicNodes", ".dynamicGroups", ".depends", ".reveal", ".findings", ".warnings", ".names", ".uniqueSlots"];

#[derive(Default)]
struct Tally {
    calls: usize,
    alike: usize,
    builds: usize,
    builds_alike: usize,
    native_ms: f64,
    pob_ms: f64,
    fields: BTreeMap<String, (usize, String)>,
    /// Calls and builds that differ only for the reasons in `because`.
    explained: usize,
    builds_explained: usize,
    because: BTreeMap<&'static str, usize>,
}

/// Compares the whole JSON of every reading command the native engine answers with PoB's. The native engine starts from our data files and reads no Lua.
pub fn run(cfg: EngineConfig, opts: Opts) -> Result<Value, Error> {
    let data = crate::read_json(&opts.index)?;
    let corpus_dir = std::path::absolute(&opts.index)?.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = crate::corpus_selection(&data, None);
    stages.retain(|s| match opts.ids.is_empty() {
        true => opts.full || s["core"] == true,
        false => opts.ids.iter().any(|id| s["id"].as_str().is_some_and(|own| own.starts_with(id.as_str()))),
    });
    let stages: Vec<Value> = stages.into_iter().step_by(opts.every.max(1)).take(opts.limit.unwrap_or(usize::MAX)).collect();
    if let Some(unknown) = opts.methods.iter().find(|name| !methods().any(|own| own == name.as_str())) {
        return Err(Error::Other(format!("the native engine does not answer {unknown}")));
    }
    let chosen: Vec<&str> = methods().filter(|name| opts.methods.is_empty() || opts.methods.iter().any(|own| own == name)).collect();
    let next = AtomicUsize::new(0);
    let tallies: Mutex<BTreeMap<&str, Tally>> = Mutex::default();
    let failed: Mutex<Vec<String>> = Mutex::default();
    let whole = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..opts.jobs {
            let spawned = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
                let engine = EngineHandle::spawn(cfg.clone());
                let poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let native = match ReduxEngine::boot_from_data_files(if poe2 { Game::Poe2 } else { Game::Poe1 }, &opts.data) {
                    Ok(native) => native,
                    Err(e) => return failed.lock().unwrap().push(e.to_string()),
                };
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = stage["id"].as_str().unwrap_or("?");
                    match check(&engine, &native, stage, &corpus_dir, &chosen, &tallies, opts.keep.as_deref()) {
                        Ok(alike) => drop(whole.fetch_add(usize::from(alike), Ordering::Relaxed)),
                        Err(e) => failed.lock().unwrap().push(format!("{id} {e}")),
                    }
                }
            });
            if let Err(e) = spawned {
                failed.lock().unwrap().push(e.to_string());
            }
        }
    });
    let rows: BTreeMap<&str, Value> = tallies.into_inner().unwrap().into_iter().map(|(name, own)| (name, row(own))).collect();
    Ok(json!({ "builds": stages.len(), "buildsAlike": whole.into_inner(), "methods": rows, "failed": failed.into_inner().unwrap() }))
}

fn row(own: Tally) -> Value {
    let mut fields: Vec<_> = own.fields.into_iter().collect();
    fields.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
    let shown: Vec<String> = fields.iter().take(25).map(|(field, (count, sample))| format!("{count}x {field}: {sample}")).collect();
    let calls = own.calls.max(1) as f64;
    json!({
        "calls": own.calls, "alike": own.alike, "builds": own.builds, "buildsAlike": own.builds_alike,
        "nativeMs": own.native_ms / calls, "pobMs": own.pob_ms / calls, "differentFields": fields.len(), "differences": shown,
        "alikeOrExplained": own.alike + own.explained, "buildsAlikeOrExplained": own.builds_explained, "because": own.because,
    })
}

fn session_of(pob: &Value, build: &Build) -> Session {
    Session {
        name: pob["name"].as_str().unwrap_or_default().to_string(),
        file: pob["file"].as_str().map(str::to_string),
        rev: pob["rev"].as_u64().unwrap_or_default(),
        generation: pob["generation"].as_u64().unwrap_or_default(),
        checkpoint_scope: pob["checkpointScope"].clone(),
        unsaved: pob["unsaved"] == true,
        findings_rev: pob["findingsRev"].as_u64().unwrap_or_default(),
        companion_set: None,
        party: Party::of(build),
    }
}

fn check<'a>(
    engine: &EngineHandle,
    native: &ReduxEngine,
    stage: &Value,
    corpus_dir: &Path,
    methods: &[&'a str],
    tallies: &Mutex<BTreeMap<&'a str, Tally>>,
    keep: Option<&Path>,
) -> Result<bool, Error> {
    let id = stage["id"].as_str().unwrap_or("?");
    crate::load_stage(engine, stage, corpus_dir)?;
    let saved = || -> Result<(Value, Build), Error> {
        let xml = engine.call("save_build_xml", json!({ "native": true }))?.result;
        let build = parse_build_xml(xml["xml"].as_str().unwrap_or_default()).map_err(|e| Error::Other(e.to_string()))?;
        Ok((xml, build))
    };
    let (mut xml, mut build) = saved()?;
    // No build of the corpus has a levelling path, so every second PoE2 build gets one that is out of order; PoB's PoE1 fails on any path.
    if build.game == Game::Poe2 && methods.contains(&"get_levelling_path") && id.bytes().last().is_some_and(|last| last % 2 == 0) {
        let path = engine.call("start_levelling_path", Value::Null)?.result;
        let steps = path["path"]["steps"].as_array().map_or(&[][..], Vec::as_slice);
        for step in steps.iter().rev().step_by(9).take(4) {
            let _ = engine.call("path_take_next", json!({ "id": step["id"], "after": steps.len() / 3 }));
        }
        (xml, build) = saved()?;
    }
    native.set_build(build.clone()).map_err(|e| Error::Other(e.to_string()))?;
    let build_file = std::env::temp_dir().join(format!("read-check-{}-{id}.xml", std::process::id()));
    if methods.iter().any(|method| matches!(*method, "code_game" | "build_file_code")) {
        std::fs::write(&build_file, xml["xml"].as_str().unwrap_or_default())?;
    }
    let mut whole = true;
    let mut is_settled = false;
    // Reading the options fills PoB's skill lists for the other weapon set, but leaves that set's gem levels in its tooltips.
    let (fresh, settled): (Vec<&str>, Vec<&str>) = methods.iter().partition(|method| matches!(**method, "gem_tooltip" | "skill_info"));
    for method in fresh.into_iter().chain(settled) {
        if !is_settled && !matches!(method, "gem_tooltip" | "skill_info") {
            engine.call("list_config_options", Value::Null)?;
            is_settled = true;
        }
        let mut build_alike = true;
        let mut build_explained = true;
        for params in cases(method, &build, native, &build_file) {
            let session = session_of(&engine.call("get_build", Value::Null)?.result, &build);
            let started = Instant::now();
            let mut theirs = engine.call(method, params.clone()).map(|answer| answer.result);
            let pob_ms = started.elapsed().as_secs_f64() * 1000.0;
            if let (true, Ok(theirs)) = (method == "item_preview", theirs.as_mut()) {
                // Only the app gives PoB the number of the open build.
                theirs["generation"] = session.generation.into();
            }
            let started = Instant::now();
            let mut ours = answer(native, &session, method, &params);
            if method.ends_with("_breakdown") {
                theirs.iter_mut().chain(ours.iter_mut().flatten()).for_each(crate::sort_table_rows);
            }
            let native_ms = started.elapsed().as_secs_f64() * 1000.0;
            let mut found = Vec::new();
            let both = keep.map(|_| json!({ "params": params, "pob": theirs.as_ref().ok(), "native": ours.as_ref().and_then(|own| own.as_ref().ok()) }));
            match (theirs, ours) {
                (Ok(theirs), Some(Ok(ours))) if method == "build_file_code" => {
                    let xml = |own: &Value| redux_core::share_code::decode(own["code"].as_str().unwrap_or_default()).ok();
                    if xml(&theirs).is_none() || xml(&theirs) != xml(&ours) {
                        found.push((".code".into(), "another build".into()));
                    }
                }
                (Ok(theirs), Some(Ok(ours))) => compare(&mut String::new(), &theirs, &ours, &mut found),
                (Err(theirs), Some(Err(ours))) => {
                    if !theirs.to_string().contains(ours.to_string().trim_start_matches("invalid data: ")) {
                        found.push(("error".into(), format!("{theirs} / {ours}")));
                    }
                }
                (Ok(_), Some(Err(ours))) => found.push(("error".into(), format!("PoB answers / {ours}"))),
                (Err(theirs), Some(Ok(_))) => found.push(("error".into(), format!("{theirs} / the native engine answers"))),
                (_, None) => found.push(("error".into(), "not answered".into())),
            }
            let reasons = if found.is_empty() { None } else { explain(engine, native, &session, method, &params, &found)? };
            if let (Some(dir), Some(both), false) = (keep, both, found.is_empty() || reasons.is_some()) {
                let case = params.to_string().replace(|c: char| !c.is_ascii_alphanumeric(), "");
                let _ = std::fs::write(dir.join(format!("{method}-{id}-{case}.json")), both.to_string());
            }
            build_explained &= found.is_empty() || reasons.is_some();
            let mut tallies = tallies.lock().unwrap();
            let own = tallies.entry(method).or_default();
            own.explained += usize::from(reasons.is_some());
            for reason in reasons.into_iter().flatten() {
                *own.because.entry(reason).or_default() += 1;
            }
            own.calls += 1;
            own.alike += usize::from(found.is_empty());
            own.native_ms += native_ms;
            own.pob_ms += pob_ms;
            build_alike &= found.is_empty();
            let mut counted = BTreeSet::new();
            for (field, sample) in found {
                if counted.insert(field.clone()) {
                    own.fields.entry(field).or_insert_with(|| (0, format!("{id} {params} {sample}"))).0 += 1;
                }
            }
        }
        let mut tallies = tallies.lock().unwrap();
        let own = tallies.entry(method).or_default();
        own.builds += 1;
        own.builds_alike += usize::from(build_alike);
        own.builds_explained += usize::from(build_explained);
        whole &= build_alike;
    }
    Ok(whole)
}

const ROUTED: &[&str] = &["node_info", "node_hover", "node_path", "node_compare", "path_plan", "search_tree", "alloc_cost"];

const LEVELLED: &[&str] = &["gem_tooltip", "skill_info"];

/// Why an answer differs although neither is wrong, or although PoB's is. None when any field has no such reason.
fn explain(engine: &EngineHandle, native: &ReduxEngine, session: &Session, method: &str, params: &Value, found: &[(String, String)]) -> Result<Option<BTreeSet<&'static str>>, Error> {
    let known = |found: &[(String, String)]| found.iter().map(|(field, sample)| reason(field, sample)).collect::<Option<BTreeSet<_>>>();
    if let Some(reasons) = known(found) {
        return Ok(Some(reasons));
    }
    if LEVELLED.contains(&method) {
        let shown = |on: bool| engine.eval(&format!("return (function(...)\n{}\nend)({on})", include_str!("shown_levels.lua")));
        shown(true)?;
        let theirs = engine.call(method, params.clone());
        shown(false)?;
        let (Ok(theirs), Some(Ok(ours))) = (theirs, answer(native, session, method, params)) else { return Ok(None) };
        let mut left = Vec::new();
        compare(&mut String::new(), &theirs.result, &ours, &mut left);
        return Ok(known(&left).map(|mut reasons| {
            reasons.insert("PoB shows a gem at another level than it calculates with");
            reasons
        }));
    }
    if method == "gem_search" {
        let (Ok(theirs), Some(Ok(ours))) = (engine.call(method, params.clone()), answer(native, session, method, params)) else { return Ok(None) };
        return Ok(same_gems(theirs.result, ours));
    }
    if method == "build_warnings" {
        let (Ok(theirs), Some(Ok(ours))) = (engine.call(method, params.clone()), answer(native, session, method, params)) else { return Ok(None) };
        return Ok(same_warnings(theirs.result, ours));
    }
    if !ROUTED.contains(&method) {
        return Ok(None);
    }
    engine.call("fixed_routes", json!({ "on": true }))?;
    let theirs = engine.call(method, params.clone());
    engine.call("fixed_routes", json!({ "on": false }))?;
    let (Ok(theirs), Some(Ok(ours))) = (theirs, answer(native, session, method, params)) else { return Ok(None) };
    if method == "path_plan" && same_worth(&theirs.result, &ours) {
        return Ok(Some(BTreeSet::from(["PoB settles routes of the same length and score by the order of a Lua table"])));
    }
    let mut left = Vec::new();
    compare(&mut String::new(), &theirs.result, &ours, &mut left);
    Ok(known(&left).map(|mut reasons| {
        reasons.insert("PoB settles equally short routes by the order of a Lua table");
        reasons
    }))
}

/// The same warnings, but for the explosion that PoB counts as one more gem group.
fn same_warnings(mut theirs: Value, mut ours: Value) -> Option<BTreeSet<&'static str>> {
    let counted = |answer: &mut Value| {
        let lines = answer["warnings"].as_array_mut()?;
        let at = lines.iter().position(|line| line.as_str().is_some_and(|line| line.starts_with("You have too many gem groups")))?;
        let line = lines.remove(at).as_str()?.to_string();
        let numbers: Vec<i64> = line.split(|c: char| !c.is_ascii_digit()).filter_map(|own| own.parse().ok()).collect();
        Some((numbers[0], numbers[1]))
    };
    let (theirs_most, theirs_used) = counted(&mut theirs)?;
    let is_one_more = counted(&mut ours).map_or(theirs_used == theirs_most + 1, |(most, used)| most == theirs_most && used + 1 == theirs_used);
    (is_one_more && theirs == ours).then(|| BTreeSet::from(["PoB counts the explosion skill it adds itself as a gem group"]))
}

/// The same gems with the same numbers, in an order that only rounding or an unread global effect changes.
fn same_gems(theirs: Value, ours: Value) -> Option<BTreeSet<&'static str>> {
    let by_id = |mut answer: Value| {
        let gems = answer["gems"].as_array_mut().map(std::mem::take).unwrap_or_default();
        answer["gems"] = gems.into_iter().map(|gem| (gem["gemId"].as_str().unwrap_or_default().to_string(), gem)).collect::<serde_json::Map<_, _>>().into();
        answer
    };
    let (mut theirs, ours) = (by_id(theirs), by_id(ours));
    let mut reasons = BTreeSet::new();
    for (id, gem) in theirs["gems"].as_object_mut()? {
        if gem["support"] == false && gem["dps"].is_number() && ours["gems"].get(id).is_some_and(|own| own["dps"].is_null()) {
            gem.as_object_mut()?.retain(|name, _| name != "dps" && name != "dpsDiff");
            reasons.insert("PoB ranks some skill gems only after it has read their stats for an earlier build");
        }
    }
    let mut left = Vec::new();
    compare(&mut String::new(), &theirs, &ours, &mut left);
    if reasons.is_empty() {
        reasons.insert("the order of gems whose numbers are equal but for rounding");
    }
    left.is_empty().then_some(reasons)
}

/// Two plans of the same length and score, each with steps that add up to that score.
fn same_worth(theirs: &Value, ours: &Value) -> bool {
    let adds_up = |plan: &Value| {
        let steps = plan["path"].as_array().map_or(&[][..], Vec::as_slice);
        let ids: BTreeSet<Option<u64>> = steps.iter().map(|step| step["id"].as_u64()).collect();
        let worth: f64 = steps.iter().filter_map(|step| step["value"].as_f64()).sum();
        steps.len() as f64 == plan["points"].as_f64().unwrap_or(-1.0) && worth == plan["score"].as_f64().unwrap_or(-1.0) && ids.contains(&plan["id"].as_u64())
    };
    let same = |name: &str| theirs[name].is_number() && theirs[name].as_f64() == ours[name].as_f64();
    ["id", "points", "shortest", "extra", "score"].iter().all(|name| same(name)) && adds_up(theirs) && adds_up(ours)
}

fn reason(field: &str, sample: &str) -> Option<&'static str> {
    if field == ".given" && sample.ends_with(" / null") {
        return Some("the buffs this build gives a party are not native yet");
    }
    if sample.starts_with("\"table: 0x") && sample.ends_with("/ \"table\"") {
        return Some("PoB gives the address of a Lua table");
    }
    if field.starts_with(".config.quest") && sample.ends_with(": false / no field") {
        return Some("PoB's save leaves out a quest option that is off");
    }
    if field.ends_with(".reminder[] count") && sample.starts_with("0 / ") {
        return Some("PoB empties the reminder text of a passive that a jewel changed once");
    }
    None
}

/// What the overview page asks for.
const OVERVIEW_FIELDS: &[&str] = &[
    "FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage", "AverageHit", "Speed", "CritChance", "CritMultiplier", "HitChance", "Life",
    "EnergyShield", "Mana", "Spirit", "TotalEHP", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "PhysicalMaximumHitTaken",
    "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken", "Armour", "Evasion", "MeleeEvadeChance",
    "EffectiveBlockChance", "EffectiveSpellBlockChance", "EffectiveSpellSuppressionChance", "LifeRegenRecovery", "ManaRegenRecovery",
    "EnergyShieldRegenRecovery", "EffectiveMovementSpeedMod", "Rage", "MaximumRage", "CurrentDarkness", "MaximumDarkness", "Nightguard", "Ward",
    "Minion.CombinedDPS", "Minion.TotalDPS", "Minion.Speed", "Minion.CritChance", "Minion.CritMultiplier", "Minion.HitChance",
];

/// Every kind of passive, spread over the tree, and more of those the build takes.
fn some_nodes(build: &Build, native: &ReduxEngine) -> Vec<u32> {
    let Some(spec) = build.active_spec_ref() else { return Vec::new() };
    let mut taken: Vec<u32> = spec.allocated.iter().copied().collect();
    let mut all: Vec<u32> = native.tree_for_build(build).nodes().iter().map(|node| node.id).collect();
    taken.sort_unstable();
    all.sort_unstable();
    let shift = build.level as usize;
    let mut out: Vec<u32> = taken.iter().copied().skip(shift % 5).step_by(12).collect();
    out.extend(all.iter().copied().skip(shift).step_by(310));
    out.extend(spec.jewel_sockets.keys().copied().min());
    out.extend(spec.mastery_effects.keys().copied().min());
    out
}

fn cases(method: &str, build: &Build, native: &ReduxEngine, file: &Path) -> Vec<Value> {
    match method {
        "spec_alloc" => (1..=build.specs.len() + 1).map(|index| json!({ "index": index })).collect(),
        "list_classes" => vec![json!({}), json!({ "version": if build.game == Game::Poe2 { "0_5" } else { "3_28" } }), json!({ "version": "9_9" })],
        "node_info" | "node_path" | "alloc_cost" | "node_hover" => {
            let sets = |id: u32| if build.game == Game::Poe2 && id.is_multiple_of(3) { json!({ "id": id, "weaponSet": 1 + id % 2 }) } else { json!({ "id": id }) };
            some_nodes(build, native).into_iter().map(|id| if method == "node_info" { json!({ "id": id }) } else { sets(id) }).chain([json!({ "id": 1 })]).collect()
        }
        "path_plan" => {
            let goals = ["short", "defence", "damage", "speed", "attributes", "Fire"];
            let ids = some_nodes(build, native).into_iter().enumerate();
            ids.map(|(at, id)| json!({ "id": id, "objective": goals[at % goals.len()], "max_extra": at % 4 })).chain([json!({ "id": 1 })]).collect()
        }
        "gem_tooltip" | "skill_info" => {
            let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
            let own = groups.iter().enumerate().flat_map(|(group, own)| (0..own.gems.iter().filter(|gem| !gem.imbued).count()).map(move |gem| json!({ "groupIndex": group + 1, "gemIndex": gem + 1 })));
            let start = groups.iter().map(|group| group.gems.len()).sum::<usize>();
            let mut ids: Vec<&String> = native.skills().gems_by_id.keys().collect();
            ids.sort();
            let loose = ids.iter().skip(start % 40).step_by(40).map(|id| json!({ "gemId": id }));
            let mut calls: Vec<Value> = own.chain(loose).collect();
            if method == "gem_tooltip" {
                let main = build.main_group_index();
                let count = groups.get(main).map_or(0, |group| group.gems.iter().filter(|gem| !gem.imbued).count());
                calls.extend((1..=count).map(|gem| json!({ "groupIndex": main + 1, "gemIndex": gem, "compare": true })));
                calls.extend(ids.iter().skip(start % 90).step_by(90).map(|id| json!({ "gemId": id, "groupIndex": main + 1, "compare": true })));
            }
            calls
        }
        "power_stat_values" => {
            let listed = answer(native, &Session::default(), "power_stats", &json!({})).and_then(|own| own.ok()).unwrap_or_default();
            let names: Vec<&Value> = listed["stats"].as_array().into_iter().flatten().map(|own| &own["stat"]).filter(|own| own.is_string()).collect();
            names.chunks(4).map(|names| json!({ "stats": names })).chain([json!({ "stats": ["Life", "NoSuchStat"] }), json!({})]).collect()
        }
        "calc_cell_breakdown" => {
            let tab = answer(native, &Session::default(), "calc_sections", &json!({})).and_then(|own| own.ok()).unwrap_or_default();
            crate::shown_cells(&tab, &Value::Null).into_iter().map(|(_, params)| params).collect()
        }
        "sidebar_breakdown" | "stat_breakdown" => {
            let sidebar = answer(native, &Session::default(), "get_sidebar", &json!({})).and_then(|own| own.ok()).unwrap_or_default();
            let lines = crate::explained_lines(&sidebar).into_iter().map(|(_, params)| params);
            let of_stat = |params: Value| {
                let row = &sidebar["rows"][params["rowIndex"].as_u64().unwrap_or(1) as usize - 1];
                json!({ "stat": row["stat"], "actor": row["actor"] })
            };
            if method == "stat_breakdown" { lines.map(of_stat).collect() } else { lines.collect() }
        }
        "code_game" => {
            let xml = std::fs::read_to_string(file).unwrap_or_default();
            let code = |xml: &str| redux_core::share_code::encode(xml).unwrap_or_default();
            vec![json!({}), json!({ "code": code(&xml) }), json!({ "code": code(&xml).trim_end_matches('=') }), json!({ "code": code("<Other>") })]
        }
        "build_file_code" => vec![json!({}), json!({ "path": file }), json!({ "path": file.with_extension("none") })],
        "stage_limits" => [json!({})].into_iter().chain([1, 9, 24, 36, 55, 64, 66, 90, 100].map(|level| json!({ "level": level }))).collect(),
        "class_change_check" => (0..8).map(|class| json!({ "classId": class })).collect(),
        "minion_library" => vec![json!({}), json!({ "kind": "beast" })],
        "node_tattoos" => {
            let nodes = some_nodes(build, native).into_iter();
            nodes.map(|id| json!({ "node": id, "legacy": id % 2 == 0 })).chain([json!({}), json!({ "node": 1 })]).collect()
        }
        "node_compare" => {
            let way = |id: u32| {
                let hover = answer(native, &Session::default(), "node_hover", &json!({ "id": id }))?.ok()?;
                hover["path"].as_array().filter(|own| !own.is_empty()).cloned()
            };
            some_nodes(build, native).into_iter().map(|id| json!({ "id": id, "path": way(id) })).collect()
        }
        "spec_compare" => {
            let count = build.specs.len();
            (1..=count + 1).map(|index| json!({ "index": index })).chain((2..=count).map(|index| json!({ "index": index, "base": index - 1 }))).collect()
        }
        "get_overview_stats" => vec![json!({ "fields": OVERVIEW_FIELDS }), json!({})],
        "get_stats" => vec![json!({ "fields": OVERVIEW_FIELDS }), json!({ "fields": ["life", "fire_resist", "lightning resistance", "ehp", "resist"] }), json!({})],
        "gem_toggle_dps" | "skill_choice_damage" => {
            let groups = build.active_skill_set_ref().map_or(0, |set| set.groups.len());
            (0..=groups).map(|index| json!({ "groupIndex": index })).collect()
        }
        "list_valid_supports" => {
            let groups = build.active_skill_set_ref().map_or(0, |set| set.groups.len());
            (0..=groups + 1).map(|index| json!({ "groupIndex": index })).chain([json!({ "groupIndex": 1, "imbued": true })]).collect()
        }
        "item_tooltip" | "item_preview" | "preview_item" | "item_detail" => {
            let worn = |slot: &str, id: &u32| build.items.get(id).filter(|_| *id != 0).map(|item| (slot.to_string(), item));
            let gear = build.active_item_set_ref().into_iter().flat_map(|set| &set.slots).filter_map(|(slot, id)| worn(slot, id));
            let jewels = build.active_spec_ref().into_iter().flat_map(|spec| &spec.jewel_sockets).filter_map(|(node, id)| worn(&format!("Jewel {node}"), id));
            let mut all: Vec<_> = gear.chain(jewels).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            // The next item of the build is tried in the slot that holds this one.
            let next = |at: usize| all[(at + 1) % all.len()].1;
            let case = |at: usize| {
                let (slot, item) = &all[at];
                match method {
                    "item_detail" => vec![json!({ "slot": slot })],
                    "item_preview" => vec![json!({ "raw": item.raw })],
                    "preview_item" => vec![json!({ "text": item.raw, "slot": slot }), json!({ "text": next(at).raw })],
                    _ => vec![json!({ "itemId": item.id, "slotName": slot }), json!({ "itemId": item.id }), json!({ "raw": item.raw, "slotName": slot, "dbMode": false })],
                }
            };
            (0..all.len()).flat_map(case).collect()
        }
        "body_rune_tooltip" => vec![json!({ "slot": "Helmet Rune #1" }), json!({ "slot": "Gloves Rune #1", "name": "Iron Rune" })],
        "gem_search" => {
            let groups = build.active_skill_set_ref().map_or(0, |set| set.groups.len()).min(8);
            let mut calls = vec![json!({ "limit": 3000, "groupIndex": build.main_group_index() + 1, "sortByDps": true }), json!({ "limit": 3000 }), json!({ "query": "fire:-spell", "limit": 3000 }), json!({ "query": "aoe", "limit": 3000, "sortByUncut": true, "onlySupports": false })];
            calls.extend((1..=groups).map(|index| json!({ "groupIndex": index, "limit": 3000 })));
            calls.extend((1..=groups.min(2)).filter(|_| build.game == Game::Poe1).map(|index| json!({ "groupIndex": index, "limit": 3000, "imbued": true, "onlySupports": true, "validOnly": true })));
            calls
        }
        "list_gems" => vec![json!({ "limit": 3000 }), json!({ "query": "ice", "limit": 3000, "maxLevel": 0 }), json!({ "limit": 3000, "onlySupports": true, "maxLevel": 40 })],
        "search_tree" => vec![json!({ "query": "life", "limit": 40 }), json!({ "type": "Keystone" }), json!({ "query": "chaos", "type": "Notable", "ascendancyName": "" })],
        "socket_nodes" => {
            let tree = native.tree_for_build(build);
            let sockets = tree.nodes().iter().filter(|node| node.kind == redux_core::NodeKind::Socket).map(|node| node.id);
            sockets.enumerate().step_by(6).map(|(at, id)| json!({ "id": id, "radiusIndex": at % 9 + 1 })).chain([json!({ "id": 3 })]).collect()
        }
        _ => vec![json!({})],
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(160) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

fn same_number(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-3)
}

fn sorted_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().filter(|line| !line.trim_matches(['^', '7', '-']).is_empty()).collect();
    lines.sort_unstable();
    lines
}

pub fn compare(path: &mut String, theirs: &Value, ours: &Value, found: &mut Vec<(String, String)>) {
    let length = path.len();
    match (theirs, ours) {
        (Value::Object(a), Value::Object(b)) => {
            for name in a.keys().chain(b.keys().filter(|name| !a.contains_key(*name))) {
                path.push('.');
                // Keyed by passive or variable: one row for all of them.
                path.push_str(if name.bytes().all(|b| b.is_ascii_digit()) { "#" } else { name });
                match (a.get(name), b.get(name)) {
                    (Some(a), Some(b)) => compare(path, a, b, found),
                    (Some(a), None) => found.push((path.clone(), format!("{name}: {} / no field", short(a)))),
                    (_, b) => found.push((path.clone(), format!("{name}: no field / {}", b.map(short).unwrap_or_default()))),
                }
                path.truncate(length);
            }
        }
        // PoB lists the lines of a party text in the order of a Lua table, and heads an empty one in several ways.
        (Value::String(a), Value::String(b)) if path.ends_with(".summary") && sorted_lines(a) == sorted_lines(b) => {}
        (Value::Array(a), Value::Array(b)) => {
            let sorted = |list: &[Value]| {
                let mut list: Vec<Value> = list.to_vec();
                list.sort_by_cached_key(Value::to_string);
                list
            };
            let (a, b) = if UNORDERED.contains(&path.as_str()) { (sorted(a), sorted(b)) } else { (a.clone(), b.clone()) };
            path.push_str("[]");
            if a.len() != b.len() {
                let extra = |list: &[Value], other: &[Value]| list.iter().find(|own| !other.contains(own)).map(short).unwrap_or_default();
                found.push((format!("{path} count"), format!("{} / {}, such as {} / {}", a.len(), b.len(), extra(&a, &b), extra(&b, &a))));
            } else {
                a.iter().zip(&b).for_each(|(a, b)| compare(path, a, b, found));
            }
            path.truncate(length);
        }
        (Value::Number(a), Value::Number(b)) if same_number(a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN)) => {}
        _ if theirs == ours => {}
        _ => found.push((path.clone(), format!("{} / {}", short(theirs), short(ours)))),
    }
}
