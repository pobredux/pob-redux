use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::affixes::{default_level, group, label, Families, LISTS};
use super::{as_number, as_text, from_val, lines, maybe, number, Bench, Fit};
use crate::data::{Affix, Base, ItemData};
use crate::item::{flag, AffixSlot, Item, ModLine};
use crate::range::Range;
use crate::val::Val;

#[derive(Clone, Copy)]
pub(super) struct Listed<'a> {
    pub base: &'a Arc<Base>,
    pub name: &'a str,
    pub kind: &'a str,
    label: &'a Val,
}

const UNCRAFTABLE_CLUSTER_SKILLS: [&str; 3] = ["affliction_strength", "affliction_dexterity", "affliction_intelligence"];

pub(super) fn types(data: &ItemData) -> Vec<&str> {
    data.rest.get("baseTypes").items().iter().filter_map(Val::as_str).collect()
}

pub(super) fn listed<'a>(data: &'a ItemData, kind: &'a str) -> Vec<Listed<'a>> {
    data.rest
        .get("baseLists")
        .get(kind)
        .items()
        .iter()
        .filter_map(|e| Some(Listed { base: data.bases.get(e.get("id").as_str()?)?, name: e.get("name").as_str()?, kind, label: e.get("label") }))
        .collect()
}

fn in_family(kind: &str, wanted: &str) -> bool {
    kind == wanted || kind.split_once(':').is_some_and(|(family, _)| family == wanted)
}

impl<'a> Listed<'a> {
    pub fn unlisted(base: &'a Arc<Base>, name: &'a str, kind: &'a str, label: &'a Val) -> Self {
        Listed { base, name, kind, label }
    }

    pub fn id(&self, poe2: bool) -> &str {
        if poe2 {
            &self.base.id
        } else {
            self.name
        }
    }
}

pub(super) fn find<'a>(data: &'a ItemData, kind: &Value, name: &Value) -> Result<Listed<'a>, String> {
    let (Some(kind), Some(name)) = (as_text(kind), as_text(name)) else {
        return Err("params.type and params.baseName are required".into());
    };
    let (mut known, mut named) = (false, None);
    for own in types(data).into_iter().filter(|t| in_family(t, &kind)) {
        known = true;
        for entry in listed(data, own) {
            if data.is_poe2() && entry.base.id == name {
                return Ok(entry);
            }
            if named.is_none() && entry.name.eq_ignore_ascii_case(&name) {
                named = Some(entry);
            }
        }
    }
    named.ok_or_else(|| {
        if known {
            format!("unknown base {name} in type {kind}; see list_bases")
        } else {
            format!("unknown item type {kind}; see list_bases")
        }
    })
}

pub(super) fn magic_at_most(base: &Base) -> bool {
    base.has("flask") || matches!(base.kind.as_str(), "Charm" | "Tincture") || base.kind == "Jewel" && base.sub_type.as_deref() == Some("Charm")
}

/// A new item of a base, as PoB's crafting window makes it.
pub(super) fn craft(data: &ItemData, entry: Listed, rarity: Option<&str>, title: Option<&str>, range: Option<f64>) -> Item {
    let base = entry.base;
    let poe2 = data.is_poe2();
    let mut rarity = rarity.unwrap_or("RARE");
    if magic_at_most(base) && rarity == "RARE" {
        rarity = "MAGIC";
    }
    if base.kind == "Transcendent Limb" {
        rarity = "NORMAL";
    }
    let mut item = Item {
        name: entry.name.to_string(),
        base: Some(base.clone()),
        base_name: Some(entry.name.to_string()),
        kind: Some(base.kind.clone()),
        quality: base.has("quality").then_some(0.0),
        crafted: rarity == "MAGIC" || rarity == "RARE",
        rarity: rarity.to_string(),
        ..Default::default()
    };
    if matches!(rarity, "RARE" | "UNIQUE") {
        item.title = Some(title.filter(|t| !t.trim().is_empty()).unwrap_or("New Item").to_string());
    }
    if poe2 && (base.has("weapon") || base.has("armour") || base.is_caster_weapon()) {
        item.socket_count = base.raw.get("socketLimit").as_num().unwrap_or(0.0) as usize;
    }
    let tags = base.raw.get("implicitModTypes").items();
    item.implicit_lines = base
        .implicit_lines()
        .enumerate()
        .map(|(at, line)| ModLine { range, mod_tags: tags.get(at).map(Val::strings).unwrap_or_default(), ..ModLine::from_text(data, line) })
        .collect();
    let variants = base.raw.get("variantList").strings();
    if !variants.is_empty() {
        item.variants = Some(variants);
        item.variant = Some(1);
    }
    if base.kind == "Jewel" && base.sub_type.as_deref() == Some("Radius") {
        item.jewel_radius_label = Some("Small".into());
    }
    item.normalise_quality(data);
    item.reread(data);
    item
}

pub(super) fn cluster_skills(item: &Item, craftable: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = item
        .cluster
        .get("skills")
        .entries()
        .filter(|(id, _)| !craftable || !UNCRAFTABLE_CLUSTER_SKILLS.contains(id))
        .map(|(id, skill)| (id.to_string(), skill.get("name").as_str().unwrap_or(id).to_string()))
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The tree reads a cluster jewel's skill and passive count from these enchants.
pub(super) fn craft_cluster(data: &ItemData, item: &mut Item) {
    let own = item.cluster_skill.clone().filter(|s| item.cluster.get("skills").has(s));
    let Some(skill) = own.or_else(|| cluster_skills(item, true).into_iter().next().map(|(id, _)| id)) else {
        return;
    };
    let limit = |key: &str| item.cluster.get(key).as_num().unwrap_or(1.0);
    let (least, most) = (limit("minNodes"), limit("maxNodes"));
    let count = item.cluster_node_count.unwrap_or(least).max(least).min(most);
    let mut added = vec![format!("Adds {} Passive Skills", crate::number::text(count))];
    match item.cluster.get("size").as_str() {
        Some("Large") => added.push("2 Added Passive Skills are Jewel Sockets".into()),
        Some("Medium") => added.push("1 Added Passive Skill is a Jewel Socket".into()),
        _ => {}
    }
    added.push(item.cluster.get("skills").get(&skill).get("enchant").strings().join("\n"));
    item.cluster_skill = Some(skill);
    item.cluster_node_count = Some(count);
    item.enchant_lines = added.into_iter().map(|line| ModLine { line, flags: flag::CRAFTED, ..Default::default() }).collect();
    item.reread(data);
}

pub(super) fn choose_cluster(data: &ItemData, item: &mut Item, skill: &Value, passives: &Value) -> Result<(), String> {
    if !item.cluster.is_table() {
        if skill.is_null() && passives.is_null() {
            return Ok(());
        }
        return Err(format!("{} is not a cluster jewel", item.base_name.as_deref().unwrap_or("")));
    }
    if let Some(wanted) = as_text(skill) {
        let skills = cluster_skills(item, true);
        let Some((id, _)) = skills.iter().rfind(|(id, name)| id.eq_ignore_ascii_case(&wanted) || name.eq_ignore_ascii_case(&wanted)) else {
            let names: Vec<&str> = skills.iter().map(|(_, name)| name.as_str()).collect();
            return Err(format!("no cluster skill \"{wanted}\" on {}. Skills: {}", item.base_name.as_deref().unwrap_or(""), names.join(", ")));
        };
        item.cluster_skill = Some(id.clone());
    }
    if !passives.is_null() {
        item.cluster_node_count = as_number(passives);
    }
    craft_cluster(data, item);
    Ok(())
}

fn cluster_summary(item: &Item) -> Value {
    if !item.cluster.is_table() {
        return Value::Null;
    }
    let skill = item.cluster_skill.as_deref().unwrap_or("");
    let skills: Vec<Value> = cluster_skills(item, true).iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    json!({
        "skill": skill,
        "skillName": from_val(item.cluster.get("skills").get(skill).get("name")),
        "passives": maybe(item.cluster_node_count),
        "minPassives": from_val(item.cluster.get("minNodes")),
        "maxPassives": from_val(item.cluster.get("maxNodes")),
        "enchants": lines(&item.enchant_lines),
        "skills": skills,
    })
}

pub(super) fn requested(data: &ItemData, params: &Value) -> Result<Item, String> {
    let entry = find(data, &params["type"], &params["baseName"])?;
    let mut item = craft(data, entry, params["rarity"].as_str(), params["title"].as_str(), None);
    if item.cluster.is_table() {
        craft_cluster(data, &mut item);
    }
    Ok(item)
}

pub(super) fn short_by(attributes: Option<[f64; 3]>, needs: Option<[f64; 3]>) -> Value {
    let (Some(have), Some(needs)) = (attributes, needs) else {
        return Value::Null;
    };
    let short: Vec<String> = ["Str", "Dex", "Int"]
        .iter()
        .zip(have.iter().zip(&needs))
        .filter(|(_, (have, need))| need > have)
        .map(|(name, (have, need))| format!("{name} {}/{}", have.trunc(), need.trunc()))
        .collect();
    if short.is_empty() {
        Value::Null
    } else {
        short.join(", ").into()
    }
}

pub(super) fn level_cap(params: &Value) -> Option<f64> {
    as_number(&params["maxLevel"]).filter(|l| *l != 0.0)
}

impl Bench {
    pub(super) fn craft_bases(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let slot = as_text(&params["slot"]);
        if let Some(slot) = slot.as_deref().filter(|s| self.slot(s).is_none()) {
            return Err(format!("unknown slot {slot}"));
        }
        let (mut kinds, mut no_rare, mut bases) = (Vec::new(), Vec::new(), Map::new());
        for kind in types(data) {
            let all = listed(data, kind);
            let rows: Vec<Value> = all
                .iter()
                .filter(|e| slot.as_deref().is_none_or(|s| self.fits(data, Fit::plain(e.base, e.name), s)))
                .map(|e| json!({ "id": e.id(data.is_poe2()), "name": e.name, "label": from_val(e.label), "subType": e.base.sub_type }))
                .collect();
            if rows.is_empty() {
                continue;
            }
            kinds.push(kind);
            bases.insert(kind.into(), rows.into());
            if all.first().is_some_and(|e| magic_at_most(e.base)) {
                no_rare.push(kind);
            }
        }
        Ok(json!({ "types": kinds, "bases": bases, "noRare": no_rare }))
    }

    pub(super) fn list_bases(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let Some(wanted) = as_text(&params["type"]) else {
            return Ok(json!({ "types": types(data), "bases": [], "total": 0 }));
        };
        let query = as_text(&params["query"]).map(|q| q.to_ascii_lowercase());
        let limit = as_number(&params["limit"]).unwrap_or(60.0) as usize;
        let cap = level_cap(params);
        let (mut rows, mut total, mut hidden) = (Vec::new(), 0, 0);
        for kind in types(data).into_iter().filter(|t| in_family(t, &wanted)) {
            for entry in listed(data, kind) {
                if query.as_ref().is_some_and(|q| !entry.name.to_ascii_lowercase().contains(q.as_str())) {
                    continue;
                }
                if cap.is_some_and(|cap| entry.base.level.unwrap_or(0.0) > cap) {
                    hidden += 1;
                    continue;
                }
                total += 1;
                if rows.len() < limit {
                    rows.push(self.base_row(entry));
                }
            }
        }
        if total == 0 && hidden == 0 && !data.rest.get("baseLists").has(&wanted) {
            return Err(format!("unknown item type {wanted}; valid types: {}", types(data).join(", ")));
        }
        Ok(json!({ "truncated": total > rows.len(), "bases": rows, "total": total, "levelCap": maybe(cap), "hiddenByLevel": hidden }))
    }

    fn base_row(&self, entry: Listed) -> Value {
        let (base, raw) = (entry.base, &entry.base.raw);
        let req = raw.get("req");
        let needs = req.is_table().then_some([base.str_req, base.dex_req, base.int_req]);
        let own = |key: &str| from_val(req.get(key));
        let mut row = json!({
            "type": entry.kind,
            "name": entry.name,
            "req": if req.is_table() { json!({ "level": own("level"), "str": own("str"), "dex": own("dex"), "int": own("int") }) } else { Value::Null },
            "short_by": short_by(self.attributes, needs),
            "implicit": from_val(raw.get("implicit")),
            "sockets": from_val(raw.get("socketLimit")),
        });
        let weapon = raw.get("weapon");
        if weapon.is_table() {
            let stat = |key: &str| from_val(weapon.get(key));
            let mut shown = Map::new();
            for (name, key) in [("physMin", "PhysicalMin"), ("physMax", "PhysicalMax"), ("attackRate", "AttackRateBase"), ("critChance", "CritChanceBase")] {
                if weapon.has(key) {
                    shown.insert(name.into(), stat(key));
                }
            }
            shown.insert("range".into(), stat("Range"));
            row["weapon"] = shown.into();
        }
        let armour = raw.get("armour");
        if armour.is_table() {
            let stat = |key: &str| from_val(armour.get(key));
            row["armour"] = json!({ "armour": stat("Armour"), "evasion": stat("Evasion"), "energyShield": stat("EnergyShield") });
        }
        row
    }

    pub(super) fn list_affixes(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let entry = find(data, &params["type"], &params["baseName"])?;
        let mut item = craft(data, entry, Some("RARE"), Some("Pool"), None);
        choose_cluster(data, &mut item, &params["clusterSkill"], &Value::Null)?;
        let level = as_number(&params["itemLevel"]).unwrap_or(default_level(data));
        item.item_level = Some(level);
        let query = as_text(&params["query"]).map(|q| q.to_ascii_lowercase());
        let mut out = json!({ "base": entry.name, "itemLevel": number(level) });
        if item.affixes.is_none() {
            for (key, value) in [("prefixes", json!([])), ("suffixes", json!([])), ("prefixLimit", json!(0)), ("suffixLimit", json!(0))] {
                out[key] = value;
            }
            return Ok(out);
        }
        out["type"] = entry.base.kind.as_str().into();
        out["query"] = query.clone().into();
        out["cluster"] = cluster_summary(&item);
        for (name, kind, suffix) in LISTS {
            let own = &name[..6];
            let rows = pool_rows(data, &item, kind, level, query.as_deref());
            let total = if query.is_some() { pool_rows(data, &item, kind, level, None).len() } else { rows.len() };
            out[format!("{own}Limit")] = number(item.affix_list(suffix).limit.unwrap_or(item.affix_limit / 2.0));
            out[format!("{own}FamiliesTotal")] = total.into();
            out[name] = rows.into();
        }
        Ok(out)
    }

    pub(super) fn craft_rare(&self, data: &ItemData, params: &Value) -> Result<(Item, Value), String> {
        let entry = find(data, &params["type"], &params["baseName"])?;
        let range = as_number(&params["range"]).unwrap_or(1.0).clamp(0.0, 1.0);
        let mut item = craft(data, entry, Some("RARE"), params["title"].as_str(), Some(range));
        if item.affixes.is_none() {
            return Err(format!("{} cannot carry affixes", entry.name));
        }
        choose_cluster(data, &mut item, &params["clusterSkill"], &params["clusterPassives"])?;
        let level = as_number(&params["itemLevel"]).unwrap_or(default_level(data));
        item.item_level = Some(level);
        let mut chosen = Vec::new();
        let mut used = Families::default();
        let mut tags: Vec<String> = item.cluster_tag().into_iter().collect();
        for (name, kind, suffix) in LISTS {
            let wanted: Vec<String> = params[name].as_array().into_iter().flatten().filter_map(as_text).collect();
            let limit = item.affix_limit_of(suffix);
            if wanted.len() > limit {
                return Err(format!("{} takes at most {limit} {name}", entry.name));
            }
            for (at, wanted) in wanted.iter().enumerate() {
                let affix = resolve_affix(data, &item, level, kind, wanted, &used, &tags)?;
                used.add(data, &affix);
                tags.extend(affix.raw.get("tags").strings());
                let slots = &mut item.affix_list_mut(suffix).slots;
                if slots.len() <= at {
                    slots.resize(at + 1, AffixSlot::none());
                }
                slots[at] = AffixSlot { mod_id: affix.id.clone(), range: Some(Range::One(range)), flags: 0 };
                chosen.push(json!({ "slot": kind, "modId": affix.id, "group": from_val(affix.raw.get("group")), "level": from_val(affix.raw.get("level")), "text": label(&affix) }));
            }
        }
        item.craft(data);
        if let Some(runes) = params["runes"].as_array().filter(|_| item.socket_count > 0) {
            let valid: Vec<String> = super::runes::choices(data, &item).iter().map(|c| c.name.to_string()).collect();
            for (at, rune) in runes.iter().take(item.socket_count).enumerate() {
                let rune = as_text(rune).unwrap_or_default();
                let own = valid.iter().find(|v| v.eq_ignore_ascii_case(&rune)).ok_or_else(|| format!("rune {rune} does not fit {}", entry.name))?;
                super::runes::put(&mut item, at, own.clone());
            }
            item.update_runes(data);
        }
        item.reread(data);
        let needs = &item.requirements;
        let out = json!({
            "ok": true,
            "name": item.name,
            "base": entry.name,
            "itemLevel": number(level),
            "requirements": { "level": maybe(needs.level), "str": number(needs.str), "dex": number(needs.dex), "int": number(needs.int) },
            "affixes": chosen,
            "mods": lines(&item.explicit_lines),
            "cluster": cluster_summary(&item),
            "raw": item.raw,
        });
        Ok((item, out))
    }

    /// What the character lacks to wear an item, read after the item changed its attributes.
    pub fn requirement_warnings(&self, item: &Item, with_level: bool) -> Vec<String> {
        let have = self.attributes.unwrap_or_default();
        let needs = [item.requirements.str, item.requirements.dex, item.requirements.int];
        let level = item.requirements.level.filter(|l| with_level && *l > self.level);
        let level = level.map(|l| format!("requires character level {} (build is level {})", l.trunc(), self.level.trunc()));
        let short = |((name, need), have): ((&str, f64), f64)| (need > have).then(|| format!("requires {} {name} (have {})", need.trunc(), have.trunc()));
        level.into_iter().chain(["Str", "Dex", "Int"].into_iter().zip(needs).zip(have).filter_map(short)).collect()
    }
}

fn pool_rows(data: &ItemData, item: &Item, kind: &str, level: f64, query: Option<&str>) -> Vec<Value> {
    let Some(pool) = &item.affixes else {
        return Vec::new();
    };
    let mut best: std::collections::BTreeMap<&str, (&Arc<Affix>, usize)> = Default::default();
    for affix in item.craftable(data, pool, Some(kind), level) {
        let named = |q: &str| label(affix).to_ascii_lowercase().contains(q) || affix.group.to_ascii_lowercase().contains(q);
        if query.is_some_and(|q| !named(q)) {
            continue;
        }
        let entry = best.entry(group(affix)).or_insert((affix, 0));
        entry.1 += 1;
        if affix.level > entry.0.level {
            entry.0 = affix;
        }
    }
    best.into_iter()
        .map(|(group, (affix, tiers))| json!({ "group": group, "modId": affix.id, "affix": affix.affix, "label": label(affix), "level": number(affix.level), "tiers": tiers }))
        .collect()
}

fn resolve_affix(data: &ItemData, item: &Item, level: f64, kind: &str, wanted: &str, used: &Families, tags: &[String]) -> Result<Arc<Affix>, String> {
    let pool = item.affixes.as_ref().ok_or("this base cannot carry affixes")?;
    if let Some(exact) = pool.get(wanted).filter(|a| a.is(kind)) {
        if used.blocks(data, exact) {
            return Err(format!("{wanted} cannot roll beside a mod of the same family already on the item"));
        }
        return Ok(exact.clone());
    }
    let lower = wanted.to_ascii_lowercase();
    let named = pool.values().find(|a| a.is(kind) && a.affix.to_ascii_lowercase() == lower).map(|a| a.group.clone());
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let (mut best, mut blocked, mut families): (Option<&Arc<Affix>>, _, _) = (None, false, std::collections::BTreeSet::new());
    for affix in item.craftable(data, pool, Some(kind), level) {
        let own = group(affix);
        families.insert(own);
        if own.to_ascii_lowercase() != lower && named.as_deref() != Some(own) && !label(affix).to_ascii_lowercase().contains(&lower) {
            continue;
        }
        if used.blocks(data, affix) || item.spawn_weight(affix, &tags, &[], None) <= 0.0 {
            blocked = true;
        } else if best.is_none_or(|b| affix.level > b.level) {
            best = Some(affix);
        }
    }
    best.cloned().ok_or_else(|| {
        let used = if blocked { " (a mod already on the item excludes it)" } else { "" };
        let families: Vec<&str> = families.into_iter().collect();
        format!(
            "no {} matching \"{wanted}\" rolls on {} at item level {}{used}. {kind} families that do: {}",
            kind.to_ascii_lowercase(),
            item.base_name.as_deref().unwrap_or(""),
            level.trunc(),
            families.join(", ")
        )
    })
}
