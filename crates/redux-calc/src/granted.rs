use std::borrow::Cow;

use redux_core::{Build, Game, Gem, Item, NodeId, PassiveTree, SkillSet, SocketGroup};
use redux_data::{GrantedEffectDef, ItemBaseIndex, SkillDatabase};
use rustc_hash::FxHashSet;

use crate::env::forbidden_notable;
use crate::gear_state::{excluded_after, slot_suffix, usable_with, Hands, SHAPESHIFT_ATTACKS};
use crate::gem_level::{highest_level_at, NATURAL_MAX_LEVEL};
use crate::item_swap::{held_beside, poe1_triggered_skill, poe2_granted_skill, poe2_variant_on};
use crate::passive_radius::{drop_items_the_tree_forbids, poe1_supported_nodes, without_orphans};

const DEFAULT_ATTACK: &str = "Default Attack";
const SLOTS: [&str; 24] = [
    "Weapon 1", "Weapon 2", "Weapon 1 Swap", "Weapon 2 Swap", "Weapon 1 Set 3", "Weapon 2 Set 3", "Helmet", "Body Armour", "Gloves", "Boots",
    "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Charm 1", "Charm 2", "Charm 3", "Flask 1", "Flask 2", "Flask 3", "Flask 4", "Flask 5", "Graft 1",
];

struct Grant {
    source: String,
    slot: Option<String>,
    skill_id: String,
    name: String,
    level: u32,
    quality: u32,
    weapon_set: Option<u32>,
    /// The item behind a default attack.
    held: Option<String>,
}

impl Grant {
    fn gem(&self, game: Game, skills: &SkillDatabase) -> Gem {
        // PoE1 keeps no gem for the skill of an item.
        let own = skills.gem_for_effect("", &self.skill_id).filter(|own| game == Game::Poe2 && own.granted_effect_id == self.skill_id);
        Gem {
            skill_id: self.skill_id.clone(),
            gem_id: own.map(|own| own.game_id.clone()).unwrap_or_default(),
            variant_id: own.and_then(|own| own.variant_id.clone()),
            name_spec: own.map_or(&self.name, |own| &own.name).clone(),
            level: self.level,
            quality: self.quality,
            count: 1,
            enabled: true,
            enable_global: [true, game == Game::Poe2],
            ..Default::default()
        }
    }

    fn excluded(&self) -> Option<[bool; 3]> {
        self.weapon_set.map(|own| [1, 2, 3].map(|set| set != own))
    }
}

fn weapon_set_of(slot: &str) -> Option<u32> {
    let own = slot.strip_prefix("Weapon ")?;
    Some(if own.ends_with(" Set 3") { 3 } else if own.ends_with(" Swap") { 2 } else { 1 })
}

fn is_ours(source: &str) -> bool {
    source == DEFAULT_ATTACK || source.starts_with("Item:") || source.starts_with("Tree:")
}

/// Endings of a trigger line that PoB does not read.
const POE1_UNREAD: [&str; 8] = [
    "when you use a Socketed Skill",
    "Damage, ignoring Curse Limit",
    "when you Cast a Curse Spell",
    "when you use a Flask",
    "when you cast an Elemental Spell",
    "when an enemy dies while Ignited by you",
    "seconds in sequence",
    "with a 0.25 second cooldown",
];

fn granted_by_line<'a>(game: Game, line: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    if game == Game::Poe2 {
        // A line with a skill's older name grants nothing in PoB.
        if line.trim() == "Grants Skill: Sorcery Ward" {
            return Some((1, skills.effects.get("SorceryWardPlayer")?));
        }
        return poe2_granted_skill(line, skills);
    }
    let text = line.trim();
    if text.eq_ignore_ascii_case("You can hire a Mercenary permanently") {
        return Some((1, skills.effects.get("CallMercenary")?));
    }
    let text = text.strip_suffix(", which will be used by Shaper Memory").unwrap_or(text);
    let usable = |effect: &&GrantedEffectDef| (!effect.hidden || effect.from_item || effect.from_tree) && !effect.id.ends_with("Mercenary");
    let named = |name: &str| skills.effects.values().filter(usable).filter(|effect| effect.name == name).max_by_key(|effect| &effect.id);
    if let Some(name) = text.strip_prefix("Grants ").map(|rest| rest.strip_suffix(" Skill").unwrap_or(rest)).filter(|name| !name.contains(|c: char| c.is_ascii_digit())) {
        return Some((1, named(name)?));
    }
    let known = text.strip_prefix("Grants Level ").map(|rest| rest.strip_suffix(" Skill").unwrap_or(rest));
    let Some(granted) = known else {
        if POE1_UNREAD.iter().any(|end| text.ends_with(end)) {
            return None;
        }
        return poe1_triggered_skill(text, skills);
    };
    let (level, name) = granted.split_once(' ')?;
    Some((level.parse().ok()?, named(name)?))
}

/// False for a line such as "if 5 Warlord Items are Equipped" while fewer are worn.
fn wears_enough(build: &Build, line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    let Some((count, influence)) = line.rsplit_once(" if ").and_then(|(_, rest)| rest.strip_suffix(" items are equipped")?.split_once(' ')) else { return true };
    let Ok(count) = count.parse::<usize>() else { return true };
    build.equipped_items().iter().filter(|(_, item)| crate::gear_state::has_influence(item, &[influence])).count() >= count
}

fn passives_from_gear(build: &Build, tree: &PassiveTree) -> FxHashSet<NodeId> {
    let worn = worn_items(build);
    let named = |line: &str| {
        let name = line.trim().strip_prefix("Allocates ")?;
        tree.notable_by_name(name).or_else(|| tree.ascendancy_notable_by_name(name)).map(|node| node.id)
    };
    let from_items = worn.iter().flat_map(|(_, item)| item.all_mod_lines()).filter_map(|line| named(&line.text));
    from_items.chain(forbidden_notable(build, tree).map(|node| node.id)).collect()
}

fn worn_items(build: &Build) -> Vec<(String, &Item)> {
    let Some(set) = build.active_item_set_ref() else { return Vec::new() };
    let order = |slot: &str| SLOTS.iter().position(|own| *own == slot).unwrap_or(SLOTS.len());
    let mut slots: Vec<(&String, &u32)> = set.slots.iter().collect();
    slots.sort_by_key(|(slot, _)| (order(slot), slot.as_str()));
    let mut worn: Vec<(String, &Item)> = slots.into_iter().filter_map(|(slot, id)| Some((slot.clone(), build.items.get(id)?))).collect();
    let mut jewels = build.socketed_jewels();
    jewels.sort_by_key(|(socket, _)| *socket);
    worn.extend(jewels.into_iter().map(|(socket, jewel)| (format!("Jewel {socket}"), jewel)));
    worn
}

fn weapon_sets(build: &Build, tree: &PassiveTree) -> u32 {
    let in_use = || build.active_item_set_ref().is_some_and(|set| set.weapon_set == 3);
    let from_tree = || build.active_spec_ref().is_some_and(|spec| spec.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name).iter().any(|(_, line)| adds_weapon_set(line)));
    let from_items = || worn_items(build).iter().flat_map(|(_, item)| item.all_mod_lines()).any(|line| adds_weapon_set(&line.text));
    if in_use() || from_tree() || from_items() { 3 } else { 2 }
}

pub fn adds_weapon_set(line: &str) -> bool {
    line.to_ascii_lowercase().contains("gain an additional weapon set")
}

/// The full name of an item: its title and its base.
pub fn shown_name(item: &Item) -> String {
    if item.name == item.base_name {
        return item.name.clone();
    }
    let base = match (item.base_name.find(" ("), item.base_name.rfind(')')) {
        (Some(from), Some(to)) if to > from + 2 => format!("{}{}", &item.base_name[..from], &item.base_name[to + 1..]),
        _ => item.base_name.clone(),
    };
    format!("{}, {base}", item.name)
}

/// Gives each group without a number its own.
pub fn number_groups(build: &mut Build) {
    let groups = || build.skill_sets.iter().flat_map(|set| set.groups.iter().chain(&set.removed_groups));
    let mut last = groups().map(|group| group.id).max().unwrap_or(0);
    for group in build.skill_sets.iter_mut().flat_map(|set| &mut set.groups).filter(|group| group.id == 0) {
        last += 1;
        group.id = last;
    }
}

/// A skill that a worn item gives, or the attack of a weapon.
pub struct GearSkill {
    pub skill_id: String,
    pub level: u32,
    pub slot: String,
    /// The weapon set of a default attack.
    pub attack_of: Option<u32>,
}

pub fn gear_skills(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) -> Vec<GearSkill> {
    let own = grants(build, tree, bases, skills).into_iter();
    own.filter_map(|own| {
        let attack_of = own.weapon_set.filter(|_| own.source == DEFAULT_ATTACK);
        Some(GearSkill { skill_id: own.skill_id, level: own.level, slot: own.slot?, attack_of })
    })
    .collect()
}

fn grants(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) -> Vec<Grant> {
    let mut out: Vec<Grant> = Vec::new();
    let game = build.game;
    if let Some(spec) = build.active_spec_ref() {
        let mut reached = spec.clone();
        reached.allocated.extend(passives_from_gear(build, tree));
        let mut lines = reached.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name);
        lines.extend(crate::env::cluster_passives(build, tree, bases).into_iter().flat_map(|(id, node)| node.stats.iter().map(move |line| (id, line.clone()))));
        lines.sort_by_key(|(node, _)| *node);
        for (node, line) in lines {
            let Some((level, effect)) = granted_by_line(game, &line, skills) else { continue };
            let level = if game == Game::Poe2 { highest_level_at(effect, build.level).min(NATURAL_MAX_LEVEL) } else { level };
            // PoB gives the skill of a PoE1 passive no name.
            let name = if game == Game::Poe2 { effect.name.clone() } else { String::new() };
            out.push(Grant { source: format!("Tree:{node}"), slot: None, skill_id: effect.id.clone(), name, level, quality: 0, weapon_set: None, held: None });
        }
    }
    let is_slot = |slot: &str| SLOTS.contains(&slot) || slot.starts_with("Jewel ") || slot.contains(" Socket ") || slot.starts_with("Flask") || slot.starts_with("Charm") || slot.starts_with("Graft");
    let sets = weapon_sets(build, tree);
    for (slot, item) in worn_items(build).into_iter().filter(|(slot, _)| is_slot(slot) && weapon_set_of(slot).is_none_or(|set| set <= sets)) {
        let source = format!("Item:{}:{}", item.id, shown_name(item));
        for line in item.all_mod_lines() {
            if game == Game::Poe1 && !wears_enough(build, &line.text) {
                continue;
            }
            let Some((level, effect)) = granted_by_line(game, &line.text, skills) else { continue };
            let effect = if game == Game::Poe2 { poe2_variant_on(item, effect, skills) } else { effect };
            let known = |own: &&mut Grant| own.source == source && own.slot.as_deref() == Some(&slot) && own.skill_id == effect.id;
            if let Some(own) = out.iter_mut().find(known).filter(|_| game == Game::Poe2) {
                own.level = level;
                continue;
            }
            out.push(Grant {
                source: source.clone(),
                slot: Some(slot.clone()),
                skill_id: effect.id.clone(),
                name: effect.name.clone(),
                level,
                quality: if game == Game::Poe2 { item.quality } else { 0 },
                weapon_set: weapon_set_of(&slot).filter(|_| game == Game::Poe2),
                held: None,
            });
        }
    }
    if game == Game::Poe2 {
        add_default_attacks(build, tree, bases, skills, &mut out);
    }
    out
}

fn add_default_attacks(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase, out: &mut Vec<Grant>) {
    let sets = weapon_sets(build, tree);
    let worn = worn_items(build);
    for set in 1..=sets {
        for (hand, gem_id) in Hands::of_set(build, Some(tree), bases, set).default_attacks(set) {
            let slot = format!("{hand}{}", slot_suffix(set));
            let chosen = build.active_skill_set_ref().filter(|_| gem_id == "WolfShred").and_then(|own| chosen_form(build, own, &slot, (set, sets), skills));
            let named = || skills.resolve_effect("", &format!("Metadata/Items/Gems/SkillGem{gem_id}"), None, "");
            let Some(effect) = chosen.or_else(named) else { continue };
            out.push(Grant {
                source: DEFAULT_ATTACK.into(),
                held: worn.iter().find(|(own, _)| *own == slot).map(|(_, item)| format!("Item:{}:{}", item.id, shown_name(item))),
                slot: Some(slot),
                skill_id: effect.id.clone(),
                name: effect.name.clone(),
                level: highest_level_at(effect, build.level).min(NATURAL_MAX_LEVEL),
                quality: 0,
                weapon_set: Some(set),
            });
        }
    }
}

const REMOVED: [&str; 3] = ["removedSource", "removedSlot", "removedSkillId"];

fn removed_key(group: &SocketGroup) -> [&str; 3] {
    REMOVED.map(|key| group.unread.attrs.iter().find(|(own, _)| own == key).map_or("", |(_, value)| value.as_str()))
}

/// Puts the groups of removed skills in the order PoB saves them in.
pub fn order_removed_groups(build: &mut Build) {
    build.skill_sets.iter_mut().for_each(|set| set.removed_groups.sort_by(|a, b| removed_key(a).cmp(&removed_key(b))));
}

fn customised(group: &SocketGroup, opened: bool) -> bool {
    let locked = group.slot.as_deref().and_then(weapon_set_of).is_some() && !(opened && group.source.as_deref() != Some(DEFAULT_ATTACK));
    group.gems.len() > 1
        || !group.label.trim().is_empty()
        || !group.enabled
        || group.include_in_full_dps
        || group.group_count.is_some()
        || !locked && group.excluded_weapon_sets.contains(&true)
        || group.main_active_skill > 1
        || group.unread.attrs.iter().any(|(name, value)| name == "mainActiveSkillCalcs" && !matches!(value.as_str(), "1" | "nil"))
}

fn remember(set: &mut SkillSet, mut group: SocketGroup, opened: bool) {
    if !customised(&group, opened) || group.gems.is_empty() {
        return;
    }
    let own = group.gems.remove(0);
    let key = [group.source.take().unwrap_or_default(), group.slot.take().unwrap_or_default(), own.skill_id];
    group.unread.attrs.retain(|(name, _)| !REMOVED.contains(&name.as_str()));
    group.unread.attrs.extend(REMOVED.iter().map(|name| name.to_string()).zip(key));
    let same = removed_key(&group).map(str::to_string);
    set.removed_groups.retain(|other| removed_key(other).iter().zip(&same).any(|(a, b)| a != b));
    set.removed_groups.push(group);
}

fn restored(set: &mut SkillSet, grant: &Grant, skills: &SkillDatabase) -> Option<SocketGroup> {
    let key = [grant.source.as_str(), grant.slot.as_deref().unwrap_or_default(), grant.skill_id.as_str()];
    let index = set.removed_groups.iter().position(|group| removed_key(group) == key)?;
    let mut group = set.removed_groups.remove(index);
    group.unread.attrs.retain(|(name, _)| !REMOVED.contains(&name.as_str()) && name != "removed");
    group.gems.insert(0, grant.gem(Game::Poe2, skills));
    Some(group)
}

/// As many minions as a granted skill asks for and gives without Spirit.
fn free_minions(effect: &GrantedEffectDef) -> Option<u32> {
    let constant = |name: &str| effect.constant_stats.iter().find(|(stat, _)| stat == name).map(|(_, value)| *value as u32);
    effect.has_skill_type("MultipleReservation").then(|| Some(constant("skill_desired_initial_amount")?.min(constant("first_X_minions_have_0_base_spirit_reservation")?)))?
}

fn level_in_table(effect: &GrantedEffectDef, level: u32) -> u32 {
    if effect.levels.contains_key(&level) {
        return level;
    }
    let known = (1..).take_while(|level| effect.levels.contains_key(level)).count() as u32;
    if known > 0 { level.clamp(1, known) } else { effect.levels.keys().min().copied().unwrap_or(level) }
}

/// The group a grant takes, and the group that goes because that one replaces it.
fn matching(build: &Build, set: &SkillSet, grant: &Grant, taken: &[bool], (sets, opened): (u32, bool), skills: &SkillDatabase) -> (Option<usize>, Option<usize>) {
    let same_skill = |group: &SocketGroup| group.gems.first().is_some_and(|gem| gem.skill_id == grant.skill_id);
    let owned = |group: &SocketGroup| group.source.as_deref() == Some(&grant.source) && group.slot == grant.slot && same_skill(group);
    let effect = skills.effects.get(&grant.skill_id);
    let same_level = |group: &SocketGroup| group.gems[0].level == grant.level;
    if build.game == Game::Poe1 {
        return (set.groups.iter().position(|group| owned(group) && same_level(group)), None);
    }
    let default = grant.source == DEFAULT_ATTACK;
    let from_here = effect.is_some_and(|effect| if grant.slot.is_some() { effect.from_item } else { effect.from_tree });
    let adopts = |group: &SocketGroup| {
        let in_all = (1..=sets).all(|set| !group.excluded_weapon_sets[set as usize - 1]);
        let own_set = Some(group.weapon_set(build.active_weapon_set())) == grant.weapon_set;
        group.source.is_none() && same_skill(group) && if default { in_all || own_set } else { from_here && same_level(group) }
    };
    // Older builds keep a default attack under the weapon that grants it.
    let older = |group: &SocketGroup| default && same_skill(group) && group.slot == grant.slot && group.source.is_some() && group.source == grant.held;
    let own = set.groups.iter().rposition(owned);
    let free = |index: usize| !taken.get(index).copied().unwrap_or(false);
    let known = set.groups.iter().enumerate().find(|(index, group)| older(group) || free(*index) && adopts(group)).map(|(index, _)| index);
    let (Some(own), Some(known)) = (own, known) else { return (known.or(own), None) };
    let supports = |group: &SocketGroup, beside: Option<&SocketGroup>| {
        let is_support = |gem: &Gem| skills.effects.get(&gem.skill_id).is_some_and(|effect| effect.support);
        group.gems.iter().any(|gem| is_support(gem) && !beside.is_some_and(|other| holds(other, gem)))
    };
    let (mine, theirs) = (&set.groups[own], &set.groups[known]);
    if default && theirs.source.is_none() && supports(theirs, None) && supports(mine, Some(theirs)) {
        return (Some(own), None);
    }
    if theirs.source.is_some() && customised(mine, opened) { (Some(own), Some(known)) } else { (Some(known), Some(own)) }
}

fn holds(group: &SocketGroup, gem: &Gem) -> bool {
    group.gems.iter().any(|own| !gem.gem_id.is_empty() && own.gem_id == gem.gem_id || !gem.skill_id.is_empty() && own.skill_id == gem.skill_id)
}

/// The basic attack of the Shapeshift form chosen for a Talisman.
fn chosen_form<'a>(build: &Build, set: &SkillSet, slot: &str, (weapon_set, sets): (u32, u32), skills: &'a SkillDatabase) -> Option<&'a GrantedEffectDef> {
    let rank = |id: &str| {
        let removed = set.removed_groups.iter().any(|group| removed_key(group) == [DEFAULT_ATTACK, slot, id]);
        let start = if removed { 2 } else { u32::from(id == "WolfShredPlayer") };
        let own = set.groups.iter().filter(|group| group.gems.first().is_some_and(|gem| gem.skill_id == id)).filter_map(|group| {
            if group.source.as_deref() == Some(DEFAULT_ATTACK) && group.slot.as_deref() == Some(slot) {
                return Some(5);
            }
            let in_all = (1..=sets).all(|set| !group.excluded_weapon_sets[set as usize - 1]);
            let fits = in_all || group.weapon_set(build.active_weapon_set()) == weapon_set;
            (group.source.is_none() && fits).then_some(if in_all { 3 } else { 4 })
        });
        own.max().map_or(start, |own| own.max(start))
    };
    let best = SHAPESHIFT_ATTACKS.iter().rev().max_by_key(|id| rank(id))?;
    skills.effects.get(*best)
}


fn regrant(build: &mut Build, calcs_group: &mut usize, opened: bool, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) {
    let mut usable = Cow::Borrowed(&*build);
    drop_items_the_tree_forbids(&mut usable, Some(tree));
    let mut granted = grants(&usable, tree, bases, skills);
    for grant in &mut granted {
        if let Some(effect) = skills.effects.get(&grant.skill_id) {
            grant.level = level_in_table(effect, grant.level);
        }
    }
    let worn: Vec<(String, u32)> = worn_items(&usable).into_iter().map(|(slot, item)| (slot, item.id)).collect();
    let mut passives = passives_from_gear(&usable, tree);
    passives.extend(build.active_spec_ref().into_iter().flat_map(|spec| spec.allocated.iter().copied()));
    let (game, sets) = (build.game, weapon_sets(build, tree));
    let mut main = build.main_group_index();
    let index = build.skill_sets.iter().position(|set| set.id == build.active_skill_set).unwrap_or(0);
    let Some(mut own) = build.skill_sets.get_mut(index).map(std::mem::take) else { return };
    let set = &mut own;
    let mut kept = vec![false; set.groups.len()];
    let mut merged = Vec::new();
    for grant in &granted {
        let (found, replaced) = matching(build, set, grant, &kept, (sets, opened), skills);
        if let (Some(at), Some(old)) = (found, replaced) {
            let gems: Vec<Gem> = set.groups[old].gems.iter().skip(1).filter(|gem| !holds(&set.groups[at], gem)).cloned().collect();
            set.groups[at].gems.extend(gems);
            main = if main == old { at } else { main };
            *calcs_group = if *calcs_group == old { at } else { *calcs_group };
            merged.push(old);
        }
        let at = found.unwrap_or_else(|| {
            let known = (game == Game::Poe2).then(|| restored(set, grant, skills)).flatten();
            let group_count = skills.effects.get(&grant.skill_id).and_then(free_minions).filter(|_| game == Game::Poe2);
            set.groups.push(known.unwrap_or_else(|| SocketGroup { enabled: true, main_active_skill: 1, group_count, ..Default::default() }));
            kept.push(false);
            set.groups.len() - 1
        });
        kept[at] = true;
        let group = &mut set.groups[at];
        (group.source, group.slot) = (Some(grant.source.clone()), grant.slot.clone());
        if let Some(excluded) = grant.excluded() {
            group.excluded_weapon_sets = excluded;
        }
        if game == Game::Poe1 {
            group.gems.truncate(1);
        }
        match group.gems.first_mut() {
            Some(gem) => {
                gem.level = grant.level;
                if game == Game::Poe2 {
                    let own = grant.gem(game, skills);
                    (gem.gem_id, gem.variant_id, gem.name_spec) = (own.gem_id, own.variant_id, own.name_spec);
                    (gem.quality, gem.enabled, gem.count, gem.enable_global) = (own.quality, true, 1, own.enable_global);
                    (gem.corrupted, gem.corrupt_level) = (false, 0);
                }
            }
            None => group.gems.push(grant.gem(game, skills)),
        }
    }
    // A grant this list cannot name keeps its group for as long as its item stays.
    let has_source = |group: &SocketGroup| {
        let Some(source) = group.source.as_deref().filter(|source| is_ours(source)) else { return true };
        if let Some(node) = source.strip_prefix("Tree:") {
            let no_skill = group.gems.first().is_some_and(|gem| gem.skill_id.is_empty());
            return no_skill && game == Game::Poe1 && node.parse().is_ok_and(|node: NodeId| passives.contains(&node));
        }
        if game == Game::Poe2 && source.starts_with("Item:") {
            return false;
        }
        let id = source.strip_prefix("Item:").and_then(|own| own.split(':').next()?.parse::<u32>().ok());
        let own_grants = granted.iter().any(|grant| grant.source == source && grant.slot == group.slot);
        let paired = |grant: &Grant| grant.held.as_deref() == Some(source) && grant.slot == group.slot && group.gems.first().is_some_and(|gem| gem.skill_id == grant.skill_id);
        id.is_some_and(|id| !own_grants && !granted.iter().any(paired) && worn.iter().any(|(slot, own)| *own == id && group.slot.as_ref().is_none_or(|own| own == slot)))
    };
    let mut place = 0;
    let (mut new_main, mut new_calcs) = (None, None);
    let mut lost = Vec::new();
    let groups = std::mem::take(&mut set.groups);
    for (index, group) in groups.into_iter().enumerate() {
        if merged.contains(&index) {
            continue;
        }
        if !kept[index] && !has_source(&group) {
            lost.push(group);
            continue;
        }
        if index == main {
            new_main = Some(place);
        }
        if index == *calcs_group {
            new_calcs = Some(place);
        }
        place += 1;
        set.groups.push(group);
    }
    if game == Game::Poe2 {
        lost.into_iter().for_each(|group| remember(set, group, opened));
    }
    if let Some(own_set) = build.skill_sets.get_mut(index) {
        *own_set = own;
    }
    if game == Game::Poe2 {
        if let Some(main) = new_main {
            build.main_socket_group = main as u32 + 1;
        }
        *calcs_group = new_calcs.unwrap_or(*calcs_group);
    }
    let last = place.saturating_sub(1);
    build.main_socket_group = build.main_socket_group.clamp(1, last as u32 + 1);
    *calcs_group = (*calcs_group).min(last);
}

/// The off-hand slots that cannot stay filled beside the new item.
pub fn off_hands_that_leave(build: &Build, slot: &str, item: Option<&Item>, tree: &PassiveTree, bases: &ItemBaseIndex) -> Vec<String> {
    held_beside(build, slot, item, Some(tree), Some(bases))
}

/// The groups whose weapon sets PoB checks again. The others are checked for the weapon set in use only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Refit {
    #[default]
    InUse,
    /// The build was opened just now, so its groups do not hold their items yet.
    Opened,
    Group(u32),
    Every,
}

/// What follows from an edit: passives without a route, items the tree forbids and the skills that gear and passives grant.
pub fn after_edit(
    build: &mut Build,
    calcs_group: &mut usize,
    refit: Refit,
    tree: &PassiveTree,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
) {
    drop_orphans(build, tree, bases);
    regrant(build, calcs_group, refit == Refit::Opened, tree, bases, skills);
    number_groups(build);
    if build.game == Game::Poe2 {
        fit_weapon_sets(build, refit, tree, bases, skills);
    } else {
        build.main_socket_group = usable_main(build, build.main_group_index(), skills) as u32 + 1;
        *calcs_group = usable_main(build, *calcs_group, skills);
    }
}

/// PoE1 uses the skill that calls a mercenary through the mercenary's own groups.
fn usable_main(build: &Build, index: usize, skills: &SkillDatabase) -> usize {
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let is_call = |gem: &Gem| gem.skill_id == "CallMercenary";
    let supports = |gem: &Gem| skills.effects.get(&gem.skill_id).is_none_or(|own| own.support);
    let calls = |group: &SocketGroup| group.gems.iter().any(is_call) && group.gems.iter().all(|gem| is_call(gem) || supports(gem));
    let summoned = groups.iter().any(|group| group.enabled && group.gems.iter().any(|gem| gem.enabled && is_call(gem)));
    let Some(group) = groups.get(index).filter(|group| group.mercenary || calls(group)) else { return index };
    if group.mercenary && summoned {
        return index;
    }
    let others = || groups.iter().enumerate().filter(|(_, group)| !calls(group));
    let hired = others().find(|(_, group)| group.mercenary).filter(|_| summoned);
    hired.or_else(|| others().find(|(_, group)| !group.mercenary)).map_or(index, |(at, _)| at)
}

/// Takes the passives of the open tree away that nothing connects.
pub fn drop_orphans(build: &mut Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) {
    if let Cow::Owned(changed) = without_orphans(build, Some(tree)) {
        *build = changed;
    }
    if build.game == Game::Poe1 {
        crate::env::move_old_cluster_sockets(build, tree, bases);
        let supported = poe1_supported_nodes(build, tree, bases);
        let index = build.active_spec.saturating_sub(1);
        if let Some(spec) = build.specs.get_mut(index) {
            // Passives of a cluster jewel, from 65536 on, go with the jewel.
            spec.allocated.retain(|id| supported.contains(id) || *id < 1 << 16 && tree.node_by_id(*id).is_none());
        }
    }
}

/// A group is limited to the sets it works in once PoB has calculated every set.
fn fit_weapon_sets(build: &mut Build, refit: Refit, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) {
    let hands: Vec<Hands> = (1..=weapon_sets(build, tree)).map(|set| Hands::of_set(build, Some(tree), bases, set)).collect();
    let (game, active, main) = (build.game, build.active_skill_set, build.main_group_index());
    let selected = build.active_item_set_ref().map_or(1, |set| set.weapon_set).clamp(1, 3);
    let index = build.skill_sets.iter().position(|set| set.id == active).unwrap_or(0);
    let Some(own) = build.skill_sets.get_mut(index) else { return };
    let locked = |group: &SocketGroup| {
        let held = group.source.as_deref().is_some_and(|source| source == DEFAULT_ATTACK || source.starts_with("Item:"));
        held && group.slot.as_deref().is_some_and(|slot| weapon_set_of(slot).is_some())
    };
    let fits: Vec<Option<Vec<bool>>> = own.groups.iter().map(|group| usable_with(game, group, &hands, skills).filter(|_| group.enabled && !locked(group))).collect();
    let sets = hands.len() as u32;
    let calculated = |groups: &[SocketGroup]| -> (u32, Vec<bool>) {
        let in_use = groups.get(main).map_or(selected, |group| group.weapon_set(selected));
        // PoB calculates another set only for a skill that is limited to it.
        let is_known = |set| set == in_use || groups.iter().any(|group| {
            let counts = group.source.as_deref() != Some(DEFAULT_ATTACK) || group.gems.len() > 1 || group.include_in_full_dps;
            group.enabled && counts && group.weapon_set(selected) == set
        });
        (in_use, (1..=sets).map(is_known).collect())
    };
    let pass = |groups: &mut [SocketGroup], refit: Refit, in_use: u32, known: &mut Vec<bool>| {
        let mut changed = false;
        for (group, valid) in groups.iter_mut().zip(&fits) {
            if refit == Refit::Group(group.id) && group.enabled {
                known.fill(true);
            }
            let Some(valid) = valid else { continue };
            if refit == Refit::Every || valid.get(in_use as usize - 1) == Some(&false) {
                known.fill(true);
            }
            if known.contains(&false) {
                continue;
            }
            let next = excluded_after(group.excluded_weapon_sets, valid);
            changed |= next != group.excluded_weapon_sets;
            group.excluded_weapon_sets = next;
        }
        changed
    };
    let (in_use, mut known) = calculated(&own.groups);
    let mut changed = pass(&mut own.groups, Refit::InUse, in_use, &mut known);
    // PoB calculates a build it opens more than once.
    for _ in 0..3 {
        if !changed || refit != Refit::Opened {
            break;
        }
        let (in_use, mut known) = calculated(&own.groups);
        changed = pass(&mut own.groups, Refit::InUse, in_use, &mut known);
    }
    // What the first pass found out still counts in the one for the edited group.
    if matches!(refit, Refit::Every | Refit::Group(_)) && pass(&mut own.groups, refit, in_use, &mut known) {
        let (in_use, mut known) = calculated(&own.groups);
        pass(&mut own.groups, Refit::InUse, in_use, &mut known);
    }
}

/// The skills a group can use, each with the place of its gem.
pub fn active_skills_of<'a>(group: &'a SocketGroup, skills: &'a SkillDatabase) -> Vec<(usize, &'a GrantedEffectDef)> {
    group.gems.iter().enumerate().filter(|(_, gem)| gem.enabled).flat_map(|(index, gem)| skills_of_gem(gem, skills).map(move |effect| (index, effect))).collect()
}

fn skills_of_gem<'a>(gem: &'a Gem, skills: &'a SkillDatabase) -> impl Iterator<Item = &'a GrantedEffectDef> {
    let own = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    let mut granted: Vec<&GrantedEffectDef> = Vec::new();
    if let Some(own) = own {
        granted.extend(skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id));
        if !granted.iter().any(|known| known.id == own.id) {
            granted.insert(0, own);
        }
    }
    let counts = |(at, effect): &(usize, &GrantedEffectDef)| !effect.support && (!effect.has_global_effect() || gem.enable_global.get(*at).copied().unwrap_or(false));
    granted.into_iter().enumerate().filter(counts).map(|(_, effect)| effect)
}
