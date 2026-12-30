use redux_core::item::parse_item_text;
use redux_core::{Build, Error, Game, Item, ItemRarity, PassiveTree, Result};
use redux_data::{ItemBaseIndex, SkillDatabase};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::env::drop_lost_cluster_sockets;
use crate::passive_radius::without_orphans;
use crate::skill_eval::config_checked;
use crate::gear_state::{is_two_handed, with_settled_weapon_sets};

/// One change to the worn items. The skills a build has stay as they were, as in PoB's calculator.
#[derive(Clone, Copy, Debug)]
pub enum ItemChange<'a> {
    Replace { slot: &'a str, item: Option<&'a str> },
    Toggle { slot: Option<&'a str>, item: &'a str },
}

/// A build whose skill groups are fixed, ready for many item changes.
#[derive(Clone, Debug)]
pub struct SwapBase {
    build: Build,
    next_id: u32,
}

impl SwapBase {
    pub fn new(build: &Build, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) -> Self {
        let mut settled = with_settled_weapon_sets(&build.without_mercenary_skills(), tree, bases, skills);
        let next_id = settled.items.keys().max().map_or(1, |id| id + 1);
        let sockets = settled.active_spec_ref().into_iter().flat_map(|spec| spec.jewel_sockets.values());
        let worn: FxHashSet<u32> = settled.item_sets.iter().flat_map(|set| set.slots.values()).chain(sockets).copied().collect();
        settled.items.retain(|id, _| worn.contains(id));
        Self { build: settled, next_id }
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    pub fn with(&self, change: ItemChange, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>) -> Result<Build> {
        let mut build = self.build.clone();
        let item = match change {
            ItemChange::Replace { item, .. } => item,
            ItemChange::Toggle { item, .. } => Some(item),
        };
        let item = item.map(|raw| parse_item_text(self.next_id, raw, FxHashMap::default()));
        if let (Game::Poe1, ItemChange::Replace { slot, .. }) = (build.game, change) {
            let worn = build.active_jewels().into_iter().find(|&(node, _)| Some(node) == jewel_node(slot)).map(|(_, jewel)| jewel);
            if worn.into_iter().chain(&item).any(allocates_unconnected) {
                return Err(Error::InvalidData("the jewel changes which passives stay allocated".into()));
            }
        }
        match change {
            ItemChange::Replace { slot, .. } => {
                if let Some(item) = &item {
                    let drops = held_beside(&build, slot, item, tree, bases);
                    let slots = worn_slots(&mut build)?;
                    slots.retain(|name, _| !drops.contains(name));
                }
                match jewel_node(slot) {
                    Some(node) => {
                        let index = build.active_spec.saturating_sub(1);
                        let index = if index < build.specs.len() { index } else { 0 };
                        let spec = build.specs.get_mut(index).ok_or_else(|| Error::InvalidData("the build has no passive tree".into()))?;
                        spec.jewel_sockets.remove(&node);
                        if item.is_some() {
                            spec.jewel_sockets.insert(node, self.next_id);
                        }
                    }
                    None => {
                        let slots = worn_slots(&mut build)?;
                        slots.remove(slot);
                        if item.is_some() {
                            slots.insert(slot.to_string(), self.next_id);
                        }
                    }
                }
            }
            ItemChange::Toggle { slot, .. } => {
                let set = active_set(&mut build)?;
                match slot {
                    Some(slot) => {
                        let active = set.active_slots.entry(slot.to_string()).or_insert(false);
                        *active = !*active;
                        return Ok(build);
                    }
                    None => {
                        // PoB uses a charm that is not worn before the worn ones.
                        let slot = item.as_ref().filter(|item| item.base_name.contains("Charm")).map_or("Flask 9", |_| UNWORN_CHARM).to_string();
                        set.active_slots.insert(slot.clone(), true);
                        set.slots.insert(slot, self.next_id);
                    }
                }
            }
        }
        if let Some(item) = item {
            build.items.insert(self.next_id, item);
        }
        let disabled = disabled_slots(&build);
        worn_slots(&mut build)?.retain(|slot, _| !disabled.contains(slot));
        if attacks_with_off_hand_only(&build, change, bases) {
            return Err(Error::InvalidData("only the off hand holds a weapon".into()));
        }
        let socket = match change {
            ItemChange::Replace { slot, .. } => jewel_node(slot),
            ItemChange::Toggle { .. } => None,
        };
        if let (Some(node), Some(tree), Game::Poe1) = (socket, tree, build.game) {
            drop_lost_cluster_sockets(&mut build, node, tree, bases);
        }
        if socket.is_some() {
            return Ok(without_orphans(&build, tree).into_owned());
        }
        Ok(build)
    }
}

pub(crate) const UNWORN_CHARM: &str = "Charm 0";

fn allocates_unconnected(jewel: &Item) -> bool {
    let lines: Vec<&str> = jewel.all_mod_lines().map(|line| line.text.trim()).collect();
    lines.join(" ").contains("without being connected to your tree")
}

fn attacks_with_off_hand_only(build: &Build, change: ItemChange, bases: Option<&ItemBaseIndex>) -> bool {
    let ItemChange::Replace { slot, .. } = change else { return false };
    let Some(set) = build.active_item_set_ref().filter(|_| build.game == Game::Poe1 && slot.starts_with("Weapon ")) else { return false };
    let swap = if build.active_weapon_set() == 2 { " Swap" } else { "" };
    let class = |hand: &str| {
        let item = set.slots.get(&format!("{hand}{swap}")).and_then(|id| build.items.get(id))?;
        bases.and_then(|bases| bases.for_item(item)).map(|base| base.item_class.as_str())
    };
    class("Weapon 1").is_none() && class("Weapon 2").is_some_and(|class| !matches!(class, "Shield" | "Quiver"))
}

fn jewel_node(slot: &str) -> Option<u32> {
    slot.strip_prefix("Jewel ").and_then(|node| node.parse().ok())
}

fn active_set(build: &mut Build) -> Result<&mut redux_core::ItemSet> {
    let id = build.active_item_set_ref().map(|set| set.id);
    let set = build.item_sets.iter_mut().find(|set| Some(set.id) == id);
    set.ok_or_else(|| Error::InvalidData("the build has no item set".into()))
}

fn worn_slots(build: &mut Build) -> Result<&mut FxHashMap<String, u32>> {
    Ok(&mut active_set(build)?.slots)
}

/// Slots that another worn item keeps empty, such as the body armour under The Bringer of Rain.
fn disabled_slots(build: &Build) -> Vec<String> {
    let ignored = config_checked(build, "ignoreItemDisablers");
    let Some(set) = build.active_item_set_ref().filter(|_| !ignored) else { return Vec::new() };
    let mut disabled = Vec::new();
    for (slot, id) in &set.slots {
        let Some(item) = build.items.get(id) else { continue };
        for line in item.all_mod_lines() {
            let other = |first: &str, second: &str| if slot.starts_with(first) { slot.replacen(first, second, 1) } else { slot.replacen(second, first, 1) };
            let text = line.text.trim();
            if text.eq_ignore_ascii_case("uses both hand slots") {
                disabled.push(other("Weapon 1", "Weapon 2"));
                continue;
            }
            let Some(kind) = text.strip_prefix("Can't use ") else { continue };
            disabled.push(match kind.to_ascii_lowercase().as_str() {
                "body armour" | "chest armour" => "Body Armour".into(),
                "helmet" | "helmets" => "Helmet".into(),
                "amulets" => "Amulet".into(),
                "belts" => "Belt".into(),
                "other rings" => other("Ring 1", "Ring 2"),
                "flask in fifth slot" if !holds_tincture(build, "Flask 5") => "Flask 5".into(),
                _ => continue,
            });
        }
    }
    disabled
}

fn holds_tincture(build: &Build, slot: &str) -> bool {
    let id = build.active_item_set_ref().and_then(|set| set.slots.get(slot));
    id.and_then(|id| build.items.get(id)).is_some_and(|item| item.base_name.contains("Tincture"))
}

/// Off-hand slots that a new main-hand item leaves no room for.
fn held_beside(build: &Build, slot: &str, item: &Item, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>) -> Vec<String> {
    let class = |item: &Item| bases.and_then(|bases| bases.for_item(item)).map(|base| base.item_class.as_str());
    let Some(main) = class(item).filter(|_| slot.starts_with("Weapon 1")) else { return Vec::new() };
    let Some(set) = build.active_item_set_ref() else { return Vec::new() };
    let off_hands = set.slots.iter().filter(|(name, _)| name.starts_with("Weapon 2"));
    if build.game == Game::Poe1 {
        let both_hands = main == "Staff" || main.starts_with("Two Hand");
        return off_hands.filter(|_| both_hands).map(|(name, _)| name.clone()).collect();
    }
    let weapon_set = build.active_weapon_set();
    let main_slot = match weapon_set {
        2 => "Weapon 1 Swap",
        3 => "Weapon 1 Set 3",
        _ => "Weapon 1",
    };
    if slot != main_slot || !is_two_handed(build.game, main) {
        return Vec::new();
    }
    let lines = match (tree, build.active_spec_ref()) {
        (Some(tree), Some(spec)) => spec.resolved_stat_lines(tree, weapon_set, &build.class_name, &build.ascend_class_name),
        _ => Vec::new(),
    };
    let allows = |wanted: &str| lines.iter().any(|(_, line)| line.to_ascii_lowercase().contains(wanted));
    let stays = |off: &Item| {
        let off_class = class(off).unwrap_or_default();
        let common = !matches!(off.rarity, ItemRarity::Unique | ItemRarity::Relic);
        match (main, off_class) {
            ("Bow", "Quiver") => true,
            ("Bow", "Wand") => allows("you can equip a wand while wielding a bow"),
            ("Staff", "Focus") => allows("you can equip a focus while wielding a staff"),
            ("Talisman", "Sceptre") => common && allows("you can equip a non-unique sceptre while wielding a talisman"),
            _ => {
                main.starts_with("Two Hand")
                    && off_class != "Quiver"
                    && allows("you can wield two-handed axes, maces and swords in one hand")
            }
        }
    };
    off_hands.filter(|(_, id)| build.items.get(id).is_none_or(|off| !stays(off))).map(|(name, _)| name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(slots: &[(&str, u32, &str)]) -> SwapBase {
        let mut build = Build::empty(Game::Poe2);
        let mut set = redux_core::ItemSet { id: 1, ..Default::default() };
        for &(slot, id, raw) in slots {
            build.items.insert(id, parse_item_text(id, raw, FxHashMap::default()));
            set.slots.insert(slot.to_string(), id);
        }
        build.active_item_set = 1;
        build.item_sets = vec![set];
        SwapBase { build, next_id: 90 }
    }

    const RAIN: &str = "Rarity: UNIQUE\nThe Bringer of Rain\nDecorated Helm\nImplicits: 0\nCan't use Body Armour";
    const VEST: &str = "Rarity: NORMAL\nSlipstrike Vest\nImplicits: 0";

    fn worn(build: &Build) -> Vec<&str> {
        let mut slots: Vec<&str> = build.item_sets[0].slots.keys().map(String::as_str).collect();
        slots.sort_unstable();
        slots
    }

    #[test]
    fn removes_and_replaces_one_slot() {
        let base = base(&[("Helmet", 1, VEST), ("Boots", 2, VEST)]);
        let removed = base.with(ItemChange::Replace { slot: "Boots", item: None }, None, None).unwrap();
        assert_eq!(worn(&removed), ["Helmet"]);
        let replaced = base.with(ItemChange::Replace { slot: "Boots", item: Some(VEST) }, None, None).unwrap();
        assert_eq!(replaced.item_sets[0].slots["Boots"], 90);
        assert_eq!(worn(base.build()), ["Boots", "Helmet"]);
    }

    #[test]
    fn an_item_that_blocks_a_slot_keeps_it_empty() {
        let base = base(&[("Helmet", 1, RAIN)]);
        let swapped = base.with(ItemChange::Replace { slot: "Body Armour", item: Some(VEST) }, None, None).unwrap();
        assert_eq!(worn(&swapped), ["Helmet"]);
    }

    #[test]
    fn an_unworn_charm_is_used_first() {
        let charm = "Rarity: NORMAL\nRuby Charm\nImplicits: 0";
        let base = base(&[("Charm 1", 1, charm)]);
        let toggled = base.with(ItemChange::Toggle { slot: None, item: charm }, None, None).unwrap();
        assert_eq!(worn(&toggled), [UNWORN_CHARM, "Charm 1"]);
    }

    #[test]
    fn poe1_leaves_jewels_that_allocate_unconnected_passives_to_pob() {
        let mut base = base(&[("Boots", 1, VEST)]);
        base.build.game = Game::Poe1;
        let leap = "Rarity: UNIQUE\nIntuitive Leap\nViridian Jewel\nRadius: Small\nImplicits: 0\nPassive Skills in Radius can be Allocated without being connected to your tree";
        assert!(base.with(ItemChange::Replace { slot: "Jewel 26196", item: Some(leap) }, None, None).is_err());
        assert!(base.with(ItemChange::Replace { slot: "Boots", item: None }, None, None).is_ok());
    }

    #[test]
    fn a_change_without_an_item_set_is_an_error() {
        let base = SwapBase { build: Build::empty(Game::Poe2), next_id: 1 };
        assert!(base.with(ItemChange::Replace { slot: "Boots", item: None }, None, None).is_err());
    }
}
