use redux_core::item::parse_item_text;
use redux_core::{Build, Error, Game, Gem, Item, Node, NodeKind, PassiveTree, Result, SocketGroup};
use redux_data::{GrantedEffectDef, ItemBaseIndex, GemInfo, SkillDatabase};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::env::{drop_lost_cluster_sockets, forbidden_notable, poe1_radius, poe2_conqueror_keystone_stats, POE2_CONQUEST_RADIUS};
use crate::gear_state::{add_worn_item_skills, is_two_handed, MainSkill, resettle_weapon_sets, tie_main_attack_to_its_weapon, weapon_hands, with_settled_weapon_sets, SHIELDS};
use crate::passive_radius::{drop_groups_of_unworn_items, has_third_ring, poe1_supported_nodes, without_orphans};
use crate::skill_eval::{config_checked, energy_blade_active};

/// One change to the worn items. Skills that only an item grants come and go with it.
#[derive(Clone, Copy, Debug)]
pub enum ItemChange<'a> {
    /// `edits` marks a new text for the worn item. It keeps the supports of its skills, which a second copy does not.
    Replace { slot: &'a str, item: Option<&'a str>, edits: bool },
    Toggle { slot: Option<&'a str>, item: &'a str },
}

/// A build whose skill groups are fixed, ready for many item changes.
#[derive(Clone, Debug)]
pub struct SwapBase {
    build: Build,
    next_id: u32,
    supported: FxHashSet<u32>,
}

impl SwapBase {
    pub fn new(build: &Build, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) -> Self {
        let mut settled = with_settled_weapon_sets(&build.without_mercenary_skills(), tree, bases, skills);
        tie_main_attack_to_its_weapon(&mut settled, tree, bases, skills);
        let next_id = settled.items.keys().max().map_or(1, |id| id + 1);
        let sockets = settled.active_spec_ref().into_iter().flat_map(|spec| spec.jewel_sockets.values());
        let worn: FxHashSet<u32> = settled.item_sets.iter().flat_map(|set| set.slots.values()).chain(sockets).copied().collect();
        settled.items.retain(|id, _| worn.contains(id));
        let supported = match (settled.game, tree) {
            (Game::Poe1, Some(tree)) => poe1_supported_nodes(&settled, tree, bases),
            _ => FxHashSet::default(),
        };
        Self { build: settled, next_id, supported }
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    pub fn with(
        &self,
        change: ItemChange,
        tree: Option<&PassiveTree>,
        bases: Option<&ItemBaseIndex>,
        skills: &SkillDatabase,
    ) -> Result<Build> {
        let mut build = self.build.clone();
        let before = match change {
            ItemChange::Replace { slot, edits: true, .. } => worn_id(&build, slot),
            _ => None,
        };
        let item = match change {
            ItemChange::Replace { item, .. } => item,
            ItemChange::Toggle { item, .. } => Some(item),
        };
        let item = item.map(|raw| parse_item_text(self.next_id, raw, FxHashMap::default()));
        match change {
            ItemChange::Replace { slot, .. } => {
                if item.is_none() && slot.starts_with("Weapon 1") && triggers_main_skill(&build, skills) {
                    return Err(Error::InvalidData("the trigger of the main skill may need the weapon".into()));
                }
                if jewel_node(slot).zip(item.as_ref()).is_some_and(|(node, item)| conquers_with_another(&build, node, item, tree)) {
                    return Err(Error::InvalidData("two timeless jewels reach the same passives".into()));
                }
                let new_weapon = item.as_ref().filter(|_| slot.starts_with("Weapon ")).and_then(|item| bases?.for_item(item));
                let acts_as_blade = |class: &str| matches!(class, "One Handed Sword" | "Thrusting One Handed Sword" | "Shield");
                if new_weapon.is_some_and(|base| !acts_as_blade(&base.item_class)) && energy_blade_active(&build, skills) {
                    return Err(Error::InvalidData("Energy Blade replaces the new weapon".into()));
                }
                {
                    let drops = held_beside(&build, slot, item.as_ref(), tree, bases);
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
                        // PoB uses a charm, flask or tincture that is not worn before the worn ones.
                        let slot = item.as_ref().filter(|item| item.base_name.contains("Charm")).map_or(UNWORN_FLASK, |_| UNWORN_CHARM).to_string();
                        set.active_slots.insert(slot.clone(), true);
                        set.slots.insert(slot, self.next_id);
                    }
                }
            }
        }
        if let Some(item) = item {
            build.items.insert(self.next_id, item);
        }
        let mut main_skill = MainSkill::Stays;
        if let ItemChange::Replace { slot, item, .. } = change {
            if let (Some(before), Some(_)) = (before, item) {
                keep_skills_of_edited_item(&mut build, before, self.next_id);
            }
            let slot_in_use = slot != "Ring 3" || tree.is_none_or(|tree| has_third_ring(&build, tree));
            if !slot_in_use {
                worn_slots(&mut build)?.remove(slot);
            }
            (build, main_skill) = with_granted_skills(build, skills);
            if item.is_some() && slot_in_use {
                add_new_item_skills(&mut build, slot, self.next_id, skills);
            }
        }
        let disabled = disabled_slots(&build);
        worn_slots(&mut build)?.retain(|slot, _| !disabled.contains(slot));
        let socket = match change {
            ItemChange::Replace { slot, .. } => jewel_node(slot),
            ItemChange::Toggle { .. } => None,
        };
        if let (Some(node), Some(tree), Game::Poe1) = (socket, tree, build.game) {
            drop_lost_cluster_sockets(&mut build, node, tree, bases);
            self.drop_unsupported_nodes(&mut build, tree, bases);
        }
        if socket.is_some() {
            build = without_orphans(&build, tree).into_owned();
            drop_skills_of_lost_nodes(&mut build, &self.build, tree);
        }
        match (build.game, change) {
            (Game::Poe2, ItemChange::Replace { .. }) => Ok(resettle_weapon_sets(build, (self.build.main_group_index(), main_skill), tree, bases, skills)),
            _ => Ok(build),
        }
    }

    /// The build without the charms that lost their slot, when an item took charm slots away.
    pub fn without_lost_charms(&self, build: &Build, slots_before: usize, slots_after: usize) -> Option<Build> {
        let kept = if slots_after < slots_before { slots_after } else { slots_after.max(3) };
        let lost = |slot: &str| slot.strip_prefix("Charm ").and_then(|index| index.parse::<usize>().ok()).is_some_and(|index| index > kept);
        let set = build.active_item_set_ref().filter(|_| build.game == Game::Poe2)?;
        if !set.slots.keys().any(|slot| lost(slot)) {
            return None;
        }
        let mut build = build.clone();
        worn_slots(&mut build).ok()?.retain(|slot, _| !lost(slot));
        Some(build)
    }

    fn drop_unsupported_nodes(&self, build: &mut Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) {
        let now = poe1_supported_nodes(build, tree, bases);
        let index = build.active_spec.saturating_sub(1);
        let index = if index < build.specs.len() { index } else { 0 };
        if let Some(spec) = build.specs.get_mut(index) {
            spec.allocated.retain(|id| now.contains(id) || !self.supported.contains(id));
        }
    }
}

fn worn_id(build: &Build, slot: &str) -> Option<u32> {
    match jewel_node(slot) {
        Some(node) => build.active_spec_ref()?.jewel_sockets.get(&node).copied(),
        None => build.active_item_set_ref()?.slots.get(slot).copied(),
    }
}

fn triggers_main_skill(build: &Build, skills: &SkillDatabase) -> bool {
    let Some(set) = build.active_skill_set_ref().filter(|_| build.game == Game::Poe2) else { return false };
    let Some(group) = set.groups.get(build.main_group_index()) else { return false };
    let effects = group.gems.iter().filter_map(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec));
    let main = effects.filter(|effect| !effect.support).nth(group.main_active_skill.saturating_sub(1) as usize);
    main.is_some_and(|effect| effect.has_skill_type("Triggered"))
}

/// PoB lets the timeless jewel it visits last conquer a shared passive, in no fixed order.
fn conquers_with_another(build: &Build, node: u32, item: &Item, tree: Option<&PassiveTree>) -> bool {
    let is_timeless = |item: &Item| build.game == Game::Poe1 && item.base_name.contains("Timeless");
    let Some((spec, tree)) = build.active_spec_ref().zip(tree).filter(|_| is_timeless(item)) else { return false };
    let mut others = spec.jewel_sockets.iter().filter(|(own, _)| **own != node && spec.allocated.contains(own));
    others.any(|(&own, id)| {
        build.items.get(id).is_some_and(is_timeless) && tree.node_distance(own, node).is_none_or(|apart| apart <= 2.0 * poe1_radius(Some("Large")))
    })
}

fn drop_skills_of_lost_nodes(build: &mut Build, before: &Build, tree: Option<&PassiveTree>) {
    let (Some(now), Some(old)) = (build.active_spec_ref(), before.active_spec_ref()) else { return };
    let shared = |build: &Build| forbidden_notable(build, tree?).map(|node| node.id);
    let (had, has) = (shared(before), shared(build));
    let lost = old.allocated.iter().copied().chain(had).filter(|id| !now.allocated.contains(id) && has != Some(*id));
    let lost: Vec<String> = lost.map(|id| format!("Tree:{id}")).collect();
    let is_lost = |group: &SocketGroup| group.source.as_ref().is_some_and(|source| lost.contains(source));
    let main = build.main_group_index();
    let Some(groups) = active_groups(build) else { return };
    if groups.get(main).is_none_or(is_lost) {
        groups.retain(|group| !is_lost(group));
        return;
    }
    let lost_before = groups[..main].iter().filter(|group| is_lost(group)).count();
    groups.retain(|group| !is_lost(group));
    build.main_socket_group = (main - lost_before) as u32 + 1;
}

fn active_groups(build: &mut Build) -> Option<&mut Vec<SocketGroup>> {
    let index = build.skill_sets.iter().position(|set| set.id == build.active_skill_set).unwrap_or(0);
    build.skill_sets.get_mut(index).map(|set| &mut set.groups)
}

fn keep_skills_of_edited_item(build: &mut Build, before: u32, after: u32) {
    let (Some(old), Some(new)) = (build.items.get(&before), build.items.get(&after)) else { return };
    if old.name != new.name || old.base_name != new.base_name {
        return;
    }
    let lines: Vec<String> = new.all_mod_lines().map(|line| line.text.to_ascii_lowercase()).collect();
    let (from, to, game) = (format!("Item:{before}:"), format!("Item:{after}:"), build.game);
    for group in active_groups(build).into_iter().flatten() {
        let Some(name) = group.source.as_deref().and_then(|source| source.strip_prefix(&from)) else { continue };
        let Some(gem) = group.gems.first_mut() else { continue };
        let skill = gem.name_spec.to_ascii_lowercase();
        // The last line wins in PoB, and a line without a level grants level 1.
        let Some(line) = lines.iter().rfind(|line| line.starts_with("grants ") && line.contains(&skill)) else { continue };
        let level = line.split_once("level ").and_then(|(_, rest)| rest.split(' ').next()?.parse().ok());
        if let Some(level) = level.or((game == Game::Poe2).then_some(1)) {
            gem.level = level;
        }
        group.source = Some(format!("{to}{name}"));
    }
}

fn add_new_item_skills(build: &mut Build, slot: &str, id: u32, skills: &SkillDatabase) {
    let Some(item) = build.items.get(&id) else { return };
    let source = format!("Item:{id}:{}", item.name);
    let known = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    if known.iter().any(|group| group.source.as_deref().is_some_and(|own| own.starts_with(&format!("Item:{id}:")))) {
        return;
    }
    let excluded_weapon_sets = match slot {
        _ if build.game == Game::Poe1 => [false; 3],
        "Weapon 1" | "Weapon 2" => [false, true, true],
        "Weapon 1 Swap" | "Weapon 2 Swap" => [true, false, true],
        "Weapon 1 Set 3" | "Weapon 2 Set 3" => [true, true, false],
        _ => [false; 3],
    };
    let granted = item.all_mod_lines().filter_map(|line| match build.game {
        Game::Poe1 => poe1_triggered_skill(&line.text, skills),
        Game::Poe2 => poe2_granted_skill(&line.text, skills),
    });
    let mut granted: Vec<(u32, &GrantedEffectDef)> = granted.collect();
    if build.game == Game::Poe2 {
        let all = granted.clone();
        granted.dedup_by(|next, kept| next.1.id == kept.1.id);
        for (level, effect) in &mut granted {
            *level = all.iter().rfind(|(_, other)| other.id == effect.id).map_or(*level, |(last, _)| *last);
        }
    }
    let groups: Vec<SocketGroup> = granted
        .into_iter()
        .map(|(level, effect)| SocketGroup {
            source: Some(source.clone()),
            slot: Some(slot.to_string()),
            enabled: true,
            main_active_skill: 1,
            excluded_weapon_sets,
            gems: vec![Gem {
                skill_id: effect.id.clone(),
                name_spec: effect.name.clone(),
                level,
                quality: if build.game == Game::Poe2 { item.quality } else { 0 },
                count: 1,
                enabled: true,
                enable_global: [true, true],
                ..Default::default()
            }],
            ..Default::default()
        })
        .collect();
    if let Some(own) = active_groups(build) {
        own.extend(groups);
    }
}

pub(crate) fn poe2_granted_skill<'a>(line: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    let skill = line.trim().strip_prefix("Grants Skill: ")?;
    let (level, name) = match skill.strip_prefix("Level ") {
        Some(rest) => rest.split_once(' ')?,
        // A weapon's or shield's own attack, which belongs to the weapon set.
        None if matches!(skill, "Parry" | "Raise Shield" | "Shrapnel Trap" | "Spear Throw") => return None,
        None => ("1", skill),
    };
    if name == "Sorcery Ward" {
        return None;
    }
    Some((level.parse().ok()?, skill_named(name, skills)?))
}

/// A unique item's own triggered copy of a skill.
fn own_trigger(effect: &GrantedEffectDef) -> bool {
    effect.from_item && effect.skill_types.iter().any(|own| own == "InbuiltTrigger")
}

/// The copy of a granted skill that the rest of the item asks for.
pub(crate) fn poe2_variant_on<'a>(item: &Item, granted: &'a GrantedEffectDef, skills: &'a SkillDatabase) -> &'a GrantedEffectDef {
    let lines: Vec<String> = item.all_mod_lines().map(|line| line.text.to_ascii_lowercase()).collect();
    if item.name == "Byrnabas" {
        let immune = |ailment: &str| lines.iter().any(|line| line.contains(ailment) && (line.contains("immune") || line.contains("cannot be")));
        let own = match (immune("chill"), immune("shock")) {
            (true, false) => "ByrnabasTornadoColdPlayer",
            (false, true) => "ByrnabasTornadoLightningPlayer",
            _ => return granted,
        };
        return if granted.id.starts_with("ByrnabasTornado") { skills.effects.get(own).unwrap_or(granted) } else { granted };
    }
    let name = granted.name.to_ascii_lowercase();
    let triggers = |line: &String| line.starts_with(&format!("trigger {name} skill on ")) || line.starts_with(&format!("trigger {name} every "));
    if !lines.iter().any(triggers) {
        return granted;
    }
    let copies = skills.gems_by_id.values().filter_map(|gem| Some((gem, skills.effects.get(&gem.granted_effect_id)?)));
    copies.filter(|(gem, effect)| own_trigger(effect) && gem.name.eq_ignore_ascii_case(&name)).max_by_key(|(gem, _)| &gem.id).map_or(granted, |(_, effect)| effect)
}

/// Of the gems that share a name, PoB takes the last one by id.
fn skill_named<'a>(name: &str, skills: &'a SkillDatabase) -> Option<&'a GrantedEffectDef> {
    let named = |gem: &&GemInfo, effect: &GrantedEffectDef| gem.name.eq_ignore_ascii_case(name) || effect.from_item && effect.name.eq_ignore_ascii_case(name);
    let gems = skills.gems_by_id.values().filter_map(|gem| Some((gem, skills.effects.get(&gem.granted_effect_id)?)));
    let gem = gems.filter(|(gem, effect)| !effect.support && named(gem, effect)).max_by_key(|(gem, effect)| (!own_trigger(effect), &gem.id)).map(|(_, effect)| effect);
    gem.or_else(|| skills.effects.values().filter(|effect| effect.from_item && !effect.support && effect.name == name).min_by_key(|effect| &effect.id))
}

/// Reads lines such as "Trigger Level 20 Bone Offering when Hit" and "Curse Enemies with Despair on Hit".
pub(crate) fn poe1_triggered_skill<'a>(line: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    let text = line.trim().to_ascii_lowercase();
    if let Some((level, support)) = text.strip_prefix("socketed gems are supported by level ").and_then(|rest| rest.split_once(' ')) {
        return Some((level.parse().ok()?, skill_of_support(support, skills)?));
    }
    let after = |words: &[&str]| words.iter().find_map(|word| text.split_once(word)).map(|(_, rest)| rest);
    let (level, rest) = match after(&["curse enemies with ", "curse non-cursed enemies with "]).map(|curse| curse.strip_prefix("level ").ok_or(curse)) {
        Some(Err(curse)) => (1, curse),
        Some(Ok(rest)) => rest.split_once(' ').and_then(|(level, rest)| Some((level.parse().ok()?, rest)))?,
        None => {
            let (level, rest) = after(&["can trigger level ", "trigger level ", "triggers level ", "cast level ", "casts level ", "use level "])?.split_once(' ')?;
            (level.parse().ok()?, rest)
        }
    };
    // PoB's own name for the skill of Soulwrest.
    let phantasm = rest.starts_with("summon phantasm skill when you consume").then(|| format!("triggered {rest}"));
    let rest = phantasm.as_deref().unwrap_or(rest);
    let named = skills.effects.values().filter(|effect| {
        let usable = (!effect.hidden || effect.from_item || effect.from_tree) && !effect.support && !effect.id.ends_with("Mercenary");
        let ends = |tail: &str| tail.starts_with(' ') || tail.is_empty() && text.contains(" can trigger level ");
        usable && rest.get(..effect.name.len()).is_some_and(|name| name.eq_ignore_ascii_case(&effect.name)) && ends(&rest[effect.name.len()..])
    });
    let effect = named.max_by_key(|effect| (effect.name.len(), &effect.id))?;
    Some((level, effect))
}

/// The skill that comes with a support gem, such as Doom Blast with Impending Doom.
fn skill_of_support<'a>(name: &str, skills: &'a SkillDatabase) -> Option<&'a GrantedEffectDef> {
    let effect = |id: &String| skills.effects.get(id);
    let gems = skills.gems_by_id.values().filter(|gem| effect(&gem.granted_effect_id).is_some_and(|own| own.support && own.name.eq_ignore_ascii_case(name)));
    gems.filter_map(|gem| effect(gem.secondary_granted_effect_id.as_ref()?)).filter(|own| !own.support).min_by_key(|own| &own.id)
}

/// Drops the skills of items that are gone and adds those of new ones. A main skill that leaves gives its place to the next.
fn with_granted_skills(build: Build, skills: &SkillDatabase) -> (Build, MainSkill) {
    let main = build.main_group_index();
    let sources = |build: &Build| -> Vec<bool> {
        let mut only_worn = std::borrow::Cow::Borrowed(build);
        drop_groups_of_unworn_items(&mut only_worn);
        let kept = only_worn.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        let mut kept = kept.iter().peekable();
        let own = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        own.iter().map(|group| kept.next_if(|next| next.source == group.source && next.slot == group.slot).is_some()).collect()
    };
    let stays = sources(&build);
    let main_leaves = stays.get(main) == Some(&false);
    let lost_before = stays.iter().take(main).filter(|stays| !**stays && !main_leaves).count();
    let mut changed = std::borrow::Cow::Owned(build);
    drop_groups_of_unworn_items(&mut changed);
    add_worn_item_skills(&mut changed, skills);
    let mut build = changed.into_owned();
    build.main_socket_group = (main - lost_before) as u32 + 1;
    (build, if main_leaves { MainSkill::Left } else { MainSkill::Stays })
}

pub(crate) const UNWORN_CHARM: &str = "Charm 0";
pub(crate) const UNWORN_FLASK: &str = "Flask 0";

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
pub fn disabled_slots(build: &Build) -> Vec<String> {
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

/// Whether PoE1 lets an off-hand item stay beside a main-hand one.
fn poe1_hands_fit(main: Option<&str>, off: &str) -> bool {
    let one_handed = |class: &str| weapon_hands(Game::Poe1, class) == Some(1);
    match main {
        None => off == "Shield" || one_handed(off),
        Some("Bow") => off == "Quiver",
        Some(main) if one_handed(main) => off == "Shield" || one_handed(off) && (main == "Wand") == (off == "Wand"),
        Some(_) => false,
    }
}

/// Off-hand slots that a changed item leaves no room for.
pub(crate) fn held_beside(build: &Build, slot: &str, item: Option<&Item>, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>) -> Vec<String> {
    let class = |item: &Item| bases.and_then(|bases| bases.for_item(item)).map(|base| base.item_class.as_str());
    if let (Game::Poe1, Some(hand), Some(_)) = (build.game, slot.strip_prefix("Weapon 1"), bases) {
        let off_slot = format!("Weapon 2{hand}");
        let off = build.active_item_set_ref().and_then(|set| build.items.get(set.slots.get(&off_slot)?));
        let stays = off.and_then(class).is_none_or(|off| poe1_hands_fit(item.and_then(class), off));
        return if stays { Vec::new() } else { vec![off_slot] };
    }
    let Some(set) = build.active_item_set_ref().filter(|_| build.game == Game::Poe2 && bases.is_some()) else { return Vec::new() };
    let lines = match (tree, build.active_spec_ref()) {
        (Some(tree), Some(spec)) => spec.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name),
        _ => Vec::new(),
    };
    let grants = |item: &Item| -> Vec<String> {
        let named = |line: &str| match line.trim().strip_prefix("Allocates ") {
            Some(name) => tree?.notable_by_name(name),
            None => tree?.keystone_by_name(line),
        };
        let granted = item.all_mod_lines().filter_map(|line| named(&line.text)).flat_map(|node| &node.stats);
        item.all_mod_lines().map(|line| &line.text).chain(granted).map(|line| line.to_ascii_lowercase()).collect()
    };
    let sockets = build.active_spec_ref().into_iter().flat_map(|spec| spec.jewel_sockets.iter().filter(|(node, _)| spec.allocated.contains(node)));
    let jewels = sockets.filter(|(node, _)| jewel_node(slot) != Some(**node)).map(|(_, id)| id);
    let kept = set.slots.iter().filter(|(name, _)| *name != slot).map(|(_, id)| id).chain(jewels);
    let kept: Vec<String> = kept.filter_map(|id| build.items.get(id)).flat_map(grants).collect();
    let conquered = |jewel: Option<&Item>| -> FxHashSet<u32> {
        let jewel = jewel.filter(|jewel| poe2_conqueror_keystone_stats(jewel).is_some());
        let Some((socket, tree)) = jewel.and(jewel_node(slot)).zip(tree) else { return FxHashSet::default() };
        let reached = |node: &&Node| tree.node_distance(node.id, socket).is_some_and(|apart| apart <= POE2_CONQUEST_RADIUS);
        tree.nodes().iter().filter(|node| node.kind == NodeKind::Keystone).filter(reached).map(|node| node.id).collect()
    };
    let old = worn_id(build, slot).and_then(|id| build.items.get(&id));
    let (freed, lost) = (conquered(old), conquered(item));
    let fits = |changed: Option<&Item>, taken: &FxHashSet<u32>, main: Option<&Item>, off: &Item| {
        let own = changed.map(grants).unwrap_or_default();
        let allows = |wanted: &str| {
            let says = |line: &str| line.to_ascii_lowercase().contains(wanted);
            lines.iter().any(|(node, line)| !taken.contains(node) && says(line)) || kept.iter().chain(&own).any(|line| line.contains(wanted))
        };
        let common = !off.rarity.is_unique();
        class(off).is_none_or(|off| poe2_hands_fit(main.and_then(class), off, common, allows))
    };
    let loses_place = |hand: &&str| {
        let (main_slot, off_slot) = (format!("Weapon 1{hand}"), format!("Weapon 2{hand}"));
        let worn = |slot: &str| set.slots.get(slot).and_then(|id| build.items.get(id));
        let Some(off) = worn(&off_slot) else { return false };
        if slot == main_slot {
            return !fits(item, &lost, item, off);
        }
        // Another item can only take away the passive that gave both hands room.
        let main = worn(&main_slot);
        slot != off_slot && (!lost.is_empty() || old.is_some()) && fits(old, &freed, main, off) && !fits(item, &lost, main, off)
    };
    ["", " Swap", " Set 3"].iter().copied().filter(loses_place).map(|hand| format!("Weapon 2{hand}")).collect()
}

/// Whether PoE2 lets an off-hand item stay beside a main-hand one. `allows` finds a passive by its text.
fn poe2_hands_fit(main: Option<&str>, off: &str, common: bool, allows: impl Fn(&str) -> bool) -> bool {
    let blade = |class: &str| ["Axe", "Mace", "Sword"].iter().any(|kind| class.ends_with(kind));
    let giant = || allows("you can wield two-handed axes, maces and swords in one hand");
    match main {
        Some("Bow") => off == "Quiver" || off == "Wand" && allows("you can equip a wand while wielding a bow"),
        Some("Talisman") => off == "Sceptre" && common && allows("you can equip a non-unique sceptre while wielding a talisman"),
        Some("Staff") => off == "Focus" && allows("you can equip a focus while wielding a staff"),
        Some(main) if is_two_handed(Game::Poe2, main) && !(blade(main) && giant()) => false,
        _ if SHIELDS.contains(&off) || matches!(off, "Focus" | "Sceptre") => true,
        _ if blade(off) && is_two_handed(Game::Poe2, off) => giant(),
        _ => weapon_hands(Game::Poe2, off) == Some(1) && !matches!(off, "Wand" | "Spear") && !matches!(main, Some("Wand" | "Sceptre")),
    }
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
        SwapBase { build, next_id: 90, supported: FxHashSet::default() }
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
        let removed = base.with(ItemChange::Replace { slot: "Boots", item: None, edits: false }, None, None, &SkillDatabase::default()).unwrap();
        assert_eq!(worn(&removed), ["Helmet"]);
        let replaced = base.with(ItemChange::Replace { slot: "Boots", item: Some(VEST), edits: false }, None, None, &SkillDatabase::default()).unwrap();
        assert_eq!(replaced.item_sets[0].slots["Boots"], 90);
        assert_eq!(worn(base.build()), ["Boots", "Helmet"]);
    }

    #[test]
    fn charms_leave_when_their_slot_does() {
        let charm = "Rarity: NORMAL\nRuby Charm\nImplicits: 0";
        let worn_charms: Vec<(String, u32)> = (1..=6).map(|at| (format!("Charm {at}"), at)).collect();
        let slots: Vec<(&str, u32, &str)> = worn_charms.iter().map(|(slot, id)| (slot.as_str(), *id, charm)).collect();
        let base = base(&slots);
        let kept = |before, after| base.without_lost_charms(base.build(), before, after).map(|build| worn(&build).len());
        assert_eq!(kept(6, 4), Some(4));
        assert_eq!(kept(3, 1), Some(1));
        assert_eq!(kept(1, 1), Some(3));
        assert_eq!(kept(6, 6), None);
    }

    #[test]
    fn an_item_that_blocks_a_slot_keeps_it_empty() {
        let base = base(&[("Helmet", 1, RAIN)]);
        let swapped = base.with(ItemChange::Replace { slot: "Body Armour", item: Some(VEST), edits: false }, None, None, &SkillDatabase::default()).unwrap();
        assert_eq!(worn(&swapped), ["Helmet"]);
    }

    #[test]
    fn the_off_hand_stays_only_beside_a_weapon_that_leaves_room() {
        let fits = |main, off, allowed: &str| poe2_hands_fit(main, off, true, |wanted| !allowed.is_empty() && wanted.contains(allowed));
        for (main, off) in [(None, "Tower Shield"), (Some("Wand"), "Focus"), (Some("Spear"), "Buckler"), (Some("Dagger"), "Claw"), (Some("Bow"), "Quiver"), (None, "Dagger")] {
            assert!(fits(main, off, ""), "{main:?} {off}");
        }
        for (main, off) in [(None, "Quiver"), (Some("Crossbow"), "Tower Shield"), (Some("Wand"), "Dagger"), (Some("Dagger"), "Spear"), (Some("Dagger"), "Quiver"), (Some("Staff"), "Focus")] {
            assert!(!fits(main, off, ""), "{main:?} {off}");
        }
        assert!(fits(Some("Staff"), "Focus", "focus"));
        assert!(fits(Some("Two Hand Mace"), "Sceptre", "two-handed axes"));
        assert!(!fits(Some("Quarterstaff"), "Sceptre", "two-handed axes"));
        assert!(!poe2_hands_fit(Some("Talisman"), "Sceptre", false, |_| true));
    }

    #[test]
    fn an_unworn_charm_is_used_first() {
        let charm = "Rarity: NORMAL\nRuby Charm\nImplicits: 0";
        let base = base(&[("Charm 1", 1, charm)]);
        let toggled = base.with(ItemChange::Toggle { slot: None, item: charm }, None, None, &SkillDatabase::default()).unwrap();
        assert_eq!(worn(&toggled), [UNWORN_CHARM, "Charm 1"]);
    }

    #[test]
    fn a_change_without_an_item_set_is_an_error() {
        let base = SwapBase { build: Build::empty(Game::Poe2), next_id: 1, supported: FxHashSet::default() };
        assert!(base.with(ItemChange::Replace { slot: "Boots", item: None, edits: false }, None, None, &SkillDatabase::default()).is_err());
    }
}
