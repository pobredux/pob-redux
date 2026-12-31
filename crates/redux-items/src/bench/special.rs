use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::affixes::label;
use super::bases::{cluster_skills, craft_cluster};
use super::{as_number, as_text, from_val, lines, maybe, number, Bench};
use crate::data::{Affix, ItemData, Pool};
use crate::item::{flag, Item, ModLine, Socket, INFLUENCES};
use crate::pattern::{capture, gsub};
use crate::range::{apply_range, Range};
use crate::val::Val;

const SOCKET_COLOURS: [&str; 5] = ["R", "G", "B", "W", "A"];
const CRUCIBLE_NODES: usize = 5;
const CATALYST_NAMES: [&str; 13] = [
    "Flesh (Life)",
    "Neural (Mana)",
    "Carapace (Defense)",
    "Uul-Netol's (Physical)",
    "Xoph's (Fire)",
    "Tul's (Cold)",
    "Esh's (Lightning)",
    "Chayula's (Chaos)",
    "Reaver (Attack)",
    "Sibilant (Caster)",
    "Skittering (Speed)",
    "Adaptive (Attribute)",
    "Necrotic (Minion)",
];
const SECTIONS: [&str; 2] = ["implicit", "explicit"];

fn section<'a>(item: &'a mut Item, name: &str) -> &'a mut Vec<ModLine> {
    if name == "implicit" {
        &mut item.implicit_lines
    } else {
        &mut item.explicit_lines
    }
}

fn rolled(data: &ItemData, line: &ModLine, corrupted: Option<f64>) -> String {
    apply_range(data, &line.line, &Range::One(line.range.unwrap_or(data.default_range)), line.value_scalar.or(Some(1.0)), corrupted)
}

pub(super) fn sanctify(data: &ItemData, item: &Item) -> Value {
    let mut rows = Vec::new();
    for (name, list) in SECTIONS.into_iter().zip([&item.implicit_lines, &item.explicit_lines]) {
        for (at, line) in list.iter().enumerate() {
            let shown = rolled(data, line, None);
            if !line.is(flag::ENCHANT | flag::RUNE) && !line.line.starts_with("Grants Skill") && rolled(data, line, Some(2.0)) != shown {
                rows.push(json!({ "section": name, "index": at + 1, "line": shown, "current": number(line.corrupted_range.unwrap_or(1.0)) }));
            }
        }
    }
    json!({
        "available": data.is_poe2() && item.rarity == "RARE" && !item.corrupted && !item.mirrored,
        "sanctified": item.sanctified,
        "lines": rows,
    })
}

fn roll_value(roll: &Value) -> Option<f64> {
    roll["value"].as_f64().filter(|v| (0.78..=1.22).contains(v))
}

pub(super) fn set_sanctified(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let info = sanctify(data, item);
    if info["available"] != true {
        return Err("only a rare item that is not corrupted or mirrored can be sanctified".into());
    }
    let known: BTreeSet<(String, usize)> = info["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l["section"].as_str()?.to_string(), l["index"].as_u64()? as usize)))
        .collect();
    let mut rolls = BTreeMap::new();
    for roll in params["rolls"].as_array().into_iter().flatten() {
        let key = (as_text(&roll["section"]).unwrap_or_default(), as_number(&roll["index"]).unwrap_or(0.0) as usize);
        let value = roll_value(roll).filter(|_| known.contains(&key)).ok_or("invalid sanctified roll")?;
        rolls.insert(key, value);
    }
    let remove = params["remove"] == true;
    for key in known {
        let value = rolls.get(&key).copied().filter(|v| !remove && *v != 1.0);
        if let Some(line) = section(item, &key.0).get_mut(key.1 - 1) {
            line.corrupted_range = value;
        }
    }
    item.sanctified = !remove;
    Ok(())
}

pub(super) fn shape(data: &ItemData, item: &Item) -> Value {
    let influences: Vec<Value> = INFLUENCES.iter().zip(item.influences).map(|((key, name), on)| json!({ "key": key, "name": name, "on": on })).collect();
    let sockets: Vec<Value> = item
        .sockets
        .iter()
        .map(|s| if data.is_poe2() { json!({ "group": s.group }) } else { json!({ "colour": s.color.to_string(), "group": s.group }) })
        .collect();
    let cluster = item.cluster.is_table().then(|| {
        let skills: Vec<Value> = cluster_skills(item, false).iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        let most = item.cluster.get("maxNodes");
        json!({
            "skills": skills,
            "skill": item.cluster_skill,
            "nodeCount": item.cluster_node_count.map_or_else(|| from_val(most), number),
            "minNodes": from_val(item.cluster.get("minNodes")),
            "maxNodes": from_val(most),
        })
    });
    let limit = item.base.as_ref().filter(|_| !data.is_poe2()).and_then(|b| b.raw.get("socketLimit").as_num()).unwrap_or(0.0);
    json!({
        "canBeInfluenced": item.can_be_influenced,
        "influences": influences,
        "sockets": sockets,
        "socketLimit": number(limit),
        "colours": SOCKET_COLOURS,
        "abyssalSocketCount": item.abyssal_socket_count,
        "cluster": cluster,
    })
}

pub(super) fn set_shape(data: &ItemData, item: &mut Item, params: &Value) {
    if let Some(keys) = params["influences"].as_array() {
        item.influences = [false; 8];
        let known = keys.iter().filter_map(|k| INFLUENCES.iter().position(|(own, _)| k == own));
        for at in known.take(2).collect::<Vec<_>>() {
            item.influences[at] = true;
        }
    }
    if let Some(sockets) = params["sockets"].as_array() {
        let limit = item.base.as_ref().and_then(|b| b.raw.get("socketLimit").as_num()).unwrap_or(0.0) as usize;
        item.sockets = sockets
            .iter()
            .take(limit)
            .map(|s| {
                let colour = as_text(&s["colour"]).unwrap_or_else(|| "W".into()).to_ascii_uppercase();
                let color = if SOCKET_COLOURS.contains(&colour.as_str()) { colour.chars().next().unwrap_or('W') } else { 'W' };
                Socket { color, group: as_number(&s["group"]).unwrap_or(0.0).max(0.0) as u32 }
            })
            .collect();
    }
    let (skill, count) = (&params["clusterSkill"], &params["clusterNodeCount"]);
    if !item.cluster.is_table() || skill.is_null() && count.is_null() {
        return;
    }
    if let Some(skill) = as_text(skill) {
        item.cluster_skill = Some(skill).filter(|s| item.cluster.get("skills").has(s));
    }
    if !count.is_null() {
        let limit = |key: &str| item.cluster.get(key).as_num().unwrap_or(1.0);
        item.cluster_node_count = Some(as_number(count).unwrap_or(limit("maxNodes")).min(limit("maxNodes")).max(limit("minNodes")));
    }
    if !item.is_unique() {
        craft_cluster(data, item);
    }
}

fn enchantments<'a>(data: &'a ItemData, item: &Item) -> &'a Val {
    let all = data.rest.get("enchantments");
    let Some(base) = &item.base else {
        return all.get("");
    };
    if base.has("flask") {
        return all.get(if base.sub_type.as_deref() == Some("Utility") { "UtilityFlask" } else { "Flask" });
    }
    all.get(&base.kind)
}

fn enchant_slots(item: &Item) -> usize {
    1 + usize::from(item.extra_enchants)
}

pub(super) fn enchants(data: &ItemData, item: &Item, params: &Value) -> Value {
    let table = enchantments(data, item);
    if !table.is_table() {
        return json!({ "available": false, "bySkill": false, "skills": [], "sources": [], "lines": [], "current": [], "slots": 1 });
    }
    let known: Vec<&str> = data.rest.get("enchantmentSource").items().iter().filter_map(|s| s.get("name").as_str()).collect();
    let by_skill = !known.iter().any(|name| table.has(name));
    let skills: Vec<&str> = if by_skill { table.entries().map(|(name, _)| name).collect() } else { Vec::new() };
    let mut skill = as_text(&params["skill"]);
    if by_skill && !skill.as_deref().is_some_and(|s| table.has(s)) {
        skill = skills.first().map(|s| s.to_string());
    }
    let scope = if by_skill { table.get(skill.as_deref().unwrap_or("")) } else { table };
    let sources: Vec<&str> = known.into_iter().filter(|name| scope.has(name)).collect();
    let source = as_text(&params["source"]).filter(|s| scope.has(s)).or_else(|| sources.first().map(|s| s.to_string()));
    let options = source.as_deref().map_or_else(Vec::new, |s| scope.get(s).strings());
    json!({
        "available": !sources.is_empty() || !skills.is_empty(),
        "bySkill": by_skill,
        "skills": skills,
        "skill": skill,
        "sources": sources,
        "source": source,
        "lines": options,
        "current": lines(&item.enchant_lines),
        "slots": enchant_slots(item),
    })
}

pub(super) fn set_enchant(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let info = enchants(data, item, params);
    if info["available"] != true {
        return Err("this item has no enchantments".into());
    }
    let remove = params["remove"] == true;
    let most = if remove { item.enchant_lines.len() } else { enchant_slots(item) };
    let slot = as_number(&params["slot"]).unwrap_or(1.0);
    if slot.fract() != 0.0 || slot < 1.0 || slot > most as f64 {
        return Err("invalid enchantment slot".into());
    }
    let mut at = slot as usize - 1;
    if remove {
        item.enchant_lines.remove(at);
        return Ok(());
    }
    let line = params["line"].as_str().filter(|line| info["lines"].as_array().is_some_and(|all| all.iter().any(|l| l == line))).ok_or("invalid enchantment")?;
    at = at.min(item.enchant_lines.len());
    let crafted = |line: &str| ModLine { line: line.to_string(), flags: flag::CRAFTED, ..Default::default() };
    if let Some(pair) = crate::pattern::find(line, "([^/]+)/([^/]+)") {
        item.enchant_lines = vec![crafted(pair.cap(0)), crafted(pair.cap(1))];
        return Ok(());
    }
    if enchant_slots(item) == 1 {
        item.enchant_lines.truncate(1);
    }
    if at < item.enchant_lines.len() {
        item.enchant_lines.remove(at);
    }
    item.enchant_lines.insert(at, crafted(line));
    Ok(())
}

fn crucible_pool(data: &ItemData) -> Pool {
    data.rest.get("crucible").entries().map(|(id, raw)| (id.to_string(), std::sync::Arc::new(Affix::new(id, raw)))).collect()
}

fn locations(affix: &Affix) -> Vec<usize> {
    affix.raw.get("nodeLocation").items().iter().filter_map(|n| n.as_num()).map(|n| n as usize).collect()
}

impl Bench {
    /// "Allocates 12345" reads as the passive's name once the tree is known.
    fn crucible_line(&self, line: &str) -> String {
        let named = || {
            line.contains("Allocates").then_some(())?;
            self.node_names.get(&capture(line, "%d+")?.parse().ok()?)
        };
        named().map_or_else(|| line.to_string(), |name| format!("Allocates {name}"))
    }

    pub(super) fn crucible(&self, data: &ItemData, item: &Item) -> Value {
        if data.is_poe2() {
            return json!({ "available": false, "nodes": [], "selected": [] });
        }
        let on_item: BTreeSet<&str> = item.crucible_lines.iter().map(|l| l.line.as_str()).collect();
        let mut nodes: Vec<Vec<(bool, String, Value)>> = vec![Vec::new(); CRUCIBLE_NODES];
        let mut selected = vec![String::new(); CRUCIBLE_NODES];
        for (id, affix) in crucible_pool(data).iter().filter(|(_, a)| item.can_have(data, a, &[])) {
            let shown: Vec<String> = affix.lines.iter().map(|l| self.crucible_line(l)).collect();
            let places = locations(affix);
            for place in &places {
                if let Some(list) = place.checked_sub(1).and_then(|i| nodes.get_mut(i)) {
                    let kind = affix.kind.as_deref();
                    let row = json!({ "id": id, "label": shown.join(" / "), "tier": from_val(affix.raw.get("tier")), "type": kind });
                    list.push((kind != Some("Spawn"), id.clone(), row));
                }
            }
            if !shown.is_empty() && shown.iter().take(2).all(|l| on_item.contains(l.as_str())) {
                let place = match places.as_slice() {
                    [first, second, ..] if first.checked_sub(1).and_then(|i| selected.get(i)).is_some_and(|s| !s.is_empty()) => Some(*second),
                    [first, ..] => Some(*first),
                    [] => None,
                };
                if let Some(slot) = place.and_then(|p| p.checked_sub(1)).and_then(|i| selected.get_mut(i)) {
                    *slot = id.clone();
                }
            }
        }
        let nodes: Vec<Vec<Value>> = nodes
            .into_iter()
            .map(|mut list| {
                list.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
                list.into_iter().map(|(_, _, row)| row).collect()
            })
            .collect();
        json!({
            "available": item.base.as_ref().is_some_and(|b| b.has("weapon")),
            "nodes": nodes,
            "selected": selected,
            "count": CRUCIBLE_NODES,
        })
    }

    pub(super) fn set_crucible(&self, data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
        if data.is_poe2() {
            return Err("this game has no crucible mods".into());
        }
        let chosen = params["selected"].as_array().ok_or("params.selected is required")?;
        if chosen.len() > CRUCIBLE_NODES || !item.base.as_ref().is_some_and(|b| b.has("weapon")) {
            return Err("invalid crucible tree".into());
        }
        let pool = crucible_pool(data);
        let mut added = Vec::new();
        for (at, id) in chosen.iter().enumerate().filter(|(_, id)| **id != "") {
            let affix = id.as_str().and_then(|id| pool.get(id)).filter(|a| item.can_have(data, a, &[]) && locations(a).contains(&(at + 1))).ok_or("invalid crucible node")?;
            let line = |l: &String| ModLine { line: self.crucible_line(l), mod_tags: affix.mod_tags.clone(), flags: flag::CRUCIBLE, ..Default::default() };
            added.extend(affix.lines.iter().map(line));
        }
        item.crucible_lines = added;
        Ok(())
    }

    pub(super) fn anoints(&self, item: &Item, poe2: bool, with_nodes: bool) -> Value {
        let anointable = can_anoint(item);
        let nodes: Vec<Value> = if anointable && with_nodes {
            let mut found: Vec<_> = self.anoints.iter().filter(|n| !n.recipe.is_empty()).collect();
            found.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
            found.iter().map(|n| json!({ "id": n.id, "name": n.name, "stats": n.stats, "recipe": n.recipe, "allocated": self.allocated.contains(&n.id) })).collect()
        } else {
            Vec::new()
        };
        json!({ "anointable": anointable, "current": anointed(item, poe2), "slots": anoint_slots(item), "nodes": nodes })
    }

    pub(super) fn set_anoint(&self, item: &mut Item, params: &Value) -> Result<(), String> {
        if !can_anoint(item) {
            return Err("this item cannot be anointed".into());
        }
        let node = match as_number(&params["nodeId"]) {
            None if params["nodeId"].is_null() => None,
            id => {
                let known = self.anoints.iter().find(|n| Some(f64::from(n.id)) == id);
                Some(known.ok_or_else(|| format!("unknown anoint node {}", as_text(&params["nodeId"]).unwrap_or_default()))?)
            }
        };
        let slot = as_number(&params["slot"]).unwrap_or(1.0);
        if slot.fract() != 0.0 || slot < 1.0 || slot > anoint_slots(item) as f64 {
            return Err("invalid anoint slot".into());
        }
        let at = slot as usize - 1;
        if at < item.enchant_lines.len() {
            item.enchant_lines.remove(at);
        }
        if let Some(node) = node {
            let line = ModLine { line: format!("Allocates {}", node.name), flags: flag::ENCHANT, ..Default::default() };
            item.enchant_lines.insert(at.min(item.enchant_lines.len()), line);
        }
        Ok(())
    }
}

pub(super) fn can_anoint(item: &Item) -> bool {
    item.can_be_anointed || item.base.as_ref().is_some_and(|b| b.kind == "Amulet")
}

fn anoint_slots(item: &Item) -> usize {
    let enchants = item.enchant_lines.len();
    (2..=1 + usize::from(item.extra_enchants)).rev().find(|n| enchants >= n - 1).unwrap_or(1)
}

pub(super) fn anointed(item: &Item, poe2: bool) -> Vec<String> {
    let all: Vec<&Vec<ModLine>> =
        if poe2 { vec![&item.enchant_lines] } else { vec![&item.enchant_lines, &item.scourge_lines, &item.implicit_lines, &item.explicit_lines, &item.crucible_lines] };
    let blight = !poe2 && item.base.as_ref().is_some_and(|b| b.sub_type.as_deref() == Some("Blightcore"));
    all.into_iter()
        .flatten()
        .filter_map(|l| match crate::pattern::find(&l.line, "Allocates ([a-zA-Z ]+)") {
            Some(found) => l.line.get(found.start + "Allocates ".len()..).map(str::to_string),
            None if blight => l.line.to_ascii_lowercase().strip_prefix("1 added passive skill is ").filter(|n| !n.is_empty()).map(str::to_string),
            None => None,
        })
        .collect()
}

pub(super) fn corruption_mods(data: &ItemData) -> Option<&Pool> {
    data.pool("Corruption").or_else(|| data.pool("Corrupted")).map(|p| &**p)
}

fn is_glimpse(item: &Item) -> bool {
    item.title.as_deref() == Some("Glimpse of Chaos") && item.base.as_ref().is_some_and(|b| b.kind == "Helmet")
}

fn corruption_list<'a>(data: &'a ItemData, item: &Item, kind: &str) -> Vec<&'a Affix> {
    let mut out: Vec<&Affix> = corruption_mods(data)
        .into_iter()
        .flat_map(|p| p.values())
        .map(|a| &**a)
        .filter(|a| a.is(kind) && (kind == "SpecialCorrupted" || item.spawn_weight(a, &[], &[], None) > 0.0))
        .collect();
    out.sort_by(|a, b| label(a).cmp(&label(b)).then_with(|| a.id.cmp(&b.id)));
    out
}

pub(super) fn corruptions(data: &ItemData, item: &Item) -> Value {
    let glimpse = is_glimpse(item);
    let rows = |kind: &str| -> Vec<Value> {
        corruption_list(data, item, kind).iter().map(|a| json!({ "id": a.id, "label": label(a), "group": from_val(a.raw.get("group")) })).collect()
    };
    let ranges: Vec<Value> = if item.is_unique() {
        let changed = |l: &ModLine| rolled(data, l, Some(2.0)) != l.line && item.line_active(data.is_poe2(), l);
        let row = |(at, l): (usize, &ModLine)| changed(l).then(|| json!({ "index": at + 1, "line": l.line, "current": number(l.corrupted_range.unwrap_or(1.0)) }));
        item.explicit_lines.iter().enumerate().filter_map(row).collect()
    } else {
        Vec::new()
    };
    json!({
        "corruptible": item.corruptible,
        "corrupted": item.corrupted,
        "enchantNum": if glimpse { 8 } else { 2 },
        "mods": rows("Corrupted"),
        "specialMods": if glimpse { rows("SpecialCorrupted") } else { Vec::new() },
        "ranges": ranges,
    })
}

pub(super) fn corrupt(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    if !item.corruptible && !item.corrupted {
        return Err("this item cannot be corrupted".into());
    }
    let glimpse = is_glimpse(item);
    let mut allowed = corruption_list(data, item, "Corrupted");
    if glimpse {
        allowed.extend(corruption_list(data, item, "SpecialCorrupted"));
    }
    let wanted = params["modIds"].as_array().map_or(&[][..], Vec::as_slice);
    if wanted.len() > if glimpse { 8 } else { 2 } {
        return Err("too many corruption implicits".into());
    }
    let mut groups = BTreeSet::new();
    let mut added: Vec<(f64, ModLine)> = Vec::new();
    for id in wanted {
        let affix = allowed.iter().find(|a| *id == a.id.as_str()).ok_or("invalid corruption modifier")?;
        if affix.raw.has("group") && !groups.insert(affix.group.as_str()) {
            return Err("duplicate corruption group".into());
        }
        for (at, line) in affix.lines.iter().enumerate() {
            let line = if affix.mod_tags.is_empty() { line.clone() } else { format!("{{tags:{}}}{line}", affix.mod_tags.join(",")) };
            added.push((affix.stat_order.get(at).copied().unwrap_or(0.0), ModLine { line, flags: flag::ENCHANT, ..Default::default() }));
        }
    }
    let known = corruptions(data, item);
    let known: Vec<u64> = known["ranges"].as_array().into_iter().flatten().filter_map(|r| r["index"].as_u64()).collect();
    let mut rolls = Vec::new();
    for roll in params["ranges"].as_array().into_iter().flatten() {
        let index = as_number(&roll["index"]).map(|i| i as u64).filter(|i| known.contains(i)).ok_or("invalid corruption roll")?;
        rolls.push((index as usize - 1, roll_value(roll).ok_or("invalid corruption roll")?));
    }
    item.corrupted = true;
    if !added.is_empty() {
        added.sort_by(|a, b| a.0.total_cmp(&b.0));
        item.enchant_lines.retain(|l| l.line.contains("Allocates "));
        item.enchant_lines.splice(0..0, added.into_iter().map(|(_, l)| l));
    }
    for (at, value) in rolls {
        if let Some(line) = item.explicit_lines.get_mut(at) {
            line.corrupted_range = Some(value).filter(|v| *v != 1.0);
        }
    }
    Ok(())
}

pub(super) fn catalyst(poe2: bool, item: &Item) -> Value {
    let kind = item.base.as_ref().map_or("", |b| b.kind.as_str());
    let tagged = item.crafted || item.has_mod_tags;
    let usable = tagged && (matches!(kind, "Amulet" | "Ring") || poe2 && (kind == "Jewel" || item.can_have_catalyst));
    json!({
        "usable": usable,
        "names": CATALYST_NAMES,
        "catalyst": item.catalyst.unwrap_or(0),
        "quality": maybe(Some(item.catalyst_quality.unwrap_or(0.0))),
    })
}

pub(super) fn can_have_quality(poe2: bool, item: &Item) -> bool {
    item.base.as_ref().is_some_and(|b| b.has("quality") || !poe2 && ["weapon", "armour", "flask", "tincture"].iter().any(|k| b.has(k)))
}

pub(super) fn set_props(poe2: bool, item: &mut Item, params: &Value) {
    let given = |key: &str| Some(&params[key]).filter(|v| !v.is_null());
    if let Some(quality) = given("quality").filter(|_| can_have_quality(poe2, item)) {
        item.quality = Some(as_number(quality).unwrap_or(0.0).clamp(0.0, 50.0));
    }
    if let Some(level) = given("itemLevel") {
        item.item_level = Some(as_number(level).unwrap_or(1.0).clamp(1.0, 100.0));
    }
    if let Some(corrupted) = given("corrupted") {
        item.corrupted = corrupted == true;
    }
    if let Some(catalyst) = given("catalyst") {
        let chosen = as_number(catalyst).unwrap_or(0.0).clamp(0.0, CATALYST_NAMES.len() as f64) as usize;
        item.catalyst = Some(chosen);
        if chosen > 0 && item.catalyst_quality.is_none() {
            item.catalyst_quality = Some(if item.name.contains("Breach Ring") { 50.0 } else { 20.0 });
        }
    }
    if let Some(quality) = given("catalystQuality") {
        item.catalyst_quality = Some(as_number(quality).unwrap_or(0.0).clamp(0.0, 100.0));
    }
}

/// Crafting rebuilds the affix lines and would drop their sanctified or corrupted rolls.
pub(super) fn recraft(data: &ItemData, item: &mut Item) {
    let key = |line: &str| gsub(line, "[%d%.]+", "#").into_owned();
    let rolls: BTreeMap<String, f64> = item.explicit_lines.iter().filter_map(|l| Some((key(&l.line), l.corrupted_range?))).collect();
    item.craft(data);
    for line in &mut item.explicit_lines {
        line.corrupted_range = line.corrupted_range.or_else(|| rolls.get(&key(&line.line)).copied());
    }
}
