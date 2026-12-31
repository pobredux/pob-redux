use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use rayon::prelude::*;
use redux_core::{parse_build_xml, Game};
use redux_engine::reads::{compare_models, ModelComparison};
use redux_engine::ReduxEngine;
use serde_json::Value;

type Shapes<'a> = BTreeMap<(String, String), (usize, &'a str, u32)>;

const EXAMPLES: usize = 60;

pub fn run(game: Game, pob_root: &Path, index: &Path) -> Result<()> {
    let engine = ReduxEngine::boot_from_pob_root(game, pob_root).map_err(|e| anyhow::anyhow!("{e}"))?;
    let dir = index.parent().context("index has no folder")?;
    let listed: Value = serde_json::from_slice(&std::fs::read(index)?)?;
    let mut files: BTreeMap<&str, &str> = BTreeMap::new();
    for stage in listed["stages"].as_array().context("index without stages")? {
        if let (Some(xml), Some(id)) = (stage["xml"].as_str(), stage["id"].as_str()) {
            files.entry(xml).or_insert(id);
        }
    }
    let found: Result<Vec<(&str, ModelComparison)>> = files
        .par_iter()
        .map(|(xml, id)| {
            let build = parse_build_xml(&std::fs::read_to_string(dir.join(xml))?)?;
            Ok((*id, compare_models(&engine, &build)?))
        })
        .collect();
    let found = found?;
    let total = |of: fn(&ModelComparison) -> usize| found.iter().map(|(_, own)| of(own)).sum::<usize>();
    println!("{} builds, {} items, {} lines, {} items alike", found.len(), total(|own| own.items), total(|own| own.lines), total(|own| own.items_alike));
    let mut kinds: BTreeMap<&str, Shapes> = BTreeMap::new();
    for (id, own) in &found {
        for (item, own) in &own.differences {
            let shape = |text: &str| redux_mods::normalize_numbers(text).0;
            let entry = kinds.entry(own.what).or_default().entry((shape(&own.calculation), shape(&own.commands))).or_insert((0, *id, *item));
            entry.0 += 1;
        }
    }
    for (what, shapes) in kinds {
        println!("\n{what}: {} times, {} shapes", shapes.values().map(|own| own.0).sum::<usize>(), shapes.len());
        let mut listed: Vec<_> = shapes.into_iter().collect();
        listed.sort_by_key(|(_, own)| std::cmp::Reverse(own.0));
        for ((calculation, commands), (count, id, item)) in listed.into_iter().take(EXAMPLES) {
            let first = found.iter().filter(|(own, _)| *own == id).flat_map(|(_, own)| &own.differences).find(|(own, difference)| *own == item && difference.what == what);
            let real = first.map_or_else(String::new, |(_, own)| format!("{:?} | {:?}", own.calculation, own.commands));
            println!("  {count}x {id}/{item}: {calculation:?} | {commands:?}  first of the item: {real}");
        }
    }
    Ok(())
}
