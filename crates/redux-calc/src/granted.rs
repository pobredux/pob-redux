use std::borrow::Cow;

use redux_core::{Build, Game, Gem, Item, NodeId, PassiveTree, SkillSet, SocketGroup};
use redux_data::{GrantedEffectDef, ItemBaseIndex, SkillDatabase};
use rustc_hash::FxHashSet;

use crate::env::forbidden_notable;
use crate::gear_state::{resettle_weapon_sets, with_settled_weapon_sets, slot_suffix, Hands, MainSkill, SHAPESHIFT_ATTACKS};
use crate::gem_level::{highest_level_at, NATURAL_MAX_LEVEL};
use crate::item_swap::{held_beside, poe1_triggered_skill, poe2_granted_skill};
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
}

impl Grant {
    fn gem(&self) -> Gem {
        Gem {
            skill_id: self.skill_id.clone(),
            name_spec: self.name.clone(),
            level: self.level,
            quality: self.quality,
            count: 1,
            enabled: true,
            enable_global: [true, true],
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

fn granted_by_line<'a>(game: Game, line: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    if game == Game::Poe2 {
        return poe2_granted_skill(line, skills);
    }
    let text = line.trim();
    let Some(granted) = text.strip_prefix("Grants Level ").and_then(|rest| rest.strip_suffix(" Skill")) else {
        return poe1_triggered_skill(text, skills);
    };
    let (level, name) = granted.split_once(' ')?;
    let usable = |effect: &&GrantedEffectDef| (!effect.hidden || effect.from_item) && !effect.id.ends_with("Mercenary") && effect.name == name;
    Some((level.parse().ok()?, skills.effects.values().filter(usable).max_by_key(|effect| &effect.id)?))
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

fn grants(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) -> Vec<Grant> {
    let mut out: Vec<Grant> = Vec::new();
    let game = build.game;
    if let Some(spec) = build.active_spec_ref() {
        let mut reached = spec.clone();
        reached.allocated.extend(passives_from_gear(build, tree));
        let mut lines = reached.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name);
        lines.sort_by_key(|(node, _)| *node);
        for (node, line) in lines {
            let Some((level, effect)) = granted_by_line(game, &line, skills) else { continue };
            let level = if game == Game::Poe2 { highest_level_at(effect, build.level).min(NATURAL_MAX_LEVEL) } else { level };
            out.push(Grant { source: format!("Tree:{node}"), slot: None, skill_id: effect.id.clone(), name: effect.name.clone(), level, quality: 0, weapon_set: None });
        }
    }
    for (slot, item) in worn_items(build) {
        let source = format!("Item:{}:{}", item.id, item.name);
        for line in item.all_mod_lines() {
            let Some((level, effect)) = granted_by_line(game, &line.text, skills) else { continue };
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
            });
        }
    }
    if game == Game::Poe2 {
        add_default_attacks(build, tree, bases, skills, &mut out);
    }
    out
}

fn add_default_attacks(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase, out: &mut Vec<Grant>) {
    let uses_third = |set: &redux_core::ItemSet| set.weapon_set == 3 || set.slots.keys().any(|slot| slot.ends_with(" Set 3"));
    let sets = if build.active_item_set_ref().is_some_and(uses_third) { 3 } else { 2 };
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    for set in 1..=sets {
        for (hand, gem_id) in Hands::of_set(build, Some(tree), bases, set).default_attacks(set) {
            let slot = format!("{hand}{}", slot_suffix(set));
            let chosen = (gem_id == "WolfShred").then(|| {
                let own = |group: &&SocketGroup| group.source.as_deref() == Some(DEFAULT_ATTACK) && group.slot.as_ref() == Some(&slot);
                let mut forms = groups.iter().filter(own).filter_map(|group| group.gems.first());
                forms.find(|gem| SHAPESHIFT_ATTACKS.contains(&gem.skill_id.as_str())).and_then(|gem| skills.effects.get(&gem.skill_id))
            });
            let named = || skills.resolve_effect("", &format!("Metadata/Items/Gems/SkillGem{gem_id}"), None, "");
            let Some(effect) = chosen.flatten().or_else(named) else { continue };
            out.push(Grant {
                source: DEFAULT_ATTACK.into(),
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

fn customised(group: &SocketGroup) -> bool {
    let locked = group.slot.as_deref().and_then(weapon_set_of).is_some();
    group.gems.len() > 1
        || !group.label.trim().is_empty()
        || !group.enabled
        || group.include_in_full_dps
        || group.group_count.is_some()
        || !locked && group.excluded_weapon_sets.contains(&true)
        || group.main_active_skill > 1
}

fn remember(set: &mut SkillSet, mut group: SocketGroup) {
    if !customised(&group) || group.gems.is_empty() {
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

fn restored(set: &mut SkillSet, grant: &Grant) -> Option<SocketGroup> {
    let key = [grant.source.as_str(), grant.slot.as_deref().unwrap_or_default(), grant.skill_id.as_str()];
    let index = set.removed_groups.iter().position(|group| removed_key(group) == key)?;
    let mut group = set.removed_groups.remove(index);
    group.unread.attrs.retain(|(name, _)| !REMOVED.contains(&name.as_str()) && name != "removed");
    group.gems.insert(0, grant.gem());
    Some(group)
}

fn matching(set: &SkillSet, grant: &Grant, taken: &[bool], game: Game, skills: &SkillDatabase) -> Option<usize> {
    let same_skill = |group: &SocketGroup| group.gems.first().is_some_and(|gem| gem.skill_id == grant.skill_id);
    let free = || set.groups.iter().enumerate().filter(|(index, _)| !taken.get(*index).copied().unwrap_or(false));
    let owned = |group: &SocketGroup| group.source.as_deref() == Some(&grant.source) && group.slot == grant.slot && same_skill(group);
    let level_fits = |group: &SocketGroup| game == Game::Poe2 || group.gems[0].level == grant.level;
    if let Some((index, _)) = free().find(|(_, group)| owned(group) && level_fits(group)) {
        return Some(index);
    }
    if game == Game::Poe1 {
        return None;
    }
    let default = grant.source == DEFAULT_ATTACK;
    let adopts = |group: &SocketGroup| {
        let fits = if default {
            let excluded = group.excluded_weapon_sets;
            excluded == [false; 3] || Some(excluded) == grant.excluded()
        } else {
            let from_item = skills.effects.get(&grant.skill_id).is_some_and(|effect| effect.from_item);
            from_item && group.gems[0].level == grant.level
        };
        group.source.is_none() && same_skill(group) && fits
    };
    free().find(|(_, group)| same_skill(group) && adopts(group)).map(|(index, _)| index)
}

fn regrant(build: &mut Build, calcs_group: &mut usize, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) {
    let granted = grants(build, tree, bases, skills);
    let worn: Vec<(String, u32)> = worn_items(build).into_iter().map(|(slot, item)| (slot, item.id)).collect();
    let mut passives = passives_from_gear(build, tree);
    passives.extend(build.active_spec_ref().into_iter().flat_map(|spec| spec.allocated.iter().copied()));
    let (game, main) = (build.game, build.main_group_index());
    let index = build.skill_sets.iter().position(|set| set.id == build.active_skill_set).unwrap_or(0);
    let Some(set) = build.skill_sets.get_mut(index) else { return };
    let mut kept = vec![false; set.groups.len()];
    for grant in &granted {
        let found = matching(set, grant, &kept, game, skills);
        let at = found.unwrap_or_else(|| {
            let known = restored(set, grant).filter(|_| game == Game::Poe2);
            set.groups.push(known.unwrap_or_else(|| SocketGroup { enabled: true, main_active_skill: 1, ..Default::default() }));
            kept.push(false);
            set.groups.len() - 1
        });
        kept[at] = true;
        let group = &mut set.groups[at];
        (group.source, group.slot) = (Some(grant.source.clone()), grant.slot.clone());
        if let Some(excluded) = grant.excluded() {
            group.excluded_weapon_sets = excluded;
        }
        match group.gems.first_mut() {
            Some(gem) => {
                gem.level = grant.level;
                if game == Game::Poe2 {
                    (gem.quality, gem.enabled, gem.count) = (grant.quality, true, 1);
                }
            }
            None => group.gems.push(grant.gem()),
        }
    }
    // A grant this list cannot name keeps its group for as long as its item or passive stays.
    let has_source = |group: &SocketGroup| {
        let Some(source) = group.source.as_deref().filter(|source| is_ours(source)) else { return true };
        if let Some(node) = source.strip_prefix("Tree:") {
            return node.parse().is_ok_and(|node: NodeId| passives.contains(&node));
        }
        let id = source.strip_prefix("Item:").and_then(|own| own.split(':').next()?.parse::<u32>().ok());
        let own_grants = granted.iter().any(|grant| grant.source == source && grant.slot == group.slot);
        id.is_some_and(|id| !own_grants && worn.iter().any(|(slot, own)| *own == id && group.slot.as_ref().is_none_or(|own| own == slot)))
    };
    let mut place = 0;
    let (mut new_main, mut new_calcs) = (None, None);
    let mut lost = Vec::new();
    let groups = std::mem::take(&mut set.groups);
    for (index, group) in groups.into_iter().enumerate() {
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
        lost.into_iter().for_each(|group| remember(set, group));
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
    let mut settled = without_orphans(build, Some(tree));
    drop_items_the_tree_forbids(&mut settled, Some(tree));
    if let Cow::Owned(changed) = settled {
        *build = changed;
    }
    if build.game == Game::Poe1 {
        let supported = poe1_supported_nodes(build, tree, bases);
        let index = build.active_spec.saturating_sub(1);
        if let Some(spec) = build.specs.get_mut(index) {
            // Passives of a cluster jewel, from 65536 on, go with the jewel.
            spec.allocated.retain(|id| supported.contains(id) || *id < 1 << 16 && tree.node_by_id(*id).is_none());
        }
    }
    regrant(build, calcs_group, tree, bases, skills);
    if build.game == Game::Poe2 {
        fit_weapon_sets(build, refit, tree, bases, skills);
    }
}

fn fit_weapon_sets(build: &mut Build, refit: Refit, tree: &PassiveTree, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) {
    let every = (refit != Refit::InUse)
        .then(|| resettle_weapon_sets(build.clone(), (build.main_group_index(), MainSkill::Stays), Some(tree), bases, skills));
    let in_use = with_settled_weapon_sets(build, Some(tree), bases, skills);
    let index = build.skill_sets.iter().position(|set| set.id == build.active_skill_set).unwrap_or(0);
    let Some(own) = build.skill_sets.get_mut(index) else { return };
    for group in &mut own.groups {
        let again = refit == Refit::Every || refit == Refit::Group(group.id);
        let fitted = every.as_ref().filter(|_| again).unwrap_or(&in_use);
        let fitted = fitted.skill_sets.get(index).and_then(|set| set.groups.iter().find(|own| own.id == group.id));
        if let Some(fitted) = fitted {
            group.excluded_weapon_sets = fitted.excluded_weapon_sets;
        }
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
