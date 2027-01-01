use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::{as_number, as_text, from_val, Bench};
use crate::data::ItemData;
use crate::item::Item;
use crate::val::Val;

struct Entry<'a> {
    name: &'a str,
    slot: &'a str,
    kind: &'a str,
    raw: &'a Val,
    lines: Vec<String>,
    order: f64,
    level: f64,
}

#[derive(Clone)]
pub(super) struct Choice<'a> {
    pub name: &'a str,
    label: Option<String>,
    lines: Vec<String>,
    kind: Option<&'a str>,
    raw: Option<&'a Val>,
    pub bound: bool,
}

fn entries(data: &ItemData) -> Vec<Entry<'_>> {
    let mut out: Vec<Entry> = data
        .runes
        .iter()
        .flat_map(|(name, slots)| slots.iter().map(move |(slot, rune)| (name, slot, rune)))
        .map(|(name, slot, rune)| {
            let bonded = rune.bonded.as_ref();
            Entry {
                name,
                slot,
                kind: &rune.kind,
                raw: &rune.raw,
                lines: rune.lines.iter().cloned().chain(bonded.iter().flat_map(|(lines, _)| lines.iter().map(|l| format!("Bonded: {l}")))).collect(),
                order: rune.stat_order.first().or(bonded.and_then(|(_, orders)| orders.first())).copied().unwrap_or(0.0),
                level: rune.level,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (a.lines.len().cmp(&b.lines.len())).then(a.order.total_cmp(&b.order)).then(a.level.total_cmp(&b.level)).then(a.name.cmp(b.name)).then(a.slot.cmp(b.slot))
    });
    out
}

pub(super) fn choices<'a>(data: &'a ItemData, item: &Item) -> Vec<Choice<'a>> {
    let none = Choice { name: "None", label: Some("None".into()), lines: vec!["None".into()], kind: None, raw: None, bound: false };
    let mut out = vec![none];
    let Some(base) = &item.base else {
        return out;
    };
    let has = |name: &str| item.base_mods.iter().any(|m| &*m.name == name);
    let only = if has("SocketedSoulCoresOnly") {
        Some("SoulCore")
    } else if has("SocketedRunesOnly") {
        Some("Rune")
    } else {
        None
    };
    let (broad, specific) = item.augment_types();
    let jewellery = matches!(item.kind(), "Ring" | "Amulet" | "Belt");
    let shield = base.tag("shield");
    let all = entries(data);
    let direct: BTreeSet<&str> = all.iter().filter(|r| r.slot == specific).map(|r| r.name).collect();
    for rune in &all {
        let own = rune.slot == broad || rune.slot == specific;
        let core = !own && rune.kind == "SoulCore" && item.soul_core_types.contains(rune.slot) && !(shield && rune.slot == "shield" && direct.contains(rune.name));
        let allowed = only.is_none_or(|kind| rune.kind == kind)
            && (!item.is_unique() || rune.raw.get("canSocketInUniqueItems").truthy())
            && (!jewellery || rune.raw.get("canSocketInJewellery").truthy());
        if !(own || core) || !allowed {
            continue;
        }
        let label = rune.raw.strings().into_iter().next();
        match out.iter_mut().find(|c| c.name == rune.name) {
            Some(choice) => {
                choice.label = choice.label.take().or(label);
                choice.lines.extend(rune.lines.iter().cloned());
            }
            None => out.push(Choice {
                name: rune.name,
                label,
                lines: rune.lines.clone(),
                kind: Some(rune.kind),
                raw: Some(rune.raw),
                bound: rune.raw.get("isSocketBound").truthy(),
            }),
        }
    }
    for choice in &mut out {
        choice.label = choice.label.take().or_else(|| choice.lines.first().cloned());
    }
    out
}

fn rune_at(item: &Item, index: usize) -> &str {
    item.runes.get(index).map_or("None", String::as_str)
}

pub(super) fn show(data: &ItemData, item: &Item) -> Value {
    let runes: Vec<&str> = (0..item.socket_count).map(|i| rune_at(item, i)).collect();
    let options: Vec<Value> = if item.socket_count == 0 {
        Vec::new()
    } else {
        choices(data, item)
            .iter()
            .map(|c| {
                let level = c.raw.map_or(json!(1), |r| from_val(r.get("levelReq")));
                let limit = c.raw.map_or(Value::Null, |r| from_val(r.get("limit")));
                json!({ "name": c.name, "label": c.label, "lines": c.lines, "req": level, "type": c.kind, "limit": limit })
            })
            .collect()
    };
    json!({ "socketCount": item.socket_count, "runes": runes, "options": options })
}

pub(super) fn put(item: &mut Item, index: usize, name: String) {
    if item.runes.len() <= index {
        item.runes.resize(index + 1, "None".into());
    }
    item.runes[index] = name;
}

pub(super) fn set(data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
    let index = as_number(&params["index"]).filter(|i| i.fract() == 0.0 && *i >= 1.0 && *i <= item.socket_count as f64).ok_or("rune index out of range")?;
    let name = as_text(&params["name"]).unwrap_or_else(|| "None".into());
    if !choices(data, item).iter().any(|c| c.name == name) {
        return Err("rune is not compatible with this item".into());
    }
    put(item, index as usize - 1, name);
    item.update_runes(data);
    Ok(())
}

const BODY_SLOTS: [(&str, &str); 5] =
    [("Helmet Rune #1", "helmet"), ("Body Armour Rune #1", "body armour"), ("Body Armour Rune #2", "body armour"), ("Gloves Rune #1", "gloves"), ("Boots Rune #1", "boots")];

pub fn body_socket_names() -> impl Iterator<Item = &'static str> {
    BODY_SLOTS.iter().map(|(name, _)| *name)
}

/// The rune sockets of the body: `open` names the sockets the tree unlocked, `worn` the rune in each.
pub(super) fn body_runes(data: &ItemData, bench: &Bench) -> Value {
    let slots: Vec<Value> = BODY_SLOTS
        .iter()
        .filter(|_| data.is_poe2())
        .filter_map(|(name, kind)| {
            let worn = bench.body_sockets.get(*name)?;
            let mut options = vec![json!({ "name": "None", "lines": ["None"] })];
            options.extend(body_choices(data, kind).iter().map(|rune| {
                let lines: Vec<&String> = rune.lines.iter().filter(|l| !l.starts_with("Bonded:")).collect();
                json!({ "name": rune.name, "lines": lines })
            }));
            let (gear, index) = name.split_once(" Rune #").unwrap_or((name, "1"));
            Some(json!({ "slot": name, "gear": gear, "index": index.parse::<u32>().unwrap_or(1), "rune": worn, "options": options }))
        })
        .collect();
    json!({ "slots": slots })
}

/// The tooltip of a body rune above its comparison with the build.
pub fn body_rune_text(data: &ItemData, slot: &str, rune: &str) -> Option<Value> {
    let (_, kind) = BODY_SLOTS.iter().find(|(name, _)| *name == slot)?;
    let line = |size: u32, text: String| json!({ "size": size, "text": text, "center": false, "sep": false, "font": "VAR" });
    let mut lines = Vec::new();
    if rune != "None" {
        let choices = body_choices(data, kind);
        let found = choices.iter().find(|r| r.name == rune)?;
        lines.push(line(16, format!("^7{rune}")));
        if let Some(limit) = found.raw.get("limit").as_num() {
            lines.push(line(14, format!("^7Limited to: {}", limit.trunc())));
        }
        if found.level > 1.0 {
            lines.push(line(14, format!("^7Requires: Level {}", found.level.trunc())));
        }
        lines.extend(found.lines.iter().filter(|l| !l.starts_with("Bonded:")).map(|l| line(14, format!("^x8888FF{l}"))));
    }
    Some(json!({ "lines": lines, "header": null, "runic": false, "uniqueGem": false }))
}

fn body_choices<'a>(data: &'a ItemData, kind: &str) -> Vec<Entry<'a>> {
    let mut out = entries(data);
    out.retain(|r| r.raw.get("canSocketInChakraSlots").truthy() && !r.raw.get("isSocketBound").truthy() && (r.slot == kind || r.slot == "armour"));
    out
}

pub fn body_rune_fits(data: &ItemData, slot: &str, rune: &str) -> bool {
    BODY_SLOTS.iter().find(|(name, _)| *name == slot).is_some_and(|(_, kind)| rune == "None" || body_choices(data, kind).iter().any(|r| r.name == rune))
}

/// Takes every rune out of an item but those bound to it.
pub fn remove_runes(data: &ItemData, item: &mut Item) {
    let bound: Vec<&str> = choices(data, item).iter().filter(|c| c.bound).map(|c| c.name).collect();
    for rune in item.runes.iter_mut().filter(|rune| !bound.contains(&rune.as_str())) {
        *rune = "None".into();
    }
    item.update_runes(data);
}

impl Bench {
    /// PoB's "copy augments": the runes of the worn item, in the sockets the new one has or can take.
    pub(super) fn copy_augments(&self, data: &ItemData, item: &mut Item, slot: &str, overwrite: bool) {
        let Some(worn) = self.item_in(slot) else {
            return;
        };
        let limit = item.base.as_ref().and_then(|b| b.raw.get("socketLimit").as_num()).unwrap_or(0.0) as usize;
        let empty = item.runes.iter().all(|r| r == "None");
        if item.sockets.is_empty() && item.socket_count == 0 && limit == 0 || !(empty || overwrite) {
            return;
        }
        let mut wanted = worn.runes.iter().filter(|r| *r != "None");
        let modifiable = !(item.corrupted || item.mirrored || item.sanctified);
        if modifiable && item.socket_count < worn.socket_count {
            item.socket_count = item.socket_count.max(worn.socket_count.min(limit));
            item.runes.resize(item.socket_count.max(item.runes.len()), "None".into());
            item.update_runes(data);
        }
        let valid = choices(data, item);
        for index in 0..item.socket_count {
            if valid.iter().any(|c| c.name == rune_at(item, index) && c.bound) {
                continue;
            }
            let name = wanted.next().filter(|r| valid.iter().any(|c| c.name == *r));
            put(item, index, name.cloned().unwrap_or_else(|| "None".into()));
        }
        item.update_runes(data);
    }
}
