use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use redux_core::parse_build_xml;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

/// Compares the native routes with PoB's: the length and the route as PoB finds it, then the route when PoB settles ties as the native engine does.
pub fn run(cfg: EngineConfig, index: PathBuf, ids: Vec<String>, limit: Option<usize>, jobs: usize) -> Result<Value, Error> {
    let data = crate::read_json(&index)?;
    let corpus_dir = std::path::absolute(&index)?.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = crate::corpus_selection(&data, None);
    stages.retain(|s| if ids.is_empty() { s["core"] == true } else { ids.iter().any(|id| s["id"].as_str().is_some_and(|own| own.starts_with(id.as_str()))) });
    stages.truncate(limit.unwrap_or(usize::MAX));
    let next = AtomicUsize::new(0);
    let totals: Mutex<BTreeMap<&str, usize>> = Mutex::default();
    let differs: Mutex<Vec<String>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            let spawned = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
                let engine = EngineHandle::spawn(cfg.clone());
                let poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let native = match ReduxEngine::boot_from_pob_root(if poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root) {
                    Ok(native) => native,
                    Err(e) => return differs.lock().unwrap().push(e.to_string()),
                };
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = stage["id"].as_str().unwrap_or("?");
                    let count = |name: &'static str, by: usize| *totals.lock().unwrap().entry(name).or_default() += by;
                    match check(&engine, &native, stage, &corpus_dir, &count) {
                        Ok(found) => {
                            count("builds", 1);
                            count("builds alike", usize::from(found.is_empty()));
                            differs.lock().unwrap().extend(found.into_iter().take(6).map(|line| format!("{id} {line}")));
                        }
                        Err(e) => differs.lock().unwrap().push(format!("{id} {e}")),
                    }
                }
            });
            if let Err(e) = spawned {
                differs.lock().unwrap().push(e.to_string());
            }
        }
    });
    let mut differs = differs.into_inner().unwrap();
    differs.sort();
    Ok(json!({ "totals": totals.into_inner().unwrap(), "differences": differs }))
}

fn check(engine: &EngineHandle, native: &ReduxEngine, stage: &Value, corpus_dir: &std::path::Path, count: &impl Fn(&'static str, usize)) -> Result<Vec<String>, Error> {
    let step = |params: &str| engine.eval(&format!("return (function(...)\n{}\nend)({params})", include_str!("route_check.lua")));
    step("{ on = false }").ok();
    crate::load_stage(engine, stage, corpus_dir)?;
    let free = step("{}")?;
    let fixed = step("{ on = true }")?;
    let turned = step("{ reverse = true }")?;
    step("{ on = false }")?;
    let xml = engine.call("save_build_xml", json!({ "reuseItems": true, "native": true }))?.result;
    let build = parse_build_xml(xml["xml"].as_str().unwrap_or_default()).map_err(|e| Error::Other(e.to_string()))?;
    let routes = native.routes(&build).ok_or_else(|| Error::Other("no passive tree".into()))?;
    let taken: BTreeSet<u32> = build.active_spec_ref().into_iter().flat_map(|spec| spec.allocated.iter().chain(spec.weapon_set_nodes.iter().flatten()).copied()).collect();
    // A normal route through a weapon set branch takes that branch along, so equally short routes can bring more of it.
    let points = |path: &Option<Vec<u32>>| path.as_ref().map(|path| path.iter().filter(|id| !taken.contains(id)).count());
    let mut out = Vec::new();
    let id_of = |row: &Value| row[0].as_u64().unwrap_or_default() as u32;
    let path_of = |row: &Value| if row.as_object().is_some_and(|empty| empty.is_empty()) { Some(Vec::new()) } else { row.as_array().map(|list| list.iter().filter_map(Value::as_u64).map(|id| id as u32).collect::<Vec<_>>()) };
    for (way, dump) in [("free", &free), ("fixed", &fixed), ("turned", &turned)] {
        for row in dump["routes"].as_array().into_iter().flatten() {
            let (id, cost, path) = (id_of(row), row[1].as_u64().map(|n| n as u32), path_of(&row[3]));
            count("routes", usize::from(way == "free"));
            if routes.cost(id) != cost {
                count("lengths that differ", 1);
                out.push(format!("{way} {id}: cost {cost:?} / {:?}", routes.cost(id)));
            } else if routes.path(id) != path {
                if way == "free" {
                    count("ties settled differently", 1);
                } else {
                    count("fixed routes that differ", 1);
                    out.push(format!("{way} {id}: {path:?} / {:?}", routes.path(id)));
                }
            }
            if row[2] == true {
                count("leapt", usize::from(way == "free"));
                if routes.allocation(id, 0) != Some(vec![id]) {
                    out.push(format!("{way} {id}: not leapt"));
                }
            } else if routes.allocation(id, 0).is_some_and(|path| path.len() == 1) && path_of(&row[3]).is_some_and(|path| path.len() > 1) {
                out.push(format!("{way} {id}: leapt"));
            }
        }
        for row in dump["sets"].as_array().into_iter().flatten() {
            let (id, mode, path) = (id_of(row), row[1].as_u64().unwrap_or_default() as u8, path_of(&row[2]));
            let own = routes.allocation(id, mode);
            count("weapon set routes", usize::from(way == "free"));
            let alike = if way == "free" { points(&own) == points(&path) } else { own == path };
            if !alike {
                let longer = points(&own) > points(&path);
                count("weapon set lengths above PoB's", usize::from(way == "free" && longer));
                count(if way == "free" { "weapon set lengths that differ" } else { "weapon set routes that differ" }, 1);
                out.push(format!("{way} {id} in set {mode}: {path:?} / {own:?}"));
            }
        }
    }
    let reachable = free["routes"].as_array().into_iter().flatten().filter(|row| row[1] != 0).count();
    let own = native.tree_for_build(&build).nodes().iter().filter(|node| !taken.contains(&node.id) && routes.cost(node.id).is_some_and(|cost| cost > 0)).count();
    let clusters = free["routes"].as_array().into_iter().flatten().filter(|row| id_of(row) >= 0x10000).count();
    if own != reachable - clusters {
        count("builds with other reachable passives", 1);
        out.push(format!("reachable: {} / {own}", reachable - clusters));
    }
    Ok(out)
}
