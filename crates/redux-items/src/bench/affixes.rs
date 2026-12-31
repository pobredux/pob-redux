use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::{as_number, number, Bench};
use crate::data::{Affix, ItemData, Pool};
use crate::item::{AffixSlot, Item};
use crate::pattern::{gsub, is_match};
use crate::range::{apply_range, line_ranges, Range};
use crate::val::Val;

const RANGE: &str = "%(%-?[%d%.]+%-%-?[%d%.]+%)";

pub(super) const LISTS: [(&str, &str, bool); 2] = [("prefixes", "Prefix", false), ("suffixes", "Suffix", true)];

pub(super) struct Series {
    pub id: String,
    pub label: String,
    pub ids: Vec<String>,
    order: Vec<f64>,
}

pub(super) struct Tier {
    pub id: String,
    pub flipped: bool,
    row: Value,
}

#[derive(Clone, Default)]
pub(super) struct Families(BTreeSet<String>);

fn families(data: &ItemData, affix: &Affix) -> Vec<String> {
    let group = affix.raw.get("group").as_str().unwrap_or(&affix.id);
    match data.rest.get("modFamilies").get(group) {
        Val::Nil => vec![format!("group:{group}")],
        list => list.strings(),
    }
}

impl Families {
    pub fn blocks(&self, data: &ItemData, affix: &Affix) -> bool {
        families(data, affix).iter().any(|f| self.0.contains(f))
    }

    pub fn add(&mut self, data: &ItemData, affix: &Affix) {
        self.0.extend(families(data, affix));
    }
}

pub(super) fn group(affix: &Affix) -> &str {
    affix.raw.get("group").as_str().unwrap_or(&affix.id)
}

pub(super) fn label(affix: &Affix) -> String {
    affix.lines.join("/")
}

/// PoB's order for modifiers: by the stat order of each line, a shorter one first.
pub(super) fn by_stat_order(a: &Affix, b: &Affix) -> Ordering {
    for i in 0..a.lines.len().max(b.lines.len()) {
        if i >= a.lines.len() {
            return Ordering::Less;
        }
        if i >= b.lines.len() {
            return Ordering::Greater;
        }
        let at = |affix: &Affix| affix.stat_order.get(i).copied().unwrap_or(0.0);
        let order = at(a).total_cmp(&at(b));
        if order.is_ne() {
            return order;
        }
    }
    Ordering::Equal
}

pub(super) fn is_delve(affix: &Affix) -> bool {
    affix.affix == "Subterranean" || affix.affix == "of the Underground"
}

pub(super) fn default_level(data: &ItemData) -> f64 {
    if data.is_poe2() {
        82.0
    } else {
        86.0
    }
}

impl Item {
    pub(super) fn affix_limit_of(&self, suffix: bool) -> usize {
        self.affix_list(suffix).limit.unwrap_or(self.affix_limit / 2.0).max(0.0) as usize
    }

    pub(super) fn cluster_tag(&self) -> Option<String> {
        let skill = self.cluster_skill.as_deref()?;
        self.cluster.get("skills").get(skill).get("tag").as_str().map(str::to_string)
    }

    /// The affixes normal crafting can roll; PoE1's own pool also holds Delve, Mercenary and other modifiers.
    pub(super) fn craftable<'a>(&self, data: &'a ItemData, pool: &'a Pool, kind: Option<&'a str>, level: f64) -> Vec<&'a Arc<Affix>> {
        let tag = self.cluster_tag();
        let include: Vec<&str> = tag.iter().map(String::as_str).collect();
        let explicit = data.pool("Explicit").filter(|_| !data.is_poe2() && self.uses_item_pool(data));
        pool.values()
            .filter(|a| kind.map_or(a.is("Prefix") || a.is("Suffix"), |k| a.is(k)))
            .filter(|a| explicit.is_none_or(|e| e.contains_key(&a.id)))
            .filter(|a| a.raw.get("level").as_num().unwrap_or(1.0) <= level && self.spawn_weight(a, &include, &[], None) > 0.0)
            .collect()
    }

    fn uses_item_pool(&self, data: &ItemData) -> bool {
        matches!((&self.affixes, data.pool("Item")), (Some(own), Some(all)) if Arc::ptr_eq(own, all))
    }
}

pub(super) fn slot_options(data: &ItemData, item: &Item, kind: Option<&str>, suffix: bool, index: usize) -> Vec<Series> {
    let Some(pool) = item.affixes.clone() else {
        return Vec::new();
    };
    let poe2 = data.is_poe2();
    let rare_like = item.rare_like.as_ref();
    let allow_duplicates = rare_like.is_some_and(|r| r.raw.get("allowDuplicateGroups").truthy());
    let kind = kind.filter(|_| suffix || !rare_like.is_some_and(|r| r.ignore_mod_type));
    let mut tags: Vec<String> = Vec::new();
    let mut taken = Families::default();
    for (_, _, side) in LISTS {
        for at in 0..item.affix_limit_of(side) {
            if (at, side) == (index, suffix) {
                continue;
            }
            if let Some(affix) = item.affix_list(side).slots.get(at).and_then(|s| pool.get(&s.mod_id)) {
                if affix.raw.has("group") && !allow_duplicates {
                    taken.add(data, affix);
                }
                tags.extend(affix.raw.get("tags").strings());
            }
        }
    }
    tags.extend(item.cluster_tag());
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let selected = item.affix_list(suffix).slots.get(index).map(|s| s.mod_id.as_str());
    let mut retained = BTreeSet::new();
    let mut found: Vec<&Arc<Affix>> = Vec::new();
    for affix in pool.values().filter(|a| kind.is_none_or(|k| a.is(k)) && !taken.blocks(data, a)) {
        if poe2 {
            if item.spawn_weight(affix, &tags, &[], None) > 0.0 {
                found.push(affix);
            }
        } else if !is_delve(affix) {
            if item.can_have(data, affix, &tags) {
                found.push(affix);
            } else if selected == Some(affix.id.as_str()) {
                found.push(affix);
                retained.insert(affix.id.as_str());
            }
        }
    }
    found.sort_by(|a, b| {
        let rolls = if poe2 { (b, a) } else { (a, b) };
        by_stat_order(a, b).then_with(|| rolls.0.level.total_cmp(&rolls.1.level)).then_with(|| rolls.0.id.cmp(&rolls.1.id))
    });
    let separate = poe2 && item.kind() == "Jewel" && item.base.as_ref().is_some_and(|b| b.sub_type.as_deref() != Some("Abyss"));
    let time_lost = item.base_name.as_deref().is_some_and(|n| n.contains("Time-Lost"));
    let mut out: Vec<Series> = Vec::new();
    for affix in found {
        if separate || out.last().is_none_or(|s| s.order != affix.stat_order) {
            let mut label = label(affix);
            if separate && time_lost {
                label = label.replace(" Passive Skills in Radius also grant", ":");
            }
            out.push(Series { id: affix.id.clone(), label, ids: Vec::new(), order: affix.stat_order.clone() });
        }
        let Some(series) = out.last_mut() else {
            continue;
        };
        if retained.contains(affix.id.as_str()) && item.cluster.is_table() {
            series.label = format!("[Retained] {}", series.label);
        }
        if poe2 && !separate {
            series.ids.insert(0, affix.id.clone());
        } else {
            series.ids.push(affix.id.clone());
        }
        if series.ids.len() == 2 {
            series.label = blank_numbers(&series.label);
        }
    }
    out
}

pub(super) fn blank_numbers(text: &str) -> String {
    gsub(&gsub(text, RANGE, "#"), "%-?%d+%.?%d*", "#").into_owned()
}

pub(super) fn render(data: &ItemData, affix: &Affix, range: &Range) -> String {
    let ranges = if data.is_poe2() { line_ranges(&affix.lines, range) } else { Vec::new() };
    let lines: Vec<String> = affix.lines.iter().enumerate().map(|(i, line)| apply_range(data, line, ranges.get(i).unwrap_or(range), None, None)).collect();
    lines.join("/")
}

fn bounds(affix: &Affix) -> Option<(f64, f64)> {
    affix.lines.iter().find_map(|line| {
        let found = crate::pattern::find(line, "%((%d[%d%.]*)%-(%d[%d%.]*)%)")?;
        Some((crate::number::to_number(found.cap(0))?, crate::number::to_number(found.cap(1))?))
    })
}

fn flips(a: &Affix, b: &Affix) -> bool {
    let (Some((min_a, max_a)), Some((min_b, max_b))) = (bounds(a), bounds(b)) else {
        return false;
    };
    if [min_a, max_a, min_b, max_b].iter().any(|n| n.fract() != 0.0) {
        return false;
    }
    if min_a < min_b {
        min_a + 1.0 == max_b
    } else {
        min_a - 1.0 == max_b
    }
}

pub(super) fn roll_tiers(data: &ItemData, item: &Item, series: &Series) -> Vec<Tier> {
    let Some(pool) = &item.affixes else {
        return Vec::new();
    };
    let tiers: Vec<&Arc<Affix>> = series.ids.iter().filter_map(|id| pool.get(id)).collect();
    let mut out = Vec::new();
    for (at, affix) in tiers.iter().enumerate() {
        let ranged = is_match(&label(affix), RANGE);
        let flipped = match at.checked_sub(1) {
            Some(before) => flips(tiers[before], affix),
            None => at + 2 < tiers.len() && flips(affix, tiers[at + 1]),
        };
        let mut steps: Vec<(u32, f64, String)> = Vec::new();
        for percent in 0..=if ranged { 100 } else { 0 } {
            let share = f64::from(percent) / 100.0;
            let range = if !ranged {
                0.5
            } else if flipped {
                1.0 - share
            } else {
                share
            };
            let value = render(data, affix, &Range::One(range));
            if steps.last().is_none_or(|(_, _, last)| *last != value) {
                steps.push((if ranged { percent } else { 50 }, range, value));
            }
        }
        if ranged {
            for i in 0..steps.len() {
                let next = steps.get(i + 1).map_or(101, |s| s.0);
                steps[i].0 = (steps[i].0 + next - 1) / 2;
            }
        }
        let steps: Vec<Value> = steps.into_iter().map(|(position, range, value)| json!({ "position": position, "range": number(range), "value": value })).collect();
        let row = json!({ "modId": affix.id, "affix": affix_name(affix), "tier": tiers.len() - at, "flipped": flipped, "steps": steps });
        out.push(Tier { id: affix.id.clone(), flipped, row });
    }
    out
}

pub(super) fn affix_name(affix: &Affix) -> Value {
    affix.raw.get("affix").as_str().map_or(Value::Null, Value::from)
}

pub(super) fn tier_rows(tiers: &[Tier]) -> Value {
    tiers.iter().map(|t| t.row.clone()).collect()
}

pub(super) fn choose_roll(tiers: &[Tier], fraction: Option<f64>) -> Result<(String, f64), String> {
    let fraction = fraction.filter(|f| (0.0..=1.0).contains(f)).ok_or("invalid affix position")?;
    if tiers.is_empty() {
        return Err("affix series has no tiers".into());
    }
    let position = fraction * tiers.len() as f64;
    let at = (position.ceil().max(1.0) as usize).min(tiers.len());
    let tier = &tiers[at - 1];
    let range = position - at as f64 + 1.0;
    Ok((tier.id.clone(), if tier.flipped { 1.0 - range } else { range }))
}

pub(super) fn target(item: &Item, params: &Value) -> Result<(bool, usize), String> {
    if !item.crafted || item.affixes.is_none() {
        return Err("only crafted magic/rare items expose affixes".into());
    }
    let suffix = params["table"] == "suffixes";
    let index = as_number(&params["index"]).unwrap_or(1.0);
    if index.fract() != 0.0 || index < 1.0 || index > item.affix_limit_of(suffix) as f64 {
        return Err("affix index out of range".into());
    }
    Ok((suffix, index as usize - 1))
}

pub(super) fn kind_of(suffix: bool) -> &'static str {
    if suffix {
        "Suffix"
    } else {
        "Prefix"
    }
}

pub(super) fn series_named(data: &ItemData, item: &Item, suffix: bool, index: usize, id: &Value) -> Result<Series, String> {
    let id = id.as_str().filter(|id| !id.is_empty()).ok_or("affix series required")?;
    slot_options(data, item, Some(kind_of(suffix)), suffix, index).into_iter().find(|s| s.ids.iter().any(|m| *m == id)).ok_or_else(|| "affix series is not compatible with this item".into())
}

impl Bench {
    pub(super) fn affix_rows(&self, data: &ItemData, item: &Item) -> Value {
        let Some(pool) = item.affixes.as_ref().filter(|_| item.crafted) else {
            return json!({ "crafted": false, "prefixes": [], "suffixes": [] });
        };
        let mut out = Map::new();
        out.insert("crafted".into(), true.into());
        out.insert("affixLimit".into(), number(item.affix_limit));
        for (name, kind, suffix) in LISTS {
            let rows = (0..item.affix_limit_of(suffix)).map(|index| {
                let none = AffixSlot::none();
                let current = item.affix_list(suffix).slots.get(index).unwrap_or(&none);
                let affix = pool.get(&current.mod_id);
                let range = current.range.clone().unwrap_or(Range::One(data.default_range));
                let (shown, many) = match &range {
                    Range::One(one) => (*one, false),
                    Range::Many(list) => (list.first().copied().unwrap_or(data.default_range), true),
                };
                let options = slot_options(data, item, Some(kind), suffix, index);
                let rolls = options.iter().find(|s| s.ids.contains(&current.mod_id)).map_or(
                    Value::Null,
                    |series| json!({ "seriesId": series.id, "tiers": tier_rows(&roll_tiers(data, item, series)) }),
                );
                let options: Vec<Value> = options.iter().map(|s| json!({ "id": s.id, "label": s.label, "modIds": s.ids })).collect();
                json!({
                    "index": index + 1,
                    "modId": current.mod_id,
                    "range": number(shown),
                    "rangeIsTable": many,
                    "label": affix.map(|a| label(a)),
                    "value": affix.map(|a| render(data, a, &range)),
                    "affix": affix.map_or(Value::Null, |a| affix_name(a)),
                    "options": options,
                    "rolls": rolls,
                })
            });
            out.insert(name.into(), rows.collect());
        }
        out.into()
    }
}
