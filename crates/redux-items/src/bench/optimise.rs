use std::sync::Arc;

use serde_json::{json, Value};

use super::affixes::{group, label, Families, LISTS};
use super::bases::{self, Listed};
use super::{lines, maybe, number, runes, Bench};
use crate::data::{Affix, ItemData, Pool};
use crate::item::{AffixSlot, Item, ModLine, Socket};
use crate::range::Range;

const EXARCH_AND_EATER: [usize; 2] = [6, 7];
const WORN_QUALITY: f64 = 20.0;

/// The best affix that can roll of each family.
#[derive(Clone)]
pub struct Family {
    pub group: String,
    pub mod_id: String,
    pub label: String,
    affix: Arc<Affix>,
}

impl Family {
    pub fn is_elevated(&self) -> bool {
        self.affix.affix.starts_with("Elevated")
    }
}

/// A place in the list of prefixes or suffixes that could come next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub suffix: bool,
    pub family: usize,
}

/// An item that is filled one affix at a time.
#[derive(Clone)]
pub struct Workpiece {
    item: Item,
    sockets: Vec<Socket>,
    families: [Vec<Family>; 2],
    limits: [usize; 2],
    chosen: [Vec<Family>; 2],
    range: f64,
    used: Families,
    tags: Vec<String>,
    implicit: Option<String>,
    carried: Vec<String>,
}

#[derive(Clone)]
pub struct PickedBase {
    pub kind: String,
    pub name: String,
    pub why: Option<String>,
}

fn best_families(data: &ItemData, item: &Item, pool: &Pool, kind: &str, level: f64) -> Vec<Family> {
    let mut best: std::collections::BTreeMap<&str, &Arc<Affix>> = Default::default();
    for affix in item.craftable(data, pool, Some(kind), level) {
        let own = best.entry(group(affix)).or_insert(affix);
        if affix.level > own.level {
            *own = affix;
        }
    }
    let family = |(group, affix): (&str, &Arc<Affix>)| Family { group: group.into(), mod_id: affix.id.clone(), label: label(affix), affix: affix.clone() };
    best.into_iter().map(family).collect()
}

fn plain_copy(lines: &[ModLine]) -> impl Iterator<Item = ModLine> + '_ {
    lines.iter().cloned()
}

impl Workpiece {
    /// An empty rare of a base that keeps what the player can put on it again, or none for a base without affixes.
    pub fn new(data: &ItemData, base: &PickedBase, title: &str, level: f64, range: f64, worn: Option<&Item>) -> Result<Option<Self>, String> {
        let entry = bases::find(data, &json!(base.kind), &json!(base.name))?;
        let mut item = bases::craft(data, entry, Some("RARE"), Some(title), Some(range));
        let Some(pool) = item.affixes.clone() else { return Ok(None) };
        item.item_level = Some(level);
        if let Some(worn) = worn.filter(|worn| item.socket_count > 0 && !worn.runes.is_empty() && worn.base_name.as_deref() == Some(entry.name)) {
            for at in 0..item.socket_count {
                runes::put(&mut item, at, worn.runes.get(at).cloned().unwrap_or_else(|| "None".into()));
            }
            item.update_runes(data);
        }
        let implicit = entry.base.raw.get("implicit").as_str().map(str::to_string);
        let mut out = Self {
            item,
            sockets: Vec::new(),
            families: Default::default(),
            limits: [0; 2],
            chosen: Default::default(),
            range,
            used: Families::default(),
            tags: Vec::new(),
            implicit,
            carried: Vec::new(),
        };
        if let Some(worn) = worn {
            out.carry(data, entry, worn);
        }
        let item = &mut out.item;
        if !data.is_poe2() && (entry.base.has("armour") || entry.base.has("weapon")) {
            item.quality = Some(WORN_QUALITY);
        }
        item.reread(data);
        out.sockets = item.sockets.clone();
        for (at, (_, kind, suffix)) in LISTS.into_iter().enumerate() {
            out.families[at] = best_families(data, item, &pool, kind, level);
            out.limits[at] = item.affix_limit_of(suffix);
            item.affix_list_mut(suffix).slots = vec![AffixSlot::none(); out.limits[at]];
        }
        Ok(Some(out))
    }

    fn carry(&mut self, data: &ItemData, entry: Listed, worn: &Item) {
        let item = &mut self.item;
        item.enchant_lines.extend(plain_copy(&worn.enchant_lines));
        self.carried.extend(worn.enchant_lines.iter().map(|line| line.line.clone()));
        if data.is_poe2() {
            return;
        }
        item.influences = worn.influences;
        if EXARCH_AND_EATER.iter().any(|&at| worn.influences[at]) {
            self.implicit = None;
            item.implicit_lines = worn.implicit_lines.clone();
            self.carried.extend(worn.implicit_lines.iter().map(|line| line.line.clone()));
        }
        let sockets: Vec<Socket> = worn.sockets.iter().filter(|socket| socket.color != 'A').cloned().collect();
        let most = entry.base.raw.get("socketLimit").as_num().unwrap_or(0.0) as usize;
        if !sockets.is_empty() && sockets.len() <= most {
            item.sockets = sockets;
        }
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Family) -> bool) {
        self.families.iter_mut().for_each(|own| own.retain(&mut keep));
    }

    pub fn family(&self, pick: Pick) -> &Family {
        &self.families[usize::from(pick.suffix)][pick.family]
    }

    pub fn find_prefix(&self, group: &str) -> Option<Pick> {
        let family = self.families[0].iter().position(|own| own.group == group)?;
        Some(Pick { suffix: false, family })
    }

    pub fn places(&self) -> usize {
        self.limits.iter().sum()
    }

    pub fn is_empty(&self) -> bool {
        self.chosen.iter().all(Vec::is_empty)
    }

    /// What can still roll beside the affixes that the item has.
    pub fn next(&self, data: &ItemData) -> Vec<Pick> {
        let tags: Vec<&str> = self.tags.iter().map(String::as_str).collect();
        let rolls = |own: &Family| !self.used.blocks(data, &own.affix) && self.item.spawn_weight(&own.affix, &tags, &[], None) > 0.0;
        let mut out = Vec::new();
        for (at, suffix) in [false, true].into_iter().enumerate().filter(|(at, _)| self.chosen[*at].len() < self.limits[*at]) {
            let own = self.families[at].iter().enumerate().filter(|(_, own)| rolls(own));
            out.extend(own.map(|(family, _)| Pick { suffix, family }));
        }
        out
    }

    fn put(&self, item: &mut Item, pick: Pick) {
        let at = self.chosen[usize::from(pick.suffix)].len();
        let slot = AffixSlot { mod_id: self.family(pick).mod_id.clone(), range: Some(Range::One(self.range)), flags: 0 };
        if let Some(own) = item.affix_list_mut(pick.suffix).slots.get_mut(at) {
            *own = slot;
        }
    }

    /// The item with one more affix, or as it is.
    pub fn with(&self, data: &ItemData, pick: Option<Pick>) -> Item {
        let mut item = self.item.clone();
        if let Some(pick) = pick {
            self.put(&mut item, pick);
        }
        item.sockets.clone_from(&self.sockets);
        item.craft(data);
        item
    }

    pub fn take(&mut self, data: &ItemData, pick: Pick) {
        let family = self.family(pick).clone();
        let mut item = std::mem::take(&mut self.item);
        self.put(&mut item, pick);
        self.item = item;
        self.used.add(data, &family.affix);
        self.tags.extend(family.affix.raw.get("tags").strings());
        self.chosen[usize::from(pick.suffix)].push(family);
    }

    pub fn chosen(&self) -> impl Iterator<Item = &Family> {
        self.chosen.iter().flatten()
    }

    /// The finished item as the bridge describes a proposal.
    pub fn describe(&self, item: &Item) -> Value {
        let affixes = self.chosen.iter().zip(LISTS).flat_map(|(own, (_, kind, _))| {
            own.iter().map(move |own| json!({ "slot": kind, "group": own.group, "modId": own.mod_id, "text": own.label }))
        });
        let mut look_for: Vec<String> = Vec::new();
        for line in self.chosen().flat_map(|own| own.label.split('/')) {
            let plain = without_numbers(line);
            if !plain.is_empty() && !look_for.iter().any(|own| own.eq_ignore_ascii_case(&plain)) {
                look_for.push(plain);
            }
        }
        let needs = &item.requirements;
        json!({
            "implicit": self.implicit,
            "carried": self.carried,
            "runes": item.runes,
            "affixes": affixes.collect::<Vec<_>>(),
            "lookFor": look_for,
            "mods": lines(&item.explicit_lines),
            "requirements": { "level": maybe(needs.level), "str": number(needs.str), "dex": number(needs.dex), "int": number(needs.int) },
            "raw": item.raw,
        })
    }
}

/// A modifier line the way a player searches for it.
fn without_numbers(line: &str) -> String {
    use crate::pattern::gsub;
    let line = gsub(line, "%(?[%d%.]+%-?[%d%.]*%)?%%?%s+to%s+%(?[%d%.]+%-?[%d%.]*%)?%%?", "");
    let line = gsub(&line, "[%+%-]?%(?[%d%.]+%-?[%d%.]*%)?%%?", "");
    let line = gsub(&line, "^%s*to%s+", "");
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What picks a base for an empty slot.
#[derive(Clone, Debug, Default)]
pub struct Wearer {
    pub level: f64,
    pub defence: String,
    pub damage: &'static str,
    pub crits: bool,
    pub giants_blood: bool,
    pub hollow_palm: bool,
    pub arcane_archery: bool,
    pub lord_of_the_wilds: bool,
    pub smith_masterwork: bool,
    pub wants_shield: bool,
    /// The weapon types that the main skill takes, where it says so.
    pub weapons: Option<Vec<String>>,
}

const CAMPAIGN_ENDS: f64 = 70.0;
const CASTER_WEAPONS: [&str; 5] = ["Wand", "Staff", "Sceptre", "Focus", "Rune Dagger"];

fn wearable(entry: &Listed, level: f64) -> Option<f64> {
    let needs = if entry.base.raw.get("req").is_table() { entry.base.level } else { None };
    let from_the_campaign = level >= CAMPAIGN_ENDS || !entry.name.starts_with("Runeforged ");
    needs.filter(|needs| from_the_campaign && *needs <= level)
}

fn best<'a>(entries: Vec<Listed<'a>>, worth: impl Fn(&Listed) -> Option<f64>) -> Option<Listed<'a>> {
    let mut out: Option<(Listed, f64)> = None;
    for entry in entries {
        if let Some(own) = worth(&entry).filter(|own| out.as_ref().is_none_or(|(_, best)| own > best)) {
            out = Some((entry, own));
        }
    }
    out.map(|(entry, _)| entry)
}

fn best_armour<'a>(data: &'a ItemData, list: &'a str, level: f64) -> Option<Listed<'a>> {
    best(bases::listed(data, list), |entry| {
        wearable(entry, level)?;
        let armour = entry.base.raw.get("armour");
        let own = ["Armour", "Evasion", "EnergyShield"].iter().map(|name| armour.get(name).as_num().unwrap_or(0.0)).sum::<f64>();
        (own > 0.0).then_some(own)
    })
}

fn best_weapon<'a>(data: &'a ItemData, kind: &'a str, level: f64, damage: &str, crits: bool) -> Option<Listed<'a>> {
    let casts = matches!(damage, "spell" | "minion") || CASTER_WEAPONS.contains(&kind);
    best(bases::listed(data, kind), |entry| {
        let needs = wearable(entry, level)?;
        let raw = &entry.base.raw;
        if casts {
            let implicit = raw.get("implicit").as_str().unwrap_or_default().to_ascii_lowercase();
            let says = |words: &[&str]| words.iter().any(|word| implicit.contains(word));
            let extra = match damage {
                "minion" if says(&["minion", "spirit"]) => 20.0,
                "spell" if says(&["spell", "cast", "critical", "elemental"]) => 10.0,
                _ => 0.0,
            };
            return Some(needs * 10.0 + extra);
        }
        let weapon = raw.get("weapon");
        let stat = |name: &str| weapon.get(name).as_num();
        let dps = (stat("PhysicalMin").unwrap_or(0.0) + stat("PhysicalMax").unwrap_or(0.0)) / 2.0 * stat("AttackRateBase").unwrap_or(1.0);
        weapon.is_table().then(|| if crits { dps * (1.0 + stat("CritChanceBase").unwrap_or(5.0) / 25.0) } else { dps })
    })
}

fn jewellery(poe2: bool, slot: &str) -> Option<&'static [&'static str]> {
    Some(match (poe2, slot) {
        (true, "Amulet") => &["Stellar Amulet", "Solar Amulet", "Lunar Amulet", "Bloodstone Amulet", "Amber Amulet"],
        (true, "Ring 1") => &["Ruby Ring", "Iron Ring"],
        (true, "Belt") => &["Heavy Belt", "Plate Belt", "Wide Belt", "Linen Belt"],
        (false, "Amulet") => &["Onyx Amulet", "Citrine Amulet", "Amber Amulet", "Jade Amulet", "Lapis Amulet"],
        (false, "Ring 1") => &["Diamond Ring", "Ruby Ring", "Iron Ring"],
        (false, "Belt") => &["Stygian Vise", "Leather Belt", "Heavy Belt"],
        (_, "Ring 2") => &["Sapphire Ring", "Topaz Ring", "Iron Ring"],
        (_, "Ring 3") => &["Topaz Ring", "Iron Ring"],
        _ => return None,
    })
}

fn shield_list(poe2: bool, defence: &str) -> String {
    match defence {
        "Armour" if poe2 => "Tower Shield: Armour".into(),
        "Evasion" if poe2 => "Buckler: Evasion".into(),
        "Armour/Evasion" if poe2 => "Targe: Armour/Evasion".into(),
        "Armour/Energy Shield" if poe2 => "Crest Shield: Armour/Energy Shield".into(),
        defence => format!("Shield: {defence}"),
    }
}

const HOLLOW_PALM: &str = "kept empty for Hollow Palm Technique";
const MASTERWORK: &str = "kept Normal for Smith's Masterwork";

impl Wearer {
    /// Why nothing may go in a slot.
    pub fn leaves(&self, slot: &str) -> Option<&'static str> {
        match slot {
            "Weapon 1" | "Weapon 2" if self.hollow_palm => Some(HOLLOW_PALM),
            "Body Armour" if self.smith_masterwork => Some(MASTERWORK),
            _ => None,
        }
    }

    /// The best base that the character can wear in an empty slot, or why it stays empty.
    pub fn base_for(&self, data: &ItemData, slot: &str, main_hand: Option<&Item>) -> Result<PickedBase, String> {
        let (poe2, level) = (data.is_poe2(), self.level);
        let picked = |entry: Listed, kind: &str, why: String| PickedBase { kind: kind.into(), name: entry.name.into(), why: Some(why) };
        if let Some(why) = self.leaves(slot) {
            return Err(why.into());
        }
        if matches!(slot, "Helmet" | "Body Armour" | "Gloves" | "Boots") {
            let list = format!("{slot}: {}", self.defence);
            let armour = format!("{slot}: Armour");
            let entry = best_armour(data, &list, level).or_else(|| best_armour(data, &armour, level));
            let entry = entry.ok_or_else(|| format!("no {list} base at level {level}"))?;
            return Ok(picked(entry, &list, format!("best {list} at level {level}")));
        }
        if slot == "Weapon 1" {
            return self.weapon(data);
        }
        if slot == "Weapon 2" {
            return self.off_hand(data, main_hand);
        }
        let wanted = jewellery(poe2, slot).ok_or("slot is not optimized")?;
        let family = if slot.starts_with("Ring") { "Ring" } else { slot };
        let entries = bases::listed(data, family);
        let entry = wanted.iter().find_map(|name| entries.iter().find(|entry| entry.name == *name && entry.base.level.unwrap_or(0.0) <= level));
        let entry = entry.ok_or_else(|| format!("no {family} base at level {level}"))?;
        Ok(picked(*entry, family, format!("{} at level {level}", entry.name)))
    }

    fn weapon(&self, data: &ItemData) -> Result<PickedBase, String> {
        let usual: &[&str] = match (self.damage, data.is_poe2()) {
            ("minion", true) => &["Sceptre", "Wand"],
            ("minion", false) => &["Wand", "Sceptre"],
            ("spell", true) => &["Wand", "Staff"],
            ("spell", false) => &["Wand", "Rune Dagger", "Sceptre", "Staff"],
            (_, true) => &["Two Hand Mace", "One Hand Mace"],
            (_, false) => &["Two Handed Mace", "One Handed Mace"],
        };
        let kinds: Vec<&str> = self.weapons.as_ref().map_or_else(|| usual.to_vec(), |own| own.iter().map(String::as_str).collect());
        let info = data.rest.get("weaponTypes");
        let one_hand = |kind: &&str| info.get(kind).get("oneHand").truthy();
        let (small, large): (Vec<&str>, Vec<&str>) = kinds.into_iter().filter(|kind| info.get(kind).is_table()).partition(one_hand);
        let small_first = self.wants_shield && !self.giants_blood || matches!(self.damage, "spell" | "minion");
        let order = if small_first { [small, large] } else { [large, small] }.concat();
        let found = order.into_iter().find_map(|kind| Some((kind, best_weapon(data, kind, self.level, self.damage, self.crits)?.name)));
        let (kind, name) = found.ok_or_else(|| format!("no weapon base for the main skill at level {}", self.level))?;
        let user = if self.weapons.is_some() { "the main skill" } else if self.damage.is_empty() { "the class" } else { self.damage };
        Ok(PickedBase { kind: kind.into(), name: name.into(), why: Some(format!("{kind} for {user} at level {}", self.level)) })
    }

    fn off_hand(&self, data: &ItemData, main_hand: Option<&Item>) -> Result<PickedBase, String> {
        let level = self.level;
        let picked = |name: &str, kind: &str, why: String| Ok(PickedBase { kind: kind.into(), name: name.into(), why: Some(why) });
        let held = main_hand.and_then(|item| item.base.as_deref()).map(|base| base.kind.as_str());
        let weapon = |kind, damage, crits| best_weapon(data, kind, level, damage, crits).map(|entry| entry.name);
        if held == Some("Bow") {
            if let Some(name) = weapon("Wand", self.damage, self.crits).filter(|_| self.arcane_archery) {
                return picked(name, "Wand", format!("Wand for Arcane Archery at level {level}"));
            }
            let name = weapon("Quiver", self.damage, self.crits).ok_or_else(|| format!("no Quiver base at level {level}"))?;
            return picked(name, "Quiver", format!("Quiver for Bow at level {level}"));
        }
        if held == Some("Talisman") && self.lord_of_the_wilds {
            if let Some(name) = weapon("Sceptre", "minion", false) {
                return picked(name, "Sceptre", format!("Sceptre for Lord of the Wilds at level {level}"));
            }
        }
        let two_hands = held.is_some_and(|kind| !data.rest.get("weaponTypes").get(kind).get("oneHand").truthy());
        if two_hands && !self.giants_blood {
            return Err("two-handed weapon in Weapon 1".into());
        }
        let has_one_hand = main_hand.is_some() && !two_hands;
        if data.is_poe2() && self.damage == "spell" && !self.wants_shield && has_one_hand {
            if let Some(entry) = best_armour(data, "Focus", level) {
                return picked(entry.name, "Focus", format!("Focus for spell caster at level {level}"));
            }
        }
        if !(self.wants_shield || self.giants_blood || has_one_hand) {
            return Err("no skill needs a shield".into());
        }
        let lists = [shield_list(data.is_poe2(), &self.defence), shield_list(data.is_poe2(), "Armour")];
        let found = lists.iter().find_map(|list| Some((list, best_armour(data, list, level)?.name)));
        let (list, name) = found.ok_or_else(|| format!("no shield base at level {level}"))?;
        let why = if self.giants_blood { "Giant's Blood" } else { "one free hand" };
        picked(name, list, format!("shield, {why} at level {level}"))
    }
}

impl Bench {
    /// The base of a worn item, as crafting lists it.
    pub fn base_of(&self, data: &ItemData, worn: &Item) -> Result<PickedBase, String> {
        let base = worn.base.as_deref().ok_or("the item has no base")?;
        let name = if data.is_poe2() { base.id.clone() } else { worn.base_name.clone().unwrap_or_default() };
        self.base_named(data, &base.kind, &name)
    }

    pub fn base_named(&self, data: &ItemData, kind: &str, name: &str) -> Result<PickedBase, String> {
        let entry = bases::find(data, &json!(kind), &json!(name))?;
        Ok(PickedBase { kind: entry.kind.into(), name: if data.is_poe2() { entry.base.id.clone() } else { entry.name.into() }, why: None })
    }

    pub fn slot_named(&self, name: &str) -> Result<String, String> {
        self.resolve_slot(name)
    }
}

/// The name that a player reads for a picked base.
pub fn base_name(data: &ItemData, base: &PickedBase) -> String {
    bases::find(data, &json!(base.kind), &json!(base.name)).map_or_else(|_| base.name.clone(), |entry| entry.name.to_string())
}
