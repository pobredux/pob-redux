use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::affixes::{by_stat_order, is_delve, label};
use super::special::{can_anoint, can_have_quality, corruptions};
use super::{as_number, as_text, number, Bench};
use crate::data::{Affix, ItemData, Pool};
use crate::item::{flag, Item, ModLine};
use crate::number::to_number;
use crate::pattern::{find, gsub, is_match};
use crate::val::Val;

const RANGE: &str = "%(%-?[%d%.]+%-%-?[%d%.]+%)";
const ARMOUR_TYPES: [&str; 4] = ["Helmet", "Body Armour", "Gloves", "Boots"];

#[derive(Clone)]
pub(super) struct Entry {
    pub label: String,
    pub affix: Arc<Affix>,
    pub flags: u32,
    pub essence: Option<String>,
    pub desecrated_only: bool,
}

pub(super) struct Source {
    pub id: &'static str,
    pub label: &'static str,
}

fn bracketed(name: &str, affix: &Affix) -> String {
    format!("{name}   ^8[{}]", label(affix))
}

fn kind(affix: &Affix) -> &str {
    affix.kind.as_deref().unwrap_or("Suffix")
}

fn entry(label: String, affix: &Arc<Affix>, flags: u32) -> Entry {
    Entry { label, affix: affix.clone(), flags, essence: None, desecrated_only: false }
}

fn side_then_id(a: &Affix, b: &Affix) -> Ordering {
    (!a.is("Prefix")).cmp(&!b.is("Prefix")).then_with(|| a.id.cmp(&b.id))
}

fn stat_order_then_level(a: &Affix, b: &Affix) -> Ordering {
    by_stat_order(a, b).then(b.level.total_cmp(&a.level)).then_with(|| a.id.cmp(&b.id))
}

fn whole_stat_order(a: &Affix, b: &Affix) -> Ordering {
    for i in 0..a.stat_order.len().max(b.stat_order.len()) {
        match (a.stat_order.get(i), b.stat_order.get(i)) {
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x != y => return x.total_cmp(y),
            _ => {}
        }
    }
    b.level.total_cmp(&a.level).then_with(|| a.id.cmp(&b.id))
}

/// "Allocates (1-2)" style lines whose value is shown as a name get one line for each name.
fn named_values(data: &ItemData, line: &str) -> Option<Vec<String>> {
    let key = gsub(&gsub(line, RANGE, "#"), "%d+", "#").into_owned();
    if key.matches('#').count() != 1 {
        return None;
    }
    let format = data.scaling.get(&key)?.first()?.formats.first()?;
    let names = data.rest.get("statLookups").get(format).items();
    if names.is_empty() {
        return None;
    }
    let range = find(line, "%((%d+)%-(%d+)%)").and_then(|m| Some((to_number(m.cap(0))?, to_number(m.cap(1))?)));
    let (least, most) = range.or_else(|| crate::pattern::capture(line, "%d+").and_then(to_number).map(|n| (n, n)))?;
    let named = (least as usize..=most as usize).filter_map(|i| names.get(i.checked_sub(1)?)?.as_str());
    Some(named.map(|name| key.replacen('#', name, 1)).collect())
}

impl Item {
    fn normal<'a>(&'a self, pool: &'a Pool, kind: &'a str) -> impl Iterator<Item = &'a Arc<Affix>> {
        pool.values().filter(move |a| a.is(kind) && self.spawn_weight(a, &[], &[], None) > 0.0)
    }

    fn sided(&self, kind: &str) -> Vec<Entry> {
        let Some(pool) = &self.affixes else {
            return Vec::new();
        };
        let mut found: Vec<&Arc<Affix>> = self.normal(pool, kind).collect();
        found.sort_by(|a, b| stat_order_then_level(a, b));
        found.into_iter().map(|a| entry(bracketed(&a.affix, a), a, flag::CUSTOM)).collect()
    }

    fn essences(&self, data: &ItemData) -> Vec<Entry> {
        let pool = self.affixes.as_deref();
        let other = data.pool("Exclusive").filter(|_| data.is_poe2());
        let tier_key = if data.is_poe2() { "tierLevel" } else { "tier" };
        let mut found: Vec<(&Val, &str, Entry)> = Vec::new();
        for (id, essence) in data.rest.get("essences").entries() {
            let own = essence.get("mods").get(self.kind()).as_str();
            let Some(affix) = own.and_then(|m| pool.and_then(|p| p.get(m)).or_else(|| other.and_then(|p| p.get(m)))) else {
                continue;
            };
            let name = essence.get("name").as_str().unwrap_or("");
            let label = format!("{} ({})", bracketed(name, affix), kind(affix));
            found.push((essence, id, Entry { essence: Some(name.to_string()), ..entry(label, affix, flag::CUSTOM) }));
        }
        let rank = |v: &Val| match v {
            Val::Num(n) => (*n, String::new()),
            other => (0.0, other.as_str().unwrap_or("").to_string()),
        };
        found.sort_by(|a, b| {
            let (x, y) = (rank(a.0.get("type")), rank(b.0.get("type")));
            let tier = |e: &Val| e.get(tier_key).as_num().unwrap_or(0.0);
            y.0.total_cmp(&x.0).then_with(|| y.1.cmp(&x.1)).then(tier(b.0).total_cmp(&tier(a.0))).then_with(|| a.1.cmp(b.1))
        });
        found.into_iter().map(|(_, _, e)| e).collect()
    }

    fn emotions(&self, data: &ItemData) -> Vec<Entry> {
        let radius = self.base.as_ref().and_then(|b| b.sub_type.as_deref()).is_some_and(|s| s.contains("Radius"));
        let base = self.base_name.as_deref().unwrap_or("");
        let (Some(colour), Some(pool)) = (["Ruby", "Emerald", "Sapphire", "Diamond"].into_iter().find(|c| base.contains(c)), data.pool("Jewel")) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (_, emotion) in data.rest.get("emotions").entries().filter(|(_, e)| e.get("radiusJewel").truthy() == radius) {
            let (name, tier) = (emotion.get("name").as_str().unwrap_or(""), emotion.get("tierLevel").as_num().unwrap_or(0.0));
            for affix in emotion.get("mods").get(colour).entries().filter_map(|(_, id)| pool.get(id.as_str()?)) {
                let label = format!("{name} ^8[{}] ({})", label(affix), affix.kind.as_deref().unwrap_or(""));
                found.push((tier, name, entry(label, affix, flag::CUSTOM)));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(a.1)).then_with(|| a.2.affix.id.cmp(&b.2.affix.id)));
        found.into_iter().map(|(_, _, e)| e).collect()
    }

    fn rune_influenced(&self, data: &ItemData) -> Vec<Entry> {
        let Some(pool) = &self.affixes else {
            return Vec::new();
        };
        let (broad, specific) = self.augment_types();
        let influences = data.rest.get("runeInfluences");
        let tags = [influences.get(&specific), influences.get(&broad)].into_iter().find(|t| t.is_table()).map(Val::strings).unwrap_or_default();
        let mut found = Vec::new();
        for tag in &tags {
            let named = |a: &Affix| a.weight_key.iter().zip(&a.weight_val).any(|(k, w)| k == tag && *w > 0.0);
            found.extend(pool.values().filter(|a| named(a) && self.spawn_weight(a, &[tag], &[], None) > 0.0));
        }
        found.sort_by(|a, b| whole_stat_order(a, b));
        found.into_iter().map(|a| entry(bracketed(&a.affix, a), a, flag::CUSTOM)).collect()
    }

    fn desecrated_mods(&self, data: &ItemData) -> Vec<Entry> {
        const TAGS: [&str; 4] = ["ulaman_mod", "amanamu_mod", "kurgal_mod", "unveiled_mod"];
        let special = data.pool("Desecrated").into_iter().flat_map(|p| p.values());
        let mut special: Vec<&Arc<Affix>> =
            special.filter(|a| a.mod_tags.iter().any(|t| TAGS.contains(&t.as_str())) && self.spawn_weight(a, &[], &[], None) > 0.0).collect();
        special.sort_by(|a, b| whole_stat_order(a, b));
        let own = self.affixes.as_deref();
        let mut normal: Vec<&Arc<Affix>> = own.into_iter().flat_map(|p| self.normal(p, "Prefix").chain(self.normal(p, "Suffix"))).collect();
        normal.sort_by(|a, b| whole_stat_order(a, b));
        let shown = |a: &Arc<Affix>| entry(format!("{} ({}) (Desecrated)", bracketed(&a.affix, a), kind(a)), a, flag::DESECRATED);
        let special = special.into_iter().map(|a| Entry { desecrated_only: true, ..shown(a) });
        special.chain(normal.into_iter().map(|a| entry(bracketed(&a.affix, a), a, flag::DESECRATED))).collect()
    }

    fn bloodmarked(&self, data: &ItemData) -> Vec<Entry> {
        let pool = data.pool("Bloodmarked").into_iter().flat_map(|p| p.values());
        let mut found: Vec<&Arc<Affix>> = pool.filter(|a| self.spawn_weight(a, &[], &[], None) > 0.0).collect();
        found.sort_by(|a, b| whole_stat_order(a, b));
        let mut out = Vec::new();
        for affix in found {
            let Some(names) = affix.lines.first().and_then(|l| named_values(data, l)) else {
                out.push(entry(bracketed(&affix.affix, affix), affix, flag::FRACTURED));
                continue;
            };
            for line in names {
                let mut own = Affix::new(&affix.id, &affix.raw);
                own.lines[0] = line;
                out.push(entry(bracketed(&own.affix, &own), &Arc::new(own), flag::FRACTURED));
            }
        }
        out
    }

    fn bench_crafts(&self, data: &ItemData) -> Vec<Entry> {
        let mut used = BTreeSet::new();
        if let Some(pool) = &self.affixes {
            for suffix in [false, true] {
                let slots = self.affix_list(suffix).slots.iter().take(self.affix_limit_of(suffix));
                used.extend(slots.filter_map(|s| pool.get(&s.mod_id)).map(|a| a.group.as_str()));
            }
        }
        let crafts = data.rest.get("masterMods").items().iter().enumerate();
        let own = crafts.filter(|(_, c)| c.get("types").get(self.kind()).truthy() && !used.contains(c.get("group").as_str().unwrap_or("")));
        let mut found: Vec<Arc<Affix>> = own.map(|(at, c)| Arc::new(Affix::new(&format!("{at:05}"), c))).collect();
        found.sort_by(|a, b| side_then_id(a, b));
        found.iter().map(|a| entry(format!("{} ^8({})", label(a), kind(a)), a, flag::CRAFTED)).collect()
    }

    fn named_side<'a>(&self, found: impl Iterator<Item = &'a Arc<Affix>>) -> Vec<Entry> {
        let mut found: Vec<&Arc<Affix>> = found.collect();
        found.sort_by(|a, b| side_then_id(a, b));
        found.into_iter().map(|a| entry(format!("{} ({})", label(a), kind(a)), a, flag::CUSTOM)).collect()
    }

    fn table_side(&self, data: &ItemData, table: &str, fits: impl Fn(&Affix) -> bool) -> Vec<Entry> {
        let all: Vec<Arc<Affix>> = data.rest.get(table).entries().map(|(id, raw)| Arc::new(Affix::new(id, raw))).collect();
        self.named_side(all.iter().filter(|a| fits(a)))
    }

    fn drop_only(&self, data: &ItemData, table: &str, pool: &str) -> Vec<Entry> {
        let Some(base) = &self.base else {
            return Vec::new();
        };
        let own = base.sub_type.as_ref().map(|s| format!("{}: {s}", base.kind));
        let fits = |list: &Val| list.items().iter().filter_map(Val::as_str).any(|c| c == base.kind || Some(c) == own.as_deref());
        let ids = data.rest.get(table).entries().filter(|(_, list)| fits(list)).map(|(id, _)| id);
        self.named_side(ids.filter_map(|id| data.pool(pool)?.get(id)))
    }

    fn eldritch_implicits(&self, kind: &str, on: u32) -> Vec<Entry> {
        let Some(pool) = &self.affixes else {
            return Vec::new();
        };
        let presence = |a: &Affix| if a.group.contains("PinnaclePresence") { 2 } else { i32::from(a.group.contains("UniquePresence")) };
        let trailing = |a: &Affix| a.id.len() - a.id.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let tail = |a: &Affix| a.id[a.id.len() - trailing(a)..].parse::<u64>().unwrap_or(0);
        let mut groups: BTreeMap<String, Vec<&Arc<Affix>>> = BTreeMap::new();
        for affix in pool.values().filter(|a| a.is(kind) && self.spawn_weight(a, &[], &[], None) > 0.0) {
            groups.entry(affix.group.replace("PinnaclePresence", "").replace("UniquePresence", "")).or_default().push(affix);
        }
        let mut groups: Vec<Vec<&Arc<Affix>>> = groups.into_values().collect();
        for list in &mut groups {
            let first = |a: &Affix| a.stat_order.first().copied().unwrap_or(0.0);
            list.sort_by(|a, b| presence(a).cmp(&presence(b)).then(first(a).total_cmp(&first(b))).then(tail(a).cmp(&tail(b))).then_with(|| a.id.cmp(&b.id)));
        }
        groups.sort_by(|a, b| stat_order_then_level(a[0], b[0]));
        groups.into_iter().flatten().map(|a| entry(label(a), a, on)).collect()
    }

    fn vestigial_implicits(&self, data: &ItemData) -> Vec<Entry> {
        let Some(pool) = data.pool("Vestigial") else {
            return Vec::new();
        };
        let own = self.title.as_deref().unwrap_or("").to_ascii_lowercase();
        let fits = |title: &str| {
            let title = title.to_ascii_lowercase();
            title != own && data.unique_titled(&title).and_then(|u| u.base.as_ref()).is_some_and(|b| b.kind == self.kind())
        };
        let ids = data.rest.get("vestigialModMappings").entries().filter(|(_, title)| title.as_str().is_some_and(fits));
        ids.filter_map(|(id, _)| pool.get(id)).map(|a| entry(label(a), a, flag::VESTIGIAL)).collect()
    }
}

pub(super) fn implicit_sources(data: &ItemData, item: &Item) -> Option<Vec<Source>> {
    let kind = item.kind();
    let plain = matches!(item.rarity.as_str(), "NORMAL" | "MAGIC" | "RARE");
    let allowed = !matches!(kind, "Tincture" | "Graft" | "Viscera") && (item.corruptible || !matches!(kind, "Flask" | "Jewel") && plain) && !item.implicits_locked;
    if data.is_poe2() || !allowed {
        return None;
    }
    let mut out = Vec::new();
    let title = item.title.as_deref().unwrap_or("").to_ascii_lowercase();
    if item.rarity == "UNIQUE" && data.rest.get("vestigialUniqueBaseTypes").get(kind).truthy() {
        if let Some(unique) = data.unique_titled(&title) {
            if unique.source.is_none() || title == "stasis prison" {
                out.push(Source { id: "VESTIGIAL", label: "Vestigial" });
            }
        }
    }
    if !item.is_unique() && ARMOUR_TYPES.contains(&kind) {
        if item.influences[6] {
            out.push(Source { id: "EXARCH", label: "Searing Exarch" });
        }
        if item.influences[7] {
            out.push(Source { id: "EATER", label: "Eater of Worlds" });
        }
    }
    Some(out)
}

pub(super) fn sources(data: &ItemData, item: &Item) -> Vec<Source> {
    let source = |id, label| Source { id, label };
    let kind = item.kind();
    let mut out = Vec::new();
    if data.is_poe2() {
        if !item.crafted {
            out.extend([source("PREFIX", "Prefix"), source("SUFFIX", "Suffix")]);
        }
        let mut more = vec![source("ESSENCE", "Essence"), source("DESECRATED", "Desecrated"), source("RUNEINFLUENCED", "Rune-Influenced"), source("BLOODMARKED", "Bloodmarked")];
        if kind == "Jewel" {
            more.push(source("EMOTION", "Emotion"));
        }
        out.extend(more.into_iter().filter(|s| !entries(data, item, s.id).is_empty()));
        return out;
    }
    if !matches!(kind, "Tincture" | "Graft") {
        if kind != "Jewel" {
            out.push(source("MASTER", "Crafting Bench"));
        }
        if !matches!(kind, "Jewel" | "Flask") {
            out.extend([source("ESSENCE", "Essence"), source("VEILED", "Veiled"), source("BEASTCRAFT", "Beastcraft")]);
        }
        if ARMOUR_TYPES.contains(&kind) {
            out.push(source("NECROPOLIS", "Necropolis"));
        }
        if !item.cluster.is_table() && kind != "Flask" {
            out.extend([source("FOSSIL", "Fossil"), source("DELVE", "Delve Drop-restricted"), source("INCURSION", "Incursion Drop-restricted")]);
        }
        if !item.crafted {
            out.extend([source("PREFIX", "Prefix"), source("SUFFIX", "Suffix")]);
        }
    }
    if let Some(only) = item.rare_like.as_ref().map(|r| r.raw.get("supportsCustomModifiers")).filter(|v| v.is_table()) {
        out.retain(|s| only.has(s.id));
    }
    out.retain(|s| !entries(data, item, s.id).is_empty());
    out
}

pub(super) fn entries(data: &ItemData, item: &Item, source: &str) -> Vec<Entry> {
    let spawns = |a: &Affix| item.spawn_weight(a, &[], &[], None) > 0.0;
    match source {
        "PREFIX" => item.sided("Prefix"),
        "SUFFIX" => item.sided("Suffix"),
        "ESSENCE" => item.essences(data),
        "EMOTION" => item.emotions(data),
        "RUNEINFLUENCED" => item.rune_influenced(data),
        "DESECRATED" => item.desecrated_mods(data),
        "BLOODMARKED" => item.bloodmarked(data),
        "MASTER" => item.bench_crafts(data),
        "VEILED" => item.table_side(data, "veiledMods", spawns),
        "BEASTCRAFT" => item.table_side(data, "beastCraft", |_| true),
        "NECROPOLIS" => {
            let tag = |k: &str| item.base.as_ref().is_some_and(|b| b.tag(&k.replace("necropolis_", "")));
            let weight = |a: &Affix| a.weight_key.iter().position(|k| tag(k)).and_then(|at| a.weight_val.get(at)).copied().unwrap_or(0.0);
            item.table_side(data, "necropolisMods", |a| weight(a) > 0.0)
        }
        "FOSSIL" => item.named_side(item.affixes.iter().flat_map(|p| p.values()).filter(|a| is_delve(a) && spawns(a))),
        "DELVE" => item.drop_only(data, "delveDrop", "Delve"),
        "INCURSION" => item.drop_only(data, "incursionDrop", "Explicit"),
        "EXARCH" => item.eldritch_implicits("Exarch", flag::EXARCH),
        "EATER" => item.eldritch_implicits("Eater", flag::EATER),
        "VESTIGIAL" => item.vestigial_implicits(data),
        _ => Vec::new(),
    }
}

pub(super) fn listed(data: &ItemData, item: &Item, source: &Value, implicit: bool) -> Result<Vec<Entry>, String> {
    let known = if implicit { implicit_sources(data, item).ok_or("this item takes no implicit modifiers")? } else { sources(data, item) };
    match known.iter().find(|s| source == s.id) {
        Some(source) => Ok(entries(data, item, source.id)),
        None if source == "CUSTOM" => Ok(Vec::new()),
        None => Err(format!("this item takes no {} modifiers", as_text(source).unwrap_or_else(|| "nil".into()))),
    }
}

pub(super) fn plain_label(text: &str) -> String {
    let text = gsub(text, "%^x%x%x%x%x%x%x", "");
    let text = gsub(&text, "%^%d", "");
    gsub(&text, "%s%s+", " \u{b7} ").into_owned()
}

fn vaal_mods(data: &ItemData) -> impl Iterator<Item = &Arc<Affix>> {
    let named = |a: &&Arc<Affix>| a.mod_tags.iter().any(|t| t == "mutatedunique_vaal") && a.lines.first().is_some_and(|l| l.bytes().any(|b| b.is_ascii_alphabetic()));
    data.pool("Exclusive").into_iter().flat_map(|p| p.values()).filter(named)
}

pub(super) fn options(data: &ItemData, item: &Item, params: &Value) -> Result<Value, String> {
    if params["source"] == "VAAL" {
        let mut rows: Vec<(String, &str, String)> = vaal_mods(data)
            .map(|a| {
                let label = a.lines.join(" / ");
                (label.trim_start_matches(|c: char| !c.is_ascii_alphabetic()).to_string(), a.id.as_str(), label)
            })
            .collect();
        rows.sort();
        let rows: Vec<Value> = rows.iter().map(|(_, id, label)| json!({ "id": id, "label": label, "level": null })).collect();
        return Ok(json!({ "total": rows.len(), "options": rows }));
    }
    let query = as_text(&params["query"]).unwrap_or_default().to_ascii_lowercase();
    let words: Vec<&str> = query.split_ascii_whitespace().collect();
    let mut rows = Vec::new();
    for (at, entry) in listed(data, item, &params["source"], params["implicit"] == true)?.iter().enumerate() {
        let label = plain_label(&entry.label);
        let lower = label.to_ascii_lowercase();
        if words.iter().all(|w| lower.contains(w)) {
            rows.push(json!({ "id": (at + 1).to_string(), "label": label, "level": super::from_val(entry.affix.raw.get("level")) }));
        }
    }
    Ok(json!({ "total": rows.len(), "options": rows }))
}

fn picked(data: &ItemData, item: &Item, params: &Value, implicit: bool) -> Result<Entry, String> {
    let at = as_number(&params["modId"]).and_then(|n| (n as usize).checked_sub(1));
    let found = at.and_then(|at| listed(data, item, &params["source"], implicit).map(|list| list.get(at).cloned()).transpose()).transpose()?;
    let named = |e: &Entry| as_text(&params["label"]).is_none_or(|l| l == plain_label(&e.label));
    found.filter(named).ok_or_else(|| "the modifier list changed; pick it again".into())
}

fn single_line(value: &Value) -> Result<String, String> {
    let line = value.as_str().filter(|t| !t.trim().is_empty() && !t.contains(['\r', '\n', '{', '}']));
    line.map(str::to_string).ok_or_else(|| "enter one modifier line without item-text metadata".into())
}

pub(super) fn add_implicit(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    if params["source"].is_null() {
        let line = single_line(&params["text"])?;
        implicit_sources(data, item).ok_or("this item takes no implicit modifiers")?;
        item.implicit_lines.push(ModLine { line, flags: flag::CUSTOM, ..Default::default() });
        return Ok(());
    }
    let entry = picked(data, item, params, true)?;
    let mut at = None;
    if entry.flags & (flag::EXARCH | flag::EATER) != 0 {
        at = item.implicit_lines.iter().position(|l| l.is(entry.flags));
    } else if entry.flags & flag::VESTIGIAL != 0 {
        item.implicit_lines.clear();
    }
    for (i, line) in entry.affix.lines.iter().enumerate() {
        let line = ModLine { line: line.clone(), mod_tags: entry.affix.mod_tags.clone(), flags: entry.flags, ..Default::default() };
        match at.and_then(|at| item.implicit_lines.get_mut(at + i)) {
            Some(slot) => *slot = line,
            None => item.implicit_lines.push(line),
        }
    }
    Ok(())
}

pub(super) fn add_modifier(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let range = Some(data.default_range);
    if params["source"].is_null() {
        let line = single_line(&params["text"])?;
        item.explicit_lines.push(ModLine { line, flags: flag::CUSTOM, range, ..Default::default() });
        return Ok(());
    }
    let entry = picked(data, item, params, false)?;
    let also = if params["source"] == "DESECRATED" || params["source"] == "BLOODMARKED" { flag::CUSTOM } else { 0 };
    let line = |line: &String| ModLine { line: line.clone(), mod_tags: entry.affix.mod_tags.clone(), flags: entry.flags | also, range, ..Default::default() };
    item.explicit_lines.extend(entry.affix.lines.iter().map(line));
    Ok(())
}

pub(super) fn add_vaal(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let affix = vaal_mods(data).find(|a| params["modId"] == a.id.as_str()).filter(|_| item.rarity == "UNIQUE").ok_or("unknown Vaal modifier")?;
    let mut at = item.explicit_lines.len();
    if !params["replaces"].is_null() {
        at = as_number(&params["replaces"]).and_then(|n| (n as usize).checked_sub(1)).filter(|i| *i < item.explicit_lines.len()).ok_or("unknown modifier")?;
        item.explicit_lines.remove(at);
    }
    let added = affix.lines.iter().map(|line| {
        // The middle of a roll from minus to plus is 0, which reads as no modifier.
        let range = match line.contains("(-") {
            true if line.contains("reduced") || line.contains("slower") => 0.0,
            true => 1.0,
            false => data.default_range,
        };
        ModLine { line: line.clone(), mod_tags: affix.mod_tags.clone(), flags: flag::MUTATED, range: Some(range), ..Default::default() }
    });
    item.explicit_lines.splice(at..at, added);
    item.corrupted = true;
    Ok(())
}

fn editable(poe2: bool, item: &Item, section: &str, line: &ModLine) -> bool {
    !line.is(flag::RUNE) && !(item.crafted && section == "explicit" && !line.is(flag::CUSTOM) && (poe2 || !line.is(flag::CRAFTED)))
}

fn ranged(line: &ModLine) -> bool {
    line.extra.is_none() && is_match(&line.line, RANGE)
}

pub(super) fn edit_line(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let section = params["section"].as_str().unwrap_or("");
    let list = match section {
        "implicit" => &item.implicit_lines,
        "enchant" => &item.enchant_lines,
        "explicit" => &item.explicit_lines,
        _ => return Err("unknown modifier".into()),
    };
    let at = as_number(&params["index"]).and_then(|n| (n as usize).checked_sub(1)).filter(|i| list.get(*i).is_some_and(|l| !l.is(flag::RUNE))).ok_or("unknown modifier")?;
    if !editable(data.is_poe2(), item, section, &list[at]) {
        return Err("edit generated modifiers through the affix controls".into());
    }
    let text = if params["text"].is_null() { None } else { Some(single_line(&params["text"])?) };
    let range = params["range"].as_f64().filter(|r| ranged(&list[at]) && (0.0..=1.0).contains(r));
    if range.is_none() && !params["range"].is_null() {
        return Err("invalid modifier roll".into());
    }
    let list = match section {
        "implicit" => &mut item.implicit_lines,
        "enchant" => &mut item.enchant_lines,
        _ => &mut item.explicit_lines,
    };
    if params["remove"] == true {
        list.remove(at);
        return Ok(());
    }
    let line = &mut list[at];
    if let Some(text) = text {
        line.line = text;
    }
    if !params["disabled"].is_null() {
        line.set(flag::DISABLED, params["disabled"] == true);
    }
    line.range = range.or(line.range);
    Ok(())
}

pub(super) fn set_sockets(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let limit = rune_limit(data.is_poe2(), item);
    let count = as_number(&params["count"]).filter(|c| c.fract() == 0.0 && *c >= 0.0 && *c <= limit).ok_or("invalid rune socket count")?;
    item.socket_count = count as usize;
    item.update_runes(data);
    Ok(())
}

fn rune_limit(poe2: bool, item: &Item) -> f64 {
    item.base.as_ref().filter(|_| poe2).and_then(|b| b.raw.get("socketLimit").as_num()).unwrap_or(0.0)
}

fn source_rows(list: &[Source]) -> Value {
    list.iter().map(|s| json!({ "id": s.id, "label": s.label })).collect()
}

impl Bench {
    pub(super) fn customization(&self, data: &ItemData, item: &Item, params: &Value) -> Value {
        let poe2 = data.is_poe2();
        let mut rows = Vec::new();
        for (section, list) in [("implicit", &item.implicit_lines), ("enchant", &item.enchant_lines), ("explicit", &item.explicit_lines)] {
            for (at, line) in list.iter().enumerate().filter(|(_, l)| editable(poe2, item, section, l)) {
                rows.push(json!({
                    "section": section,
                    "index": at + 1,
                    "text": line.line,
                    "disabled": line.is(flag::DISABLED),
                    "range": if ranged(line) { number(line.range.unwrap_or(data.default_range)) } else { Value::Null },
                    "parsed": line.extra.is_none() && !line.mods().is_empty(),
                }));
            }
        }
        let limit = rune_limit(poe2, item);
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.into(), value);
        put("raw", item.text(data).into());
        put("quality", number(item.quality.unwrap_or(0.0)));
        put("canQuality", can_have_quality(poe2, item).into());
        put("itemLevel", number(item.item_level.unwrap_or(1.0)));
        put("corrupted", item.corrupted.into());
        put("runeSocketLimit", number(limit));
        put("affixes", self.affix_rows(data, item));
        put("runes", super::runes::show(data, item));
        put("variants", super::variants::show(data, item));
        put("catalyst", super::special::catalyst(poe2, item));
        put("modifiers", rows.into());
        put("shape", super::special::shape(data, item));
        put("crucible", self.crucible(data, item));
        put("anoints", self.anoints(item, poe2, params["withNodes"] == true));
        put("corruptions", corruptions(data, item));
        put("sanctify", super::special::sanctify(data, item));
        put("vaalModifiers", (poe2 && item.rarity == "UNIQUE").into());
        put("enchantable", super::special::enchants(data, item, params)["available"].clone());
        put("canCopyAnoints", can_anoint(item).into());
        put("canCopyAugments", (limit > 0.0).into());
        put("modifierSources", source_rows(&sources(data, item)));
        put("implicitSources", implicit_sources(data, item).map_or(Value::Null, |list| source_rows(&list)));
        out.into()
    }
}

