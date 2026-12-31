use std::collections::BTreeMap;

use crate::data::{normalise_mod_line, Affix, ItemData, Pool};
use crate::item::{flag, AffixSlot, Item, ModLine};
use crate::pattern::gsub;
use crate::range::{apply_range, Range};

/// Gloves as the Way of the Stonefist passive turns them into Fists of Stone.
pub(super) struct Fists {
    pub item: Item,
    pub estimated: bool,
    pub partial: bool,
}

struct Group<'a> {
    target: &'a Affix,
    first: usize,
    ambiguous: bool,
}

fn target<'a>(pool: &'a Pool, id: &str) -> Option<&'a Affix> {
    let found = pool.get(&format!("HandWraps{id}")).or_else(|| pool.get(&format!("HandWraps{}", id.trim_end_matches('_'))));
    found.map(|a| &**a)
}

fn numbers(text: &str) -> Vec<f64> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        if bytes[at] == b'-' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if !bytes[at].is_ascii_digit() {
            at += 1;
            continue;
        }
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
        }
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                at += 1;
            }
        }
        out.extend(text[start..at].trim_end_matches('.').parse::<f64>());
    }
    out
}

fn is_roll_of(line: &str, shape: &str, stat: &str) -> bool {
    if shape != normalise_mod_line(stat) {
        return false;
    }
    let end = |which: &str| numbers(&gsub(stat, "%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", which));
    let (own, low, high) = (numbers(line), end("%1"), end("%2"));
    own.len() == low.len() && low.len() == high.len() && own.iter().zip(low.iter().zip(&high)).all(|(v, (a, b))| *v >= a.min(*b) && *v <= a.max(*b))
}

fn matched(affix: &Affix, lines: &BTreeMap<usize, (String, String)>) -> Option<Vec<usize>> {
    let mut out: Vec<usize> = Vec::new();
    for stat in &affix.lines {
        out.push(*lines.iter().find(|(at, (line, shape))| !out.contains(at) && is_roll_of(line, shape, stat))?.0);
    }
    (!out.is_empty()).then_some(out)
}

impl Fists {
    pub fn of(data: &ItemData, gloves: &Item) -> Option<Self> {
        let base = gloves.base.as_ref().filter(|b| b.kind == "Gloves")?;
        if gloves.base_name.as_deref()?.contains("Fists of Stone") {
            return None;
        }
        let runeforged = gloves.runic || base.num("armour", "Ward") > 0.0;
        let name = if runeforged { "Runeforged Fists of Stone" } else { "Fists of Stone" };
        let fists = data.base_named(name)?.clone();
        let mut out = Fists { item: Item::from_raw(data, &gloves.text(data)), estimated: false, partial: false };
        let pool = out.item.affixes.clone();
        if out.item.is_unique() {
            out.partial = !out.item.explicit_lines.is_empty();
        } else if let Some(pool) = pool {
            out.item.explicit_lines = if out.item.crafted { out.convert_affixes(data, &pool) } else { out.convert_wording(data, &pool) };
        }
        out.item.set_base_poe2(data, &fists);
        out.item.base_name = Some(name.to_string());
        for (at, line) in fists.implicit_lines().enumerate() {
            let mut line = ModLine::from_text(data, &gsub(line, "{[^}]*}", ""));
            line.set(flag::IMPLICIT | flag::UNSCALABLE, true);
            out.item.implicit_lines.insert(at.min(out.item.implicit_lines.len()), line);
        }
        out.item.id = gloves.id;
        out.item.build(data);
        Some(out)
    }

    fn converted(&mut self, data: &ItemData, target: &Affix, from: &ModLine) -> Vec<ModLine> {
        let made = |stat: &String| {
            let line = ModLine::from_text(data, &apply_range(data, stat, &Range::One(0.5), None, None));
            ModLine { flags: from.flags & flag::FRACTURED, variants: from.variants.clone(), versions: from.versions.clone(), ..line }
        };
        self.estimated |= target.lines.iter().any(|stat| gsub(stat, "%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)", "") != stat.as_str());
        target.lines.iter().map(made).collect()
    }

    fn convert_affixes(&mut self, data: &ItemData, pool: &Pool) -> Vec<ModLine> {
        let disabled: Vec<String> = self.item.explicit_lines.iter().filter(|l| l.is(flag::DISABLED)).map(|l| l.line.clone()).collect();
        let chosen: Vec<AffixSlot> = self.item.prefixes.slots.iter().chain(&self.item.suffixes.slots).cloned().collect();
        let mut out = Vec::new();
        for slot in chosen {
            let Some(source) = pool.get(&slot.mod_id) else {
                continue;
            };
            let range = slot.range.unwrap_or(Range::One(0.5));
            let rolled: Vec<String> = source.lines.iter().map(|stat| apply_range(data, stat, &range, None, None)).collect();
            let off = rolled.iter().all(|line| disabled.contains(line));
            let marks = ModLine { flags: slot.flags & flag::FRACTURED, ..Default::default() };
            match target(pool, &slot.mod_id).filter(|_| !off) {
                Some(target) => out.extend(self.converted(data, target, &marks)),
                None => {
                    self.partial |= !off;
                    out.extend(rolled.iter().map(|line| {
                        let mut line = ModLine { flags: marks.flags, ..ModLine::from_text(data, line) };
                        line.set(flag::DISABLED, off);
                        line
                    }));
                }
            }
        }
        out.extend(self.item.explicit_lines.iter().filter(|l| l.is(flag::CUSTOM)).cloned());
        out
    }

    fn convert_wording(&mut self, data: &ItemData, pool: &Pool) -> Vec<ModLine> {
        let explicit = std::mem::take(&mut self.item.explicit_lines);
        let mut lines = BTreeMap::new();
        for (at, line) in explicit.iter().enumerate() {
            if line.is(flag::DESECRATED) {
                self.partial = true;
            } else if !line.is(flag::DISABLED | flag::CUSTOM) {
                let text = line.line.split_whitespace().collect::<Vec<_>>().join(" ");
                let shape = normalise_mod_line(&text);
                lines.insert(at, (text, shape));
            }
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut owner: BTreeMap<usize, usize> = BTreeMap::new();
        for (id, affix) in pool.iter().filter(|(id, _)| !id.starts_with("HandWraps")) {
            let Some((target, found)) = target(pool, id).and_then(|t| Some((t, matched(affix, &lines)?))) else {
                continue;
            };
            let own = groups.len();
            groups.push(Group { target, first: found.iter().copied().min().unwrap_or(0), ambiguous: false });
            for at in found {
                let held = *owner.entry(at).or_insert(own);
                if groups[held].target.id != target.id {
                    groups[held].ambiguous = true;
                    groups[own].ambiguous = true;
                }
            }
        }
        let mut out = Vec::new();
        for (at, line) in explicit.into_iter().enumerate() {
            match owner.get(&at).map(|own| &groups[*own]) {
                Some(group) if !group.ambiguous => {
                    if at == group.first {
                        out.extend(self.converted(data, group.target, &line));
                    }
                }
                held => {
                    self.partial |= held.is_some();
                    out.push(line);
                }
            }
        }
        out
    }
}
