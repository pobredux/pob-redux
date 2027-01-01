//! Example items for the text hints of a planner file.

use std::collections::{BTreeMap, BTreeSet};

use super::affixes::Families;
use super::bases::{craft, Listed};
use crate::data::ItemData;
use crate::item::{flag, AffixSlot, Item, ModLine};
use crate::pattern::{gsub, is_match};
use crate::range::Range;
use crate::val::Val;

const MIDDLE: f64 = 0.5;

#[derive(Clone, Debug, Default)]
pub struct HintReport {
    pub items: usize,
    pub wanted: usize,
    pub resolved: usize,
    pub skipped: Vec<String>,
    seen: BTreeSet<String>,
}

impl HintReport {
    fn skip(&mut self, line: &str) {
        if self.seen.insert(line.to_string()) {
            self.skipped.push(line.to_string());
        }
    }
}

/// A stat line with `#` for each number, so that a hint and an affix compare.
pub fn stat_key(line: &str) -> String {
    let steps = [("%(local%)", ""), ("^%s*pseudo%s+", ""), ("%b()", "#"), ("%d+%.?%d*", "#"), ("%+", ""), ("%s+", " ")];
    let own = steps.iter().fold(line.to_ascii_lowercase(), |own, (from, to)| gsub(&own, from, to).into_owned());
    own.trim().to_string()
}

/// A `#` is a wish for a rare. Otherwise a magic item holds one prefix and one suffix.
fn is_magic(item: &Item, lines: &[String]) -> bool {
    if lines.len() > 2 || lines.iter().any(|line| line.contains('#')) {
        return false;
    }
    let sides = |line: &String| {
        let key = stat_key(line);
        let of_side = |side: &str| item.affixes.iter().flat_map(|pool| pool.values()).any(|affix| affix.is(side) && affix.lines.iter().any(|own| stat_key(own) == key));
        [of_side("Prefix"), of_side("Suffix")]
    };
    let [one, other] = &lines.iter().map(sides).collect::<Vec<_>>()[..] else { return true };
    let known = |own: &[bool; 2]| own[0] || own[1];
    !(known(one) && known(other)) || one[0] && other[1] || one[1] && other[0]
}

/// Each `#` line becomes its best tier at the item level, rolled in the middle.
pub fn item_from_hints(data: &ItemData, base_name: &str, lines: &[String], level: f64, report: &mut HintReport) -> Option<Item> {
    let base = data.base_named(base_name)?;
    let listed = Listed::unlisted(base, &base.name, &base.kind, &Val::Nil);
    let mut item = craft(data, listed, Some("RARE"), Some(&format!("Imported {}", base.name)), Some(MIDDLE));
    item.affixes.as_ref()?;
    if item.rarity == "RARE" && is_magic(&item, lines) {
        item = craft(data, listed, Some("MAGIC"), None, Some(MIDDLE));
    }
    item.item_level = Some(level);
    let pool = item.affixes.clone()?;
    let (mut families, mut tags) = (Families::default(), item.cluster_tag().into_iter().collect::<Vec<String>>());
    let mut filled: BTreeMap<bool, usize> = BTreeMap::new();
    let mut custom = Vec::new();
    for line in lines {
        let bare = gsub(line, "%s*%(local%)%s*$", "");
        if line.trim_start().to_ascii_lowercase().starts_with("pseudo") || is_match(&bare, "^[%w_]+$") && bare.contains('_') {
            report.skip(line);
            continue;
        }
        if !line.contains('#') {
            let line = if is_match(line, "^[%d%.]+ to %a") { format!("+{line}") } else { line.clone() };
            let mut own = ModLine::from_text(data, &line);
            own.set(flag::CUSTOM, true);
            custom.push(own);
            continue;
        }
        report.wanted += 1;
        let key = stat_key(line);
        let given: Vec<&str> = tags.iter().map(String::as_str).collect();
        let mut best: Option<(&std::sync::Arc<crate::data::Affix>, f64)> = None;
        for affix in pool.values().filter(|affix| affix.is("Prefix") || affix.is("Suffix")) {
            let own_level = affix.raw.get("level").as_num();
            let is_open = own_level.unwrap_or(1.0) <= level && !families.blocks(data, affix) && affix.lines.iter().any(|own| stat_key(own) == key);
            if !is_open || item.spawn_weight(affix, &given, &[], None) <= 0.0 {
                continue;
            }
            let score = own_level.unwrap_or(0.0) + if affix.lines.len() == 1 { 1000.0 } else { 0.0 };
            if best.is_none_or(|(_, most)| score > most) {
                best = Some((affix, score));
            }
        }
        let Some((affix, _)) = best else {
            report.skip(line);
            continue;
        };
        let suffix = affix.is("Suffix");
        let place = filled.entry(suffix).or_default();
        if *place >= item.affix_limit_of(suffix) {
            continue;
        }
        let slots = &mut item.affix_list_mut(suffix).slots;
        if slots.len() <= *place {
            slots.resize(*place + 1, AffixSlot::none());
        }
        slots[*place] = AffixSlot { mod_id: affix.id.clone(), range: Some(Range::One(MIDDLE)), flags: 0 };
        *place += 1;
        families.add(data, affix);
        tags.extend(affix.raw.get("tags").strings());
        report.resolved += 1;
    }
    item.explicit_lines.extend(custom);
    item.craft(data);
    item.reread(data);
    report.items += usize::from(item.rarity == "RARE");
    Some(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_and_affixes_share_a_key() {
        for line in ["+(10-20) to maximum Life", "+# to maximum Life", "Pseudo  +35 to maximum Life (Local)"] {
            assert_eq!(stat_key(line), "# to maximum life", "{line}");
        }
    }
}
