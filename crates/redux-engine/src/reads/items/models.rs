//! Where the item model of the calculation and that of the item commands say different things.

use redux_core::{Build, ModLineKind, Result};
use redux_items::item::Item;
use rustc_hash::FxHashSet;

use super::bench::saved;
use crate::ReduxEngine;

pub struct ModelDifference {
    pub what: &'static str,
    pub calculation: String,
    pub commands: String,
}

#[derive(Default)]
pub struct ModelComparison {
    pub items: usize,
    pub lines: usize,
    pub items_alike: usize,
    pub differences: Vec<(u32, ModelDifference)>,
}

fn words(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn compare_models(engine: &ReduxEngine, build: &Build) -> Result<ModelComparison> {
    let data = engine.words().items(engine.game())?;
    let parser = engine.parser();
    let mut out = ModelComparison::default();
    for own in build.items.values() {
        out.items += 1;
        let before = out.differences.len();
        let mut differs = |what, calculation: String, commands: String| {
            if calculation != commands {
                out.differences.push((own.id, ModelDifference { what, calculation, commands }));
            }
        };
        let Some(item) = Item::load(data, &saved(own)) else {
            differs("read at all", "read".into(), "not read".into());
            continue;
        };
        let number = |value: Option<f64>| value.unwrap_or(0.0).to_string();
        differs("rarity", format!("{:?}", own.rarity).to_uppercase(), item.rarity.clone());
        let base = engine.bases().get(&own.base_name).map_or_else(|| own.base_name.clone(), |base| base.name.clone());
        differs("base", base, item.base_name.clone().unwrap_or_default());
        differs("quality", f64::from(own.quality).to_string(), number(item.quality));
        differs("corrupted", own.corrupted.to_string(), item.corrupted.to_string());
        differs("limit", number(own.limit.map(f64::from)), number(item.limit));
        differs("sockets", own.sockets.chars().filter(char::is_ascii_alphabetic).count().to_string(), item.sockets.len().to_string());
        differs("required level", f64::from(own.level_req).to_string(), number(item.requirements.level));

        let theirs: Vec<String> = item.rolled_lines(data).iter().filter(|line| !line.starts_with("Bonded: ")).map(|line| words(line)).collect();
        let mine: Vec<String> = own.all_mod_lines().filter(|line| !(line.bonded && line.kind == ModLineKind::Rune)).map(|line| words(&line.text)).collect();
        out.lines += theirs.len();
        let lower = |lines: &[String]| -> FxHashSet<String> { lines.iter().map(|line| line.to_ascii_lowercase()).collect() };
        let (known, wanted) = (lower(&mine), lower(&theirs));
        let scaled = item.has_scaled_lines();
        for line in mine.iter().filter(|line| !wanted.contains(&line.to_ascii_lowercase())) {
            differs(if scaled { "line of the calculation only, on an item with scaled lines" } else { "line of the calculation only" }, line.clone(), String::new());
        }
        for line in theirs.iter().filter(|line| !known.contains(&line.to_ascii_lowercase())) {
            differs(if scaled { "line of the commands only, on an item with scaled lines" } else { "line of the commands only" }, String::new(), line.clone());
        }
        for line in &theirs {
            let read = parser.parse_line(line, 0);
            let parsed = data.parse(line);
            let kinds: Vec<_> = read.mods.iter().map(|m| m.stat).collect();
            for own in parsed.mods.iter().flatten().filter(|_| parsed.understood()) {
                let stats = parser.resolve_pob_stat(&own.name, None);
                if !stats.is_empty() && !stats.iter().any(|stat| kinds.contains(stat)) {
                    differs("modifier of the commands only", format!("{line} -> {}", kinds.iter().map(|&stat| engine.stat_name(stat)).collect::<Vec<_>>().join(", ")), format!("{line} -> {}", own.name));
                }
            }
            if !read.mods.is_empty() && !parsed.understood() {
                differs("line that only the calculation reads", format!("{line} -> {}", kinds.iter().map(|&stat| engine.stat_name(stat)).collect::<Vec<_>>().join(", ")), String::new());
            }
        }
        out.items_alike += usize::from(out.differences.len() == before);
    }
    Ok(out)
}
