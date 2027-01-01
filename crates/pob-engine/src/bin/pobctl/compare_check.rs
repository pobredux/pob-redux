use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pob_engine::{EngineConfig, EngineHandle, Error};
use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

use crate::read_check::compare;
use crate::save_check::{chosen_stages, each_stage, failed, stage_file};
use crate::session_check::{by_element, saved};

pub struct Opts {
    pub stages: crate::save_check::Opts,
    pub data: PathBuf,
    /// Checks the first of two chosen builds beside the second.
    pub pair: bool,
    /// Reads only, without the copies.
    pub reads: bool,
}

#[derive(Default)]
struct Tally {
    calls: usize,
    alike: usize,
    fields: BTreeMap<String, (usize, String)>,
}

struct Pair {
    pob: EngineHandle,
    session: RefCell<Session>,
}

/// PoB keeps an item it has just refused, which no slot holds.
const FORGET_REFUSED: &str = "local tab = main.modes.BUILD.itemsTab
local id = tab.itemOrderList[#tab.itemOrderList]
for _, slot in pairs(tab.slots) do if slot.selItemId == id then return true end end
for _, set in pairs(tab.itemSets) do for _, slot in pairs(set) do if type(slot) == 'table' and slot.selItemId == id then return true end end end
if id then tab.items[id] = nil; table.remove(tab.itemOrderList) end
return true";

type Tallies = Mutex<BTreeMap<String, Tally>>;

impl Pair {
    /// Makes one call on both sides and counts what differs.
    fn both(&self, id: &str, method: &str, params: Value, tallies: &Tallies) -> Option<Value> {
        let theirs = self.pob.call(method, params.clone()).map(|answer| answer.result);
        let ours = self.session.borrow_mut().call(method, &params);
        if theirs.as_ref().is_err_and(|e| e.to_string().contains("does not fit")) {
            let _ = self.pob.eval(FORGET_REFUSED);
        }
        let mut found = Vec::new();
        match (&theirs, &ours) {
            (Ok(theirs), Ok(ours)) => compare(&mut String::new(), &keyed(theirs), &keyed(ours), &mut found),
            (Err(theirs), Err(ours)) if theirs.to_string().contains(ours.to_string().trim_start_matches("invalid data: ")) => {}
            (Err(theirs), Err(ours)) => found.push(("error".into(), format!("{theirs} / {ours}"))),
            (Ok(_), Err(ours)) => found.push(("error".into(), format!("PoB answers / {ours}"))),
            (Err(theirs), Ok(_)) => found.push(("error".into(), format!("{theirs} / the native engine answers"))),
        }
        let shown: String = params.to_string().chars().take(80).collect();
        count(tallies, method, found.into_iter().map(|(field, sample)| (field, format!("{id} {shown} {sample}"))).collect());
        theirs.ok()
    }

    fn reads(&self, id: &str, tallies: &Tallies) {
        self.both(id, "compare_list", json!({}), tallies);
        self.both(id, "compare_loadouts", json!({}), tallies);
        for method in ["compare_summary", "compare_config", "compare_items", "compare_skills"] {
            self.both(id, method, json!({}), tallies);
            self.both(id, method, json!({ "onlyDifferences": method != "compare_config" }), tallies);
        }
        self.both(id, "compare_tree", json!({}), tallies);
        self.both(id, "compare_report", json!({}), tallies);
    }

    fn saves(&self, id: &str, after: &str, tallies: &Tallies) -> Result<(), Error> {
        let pob = self.pob.call("save_build_xml", json!({ "native": true }))?.result;
        let native = self.session.borrow().saved_xml().map_err(failed)?;
        let found = by_element(&saved("PoB", pob["xml"].as_str().unwrap_or_default())?, &saved("native", &native)?);
        let found = found.into_iter().map(|at| (at.split([':', '=']).next().unwrap_or_default().to_string(), format!("{id} {at}"))).collect();
        count(tallies, &format!("save after {after}"), found);
        Ok(())
    }

    fn check(&self, stage: &Value, other: &Value, corpus_dir: &Path, o: &Opts, tallies: &Tallies) -> Result<Vec<String>, Error> {
        let short = |stage: &Value| stage["id"].as_str().unwrap_or_default().chars().take(8).collect::<String>();
        let id = &format!("{},{}", short(stage), short(other));
        // PoB writes the text of its items anew when it opens a build, so both sides start from what it saves.
        let settled = |stage: &Value| -> Result<String, Error> {
            let xml = std::fs::read_to_string(stage_file(stage, corpus_dir))?;
            self.pob.call("load_build_xml", json!({ "xml": xml }))?;
            self.pob.call("load_build_xml", json!({ "xml": xml }))?;
            let saved = self.pob.call("save_build_xml", json!({ "native": true }))?.result;
            Ok(saved["xml"].as_str().unwrap_or_default().into())
        };
        let (theirs, mine) = (settled(other)?, settled(stage)?);
        self.pob.call("load_build_xml", json!({ "xml": mine }))?;
        // PoB shows every jewel socket as open until something asks for the items.
        self.pob.call("list_slots", json!({}))?;
        self.session.borrow_mut().call("load_build_xml", &json!({ "xml": mine })).map_err(failed)?;
        for method in ["compare_clear", "compare_summary", "compare_report"] {
            self.both(id, method, json!({}), tallies);
        }
        let code = redux_core::share_code::encode(&theirs).map_err(failed)?;
        self.both(id, "compare_add", json!({ "code": code }), tallies);
        self.reads(id, tallies);
        let items = self.pob.call("compare_items", json!({}))?.result;
        let slots: Vec<Value> = items["rows"].as_array().into_iter().flatten().filter(|row| !row["theirs"].is_null()).map(|row| row["slot"].clone()).collect();
        for slot in slots.iter().chain([&json!("No such slot")]) {
            self.both(id, "compare_item_text", json!({ "slot": slot }), tallies);
            self.both(id, "compare_item_text", json!({ "slot": slot, "side": "mine" }), tallies);
        }
        let sets = self.both(id, "compare_loadouts", json!({}), tallies).unwrap_or_default()["theirs"].take();
        let last = |list: &str, key: &str| sets[list].as_array().and_then(|own| own.last()).map(|own| own[key].clone());
        self.both(id, "compare_set_loadout", json!({ "spec": last("specs", "index"), "itemSet": last("itemSets", "id"), "skillSet": last("skillSets", "id") }), tallies);
        let groups = self.both(id, "compare_loadouts", json!({}), tallies).unwrap_or_default()["theirs"]["socketGroups"].as_array().map_or(0, Vec::len);
        if groups > 0 {
            self.both(id, "compare_set_loadout", json!({ "socketGroup": groups.div_ceil(2) }), tallies);
        }
        self.reads(id, tallies);
        self.both(id, "compare_report", json!({ "xml": theirs, "label": "Other", "tree": 1, "sections": ["stats", "tree"] }), tallies);
        self.both(id, "compare_report", json!({ "code": code, "itemSet": 999 }), tallies);
        self.both(id, "compare_report", json!({ "tree": 1 }), tallies);
        self.both(id, "compare_report", json!({ "sections": ["nothing"] }), tallies);
        if !o.reads {
            for slot in &slots {
                self.both(id, "compare_copy_item", json!({ "slot": slot }), tallies);
            }
            self.pob.eval("local build = main.modes.BUILD; build.buildFlag = true; runCallback('OnFrame'); return true")?;
            self.saves(id, "compare_copy_item", tallies)?;
            self.both(id, "compare_items", json!({}), tallies);
            self.both(id, "compare_copy_config", json!({}), tallies);
            self.both(id, "compare_config", json!({}), tallies);
            self.saves(id, "compare_copy_config", tallies)?;
            self.both(id, "compare_copy_tree", json!({}), tallies);
            self.both(id, "compare_tree", json!({}), tallies);
            self.saves(id, "compare_copy_tree", tallies)?;
            self.both(id, "copy_config", json!({ "xml": mine }), tallies);
        }
        self.both(id, "compare_add", json!({ "xml": mine, "label": "Same" }), tallies);
        self.both(id, "compare_select", json!({ "index": 1 }), tallies);
        self.both(id, "compare_select", json!({ "index": 9 }), tallies);
        self.both(id, "compare_remove", json!({ "index": 2 }), tallies);
        self.both(id, "compare_remove", json!({}), tallies);
        Ok(Vec::new())
    }
}

/// Rows by what they are about, so one more row shows as that row.
fn keyed(answer: &Value) -> Value {
    let name = |row: &Value| ["stat", "var", "slot"].iter().find_map(|key| row.get(*key)?.as_str()).map(str::to_string);
    match answer {
        Value::Array(rows) if !rows.is_empty() && rows.iter().all(|row| name(row).is_some()) => {
            let mut seen: BTreeMap<String, usize> = BTreeMap::new();
            // The tree rows of PROVEN-DIFFERENCES.md, section 1.
            let rows = rows.iter().filter(|row| row["stat"].as_str().is_none_or(|stat| !stat.starts_with("Spec:")));
            let row = |row: &Value| {
                let name = name(row).unwrap_or_default();
                let count = seen.entry(name.clone()).or_default();
                *count += 1;
                (if *count > 1 { format!("{name} {count}") } else { name }, keyed(row))
            };
            rows.map(row).collect::<serde_json::Map<_, _>>().into()
        }
        Value::Array(rows) => rows.iter().map(keyed).collect(),
        Value::Object(fields) => fields.iter().map(|(name, value)| (name.clone(), keyed(value))).collect::<serde_json::Map<_, _>>().into(),
        Value::String(text) => text.replace("++", "+").replace("Order: To me!", "").into(),
        _ => answer.clone(),
    }
}

fn count(tallies: &Tallies, name: &str, found: Vec<(String, String)>) {
    let mut tallies = tallies.lock().unwrap();
    let own = tallies.entry(name.into()).or_default();
    own.calls += 1;
    own.alike += usize::from(found.is_empty());
    let mut counted = std::collections::BTreeSet::new();
    for (field, sample) in found {
        if counted.insert(field.clone()) {
            own.fields.entry(field).or_insert((0, sample)).0 += 1;
        }
    }
}

/// Opens every stage beside another one on both sides and compares what each comparison command answers and changes.
pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (mut stages, corpus_dir) = chosen_stages(&o.stages)?;
    stages.sort_by_key(|stage| o.stages.ids.iter().position(|id| stage["id"].as_str().is_some_and(|own| own.starts_with(id.as_str()))));
    let tallies = Tallies::default();
    let boot = || {
        let pob = EngineHandle::spawn(cfg.clone());
        pob.wait_ready()?;
        pob.call("idle_step", json!({ "hold": true }))?;
        let game = if pob.call("build_rev", Value::Null)?.result["game"] == "poe2" { Game::Poe2 } else { Game::Poe1 };
        let engine = ReduxEngine::boot_from_data_files(game, &o.data).map_err(failed)?;
        Ok(Pair { pob, session: RefCell::new(Session::new(engine).map_err(failed)?) })
    };
    let pairs = &stages[..if o.pair { 1 } else { stages.len() }];
    let answer = each_stage(pairs, o.stages.jobs, boot, |pair, stage| {
        let at = stages.iter().position(|own| own["id"] == stage["id"]).unwrap_or(0);
        pair.check(stage, &stages[if o.pair { stages.len() - 1 } else { (at + stages.len() / 2 + 1) % stages.len() }], &corpus_dir, &o, &tallies)
    })?;
    let rows: BTreeMap<String, Value> = tallies.into_inner().unwrap().into_iter().map(|(name, own)| {
        let mut fields: Vec<_> = own.fields.into_iter().collect();
        fields.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
        let shown: Vec<String> = fields.iter().take(60).map(|(field, (count, sample))| format!("{count}x {field}: {sample}")).collect();
        (name, json!({ "calls": own.calls, "alike": own.alike, "differences": shown }))
    }).collect();
    Ok(json!({ "builds": answer["builds"], "failed": answer["differing"], "commands": rows }))
}
