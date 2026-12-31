//! The Squire of PoE2 and the hired Mercenary of PoE1: what each wears, uses and deals.

use redux_core::{Build, Gem, ItemSet, Result};
use redux_data::display_stats::Answered;
use redux_data::words::MercenaryKind;
use redux_items::bench::Bench;
use redux_items::item::Item;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Map, Value};

use super::sidebar::Panel;
use super::skills::{Groups, ShownGroup};
use super::{wrong, Answer, Read};
use crate::saved_numbers::saved_numbers;

pub(super) const METHODS: &[(&str, Answer)] = &[("get_squire", get_squire), ("get_mercenary", get_mercenary)];

pub(crate) const SQUIRE: &str = "SquireCompanionPlayer";
pub(crate) const CALL_MERCENARY: &str = "CallMercenary";
pub(crate) const SQUIRE_SLOTS: [&str; 6] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots"];

const SQUIRE_STATS: [&str; 19] = [
    "Life", "Toughness", "EnergyShield", "Armour", "Evasion", "BlockChance", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int",
    "TotalDPS", "CombinedDPS", "AverageDamage", "Speed", "CritChance", "HitChance",
];
const MERCENARY_STATS: [&str; 14] = [
    "Life", "EnergyShield", "Mana", "Armour", "Evasion", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "TotalDPS", "CombinedDPS", "Speed",
    "CritChance", "HitChance",
];
/// PoB always has these for a minion, though its sidebar shows none of them.
const OF_EVERY_MINION: [&str; 10] = ["Mana", "Armour", "Evasion", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int"];
const MELEE: [&str; 13] = [
    "Claw", "Dagger", "Spear", "Flail", "Quarterstaff", "One Hand Axe", "One Hand Mace", "One Hand Sword", "Thrusting One Hand Sword", "Two Hand Axe",
    "Two Hand Mace", "Two Hand Sword", "Fishing Rod",
];
const UNIQUE_SLOTS: [(&str, &[&str]); 7] = [
    ("amulets", &["Amulet"]),
    ("belts", &["Belt"]),
    ("boots", &["Boots"]),
    ("gloves", &["Gloves"]),
    ("helmets", &["Helmet"]),
    ("rings", &["Ring 1", "Ring 2"]),
    ("weapons, shields and quivers", &["Weapon 1", "Weapon 2"]),
];
const NEVER_WORN: &str = "Kalandra's Touch";

pub(crate) fn squire_takes(class: &str, is_shield: bool, slot: &str) -> bool {
    match slot {
        "Weapon 2" if is_shield => true,
        "Weapon 1" | "Weapon 2" => MELEE.contains(&class),
        _ => class == slot,
    }
}

/// The slot of an item set that a companion's weapon lies in.
pub(crate) fn worn_key(set: &ItemSet, slot: &str) -> String {
    let ending = match set.weapon_set {
        2 => " Swap",
        3 => " Set 3",
        _ => "",
    };
    match slot.split_once(" Abyssal Socket ") {
        Some((holder, at)) if holder.starts_with("Weapon") => format!("{holder}{ending} Abyssal Socket {at}"),
        _ if slot.starts_with("Weapon") => format!("{slot}{ending}"),
        _ => slot.into(),
    }
}

fn title_of(set: &ItemSet) -> &str {
    if set.title.is_empty() { "Default" } else { &set.title }
}

fn gems_of<'b>(build: &'b Build, skill: &'static str) -> impl Iterator<Item = (usize, &'b Gem)> {
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    groups.iter().enumerate().flat_map(move |(index, group)| group.gems.iter().filter(move |gem| gem.skill_id == skill).map(move |gem| (index, gem)))
}

fn number_of(panel: &Panel, name: &str) -> Value {
    match panel.number(true, name) {
        Answered::Number(own) => json!(own),
        Answered::Is(own) => json!(own),
        Answered::Text(own) => json!(own),
        Answered::Nothing => {
            let own = panel.view().out.minion.as_deref().filter(|_| OF_EVERY_MINION.contains(&name));
            let known = own.map(|own| saved_numbers(panel.game(), own, None).player).unwrap_or_default();
            known.iter().find(|(own, _)| *own == name).map_or(Value::Null, |(_, value)| json!(value))
        }
    }
}

fn worn_on_character(bench: &Bench) -> FxHashSet<i64> {
    bench.slots.iter().map(|slot| slot.item).filter(|id| *id != 0).collect()
}

fn slot_row(slot: &str, item: Option<&Item>, options: Vec<i64>) -> Value {
    json!({
        "slot": slot,
        "label": null,
        "itemId": item.and_then(|own| own.id).unwrap_or(0),
        "itemName": item.map(|own| &own.name),
        "itemRarity": item.map(|own| &own.rarity),
        "nodeId": null,
        "weaponSet": null,
        "shown": true,
        "inactive": false,
        "active": null,
        "options": options,
    })
}

impl Read<'_> {
    fn item_set(&self, id: Option<u32>) -> Option<&ItemSet> {
        self.build.item_sets.iter().find(|set| Some(set.id) == id)
    }

    fn squire_set(&self) -> Option<&ItemSet> {
        let chosen = || gems_of(self.build, SQUIRE).filter_map(|(_, gem)| self.item_set(gem.skill_minion_item_set)).last();
        self.item_set(self.session.companion_set).or_else(chosen).or_else(|| {
            let used = super::loadouts::character_item_sets(self.build);
            self.build.item_sets.iter().find(|set| !used.contains(&set.id) && set.title.starts_with("Squire"))
        })
    }

    fn squire_stats(&self, build: &Build, groups: &Groups, set: Option<&ItemSet>) -> Result<Value> {
        let Some(shown) = groups.list.get(groups.main) else { return Ok(Value::Null) };
        let chosen = (shown.group.main_active_skill.max(1) as usize).min(shown.skills.len());
        let Some(skill) = chosen.checked_sub(1).map(|at| &shown.skills[at]).filter(|own| own.effect == SQUIRE) else { return Ok(Value::Null) };
        let panel = Panel::new(self, build)?;
        let Some(minion) = panel.view().base.minion.as_deref() else { return Ok(Value::Null) };
        let mut out: Map<String, Value> = SQUIRE_STATS.iter().map(|name| (name.to_string(), number_of(&panel, name))).collect();
        let effect = self.engine.skills().effects.get(&minion.base.skill.skill_id);
        let problem = match effect {
            _ if skill.socketed_skills == 0 => Some("No compatible socketed skills"),
            Some(effect) => self.companion_problem(build, set, effect, skill),
            None => None,
        };
        out.insert("level".into(), minion.base.level.into());
        out.insert("skill".into(), effect.filter(|_| problem.is_none()).map(|own| own.name.clone()).into());
        out.insert("problem".into(), problem.into());
        Ok(out.into())
    }
}

fn get_squire(read: &Read) -> Result<Value> {
    let bench = read.item_bench()?;
    let set = read.squire_set();
    let in_slot = |slot: &str| set.and_then(|set| set.slots.get(&worn_key(set, slot))).map(|id| i64::from(*id)).filter(|id| bench.items.contains_key(id));
    let held: FxHashMap<i64, &str> = SQUIRE_SLOTS.iter().filter_map(|slot| Some((in_slot(slot)?, *slot))).collect();
    let worn = worn_on_character(&bench);
    let takes = |item: &Item, slot: &str| item.base.as_deref().is_some_and(|base| squire_takes(item.kind(), base.tag("shield"), slot));
    let slots: Vec<Value> = SQUIRE_SLOTS
        .iter()
        .map(|slot| {
            let offered = |id: &&i64| match held.get(*id) {
                Some(own) => own == slot,
                None => !worn.contains(*id) && takes(&bench.items[*id], slot),
            };
            slot_row(slot, in_slot(slot).and_then(|id| bench.items.get(&id)), bench.order.iter().filter(offered).copied().collect())
        })
        .collect();
    let build = read.settled();
    let groups = read.groups(&build)?;
    let summon = gems_of(&build, SQUIRE).next();
    let group = summon.and_then(|(index, _)| groups.list.get(index));
    Ok(json!({
        "present": summon.is_some(),
        "group": summon.map(|(index, _)| index + 1),
        "level": summon.map(|(_, gem)| gem.level),
        "grantedBy": group.map_or(Ok(Value::Null), |own| read.granted_by(&groups, own.group))?,
        "slots": slots,
        "itemSet": set.map(|set| json!({ "id": set.id, "title": title_of(set) })),
        "isMainSkill": summon.is_some_and(|(index, _)| index == groups.main),
        "stats": read.squire_stats(&build, &groups, set)?,
    }))
}

fn is_ours(shown: &ShownGroup) -> bool {
    shown.group.mercenary
}

/// The slots that passives let a Mercenary wear unique items in.
fn unique_slots(lines: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for line in lines {
        let line = line.trim().to_ascii_lowercase();
        let Some(kind) = line.strip_prefix("your mercenary can equip unique ") else { continue };
        for slot in UNIQUE_SLOTS.iter().filter(|(own, _)| *own == kind).flat_map(|(_, slots)| *slots) {
            if !out.contains(slot) {
                out.push(*slot);
            }
        }
    }
    out
}

/// Why a Mercenary cannot wear an item in a slot.
pub(crate) fn why_not_worn(item: &Item, slot: &str, allowed: &[String]) -> Option<String> {
    if !item.is_unique() {
        return None;
    }
    if item.title.as_deref() == Some(NEVER_WORN) {
        return Some(format!("{NEVER_WORN} cannot be worn by a Mercenary"));
    }
    (!allowed.iter().any(|own| own == slot)).then(|| format!("your Mercenary needs a Luminary passive to wear a unique item in {slot}"))
}

/// The bench as if the character wore another item set.
pub(crate) fn bench_wearing(bench: &Bench, set: &ItemSet) -> Bench {
    let mut own = bench.clone();
    for slot in own.slots.iter_mut().filter(|slot| slot.node_id.is_none()) {
        slot.item = set.slots.get(&slot.name).map(|id| i64::from(*id)).filter(|id| own.items.contains_key(id)).unwrap_or(0);
    }
    own
}

impl Read<'_> {
    /// The gem that hires the Mercenary, with its group: the one in use, or else the first.
    fn hiring_gem<'b>(&self, groups: &'b Groups) -> (Option<(usize, &'b Gem)>, bool) {
        let used = groups.list.iter().filter(|own| !is_ours(own)).find_map(|own| {
            let skill = own.skills.iter().find(|skill| skill.effect == CALL_MERCENARY)?;
            Some((own.index, own.group.gems.get(skill.gem)?))
        });
        let first = || groups.list.iter().find_map(|own| own.group.gems.iter().find(|gem| gem.skill_id == CALL_MERCENARY).map(|gem| (own.index, gem)));
        (used.or_else(first), used.is_some())
    }

    fn mercenary_kind(&self) -> Result<Option<&MercenaryKind>> {
        let Some(id) = self.config_text("mercenaryBuild")? else { return Ok(None) };
        Ok(self.engine.words().mercenaries()?.iter().find(|kind| kind.id == id))
    }

    pub(super) fn mercenary_warnings(&self, groups: &Groups) -> Result<Vec<String>> {
        let used: Vec<&str> = groups.list.iter().filter(|own| is_ours(own)).flat_map(|own| &own.skills).map(|skill| skill.effect.as_str()).collect();
        if used.is_empty() {
            return Ok(Vec::new());
        }
        let Some(kind) = self.mercenary_kind()? else {
            return Ok(vec!["Your Mercenary has skills, but no Mercenary type is selected in the Configuration tab".into()]);
        };
        let mut unusable: Vec<&str> = Vec::new();
        for id in used.into_iter().filter(|id| !kind.skills.iter().any(|own| own == id)) {
            let name = self.engine.skills().effects.get(id).map_or(id, |own| own.name.as_str());
            if !unusable.contains(&name) {
                unusable.push(name);
            }
        }
        Ok((!unusable.is_empty()).then(|| format!("The {} Mercenary type can't use: {}", kind.name, unusable.join(", "))).into_iter().collect())
    }

    fn mercenary_slots(&self, set: &ItemSet, allowed: &[String]) -> Result<Vec<Value>> {
        let (data, bench) = (self.item_data()?, self.item_bench()?);
        let on_character = worn_on_character(&bench);
        let own = bench_wearing(&bench, set);
        let uses = &self.engine.skills().effects.get(CALL_MERCENARY).ok_or_else(|| wrong("the game data has no Mercenary"))?.minion_uses;
        let is_used = |slot: &str| uses.iter().any(|own| own == slot);
        let rows: Vec<_> = own.slots.iter().filter_map(|slot| {
            let holder = slot.name.split_once(" Abyssal Socket ").map(|(holder, _)| holder);
            is_used(holder.unwrap_or(&slot.name)).then(|| (slot, holder, worn_key(set, &slot.name)))
        }).collect();
        let in_key = |key: &str| own.slot(key).map(|slot| slot.item).filter(|id| *id != 0);
        let held: FxHashMap<i64, &str> = rows.iter().filter_map(|(_, _, key)| Some((in_key(key)?, key.as_str()))).collect();
        let has_own_set = Some(set.id) != self.build.active_item_set_ref().map(|set| set.id);
        let mut out = Vec::with_capacity(rows.len());
        for (slot, holder, key) in &rows {
            let item = in_key(key).and_then(|id| own.items.get(&id));
            let shown = holder.is_none_or(|holder| {
                let sockets = own.item_in(&worn_key(set, holder)).map_or(0, |item| item.abyssal_socket_count);
                key.rsplit(' ').next().and_then(|at| at.parse::<usize>().ok()).is_some_and(|at| at <= sockets)
            });
            let refused = |item: &Item| if holder.is_some() { None } else { why_not_worn(item, &slot.name, allowed) };
            let (mut options, mut worn) = (Vec::new(), Vec::new());
            for id in own.order.iter().filter(|_| has_own_set && shown) {
                let holds = held.get(id);
                if holds.is_some_and(|own| own != key) || !own.items.get(id).is_some_and(|item| own.takes(data, item, key) && refused(item).is_none()) {
                    continue;
                }
                if !on_character.contains(id) {
                    options.push(*id);
                } else if holds.is_none() {
                    worn.push(*id);
                }
            }
            let mut row = slot_row(key, item, options);
            row["label"] = json!(slot.label);
            row["parent"] = json!(holder);
            row["shown"] = shown.into();
            row["ignored"] = item.and_then(refused).into();
            row["worn"] = json!(worn);
            out.push(row);
        }
        Ok(out)
    }

    fn mercenary_groups(&self, groups: &Groups, kind: Option<&MercenaryKind>) -> Result<(Vec<Value>, Vec<String>)> {
        let (book, effects) = (self.gem_book()?, &self.engine.skills().effects);
        let (mut out, mut added) = (Vec::new(), Vec::new());
        for shown in groups.list.iter().filter(|own| is_ours(own)) {
            let listed = || shown.gems.iter().filter_map(|(_, _, own)| own.listed);
            let skill = listed().find(|gem| !gem.is_support);
            added.extend(skill.map(|gem| gem.id.clone()));
            let gems = shown.gems.iter().zip(1..).map(|((_, gem, own), index)| {
                json!({
                    "index": index,
                    "gemId": own.listed.map(|gem| &gem.id),
                    "name": own.listed.map_or(&gem.name_spec, |gem| &gem.row.name),
                    "support": own.listed.is_some_and(|gem| gem.is_support),
                    "errMsg": own.error,
                })
            });
            let offered = skill.and_then(|gem| effects.get(&gem.row.effect)).map_or(&[][..], |own| &own.mercenary_supports);
            let offered = offered.iter().filter_map(|id| book.gems.get(&format!("Mercenary/{id}"))).filter(|gem| !listed().any(|own| own.id == gem.id));
            out.push(json!({
                "index": shown.index + 1,
                "enabled": shown.group.enabled,
                "isMainSkill": shown.index == groups.main,
                "usable": kind.zip(skill).is_none_or(|(kind, skill)| kind.skills.contains(&skill.row.effect)),
                "gems": gems.collect::<Vec<_>>(),
                "supportOptions": offered.map(|gem| json!({ "gemId": gem.id, "name": gem.row.name })).collect::<Vec<_>>(),
            }));
        }
        Ok((out, added))
    }

    fn mercenary_numbers(&self, build: &Build, groups: &Groups) -> Result<Value> {
        let panel = Panel::new(self, build)?;
        if !panel.view().base.minion.as_deref().is_some_and(|own| own.mercenary) {
            return Ok(Value::Null);
        }
        let fights = |own: &&ShownGroup| own.group.mercenary && own.group.enabled;
        let leader = build.mercenary_leader().and_then(|index| groups.list.get(index)).or_else(|| groups.list.iter().find(fights));
        let used = leader.and_then(|own| own.skills.get((own.group.main_active_skill.max(1) as usize).min(own.skills.len()).checked_sub(1)?));
        let effect = used.map_or("Melee", |own| own.effect.as_str());
        let mut out: Map<String, Value> = MERCENARY_STATS.iter().map(|name| (name.to_string(), number_of(&panel, name))).collect();
        out.insert("skill".into(), self.engine.skills().effects.get(effect).map(|own| own.name.clone()).into());
        Ok(out.into())
    }
}

fn get_mercenary(read: &Read) -> Result<Value> {
    if read.is_poe2() {
        return Err(wrong("Mercenaries are a PoE1 mechanic"));
    }
    let build = read.settled();
    let groups = read.groups(&build)?;
    let (hired_by, is_active) = read.hiring_gem(&groups);
    let kinds = read.engine.words().mercenaries()?;
    let kind = read.mercenary_kind()?;
    let (rows, added) = read.mercenary_groups(&groups, kind)?;
    let book = read.gem_book()?;
    let skills = kind.into_iter().flat_map(|kind| kind.skills.iter().map(move |id| (kind, id))).filter_map(|(kind, id)| {
        let gem = book.gems.get(&format!("Mercenary/{id}"))?;
        Some(json!({ "gemId": gem.id, "name": gem.row.name, "primary": kind.primary_skills.contains(id), "added": added.contains(&gem.id) }))
    });
    let set = hired_by.and_then(|(_, gem)| read.item_set(gem.skill_minion_item_set).or(read.build.item_sets.first()));
    let used = super::loadouts::character_item_sets(read.build);
    let sets = set.into_iter().flat_map(|current| read.build.item_sets.iter().filter(|own| own.id == current.id || !used.contains(&own.id)));
    let allowed: Vec<String> = unique_slots(&read.active_lines(&build)?).into_iter().map(str::to_string).collect();
    let level = build.active_config_set_ref().and_then(|set| set.inputs.get("mercenaryLevel")).map(super::sets::json_of).and_then(|own| own.as_f64());
    let source = hired_by.and_then(|(index, _)| groups.list.get(index));
    Ok(json!({
        "available": hired_by.is_some(),
        "active": is_active,
        "sourceGroup": hired_by.map(|(index, _)| index + 1),
        "grantedBy": source.map_or(Ok(Value::Null), |own| read.granted_by(&groups, own.group))?,
        "type": kind.map(|kind| &kind.id),
        "types": kinds.iter().map(|kind| json!({ "id": kind.id, "name": kind.name })).collect::<Vec<_>>(),
        "level": level,
        "effectiveLevel": is_active.then(|| redux_calc::mercenary_level(&build)),
        "itemSet": set.map(|set| json!({ "id": set.id, "title": title_of(set) })),
        "itemSets": sets.map(|set| json!({ "id": set.id, "title": title_of(set) })).collect::<Vec<_>>(),
        "sharesItemSet": set.is_some_and(|set| read.build.active_item_set_ref().is_some_and(|own| own.id == set.id)),
        "uniqueSlots": allowed,
        "slots": set.map_or(Ok(Vec::new()), |set| read.mercenary_slots(set, &allowed))?,
        "skills": skills.collect::<Vec<_>>(),
        "groups": rows,
        "stats": read.mercenary_numbers(&build, &groups)?,
        "warnings": read.mercenary_warnings(&groups)?,
    }))
}
