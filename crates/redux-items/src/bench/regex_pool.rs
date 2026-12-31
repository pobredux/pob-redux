use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};

use super::affixes::{default_level, group, render};
use super::bases::{choose_cluster, craft, find, listed, magic_at_most, types, Listed};
use super::modifiers::{entries, implicit_sources, sources};
use super::special::corruption_mods;
use super::{as_number, as_text, number, Bench, Fit};
use crate::data::{Affix, Base, ItemData};
use crate::item::{Item, INFLUENCES};
use crate::number::to_number;
use crate::pattern::{capture, find as search, gmatch, gsub};
use crate::range::Range;

const RANGE: &str = "%(%-?[%d%.]+%-%-?[%d%.]+%)";
const NUMBER: &str = "%-?%d+%.?%d*";
const TOP_LEVEL: f64 = 100.0;

struct Tier {
    id: String,
    affix: String,
    level: f64,
    lines: Vec<String>,
    tags: Vec<String>,
}

struct Family {
    id: String,
    side: &'static str,
    source_id: String,
    source: String,
    group: String,
    order: f64,
    tiers: Vec<Tier>,
    seen: BTreeSet<String>,
}

#[derive(Default)]
struct Families {
    list: Vec<Family>,
    index: BTreeMap<String, usize>,
}

fn key_of(line: &str) -> String {
    gsub(&gsub(line, RANGE, "#"), NUMBER, "#").to_ascii_lowercase()
}

fn roll_bounds(line: &str) -> Option<(f64, f64)> {
    let found = search(line, "%((%-?[%d%.]+)%-(%-?[%d%.]+)%)")?;
    Some((to_number(found.cap(0))?, to_number(found.cap(1))?))
}

fn top_roll(line: Option<&String>) -> f64 {
    let line = line.map_or("", String::as_str);
    roll_bounds(line).map(|(_, most)| most).or_else(|| to_number(capture(line, NUMBER)?)).unwrap_or(0.0)
}

fn values(line: &str) -> Vec<f64> {
    gmatch(line, NUMBER).iter().filter_map(|m| to_number(&line[m.start..m.end])).collect()
}

fn side_of(kind: Option<&str>) -> &'static str {
    if kind == Some("Prefix") {
        "Prefix"
    } else {
        "Suffix"
    }
}

impl Families {
    fn add(&mut self, id: String, affix: &Affix, side: &'static str, source: (&str, &str), name: Option<&str>) {
        if affix.lines.is_empty() {
            return;
        }
        let orders: Vec<String> = affix.stat_order.iter().map(|o| crate::number::text(*o)).collect();
        let key = format!("{side}:{}:{}:{}", source.0, group(affix), orders.join(","));
        let at = *self.index.entry(key.clone()).or_insert_with(|| {
            self.list.push(Family {
                id: key,
                side,
                source_id: source.0.to_string(),
                source: source.1.to_string(),
                group: group(affix).to_string(),
                order: affix.stat_order.first().copied().unwrap_or(999_999.0),
                tiers: Vec::new(),
                seen: BTreeSet::new(),
            });
            self.list.len() - 1
        });
        let level = affix.raw.get("level").as_num().unwrap_or(1.0);
        let family = &mut self.list[at];
        if family.seen.insert(format!("{}@{}", affix.lines.join("|"), crate::number::text(level))) {
            family.tiers.push(Tier { id, affix: name.unwrap_or(&affix.affix).to_string(), level, lines: affix.lines.clone(), tags: affix.mod_tags.clone() });
        }
    }

    fn sort(&mut self) {
        let rank = |f: &Family| ["Prefix", "Suffix", "Implicit"].iter().position(|s| *s == f.side);
        self.list.sort_by(|a, b| {
            (rank(a).cmp(&rank(b)))
                .then((a.source_id != "EXPLICIT").cmp(&(b.source_id != "EXPLICIT")))
                .then(a.order.total_cmp(&b.order))
                .then_with(|| a.source.cmp(&b.source))
                .then_with(|| a.group.cmp(&b.group))
                .then_with(|| a.id.cmp(&b.id))
        });
        for family in &mut self.list {
            family.tiers.sort_by(|a, b| {
                (b.level.total_cmp(&a.level)).then(top_roll(b.lines.first()).total_cmp(&top_roll(a.lines.first()))).then_with(|| b.id.cmp(&a.id))
            });
        }
    }
}

impl Family {
    fn shown_lines(&self) -> Vec<String> {
        let many = self.tiers.len() > 1;
        let shown = |line: &String| {
            let line = gsub(line, RANGE, "#");
            if many {
                gsub(&line, NUMBER, "#").into_owned()
            } else {
                line.into_owned()
            }
        };
        self.tiers.first().map(|t| t.lines.iter().map(shown).collect()).unwrap_or_default()
    }

    fn row(&self) -> Value {
        let lines = self.shown_lines();
        let tier = |(at, t): (usize, &Tier)| json!({ "modId": t.id, "tier": at + 1, "affix": t.affix, "level": number(t.level), "lines": t.lines });
        json!({
            "id": self.id,
            "affixType": self.side,
            "source": self.source,
            "group": self.group,
            "template": lines.join(" / "),
            "lines": lines,
            "tags": self.tiers.first().map(|t| &t.tags),
            "tiers": self.tiers.iter().enumerate().map(tier).collect::<Value>(),
        })
    }
}

struct Chosen<'a> {
    name: String,
    id: String,
    kind: String,
    base: &'a Arc<Base>,
    listed: Option<Listed<'a>>,
}

impl<'a> From<Listed<'a>> for Chosen<'a> {
    fn from(entry: Listed<'a>) -> Self {
        Chosen { name: entry.name.to_string(), id: entry.base.id.clone(), kind: entry.kind.to_string(), base: entry.base, listed: Some(entry) }
    }
}

impl Bench {
    fn regex_base<'a>(&self, data: &'a ItemData, params: &Value, worn: Option<&'a Item>, slot: Option<&str>) -> Result<Chosen<'a>, String> {
        if !params["type"].is_null() && !params["baseName"].is_null() {
            return find(data, &params["type"], &params["baseName"]).map(Chosen::from);
        }
        let fits = |e: &Listed| slot.is_none_or(|s| self.fits(data, Fit::plain(e.base, e.name), s));
        let all = || types(data).into_iter().flat_map(|kind| listed(data, kind));
        if let Some((item, base)) = worn.and_then(|i| Some((i, i.base.as_ref()?))) {
            if let Ok(found) = find(data, &base.kind.as_str().into(), &base.id.as_str().into()) {
                return Ok(found.into());
            }
            let name = item.base_name.as_deref().unwrap_or("");
            let named: Vec<Listed> = all().filter(|e| e.name.eq_ignore_ascii_case(name)).collect();
            if let Some(found) = named.iter().find(|e| fits(e)).or(named.first()) {
                return Ok((*found).into());
            }
            return Ok(Chosen { name: name.to_string(), id: base.id.clone(), kind: base.kind.clone(), base, listed: None });
        }
        let slot = slot.ok_or("no craftable base found for this slot")?;
        let typed = all().filter(|e| self.fits(data, Fit::plain(e.base, e.name), slot)).collect::<Vec<_>>();
        let found = typed.iter().find(|e| e.kind.contains(':')).or(typed.first());
        found.map(|e| (*e).into()).ok_or_else(|| "no craftable base found for this slot".into())
    }

    pub(super) fn regex_pool(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let slot = as_text(&params["slot"]).map(|s| self.resolve_slot(&s)).transpose()?;
        let worn = match as_number(&params["itemId"]) {
            Some(id) => self.items.get(&(id as i64)),
            None => slot.as_deref().and_then(|s| self.item_in(s)),
        };
        let worn = worn.map(|w| (w, w.base.clone()));
        let own;
        let worn_item = match &worn {
            Some((item, _)) => {
                own = (*item).clone();
                Some(&own)
            }
            None => None,
        };
        let chosen = self.regex_base(data, params, worn_item, slot.as_deref())?;
        let make = || {
            let label = crate::val::Val::Nil;
            let mut item = match chosen.listed {
                Some(entry) => craft(data, entry, Some("RARE"), Some("RegexPool"), None),
                None => craft(data, Listed::unlisted(chosen.base, &chosen.name, &chosen.kind, &label), Some("RARE"), Some("RegexPool"), None),
            };
            item.item_level = Some(TOP_LEVEL);
            item
        };
        let mut probe = make();
        if let Some(skill) = worn_item.filter(|i| i.cluster.is_table()).and_then(|i| i.cluster_skill.as_deref()) {
            choose_cluster(data, &mut probe, &skill.into(), &Value::Null)?;
        }
        let worn_level = worn_item.and_then(|i| i.item_level).filter(|l| *l > 0.0);
        let level = as_number(&params["itemLevel"]).or(worn_level).unwrap_or(default_level(data));

        let mut families = Families::default();
        let pool = probe.affixes.clone().unwrap_or_default();
        let explicit: Vec<&Arc<Affix>> = probe.craftable(data, &pool, None, f64::INFINITY);
        let known: BTreeSet<&str> = explicit.iter().map(|a| a.id.as_str()).collect();
        for affix in &explicit {
            families.add(affix.id.clone(), affix, side_of(affix.kind.as_deref()), ("EXPLICIT", "Explicit"), None);
        }

        let corrupted: Vec<&Arc<Affix>> =
            corruption_mods(data).into_iter().flat_map(|p| p.values()).filter(|a| a.is("Corrupted") && probe.spawn_weight(a, &[], &[], None) > 0.0).collect();
        let mut available: Vec<(String, String)> = Vec::new();
        let mut register = |id: String, label: &str| {
            if !available.iter().any(|(own, _)| *own == id) {
                available.push((id, label.to_string()));
            }
        };
        if !data.is_poe2() && probe.can_be_influenced {
            register("INFLUENCED".into(), "Influenced");
        }
        for source in sources(data, &probe).iter().filter(|s| !matches!(s.id, "PREFIX" | "SUFFIX")) {
            register(source.id.into(), source.label);
        }
        if corrupted.iter().any(|a| !a.lines.is_empty()) {
            register("CORRUPTED".into(), "Corrupted");
        }
        for source in implicit_sources(data, &probe).unwrap_or_default() {
            register(format!("IMP:{}", source.id), source.label);
        }

        let mut active: Vec<&(String, String)> = Vec::new();
        for id in params["sources"].as_array().into_iter().flatten() {
            if let Some(found) = available.iter().find(|(own, _)| id == own.as_str()) {
                if !active.contains(&found) {
                    active.push(found);
                }
            }
        }
        for (id, label) in active.iter().copied() {
            if id == "INFLUENCED" {
                for (at, (key, name)) in INFLUENCES.iter().enumerate().take(6) {
                    let mut item = make();
                    item.cluster_skill = probe.cluster_skill.clone();
                    item.influences[at] = true;
                    for affix in item.craftable(data, &pool, None, f64::INFINITY).into_iter().filter(|a| !known.contains(a.id.as_str())) {
                        families.add(format!("{key}:{}", affix.id), affix, side_of(affix.kind.as_deref()), (&format!("INF:{key}"), name), None);
                    }
                }
            } else if id == "CORRUPTED" {
                for affix in &corrupted {
                    families.add(affix.id.clone(), affix, "Implicit", ("CORRUPTED", "Corrupted"), None);
                }
            } else {
                let implicit = id.strip_prefix("IMP:");
                for (at, entry) in entries(data, &probe, implicit.unwrap_or(id)).iter().enumerate() {
                    if id == "DESECRATED" && !entry.desecrated_only {
                        continue;
                    }
                    let affix = &entry.affix;
                    let generic = matches!(affix.affix.as_str(), "" | "Essences" | "of the Essence");
                    let name = entry.essence.as_deref().filter(|_| generic);
                    let side = if implicit.is_some() { "Implicit" } else { side_of(affix.kind.as_deref()) };
                    families.add(format!("{id}:{}:{}", at + 1, affix.group), affix, side, (id, label), name);
                }
            }
        }
        families.sort();

        let implicits: Vec<&str> = chosen.base.implicit_lines().filter(|l| !l.trim().is_empty()).collect();
        Ok(json!({
            "game": if data.is_poe2() { "poe2" } else { "poe1" },
            "baseName": chosen.name,
            "baseId": if data.is_poe2() { &chosen.id } else { &chosen.name },
            "itemType": chosen.kind,
            "itemClass": chosen.base.kind,
            "itemLevel": number(level),
            "magicOnly": magic_at_most(chosen.base),
            "availableSources": available.iter().map(|(id, label)| json!({ "id": id, "label": label })).collect::<Value>(),
            "activeSources": active.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            "implicits": implicits,
            "families": families.list.iter().map(Family::row).collect::<Value>(),
            "equipped": worn_item.map(|item| worn_row(data, item, &families)),
        }))
    }
}

fn worn_row(data: &ItemData, item: &Item, families: &Families) -> Value {
    let mut found = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let shown = |line: &str| values(line).into_iter().map(number).collect::<Value>();
    if let Some(pool) = item.affixes.as_ref().filter(|_| item.crafted) {
        for slot in item.prefixes.slots.iter().chain(&item.suffixes.slots) {
            let tier = |f: &Family| f.tiers.iter().rposition(|t| t.id == slot.mod_id);
            let Some((family, tier)) = families.list.iter().rev().find_map(|f| Some((f, tier(f)?))) else {
                continue;
            };
            let range = slot.range.clone().unwrap_or(Range::One(0.5));
            let line = pool.get(&slot.mod_id).map_or_else(|| slot.mod_id.clone(), |a| render(data, a, &range));
            seen.insert(&family.id);
            found.push(json!({ "values": shown(&line), "line": line, "familyId": family.id, "modId": slot.mod_id, "tier": tier + 1 }));
        }
    }
    let (mut single, mut many) = (BTreeMap::new(), BTreeMap::new());
    for family in &families.list {
        let lines = family.tiers.first().map_or(&[][..], |t| &t.lines);
        let index = if lines.len() == 1 { &mut single } else { &mut many };
        for line in lines {
            index.entry(key_of(line)).or_insert(family);
        }
    }
    for (list, keep_unknown) in [(&item.explicit_lines, true), (&item.implicit_lines, false)] {
        for line in list.iter().map(|l| &l.line).filter(|l| !l.is_empty()) {
            let key = key_of(line);
            let Some(family) = single.get(&key).or_else(|| many.get(&key)) else {
                if keep_unknown {
                    found.push(json!({ "line": line, "familyId": null, "modId": null, "tier": null, "values": shown(line) }));
                }
                continue;
            };
            if !seen.insert(&family.id) {
                continue;
            }
            let value = values(line).first().copied();
            let within = |t: &Tier| value.is_some_and(|v| t.lines.first().and_then(|l| roll_bounds(l)).is_some_and(|(least, most)| (least..=most).contains(&v)));
            let tier = family.tiers.iter().position(within);
            found.push(json!({ "line": line, "familyId": family.id, "modId": tier.map(|t| &family.tiers[t].id), "tier": tier.map(|t| t + 1), "values": shown(line) }));
        }
    }
    let mut out = json!({
        "name": item.name,
        "rarity": item.rarity,
        "baseName": item.base_name.as_deref().unwrap_or(""),
        "itemLevel": item.item_level.filter(|l| *l > 0.0).map_or(Value::Null, number),
        "raw": item.raw,
        "mods": found,
    });
    if let Some(id) = item.id {
        out["itemId"] = id.into();
    }
    out
}
