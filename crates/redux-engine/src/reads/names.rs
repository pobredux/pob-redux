//! The names that a note can mention, and the modifier lines that the custom modifier box can take.

use std::collections::{BTreeMap, BTreeSet};

use redux_core::Result;
use redux_items::data::{Affix, ItemData};
use redux_items::pattern::gsub;
use redux_items::range::{apply_range, Range};
use redux_items::val::Val;
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

use super::nodes::split;
use super::tree_words::NodeType;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("mention_names", mention_names), ("custom_mod_browser", custom_mod_browser)];

const POOLS_LEFT_OUT: [&str; 2] = ["Item", "Runes"];

fn mention_names(read: &Read) -> Result<Value> {
    let mut seen = FxHashSet::default();
    let mut out = Vec::new();
    let mut add = |kind: &'static str, name: &str, detail: Option<String>, node: Option<u32>| {
        if !name.is_empty() && seen.insert((kind, name.to_string())) {
            out.push(json!({ "kind": kind, "name": name, "detail": detail, "node": node }));
        }
    };
    for item in read.item_data()?.uniques().values() {
        add("unique", item.title.as_deref().unwrap_or_default(), item.base.as_ref().map(|base| base.name.clone()), None);
    }
    for gem in read.gem_book()?.gems.values() {
        let Some(own) = gem.effect(read) else { continue };
        if !own.hidden && !gem.is_legacy && !gem.is_mercenary && !own.from_item && !own.from_tree {
            add(if own.support { "support" } else { "skill" }, &gem.row.name, None, None);
        }
    }
    let tree = read.shown_tree()?;
    for node in tree.ids().filter_map(|id| tree.node(id)) {
        let kind = match node.kind {
            NodeType::Keystone => "keystone",
            NodeType::Notable => "notable",
            _ => continue,
        };
        add(kind, &node.name, Some(node.lines.join(" / ")), Some(node.id));
    }
    Ok(json!({ "names": out }))
}

struct Line {
    text: String,
    sources: BTreeSet<String>,
}

/// The lines that are read in full, by what is left of them without their numbers.
struct Lines<'a> {
    data: &'a ItemData,
    found: BTreeMap<String, Line>,
}

impl Lines<'_> {
    fn is_read(&self, line: &str) -> bool {
        self.data.parse(line).understood()
    }

    fn add(&mut self, line: String, source: &str) {
        let template = gsub(&line, "([%+-]?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", "%1#");
        let template = gsub(&template, "%d+%.?%d*", "#").to_ascii_lowercase();
        self.found.entry(template).or_insert_with(|| Line { text: line, sources: BTreeSet::new() }).sources.insert(source.to_string());
    }

    /// A statement can go on over several lines.
    fn add_read(&mut self, lines: &[String], source: &str) {
        let mut from = 0;
        while from < lines.len() {
            let read_to = (from + 1..=lines.len()).find(|&end| self.is_read(&lines[from..end].join(" ")));
            if let Some(end) = read_to {
                self.add(lines[from..end].join(" "), source);
            }
            from = read_to.unwrap_or(from + 1);
        }
    }

    fn add_affix(&mut self, lines: &[String], source: &str) {
        let rolled: Vec<String> = lines.iter().map(|line| apply_range(self.data, line, &Range::One(0.5), None, None)).collect();
        self.add_read(&rolled, source);
    }

    fn add_table(&mut self, table: &Val, source: &str) {
        for (id, raw) in table.entries() {
            self.add_affix(&Affix::new(id, raw).lines, source);
        }
        for raw in table.items() {
            self.add_affix(&Affix::new("", raw).lines, source);
        }
    }
}

fn letters_of(template: &str) -> String {
    gsub(template, "[^%a]+", " ").trim().to_string()
}

fn custom_mod_browser(read: &Read) -> Result<Value> {
    let data = read.item_data()?;
    let mut lines = Lines { data, found: BTreeMap::new() };
    let tree = read.shown_tree()?;
    let mut ids: Vec<_> = tree.words.nodes.keys().copied().collect();
    ids.sort_unstable();
    for words in ids.iter().filter_map(|id| tree.words.nodes.get(id)) {
        if words.kind == NodeType::Mastery && !words.mastery_effects.is_empty() {
            for line in words.mastery_effects.iter().flat_map(|effect| &effect.stats).filter(|line| data.parse(line).understood()) {
                lines.add(line.clone(), "Mastery Node");
            }
            continue;
        }
        let prefix = match &words.ascendancy_name {
            Some(own) if tree.words.is_alternate(own) => "Bloodline ",
            Some(_) => "Ascendancy ",
            None => "",
        };
        lines.add_read(&split(words.stats.iter().map(String::as_str)), &format!("{prefix}{} Node", words.kind.name()));
    }
    lines.add_table(data.rest.get("masterMods"), "Crafted mod");
    for pool in data.pools.iter().filter(|(name, _)| !POOLS_LEFT_OUT.contains(&name.as_str())).map(|(_, pool)| pool) {
        pool.values().for_each(|affix| lines.add_affix(&affix.lines, "Item mod"));
    }
    lines.add_table(data.rest.get("veiledMods"), "Veiled mod");
    lines.add_table(data.rest.get("beastCraft"), "Item mod");
    let mut found: Vec<(String, String, Line)> = lines.found.into_iter().map(|(template, line)| (letters_of(&template), template, line)).collect();
    found.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let mods: Vec<Value> = found.into_iter().map(|(_, _, line)| json!({ "text": line.text, "sources": line.sources })).collect();
    Ok(json!({ "mods": mods }))
}
