use crate::data::{Affix, ItemData};
use crate::item::{affix_limit_change, flag, sort_crafted_lines, AffixSlot, Item, ModLine, AFFIX_FLAGS};
use crate::number::{text, to_number};
use crate::pattern::{gmatch, gsub, gsub_with};
use crate::range::{apply_range, line_ranges, Range};

pub fn affix_line(affix: &Affix, index: usize, line: String) -> ModLine {
    let mut out = ModLine { line, order: affix.stat_order.get(index).copied(), mod_tags: affix.mod_tags.clone(), ..Default::default() };
    out.set(flag::UNSCALABLE, affix.unscalable);
    out.set(flag::PREFIX, affix.is("Prefix"));
    out.set(flag::SUFFIX, affix.is("Suffix"));
    out
}

fn add_numbers(line: &str, other: &str) -> String {
    let numbers = gmatch(other, "(%d+)");
    let mut next = numbers.iter();
    gsub_with(line, "(%d+)", |m| {
        let sum = to_number(m.cap(0)).unwrap_or(0.0) + next.next().and_then(|o| to_number(o.cap(0))).unwrap_or(0.0);
        Some(text(sum))
    })
    .into_owned()
}

impl Item {
    pub fn craft(&mut self, data: &ItemData) {
        let (Some(base), Some(affixes)) = (self.base.clone(), self.affixes.clone()) else {
            return;
        };
        let poe2 = data.is_poe2();
        let mut kept = Vec::new();
        let mut disabled = Vec::new();
        for line in std::mem::take(&mut self.explicit_lines) {
            let keep = line.is(flag::CUSTOM) || !poe2 && (line.is(flag::CRAFTED) || self.rare_like.is_some() && !line.is(flag::PREFIX | flag::SUFFIX));
            if keep {
                kept.push(line);
            } else if poe2 && line.is(flag::DISABLED) && affix_limit_change(&line.line.to_ascii_lowercase()).is_some() {
                disabled.push(line.line);
            }
        }
        self.name_prefix.clear();
        self.name_suffix.clear();
        let mut level = if poe2 { Some(base.level.unwrap_or(0.0).max(self.requirements.rune_level)) } else { base.level };
        let mut lines: Vec<(String, ModLine)> = Vec::new();
        for suffix in [false, true] {
            let half = self.affix_limit / 2.0;
            let list = self.affix_list_mut(suffix);
            let limit = list.limit.unwrap_or(half) as usize;
            while list.slots.len() < limit {
                list.slots.push(AffixSlot::none());
            }
            for at in 0..limit {
                let slot = self.affix_list(suffix).slots[at].clone();
                let Some(affix) = affixes.get(&slot.mod_id) else {
                    continue;
                };
                if affix.is("Prefix") {
                    self.name_prefix = format!("{} {}", affix.affix, self.name_prefix);
                } else if affix.is("Suffix") {
                    self.name_suffix = format!("{} {}", self.name_suffix, affix.affix);
                }
                level = Some(level.unwrap_or(0.0).max((affix.level * 0.8).floor()));
                self.craft_affix(data, affix, &slot, &mut lines);
            }
        }
        self.requirements.level = level;
        self.explicit_lines = lines.into_iter().map(|(_, l)| l).collect();
        if poe2 {
            for line in &mut self.explicit_lines {
                line.set(flag::DISABLED, disabled.contains(&line.line));
            }
        }
        self.explicit_lines.extend(kept);
        sort_crafted_lines(&mut self.explicit_lines);
        self.reread(data);
    }

    fn craft_affix(&self, data: &ItemData, affix: &Affix, slot: &AffixSlot, lines: &mut Vec<(String, ModLine)>) {
        let poe2 = data.is_poe2();
        let range = slot.range.clone().unwrap_or(Range::One(0.5));
        let ranges = if poe2 { line_ranges(&affix.lines, &range) } else { vec![range; affix.lines.len()] };
        for (index, (line, range)) in affix.lines.iter().zip(&ranges).enumerate() {
            let line = apply_range(data, line, range, None, None);
            let order = affix.stat_order.get(index).copied().unwrap_or(0.0);
            let key = if poe2 { format!("{order}:{}", gsub(&line, "%d+", "#")) } else { order.to_string() };
            if let Some((_, known)) = lines.iter_mut().find(|(k, _)| *k == key) {
                known.line = add_numbers(&known.line, &line);
                continue;
            }
            let mut entry = affix_line(affix, index, line);
            let bits = if poe2 { AFFIX_FLAGS.iter().fold(0, |all, (_, bit)| all | bit) } else { flag::FRACTURED };
            entry.flags |= slot.flags & bits;
            if !poe2 {
                entry.set(flag::UNSCALABLE, false);
            }
            let at = lines.iter().position(|(_, l)| poe2 && l.order.unwrap_or(0.0) > order).unwrap_or(lines.len());
            lines.insert(at, (key, entry));
        }
    }
}
