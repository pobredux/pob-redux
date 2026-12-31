use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{ensure, Context, Result};
use clap::Args;
use rayon::prelude::*;
use redux_core::Game;
use redux_data::GameExport;
use redux_engine::data_files::EngineData;
use redux_engine::game_facts::{KEPT_FROM_POB, PARTS};
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

#[derive(Args)]
pub struct Write {
    #[arg(long)]
    game: String,
    #[arg(long)]
    pob_root: PathBuf,
    #[arg(long)]
    out: PathBuf,
    /// A folder that `ggpk-explorer export-pob` wrote; what the game files say then replaces PoB.
    #[arg(long, requires = "tables")]
    export: Option<PathBuf>,
    /// A folder that `ggpk-explorer export-tables --only ActiveSkillType,BaseItemTypes` wrote for the same patch.
    #[arg(long, requires = "export")]
    tables: Option<PathBuf>,
    /// The files to take from the export. All of them when left out.
    #[arg(long, value_delimiter = ',', requires = "export")]
    only: Vec<String>,
    /// Writes every difference between the export and PoB.
    #[arg(long, requires = "export")]
    differences: Option<PathBuf>,
}

#[derive(Args)]
pub struct Refresh {
    #[arg(long)]
    game: String,
    /// Our own data folder. Only the files that come from the game change.
    #[arg(long)]
    data: PathBuf,
    #[arg(long)]
    export: PathBuf,
    #[arg(long)]
    tables: PathBuf,
}

#[derive(Args)]
pub struct Check {
    #[arg(long)]
    game: String,
    #[arg(long)]
    pob_root: PathBuf,
    #[arg(long)]
    data: PathBuf,
    #[arg(long)]
    index: PathBuf,
    #[arg(long, value_delimiter = ',')]
    ids: Vec<String>,
    #[arg(long)]
    limit: Option<usize>,
    /// Writes every number that differs, per build.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
pub struct Boot {
    #[arg(long)]
    game: String,
    #[arg(long, conflicts_with = "data")]
    pob_root: Option<PathBuf>,
    #[arg(long)]
    data: Option<PathBuf>,
    /// Keeps the engine loaded, so its memory can be read.
    #[arg(long, default_value_t = 0)]
    hold_ms: u64,
}

fn game(id: &str) -> Result<Game> {
    Game::from_id(id).context("game must be poe1 or poe2")
}

pub fn write(args: Write) -> Result<()> {
    let sync = std::fs::read_to_string(args.pob_root.join("SYNC.json")).unwrap_or_default();
    let sync: Value = serde_json::from_str(&sync).unwrap_or_default();
    let source = format!("Path of Building {}", sync["pinned_commit"].as_str().unwrap_or("of an unknown commit"));
    let game = game(&args.game)?;
    let mut data = EngineData::read_pob(game, &args.pob_root)?;
    if let (Some(folder), Some(tables)) = (&args.export, &args.tables) {
        let parts = if args.only.is_empty() { PARTS.map(str::to_string).to_vec() } else { args.only };
        let export = GameExport::read(game, folder, tables)?;
        let found = data.take_game_facts(export, &parts)?;
        for part in &parts {
            let count = |names: &BTreeMap<String, Vec<String>>| names.get(part).map_or(0, Vec::len);
            println!("{part}: {} in both, {} only in PoB, {} only in the game", found.rows.get(part).unwrap_or(&0), count(&found.only_in_pob), count(&found.only_in_game));
            for (field, rows) in found.changed.get(part).into_iter().flatten() {
                let kept = KEPT_FROM_POB.iter().find(|(file, own, _)| file == part && own == field);
                println!("    {field} differs on {}{}", rows.as_object().map_or(0, |rows| rows.len()), kept.map_or(String::new(), |(_, _, why)| format!("; PoB's stays: {why}")));
            }
        }
        println!("{} minion skills that PoB does not list stay out", found.left_out.len());
        if let Some(out) = &args.differences {
            std::fs::write(out, serde_json::to_string_pretty(&found)?)?;
        }
    }
    let manifest = data.write_files(&args.out, source, true)?;
    let licence = args.pob_root.join("LICENSE.md");
    std::fs::copy(&licence, args.out.join("LICENSE-PathOfBuilding.md")).with_context(|| format!("{} must go with the data", licence.display()))?;
    let mut folders: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for (file, bytes) in &manifest.files {
        let folder = folders.entry(file.split('/').next().unwrap_or_default()).or_default();
        *folder = (folder.0 + 1, folder.1 + bytes);
        if !file.starts_with("trees") && !file.starts_with("timeless/") {
            println!("{bytes:>10}  {file}");
        }
    }
    for (folder, (files, bytes)) in folders {
        println!("{bytes:>10}  {folder}: {files} files");
    }
    Ok(())
}

pub fn refresh(args: Refresh) -> Result<()> {
    let export = GameExport::read(game(&args.game)?, &args.export, &args.tables)?;
    let source = format!("game files {}", args.tables.file_name().unwrap_or_default().to_string_lossy());
    let manifest = redux_engine::game_facts::refresh(&args.data, &export, source)?;
    println!("{} files, {}", manifest.files.len(), manifest.source);
    Ok(())
}

pub fn boot(args: Boot) -> Result<()> {
    let game = game(&args.game)?;
    let engine = match (&args.pob_root, &args.data) {
        (Some(root), _) => ReduxEngine::boot_from_pob_root(game, root)?,
        (_, Some(root)) => ReduxEngine::boot_from_data_files(game, root)?,
        _ => anyhow::bail!("name --pob-root or --data"),
    };
    println!("{}", json!({ "bootMs": engine.boot_ms }));
    std::thread::sleep(std::time::Duration::from_millis(args.hold_ms));
    Ok(())
}

fn numbers(engine: &ReduxEngine) -> Result<BTreeMap<String, String>> {
    let outputs = engine.outputs()?;
    let mut out = BTreeMap::new();
    for (actor, named) in [("player", Some(&outputs.player)), ("minion", outputs.minion.as_ref())] {
        for (name, value) in named.into_iter().flat_map(|named| named.iter()) {
            out.insert(format!("{actor}.{name}"), value.to_string());
        }
    }
    let mut modifiers = engine.with_base(|base| {
        let stats = (0..engine.stat_count() as u32).map(redux_mods::StatId);
        let named = stats.flat_map(|stat| base.mod_db.slice(stat).iter().map(move |m| (stat, m)));
        named.map(|(stat, m)| format!("{} {:?} {:?} {:?} {:?}", engine.stat_name(stat), m.ty, m.value, m.flags, m.keyword_flags)).collect::<Vec<_>>()
    })?;
    modifiers.sort_unstable();
    out.insert("modifiers".into(), modifiers.join("\n"));
    Ok(out)
}

pub fn check(args: Check) -> Result<()> {
    let game = game(&args.game)?;
    let started = Instant::now();
    let index: Value = serde_json::from_str(&std::fs::read_to_string(&args.index)?)?;
    let folder = args.index.parent().context("index without a folder")?;
    let stages: Vec<&Value> = index["stages"]
        .as_array()
        .context("missing stages")?
        .iter()
        .filter(|stage| args.ids.is_empty() || args.ids.iter().any(|id| stage["id"].as_str().is_some_and(|own| own.starts_with(id.as_str()))))
        .take(args.limit.unwrap_or(usize::MAX))
        .collect();
    let pob = ReduxEngine::boot_from_pob_root(game, &args.pob_root)?;
    let files = ReduxEngine::boot_from_data_files(game, &args.data)?;
    let same_calcs_tab = pob.calc_grid() == files.calc_grid() && pob.calc_grid().is_some();
    drop((pob, files));
    let moved: Mutex<BTreeMap<String, Value>> = Mutex::default();
    let boot = || -> redux_core::Result<_> {
        Ok((ReduxEngine::boot_from_pob_root(game, &args.pob_root)?, ReduxEngine::boot_from_data_files(game, &args.data)?))
    };
    let threads = rayon::current_num_threads();
    stages.par_chunks(stages.len().div_ceil(threads).max(1)).try_for_each(|chunk| -> Result<()> {
        let (pob, files) = boot()?;
        for stage in chunk {
            pob.set_build(super::corpus_build(&pob, folder, stage)?)?;
            files.set_build(super::corpus_build(&files, folder, stage)?)?;
            let (before, after) = (numbers(&pob)?, numbers(&files)?);
            if before == after {
                continue;
            }
            let names: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
            let differences = names.into_iter().filter(|name| before.get(*name) != after.get(*name));
            let row = differences.map(|name| match name.as_str() {
                "modifiers" => (name.clone(), changed_lines(&before[name], &after[name])),
                _ => (name.clone(), json!([before.get(name), after.get(name)])),
            });
            moved.lock().map_err(|_| anyhow::anyhow!("a check stopped"))?.insert(stage["id"].as_str().unwrap_or_default().to_string(), row.collect());
        }
        Ok(())
    })?;
    let moved = moved.into_inner().map_err(|_| anyhow::anyhow!("a check stopped"))?;
    if let Some(out) = &args.out {
        std::fs::write(out, serde_json::to_string_pretty(&moved)?)?;
    }
    println!(
        "{} of {} builds give the same numbers and modifiers; Calcs tab layout {}; {} s",
        stages.len() - moved.len(),
        stages.len(),
        if same_calcs_tab { "the same" } else { "DIFFERENT" },
        started.elapsed().as_secs()
    );
    ensure!(!stages.is_empty() && moved.is_empty() && same_calcs_tab, "the data files do not match PoB");
    Ok(())
}

fn changed_lines(before: &str, after: &str) -> Value {
    let count = |text: &str, sign: i64, counts: &mut BTreeMap<String, i64>| {
        for line in text.lines() {
            *counts.entry(line.to_string()).or_default() += sign;
        }
    };
    let mut counts = BTreeMap::new();
    count(before, -1, &mut counts);
    count(after, 1, &mut counts);
    counts.into_iter().filter(|(_, count)| *count != 0).map(|(line, count)| json!(format!("{count:+} {line}"))).collect()
}
