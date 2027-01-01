use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::data::{Base, ItemData};
use crate::item::{Item, ModLine};
use crate::range::is_zero_value_line;
use crate::val::Val;

mod affixes;
mod bases;
mod edit;
mod hints;
mod lists;
mod modifiers;
mod optimise;
mod compare;
mod others;
mod regex_pool;
mod runes;
mod show;
mod special;
mod stonefist;
mod tooltip;
mod cluster_jewels;
mod unique_jewels;
mod variants;

pub use cluster_jewels::{cluster_notables, ClusterEnchant, ClusterKind, ClusterNotable, CLUSTER_KINDS};
pub use unique_jewels::{unique_jewels, JewelNeeds, UniqueJewel, Unscored};
pub use tooltip::{mod_text, Tooltip, TooltipLine};
pub use edit::{answer, Answer, Change};
pub use hints::{item_from_hints, stat_key, HintReport};
pub use optimise::{base_name, Family, Pick, PickedBase, Wearer, Workpiece};
pub use compare::{Calculation, Outcome, Total, Trial};
pub use others::{answer_beside, worn_differences, answer_shared, SharedChange};
pub use runes::{body_rune_fits, body_rune_text, body_socket_names, remove_runes};

#[derive(Clone, Copy, Debug, Default)]
pub struct Socket {
    pub id: u32,
    pub charm: bool,
    pub sinister: bool,
    pub contains_jewel: bool,
    pub expansion: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub name: String,
    pub label: Option<String>,
    pub node_id: Option<u32>,
    pub socket: Option<Socket>,
    pub weapon_set: Option<u32>,
    pub number: Option<usize>,
    pub inactive: bool,
    pub shown: bool,
    pub active: Option<bool>,
    pub group: Option<String>,
    pub item: i64,
}

impl Slot {
    /// Slots of the other weapon set count too.
    pub fn is_available(&self) -> bool {
        !self.inactive && (self.weapon_set.is_some() || self.shown)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponRules {
    pub giants_blood: bool,
    pub instruments_of_power: bool,
    pub lord_of_the_wilds: bool,
    pub arcane_archery: bool,
}

impl Default for WeaponRules {
    fn default() -> Self {
        WeaponRules { giants_blood: true, instruments_of_power: true, lord_of_the_wilds: true, arcane_archery: true }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Passive {
    pub id: u32,
    pub name: String,
    pub stats: Vec<String>,
    pub recipe: Vec<String>,
}

/// Calculated values that a tooltip shows.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The share of an attribute that Omniscience asks for, with the Omni the build has.
    pub omniscience: Option<(f64, f64)>,
    /// The weapon set that the main skill uses.
    pub used_weapon_set: Option<u32>,
    /// Gloves become Fists of Stone.
    pub stonefist: bool,
    pub time_lost_radius: f64,
    /// Items with a modifier of each affinity tag.
    pub affinity_items: BTreeMap<String, f64>,
    pub charm_empowerments: Vec<String>,
    /// The effect of a jewel socket on its jewel, by node.
    pub socket_effect: BTreeMap<u32, f64>,
    /// Strength, dexterity and intelligence in the radius of a jewel, by item and node.
    pub radius_attributes: BTreeMap<(i64, u32), [f64; 3]>,
}

/// What the item commands read of the build that holds the items.
#[derive(Clone, Debug, Default)]
pub struct Bench {
    pub items: BTreeMap<i64, Item>,
    pub order: Vec<i64>,
    pub item_set: i64,
    pub weapon_set: u32,
    pub weapon_set_count: u32,
    pub slots: Vec<Slot>,
    pub other_sets: Vec<BTreeMap<String, i64>>,
    pub squire_set: Option<usize>,
    pub level: f64,
    pub class: String,
    pub attributes: Option<[f64; 3]>,
    pub weapon_rules: WeaponRules,
    pub anoints: Vec<Passive>,
    pub node_names: BTreeMap<u32, String>,
    pub cluster_passives: BTreeMap<String, Passive>,
    /// The lines of each notable, keystone and named jewel socket, by its name in lower case.
    pub passive_stats: BTreeMap<String, Vec<String>>,
    /// The lines of each Sinister Jewel Socket, in the order an item grants them.
    pub sinister_sockets: Vec<Vec<String>>,
    pub allocated: BTreeSet<u32>,
    /// The open rune sockets of the body, with the rune each one holds.
    pub body_sockets: BTreeMap<String, String>,
    pub facts: Facts,
}

#[derive(Clone, Copy)]
pub(crate) struct Fit<'a> {
    pub kind: &'a str,
    pub base: &'a Base,
    pub base_name: &'a str,
    pub rarity: &'a str,
    pub cluster_size: Option<f64>,
}

impl<'a> Fit<'a> {
    pub fn plain(base: &'a Base, name: &'a str) -> Self {
        Fit { kind: &base.kind, base, base_name: name, rarity: "NORMAL", cluster_size: None }
    }

    pub fn item(item: &'a Item) -> Option<Self> {
        Some(Fit {
            kind: item.kind(),
            base: item.base.as_deref()?,
            base_name: item.base_name.as_deref().unwrap_or(""),
            rarity: &item.rarity,
            cluster_size: item.cluster.is_table().then(|| item.cluster.get("sizeIndex").as_num().unwrap_or(0.0)),
        })
    }

    fn unique(&self) -> bool {
        self.rarity == "UNIQUE" || self.rarity == "RELIC"
    }
}

pub(crate) fn base_weapon_slot(name: &str) -> String {
    name.replace(" Swap", "").replace(" Set 3", "")
}

fn split_slot(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once(' ') {
        Some((kind, number)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && kind.chars().all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '\'') => {
            (kind, Some(number))
        }
        _ => (name, None),
    }
}

impl Bench {
    pub fn slot(&self, name: &str) -> Option<&Slot> {
        self.slots.iter().find(|s| s.name == name)
    }

    pub fn item_in(&self, slot: &str) -> Option<&Item> {
        self.slot(slot).and_then(|s| self.items.get(&s.item))
    }

    pub(crate) fn fits(&self, data: &ItemData, item: Fit, slot: &str) -> bool {
        let (kind, _) = split_slot(slot);
        if kind == "Jewel" {
            return self.fits_socket(data, item, slot);
        }
        if data.is_poe2() {
            self.fits_poe2(item, slot, kind)
        } else {
            self.fits_poe1(data, item, slot, kind)
        }
    }

    fn fits_socket(&self, data: &ItemData, item: Fit, slot: &str) -> bool {
        let Some(socket) = self.slot(slot).and_then(|s| s.socket).filter(|_| item.kind == "Jewel") else {
            return false;
        };
        let sub = item.base.sub_type.as_deref();
        if data.is_poe2() {
            if socket.sinister && item.unique() {
                return false;
            }
            if socket.contains_jewel {
                return !item.unique() && sub.is_none();
            }
        }
        if socket.charm || sub == Some("Charm") {
            return socket.charm && sub == Some("Charm");
        }
        if !data.is_poe2() && sub == Some("Blightcore") {
            return socket.expansion == Some(2);
        }
        match (item.cluster_size, socket.expansion) {
            (Some(_), None) => false,
            (_, None | Some(2)) | (None, _) => true,
            (Some(size), Some(most)) => size <= f64::from(most),
        }
    }

    fn fits_poe2(&self, item: Fit, slot: &str, kind: &str) -> bool {
        let sub = item.base.sub_type.as_deref();
        if item.kind == "Flask" && kind == "Flask" {
            let own = match sub {
                Some("Life") => "1",
                Some("Mana") => "2",
                _ => return false,
            };
            let number = slot.rsplit(' ').next().unwrap_or("");
            return number == own
                || matches!(number, "1" | "2") && self.item_in("Belt").is_some_and(|belt| belt.base_mods.iter().any(|m| &*m.name == "LifeManaFlaskAnySlot"));
        }
        if sub == Some("Transcendent Arm") && kind == "Arm" || sub == Some("Transcendent Leg") && kind == "Leg" || item.kind == kind {
            return true;
        }
        if item.kind == "Jewel" && slot.contains("Jewel Socket") && item.rarity != "UNIQUE" {
            let parent = slot.rsplit_once(" Jewel Socket ").map_or(slot, |(parent, _)| parent);
            return self.item_in(parent).is_some_and(|holder| {
                let has = |name: &str| holder.base_mods.iter().any(|m| &*m.name == name);
                !has("JewelSocketRestriction") || has(&format!("CanSocketJewelBase{}", item.base_name))
            });
        }
        let tag = |t: &str| item.base.tag(t);
        let plain = base_weapon_slot(slot);
        if slot == "Weapon" || plain == "Weapon 1" {
            return tag("onehand") || tag("twohand");
        }
        if plain != "Weapon 2" {
            return false;
        }
        let rules = self.weapon_rules;
        let main = self.item_in(&slot.replacen("Weapon 2", "Weapon 1", 1)).and_then(|i| i.base.as_deref());
        let held = main.map_or("Unarmed", |b| b.kind.as_str());
        let heavy = |b: &Base| b.tag("axe") || b.tag("mace") || b.tag("sword");
        match held {
            "Bow" => return item.kind == "Quiver" || rules.arcane_archery && item.kind == "Wand",
            "Talisman" if rules.lord_of_the_wilds => return item.kind == "Sceptre" && !item.unique(),
            "Staff" if rules.instruments_of_power => return item.kind == "Focus",
            _ => {}
        }
        if main.is_none_or(|b| b.tag("onehand") || rules.giants_blood && heavy(b)) {
            return matches!(item.kind, "Targe" | "Buckler" | "Crest Shield" | "Tower Shield" | "Focus" | "Sceptre")
                || tag("one_hand_weapon") && held != "Wand" && held != "Sceptre" && item.kind != "Spear"
                || rules.giants_blood && heavy(item.base);
        }
        false
    }

    fn fits_poe1(&self, data: &ItemData, item: Fit, slot: &str, kind: &str) -> bool {
        let sub = item.base.sub_type.as_deref();
        if item.kind == kind {
            return true;
        }
        match item.kind {
            "Viscera" => {
                if item.base.tag(&format!("viscera_{}", lower_first(slot))) {
                    return true;
                }
            }
            "Tincture" if kind == "Flask" => return true,
            "Jewel" if sub == Some("Abyss") && slot.contains("Abyssal Socket") => return true,
            _ => {}
        }
        match slot {
            "Weapon 1" | "Weapon 1 Swap" | "Weapon" => item.base.has("weapon"),
            "Weapon 2" | "Weapon 2 Swap" => {
                let one_hand = |kind: &str| data.rest.get("weaponTypes").get(kind).get("oneHand").truthy();
                let main = self.item_in(&slot.replacen('2', "1", 1)).and_then(|i| i.base.as_deref()).map_or("None", |b| b.kind.as_str());
                match main {
                    "None" => item.kind == "Shield" || one_hand(item.kind),
                    "Bow" => item.kind == "Quiver",
                    _ if one_hand(main) => item.kind == "Shield" || one_hand(item.kind) && (main == "Wand") == (item.kind == "Wand"),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether an item is of a kind that a slot takes.
    pub fn takes(&self, data: &ItemData, item: &Item, slot: &str) -> bool {
        self.item_fits(data, item, slot)
    }

    pub(crate) fn item_fits(&self, data: &ItemData, item: &Item, slot: &str) -> bool {
        Fit::item(item).is_some_and(|fit| self.fits(data, fit, slot))
    }

    pub(crate) fn equipped_slot(&self, id: i64) -> Option<&Slot> {
        for slot in self.slots.iter().filter(|s| !s.inactive) {
            if slot.item == id {
                return Some(slot);
            }
            if let Some(set) = self.other_sets.iter().position(|set| set.get(&slot.name) == Some(&id)) {
                return (self.squire_set != Some(set)).then_some(slot);
            }
        }
        None
    }

    pub fn resolve_slot(&self, name: &str) -> Result<String, String> {
        if self.slot(name).is_some() {
            return Ok(name.to_string());
        }
        let squash = |text: &str| text.to_ascii_lowercase().replace([' ', '\t', '_', '-'], "");
        let wanted = squash(name);
        let known = match wanted.as_str() {
            "weapon" | "mainhand" | "weapon1" => "Weapon 1",
            "offhand" | "shield" | "weapon2" => "Weapon 2",
            "helm" | "head" => "Helmet",
            "chest" | "body" | "armour" | "armor" | "bodyarmor" => "Body Armour",
            "ring" | "ring1" => "Ring 1",
            "ring2" => "Ring 2",
            "neck" => "Amulet",
            "flask" => "Flask 1",
            "charm" => "Charm 1",
            _ => "",
        };
        if self.slot(known).is_some() {
            return Ok(known.to_string());
        }
        if let Some(slot) = self.slots.iter().find(|s| squash(&s.name) == wanted) {
            return Ok(slot.name.clone());
        }
        let trimmed = name.trim_end();
        let digits = trimmed.len() - trimmed.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let socket = format!("Jewel {}", &trimmed[trimmed.len() - digits..]);
        if digits > 0 && self.slot(&socket).is_some() {
            return Ok(socket);
        }
        let names: Vec<&str> = self.slots.iter().filter(|s| !s.inactive).map(|s| s.name.as_str()).collect();
        Err(format!("unknown slot {name}; slots: {}", names.join(", ")))
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_ascii_lowercase().to_string() + chars.as_str())
}

pub(crate) fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

pub(crate) fn maybe(value: Option<f64>) -> Value {
    value.map_or(Value::Null, number)
}

pub(crate) fn from_val(value: &Val) -> Value {
    match value {
        Val::Nil => Value::Null,
        Val::Bool(b) => Value::from(*b),
        Val::Num(n) => number(*n),
        Val::Str(s) => Value::from(&**s),
        Val::Table(t) if t.map.is_empty() => t.list.iter().map(from_val).collect(),
        Val::Table(t) => t.map.iter().map(|(k, v)| (k.to_string(), from_val(v))).collect::<Map<_, _>>().into(),
    }
}

/// A number as Lua's tonumber reads a request's value.
pub(crate) fn as_number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| crate::number::to_number(value.as_str()?))
}

pub(crate) fn as_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) => value.as_f64().map(crate::number::text),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn lines(list: &[ModLine]) -> Vec<&str> {
    list.iter().map(|l| l.line.as_str()).collect()
}

impl Item {
    pub fn lines_not_counted(&self, poe2: bool) -> Vec<&str> {
        [&self.implicit_lines, &self.explicit_lines, &self.enchant_lines, &self.buff_lines, &self.rune_lines, &self.scourge_lines, &self.crucible_lines]
            .into_iter()
            .flatten()
            .filter(|l| l.extra.is_some() && !l.is(crate::item::flag::DISABLED) && self.line_active(poe2, l) && !is_zero_value_line(&l.line))
            .map(|l| l.line.as_str())
            .collect()
    }
}
