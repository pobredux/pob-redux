use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pob_engine::{EngineConfig, Error};
use serde_json::{json, Value};

use crate::save_check::{chosen_stages, each_stage, failed, stage_file};
use crate::session_check::{answer_paths, boot, by_element, saved, Pair};

const CHARACTER_LUA: &str = include_str!("character.lua");

pub struct Opts {
    pub stages: crate::save_check::Opts,
    pub seed: u64,
    pub keep: Option<PathBuf>,
    pub data: Option<PathBuf>,
}

/// PoB writes the bases of a unique in the order of its hash table.
fn bases_sorted(xml: &str) -> String {
    let mut lines: Vec<&str> = xml.lines().collect();
    let is_base = |line: &str| line.starts_with("{base:") || line.starts_with("{version:");
    let mut at = 0;
    while at < lines.len() {
        at += 1;
        if lines[at - 1].starts_with("Selected ") {
            let count = lines[at..].iter().take_while(|line| is_base(line)).count();
            lines[at..at + count].sort_unstable();
        }
    }
    lines.join("\n")
}

/// The save with a number for each item that comes from its text. PoB reuses numbers in the order of its hash tables.
fn renumbered(xml: &str) -> String {
    let id_of = |text: &str| text.split('"').next().unwrap_or_default().to_string();
    let xml = &bases_sorted(xml);
    let mut items: Vec<(String, String)> = xml.split("<Item ").skip(1).filter_map(|item| {
        let id = id_of(item.split_once("id=\"")?.1);
        let text = item.split_once('>')?.1.split("</Item>").next()?;
        Some((text.lines().map(str::trim).filter(|line| !line.starts_with('<')).collect(), id))
    }).collect();
    items.sort();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    for (text, id) in items {
        let mut own = text.bytes().fold(7, |own: usize, byte| (own * 31 + usize::from(byte)) % 1_000_003);
        while ids.values().any(|other| *other == own) {
            own += 1;
        }
        ids.insert(id, own);
    }
    let mut out = xml.to_string();
    for (before, end) in [("itemId=\"", '"'), ("source=\"Item:", ':')] {
        let mut parts = out.split(before);
        let mut next = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let (id, rest) = part.split_once(end).unwrap_or((part, ""));
            next.push_str(&format!("{before}{}{end}{rest}", ids.get(id).map_or(id.to_string(), usize::to_string)));
        }
        out = next;
    }
    let mut parts = out.split("<Item ");
    let mut next = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let Some((head, rest)) = part.split_once("id=\"") else { continue };
        let (id, rest) = rest.split_once('"').unwrap_or((rest, ""));
        next.push_str(&format!("<Item {head}id=\"{}\"{rest}", ids.get(id).copied().unwrap_or(0)));
    }
    next
}

fn saves(pair: &Pair) -> Result<[String; 2], Error> {
    let native = pair.session.borrow().saved_xml().map_err(failed)?;
    let all = [pair.pob_xml()?, native];
    if let Some(folder) = &pair.keep {
        for (name, xml) in ["pob", "native"].iter().zip(&all) {
            std::fs::write(folder.join(format!("{name}.xml")), xml)?;
        }
    }
    Ok(all)
}

pub fn difference(pair: &Pair) -> Result<Vec<String>, Error> {
    let [pob, native] = saves(pair)?;
    Ok(by_element(&saved("PoB", &renumbered(&pob))?, &saved("native", &renumbered(&native))?))
}

fn reopen(pair: &Pair, own: bool) -> Result<(), Error> {
    let [pob, native] = saves(pair)?;
    for _ in 0..2 {
        pair.pob.call("load_build_xml", json!({ "xml": pob }))?;
    }
    if own {
        pair.session.borrow_mut().call("load_build_xml", &json!({ "xml": native })).map_err(failed)?;
    }
    Ok(())
}

/// Gives both engines the same call and lists how the answers and the builds differ.
pub fn compare(pair: &Pair, method: &str, params: &Value, label: &str, known: &[String]) -> Result<Vec<String>, Error> {
    let theirs = pair.pob.call(method, params.clone());
    pair.pob.eval("local build = main.modes.BUILD; build.buildFlag = true; runCallback('OnFrame'); return true")?;
    let ours = pair.session.borrow_mut().call(method, params);
    let mut out = Vec::new();
    match (&theirs, &ours) {
        (Ok(theirs), Ok(ours)) => {
            let mut paths = BTreeMap::new();
            answer_paths("", &theirs.result, ours, &mut paths);
            for title in [".title", ".info.title"] {
                paths.remove(title);
            }
            out.extend(paths.into_iter().take(6).map(|(at, values)| format!("{label}: answer{at}: {values}")));
        }
        (Ok(_), Err(e)) => out.push(format!("{label}: only the native engine refuses: {e}")),
        (Err(e), Ok(_)) => out.push(format!("{label}: only PoB refuses: {e}")),
        (Err(_), Err(_)) => return Ok(out),
    }
    let differing: Vec<String> = difference(pair)?.into_iter().filter(|at| !known.contains(at)).collect();
    if let Some(folder) = pair.keep.as_ref().filter(|_| !differing.is_empty()) {
        for name in ["pob", "native"] {
            std::fs::copy(folder.join(format!("{name}.xml")), folder.join(format!("{label}-{name}.xml")))?;
        }
    }
    let same = differing.is_empty();
    if !same {
        reopen(pair, true)?;
        if difference(pair)?.iter().all(|at| known.contains(at)) {
            out.push(format!("{label}: the same once opened again"));
        }
    }
    out.extend(differing.into_iter().take(12).map(|at| format!("{label}: {at}")));
    if same && !pair.sidebar()?.is_empty() {
        // PoB may keep numbers of before the import until the build is opened again.
        reopen(pair, false)?;
        let left = pair.sidebar()?;
        if !left.is_empty() {
            reopen(pair, true)?;
            let calculated = if pair.sidebar()?.is_empty() { "until opened again" } else { "calculation" };
            out.extend(left.into_iter().take(4).map(|(name, values)| format!("{label}: sidebar ({calculated}) {name}: {values}")));
        }
    }
    Ok(out)
}

fn check(pair: &Pair, stage: &Value, corpus_dir: &Path, o: &Opts) -> Result<Vec<String>, Error> {
    let file = std::fs::read_to_string(stage_file(stage, corpus_dir))?;
    pair.open(&file)?;
    let id = stage["id"].as_str().unwrap_or_default();
    let seed = id.bytes().fold(o.seed, |seed, byte| seed.wrapping_mul(31).wrapping_add(u64::from(byte))) % (1 << 31);
    let character = pair.pob.eval(&format!("return (function(...)\n{CHARACTER_LUA}\nend)({seed})"))?.to_string();
    if let Some(folder) = &pair.keep {
        std::fs::write(folder.join("character.json"), &character)?;
    }
    let on = |bit: u32| seed >> bit & 1 == 1;
    let tree = on(3) || on(4);
    let into = json!({
        "data": character, "tree": tree, "gear": !tree || on(5), "deleteJewels": on(6), "deleteEquipment": on(7), "deleteSkills": on(8) || on(9),
        "ignoreWeaponSwap": on(10) && on(11), "realm": "pc", "account": "Tester#0001",
    });
    // PoB loses the jewels when the import moves the tree to a newer version.
    for own in [pair.pob.call("convert_tree", json!({})).map(|_| ()), pair.session.borrow_mut().call("convert_tree", &json!({})).map(|_| ()).map_err(failed)] {
        own?;
    }
    let [_, native] = saves(pair)?;
    pair.open(&native)?;
    let known = difference(pair)?;
    let mut out = compare(pair, "import_character_into", &into, "into", &known)?;
    if !out.is_empty() {
        let shown: BTreeMap<&String, &Value> = into.as_object().into_iter().flatten().filter(|(name, _)| *name != "data").collect();
        out.push(format!("into: {}", json!(shown)));
    }
    // PoB writes more defaults into a build it has just made.
    pair.pob.call("new_build", json!({}))?;
    pair.session.borrow_mut().call("new_build", &json!({})).map_err(failed)?;
    let known = difference(pair)?;
    out.extend(compare(pair, "import_character", &json!({ "data": character, "name": "Tester" }), "fresh", &known)?);
    Ok(out)
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (stages, corpus_dir) = chosen_stages(&o.stages)?;
    each_stage(&stages, o.stages.jobs, || boot(&cfg, o.data.as_deref(), o.keep.as_deref()), |pair, stage| check(pair, stage, &corpus_dir, &o))
}
