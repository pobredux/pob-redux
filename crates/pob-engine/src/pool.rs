//! A pool of extra PoB engines for embarrassingly parallel calc work (node
//! power, gem DPS scoring). Each worker is a full, independent Lua state
//! (~240 MB live); they boot lazily on first use, are synced to the main
//! engine's build by XML before a scatter, and are dropped again once the
//! pool goes idle.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::hybrid::{scores_stat, Hybrid};
use crate::pool_sync::{plan, SyncPlan};
use crate::{EngineConfig, EngineHandle, EngineState, Error, Result};

pub struct EnginePool {
    cfg: EngineConfig,
    size: usize,
    workers: Mutex<Vec<EngineHandle>>,
    /// The build every worker holds, as saved XML. Held for the whole of a
    /// sync so a second caller with the same build waits and then skips.
    synced_xml: Mutex<Option<String>>,
    last_used: Mutex<Instant>,
    in_flight: AtomicUsize,
    scan_lock: Mutex<()>,
    fixed_routes: AtomicBool,
}

struct InFlightGuard<'a>(&'a EnginePool);

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        *self.0.last_used.lock().unwrap() = Instant::now();
        self.0.in_flight.fetch_sub(1, Ordering::Release);
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PoolStatus {
    pub size: usize,
    pub spawned: usize,
    pub ready: usize,
}

impl EnginePool {
    pub fn new(cfg: EngineConfig, size: usize) -> Self {
        Self {
            cfg,
            size: size.max(1),
            workers: Mutex::new(Vec::new()),
            synced_xml: Mutex::new(None),
            last_used: Mutex::new(Instant::now()),
            in_flight: AtomicUsize::new(0),
            scan_lock: Mutex::new(()),
            fixed_routes: AtomicBool::new(crate::hybrid::enabled()),
        }
    }

    /// Workers pick routes as the main engine does, which depends on whether it has the native engine beside it.
    pub fn set_native(&self, on: bool) {
        if self.fixed_routes.swap(on, Ordering::AcqRel) != on {
            self.release();
        }
    }

    fn worker(&self) -> EngineHandle {
        EngineHandle::spawn_worker(self.cfg.clone(), self.fixed_routes.load(Ordering::Acquire))
    }

    fn enter_flight(&self) -> InFlightGuard<'_> {
        self.in_flight.fetch_add(1, Ordering::AcqRel);
        *self.last_used.lock().unwrap() = Instant::now();
        InFlightGuard(self)
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// A new engine on the pool's PoB that is not a worker, so one-off work cannot change a worker's build mid-scan.
    pub fn spare(&self) -> EngineHandle {
        self.worker()
    }

    /// Spawn every worker now; boots run concurrently on their own threads.
    pub fn warm(&self) {
        self.warm_fresh();
    }

    fn warm_fresh(&self) -> bool {
        let mut ws = self.workers.lock().unwrap();
        let before = ws.len();
        while ws.len() < self.size {
            ws.push(self.worker());
        }
        ws.len() > before
    }

    pub fn status(&self) -> PoolStatus {
        let ws = self.workers.lock().unwrap();
        let ready = ws.iter().filter(|w| w.status().state == EngineState::Ready).count();
        PoolStatus { size: self.size, spawned: ws.len(), ready }
    }

    /// Every worker, booted. A worker that failed or stopped is replaced
    /// with a fresh one rather than failing every scan from then on; the
    /// replacement holds no build, so the caller is told to load one.
    fn workers(&self) -> Result<(Vec<EngineHandle>, bool)> {
        *self.last_used.lock().unwrap() = Instant::now();
        let mut respawned = self.warm_fresh();
        let ws = {
            let mut ws = self.workers.lock().unwrap();
            for w in ws.iter_mut() {
                if matches!(w.status().state, EngineState::Error | EngineState::Stopped) {
                    log::warn!("pool: replacing a worker that {}", w.status().message.unwrap_or_else(|| "stopped".into()));
                    *w = self.worker();
                    respawned = true;
                }
            }
            ws.clone()
        };
        for w in &ws {
            w.wait_ready()?;
        }
        Ok((ws, respawned))
    }

    /// Bring every worker to `xml`. A build that differs from what they hold
    /// only in its `<Tree>` section is applied as a tree swap, which is a
    /// fraction of a full load in both time and garbage.
    pub fn sync(&self, xml: &str) -> Result<()> {
        let mut held = self.synced_xml.lock().unwrap();
        let (ws, respawned) = self.workers()?;
        if respawned {
            *held = None;
        }
        Self::apply(&mut held, &ws, xml)
    }

    /// `sync` for idle moments: only a fully booted pool is brought up to
    /// date, and it does not count as use, so the pool is still released.
    pub fn presync(&self, xml: &str) -> Result<()> {
        let mut held = self.synced_xml.lock().unwrap();
        let ws = self.workers.lock().unwrap().clone();
        if ws.len() < self.size || ws.iter().any(|w| w.status().state != EngineState::Ready) {
            return Ok(());
        }
        Self::apply(&mut held, &ws, xml)
    }

    fn apply(held: &mut Option<String>, ws: &[EngineHandle], xml: &str) -> Result<()> {
        let (method, params, what) = match plan(held.as_deref(), xml) {
            SyncPlan::Nothing => return Ok(()),
            SyncPlan::Tree(tree) => ("sync_tree", serde_json::json!({ "xml": tree }), "tree"),
            SyncPlan::Full => ("load_build_xml", serde_json::json!({ "xml": xml, "name": "pool" }), "build"),
        };
        let t0 = Instant::now();
        let results: Vec<Result<Value>> = std::thread::scope(|s| {
            let handles: Vec<_> = ws
                .iter()
                .map(|w| {
                    let params = params.clone();
                    s.spawn(move || {
                        w.call(method, params)?;
                        w.call("mem", Value::Null).map(|o| o.result)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(Error::NotRunning("worker panicked".into())))).collect()
        });
        let mut heaps = Vec::with_capacity(results.len());
        for r in results {
            match r {
                Ok(v) => heaps.push(v.get("mb").and_then(Value::as_u64).unwrap_or(0)),
                Err(e) => {
                    // a worker whose state is now unknown must take a full load next time
                    *held = None;
                    return Err(e);
                }
            }
        }
        *held = Some(xml.to_string());
        log::info!("pool: synced {} to {} workers in {} ms; heaps MB {:?}", what, ws.len(), t0.elapsed().as_millis(), heaps);
        Ok(())
    }

    /// Evaluate `code` on every worker, in worker order.
    pub fn eval_all(&self, code: &str) -> Result<Vec<Value>> {
        let _flight = self.enter_flight();
        let (ws, respawned) = self.workers()?;
        if respawned {
            *self.synced_xml.lock().unwrap() = None;
        }
        ws.iter().map(|w| w.eval(code)).collect()
    }

    pub fn call_all(&self, method: &str, params: Value) -> Result<Vec<Value>> {
        let _flight = self.enter_flight();
        let (ws, respawned) = self.workers()?;
        if respawned {
            *self.synced_xml.lock().unwrap() = None;
        }
        std::thread::scope(|s| {
            let handles: Vec<_> = ws
                .iter()
                .map(|w| {
                    let params = params.clone();
                    s.spawn(move || w.call(method, params).map(|o| o.result))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(Error::NotRunning("worker panicked".into())))).collect()
        })
    }

    /// Call after changing workers directly, so the next sync reloads the build in full.
    pub fn forget_sync(&self) {
        *self.synced_xml.lock().unwrap() = None;
    }

    /// Full garbage collection on every booted worker, for the idle moment
    /// after a scan. Each worker's garbage is what keeps the process large
    /// once the optimiser stops, and the allocator only returns memory that
    /// Lua has freed.
    pub fn trim(&self) {
        let ws: Vec<EngineHandle> =
            self.workers.lock().unwrap().iter().filter(|w| w.status().state == EngineState::Ready).cloned().collect();
        if ws.is_empty() {
            return;
        }
        let t0 = Instant::now();
        let heaps: Vec<u64> = std::thread::scope(|s| {
            let handles: Vec<_> = ws.iter().map(|w| s.spawn(move || w.call("gc", Value::Null))).collect();
            handles
                .into_iter()
                .map(|h| h.join().ok().and_then(|r| r.ok()).and_then(|o| o.result.get("mb").and_then(Value::as_u64)).unwrap_or(0))
                .collect()
        });
        log::info!("pool: trimmed {} workers in {} ms; live heaps MB {:?}", ws.len(), t0.elapsed().as_millis(), heaps);
    }

    /// Drop every worker once the pool has been unused for `min_idle`, giving
    /// the OS back their Lua heaps. `workers()` boots fresh ones on the next
    /// scan, so this only costs that scan its boot. Returns how many went.
    ///
    /// `trim` collects each worker's garbage; only this returns the ~240 MB a
    /// live worker holds regardless.
    pub fn shrink_if_idle(&self, min_idle: Duration) -> usize {
        if self.in_flight.load(Ordering::Acquire) > 0 {
            return 0;
        }
        let Ok(mut held) = self.synced_xml.try_lock() else {
            return 0;
        };
        if self.in_flight.load(Ordering::Acquire) > 0 || self.last_used.lock().unwrap().elapsed() < min_idle {
            return 0;
        }
        let mut ws = self.workers.lock().unwrap();
        let n = ws.len();
        if n == 0 {
            return 0;
        }
        ws.clear();
        *held = None;
        log::info!("pool: released {n} idle workers");
        n
    }

    /// Drop every worker now: the pool is being replaced.
    pub fn release(&self) -> usize {
        let mut held = self.synced_xml.lock().unwrap();
        let mut ws = self.workers.lock().unwrap();
        let n = ws.len();
        ws.clear();
        *held = None;
        n
    }

    /// Run `method` once per chunk across the workers and return the results
    /// in chunk order. Workers pull chunks from a shared queue, so uneven
    /// chunk costs don't leave anyone idle.
    pub fn scatter(&self, method: &str, chunks: Vec<Value>) -> Result<Vec<Value>> {
        self.scatter_with(method, chunks, &|_| {})
    }

    /// `scatter`, calling `finished(index)` as each chunk finishes.
    pub fn scatter_with(&self, method: &str, chunks: Vec<Value>, finished: &(dyn Fn(usize) + Sync)) -> Result<Vec<Value>> {
        self.scatter_inner(method, chunks, true, finished)
    }

    fn scatter_mutated(&self, method: &str, chunks: Vec<Value>) -> Result<Vec<Value>> {
        self.scatter_inner(method, chunks, false, &|_| {})
    }

    fn scatter_inner(&self, method: &str, chunks: Vec<Value>, require_sync: bool, finished: &(dyn Fn(usize) + Sync)) -> Result<Vec<Value>> {
        let _flight = self.enter_flight();
        if require_sync && self.synced_xml.lock().unwrap().is_none() {
            return Err(Error::NotRunning("pool is not synced to a build".into()));
        }
        let (ws, respawned) = self.workers()?;
        if respawned {
            *self.synced_xml.lock().unwrap() = None;
            return Err(Error::NotRunning("a worker was replaced since the last sync".into()));
        }
        if ws.is_empty() {
            return Err(Error::NotRunning("pool has no workers".into()));
        }
        let n = chunks.len();
        let queue = Mutex::new(chunks.into_iter().enumerate().collect::<std::collections::VecDeque<_>>());
        let results: Mutex<Vec<Option<Result<Value>>>> = Mutex::new((0..n).map(|_| None).collect());
        std::thread::scope(|s| {
            for w in ws.iter().take(n.max(1)) {
                let queue = &queue;
                let results = &results;
                s.spawn(move || loop {
                    let next = queue.lock().unwrap().pop_front();
                    let Some((i, params)) = next else { break };
                    let r = w.call(method, params).map(|o| o.result);
                    results.lock().unwrap()[i] = Some(r);
                    finished(i);
                });
            }
        });
        results
            .into_inner()
            .unwrap()
            .into_iter()
            .map(|r| r.unwrap_or_else(|| Err(Error::NotRunning("chunk was not run".into()))))
            .collect()
    }
}

fn chunk_ranges(len: usize, chunk: usize) -> Vec<(usize, usize)> {
    let chunk = chunk.max(1);
    (0..len).step_by(chunk).map(|a| (a, (a + chunk).min(len))).collect()
}

/// Load the main engine's current build into the pool.
pub fn sync_from(engine: &EngineHandle, pool: &EnginePool) -> Result<()> {
    pool.sync(&main_xml(engine)?)
}

/// `sync_from` through `EnginePool::presync`.
pub fn presync_from(engine: &EngineHandle, pool: &EnginePool) -> Result<()> {
    pool.presync(&main_xml(engine)?)
}

fn main_xml(engine: &EngineHandle) -> Result<String> {
    let xml = engine.call("save_build_xml", Value::Null)?.result;
    xml.get("xml")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| Error::Other("save_build_xml returned no xml".into()))
}

/// Node power for the main engine's build, scored across the pool with the
/// same per-node calc PoB's PowerBuilder runs, written back into the main
/// engine so `tree_power_result` and the power report are unchanged.
pub fn power_scan(engine: &EngineHandle, pool: &EnginePool, stat: Option<&str>, max_depth: Option<f64>) -> Result<Value> {
    power_scan_with(engine, pool, stat, max_depth, &|_, _| {}, &|_| {})
}

const POWER_CHUNK: usize = 24;

/// `power_scan` in two passes: node scores, handed to `partial`, then path scores.
pub fn power_scan_with(
    engine: &EngineHandle,
    pool: &EnginePool,
    stat: Option<&str>,
    max_depth: Option<f64>,
    progress: &(dyn Fn(usize, usize) + Sync),
    partial: &(dyn Fn(&Value) + Sync),
) -> Result<Value> {
    power_scan_guarded(engine, pool, stat, max_depth, progress, partial, false)
}

/// Like `power_scan_with`, falling back to PowerBuilder if the pool scan fails.
pub fn power_scan_with_fallback(
    engine: &EngineHandle,
    pool: &EnginePool,
    stat: Option<&str>,
    max_depth: Option<f64>,
    progress: &(dyn Fn(usize, usize) + Sync),
    partial: &(dyn Fn(&Value) + Sync),
) -> Result<Value> {
    power_scan_guarded(engine, pool, stat, max_depth, progress, partial, true)
}

fn power_scan_guarded(
    engine: &EngineHandle,
    pool: &EnginePool,
    stat: Option<&str>,
    max_depth: Option<f64>,
    progress: &(dyn Fn(usize, usize) + Sync),
    partial: &(dyn Fn(&Value) + Sync),
    fallback: bool,
) -> Result<Value> {
    // Both partitioning and PowerBuilder replace the main engine's selected stat and node scores.
    let _scan = pool.scan_lock.lock().unwrap_or_else(|e| e.into_inner());
    let _flight = pool.enter_flight();
    if let Some(native) = engine.native() {
        match native_power_scan(engine, pool, &native, stat, max_depth) {
            Ok(Some(result)) => return Ok(result),
            Ok(None) => {}
            Err(err) => log::warn!("native power scan failed ({err}); PoB answers"),
        }
    }
    match power_scan_inner(engine, pool, stat, max_depth, progress, partial) {
        Err(err) if fallback => {
            log::warn!("parallel power scan failed ({err}); falling back to PowerBuilder");
            Ok(engine.call("tree_power", serde_json::json!({ "stat": stat, "maxDepth": max_depth }))?.result)
        }
        result => result,
    }
}

/// Node power scored by the native engine and checked by PoB, or `None` when it has no answer for the stat.
pub fn native_power_scan(engine: &EngineHandle, pool: &EnginePool, native: &Hybrid, stat: Option<&str>, max_depth: Option<f64>) -> Result<Option<Value>> {
    if !native.is_ready() || !scores_stat(stat, native.game()) {
        return Ok(None);
    }
    let ask = |method: &str, params: &Value| engine.call(method, params.clone()).map(|outcome| outcome.result);
    let part = ask("tree_power_partition", &serde_json::json!({ "stat": stat, "maxDepth": max_depth, "native": true }))?;
    let mut scored = native.call_strict("score_nodes", &part, ask)?;
    let Value::Array(mut nodes) = scored["nodes"].take() else { return Err(Error::Other("no native scores".into())) };
    if nodes.len() != part["ids"].as_array().map_or(0, Vec::len) {
        return Err(Error::Other(format!("{} native scores for {} nodes", nodes.len(), part["ids"].as_array().map_or(0, Vec::len))));
    }
    if nodes.is_empty() {
        return ask("tree_power_apply", &serde_json::json!({ "nodes": [] })).map(Some);
    }

    sync_from(engine, pool)?;
    let kinds = rule_kinds(&part, &nodes);
    let checked: Vec<usize> = checked_rows(&nodes).into_iter().collect();
    let mut chunks = node_chunks(&part, &kinds.iter().map(|kind| kind[0]).collect::<Vec<_>>());
    chunks.iter_mut().for_each(|chunk| chunk["phase"] = "single".into());
    let singles = chunks.len();
    chunks.extend(node_chunks(&part, &checked));
    let answers = pool.scatter("score_nodes", chunks)?;
    let (singles, full) = (rows_by_id(&answers[..singles]), rows_by_id(&answers[singles..]));

    let mut for_pob = Vec::new();
    for kind in &kinds {
        let own = &nodes[kind[0]];
        let differs = differing(own, row_of(&singles, own), &["s", "o", "d"]).is_some();
        if differs || kind.iter().any(|at| checked.contains(at) && differing(&nodes[*at], row_of(&full, &nodes[*at]), &GAINS).is_some()) {
            for_pob.extend(kind);
        }
    }
    for at in checked.into_iter().filter(|&at| part["rules"][at] != true) {
        let own = &nodes[at];
        if let Some(field) = differing(own, row_of(&full, own), &GAINS) {
            return Err(Error::Other(format!("PoB does not confirm {field} = {} of node {}", own[field], own["id"])));
        }
    }
    if !for_pob.is_empty() {
        let answers = pool.scatter("score_nodes", node_chunks(&part, &for_pob))?;
        let answers = rows_by_id(&answers);
        for at in for_pob {
            let pob = row_of(&answers, &nodes[at]).ok_or_else(|| Error::Other(format!("PoB has no score for node {}", nodes[at]["id"])))?;
            nodes[at] = pob.clone();
        }
    }
    ask("tree_power_apply", &serde_json::json!({ "nodes": nodes })).map(Some)
}

const GAINS: [&str; 4] = ["s", "o", "d", "p"];
const CHECK_CHUNK: usize = 6;
const CHECKED_BEST: usize = 16;
const CHECKED_SPREAD: usize = 16;

fn node_chunks(part: &Value, at: &[usize]) -> Vec<Value> {
    at.chunks(CHECK_CHUNK)
        .map(|at| {
            let take = |list: &Value| at.iter().map(|&i| list[i].clone()).collect::<Value>();
            serde_json::json!({ "ids": take(&part["ids"]), "dists": take(&part["dists"]), "paths": take(&part["paths"]), "stat": part["stat"] })
        })
        .collect()
}

fn rows_by_id(answers: &[Value]) -> HashMap<i64, &Value> {
    answers.iter().filter_map(|r| r["nodes"].as_array()).flatten().filter_map(|n| Some((node_id(n.get("id"))?, n))).collect()
}

fn row_of<'a>(rows: &HashMap<i64, &'a Value>, node: &Value) -> Option<&'a Value> {
    rows.get(&node_id(node.get("id"))?).copied()
}

/// The nodes that change rules, grouped by what they do, so that one check covers every copy of a mastery.
fn rule_kinds(part: &Value, nodes: &[Value]) -> Vec<Vec<usize>> {
    let mut kinds: Vec<Vec<usize>> = Vec::new();
    for at in (0..nodes.len()).filter(|&at| part["rules"][at] == true) {
        let same = |last: usize| last + 1 == at && part["fresh"][at] == false && differing(&nodes[last], Some(&nodes[at]), &["s", "o", "d"]).is_none();
        match kinds.last_mut() {
            Some(kind) if kind.last().is_some_and(|&last| same(last)) => kind.push(at),
            _ => kinds.push(vec![at]),
        }
    }
    kinds
}

fn differing<'a>(own: &Value, pob: Option<&Value>, fields: &[&'a str]) -> Option<&'a str> {
    fields.iter().copied().find(|&field| !same_gain(&own[field], pob.map_or(&Value::Null, |pob| &pob[field])))
}

/// The native scores PoB confirms: the best of each kind, and some spread over the rest.
fn checked_rows(nodes: &[Value]) -> std::collections::BTreeSet<usize> {
    let mut rows: std::collections::BTreeSet<usize> = (0..nodes.len()).step_by((nodes.len() / CHECKED_SPREAD).max(1)).collect();
    for field in ["s", "d", "p"] {
        let mut scored: Vec<(f64, usize)> = nodes.iter().enumerate().filter_map(|(at, node)| Some((node[field].as_f64()?, at))).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        rows.extend(scored.iter().take(CHECKED_BEST).map(|&(_, at)| at));
    }
    rows
}

fn same_gain(own: &Value, pob: &Value) -> bool {
    match (own.as_f64(), pob.as_f64()) {
        (Some(own), Some(pob)) => (own - pob).abs() <= (0.01 * own.abs().max(pob.abs())).max(1e-3),
        (own, pob) => own.is_none() && pob.is_none(),
    }
}

fn power_scan_inner(
    engine: &EngineHandle,
    pool: &EnginePool,
    stat: Option<&str>,
    max_depth: Option<f64>,
    progress: &(dyn Fn(usize, usize) + Sync),
    partial: &(dyn Fn(&Value) + Sync),
) -> Result<Value> {
    let part = engine
        .call("tree_power_partition", serde_json::json!({ "stat": stat, "maxDepth": max_depth }))?
        .result;
    let ids = part.get("ids").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let dists = part.get("dists").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let paths = part.get("paths").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let stat_name = part.get("stat").cloned().unwrap_or(Value::Null);
    if ids.is_empty() {
        return Ok(engine.call("tree_power_apply", serde_json::json!({ "nodes": [] }))?.result);
    }
    sync_from(engine, pool)?;
    let chunk = |idx: &[usize], phase: &str| -> Vec<Value> {
        let include_paths = phase == "path";
        chunk_ranges(idx.len(), POWER_CHUNK)
            .into_iter()
            .map(|(a, b)| {
                let take = |list: &[Value]| idx[a..b].iter().map(|&i| list.get(i).cloned().unwrap_or(Value::Null)).collect::<Vec<_>>();
                if include_paths {
                    serde_json::json!({ "ids": take(&ids), "dists": take(&dists), "paths": take(&paths), "stat": stat_name, "phase": phase })
                } else {
                    serde_json::json!({ "ids": take(&ids), "dists": take(&dists), "stat": stat_name, "phase": phase })
                }
            })
            .collect()
    };
    // progress counts calcs: a chunk's first pass runs one per cache key it holds, its second one per node
    let fresh = part.get("fresh").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let single_cost: Vec<usize> = chunk_ranges(ids.len(), POWER_CHUNK)
        .into_iter()
        .map(|(a, b)| (a..b).filter(|&i| i == a || fresh.get(i).and_then(Value::as_bool) != Some(false)).count())
        .collect();
    let first_cost: usize = single_cost.iter().sum();
    let path_guess = if stat_name.is_null() { 0 } else { paths.iter().filter(|p| p.as_array().is_some_and(|a| a.len() > 1)).count() };
    let done = AtomicUsize::new(0);
    let all: Vec<usize> = (0..ids.len()).collect();
    let mut nodes: Vec<Value> = Vec::with_capacity(ids.len());
    let first_done = |i: usize| progress(done.fetch_add(single_cost[i], Ordering::Relaxed) + single_cost[i], first_cost + path_guess);
    for r in pool.scatter_with("score_nodes", chunk(&all, "single"), &first_done)? {
        if let Some(list) = r.get("nodes").and_then(|v| v.as_array()) {
            nodes.extend(list.iter().cloned());
        }
    }
    let node_id = |v: &Value| v.as_f64().map(|f| f as i64);
    let index: HashMap<i64, usize> = ids.iter().enumerate().filter_map(|(i, id)| Some((node_id(id)?, i))).collect();
    let want: Vec<usize> = nodes
        .iter()
        .filter(|n| n.get("wantPath").and_then(Value::as_bool) == Some(true))
        .filter_map(|n| index.get(&node_id(n.get("id")?)?).copied())
        .collect();
    let path_cost: Vec<usize> = chunk_ranges(want.len(), POWER_CHUNK).into_iter().map(|(a, b)| b - a).collect();
    let path_done = |i: usize| progress(done.fetch_add(path_cost[i], Ordering::Relaxed) + path_cost[i], first_cost + want.len());
    let (first, scored) = std::thread::scope(|s| {
        let applied = s.spawn(|| -> Result<Value> {
            let v = engine.call("tree_power_apply", serde_json::json!({ "nodes": &nodes }))?.result;
            if !want.is_empty() {
                partial(&v);
            }
            Ok(v)
        });
        let scored = if want.is_empty() {
            Ok(Vec::new())
        } else {
            pool.scatter_with("score_nodes", chunk(&want, "path"), &path_done)
        };
        (applied.join().unwrap_or_else(|_| Err(Error::Other("power apply panicked".into()))), scored)
    });
    let first = first?;
    let applied = if want.is_empty() {
        first
    } else {
        let path_nodes: Vec<Value> = scored?
            .iter()
            .filter_map(|r| r.get("nodes").and_then(|v| v.as_array()))
            .flatten()
            .cloned()
            .collect();
        engine.call("tree_power_apply", serde_json::json!({ "phase": "path", "nodes": path_nodes }))?.result
    };
    if let Ok(m) = engine.call("mem", Value::Null) {
        log::info!("power scan: main engine heap {} MB", m.result.get("mb").and_then(Value::as_u64).unwrap_or(0));
    }
    Ok(applied)
}

/// Fill the main engine's gem DPS cache for a socket group across the pool.
/// Returns `{"cached": true}` when it was already warm.
pub fn gem_dps_fill(engine: &EngineHandle, pool: &EnginePool, group_index: u32) -> Result<Value> {
    let cands = engine
        .call("gem_dps_candidates", serde_json::json!({ "groupIndex": group_index }))?
        .result;
    if cands.get("cached").and_then(|v| v.as_bool()) == Some(true) {
        return Ok(serde_json::json!({ "cached": true }));
    }
    let gem_ids = cands.get("gemIds").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let key = cands.get("key").cloned().unwrap_or(Value::Null);
    let dps_field = cands.get("dpsField").cloned().unwrap_or(Value::Null);
    let _scan = pool.scan_lock.lock().unwrap_or_else(|e| e.into_inner());
    let _flight = pool.enter_flight();
    sync_from(engine, pool)?;
    let chunks: Vec<Value> = chunk_ranges(gem_ids.len(), 12)
        .into_iter()
        .map(|(a, b)| serde_json::json!({ "groupIndex": group_index, "gemIds": &gem_ids[a..b], "dpsField": dps_field }))
        .collect();
    let mut dps = serde_json::Map::new();
    let mut base = Value::Null;
    for r in pool.scatter("score_gems", chunks)? {
        if base.is_null() {
            base = r.get("base").cloned().unwrap_or(Value::Null);
        }
        if let Some(m) = r.get("dps").and_then(|v| v.as_object()) {
            for (k, v) in m {
                dps.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(engine
        .call("gem_dps_apply", serde_json::json!({ "key": key, "base": base, "dps": Value::Object(dps) }))?
        .result)
}

/// Unique jewel suggestions for the main engine's build: the single-variant
/// pass is scattered across the pool, the ranking and partner picks stay on
/// the main engine (`jewel_finish`), so the result matches the one-engine
/// `suggest_unique_jewels`.
pub fn jewel_scan(engine: &EngineHandle, pool: &EnginePool, params: Value) -> Result<Value> {
    let _scan = pool.scan_lock.lock().unwrap_or_else(|e| e.into_inner());
    let _flight = pool.enter_flight();
    let plan = engine.call("jewel_plan", params)?.result;
    let jobs = plan.get("jobs").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut results: Vec<Value> = Vec::new();
    if !jobs.is_empty() {
        sync_from(engine, pool)?;
        let mut chunks: Vec<Value> = Vec::new();
        for job in &jobs {
            match job.get("idx").and_then(|v| v.as_array()) {
                Some(idx) if idx.len() > 24 => {
                    for (a, b) in chunk_ranges(idx.len(), 24) {
                        let mut c = job.clone();
                        c["idx"] = Value::Array(idx[a..b].to_vec());
                        chunks.push(c);
                    }
                }
                _ => chunks.push(job.clone()),
            }
        }
        match pool.scatter("score_jewel_variants", chunks) {
            Ok(r) => results = r,
            Err(e) => {
                let _ = engine.call("jewel_finish", serde_json::json!({ "abort": true }));
                return Err(e);
            }
        }
    }
    Ok(engine.call("jewel_finish", serde_json::json!({ "results": results }))?.result)
}

const PLAN_CANDIDATES: usize = 48;

pub fn plan_points(engine: &EngineHandle, pool: &EnginePool, stat: &str, budget: u32) -> Result<Value> {
    let t0 = Instant::now();
    let scan = power_scan(engine, pool, Some(stat), Some(budget as f64))?;
    let label = scan.get("label").cloned().unwrap_or(Value::Null);
    let base = scan.get("base").cloned().unwrap_or(Value::Null);
    let report = scan.get("report").and_then(Value::as_array).cloned().unwrap_or_default();

    let mut rows: Vec<&Value> = report
        .iter()
        .filter(|r| {
            let ty = r.get("type").and_then(Value::as_str).unwrap_or("");
            r.get("allocated").and_then(Value::as_bool) != Some(true)
                && r.get("pathPower").and_then(Value::as_f64).unwrap_or(0.0) > 0.0
                && r.get("pathDist").and_then(Value::as_f64).unwrap_or(f64::MAX) <= budget as f64
                && !matches!(ty, "Keystone" | "Mastery" | "ClassStart" | "AscendClassStart")
        })
        .collect();
    rows.sort_by(|a, b| {
        let pa = a.get("pathPower").and_then(Value::as_f64).unwrap_or(0.0);
        let pb = b.get("pathPower").and_then(Value::as_f64).unwrap_or(0.0);
        pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
    });
    rows.truncate(PLAN_CANDIDATES);
    let candidates: Vec<i64> = rows.iter().filter_map(|r| node_id(r.get("id"))).collect();
    let describe = |id: i64| report.iter().find(|r| node_id(r.get("id")) == Some(id));

    let _scan = pool.scan_lock.lock().unwrap_or_else(|e| e.into_inner());
    let _flight = pool.enter_flight();
    let native = engine.native().filter(|native| native.is_ready() && scores_stat(Some(stat), native.game()));
    let mut planned = None;
    if let Some(native) = &native {
        let known: HashMap<i64, f64> = rows.iter().filter_map(|r| Some((node_id(r.get("id"))?, r.get("pathPower")?.as_f64()?))).collect();
        planned = native_picks(engine, pool, native, stat, budget, candidates.clone(), &known)
            .inspect_err(|err| log::warn!("native point plan failed ({err}); PoB answers"))
            .ok();
        pool.forget_sync();
    }
    let planned = match planned {
        Some(planned) => Ok(planned),
        None => {
            // A native scan leaves the workers on an older build.
            let synced = if engine.native().is_some() { sync_from(engine, pool) } else { Ok(()) };
            synced.and_then(|()| pool_picks(pool, stat, budget, candidates))
        }
    };
    pool.forget_sync();
    let Picks { picks, total, remaining } = planned?;
    let picks: Vec<Value> = picks
        .into_iter()
        .map(|pick| {
            let row = describe(pick.id);
            serde_json::json!({
                "id": pick.id,
                "name": row.and_then(|r| r.get("name")).cloned().unwrap_or(Value::Null),
                "type": row.and_then(|r| r.get("type")).cloned().unwrap_or(Value::Null),
                "cost": pick.cost,
                "gain": pick.gain,
                "path": pick.path,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "stat": stat,
        "label": label,
        "base": base,
        "budget": budget,
        "spent": budget as i64 - remaining,
        "total": total,
        "picks": picks,
        "ms": t0.elapsed().as_secs_f64() * 1000.0,
    }))
}

// Lua numbers can arrive as floats; node ids are compared as integers.
fn node_id(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_f64).map(|f| f as i64)
}

struct Pick {
    id: i64,
    cost: i64,
    gain: f64,
    path: Vec<i64>,
}

struct Picks {
    picks: Vec<Pick>,
    total: f64,
    remaining: i64,
}

/// Takes the node with the best gain per point until the budget is gone. `score` returns `score_nodes` rows, `take` the nodes allocated.
fn pick_points(
    budget: u32,
    mut candidates: Vec<i64>,
    mut score: impl FnMut(&[i64]) -> Result<Vec<Value>>,
    mut take: impl FnMut(i64) -> Result<Vec<i64>>,
) -> Result<Picks> {
    let mut planned = Picks { picks: Vec::new(), total: 0.0, remaining: i64::from(budget) };
    while planned.remaining > 0 && !candidates.is_empty() {
        let mut best: Option<(i64, f64, i64)> = None;
        for n in score(&candidates)? {
            let (Some(id), Some(gain), Some(dist)) = (node_id(n.get("id")), n.get("p").and_then(Value::as_f64), node_id(n.get("dist"))) else { continue };
            // A route through weapon set passives costs more main tree points than `dist` says.
            if n.get("rank").and_then(Value::as_bool) != Some(true) || n.get("moved").is_some() || gain <= 0.0 || dist < 1 || dist > planned.remaining {
                continue;
            }
            if best.is_none_or(|(_, g, d)| gain / dist as f64 > g / d as f64) {
                best = Some((id, gain, dist));
            }
        }
        let Some((id, gain, cost)) = best else { break };
        let path = take(id)?;
        candidates.retain(|c| !path.contains(c) && *c != id);
        planned.picks.push(Pick { id, cost, gain, path });
        planned.total += gain;
        planned.remaining -= cost;
    }
    Ok(planned)
}

fn allocated_by(answer: &Value) -> Vec<i64> {
    answer.get("added").and_then(Value::as_array).into_iter().flatten().filter_map(|v| node_id(Some(v))).collect()
}

fn pool_picks(pool: &EnginePool, stat: &str, budget: u32, candidates: Vec<i64>) -> Result<Picks> {
    let mutated = std::cell::Cell::new(false);
    let score = |candidates: &[i64]| {
        let chunks: Vec<Value> = chunk_ranges(candidates.len(), 6)
            .into_iter()
            .map(|(a, b)| serde_json::json!({ "ids": &candidates[a..b], "stat": stat, "moves": true }))
            .collect();
        let scored = if mutated.get() { pool.scatter_mutated("score_nodes", chunks)? } else { pool.scatter("score_nodes", chunks)? };
        Ok(scored.iter().flat_map(|r| r.get("nodes").and_then(Value::as_array).into_iter().flatten().cloned()).collect())
    };
    let take = |id: i64| {
        if !mutated.replace(true) {
            pool.forget_sync();
        }
        let added = pool.call_all("plan_alloc", serde_json::json!({ "id": id }))?;
        Ok(added.first().map(allocated_by).unwrap_or_default())
    };
    pick_points(budget, candidates, score, take)
}

/// `pool_picks` with one PoB worker allocating, finding the routes and confirming each pick, and the native engine scoring.
/// `known` holds the gains per point of the checked scan, which the first round must repeat.
fn native_picks(
    engine: &EngineHandle,
    pool: &EnginePool,
    native: &Hybrid,
    stat: &str,
    budget: u32,
    candidates: Vec<i64>,
    known: &HashMap<i64, f64>,
) -> Result<Picks> {
    sync_from(engine, pool)?;
    let (workers, respawned) = pool.workers()?;
    let worker = workers.first().filter(|_| !respawned).ok_or_else(|| Error::NotRunning("no worker holds the build".into()))?;
    let gains = std::cell::RefCell::new(HashMap::<i64, Value>::new());
    let differs = |id: i64, own: &Value, pob: &Value| Error::Other(format!("node {id} gains {own} natively and {pob} in PoB"));
    let score = |candidates: &[i64]| {
        let mut routes = worker.call("node_routes", serde_json::json!({ "ids": candidates, "stat": stat }))?.result;
        routes["stat"] = stat.into();
        routes["xml"] = main_xml(worker)?.into();
        let mut scored = native.call_strict("score_nodes", &routes, |method, params| engine.call(method, params.clone()).map(|o| o.result))?;
        let Value::Array(nodes) = scored["nodes"].take() else { return Ok(Vec::new()) };
        let first = gains.borrow().is_empty();
        let now: HashMap<i64, Value> = nodes.iter().filter_map(|n| Some((node_id(n.get("id"))?, n["p"].clone()))).collect();
        for node in nodes.iter().filter(|_| first) {
            let Some((id, dist)) = node_id(node.get("id")).zip(node["dist"].as_f64()) else { continue };
            let Some(pob) = known.get(&id).map(|per_point| Value::from(per_point * dist)) else { continue };
            if !same_gain(&node["p"], &pob) {
                return Err(differs(id, &node["p"], &pob));
            }
        }
        gains.replace(now);
        Ok(nodes)
    };
    let take = |id: i64| {
        let pob = worker.call("score_nodes", serde_json::json!({ "ids": [id], "stat": stat, "phase": "path" }))?.result["nodes"][0]["p"].take();
        let own = gains.borrow().get(&id).cloned().unwrap_or_default();
        if !same_gain(&own, &pob) {
            return Err(differs(id, &own, &pob));
        }
        Ok(allocated_by(&worker.call("plan_alloc", serde_json::json!({ "id": id }))?.result))
    };
    pick_points(budget, candidates, score, take)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn copies_of_a_mastery_share_one_check_and_keystones_do_not() {
        let part = json!({ "rules": [true, true, false, true, true, true], "fresh": [true, false, true, true, true, false] });
        let nodes: Vec<Value> = [1.0, 1.0, 5.0, 2.0, 3.0, 4.0].iter().map(|s| json!({ "s": s })).collect();
        assert_eq!(rule_kinds(&part, &nodes), [vec![0, 1], vec![3], vec![4], vec![5]]);
    }

    #[test]
    fn a_missing_or_different_gain_is_not_confirmed() {
        let own = json!({ "s": 100.0, "p": 200.0 });
        assert_eq!(differing(&own, Some(&json!({ "s": 100.9, "p": 200.0 })), &GAINS), None);
        assert_eq!(differing(&own, Some(&json!({ "s": 100.0, "p": 210.0 })), &GAINS), Some("p"));
        assert_eq!(differing(&own, Some(&json!({ "s": 100.0 })), &GAINS), Some("p"));
        assert_eq!(differing(&own, None, &GAINS), Some("s"));
    }

    #[test]
    fn the_best_native_gains_are_always_checked() {
        let mut nodes = vec![json!({ "s": 0.0, "p": 0.0 }); 1000];
        nodes[777] = json!({ "s": 0.0, "p": 9.0 });
        let checked = checked_rows(&nodes);
        assert!(checked.contains(&777) && checked.len() < 100);
    }
}
