use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::data::{Base, ItemData};
use crate::item::{Ids, Item, ModLine};
use crate::pattern::gsub;
use crate::read::{runeforged_prefix, sanitise};
use crate::val::Val;

fn database_item(data: &ItemData, raw: &str, rarity: &str) -> Item {
    let mut item = Item { from_database: true, ..Default::default() };
    item.read(data, &sanitise(raw, data.is_poe2()), Some(rarity), true, None);
    item
}

pub fn load_uniques(data: &ItemData) -> BTreeMap<String, Item> {
    let mut out = BTreeMap::new();
    for (_, list) in data.rest.get("uniques").entries() {
        for raw in list.items().iter().filter_map(Val::as_str) {
            let mut item = database_item(data, raw, "UNIQUE");
            if item.base.is_none() {
                continue;
            }
            if data.is_poe2() {
                item.add_runeforging_bases(data);
            }
            out.insert(item.name.clone(), item);
        }
    }
    out
}

pub fn load_rares(data: &ItemData) -> BTreeMap<String, Item> {
    let mut out = BTreeMap::new();
    for raw in data.rest.get("rares").items().iter().filter_map(Val::as_str) {
        let mut item = database_item(data, raw, "RARE");
        let Some(base) = item.base.clone() else {
            continue;
        };
        if item.crafted {
            if item.implicit_lines.is_empty() {
                let tags = base.raw.get("implicitModTypes").items();
                item.implicit_lines = base
                    .implicit_lines()
                    .enumerate()
                    .map(|(at, line)| ModLine {
                        line: line.to_string(),
                        mod_tags: tags.get(at).map(Val::strings).unwrap_or_default(),
                        ..Default::default()
                    })
                    .collect();
            }
            item.craft(data);
        }
        out.insert(item.name.clone(), item);
    }
    out
}

pub fn load_viscera(data: &ItemData) -> BTreeMap<String, Item> {
    let mut out = BTreeMap::new();
    for raw in data.rest.get("viscera").items().iter().filter_map(Val::as_str) {
        let mut item = database_item(data, raw, "NORMAL");
        if item.base.is_some() {
            item.reread(data);
            out.insert(item.name.clone(), item);
        }
    }
    out
}

pub fn base_distinction(data: &ItemData, base: &Base, others: &[&Arc<Base>]) -> String {
    let lines: Vec<&str> = base.implicit_lines().collect();
    for (at, line) in lines.iter().enumerate() {
        if others.iter().all(|o| o.id == base.id || o.implicit_lines().nth(at) != Some(line)) {
            return gsub(line, "^Grants Skill: Level %(%d+%-%d+%) ", "").into_owned();
        }
    }
    if others.iter().all(|o| o.id == base.id || o.level != base.level) {
        return format!("Level {}", crate::number::text(base.level.unwrap_or(1.0)));
    }
    let named = data.bases_by_name.get(&base.name);
    let at = named.and_then(|list| list.iter().position(|o| o.id == base.id)).map_or(0, |i| i + 1);
    format!("#{at}")
}

impl Item {
    pub(crate) fn add_runeforging_bases(&mut self, data: &ItemData) {
        let (Some(base), Some(name)) = (self.base.clone(), self.base_name.clone()) else {
            return;
        };
        if self.rarity != "UNIQUE" || self.base_list.as_ref().is_some_and(|l| !l.is_empty()) {
            return;
        }
        let mut seen = BTreeSet::from([base.id.clone()]);
        let mut crafts: Vec<&Arc<Base>> = Vec::new();
        for craft in data.rest.get("runeforgingCrafts").get(&name).items() {
            if let Some(found) = craft.get("baseTypeId").as_str().and_then(|id| data.bases.get(id)) {
                if seen.insert(found.id.clone()) {
                    crafts.push(found);
                }
            }
        }
        if crafts.is_empty() {
            return;
        }
        let mut bases: Vec<(String, Arc<Base>, String)> = vec![(name, base, "Regular Base".into())];
        for craft in &crafts {
            let mut shown = runeforged_prefix(&craft.name).map_or_else(|| craft.name.clone(), str::to_string);
            let same: Vec<&Arc<Base>> = crafts.iter().copied().filter(|c| c.name == craft.name).collect();
            if same.len() > 1 {
                shown = format!("{shown}: {}", base_distinction(data, craft, &same));
            }
            bases.push((craft.name.clone(), Arc::clone(craft), shown));
        }
        self.map_runeforging_bases(&bases);
        self.add_runeforging_implicits(&bases);
        self.selected_base = Some(1);
        self.reread(data);
    }

    fn map_runeforging_bases(&mut self, bases: &[(String, Arc<Base>, String)]) {
        let count = self.variants.as_ref().map_or(0, Vec::len) as u32;
        let covered = |variant: u32, lines: &[(String, ModLine)]| lines.iter().any(|(_, l)| l.variants.as_ref().is_none_or(|v| v.contains(&variant)));
        if count > 0 && !self.grouped(true) && self.base_line().is_some_and(|l| l.variants.is_some()) {
            let missing: Vec<u32> = (1..=count).filter(|v| !covered(*v, &self.base_lines)).collect();
            let name = self.base_name.clone().unwrap_or_default();
            for (_, line) in self.base_lines.iter_mut().filter(|(n, _)| *n == name) {
                line.variants.get_or_insert_default().extend(&missing);
            }
        }
        for (_, line) in &mut self.base_lines {
            line.bases = Some(Ids::from([1]));
        }
        self.base_list = Some(bases.iter().map(|(_, _, shown)| shown.clone()).collect());
        self.base_type_ids = bases.iter().enumerate().map(|(at, (_, b, _))| (at as u32 + 1, b.id.clone())).collect();
        for (at, (name, _, _)) in bases.iter().enumerate().skip(1) {
            let index = self.base_lines.iter().position(|(n, _)| n == name).unwrap_or_else(|| {
                let line = ModLine { line: name.clone(), ..Default::default() };
                self.base_lines.push((name.clone(), line));
                self.base_lines.len() - 1
            });
            self.base_lines[index].1.bases.get_or_insert_default().insert(at as u32 + 1);
        }
    }

    fn add_runeforging_implicits(&mut self, bases: &[(String, Arc<Base>, String)]) {
        let own: BTreeSet<&str> = bases[0].1.implicit_lines().collect();
        let versions = self.versions.as_ref().map_or(0, Vec::len) as u32;
        let mut missing: BTreeMap<String, Ids> = BTreeMap::new();
        for line in &self.implicit_lines {
            match &line.versions {
                None => {
                    missing.insert(line.line.clone(), Ids::new());
                }
                Some(list) => {
                    let left = missing.entry(line.line.clone()).or_insert_with(|| (1..=versions).collect());
                    left.retain(|v| !list.contains(v));
                }
            }
        }
        let count = self.implicit_lines.len();
        for (at, (_, base, _)) in bases.iter().enumerate().skip(1) {
            let id = at as u32 + 1;
            let tags = base.raw.get("implicitModTypes").items();
            let lines: Vec<&str> = base.implicit_lines().collect();
            for (index, line) in lines.iter().enumerate() {
                let left = missing.get(*line);
                if own.contains(line) || left.is_some_and(|l| l.is_empty()) {
                    continue;
                }
                self.implicit_lines.push(ModLine {
                    line: line.to_string(),
                    versions: left.cloned(),
                    range: Some(1.0),
                    mod_tags: tags.get(index).map(Val::strings).unwrap_or_default(),
                    bases: Some(Ids::from([id])),
                    ..Default::default()
                });
            }
            for entry in self.implicit_lines[..count].iter_mut().filter(|l| own.contains(l.line.as_str())) {
                let list = entry.bases.get_or_insert_with(|| Ids::from([1]));
                if lines.contains(&entry.line.as_str()) {
                    list.insert(id);
                }
            }
        }
    }
}
