//! Headless driver for the PoB engine. Useful for smoke tests, benchmarks and
//! poking at bridge methods without the desktop app.
//!
//!   pobctl --pob-root <dir> methods
//!   pobctl --pob-root <dir> call get_build
//!   pobctl --pob-root <dir> call load_build_code '{"code":"..."}'
//!   pobctl --pob-root <dir> stats path/to/build.xml
//!   pobctl --pob-root <dir> bench

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use clap::{Parser, Subcommand};
use pob_engine::{Engine, EngineConfig};
use serde_json::{json, Value};

#[path = "pobctl/edit_check.rs"]
mod edit_check;
#[path = "pobctl/route_check.rs"]
mod route_check;
#[path = "pobctl/save_check.rs"]
mod save_check;
#[path = "pobctl/saved_xml.rs"]
mod saved_xml;
#[path = "pobctl/session_check.rs"]
mod session_check;
#[path = "pobctl/import_check.rs"]
mod import_check;
#[path = "pobctl/planner_check.rs"]
mod planner_check;
#[path = "pobctl/trade_check.rs"]
mod trade_check;
#[path = "pobctl/edit_timing.rs"]
mod edit_timing;
#[path = "pobctl/item_timing.rs"]
mod item_timing;
#[path = "pobctl/items_check.rs"]
mod items_check;
#[path = "pobctl/panic_check.rs"]
mod panic_check;
#[path = "pobctl/compare_check.rs"]
mod compare_check;
#[path = "pobctl/opt_check.rs"]
mod opt_check;
#[path = "pobctl/read_check.rs"]
mod read_check;
#[path = "pobctl/tooltip_timing.rs"]
mod tooltip_timing;

// Every Lua allocation goes through the global allocator (mlua hands LuaJIT a
// Rust-backed allocator); the system heap is slow for that and slow to give
// memory back.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(name = "pobctl", about = "Drive the headless Path of Building engine")]
struct Cli {
    /// Directory containing PoB's Launch.lua (a pob-sync output or a PoB2 checkout's src/).
    #[arg(long, env = "POB_REDUX_POB_ROOT")]
    pob_root: PathBuf,
    /// Parent of "Path of Building (PoE2)/" (Builds, Settings.xml). Defaults to a temp dir.
    #[arg(long, env = "POB_REDUX_USER_DIR")]
    user_dir: Option<PathBuf>,
    /// Keep compiled Lua here between runs, as the app does. Off by default.
    #[arg(long, env = "POB_REDUX_CACHE_DIR")]
    cache_dir: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List bridge methods.
    Methods,
    /// Call a bridge method with optional JSON params.
    Call { method: String, params: Option<String> },
    /// Load a build XML file and print its sidebar stats.
    Stats { file: PathBuf },
    /// Boot and time a few full recalculations.
    Bench {
        #[arg(default_value_t = 10)]
        iterations: u32,
    },
    /// Evaluate a raw Lua expression against the live state.
    Eval { code: String },
    /// Node power for a build: PoB's sequential PowerBuilder vs the worker pool.
    Power {
        file: PathBuf,
        /// Power stat (e.g. Life, FullDPS); omit for PoB's default.
        #[arg(long)]
        stat: Option<String>,
        /// Max path distance; omit for the whole tree.
        #[arg(long)]
        depth: Option<f64>,
        /// Worker engines.
        #[arg(long, default_value_t = 4)]
        pool: usize,
        /// Skip the sequential reference run.
        #[arg(long)]
        no_sequential: bool,
        /// After the warm run, allocate the best node and rescan this many times,
        /// printing sync/scan time and each worker's Lua heap.
        #[arg(long, default_value_t = 0)]
        rounds: u32,
    },
    /// Gem DPS scoring for a socket group: sequential vs the worker pool.
    Gems {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        group: u32,
        #[arg(long, default_value_t = 4)]
        pool: usize,
    },
    /// Point planner: spend a budget on the tree and check it against one calc.
    Plan {
        file: PathBuf,
        #[arg(long, default_value = "Life")]
        stat: String,
        #[arg(long, default_value_t = 10)]
        budget: u32,
        #[arg(long, default_value_t = 4)]
        pool: usize,
    },
    /// Run the tree planner and gear optimiser on a corpus index (the pobredux/corpus repo).
    Corpus {
        index: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Planner budget in passive points.
        #[arg(long, default_value_t = 10)]
        budget: u32,
        /// Stats to plan for, one plan each.
        #[arg(long, value_delimiter = ',', default_value = "Life,CombinedDPS")]
        stats: Vec<String>,
        #[arg(long, default_value_t = 4)]
        pool: usize,
        /// At most this many stages per ascendancy.
        #[arg(long)]
        per_ascendancy: Option<usize>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        no_gear: bool,
        #[arg(long)]
        no_tree: bool,
    },
    /// Reference outputs for every usable stage of a corpus index, optionally compared with a baseline.
    Golden {
        index: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Earlier outputs to compare against; lists every stat that moved.
        #[arg(long)]
        baseline: Option<PathBuf>,
        /// Relative change that counts as a difference.
        #[arg(long, default_value_t = 1e-6)]
        tolerance: f64,
        /// Every number PoB outputs, not the curated list.
        #[arg(long)]
        all: bool,
        /// Engines run in parallel.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Exit with status 1 when the baseline differs.
        #[arg(long)]
        check: bool,
        /// Only the stages the corpus marks as core, which between them cover every gem, unique, item mod and tree feature.
        #[arg(long)]
        core: bool,
        /// Lua to run in place of the stat list; it returns `skill` and `stats`.
        #[arg(long)]
        lua: Option<PathBuf>,
        /// Build ids to run, by prefix.
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
    },
    /// Ask PoB and the native engine the same question for every build of a corpus index and list the differences.
    NativeCheck {
        index: PathBuf,
        /// Bridge method to compare; it must be one the native engine has.
        method: String,
        /// JSON params for the method.
        params: Option<String>,
        /// Relative difference that counts, floored at an absolute 0.01.
        #[arg(long, default_value_t = 0.01)]
        tolerance: f64,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        limit: Option<usize>,
        /// Only stage ids that start with one of these.
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        /// Every corpus stage, not only the core ones.
        #[arg(long)]
        full: bool,
        /// Ask for each cell the Calcs tab shows, for `calc_cell_breakdown`, or each explained line for `sidebar_breakdown`.
        #[arg(long)]
        every_cell: bool,
        /// Write every difference here, one JSON line each.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Write every number and popup part PoB still answers here, one JSON line each.
        #[arg(long)]
        left: Option<PathBuf>,
        /// Settle each difference with the answer PoB writes after really making the change.
        #[arg(long)]
        real: bool,
        /// Compare what the app shows, where PoB has the last word on numbers it has calculated itself.
        #[arg(long)]
        shown: bool,
        /// Have PoB calculate every change, and list the stats that were answered otherwise without asking it.
        #[arg(long)]
        audit: bool,
        /// Ask once per item: `worn` for each worn item, `next` for each item of the next build in the index.
        #[arg(long, value_parser = ["worn", "next"])]
        items: Option<String>,
    },
    /// Compare the native answer for one changed item with PoB's preview and with PoB after the item is really changed.
    SwapCheck {
        index: PathBuf,
        /// `remove` takes off each worn item, `worn` puts a copy of it on, `next` puts on each item of the next build in the index.
        #[arg(long, default_value = "remove", value_parser = ["remove", "worn", "next"])]
        items: String,
        #[arg(long, default_value_t = 0.01)]
        tolerance: f64,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        limit: Option<usize>,
        /// Only stage ids that start with one of these.
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        /// Only slots that start with one of these.
        #[arg(long, value_delimiter = ',')]
        slots: Vec<String>,
        /// Every corpus stage, not only the core ones.
        #[arg(long)]
        full: bool,
        /// Write every differing change here, one JSON line each.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Score a sample of nodes in corpus builds with both engines, for every power stat the native engine has.
    PowerCheck {
        index: PathBuf,
        /// Nodes scored in each build, spread over the whole list.
        #[arg(long, default_value_t = 60)]
        nodes: usize,
        #[arg(long)]
        depth: Option<f64>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        full: bool,
        /// Write every difference here, one JSON line each.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Compares PoB alone with PoB behind the native engine, and the followed build with a fresh one, after each of many edits.
    EditCheck {
        index: PathBuf,
        /// Check this many random runs of edits per build in place of the fixed ones.
        #[arg(long, default_value_t = 0)]
        random: usize,
        /// Another seed gives other random runs.
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 3)]
        jobs: usize,
    },
    /// Opens and saves builds natively, then compares what PoB and the native engine read back.
    SaveCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        full: bool,
    },
    /// Gives a build that the native engine owns the same edits as PoB, then compares what each saves.
    SessionCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        full: bool,
        #[arg(long, default_value_t = 12)]
        steps: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Compares what each edit answers too.
        #[arg(long)]
        answers: bool,
        /// Compares the native engine's own sidebar numbers with PoB's after each edit.
        #[arg(long)]
        sidebar: bool,
        /// Keeps the last save of each engine in this folder.
        #[arg(long)]
        keep: Option<PathBuf>,
        /// Starts the native engine from this folder of our own data files.
        #[arg(long)]
        data: Option<PathBuf>,
        /// Makes these edits only.
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
    /// Compares the native commands about a second build with PoB's, and the builds after a copy.
    CompareCheck {
        index: PathBuf,
        /// Our data files for this game; the native engine reads nothing else.
        #[arg(long)]
        data: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
        /// Every stage, not only the core ones.
        #[arg(long)]
        full: bool,
        /// Checks the first of two chosen builds beside the second.
        #[arg(long)]
        pair: bool,
        /// Leaves the copies out.
        #[arg(long)]
        reads: bool,
    },
    /// Turns each build into a made-up character and compares what PoB and the native engine take from it.
    ImportCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        full: bool,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Keeps the character and the last save of each engine in this folder.
        #[arg(long)]
        keep: Option<PathBuf>,
        /// Starts the native engine from this folder of our own data files.
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Searches the trade site for each build in PoB and the native engine, with made-up replies.
    TradeCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        full: bool,
        /// How many rows of the Trader are searched in each build.
        #[arg(long, default_value_t = 1)]
        searches: usize,
        /// Starts the native engine from this folder of our own data files.
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Exports each PoE2 build as planner files and imports them again in PoB and the native engine.
    PlannerCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        full: bool,
        /// Imports the planner files of this folder in place of the builds.
        #[arg(long)]
        files: Option<PathBuf>,
        /// Keeps the last save of each engine in this folder.
        #[arg(long)]
        keep: Option<PathBuf>,
        /// Starts the native engine from this folder of our own data files.
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Compares the native routes over the passive tree with PoB's.
    RouteCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
    },
    /// Compares the native answers to the reading commands with PoB's, over the whole JSON.
    ReadCheck {
        index: PathBuf,
        /// Our data files for this game; the native engine reads nothing else.
        #[arg(long)]
        data: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        methods: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        /// Takes one stage out of this many.
        #[arg(long, default_value_t = 1)]
        every: usize,
        /// Every stage, not only the core ones.
        #[arg(long)]
        full: bool,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
        /// A folder for the answers that differ.
        #[arg(long)]
        keep: Option<PathBuf>,
    },
    /// Compares the optimisers, node power and timeless jewels of a native session with PoB's.
    OptCheck {
        index: PathBuf,
        #[arg(long)]
        area: String,
        /// Our data files for this game; the native engine reads nothing else.
        #[arg(long)]
        data: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 1)]
        every: usize,
        #[arg(long, default_value_t = 0)]
        skip: usize,
        #[arg(long)]
        full: bool,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
        /// JSON parameters in place of the usual cases.
        #[arg(long)]
        params: Option<String>,
        /// A folder for the answers that differ.
        #[arg(long)]
        keep: Option<PathBuf>,
        /// Asks only `pob` or only `native`, to time it.
        #[arg(long)]
        alone: Option<String>,
    },
    /// Compares the native item commands with PoB's: lists, details, crafting options and random edits.
    ItemsCheck {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
        /// Random edits for each item.
        #[arg(long, default_value_t = 4)]
        edits: usize,
        /// At most this many items of a build.
        #[arg(long, default_value_t = usize::MAX)]
        items: usize,
        /// How many worn items of a build also get the tooltip that compares them.
        #[arg(long, default_value_t = 2)]
        compared: usize,
        /// How many items of a build PoB changes after the questions.
        #[arg(long, default_value_t = 6)]
        changes: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// The unique, rare and base lists instead of builds.
        #[arg(long)]
        lists: bool,
        /// Our data files; compares what the native engine tells the item commands about a build with what PoB tells them.
        #[arg(long)]
        native: Option<PathBuf>,
        #[arg(long, default_value_t = 60)]
        shown: usize,
    },
    /// Times an edit and the sidebar that follows it, step by step, on builds from the smallest to the largest.
    EditTiming {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        /// How many builds, spread over the sizes in the corpus.
        #[arg(long, default_value_t = 9)]
        limit: usize,
        #[arg(long, default_value_t = 5)]
        rounds: usize,
    },
    /// Times item tooltips, item previews and the stats per worn item, step by step, on builds from the smallest to the largest.
    ItemTiming {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        /// How many builds, spread over the sizes in the corpus.
        #[arg(long, default_value_t = 9)]
        limit: usize,
        #[arg(long, default_value_t = 3)]
        rounds: usize,
        /// Worn items and items of the next build asked for in each round.
        #[arg(long, default_value_t = 4)]
        items: usize,
    },
    /// Times the first item tooltip 0, 100, 300 and 1000 ms after an edit, as the app asks for it, with the native engine off and on.
    TooltipTiming {
        index: PathBuf,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        #[arg(long, default_value_t = 5)]
        limit: usize,
        #[arg(long, default_value_t = 3)]
        rounds: usize,
    },
    /// Panics on purpose where the native engine runs, and checks that PoB answers. Meant for a release build.
    PanicCheck,
    /// Unique jewel suggestions: one engine vs the worker pool, with an equality check.
    Jewels {
        file: PathBuf,
        /// balanced, defence or damage.
        #[arg(long)]
        aim: Option<String>,
        #[arg(long, default_value_t = 4)]
        pool: usize,
        /// Skip the one-engine reference run.
        #[arg(long)]
        no_sequential: bool,
    },
}

fn plan_cmd(cfg: EngineConfig, file: PathBuf, stat: String, budget: u32, pool_size: usize) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, EnginePool};
    let engine = EngineHandle::spawn(cfg.clone());
    let pool = EnginePool::new(cfg, pool_size);
    pool.warm();
    engine.wait_ready()?;
    engine.call("load_build_file", json!({ "path": file.to_string_lossy() }))?;
    let plan = pob_engine::pool::plan_points(&engine, &pool, &stat, budget)?;
    let ids: Vec<String> = plan
        .get("picks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|p| p.get("path").and_then(Value::as_array).cloned().unwrap_or_default())
        .filter_map(|v| v.as_f64().map(|f| (f as i64).to_string()))
        .collect();
    let code = format!(
        r#"local build = main.modes["BUILD"]
local calcsTab = build.calcsTab
local ps
for _, s in ipairs(data.powerStatList) do if s.stat == "{stat}" then ps = s end end
local mode = build.viewMode
build.viewMode = "CALCS"
local calcFunc, calcBase = calcsTab:GetMiscCalculator()
local set = {{}}
for _, id in ipairs({{ {ids} }}) do set[build.spec.nodes[id]] = true end
local v = calcsTab:CalculatePowerStat(ps, calcFunc({{ addNodes = set }}), calcBase)
build.viewMode = mode
return {{ combined = v }}"#,
        ids = ids.join(", ")
    );
    let check = engine.eval(&code)?;
    let total = plan.get("total").and_then(Value::as_f64).unwrap_or(0.0);
    let combined = check.get("combined").and_then(Value::as_f64).unwrap_or(f64::NAN);
    eprintln!("plan: {:.0} ms, total {total:.3}, one-calc check {combined:.3}", plan.get("ms").and_then(Value::as_f64).unwrap_or(0.0));
    Ok(json!({ "plan": plan, "combined_check": combined, "difference": combined - total }))
}

const CORPUS_STATS: &[&str] = &[
    "Life", "EnergyShield", "TotalEHP", "CombinedDPS", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int",
    "ReqStr", "ReqDex", "ReqInt", "MovementSpeedMod",
];

struct CorpusOpts {
    index: PathBuf,
    out: PathBuf,
    budget: u32,
    stats: Vec<String>,
    pool: usize,
    per_ascendancy: Option<usize>,
    limit: Option<usize>,
    no_gear: bool,
    no_tree: bool,
}

fn corpus_selection(index: &Value, per_ascendancy: Option<usize>) -> Vec<Value> {
    let usable: Vec<&Value> = index["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["duplicateOf"].is_null() && s["nearDuplicateOf"].is_null() && s["flags"].as_array().is_some_and(|f| f.is_empty()))
        .collect();
    let Some(cap) = per_ascendancy else { return usable.into_iter().cloned().collect() };
    let mut order: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, [Vec<&Value>; 3]> = std::collections::HashMap::new();
    for s in usable {
        let asc = s["ascendancy"].as_str().unwrap_or("none").to_string();
        if !groups.contains_key(&asc) {
            order.push(asc.clone());
        }
        let slot = match s["kind"].as_str() {
            Some("ladder") => 0,
            Some("guide") => 1,
            _ => 2,
        };
        groups.entry(asc).or_default()[slot].push(s);
    }
    let mut out = Vec::new();
    for asc in order {
        let mut buckets = groups.remove(&asc).unwrap_or_default().map(|b| b.into_iter());
        let mut taken = 0;
        while taken < cap {
            let mut any = false;
            for b in buckets.iter_mut() {
                if taken < cap {
                    if let Some(s) = b.next() {
                        out.push(s.clone());
                        taken += 1;
                        any = true;
                    }
                }
            }
            if !any {
                break;
            }
        }
    }
    out
}

/// A corpus stage as ingest measured it: its loadout, and its main skill.
fn load_stage(engine: &pob_engine::EngineHandle, stage: &Value, corpus_dir: &std::path::Path) -> Result<(), pob_engine::Error> {
    // A merged index names each stage's file; one snapshot's own index keeps them in xml/.
    let xml = match stage["xml"].as_str() {
        Some(path) => corpus_dir.join(path),
        None => corpus_dir.join("xml").join(format!("{}.xml", stage["source"].as_str().unwrap_or_default())),
    };
    engine.call("load_build_file", json!({ "path": xml.to_string_lossy() }))?;
    if let Some(name) = stage["loadout"].as_str() {
        engine.call("select_loadout", json!({ "name": name }))?;
    }
    // Ingest replaced a 0-DPS main skill; group numbers shift between PoB versions, names do not.
    if stage["mainSkillFixed"].as_bool() == Some(true) {
        let by_name = stage["mainSkill"].as_str().map(|s| engine.call("set_main_skill", json!({ "skill": s })));
        if !matches!(by_name, Some(Ok(_))) {
            if let Some(group) = stage["mainSocketGroup"].as_u64() {
                engine.call("set_main_skill", json!({ "index": group }))?;
            }
        }
    }
    Ok(())
}

fn read_json(path: &std::path::Path) -> Result<Value, pob_engine::Error> {
    let text = std::fs::read_to_string(path).map_err(|e| pob_engine::Error::Other(format!("{}: {e}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| pob_engine::Error::Other(format!("{}: {e}", path.display())))
}

fn corpus_cmd(cfg: EngineConfig, o: CorpusOpts) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, EnginePool, Error};
    use std::io::Write;
    let text = std::fs::read_to_string(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let index: Value = serde_json::from_str(&text).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    // PoB resolves a relative build path against its own folders, so hand it absolute ones.
    let index_path = std::path::absolute(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let done: std::collections::HashSet<String> = std::fs::read_to_string(&o.out)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["id"].as_str().map(str::to_string))
        .collect();
    let mut stages = corpus_selection(&index, o.per_ascendancy);
    stages.retain(|s| s["id"].as_str().is_some_and(|id| !done.contains(id)));
    if let Some(n) = o.limit {
        stages.truncate(n);
    }
    // As in the app, so POB_REDUX_ENGINE=native plans with the native engine.
    let engine = EngineHandle::spawn_with_idle_work(cfg.clone());
    let pool = EnginePool::new(cfg, o.pool);
    pool.warm();
    engine.wait_ready()?;
    if pob_engine::hybrid::enabled() {
        while engine.native().is_none() {
            engine.call("build_rev", Value::Null)?;
        }
        engine.native().map(|native| native.wait_ready());
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&o.out)
        .map_err(|e| Error::Other(format!("{}: {e}", o.out.display())))?;
    let started = Instant::now();
    let (mut ok, mut failed) = (0usize, 0usize);
    for (n, stage) in stages.iter().enumerate() {
        let t = Instant::now();
        let id = stage["id"].as_str().unwrap_or_default();
        let mut line = json!({
            "id": id,
            "ascendancy": stage["ascendancy"],
            "kind": stage["kind"],
            "stage": stage["stage"],
            "gear": stage["gear"],
            "level": stage["level"],
            "mainSkill": stage["mainSkill"],
        });
        let mut run = || -> Result<(), Error> {
            load_stage(&engine, stage, &corpus_dir)?;
            line["before"] = engine.call("get_stats", json!({ "fields": CORPUS_STATS }))?.result["stats"].clone();
            let sanity = engine.call("sanity_check", Value::Null)?.result;
            line["findings"] = json!(sanity["findings"].as_array().into_iter().flatten().map(|f| f["area"].clone()).collect::<Vec<_>>());
            if !o.no_tree {
                let mut plans = serde_json::Map::new();
                for stat in &o.stats {
                    let v = match pob_engine::pool::plan_points(&engine, &pool, stat, o.budget) {
                        Ok(p) => json!({
                            "total": p["total"],
                            "spent": p["spent"],
                            "picks": p["picks"].as_array().map_or(0, Vec::len),
                            "nodes": p["picks"].as_array().into_iter().flatten().map(|pick| pick["id"].clone()).collect::<Vec<_>>(),
                            "ms": p["ms"],
                        }),
                        Err(e) => json!({ "error": e.to_string() }),
                    };
                    plans.insert(stat.clone(), v);
                }
                line["plans"] = Value::Object(plans);
            }
            if !o.no_gear && stage["gear"].as_str() == Some("full") {
                let g = engine.call("optimise_gear", json!({ "preset": "balanced" }))?.result;
                line["gearOpt"] = json!({
                    "ms": g["ms"],
                    "before": g["before"],
                    "after": g["after"],
                    "proposals": g["proposals"].as_array().map_or(0, Vec::len),
                    "skipped": g["skipped"].as_array().map_or(0, Vec::len),
                });
            }
            Ok(())
        };
        match run() {
            Ok(()) => ok += 1,
            Err(e) => {
                failed += 1;
                line["error"] = json!(e.to_string());
            }
        }
        line["ms"] = json!(t.elapsed().as_millis() as u64);
        writeln!(out, "{line}").map_err(|e| Error::Other(e.to_string()))?;
        out.flush().ok();
        eprintln!(
            "[{}/{}] {} {} {:.1}s",
            n + 1,
            stages.len(),
            stage["ascendancy"].as_str().unwrap_or("?"),
            stage["name"].as_str().unwrap_or(id),
            t.elapsed().as_secs_f64()
        );
    }
    Ok(json!({ "stages": stages.len(), "ok": ok, "failed": failed, "minutes": started.elapsed().as_secs_f64() / 60.0 }))
}

const GOLDEN_STATS: &[&str] = &[
    "Life", "Mana", "EnergyShield", "Spirit", "Ward", "Armour", "Evasion", "TotalEHP", "PhysicalMaximumHitTaken",
    "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken", "FireResist",
    "ColdResist", "LightningResist", "ChaosResist", "BlockChance", "SpellBlockChance", "SpellSuppressionChance",
    "LifeRegenRecovery", "ManaRegenRecovery", "EnergyShieldRegenRecovery", "LifeUnreserved", "ManaUnreserved", "Str",
    "Dex", "Int", "ReqStr", "ReqDex", "ReqInt", "MovementSpeedMod", "EffectiveMovementSpeedMod", "AverageHit",
    "AverageDamage", "Speed", "HitChance", "CritChance", "CritMultiplier", "TotalDPS", "CombinedDPS", "FullDPS",
    "TotalDotDPS", "BleedDPS", "IgniteDPS", "PoisonDPS", "ImpaleDPS", "ManaCost", "LifeCost",
];
const GOLDEN_MINION_STATS: &[&str] = &["Life", "EnergyShield", "TotalDPS", "CombinedDPS", "AverageHit", "Speed"];

/// Lua returning the build's main skill and its output numbers: the listed stats, or every one with `all`.
fn golden_lua(all: bool) -> String {
    let list = |keys: &[&str]| {
        if all {
            "nil".to_string()
        } else {
            format!("{{ {} }}", keys.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>().join(", "))
        }
    };
    format!(
        r#"local build = main.modes["BUILD"]
local out = build.calcsTab.mainOutput
local stats = {{}}
local function put(prefix, t, keys)
	local function one(k, v)
		if type(k) == "string" and type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then stats[prefix .. k] = v end
	end
	if keys then for _, k in ipairs(keys) do one(k, t[k]) end else for k, v in pairs(t) do one(k, v) end end
end
put("", out, {main})
if type(out.Minion) == "table" then put("Minion.", out.Minion, {minion}) end
local group = build.skillsTab.socketGroupList[build.mainSocketGroup]
return {{ skill = group and group.displayLabel or false, stats = stats }}"#,
        main = list(GOLDEN_STATS),
        minion = list(GOLDEN_MINION_STATS)
    )
}

/// The corpus commit a run used, marked when the working tree differs from it.
fn corpus_commit(dir: &std::path::Path) -> Value {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    match git(&["rev-parse", "HEAD"]) {
        Some(sha) if git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty()) => json!(format!("{sha}-dirty")),
        Some(sha) => json!(sha),
        None => Value::Null,
    }
}

struct GoldenOpts {
    index: PathBuf,
    out: PathBuf,
    baseline: Option<PathBuf>,
    tolerance: f64,
    all: bool,
    jobs: usize,
    core: bool,
    lua: Option<PathBuf>,
    ids: Vec<String>,
}

fn golden_cmd(cfg: EngineConfig, o: GoldenOpts) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, Error};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let index = read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let corpus = corpus_commit(&corpus_dir);
    let mut stages = corpus_selection(&index, None);
    if o.core {
        stages.retain(|s| s["core"] == true);
        if stages.is_empty() {
            return Err(Error::Other(format!("{} marks no core stages; run bun run merge in the corpus", o.index.display())));
        }
    }
    if !o.ids.is_empty() {
        stages.retain(|s| o.ids.iter().any(|want| s["id"].as_str().is_some_and(|id| id.starts_with(want.as_str()))));
    }
    let code = match &o.lua {
        Some(path) => std::fs::read_to_string(path).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?,
        None => golden_lua(o.all),
    };
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let builds = std::sync::Mutex::new(std::collections::BTreeMap::<String, Value>::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            s.spawn(|| {
                let engine = EngineHandle::spawn(cfg.clone());
                if engine.wait_ready().is_err() {
                    return;
                }
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(stage) = stages.get(n) else { break };
                    let mut entry = json!({ "ascendancy": stage["ascendancy"] });
                    match load_stage(&engine, stage, &corpus_dir).and_then(|_| engine.eval(&code)) {
                        Ok(v) => {
                            entry["skill"] = v["skill"].clone();
                            entry["stats"] = if v["stats"].is_object() { v["stats"].clone() } else { json!({}) };
                        }
                        Err(e) => entry["error"] = json!(e.to_string()),
                    }
                    builds.lock().unwrap().insert(stage["id"].as_str().unwrap_or_default().to_string(), entry);
                    if (n + 1).is_multiple_of(50) {
                        eprintln!("[{}/{}] {:.0}s", n + 1, stages.len(), started.elapsed().as_secs_f64());
                    }
                }
            });
        }
    });
    let builds = builds.into_inner().unwrap();
    let failed = builds.values().filter(|b| b.get("error").is_some()).count();
    let sync = std::fs::read_to_string(cfg.pob_root.join("SYNC.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let pob = sync.map_or(Value::Null, |s| {
        json!({ "game": s["game"], "version": s["upstream_version"], "commit": s["upstream_commit"], "patches": s["patches"] })
    });
    // One build per line keeps a regenerated file reviewable as a diff.
    let mut text = format!("{{\n\"pob\": {pob},\n\"corpus\": {corpus},\n\"stats\": {},\n\"builds\": {{\n", json!(if o.all { "all" } else { "curated" }));
    for (i, (id, b)) in builds.iter().enumerate() {
        text.push_str(&format!("{}: {b}{}\n", json!(id), if i + 1 < builds.len() { "," } else { "" }));
    }
    text.push_str("}\n}\n");
    std::fs::write(&o.out, text).map_err(|e| Error::Other(format!("{}: {e}", o.out.display())))?;
    let mut summary = json!({
        "builds": builds.len(),
        "failed": failed,
        "seconds": started.elapsed().as_secs_f64().round(),
        "corpus": corpus,
        "out": o.out.display().to_string(),
    });
    if corpus.as_str().is_some_and(|c| c.ends_with("-dirty")) {
        summary["warning"] = json!("the corpus has uncommitted changes, so CI cannot check out the commit this run used");
    }
    if let Some(path) = &o.baseline {
        let mut baseline = read_json(path)?;
        if o.core {
            if let Some(all) = baseline["builds"].as_object_mut() {
                all.retain(|id, _| builds.contains_key(id));
            }
        }
        let units: std::collections::HashMap<String, String> = stages
            .iter()
            .filter_map(|s| Some((s["id"].as_str()?.to_string(), s["unit"].as_str()?.to_string())))
            .collect();
        let mut diff = golden_diff(&baseline, &json!({ "builds": builds }), o.tolerance, &units);
        if baseline["corpus"] != corpus {
            diff["corpusChanged"] = json!({ "baseline": baseline["corpus"], "now": corpus });
        }
        summary["passed"] = json!(diff["changedValues"] == 0 && diff["missing"].as_array().is_some_and(Vec::is_empty) && failed == 0);
        summary["diff"] = diff;
    }
    Ok(summary)
}

struct NativeCheckOpts {
    index: PathBuf,
    method: String,
    params: Value,
    tolerance: f64,
    jobs: usize,
    limit: Option<usize>,
    ids: Vec<String>,
    full: bool,
    every_cell: bool,
    out: Option<PathBuf>,
    left: Option<PathBuf>,
    items: Option<String>,
    real: bool,
    shown: bool,
    audit: bool,
}

/// The gear and jewels of a corpus stage as (slot, item text).
fn stage_items(stage: &Value, corpus_dir: &std::path::Path) -> Option<Vec<(String, String)>> {
    let xml = std::fs::read_to_string(corpus_dir.join(stage["xml"].as_str()?)).ok()?;
    let mut build = redux_core::parse_build_xml(&xml).ok()?;
    build.select_loadout(stage["loadout"].as_str(), None, None);
    let gear = build.active_item_set_ref().into_iter().flat_map(|set| set.slots.iter().map(|(slot, id)| (slot.clone(), *id)));
    let jewels = build.active_spec_ref().into_iter().flat_map(|spec| spec.jewel_sockets.iter().map(|(node, id)| (format!("Jewel {node}"), *id)));
    let mut items: Vec<_> = gear.chain(jewels).filter_map(|(slot, id)| Some((slot, build.items.get(&id)?.raw.clone()))).collect();
    items.sort();
    Some(items)
}

/// The next build's items for the slots of this one. Its jewels go in this build's own sockets.
fn next_items(stage: &Value, index: &[Value], corpus_dir: &std::path::Path) -> Vec<(String, String)> {
    let at = index.iter().position(|s| s["id"] == stage["id"]).unwrap_or_default();
    let next = index.iter().cycle().skip(at + 1).take(index.len()).find(|s| s["source"] != stage["source"]);
    let is_jewel = |(slot, _): &(String, String)| slot.starts_with("Jewel ");
    let (jewels, mut gear): (Vec<_>, Vec<_>) = next.and_then(|next| stage_items(next, corpus_dir)).unwrap_or_default().into_iter().partition(is_jewel);
    let sockets = stage_items(stage, corpus_dir).unwrap_or_default().into_iter().filter(is_jewel);
    gear.extend(sockets.zip(jewels).map(|((socket, _), (_, jewel))| (socket, jewel)));
    gear
}

/// List items are named by these fields, so one missing row does not shift every row after it.
const ITEM_NAMES: &[&str] = &["stat", "id", "key", "name", "label", "lhs", "slot", "text"];

fn item_path(item: &Value, at: usize) -> String {
    let name = ITEM_NAMES.iter().find_map(|field| match &item[*field] {
        Value::String(s) if *field == "text" => Some(strip(s).replace(|c: char| c.is_ascii_digit() || "+-.,".contains(c), "")),
        Value::String(s) => Some(strip(s)),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    let actor = item["actor"].as_str().filter(|a| *a != "player").map(|a| format!("{a}.")).unwrap_or_default();
    name.map_or_else(|| at.to_string(), |n| format!("{actor}{n}"))
}

/// Whether two texts differ only in their numbers, and those only within the tolerance.
fn same_numbers(a: &str, b: &str, tolerance: f64) -> bool {
    let split = |text: &str| -> (String, Vec<f64>) {
        let (mut words, mut numbers, mut number) = (String::new(), Vec::new(), String::new());
        for c in strip(text).chars().chain(['\0']) {
            if c.is_ascii_digit() || c == '.' || c == '-' {
                number.push(c);
            } else if c != ',' {
                if !number.is_empty() {
                    match number.parse() {
                        Ok(n) => numbers.push(n),
                        Err(_) => words.push_str(&number),
                    }
                    words.push('#');
                    number.clear();
                }
                words.push(c);
            }
        }
        (words, numbers)
    };
    let ((words_a, a), (words_b, b)) = (split(a), split(b));
    let close = |(x, y): (&f64, &f64)| (x - y).abs() <= (tolerance * x.abs().max(y.abs())).max(0.11);
    words_a == words_b && a.len() == b.len() && a.iter().zip(&b).all(close)
}

/// Differences between two answers as (path, PoB, native). `native` flags mark overlaid values and are not compared.
fn answer_diff(path: &str, pob: &Value, native: &Value, tolerance: f64, out: &mut Vec<(String, Value, Value)>) {
    match (pob, native) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or_default(), b.as_f64().unwrap_or_default());
            if (a - b).abs() > (tolerance * a.abs().max(b.abs())).max(0.01) {
                out.push((path.into(), pob.clone(), native.clone()));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            // A written number is compared through its raw value.
            let written = a.get("value").is_some_and(Value::is_number) && b.get("value").is_some_and(Value::is_number);
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys.into_iter().filter(|k| *k != "native" && !(written && *k == "rhs")) {
                let get = |m: &serde_json::Map<String, Value>| m.get(key).cloned().unwrap_or(Value::Null);
                answer_diff(&format!("{path}.{key}"), &get(a), &get(b), tolerance, out);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            let named = |list: &[Value]| {
                let mut seen = std::collections::HashMap::<String, usize>::new();
                list.iter()
                    .enumerate()
                    .map(|(at, item)| {
                        let name = item_path(item, at);
                        let n = seen.entry(name.clone()).or_default();
                        *n += 1;
                        (if *n > 1 { format!("{name}#{n}") } else { name }, item.clone())
                    })
                    .collect::<std::collections::BTreeMap<String, Value>>()
            };
            let (a, b) = (named(a), named(b));
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let (x, y) = (a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null));
                answer_diff(&format!("{path}[{key}]"), x, y, tolerance, out);
            }
        }
        _ if pob == native => {}
        (Value::String(a), Value::String(b)) if same_numbers(a, b, tolerance) => {}
        _ => out.push((path.into(), pob.clone(), native.clone())),
    }
}

/// Per kind of answer: how many are native, and how many there are.
type Coverage = std::collections::BTreeMap<&'static str, [usize; 2]>;

fn count_native(answer: &Value, coverage: &mut Coverage) {
    match answer {
        Value::Object(m) => {
            let is_native = m.get("native") == Some(&json!(true));
            let has_number = |field: &str| m.get(field).and_then(Value::as_str).is_some_and(|text| strip(text).contains(|c: char| c.is_ascii_digit()));
            let kind = match m.get("type").and_then(Value::as_str) {
                Some("table") if m["cols"][0]["key"] == "displayValue" => Some("modifier lists"),
                Some("table") => Some("other tables"),
                Some("text") => Some("steps"),
                _ if m.contains_key("rhs") => has_number("rhs").then_some("rows"),
                _ if m.contains_key("text") => has_number("text").then_some("cells"),
                _ => None,
            };
            if let Some(kind) = kind.or(is_native.then_some("other")) {
                let count = coverage.entry(kind).or_default();
                count[0] += usize::from(is_native);
                count[1] += 1;
            }
            m.values().for_each(|value| count_native(value, coverage));
        }
        Value::Array(a) => a.iter().for_each(|value| count_native(value, coverage)),
        _ => {}
    }
}

/// Every number and popup part without a native answer, named by its place in the answer.
fn list_left(answer: &Value, path: &str, id: &str, left: &mut Vec<Value>) {
    let mut names = Vec::new();
    let mut counted = Coverage::new();
    if let Value::Object(fields) = answer {
        let whole = json!(fields.iter().filter(|(name, _)| !["sections", "subSections", "rows", "cells"].contains(&name.as_str())).collect::<std::collections::BTreeMap<_, _>>());
        count_native(&whole, &mut counted);
        if counted.values().any(|[native, all]| native < all) {
            left.push(json!({ "id": id, "path": path, "part": answer }));
        }
        names.extend(fields.iter());
    }
    for (name, value) in names {
        for (at, item) in value.as_array().into_iter().flatten().enumerate().filter(|(_, item)| item.is_object()) {
            let place = item["index"].as_u64().unwrap_or(at as u64);
            let label = item["label"].as_str().map(strip).unwrap_or_default();
            list_left(item, &format!("{path}/{name}:{place}{label}"), id, left);
        }
    }
}

/// The parameters of `calc_cell_breakdown` for every cell on the Calcs tab that has one.
/// The cells with a popup as (path, params).
fn explained_lines(sidebar: &Value) -> Vec<(String, Value)> {
    let rows = sidebar["rows"].as_array().into_iter().flatten().enumerate().filter(|(_, row)| row["hasBreakdown"] == true);
    rows.map(|(at, row)| (format!("{}{}", if row["actor"] == "minion" { "Minion." } else { "" }, row["stat"].as_str().unwrap_or("line")), json!({ "rowIndex": at + 1 }))).collect()
}

fn shown_cells(tab: &Value, actor: &Value) -> Vec<(String, Value)> {
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let mut cells = Vec::new();
    for section in list(tab, "sections") {
        for sub in list(&section, "subSections") {
            for row in list(&sub, "rows") {
                for cell in list(&row, "cells").iter().filter(|cell| cell["hasBreakdown"] == true) {
                    let path = format!("{}/{}/{}/{}", section["index"], sub["index"], row["index"], cell["index"]);
                    cells.push((path, json!({ "section": section["index"], "sub": sub["index"], "row": row["index"], "col": cell["index"], "actor": actor })));
                }
            }
        }
    }
    cells
}

/// PoB lists modifiers of equal size in any order, so a table's rows are compared sorted, each with its links.
fn sort_table_rows(answer: &mut Value) {
    match answer {
        Value::Array(items) => items.iter_mut().for_each(sort_table_rows),
        Value::Object(fields) if fields.get("type").is_some_and(|t| t == "table") => {
            let links = fields.get("links").and_then(Value::as_array).cloned().unwrap_or_default();
            let Some(rows) = fields.get_mut("rows").and_then(Value::as_array_mut) else { return };
            for (at, row) in rows.iter_mut().enumerate() {
                let mut own: Vec<Value> = links.iter().filter(|link| link["row"] == at).cloned().collect();
                own.iter_mut().for_each(|link| link["row"] = Value::Null);
                if let Value::Object(row) = row {
                    row.insert("links".into(), Value::Array(own));
                }
            }
            rows.sort_by_cached_key(Value::to_string);
            fields.remove("links");
        }
        Value::Object(fields) => fields.values_mut().for_each(sort_table_rows),
        _ => {}
    }
}

const DOES_NOT_FIT: &str = "does not fit";

/// PoB's answer written from its numbers after each change is really made, or null when it cannot make or undo one.
fn answer_after_swaps(engine: &pob_engine::EngineHandle, method: &str, params: &Value, reload: &dyn Fn() -> Result<(), pob_engine::Error>) -> Result<Value, pob_engine::Error> {
    let asked = engine.call("compare_requests", json!({ "method": method, "params": params }))?.result;
    let stats = ["Life", "EnergyShield", "TotalEHP", "CombinedDPS", "Str", "Dex", "Int"].map(lua_string).join(",");
    engine.eval("__swaps = {}")?;
    for request in asked["requests"].as_array().into_iter().flatten() {
        if request["toggle"] == true {
            engine.eval("__swaps[#__swaps + 1] = false")?;
            continue;
        }
        let Some(slot) = request["slot"].as_str() else { return Ok(Value::Null) };
        let raw = request["raw"].as_str().map_or("nil".into(), lua_string);
        let check = |change: &str| engine.eval(&format!("return (function(...)\n{}\nend)({{{stats}}}{change})", include_str!("swap_check.lua")));
        let got = check(&format!(",{},{raw}", lua_string(slot)))?;
        if got["before"] != got["restored"] {
            engine.eval("__kept = { __swaps, __swapped }")?;
            reload()?;
            engine.eval("__swaps, __swapped = __kept[1], __kept[2]")?;
            if check("")?["before"] != got["before"] {
                return Ok(Value::Null);
            }
        }
        if got["error"].as_str().is_some_and(|e| e.contains(" does not fit ")) {
            return Ok(json!(DOES_NOT_FIT));
        }
        if !got["error"].is_null() {
            return Ok(Value::Null);
        }
        engine.eval("__swaps[#__swaps + 1] = __swapped")?;
    }
    engine.call("compare_with_outputs", json!({ "method": method, "params": params })).map(|r| r.result)
}

fn native_check_cmd(cfg: EngineConfig, o: NativeCheckOpts) -> Result<Value, pob_engine::Error> {
    use pob_engine::hybrid::Hybrid;
    use pob_engine::{EngineHandle, Error, Game};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let index = read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = corpus_selection(&index, None);
    stages.retain(|s| {
        let id = s["id"].as_str().unwrap_or_default();
        if o.ids.is_empty() { o.full || s["core"] == true } else { o.ids.iter().any(|want| id.starts_with(want.as_str())) }
    });
    stages.truncate(o.limit.unwrap_or(usize::MAX));
    let all = index["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    struct Row {
        id: String,
        diffs: Vec<(String, Value, Value, Value)>,
        error: Option<String>,
        coverage: Coverage,
        left: Vec<Value>,
        settled: usize,
        unsettled: usize,
        unfit: usize,
        pob_ms: f64,
        both_ms: f64,
    }
    let rows = Mutex::new(Vec::<Row>::new());
    let asked = Mutex::new(std::collections::BTreeMap::<String, u64>::new());
    let audited = Mutex::new(std::collections::BTreeMap::<String, (u64, Vec<Value>)>::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            // Calculations recurse; the default 2 MB stack is too small for the largest builds.
            let worker = std::thread::Builder::new().stack_size(16 * 1024 * 1024);
            let _ = worker.spawn_scoped(s, || {
                let engine = EngineHandle::spawn(cfg.clone());
                if engine.wait_ready().is_err() {
                    return;
                }
                let is_poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let native = Hybrid::start(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root);
                if !native.wait_ready() {
                    return;
                }
                if o.audit && engine.eval(include_str!("compare_audit.lua")).is_err() {
                    return;
                }
                let ask = |method: &str, params: &Value| engine.call(method, params.clone()).map(|r| r.result);
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut params = vec![(String::new(), o.params.clone())];
                    let mut row = Row { id: stage["id"].as_str().unwrap_or_default().into(), diffs: Vec::new(), error: None, coverage: Coverage::new(), left: Vec::new(), settled: 0, unsettled: 0, unfit: 0, pob_ms: 0.0, both_ms: 0.0 };
                    // A swap that PoB could not undo breaks the first load after it.
                    let loaded = load_stage(&engine, stage, &corpus_dir).or_else(|_| load_stage(&engine, stage, &corpus_dir));
                    if let Some(items) = &o.items {
                        let list = if items == "worn" { stage_items(stage, &corpus_dir).unwrap_or_default() } else { next_items(stage, all, &corpus_dir) };
                        params = if o.method == "item_outputs" {
                            vec![(String::new(), json!({ "swaps": list.iter().map(|(slot, raw)| json!({ "slot": slot, "raw": raw })).collect::<Vec<_>>() }))]
                        } else {
                            list.into_iter().map(|(slot, raw)| (slot.clone(), json!({ "raw": raw, "text": raw, "slot": slot, "slotName": slot, "statDifferences": true }))).collect()
                        };
                    }
                    if let Err(e) = loaded {
                        row.error = Some(e.to_string());
                        params.clear();
                    } else if o.every_cell {
                        let of_sidebar = o.method == "sidebar_breakdown";
                        match ask(if of_sidebar { "get_sidebar" } else { "calc_sections" }, &o.params) {
                            Ok(tab) => params = if of_sidebar { explained_lines(&tab) } else { shown_cells(&tab, &o.params["actor"]) },
                            Err(e) => {
                                row.error = Some(e.to_string());
                                params.clear();
                            }
                        }
                    }
                    if o.audit {
                        let _ = engine.eval(&format!("__audit.id = {}", lua_string(&row.id)));
                    }
                    for (path, params) in params {
                        let t = Instant::now();
                        let pob = ask(&o.method, &params);
                        row.pob_ms += t.elapsed().as_secs_f64() * 1000.0;
                        let pob = match pob {
                            Ok(mut pob) => {
                                sort_table_rows(&mut pob);
                                pob
                            }
                            // PoB refuses an item that does not fit; there is nothing to compare then.
                            Err(_) if o.items.is_some() => continue,
                            Err(e) => {
                                row.error = Some(e.to_string());
                                continue;
                            }
                        };
                        let t = Instant::now();
                        let answer = if o.shown { native.call(&o.method, &params, ask) } else { native.call_strict(&o.method, &params, ask) };
                        row.both_ms += t.elapsed().as_secs_f64() * 1000.0;
                        match answer {
                            Ok(mut native) => {
                                sort_table_rows(&mut native);
                                count_native(&native, &mut row.coverage);
                                if o.left.is_some() {
                                    list_left(&native, &path, &row.id, &mut row.left);
                                }
                                let mut diffs = Vec::new();
                                answer_diff(&path, &pob, &native, o.tolerance, &mut diffs);
                                let mut left = Vec::new();
                                let mut settled = false;
                                if o.real && !diffs.is_empty() {
                                    // A swap that PoB could not undo breaks the first load after it.
                                    let reload = || load_stage(&engine, stage, &corpus_dir).or_else(|_| load_stage(&engine, stage, &corpus_dir));
                                    let real = answer_after_swaps(&engine, &o.method, &params, &reload).unwrap_or_default();
                                    if real == DOES_NOT_FIT {
                                        row.unfit += 1;
                                        continue;
                                    }
                                    if real.is_null() {
                                        row.unsettled += 1;
                                        let _ = reload();
                                    } else {
                                        settled = true;
                                        answer_diff(&path, &real, &native, o.tolerance, &mut left);
                                        let before = diffs.len();
                                        diffs.retain(|(at, ..)| left.iter().any(|(other, ..)| other == at));
                                        row.settled += before - diffs.len();
                                    }
                                }
                                row.diffs.extend(diffs.into_iter().map(|(at, pob, native)| {
                                    let real = left.iter().find(|(other, ..)| *other == at).map(|(_, real, _)| real.clone());
                                    (at, pob, native, if settled { real.unwrap_or_default() } else { json!("not settled") })
                                }));
                            }
                            Err(e) => row.error = Some(format!("{path} {e}")),
                        }
                    }
                    rows.lock().unwrap().push(row);
                }
                let counts = engine.eval("local c = __bridge._compare local out = { [\"changes calculated\"] = c.calculations, [\"changes\"] = c.changes, [\"changes refused\"] = c.refused } for k, v in pairs(c.asked) do out[k] = v end return out");
                let wrong = if o.audit { engine.eval("return __audit.wrong").unwrap_or_default() } else { Value::Null };
                for (rule, found) in wrong.as_object().into_iter().flatten() {
                    let mut audited = audited.lock().unwrap();
                    let (count, samples) = audited.entry(rule.clone()).or_default();
                    *count += found["count"].as_u64().unwrap_or_default();
                    samples.extend(found["samples"].as_array().into_iter().flatten().cloned());
                    samples.truncate(6);
                }
                for (stat, count) in counts.as_ref().ok().and_then(Value::as_object).into_iter().flatten() {
                    *asked.lock().unwrap().entry(stat.clone()).or_default() += count.as_u64().unwrap_or_default();
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    if rows.len() != stages.len() {
        return Err(Error::Other(format!("only {} of {} builds were checked; an engine did not start", rows.len(), stages.len())));
    }
    if let Some(path) = &o.out {
        let lines: String = rows
            .iter()
            .flat_map(|r| r.diffs.iter().map(move |(at, pob, native, real)| format!("{}\n", json!({ "id": r.id, "path": at, "pob": pob, "native": native, "real": real }))))
            .collect();
        std::fs::write(path, lines).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    }
    if let Some(path) = &o.left {
        let lines: String = rows.iter().flat_map(|r| &r.left).map(|part| format!("{part}\n")).collect();
        std::fs::write(path, lines).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    }
    let mut paths = std::collections::BTreeMap::<&str, (usize, Vec<Value>)>::new();
    for row in &rows {
        for (at, pob, native, _) in &row.diffs {
            let e = paths.entry(at.as_str()).or_default();
            e.0 += 1;
            if e.1.len() < 3 {
                e.1.push(json!({ "id": row.id, "pob": pob, "native": native }));
            }
        }
    }
    let mut paths: Vec<_> = paths.into_iter().collect();
    paths.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).map(|ms| (ms * 100.0).round() / 100.0)
    };
    let errors: Vec<Value> = rows.iter().filter_map(|r| r.error.as_ref().map(|e| json!({ "id": r.id, "error": e }))).collect();
    let matching = rows.iter().filter(|r| r.error.is_none() && r.diffs.is_empty()).count();
    let mut coverage = Coverage::new();
    for (kind, [native, all]) in rows.iter().flat_map(|r| &r.coverage) {
        let total = coverage.entry(kind).or_default();
        total[0] += native;
        total[1] += all;
    }
    Ok(json!({
        "method": o.method,
        "builds": rows.len(),
        "matching": matching,
        "passed": matching == rows.len(),
        "nativeValues": coverage.values().map(|[native, _]| native).sum::<usize>(),
        "coverage": coverage.iter().map(|(kind, [native, all])| ((*kind).to_string(), json!(format!("{native} of {all}")))).collect::<serde_json::Map<_, _>>(),
        "medianMs": { "pob": median(rows.iter().map(|r| r.pob_ms).collect()), "withNative": median(rows.iter().map(|r| r.both_ms).collect()) },
        "seconds": started.elapsed().as_secs_f64().round(),
        "askedOfPob": asked.into_inner().unwrap(),
        "answeredOtherwiseThanPob": audited.into_inner().unwrap().into_iter().map(|(rule, (count, samples))| (rule, json!({ "count": count, "samples": samples }))).collect::<serde_json::Map<_, _>>(),
        "differingPaths": paths.len(),
        "differencesNativeHasRight": rows.iter().map(|r| r.settled).sum::<usize>(),
        "answersNotSettled": rows.iter().map(|r| r.unsettled).sum::<usize>(),
        "itemsThatDoNotFit": rows.iter().map(|r| r.unfit).sum::<usize>(),
        "paths": paths.iter().take(40).map(|(at, (n, samples))| json!({ "path": at, "builds": n, "samples": samples })).collect::<Vec<_>>(),
        "errorCount": errors.len(),
        "errors": errors.iter().take(10).collect::<Vec<_>>(),
    }))
}

struct SwapCheckOpts {
    index: PathBuf,
    items: String,
    tolerance: f64,
    jobs: usize,
    limit: Option<usize>,
    ids: Vec<String>,
    slots: Vec<String>,
    full: bool,
    out: Option<PathBuf>,
}

fn lua_string(text: &str) -> String {
    let escaped: String = text.bytes().map(|b| format!("\\{b:03}")).collect();
    format!("\"{escaped}\"")
}

/// Which of PoB's two answers the native number equals.
fn swap_class(preview: f64, real: f64, native: f64, tolerance: f64) -> Option<&'static str> {
    let same = |a: f64, b: f64| (a - b).abs() <= (tolerance * a.abs().max(b.abs())).max(0.01);
    match (same(preview, native), same(real, native), same(preview, real)) {
        (true, true, _) => None,
        (false, true, _) => Some("previewWrong"),
        (true, false, _) => Some("realDiffers"),
        (false, false, true) => Some("nativeWrong"),
        (false, false, false) => Some("allDiffer"),
    }
}

/// The changes of one build, and how many times PoB had to load it again to undo one.
fn swap_check_build(
    engine: &pob_engine::EngineHandle,
    native: &pob_engine::hybrid::Hybrid,
    o: &SwapCheckOpts,
    (stage, all, corpus_dir): (&Value, &[Value], &std::path::Path),
) -> Result<(Vec<Value>, usize), pob_engine::Error> {
    load_stage(engine, stage, corpus_dir)?;
    let ask = |method: &str, params: &Value| engine.call(method, params.clone()).map(|r| r.result);
    let wanted = |slot: &str| o.slots.is_empty() || o.slots.iter().any(|s| slot.starts_with(s.as_str()));
    let own = stage_items(stage, corpus_dir).unwrap_or_default();
    let swaps: Vec<Value> = if o.items == "remove" {
        own.into_iter().filter(|(slot, _)| wanted(slot)).map(|(slot, _)| json!({ "slot": slot })).collect()
    } else {
        let items = if o.items == "worn" { own } else { next_items(stage, all, corpus_dir) };
        items.into_iter().filter(|(slot, _)| wanted(slot)).map(|(slot, raw)| json!({ "slot": slot, "raw": raw })).collect()
    };
    let params = json!({ "swaps": swaps });
    let preview = ask("item_outputs", &params)?;
    let answer = native.call_strict("item_outputs", &params, ask)?;
    let own = native.call_strict("item_stat_names", &Value::Null, ask)?;
    let has = |actor: &str, stat: &str| own[actor].as_array().is_some_and(|names| names.iter().any(|name| name == stat));
    let names = preview["base"]["player"].as_object().map(|stats| stats.keys().map(|k| lua_string(k)).collect::<Vec<_>>().join(",")).unwrap_or_default();
    let real_change = |change: &str| engine.eval(&format!("return (function(...)\n{}\nend)({{{names}}}{change})", include_str!("swap_check.lua")));
    let untouched = real_change("")?["before"].clone();
    let number = |stats: &Value, actor: &str, stat: &str| stats[actor][stat].as_f64().unwrap_or_default();
    let stats: Vec<(&str, &String)> = ["player", "minion"].into_iter().flat_map(|actor| preview["base"]["player"].as_object().into_iter().flat_map(move |m| m.keys().map(move |k| (actor, k)))).collect();
    let same_state = |state: &Value| {
        ["skill", "nodes", "groups", "level"].iter().all(|key| state[*key] == untouched[*key])
            && stats.iter().all(|&(actor, stat)| (number(state, actor, stat) - number(&untouched, actor, stat)).abs() <= 1e-9 * number(&untouched, actor, stat).abs().max(1.0))
    };
    let base_wrong: std::collections::BTreeSet<_> = stats
        .iter()
        .filter(|&&(actor, stat)| {
            let (preview, real) = (number(&preview["base"], actor, stat), number(&untouched, actor, stat));
            swap_class(preview, real, number(&answer["base"], actor, stat), o.tolerance).is_some()
        })
        .copied()
        .collect();
    let (mut rows, mut reloads) = (Vec::new(), 0);
    let lists = [&preview, &answer].map(|a| a["outputs"].as_array().cloned().unwrap_or_default());
    for (before, after) in lists[0].iter().zip(&lists[1]) {
        let slot = before["slot"].as_str().unwrap_or_default();
        let raw = before["raw"].as_str().map_or("nil".into(), lua_string);
        let got = real_change(&format!(",{},{raw}", lua_string(slot)))?;
        let exact = same_state(&got["restored"]);
        if !exact {
            reloads += 1;
            load_stage(engine, stage, corpus_dir)?;
            if !same_state(&real_change("")?["before"]) {
                return Err(pob_engine::Error::Other(format!("{slot}: PoB does not give the same numbers after a reload")));
            }
        }
        let real = &got["real"];
        let mut row = json!({
            "id": stage["id"], "slot": slot, "item": before["raw"], "moved": real["moved"], "filled": real["filled"], "side": real["side"], "native": after["native"] == true, "exactUndo": exact, "error": got["error"],
            "skill": [untouched["skill"], real["skill"]], "nodes": [untouched["nodes"], real["nodes"]], "groups": [untouched["groups"], real["groups"]],
        });
        let mut diffs = serde_json::Map::new();
        for &(actor, stat) in stats.iter().filter(|key| !base_wrong.contains(*key)) {
            // PoB leaves out a stat the skill does not have, and the native numbers follow the preview there.
            if before["stats"][actor][stat].is_null() && real[actor][stat].is_null() {
                continue;
            }
            let [preview, real, native] = [&before["stats"], real, &after["stats"]].map(|from| number(from, actor, stat));
            if let Some(class) = swap_class(preview, real, native, o.tolerance).map(|class| if has(actor, stat) { class } else { "notNative" }) {
                let name = if actor == "player" { stat.clone() } else { format!("minion.{stat}") };
                diffs.insert(name, json!({ "class": class, "preview": preview, "real": real, "native": native }));
            }
        }
        row["stats"] = Value::Object(diffs);
        rows.push(row);
    }
    Ok((rows, reloads))
}

/// The worst class of a change's stats; a change PoB cannot settle comes first.
fn swap_kind(row: &Value) -> &'static str {
    let has = |class: &str| row["stats"].as_object().is_some_and(|stats| stats.values().any(|s| s["class"] == class));
    if !row["error"].is_null() {
        "realFailed"
    } else if row["native"] != true {
        "leftToPob"
    } else if row["skill"][0] != row["skill"][1] {
        "mainSkillChanged"
    } else if row["filled"] == true {
        // The app switches a flask on when it fills an empty slot; PoB and its preview leave it off.
        "emptyFlaskSlot"
    } else {
        let worst = ["nativeWrong", "allDiffer", "realDiffers", "previewWrong"].into_iter().find(|class| has(class)).unwrap_or("match");
        match (worst, row["side"].as_str()) {
            ("realDiffers", Some("otherWeaponSet")) => "realMovesSkillSet",
            ("realDiffers", Some("otherHandEmptied")) => "realEmptiesOtherHand",
            _ => worst,
        }
    }
}

fn swap_check_cmd(cfg: EngineConfig, o: SwapCheckOpts) -> Result<Value, pob_engine::Error> {
    use pob_engine::hybrid::Hybrid;
    use pob_engine::{EngineHandle, Error, Game};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let index = read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = corpus_selection(&index, None);
    stages.retain(|s| {
        let id = s["id"].as_str().unwrap_or_default();
        if o.ids.is_empty() { o.full || s["core"] == true } else { o.ids.iter().any(|want| id.starts_with(want.as_str())) }
    });
    stages.truncate(o.limit.unwrap_or(usize::MAX));
    let all = index["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            let _ = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(s, || {
                let engine = EngineHandle::spawn(cfg.clone());
                if engine.wait_ready().is_err() {
                    return;
                }
                let is_poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let native = Hybrid::start(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root);
                if !native.wait_ready() {
                    return;
                }
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = stage["id"].as_str().unwrap_or_default().to_string();
                    let result = swap_check_build(&engine, &native, &o, (stage, all, &corpus_dir)).map_err(|e| e.to_string());
                    let mut done = done.lock().unwrap();
                    done.push((id, result));
                    if done.len().is_multiple_of(20) {
                        eprintln!("{} of {} builds in {:.0} s", done.len(), stages.len(), started.elapsed().as_secs_f64());
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by(|a, b| a.0.cmp(&b.0));
    if done.len() != stages.len() {
        return Err(Error::Other(format!("only {} of {} builds were checked; an engine did not start", done.len(), stages.len())));
    }
    let (mut kinds, mut stats) = (BTreeMap::<&str, (usize, BTreeSet<&str>)>::new(), BTreeMap::<&str, usize>::new());
    let (mut lines, mut errors) = (String::new(), Vec::new());
    let (mut changes, mut reloads, mut clean) = (0, 0, 0);
    for (id, result) in &done {
        let (rows, reloaded) = match result {
            Ok(result) => result,
            Err(e) => {
                errors.push(json!({ "id": id, "error": e }));
                continue;
            }
        };
        reloads += reloaded;
        changes += rows.len();
        clean += usize::from(rows.iter().all(|row| matches!(swap_kind(row), "match" | "previewWrong")));
        for row in rows {
            let kind = swap_kind(row);
            let entry = kinds.entry(kind).or_default();
            entry.0 += 1;
            entry.1.insert(id);
            for class in row["stats"].as_object().into_iter().flat_map(|s| s.values()).filter_map(|s| s["class"].as_str()) {
                *stats.entry(class).or_default() += 1;
            }
            if kind != "match" {
                let mut row = row.clone();
                row["kind"] = json!(kind);
                lines.push_str(&format!("{row}\n"));
            }
        }
    }
    if let Some(path) = &o.out {
        std::fs::write(path, lines).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    }
    Ok(json!({
        "builds": done.len(),
        "buildsWithoutNativeMistakes": clean,
        "changes": changes,
        "kinds": kinds.iter().map(|(kind, (n, builds))| (kind.to_string(), json!({ "changes": n, "builds": builds.len() }))).collect::<serde_json::Map<_, _>>(),
        "stats": stats,
        "reloads": reloads,
        "seconds": started.elapsed().as_secs_f64().round(),
        "errorCount": errors.len(),
        "errors": errors.iter().take(10).collect::<Vec<_>>(),
    }))
}

struct PowerCheckOpts {
    index: PathBuf,
    nodes: usize,
    depth: Option<f64>,
    jobs: usize,
    limit: Option<usize>,
    ids: Vec<String>,
    full: bool,
    out: Option<PathBuf>,
}

/// Differences in one build as (stat, node id, "single" or "path", PoB, native), with the stats whose base value already differs.
type PowerDiffs = (std::collections::BTreeSet<String>, Vec<(String, u64, &'static str, f64, f64)>, usize);

fn power_check_build(engine: &pob_engine::EngineHandle, native: &pob_engine::hybrid::Hybrid, o: &PowerCheckOpts) -> Result<PowerDiffs, pob_engine::Error> {
    let ask = |method: &str, params: &Value| engine.call(method, params.clone()).map(|r| r.result);
    let part = ask("tree_power_partition", &json!({ "stat": "Life", "maxDepth": o.depth, "native": true }))?;
    let all = part["ids"].as_array().map_or(0, Vec::len);
    let step = (all as f64 / o.nodes.max(1) as f64).max(1.0);
    let picked: Vec<usize> = (0..).map(|n| (f64::from(n) * step) as usize).take_while(|&at| at < all).take(o.nodes).collect();
    let take = |field: &str| picked.iter().map(|&at| part[field][at].clone()).collect::<Vec<Value>>();
    let (ids, dists, paths) = (take("ids"), take("dists"), take("paths"));
    let lua_list = |list: &[Value]| list.iter().map(|v| v.as_f64().unwrap_or_default().to_string()).collect::<Vec<_>>().join(",");
    let lua_paths = paths.iter().map(|p| format!("{{{}}}", lua_list(p.as_array().map_or(&[][..], Vec::as_slice)))).collect::<Vec<_>>().join(",");
    let pob = engine.eval(&format!("return (function(...)\n{}\nend)({{{}}}, {{{lua_paths}}}, {{{}}})", include_str!("power_check.lua"), lua_list(&ids), lua_list(&dists)))?;

    let mut wrong_base = std::collections::BTreeSet::new();
    let mut diffs = Vec::new();
    let mut compared = 0;
    let base = pob["base"].as_object().cloned().unwrap_or_default();
    let names: Vec<&String> = base.keys().filter(|name| pob_engine::hybrid::scores_stat(Some(name), native.game())).collect();
    let own = native.call_strict("power_stat_values", &json!({ "stats": names }), ask)?;
    let differs = |a: f64, b: f64, base: f64| (a - b).abs() > (0.01 * a.abs()).max(1e-4 * base.abs()).max(1e-3);
    for name in &names {
        // PoB's own sign for "less is better" stats is not in these values, and none of those is native.
        let (a, b) = (base[*name].as_f64().unwrap_or_default(), own["values"][*name].as_f64().unwrap_or_default());
        if (a - b).abs() > (1e-3 * a.abs()).max(0.011) {
            wrong_base.insert((*name).clone());
        }
    }
    let mut compare = |stat: &str, base: f64, answer: &Value, single: &str, whole: Option<&str>| {
        for ((row, node), path) in pob["rows"].as_array().into_iter().flatten().zip(answer["nodes"].as_array().into_iter().flatten()).zip(&paths) {
            let id = node["id"].as_f64().unwrap_or_default() as u64;
            let mut check = |kind: &'static str, a: f64, field: &str| {
                let Some(b) = node[field].as_f64() else { return };
                compared += 1;
                if differs(a, b, base) {
                    diffs.push((stat.to_string(), id, kind, a, b));
                }
            };
            let key = |stat: &str, kind: &str| row[kind][stat].as_f64().map(|v| if matches!(stat, "offence" | "defence") { v } else { v - base });
            if let Some(a) = key(stat, "single") {
                check("single", a, single);
            }
            if let (Some(a), Some(field), true) = (key(stat, "path"), whole, path.as_array().is_some_and(|p| p.len() > 1)) {
                check("path", a, field);
            }
        }
    };
    let ask_native = |stat: Value| native.call_strict("score_nodes", &json!({ "ids": ids, "dists": dists, "paths": paths, "stat": stat }), ask);
    for name in names {
        compare(name, base[name].as_f64().unwrap_or_default(), &ask_native(json!(name))?, "s", Some("p"));
    }
    let both = ask_native(Value::Null)?;
    compare("offence", 0.0, &both, "o", None);
    compare("defence", 0.0, &both, "d", None);
    Ok((wrong_base, diffs, compared))
}

fn power_check_cmd(cfg: EngineConfig, o: PowerCheckOpts) -> Result<Value, pob_engine::Error> {
    use pob_engine::hybrid::Hybrid;
    use pob_engine::{EngineHandle, Error, Game};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let index = read_json(&o.index)?;
    let index_path = std::path::absolute(&o.index).map_err(|e| Error::Other(format!("{}: {e}", o.index.display())))?;
    let corpus_dir = index_path.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = corpus_selection(&index, None);
    stages.retain(|s| {
        let id = s["id"].as_str().unwrap_or_default();
        if o.ids.is_empty() { o.full || s["core"] == true } else { o.ids.iter().any(|want| id.starts_with(want.as_str())) }
    });
    if let Some(limit) = o.limit.filter(|&limit| limit > 0 && limit < stages.len()) {
        let step = stages.len() / limit;
        stages = stages.into_iter().step_by(step).take(limit).collect();
    }
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let rows = Mutex::new(Vec::<(String, Result<PowerDiffs, String>)>::new());
    std::thread::scope(|s| {
        for _ in 0..o.jobs.clamp(1, 16).min(stages.len().max(1)) {
            let _ = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(s, || {
                let engine = EngineHandle::spawn(cfg.clone());
                if engine.wait_ready().is_err() {
                    return;
                }
                let is_poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                let native = Hybrid::start(if is_poe2 { Game::Poe2 } else { Game::Poe1 }, &cfg.pob_root);
                if !native.wait_ready() {
                    return;
                }
                while let Some(stage) = stages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = stage["id"].as_str().unwrap_or_default().to_string();
                    let row = load_stage(&engine, stage, &corpus_dir).and_then(|_| power_check_build(&engine, &native, &o)).map_err(|e| e.to_string());
                    let mut rows = rows.lock().unwrap();
                    rows.push((id, row));
                    if rows.len().is_multiple_of(20) {
                        eprintln!("{} of {} builds in {:.0} s", rows.len(), stages.len(), started.elapsed().as_secs_f64());
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    #[derive(Default)]
    struct PerStat {
        wrong_base: usize,
        builds: std::collections::BTreeSet<String>,
        nodes: usize,
        nodes_with_right_base: usize,
    }
    let mut stats = std::collections::BTreeMap::<String, PerStat>::new();
    let mut lines = String::new();
    let (mut compared, mut matching) = (0, 0);
    let mut errors = Vec::new();
    for (id, row) in &rows {
        match row {
            Err(e) => errors.push(json!({ "id": id, "error": e })),
            Ok((wrong_base, diffs, n)) => {
                compared += n;
                matching += usize::from(diffs.is_empty());
                wrong_base.iter().for_each(|stat| stats.entry(stat.clone()).or_default().wrong_base += 1);
                for (stat, node, kind, pob, native) in diffs {
                    let e = stats.entry(stat.clone()).or_default();
                    e.nodes += 1;
                    e.nodes_with_right_base += usize::from(!wrong_base.contains(stat));
                    e.builds.insert(id.clone());
                    lines.push_str(&format!("{}\n", json!({ "id": id, "stat": stat, "node": node, "kind": kind, "pob": pob, "native": native, "wrongBase": wrong_base.contains(stat) })));
                }
            }
        }
    }
    if let Some(path) = &o.out {
        std::fs::write(path, lines).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    }
    let mut stats: Vec<_> = stats.into_iter().collect();
    stats.sort_by_key(|(_, s)| std::cmp::Reverse(s.nodes));
    Ok(json!({
        "builds": rows.len(),
        "matching": matching,
        "scoresCompared": compared,
        "seconds": started.elapsed().as_secs_f64().round(),
        "stats": stats.iter().map(|(name, s)| json!({
            "stat": name,
            "buildsWithWrongBase": s.wrong_base,
            "buildsDiffering": s.builds.len(),
            "scoresDiffering": s.nodes,
            "scoresDifferingOnRightBase": s.nodes_with_right_base,
            "samples": s.builds.iter().take(5).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "errorCount": errors.len(),
        "errors": errors.iter().take(10).collect::<Vec<_>>(),
    }))
}

/// Every stat that moved by more than `tolerance` (relative, floored at 1) between two golden runs.
fn golden_diff(base: &Value, new: &Value, tolerance: f64, units: &std::collections::HashMap<String, String>) -> Value {
    let empty = serde_json::Map::new();
    let a = base["builds"].as_object().unwrap_or(&empty);
    let b = new["builds"].as_object().unwrap_or(&empty);
    let mut per_stat: std::collections::BTreeMap<String, (usize, f64)> = std::collections::BTreeMap::new();
    let mut rows: Vec<(f64, Value)> = Vec::new();
    let mut changed_builds = 0;
    let mut changed_by_unit: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let mut skill_changes = Vec::new();
    for (id, before) in a {
        let Some(after) = b.get(id) else { continue };
        let (Some(sa), Some(sb)) = (before["stats"].as_object(), after["stats"].as_object()) else { continue };
        if before["skill"] != after["skill"] {
            skill_changes.push(json!({ "id": id, "before": before["skill"], "after": after["skill"] }));
        }
        let keys: std::collections::BTreeSet<&String> = sa.keys().chain(sb.keys()).collect();
        let mut any = false;
        for k in keys {
            let (x, y) = (sa.get(k).and_then(Value::as_f64), sb.get(k).and_then(Value::as_f64));
            let change = match (x, y) {
                (Some(x), Some(y)) if (x - y).abs() <= tolerance * x.abs().max(y.abs()).max(1.0) => continue,
                (Some(x), Some(y)) => (y - x).abs() / x.abs().max(1e-9),
                _ => f64::INFINITY,
            };
            any = true;
            let e = per_stat.entry(k.clone()).or_insert((0, 0.0));
            e.0 += 1;
            e.1 = e.1.max(change);
            rows.push((change, json!({ "id": id, "unit": units.get(id), "ascendancy": after["ascendancy"], "skill": after["skill"], "stat": k, "before": x, "after": y })));
        }
        if any {
            changed_builds += 1;
            if let Some(unit) = units.get(id) {
                *changed_by_unit.entry(unit.as_str()).or_default() += 1;
            }
        }
    }
    rows.sort_by(|p, q| q.0.total_cmp(&p.0));
    let percent = |c: f64| if c.is_finite() { json!((c * 1000.0).round() / 10.0) } else { Value::Null };
    json!({
        "compared": a.keys().filter(|id| b.contains_key(*id)).count(),
        "changedBuilds": changed_builds,
        "changedByUnit": changed_by_unit,
        "changedValues": rows.len(),
        "perStat": per_stat.into_iter().map(|(k, (n, max))| (k, json!({ "builds": n, "maxChangePercent": percent(max) }))).collect::<serde_json::Map<_, _>>(),
        "largest": rows.iter().take(25).map(|(c, r)| { let mut r = r.clone(); r["changePercent"] = percent(*c); r }).collect::<Vec<_>>(),
        "mainSkillChanged": skill_changes,
        "missing": a.keys().filter(|id| !b.contains_key(*id)).collect::<Vec<_>>(),
        "added": b.keys().filter(|id| !a.contains_key(*id)).collect::<Vec<_>>(),
        "errors": b.iter().filter_map(|(id, v)| v.get("error").map(|e| json!({ "id": id, "error": e }))).collect::<Vec<_>>(),
    })
}

fn jewels_cmd(cfg: EngineConfig, file: PathBuf, aim: Option<String>, pool_size: usize, no_sequential: bool) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, EnginePool};
    let engine = EngineHandle::spawn(cfg.clone());
    let pool = EnginePool::new(cfg, pool_size);
    pool.warm();
    engine.wait_ready()?;
    engine.call("load_build_file", json!({ "path": file.to_string_lossy() }))?;
    let params = json!({ "preset": aim });
    let mut seq = Value::Null;
    let mut seq_ms = 0.0;
    if !no_sequential {
        let t = Instant::now();
        seq = engine.call("suggest_unique_jewels", params.clone())?.result;
        seq_ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("one engine: {seq_ms:.0} ms, {} evaluations", seq.get("evaluations").and_then(Value::as_u64).unwrap_or(0));
    }
    let t = Instant::now();
    let par = pob_engine::pool::jewel_scan(&engine, &pool, params.clone())?;
    let cold_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let par = if no_sequential { par } else { pob_engine::pool::jewel_scan(&engine, &pool, params)? };
    let warm_ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("pool x{}: {cold_ms:.0} ms cold (with sync), {warm_ms:.0} ms warm", pool.status().ready);
    let rows = |v: &Value| {
        v.get("suggestions")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|r| json!([r.get("name"), r.get("socket"), r.get("variants"), r.get("score")]))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let seq_rows = rows(&seq);
    let par_rows = rows(&par);
    let mismatches = if no_sequential {
        Value::Null
    } else {
        json!(seq_rows.iter().zip(par_rows.iter()).filter(|(a, b)| a != b).count() + seq_rows.len().abs_diff(par_rows.len()))
    };
    Ok(json!({
        "sequential_ms": if no_sequential { Value::Null } else { json!(seq_ms) },
        "pool_cold_ms": cold_ms,
        "pool_warm_ms": if no_sequential { Value::Null } else { json!(warm_ms) },
        "workers": pool.status().ready,
        "evaluations": par.get("evaluations").cloned().unwrap_or(Value::Null),
        "mismatches": mismatches,
        "mismatch_samples": if no_sequential { Vec::new() } else { seq_rows.iter().zip(par_rows.iter()).enumerate().filter(|(_, (a, b))| a != b).take(8).map(|(i, (a, b))| json!({ "row": i, "sequential": a, "pool": b })).collect::<Vec<_>>() },
        "rows": json!([seq_rows.len(), par_rows.len()]),
        "summary": par.get("summary").cloned().unwrap_or(Value::Null),
        "top": par_rows.iter().take(8).collect::<Vec<_>>(),
        "notScored": par.get("notScored").and_then(Value::as_array).map(|a| a.iter().map(|r| r.get("name").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()).unwrap_or_default(),
    }))
}

fn gems_cmd(cfg: EngineConfig, file: PathBuf, group: u32, pool_size: usize) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, EnginePool};
    let engine = EngineHandle::spawn(cfg.clone());
    let pool = EnginePool::new(cfg, pool_size);
    pool.warm();
    engine.wait_ready()?;
    engine.call("load_build_file", json!({ "path": file.to_string_lossy() }))?;
    // sequential: a cold DPS-sorted search scores every candidate in this engine
    let t = Instant::now();
    let seq = engine
        .call("gem_search", json!({ "groupIndex": group, "query": "", "sortByDps": true, "limit": 400 }))?
        .result;
    let seq_ms = t.elapsed().as_secs_f64() * 1000.0;
    // invalidate the cache by touching the build, then fill it from the pool:
    // once cold (includes the worker sync) and once with workers pre-synced,
    // which is the app's steady state
    engine.call("set_level", json!({ "level": 32 }))?;
    let t = Instant::now();
    let _ = pob_engine::pool::gem_dps_fill(&engine, &pool, group)?;
    let fill_cold_ms = t.elapsed().as_secs_f64() * 1000.0;
    engine.call("set_level", json!({ "level": 33 }))?;
    pob_engine::pool::sync_from(&engine, &pool)?;
    let t = Instant::now();
    let fill = pob_engine::pool::gem_dps_fill(&engine, &pool, group)?;
    let fill_ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("pool fill cold (with sync): {fill_cold_ms:.0} ms; pre-synced: {fill_ms:.0} ms");
    let t = Instant::now();
    let par = engine
        .call("gem_search", json!({ "groupIndex": group, "query": "", "sortByDps": true, "limit": 400 }))?
        .result;
    let search_ms = t.elapsed().as_secs_f64() * 1000.0;
    let top = |v: &Value| {
        v.get("gems")
            .and_then(|g| g.as_array())
            .map(|g| g.iter().take(5).map(|r| json!([r.get("name"), r.get("dps")])).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    Ok(json!({
        "sequential_ms": seq_ms,
        "pool_fill_ms": fill_ms,
        "search_after_fill_ms": search_ms,
        "speedup": seq_ms / (fill_ms + search_ms).max(0.001),
        "scored": fill.get("count").cloned().unwrap_or(Value::Null),
        "workers": pool.status().ready,
        "top_sequential": top(&seq),
        "top_pool": top(&par),
    }))
}

/// Per-node power from PoB's sequential builder against the pool's: the count
/// of nodes whose scores differ and a few examples.
fn compare_power(sequential: &Value, parallel: &Value, tolerance: f64) -> (usize, Vec<Value>) {
    let mut mismatches = 0;
    let mut samples = Vec::new();
    let (Some(a), Some(b)) = (
        sequential.get("nodes").and_then(|n| n.as_object()),
        parallel.get("nodes").and_then(|n| n.as_object()),
    ) else {
        return (0, samples);
    };
    let unscored = |v: &Value| ["s", "o", "d", "p"].iter().all(|k| v.get(*k).and_then(|x| x.as_f64()).is_none());
    for (id, va) in a {
        match b.get(id) {
            None if unscored(va) => {}
            Some(vb) => {
                for k in ["s", "o", "d", "p"] {
                    let x = va.get(k).and_then(|v| v.as_f64());
                    let y = vb.get(k).and_then(|v| v.as_f64());
                    let differs = match (x, y) {
                        (Some(x), Some(y)) => (x - y).abs() > (tolerance * x.abs()).max(if tolerance > 0.0 { 1e-3 } else { 1e-6 }),
                        (None, None) => false,
                        _ => true,
                    };
                    if differs {
                        mismatches += 1;
                        if samples.len() < 8 {
                            samples.push(json!({ "id": id, "key": k, "seq": va, "pool": vb }));
                        }
                        break;
                    }
                }
            }
            None => {
                mismatches += 1;
                if samples.len() < 8 {
                    samples.push(json!({ "id": id, "seq": va, "pool": Value::Null }));
                }
            }
        }
    }
    for (id, vb) in b {
        if !a.contains_key(id) && !unscored(vb) {
            mismatches += 1;
            if samples.len() < 8 {
                samples.push(json!({ "id": id, "seq": Value::Null, "pool": vb }));
            }
        }
    }
    (mismatches, samples)
}

fn power_cmd(cfg: EngineConfig, file: PathBuf, stat: Option<String>, depth: Option<f64>, pool_size: usize, no_sequential: bool, rounds: u32) -> Result<Value, pob_engine::Error> {
    use pob_engine::{EngineHandle, EnginePool};
    let t0 = Instant::now();
    let engine = EngineHandle::spawn(cfg.clone());
    let pob_root = cfg.pob_root.clone();
    let pool = EnginePool::new(cfg, pool_size);
    pool.warm();
    engine.wait_ready()?;
    eprintln!("main engine ready in {} ms", t0.elapsed().as_millis());
    engine.call("load_build_file", json!({ "path": file.to_string_lossy() }))?;

    let mut sequential = Value::Null;
    let mut seq_ms = 0.0;
    if !no_sequential {
        let t = Instant::now();
        sequential = engine.call("tree_power", json!({ "stat": stat, "maxDepth": depth }))?.result;
        seq_ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("sequential PowerBuilder: {seq_ms:.0} ms");
    }

    let t = Instant::now();
    let parallel = pob_engine::pool::power_scan(&engine, &pool, stat.as_deref(), depth)?;
    let par_ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("pool x{}: {par_ms:.0} ms (first run includes sync)", pool.status().ready);
    let t = Instant::now();
    let partial_ms = Mutex::new(None::<f64>);
    let _ = pob_engine::pool::power_scan_with(&engine, &pool, stat.as_deref(), depth, &|_, _| {}, &|_| {
        *partial_ms.lock().unwrap() = Some(t.elapsed().as_secs_f64() * 1000.0);
    })?;
    let par2_ms = t.elapsed().as_secs_f64() * 1000.0;
    let partial_ms = partial_ms.into_inner().unwrap();
    eprintln!("pool x{}: {par2_ms:.0} ms (warm), node scores after {:.0} ms", pool.status().ready, partial_ms.unwrap_or(par2_ms));

    let count = |v: &Value| v.get("nodes").and_then(|n| n.as_object()).map(|m| m.len()).unwrap_or(0);
    let (mut mismatches, mut samples) = compare_power(&sequential, &parallel, 0.0);

    let is_poe2 = engine.call("build_rev", Value::Null)?.result["game"] == "poe2";
    let native = pob_engine::hybrid::Hybrid::start(if is_poe2 { pob_engine::Game::Poe2 } else { pob_engine::Game::Poe1 }, &pob_root);
    native.wait_ready();
    let t = Instant::now();
    let own = pob_engine::pool::native_power_scan(&engine, &pool, &native, stat.as_deref(), depth);
    let native_ms = t.elapsed().as_secs_f64() * 1000.0;
    let native_report = match &own {
        Ok(Some(own)) => {
            let reference = if no_sequential { &parallel } else { &sequential };
            let (differing, samples) = compare_power(reference, own, 0.01);
            json!({ "ms": native_ms, "nodes_off_by_1_percent": differing, "samples": samples })
        }
        Ok(None) => json!({ "unsupported": stat }),
        Err(e) => json!({ "error": e.to_string() }),
    };
    eprintln!("native engine: {native_ms:.0} ms");

    // Each round allocates the best node and rescans, which takes the tree-swap
    // sync path; the sequential builder checks it every round unless skipped.
    let heap = "collectgarbage('collect'); return math.floor(collectgarbage('count') / 1024)";
    for round in 1..=rounds {
        let best = engine
            .call("tree_power_result", Value::Null)?
            .result
            .get("report")
            .and_then(|r| r.as_array())
            .and_then(|list| list.iter().find(|r| r.get("allocated") != Some(&Value::Bool(true))))
            .and_then(|r| r.get("id").cloned());
        if let Some(id) = best {
            engine.call("alloc_node", json!({ "id": id }))?;
        }
        let t = Instant::now();
        let scanned = pob_engine::pool::power_scan(&engine, &pool, stat.as_deref(), depth)?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut check = String::new();
        if !no_sequential {
            let seq = engine.call("tree_power", json!({ "stat": stat, "maxDepth": depth }))?.result;
            let (m, s) = compare_power(&seq, &scanned, 0.0);
            mismatches += m;
            if samples.len() < 8 {
                samples.extend(s);
            }
            check = format!("; mismatches {m}");
        }
        let heaps: Vec<String> = pool.eval_all(heap)?.iter().map(|v| v.to_string()).collect();
        let main_mb = engine.eval(heap)?;
        eprintln!("round {round}: scan {ms:.0} ms{check}; main heap {main_mb} MB; worker heaps MB [{}]", heaps.join(" "));
    }
    Ok(json!({
        "nodes": count(&parallel),
        "sequential_ms": if no_sequential { Value::Null } else { json!(seq_ms) },
        "pool_first_ms": par_ms,
        "pool_warm_ms": par2_ms,
        "pool_partial_ms": partial_ms,
        "speedup_warm": if no_sequential || par2_ms == 0.0 { Value::Null } else { json!(seq_ms / par2_ms) },
        "native": native_report,
        "workers": pool.status().ready,
        "mismatches": if no_sequential { Value::Null } else { json!(mismatches) },
        "mismatch_samples": samples,
        "max": parallel.get("max").cloned().unwrap_or(Value::Null),
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    }))
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    let user_dir = cli
        .user_dir
        .unwrap_or_else(|| std::env::temp_dir().join("pob-redux-cli"));

    let pooled: Option<Result<Value, pob_engine::Error>> = match &cli.cmd {
        Cmd::Power { file, stat, depth, pool, no_sequential, rounds } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(power_cmd(cfg, file.clone(), stat.clone(), *depth, *pool, *no_sequential, *rounds))
        }
        Cmd::Gems { file, group, pool } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(gems_cmd(cfg, file.clone(), *group, *pool))
        }
        Cmd::Jewels { file, aim, pool, no_sequential } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(jewels_cmd(cfg, file.clone(), aim.clone(), *pool, *no_sequential))
        }
        Cmd::Plan { file, stat, budget, pool } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(plan_cmd(cfg, file.clone(), stat.clone(), *budget, *pool))
        }
        Cmd::Corpus { index, out, budget, stats, pool, per_ascendancy, limit, no_gear, no_tree } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = CorpusOpts {
                index: index.clone(),
                out: out.clone(),
                budget: *budget,
                stats: stats.clone(),
                pool: *pool,
                per_ascendancy: *per_ascendancy,
                limit: *limit,
                no_gear: *no_gear,
                no_tree: *no_tree,
            };
            Some(corpus_cmd(cfg, opts))
        }
        Cmd::Golden { index, out, baseline, tolerance, all, jobs, core, lua, ids, .. } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = GoldenOpts { index: index.clone(), out: out.clone(), baseline: baseline.clone(), tolerance: *tolerance, all: *all, jobs: *jobs, core: *core, lua: lua.clone(), ids: ids.clone() };
            Some(golden_cmd(cfg, opts))
        }
        Cmd::PowerCheck { index, nodes, depth, jobs, limit, ids, full, out } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = PowerCheckOpts {
                index: index.clone(),
                nodes: *nodes,
                depth: *depth,
                jobs: *jobs,
                limit: *limit,
                ids: ids.clone(),
                full: *full,
                out: out.clone(),
            };
            Some(power_check_cmd(cfg, opts))
        }
        Cmd::SwapCheck { index, items, tolerance, jobs, limit, ids, slots, full, out } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = SwapCheckOpts {
                index: index.clone(),
                items: items.clone(),
                tolerance: *tolerance,
                jobs: *jobs,
                limit: *limit,
                ids: ids.clone(),
                slots: slots.clone(),
                full: *full,
                out: out.clone(),
            };
            Some(swap_check_cmd(cfg, opts))
        }
        Cmd::NativeCheck { index, method, params, tolerance, jobs, limit, ids, full, every_cell, out, left, items, real, shown, audit } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = NativeCheckOpts {
                index: index.clone(),
                method: method.clone(),
                params: params.as_deref().map_or(Value::Null, |p| serde_json::from_str(p).expect("params must be JSON")),
                tolerance: *tolerance,
                jobs: *jobs,
                limit: *limit,
                ids: ids.clone(),
                full: *full,
                every_cell: *every_cell,
                out: out.clone(),
                left: left.clone(),
                items: items.clone(),
                real: *real,
                shown: *shown,
                audit: *audit,
            };
            Some(native_check_cmd(cfg, opts))
        }
        Cmd::EditCheck { index, ids, limit, jobs, random, seed } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(edit_check::run(cfg, edit_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, random: *random, seed: *seed }))
        }
        Cmd::SaveCheck { index, ids, limit, jobs, full } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(save_check::run(cfg, save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full }))
        }
        Cmd::ImportCheck { index, ids, limit, jobs, full, seed, keep, data } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            Some(import_check::run(cfg, import_check::Opts { stages, seed: *seed, keep: keep.clone(), data: data.clone() }))
        }
        Cmd::TradeCheck { index, ids, limit, jobs, full, searches, data } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            Some(trade_check::run(cfg, trade_check::Opts { stages, searches: *searches, data: data.clone() }))
        }
        Cmd::PlannerCheck { index, ids, limit, jobs, full, files, keep, data } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            Some(planner_check::run(cfg, planner_check::Opts { stages, files: files.clone(), keep: keep.clone(), data: data.clone() }))
        }
        Cmd::SessionCheck { index, ids, limit, jobs, full, steps, seed, answers, sidebar, keep, data, only } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            Some(session_check::run(cfg, session_check::Opts { stages, steps: *steps, seed: *seed, answers: *answers, sidebar: *sidebar, only: only.clone(), keep: keep.clone(), data: data.clone() }))
        }
        Cmd::CompareCheck { index, data, ids, limit, jobs, full, pair, reads } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            Some(compare_check::run(cfg, compare_check::Opts { stages, data: data.clone(), pair: *pair, reads: *reads }))
        }
        Cmd::RouteCheck { index, ids, limit, jobs } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(route_check::run(cfg, index.clone(), ids.clone(), *limit, *jobs))
        }
        Cmd::ReadCheck { index, data, ids, methods, limit, every, full, jobs, keep } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = read_check::Opts { index: index.clone(), data: data.clone(), ids: ids.clone(), methods: methods.clone(), limit: *limit, every: *every, full: *full, jobs: *jobs, keep: keep.clone() };
            Some(read_check::run(cfg, opts))
        }
        Cmd::OptCheck { index, area, data, ids, limit, every, skip, full, jobs, params, keep, alone } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let stages = save_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, full: *full };
            let params = params.as_deref().map(serde_json::from_str).transpose().map_err(|e| pob_engine::Error::Other(format!("--params: {e}")));
            Some(params.and_then(|params| {
                let opts = opt_check::Opts { stages, area: area.clone(), data: data.clone(), params, every: *every, skip: *skip, keep: keep.clone(), alone: alone.clone() };
                opt_check::run(cfg, opts)
            }))
        }
        Cmd::ItemsCheck { index, ids, limit, jobs, edits, items, compared, changes, seed, lists, native, shown } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            let opts = items_check::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, jobs: *jobs, edits: *edits, items: *items, compared: *compared, changes: *changes, seed: *seed, lists: *lists, native: native.clone(), shown: *shown };
            Some(items_check::run(cfg, opts))
        }
        Cmd::EditTiming { index, ids, limit, rounds } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(edit_timing::run(cfg, edit_timing::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, rounds: *rounds }))
        }
        Cmd::ItemTiming { index, ids, limit, rounds, items } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(item_timing::run(cfg, item_timing::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, rounds: *rounds, items: *items }))
        }
        Cmd::TooltipTiming { index, ids, limit, rounds } => {
            let cfg = EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None };
            Some(tooltip_timing::run(cfg, tooltip_timing::Opts { index: index.clone(), ids: ids.clone(), limit: *limit, rounds: *rounds }))
        }
        Cmd::PanicCheck => {
            Some(panic_check::run(EngineConfig { pob_root: cli.pob_root.clone(), user_dir: user_dir.clone(), cache_dir: cli.cache_dir.clone(), data_dir: None }))
        }
        _ => None,
    };
    if let Some(out) = pooled {
        match out {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
                if matches!(cli.cmd, Cmd::Golden { check: true, .. }) && v["passed"] == false {
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(2);
            }
        }
        return;
    }

    let t0 = Instant::now();
    let engine = match Engine::boot(EngineConfig { pob_root: cli.pob_root, user_dir, cache_dir: cli.cache_dir, data_dir: None }) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("boot failed: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("booted in {} ms", t0.elapsed().as_millis());

    let out: Result<Value, pob_engine::Error> = match cli.cmd {
        Cmd::Methods => engine.method_names().map(|m| json!(m)),
        Cmd::Call { method, params } => {
            let params: Value = match params {
                Some(p) => serde_json::from_str(&p).expect("params must be JSON"),
                None => Value::Null,
            };
            let t = Instant::now();
            let r = engine.call(&method, &params);
            eprintln!("{method}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
            r
        }
        Cmd::Stats { file } => {
            let xml = std::fs::read_to_string(&file).expect("read build file");
            let name = file.file_stem().map(|s| s.to_string_lossy().to_string());
            let t = Instant::now();
            engine
                .call("load_build_xml", &json!({ "xml": xml, "name": name }))
                .and_then(|_| {
                    eprintln!("load+calc: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
                    engine.call("get_sidebar", &Value::Null)
                })
                .inspect(|side| {
                    if let Some(rows) = side.get("rows").and_then(|r| r.as_array()) {
                        for row in rows {
                            let lhs = row.get("lhs").and_then(|v| v.as_str()).unwrap_or("");
                            let rhs = row.get("rhs").and_then(|v| v.as_str()).unwrap_or("");
                            if !lhs.is_empty() || !rhs.is_empty() {
                                println!("{:<40} {}", strip(lhs), strip(rhs));
                            }
                        }
                    }
                })
        }
        Cmd::Bench { iterations } => engine
            .call("new_build", &json!({ "name": "bench" }))
            .and_then(|_| {
                let mut times = Vec::new();
                for _ in 0..iterations {
                    let t = Instant::now();
                    engine.call("refresh", &Value::Null)?;
                    times.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                let avg = times.iter().sum::<f64>() / times.len().max(1) as f64;
                let min = times.iter().cloned().fold(f64::MAX, f64::min);
                Ok(json!({ "iterations": iterations, "avg_ms": avg, "min_ms": min, "boot_ms": engine.boot_ms }))
            }),
        Cmd::Eval { code } => engine.eval(&code),
        Cmd::Power { .. } | Cmd::Gems { .. } | Cmd::Jewels { .. } | Cmd::Plan { .. } | Cmd::Corpus { .. } | Cmd::Golden { .. } | Cmd::NativeCheck { .. } | Cmd::SwapCheck { .. } | Cmd::PowerCheck { .. } | Cmd::EditTiming { .. } | Cmd::CompareCheck { .. } | Cmd::RouteCheck { .. } | Cmd::ReadCheck { .. } | Cmd::OptCheck { .. } | Cmd::ItemsCheck { .. } | Cmd::ItemTiming { .. } | Cmd::TooltipTiming { .. } | Cmd::PanicCheck | Cmd::EditCheck { .. } | Cmd::SaveCheck { .. } | Cmd::SessionCheck { .. } | Cmd::ImportCheck { .. } | Cmd::PlannerCheck { .. } | Cmd::TradeCheck { .. } => {
            unreachable!("handled above")
        }
    };

    match out {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}

/// Drop PoB colour escapes (^7, ^xRRGGBB) for terminal output.
fn strip(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'^' && i + 1 < b.len() {
            if b[i + 1] == b'x' && i + 7 < b.len() {
                i += 8;
                continue;
            }
            if b[i + 1].is_ascii_digit() {
                i += 2;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}
