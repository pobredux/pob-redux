//! What worn items and gems ask of the character: attributes, and a level.

use std::sync::Arc;

use redux_core::{Build, Result};
use redux_data::display_stats::Answered;
use redux_items::item::Item;
use serde_json::{json, Map, Value};

use super::items::Numbers;
use super::sidebar::Panel;
use super::skills::{used_slot, ShownGroup};
use super::tree_state::WORN_ORDER;
use super::Read;

const SUPPORT_COST: f64 = 5.0;

pub(super) const ATTRIBUTES: [&str; 3] = ["Str", "Dex", "Int"];

#[derive(Clone)]
enum Asks {
    Item { name: String, slot: String, colour: String },
    Gem { name: String, level: u32, quality: u32, colour: u8 },
    Supports(usize),
}

struct Asking {
    by: Asks,
    needs: [f64; 3],
    is_weapon: bool,
    is_melee: bool,
}

/// The highest need for an attribute, and what has it.
#[derive(Clone)]
pub(super) struct Highest {
    attribute: &'static str,
    need: f64,
    by: Option<Asks>,
}

impl Highest {
    pub(super) fn is_of(&self, attribute: &str) -> bool {
        self.attribute == attribute
    }

    pub(super) fn need(&self) -> (&'static str, f64) {
        (self.attribute, self.need)
    }

    /// The names under which the sidebar looks for this need.
    pub(super) fn answers(&self) -> Vec<(&'static str, Answered)> {
        let Some(by) = &self.by else { return Vec::new() };
        let [need, source, item, gem] = match self.attribute {
            "Str" => ["ReqStr", "ReqStrItem.source", "ReqStrItem.sourceItem.name", "ReqStrItem.sourceGem.nameSpec"],
            "Dex" => ["ReqDex", "ReqDexItem.source", "ReqDexItem.sourceItem.name", "ReqDexItem.sourceGem.nameSpec"],
            "Int" => ["ReqInt", "ReqIntItem.source", "ReqIntItem.sourceItem.name", "ReqIntItem.sourceGem.nameSpec"],
            _ => ["ReqOmni", "ReqOmniItem.source", "ReqOmniItem.sourceItem.name", "ReqOmniItem.sourceGem.nameSpec"],
        };
        let text = |own: &str| Answered::Text(own.into());
        let mut out = vec![(need, Answered::Number(self.need))];
        match by {
            Asks::Item { name, .. } => out.extend([(source, text("Item")), (item, text(name))]),
            Asks::Gem { name, .. } => out.extend([(source, text("Gem")), (gem, text(name))]),
            Asks::Supports(_) => out.push((source, text("Support Gems"))),
        }
        out
    }

    fn row(&self, have: f64) -> Value {
        let from = self.by.as_ref().map(|by| match by {
            Asks::Item { name, slot, .. } => format!("item {name} ({slot})"),
            Asks::Gem { name, level, .. } => format!("gem {name} {level}"),
            Asks::Supports(count) => format!("{count} {} support gems (5 each, one shared source)", self.attribute),
        });
        json!({ "need": self.need, "have": have, "met": have >= self.need, "from": from })
    }
}

impl ShownGroup<'_> {
    fn asking(&self, read: &Read) -> Vec<Asking> {
        let poe2 = read.is_poe2();
        let gems = self.gems.iter().enumerate().filter(|(place, (_, gem, _))| gem.enabled && !(poe2 && super::gems::is_generated(self.group, *place)));
        gems.filter_map(|(_, (_, gem, own))| {
            let listed = own.listed?;
            Some(Asking {
                by: Asks::Gem { name: own.name.clone(), level: gem.level, quality: gem.quality, colour: own.effect.map_or(0, |effect| effect.color) },
                needs: listed.needed_attributes(read, gem.level),
                is_weapon: false,
                is_melee: listed.row.tags.iter().any(|tag| tag == "melee"),
            })
        })
        .collect()
    }
}

impl<'a> Read<'a> {
    fn asked_by_items(&self, build: &Build, stonefist: bool) -> Result<Vec<Asking>> {
        let data = self.item_data()?;
        let colours = &self.engine.words().sidebar()?.colours;
        let mut worn: Vec<_> = build.equipped_items().into_iter().map(|(slot, item)| (used_slot(slot), item)).collect();
        worn.sort_by_key(|(slot, _)| WORN_ORDER.iter().position(|own| own == slot).unwrap_or(WORN_ORDER.len()));
        let mut out = Vec::new();
        for (slot, item) in worn {
            let Some(item) = self.read_item(item)? else { continue };
            let Some(base) = item.base.as_ref().filter(|_| !(stonefist && slot == "Gloves")) else { continue };
            let needs = &item.requirements;
            let is_weapon = base.has("weapon");
            out.push(Asking {
                by: Asks::Item { name: item.name.clone(), slot: slot.to_string(), colour: colours.get(&item.rarity).cloned().unwrap_or_default() },
                needs: [needs.str_mod, needs.dex_mod, needs.int_mod],
                is_weapon,
                is_melee: is_weapon && data.rest.get("weaponTypes").get(&base.kind).get("melee").truthy(),
            });
        }
        Ok(out)
    }

    fn asked_by_gems(&self, build: &Build) -> Result<Vec<Asking>> {
        let groups = self.groups(build)?;
        let is_used = |own: &&ShownGroup| own.index == groups.main || own.group.enabled && self.is_slot_active(build, own.group);
        let mut out: Vec<Asking> = groups.list.iter().filter(is_used).flat_map(|own| own.asking(self)).collect();
        if self.is_poe2() {
            let supports = groups.list.iter().filter(|own| own.group.enabled).flat_map(|own| &own.gems).filter(|(_, gem, _)| gem.enabled);
            let colours: Vec<u8> = supports.filter_map(|(_, _, own)| own.effect).filter(|own| own.support && !own.hidden).map(|own| own.color).collect();
            let count = |colour: u8| colours.iter().filter(|own| **own == colour).count();
            for (place, count) in [count(1), count(2), count(3)].into_iter().enumerate() {
                let mut needs = [0.0; 3];
                needs[place] = count as f64 * SUPPORT_COST;
                out.push(Asking { by: Asks::Supports(count), needs, is_weapon: false, is_melee: false });
            }
        }
        Ok(out)
    }

    /// What asks for an attribute, and how much of it.
    pub(super) fn need_rows(&self, build: &Build, numbers: &Numbers, attribute: &str) -> Result<Vec<Value>> {
        let words = self.engine.words().sidebar()?;
        let colour = |name: &str| words.colours.get(name).map_or("", String::as_str);
        let Some(place) = ATTRIBUTES.iter().position(|own| *own == attribute) else { return Ok(Vec::new()) };
        let long = ["Strength", "Dexterity", "Intelligence"];
        let poe2 = self.is_poe2();
        let mut asked = self.asked_by_items(build, poe2 && numbers.flag("WayOfTheStonefist"))?;
        asked.extend(self.asked_by_gems(build)?);
        let everything = numbers.scaled(&["GlobalAttributeRequirements"]);
        let scale = |own: &Asking| match (&own.by, poe2) {
            (_, false) => everything,
            (Asks::Supports(_), _) => 1.0,
            (Asks::Gem { .. }, _) => numbers.scaled(&["GlobalAttributeRequirements", "GlobalGemAttributeRequirements"]),
            (Asks::Item { .. }, _) if own.is_weapon => numbers.scaled(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements"]),
            _ => numbers.scaled(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements"]),
        };
        let have = numbers.stat(attribute);
        let mut rows: Vec<(f64, Value)> = asked.iter().filter(|own| own.needs[place] > 0.0).map(|own| {
            let need = (own.needs[place] * scale(own)).floor();
            let (source, name) = match &own.by {
                Asks::Item { name, colour, .. } => ("Item", format!("{colour}{name}")),
                Asks::Gem { name, level, quality, colour: kind } => {
                    let kind = usize::from(*kind).checked_sub(1).and_then(|at| long.get(at)).map_or("NORMAL".to_string(), |own| own.to_uppercase());
                    ("Gem", format!("{}{name} ^7{level}/{quality}", colour(&kind)))
                }
                Asks::Supports(count) => ("Support Gems", format!("{count} {}{} Support Gems", colour(&long[place].to_uppercase()), long[place])),
            };
            let shown = if need > have { format!("{}{need}", colour("NEGATIVE")) } else { need.to_string() };
            (need, json!({ "req": shown, "source": source, "sourceName": name }))
        }).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(rows.into_iter().map(|(_, row)| row).collect())
    }

    /// The highest need for each attribute; needs do not add up.
    pub(super) fn attribute_needs(&self, build: &Build, numbers: &Numbers) -> Result<Vec<Highest>> {
        let poe2 = self.is_poe2();
        let own = |attribute| Highest { attribute, need: 0.0, by: None };
        let omniscience = (!poe2 && numbers.flag("OmniscienceRequirements")).then(|| numbers.scaled(&["OmniAttributeRequirements"]));
        let mut out: Vec<Highest> = omniscience.map(|_| "Omni").into_iter().chain(ATTRIBUTES).map(own).collect();
        if numbers.flag("IgnoreAttributeRequirements") {
            return Ok(out);
        }
        let mut asked = self.asked_by_items(build, poe2 && numbers.flag("WayOfTheStonefist"))?;
        asked.extend(self.asked_by_gems(build)?);
        let (of_items, of_weapons, of_gems) = if poe2 {
            let on_items = ["GlobalAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements"];
            (numbers.scaled(&on_items[..2]), numbers.scaled(&on_items), numbers.scaled(&["GlobalAttributeRequirements", "GlobalGemAttributeRequirements"]))
        } else {
            let all = numbers.scaled(&["GlobalAttributeRequirements"]);
            (all, all, all)
        };
        let no_main_hand = poe2 && numbers.flag("IgnoreMainHandStrRequirement");
        let by_strength = poe2 && numbers.flag("StrengthSatisfiesMeleeWeaponsAndSkills");
        let by_highest = (poe2 && numbers.flag("GemAttributeRequirementsSatisfiedByHighestAttribute"))
            .then(|| ATTRIBUTES.iter().map(|name| numbers.stat(name)).fold(0.0, f64::max));
        for (place, attribute) in ATTRIBUTES.into_iter().enumerate() {
            for own in asked.iter().filter(|own| own.needs[place] > 0.0) {
                let is_gem = matches!(own.by, Asks::Gem { .. });
                let scale = match &own.by {
                    Asks::Supports(_) => 1.0,
                    Asks::Gem { .. } => of_gems,
                    Asks::Item { slot, .. } if no_main_hand && own.is_weapon && attribute == "Str" && slot == "Weapon 1" => 0.0,
                    Asks::Item { .. } => if own.is_weapon { of_weapons } else { of_items },
                };
                let mut need = (own.needs[place] * scale).floor();
                if let Some(omniscience) = omniscience {
                    need = (need / (omniscience - 1.0)).floor();
                }
                let highest = if omniscience.is_some() { &mut out[0] } else { &mut out[place] };
                let mut covered = by_highest.filter(|_| is_gem).unwrap_or(highest.need);
                if by_strength && own.is_melee && attribute != "Str" {
                    covered = covered.max(numbers.stat("Str"));
                }
                if need > covered {
                    (highest.need, highest.by) = (need, Some(own.by.clone()));
                }
            }
        }
        Ok(out)
    }

    /// What the build asks of the character, and the items and gems above its level.
    pub(super) fn requirement_summary(&self, build: &Build, panel: &Panel) -> Result<Value> {
        let numbers = Numbers::new(self.engine, panel.view(), build);
        let mut out = Map::new();
        for own in self.attribute_needs(build, &numbers)? {
            out.insert(own.attribute.to_lowercase(), own.row(numbers.stat(own.attribute)));
        }
        let level = f64::from(build.level);
        let (mut highest, mut from, mut over) = (0.0, None, Vec::new());
        let bench = self.item_bench()?;
        for slot in bench.slots.iter().filter(|slot| !slot.inactive && slot.node_id.is_none_or(|node| bench.allocated.contains(&node))) {
            let Some((item, need)) = bench.items.get(&slot.item).and_then(|item| Some((item, item.requirements.level?))) else { continue };
            if need > highest {
                (highest, from) = (need, Some(format!("item {} ({})", item.name, slot.name)));
            }
            if need > level {
                over.push(json!({ "kind": "item", "name": item.name, "slot": slot.name, "need": need }));
            }
        }
        for own in self.groups(build)?.list.iter().filter(|own| own.group.enabled && self.is_slot_active(build, own.group)) {
            for (_, gem, socketed) in own.gems.iter().filter(|(_, gem, _)| gem.enabled) {
                let Some(listed) = socketed.listed else { continue };
                let need = f64::from(listed.needed_level(self).unwrap_or(0).max(listed.level_requirement(self, gem.level).unwrap_or(0)));
                if need > highest {
                    (highest, from) = (need, Some(format!("gem {} {}", listed.row.name, gem.level)));
                }
                if need > level {
                    let kind = if listed.is_support { "support" } else { "skill" };
                    let mut row = json!({
                        "kind": kind, "name": listed.row.name, "group": own.index + 1, "gemLevel": gem.level, "tier": listed.row.tier.filter(|tier| *tier > 0), "need": need,
                    });
                    if listed.is_lineage(self) {
                        row["lineage"] = true.into();
                    }
                    over.push(row);
                }
            }
        }
        out.insert("level".into(), json!({ "need": highest, "have": level, "met": level >= highest, "from": from }));
        out.insert("overLevel".into(), over.into());
        Ok(out.into())
    }

    /// An item of the build as the item commands read it.
    pub(super) fn read_item(&self, item: &redux_core::Item) -> Result<Option<Arc<Item>>> {
        self.engine.words().read_item(self.item_data()?, item)
    }
}
