//! The items and skill gems of a character, taken into the build.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use redux_core::{Game, Gem, Result, SocketGroup};
use redux_items::pattern::{capture, gsub};
use serde_json::Value;

use super::calcs::CALCS_SKILL;
use super::import_items::{first_number, list, plain, shown, text_of, Arrived};
use super::skills::set_active;
use super::{calcs_input, failed, set_calcs_group, whole, Session};
use crate::reads::ListedGem;

const SPECTRE: &str = "Metadata/Items/Gems/SkillGemSummonSpectre";
const COMPANION: &str = "Metadata/Items/Gems/SkillGemSummonBeast";
const MACE_STRIKE: &str = "Mace Strike";
const MACES: [(&str, &str); 2] = [("One Hand Mace", "PlayerDefault1HMace"), ("Two Hand Mace", "PlayerDefault2HMace")];
const DEFAULT_ATTACK: &str = "Default Attack";
const GUARDIAN: &str = "Animate Guardian";
const SQUIRE: &str = "Squire";

#[derive(Clone, Copy)]
pub(super) struct GearOptions {
    pub items: bool,
    pub skills: bool,
    pub first_weapons_only: bool,
}

/// A group as it was before the import, with what the user had picked.
struct Before {
    group: SocketGroup,
    active: Vec<String>,
    skill: Option<String>,
    is_main: bool,
    is_calcs: bool,
    place: Option<usize>,
}

/// The attack a weapon gives, which the website lists among the skills.
struct Attack {
    skill: String,
    kinds: Vec<String>,
    set: u32,
}

type Granted = HashMap<String, Option<(String, u32)>>;

struct Attacks {
    by_name: HashMap<String, Vec<Attack>>,
    matched: HashMap<usize, (String, Option<u32>)>,
}

impl Attacks {
    fn take(&mut self, name: &str) -> Option<(String, Option<u32>)> {
        let own = self.by_name.get_mut(name).filter(|own| !own.is_empty())?.remove(0);
        Some((own.skill, Some(own.set)))
    }
}

fn gem_key(gem: &Gem) -> &str {
    [&gem.skill_id, &gem.gem_id].into_iter().find(|own| !own.is_empty()).unwrap_or(&gem.name_spec)
}

fn same_group(game: Game, group: &SocketGroup) -> String {
    let gems: Vec<&Gem> = group.gems.iter().filter(|gem| !gem.imbued).collect();
    let names: Vec<String> = gems.iter().map(|gem| gem.name_spec.to_lowercase()).collect();
    let first = match game {
        Game::Poe2 => gems.first().map(|gem| gem.skill_id.clone()).unwrap_or_default(),
        Game::Poe1 => format!("{}\n{}", group.slot.as_deref().unwrap_or_default(), group.source.as_deref().unwrap_or_default()),
    };
    format!("{first}\n{}\n{}", gems.len(), names.join("\n"))
}

fn copy_calcs_choice(from: &SocketGroup, to: &mut SocketGroup) {
    to.unread.attrs.retain(|(name, _)| name != CALCS_SKILL);
    to.unread.attrs.extend(from.unread.attrs.iter().filter(|(name, _)| name == CALCS_SKILL).cloned());
}

fn copy_gem_choices(from: &Gem, to: &mut Gem, over_minions: bool) {
    (to.enabled, to.count, to.enable_global) = (from.enabled, from.count, from.enable_global);
    (to.skill_part, to.skill_stage_count, to.skill_mine_count) = (from.skill_part, from.skill_stage_count, from.skill_mine_count);
    to.stat_sets.clone_from(&from.stat_sets);
    if over_minions || to.skill_minion.is_none() {
        to.skill_minion.clone_from(&from.skill_minion);
    }
    if over_minions || to.skill_minion_item_set.is_none() {
        to.skill_minion_item_set = from.skill_minion_item_set;
    }
    if over_minions || to.skill_minion_skill.is_none() {
        to.skill_minion_skill = from.skill_minion_skill;
    }
    let is_choice = |xml: &String| xml.starts_with("<MinionSkillIndexLookup ");
    to.unread.xml.retain(|xml| !is_choice(xml));
    to.unread.xml.extend(from.unread.xml.iter().filter(|xml| is_choice(xml)).cloned());
}

/// Gives a group the settings that the same group had before.
fn restore_group(from: &SocketGroup, to: &mut SocketGroup) {
    (to.enabled, to.include_in_full_dps, to.group_count) = (from.enabled, from.include_in_full_dps, from.group_count);
    (to.excluded_weapon_sets, to.main_active_skill) = (from.excluded_weapon_sets, from.main_active_skill);
    to.label.clone_from(&from.label);
    copy_calcs_choice(from, to);
    for (own, gem) in from.gems.iter().filter(|gem| !gem.imbued).zip(to.gems.iter_mut().filter(|gem| !gem.imbued)) {
        copy_gem_choices(own, gem, true);
    }
}

/// The settings of a group whose gems are not all the same any more.
fn copy_skill_state(from: &SocketGroup, to: &mut SocketGroup) {
    (to.enabled, to.include_in_full_dps, to.group_count) = (from.enabled, from.include_in_full_dps, from.group_count);
    to.main_active_skill = from.main_active_skill;
    copy_calcs_choice(from, to);
    if to.label.is_empty() {
        to.label.clone_from(&from.label);
    }
    // A default attack comes back tied to the weapon set its weapon is in now.
    if !to.excluded_weapon_sets[0] && !to.excluded_weapon_sets[1] {
        to.excluded_weapon_sets = from.excluded_weapon_sets;
    }
    let mut used = vec![false; from.gems.len()];
    for gem in &mut to.gems {
        let Some(at) = from.gems.iter().enumerate().position(|(at, own)| !used[at] && gem_key(own) == gem_key(gem)) else { continue };
        used[at] = true;
        copy_gem_choices(&from.gems[at], gem, false);
        gem.pickup = from.gems[at].pickup;
    }
}

fn shared_gems(one: &SocketGroup, other: &SocketGroup) -> usize {
    let mut left: Vec<&str> = one.gems.iter().map(gem_key).collect();
    let all = left.len();
    for gem in &other.gems {
        if let Some(at) = left.iter().position(|own| *own == gem_key(gem)) {
            left.swap_remove(at);
        }
    }
    all - left.len()
}

/// The first group with the most gems.
fn largest(groups: &[SocketGroup]) -> usize {
    let mut best = (0, 0);
    for (at, group) in groups.iter().enumerate() {
        let count = group.gems.iter().filter(|gem| !gem.imbued).count();
        if count > best.1 {
            best = (at, count);
        }
    }
    best.0
}

impl Session {
    fn listed(&self, id: &str) -> Result<Option<&ListedGem>> {
        Ok(self.engine.words().gem_book(self.engine.skills(), self.game())?.gems.get(id))
    }

    fn called(&self, name: &str) -> Result<Option<&ListedGem>> {
        Ok(self.engine.words().gem_book(self.engine.skills(), self.game())?.called(name))
    }

    fn gem_of(&self, own: &ListedGem) -> Gem {
        Gem {
            gem_id: own.row.game_id.clone(),
            skill_id: own.row.effect.clone(),
            variant_id: own.row.variant.clone(),
            name_spec: own.row.name.clone(),
            level: 20,
            count: 1,
            enabled: true,
            enable_global: [true, self.game() == Game::Poe2],
            ..Default::default()
        }
    }

    fn active_keys(&self, group: &SocketGroup) -> Vec<String> {
        let supports = |gem: &&Gem| self.effect_of(gem).is_some_and(|own| own.support);
        group.gems.iter().filter(|gem| !gem.imbued && !supports(gem)).map(|gem| gem_key(gem).to_string()).collect()
    }

    fn groups_before(&self) -> Result<Vec<Before>> {
        let (main, calcs) = (self.build.main_group_index(), calcs_input(&self.build, "skill_number").map(|own| own as usize));
        let own = |(at, group): (usize, &SocketGroup)| {
            let picked = (group.main_active_skill.max(1) - 1) as usize;
            Before {
                active: self.active_keys(group),
                skill: redux_calc::active_skills_of(group, self.engine.skills()).get(picked).map(|(_, effect)| effect.id.clone()),
                group: group.clone(),
                is_main: at == main,
                is_calcs: Some(at + 1) == calcs,
                place: None,
            }
        };
        Ok(self.skill_set()?.groups.iter().enumerate().map(own).collect())
    }

    pub(super) fn take_character_gear(&mut self, own: &Value, options: GearOptions) -> Result<()> {
        let mut before = if options.skills { self.groups_before()? } else { Vec::new() };
        let want = self.wanted();
        let squire = own["squire"].is_array().then(|| self.set_titled(SQUIRE, true));
        if options.items {
            self.clear_gear(squire);
        }
        let had_none = self.skill_set()?.groups.is_empty();
        let old = if options.skills { std::mem::take(self.groups_mut()?) } else { Vec::new() };
        let main = match self.game() {
            Game::Poe2 => self.take_poe2_gear(own, options, squire, &old, had_none)?,
            Game::Poe1 => self.take_poe1_gear(own, options, &old, had_none)?,
        };
        if let Some(main) = main {
            self.build.main_socket_group = main as u32 + 1;
        }
        if let Some(level) = whole(&own["level"]) {
            self.build.level = level.clamp(1, 100);
        }
        self.keep(&want, false);
        redux_calc::number_groups(&mut self.build);
        self.drop_misfits();
        self.settle_groups();
        if self.game() == Game::Poe2 && self.merge_granted()? {
            self.settle_groups();
        }
        if !before.is_empty() {
            self.restore_skills(&mut before)?;
        }
        Ok(())
    }

    pub(super) fn settle_groups(&mut self) {
        let before = self.build.clone();
        self.refit = redux_calc::Refit::Every;
        self.follow_from(&before);
    }

    /// The item set with this title, made when there is none. A companion never gets the open one.
    fn set_titled(&mut self, title: &str, but_open: bool) -> u32 {
        let open = self.build.active_item_set;
        let known = self.build.item_sets.iter().find(|set| set.title == title && !(but_open && set.id == open)).map(|set| set.id);
        known.unwrap_or_else(|| {
            let id = (1..).find(|id| self.build.item_sets.iter().all(|set| set.id != *id)).unwrap_or(1);
            self.build.item_sets.push(redux_core::ItemSet { id, title: title.into(), ..super::gear::empty_set(self.build.game) });
            id
        })
    }

    fn clear_gear(&mut self, squire: Option<u32>) {
        let open = self.build.active_item_set_ref().map(|set| set.id);
        let cleared = |id: u32| Some(id) == open || Some(id) == squire;
        let worn: Vec<u32> = self.build.item_sets.iter().filter(|set| cleared(set.id)).flat_map(|set| set.slots.values().copied()).filter(|id| *id != 0).collect();
        worn.into_iter().for_each(|id| self.lose_item(id));
        let set = self.build.item_sets.iter_mut().find(|set| Some(set.id) == open);
        set.into_iter().flat_map(|set| &mut set.body_runes).for_each(|(_, rune)| *rune = "None".into());
    }

    fn take_body_rune(&mut self, own: &Value) -> bool {
        let Some((slot, rune)) = self.body_rune_slot(own).zip(own["baseType"].as_str()) else { return false };
        let open = self.build.active_item_set;
        if let Some(set) = self.build.item_sets.iter_mut().find(|set| set.id == open) {
            match set.body_runes.iter_mut().find(|(own, _)| own == slot) {
                Some((_, own)) => *own = rune.into(),
                None => set.body_runes.push((slot.into(), rune.into())),
            }
        }
        true
    }

    /// Sorts the new groups as the old ones were, and gives each the settings of the same old group.
    fn restore_order(&mut self, groups: &mut Vec<SocketGroup>, tied: &mut Vec<Option<u32>>, old: &[SocketGroup]) -> Option<usize> {
        // PoB compares the names of skills without a gem only.
        let name = |gem: &Gem| self.effect_of(gem).filter(|own| !own.support && gem.gem_id.is_empty()).map(|own| own.name.clone());
        let order: Vec<String> = old.iter().flat_map(|group| &group.gems).filter_map(name).collect();
        let place = |group: &SocketGroup| group.gems.iter().filter_map(name).filter_map(|name| order.iter().position(|own| *own == name)).min().unwrap_or(usize::MAX);
        let mut own: Vec<(usize, SocketGroup, Option<u32>)> = groups.drain(..).zip(tied.drain(..)).map(|(group, set)| (place(&group), group, set)).collect();
        own.sort_by_key(|(place, _, _)| *place);
        let game = self.game();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        own.iter().for_each(|(_, group, _)| *counts.entry(same_group(game, group)).or_default() += 1);
        let mut known: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (at, group) in old.iter().enumerate() {
            known.entry(same_group(game, group)).or_default().push(at);
        }
        let main_before = self.build.main_socket_group.saturating_sub(1) as usize;
        let mut main = None;
        for (at, (_, mut group, set)) in own.into_iter().enumerate() {
            let key = same_group(game, &group);
            if let Some(states) = known.get_mut(&key).filter(|own| !own.is_empty()) {
                if game == Game::Poe2 && counts[&key] == 1 && states.len() == 1 {
                    group.id = old[states[0]].id;
                }
                let in_set = |state: &usize| set.is_some_and(|set| !old[*state].excluded_weapon_sets[set as usize - 1]);
                let chosen = if states.len() > 1 { states.iter().position(in_set).unwrap_or(0) } else { 0 };
                let state = states.remove(chosen);
                restore_group(&old[state], &mut group);
                main = if state == main_before { Some(at) } else { main };
            }
            groups.push(group);
            tied.push(set);
        }
        main
    }

    fn read_items(&self, own: &[Value], options: GearOptions, place: impl Fn(&Value) -> Option<String>) -> Result<Vec<Arrived>> {
        let reader = self.item_reader(options.first_weapons_only)?;
        Ok(own.iter().filter_map(|own| reader.read(own, &place(own).or_else(|| reader.place_of(own))?)).flatten().collect())
    }

    fn take_poe2_gear(&mut self, own: &Value, options: GearOptions, squire: Option<u32>, old: &[SocketGroup], had_none: bool) -> Result<Option<usize>> {
        let mut gear = Vec::new();
        for own in list(own, "equipment") {
            if !self.take_body_rune(own) {
                gear.push(own.clone());
            }
        }
        let arrived = self.read_items(&gear, options, |_| None)?;
        self.receive(arrived, None)?;
        if let Some(squire) = squire {
            let worn: Vec<Value> = list(own, "squire").iter().filter_map(|own| {
                let place = own["inventoryId"].as_str()?.strip_prefix("MercenaryCompanion")?;
                let mut own = own.clone();
                own["inventoryId"] = place.into();
                Some(own)
            }).collect();
            let every = GearOptions { first_weapons_only: false, ..options };
            let arrived = self.read_items(&worn, every, |_| None)?;
            self.receive(arrived, Some(squire))?;
            self.build.item_sets.iter_mut().filter(|set| set.id == squire).for_each(|set| set.weapon_set = 1);
        }
        let skills = list(own, "skills");
        let (mut attacks, granted) = self.attacks(skills)?;
        let (mut groups, mut tied) = (Vec::new(), Vec::new());
        for (at, own) in skills.iter().enumerate() {
            let Some((gem, set)) = self.poe2_gem(own, Some(at), &mut attacks, &granted)? else { continue };
            let mut group = SocketGroup { enabled: true, main_active_skill: 1, gems: vec![gem], ..Default::default() };
            for own in list(own, "socketedItems") {
                group.gems.extend(self.poe2_gem(own, None, &mut attacks, &granted)?.map(|(gem, _)| gem));
            }
            groups.push(group);
            tied.push(set);
        }
        if !options.skills {
            let held = std::mem::take(self.groups_mut()?);
            tied.splice(0..0, held.iter().map(|_| None));
            groups.splice(0..0, held);
        }
        let mut main = if options.skills { self.restore_order(&mut groups, &mut tied, old) } else { None };
        for (group, set) in groups.iter_mut().zip(&tied) {
            if let Some(gem) = group.gems.first_mut().filter(|gem| squire.is_some() && gem.skill_id == "SquireCompanionPlayer") {
                gem.skill_minion_item_set = squire;
            }
            if let Some(set) = set {
                group.excluded_weapon_sets = [1, 2, 3].map(|own| own != *set);
            }
        }
        if had_none {
            main = Some(largest(&groups));
        }
        *self.groups_mut()? = groups;
        Ok(main)
    }

    /// The attacks of the weapons in hand by name, and the skills that only an item gives.
    fn attacks(&self, skills: &[Value]) -> Result<(Attacks, Granted)> {
        let database = self.engine.skills();
        let mut attacks = Attacks { by_name: HashMap::new(), matched: HashMap::new() };
        let mut granted = Granted::new();
        let book = self.engine.words().gem_book(database, self.game())?;
        let mut own = redux_calc::gear_skills(&self.build, self.tree(), Some(self.engine.bases()), database);
        own.sort_by_key(|own| own.attack_of);
        for own in own {
            let listed = book.of_effect(&own.skill_id);
            let Some(effect) = database.effects.get(&own.skill_id) else { continue };
            let name = listed.map_or(&effect.name, |own| &own.row.name);
            if let Some(set) = own.attack_of {
                let base = self.build.items.get(&self.held(&own.slot)).and_then(|item| self.engine.bases().for_item(item));
                let kinds = base.map(|base| std::iter::once(&base.item_class).chain(&base.tags).map(|own| own.to_lowercase()).collect()).unwrap_or_default();
                attacks.by_name.entry(name.clone()).or_default().push(Attack { skill: own.skill_id, kinds, set });
            } else if effect.from_item && (listed.is_none() || effect.has_skill_type("InbuiltTrigger")) {
                let held = granted.entry(name.to_lowercase()).or_insert_with(|| Some((own.skill_id.clone(), own.level)));
                if held.as_ref().is_some_and(|(skill, _)| *skill != own.skill_id) {
                    *held = None;
                }
            }
        }
        for (at, own) in skills.iter().enumerate() {
            let wanted = plain(&text_of(&own["weaponRequirements"][0]["values"][0][0]));
            if wanted.is_empty() {
                continue;
            }
            let name = self.clean_name(own)?;
            let fits = |own: &Attack| own.kinds.contains(&wanted.to_lowercase());
            let found = attacks.by_name.get(&name).and_then(|own| own.iter().position(fits));
            if let Some(own) = found.and_then(|found| Some(attacks.by_name.get_mut(&name)?.remove(found))) {
                attacks.matched.insert(at, (own.skill, Some(own.set)));
            } else if name == MACE_STRIKE && wanted == MACES[1].0 {
                attacks.matched.insert(at, (self.mace_strike(MACES[1].1).unwrap_or_default(), None));
            }
        }
        Ok((attacks, granted))
    }

    fn mace_strike(&self, gem: &str) -> Option<String> {
        self.engine.skills().resolve_effect("", &format!("Metadata/Items/Gems/SkillGem{gem}"), None, "").map(|own| own.id.clone())
    }

    fn clean_name(&self, own: &Value) -> Result<String> {
        Ok(self.item_reader(false)?.clean(own["typeLine"].as_str().unwrap_or_default()))
    }

    fn poe2_gem(&mut self, own: &Value, place: Option<usize>, attacks: &mut Attacks, granted: &Granted) -> Result<Option<(Gem, Option<u32>)>> {
        let is_support = own["support"] == true;
        let name = format!("{}{}", self.clean_name(own)?, if is_support { " Support" } else { "" });
        let summons = [("Spectre:", SPECTRE), ("Companion:", COMPANION)].into_iter().find(|(kind, _)| name.starts_with(kind));
        let attack = place.and_then(|at| attacks.matched.remove(&at)).or_else(|| attacks.take(&name));
        let attack = attack.or_else(|| (name == MACE_STRIKE).then(|| self.mace_strike(MACES[0].1).map(|own| (own, None))).flatten());
        let book = self.engine.words().gem_book(self.engine.skills(), self.game())?;
        let listed = match (&attack, summons) {
            (Some((skill, _)), _) => book.of_effect(skill),
            (None, Some((_, id))) => self.listed(id)?,
            _ => self.called(&name)?,
        };
        let mut gem = match listed {
            Some(listed) => self.gem_of(listed),
            None if is_support => return Ok(None),
            None => {
                let support = self.called(&format!("{name} support"))?.and_then(|own| own.row.second_name.clone());
                let Some(Some((skill, level))) = granted.get(&support.unwrap_or(name.clone()).to_lowercase()) else { return Ok(None) };
                let shown = self.engine.skills().effects.get(skill).map(|own| own.name.clone()).unwrap_or_default();
                Gem { skill_id: skill.clone(), name_spec: shown, level: *level, count: 1, enabled: true, enable_global: [true; 2], ..Default::default() }
            }
        };
        gem.corrupted = own["corrupted"] == true;
        if let Some((kind, _)) = summons {
            self.choose_minion(&mut gem, kind, &name, own);
        }
        let properties = list(own, "properties");
        for (at, property) in properties.iter().enumerate() {
            let next = |step: usize, words: &str| properties.get(at + step).and_then(|own| capture(&shown(own), words)?.parse::<i32>().ok());
            match plain(&text_of(&property["name"])).as_str() {
                "Level" => {
                    let level = next(1, "(%d+) Levels? from Gem").and_then(|own| u32::try_from(own).ok());
                    gem.level = level.or_else(|| first_number(&shown(property)).map(|own| own as u32)).unwrap_or(gem.level);
                    gem.corrupt_level = next(2, "(-?%d+) Levels? from Corruption").unwrap_or(0);
                }
                "Quality" => gem.quality = first_number(&shown(property)).unwrap_or(0.0) as u32,
                _ => {}
            }
        }
        self.check_level(&mut gem);
        Ok(Some((gem, attack.and_then(|(_, set)| set))))
    }

    /// The monster of this name whose reservation is the one shown.
    fn choose_minion(&mut self, gem: &mut Gem, kind: &str, name: &str, own: &Value) {
        let monster = name[kind.len()..].trim_start();
        let reserved = list(own, "properties").iter().filter(|own| plain(&text_of(&own["name"])) == "Reservation").find_map(|own| capture(&shown(own), "([%d%.]+)")?.parse::<f64>().ok());
        let is_spectre = kind == "Spectre:";
        let fits = |own: &&redux_data::skills::MinionDef| own.name == monster && reserved.is_some() && reserved == if is_spectre { own.spectre_reservation } else { own.companion_reservation };
        let found = self.engine.skills().minions.values().filter(fits).map(|own| own.id.clone()).min();
        let Some(id) = found else { return };
        let known = if is_spectre { &mut self.build.spectres } else { &mut self.build.beasts };
        if !known.contains(&id) {
            known.push(id.clone());
        }
        gem.skill_minion = Some(id);
    }

    fn take_poe1_gear(&mut self, own: &Value, options: GearOptions, old: &[SocketGroup], had_none: bool) -> Result<Option<usize>> {
        let mut groups = if options.skills { Vec::new() } else { std::mem::take(self.groups_mut()?) };
        let guardian = (!list(own, "guardian").is_empty()).then(|| self.set_titled(GUARDIAN, false));
        for (name, set) in [("equipment", None), ("guardian", guardian), ("wickerman", None)] {
            let options = GearOptions { first_weapons_only: options.first_weapons_only && name != "wickerman", ..options };
            for own in list(own, name) {
                let arrived = self.read_items(std::slice::from_ref(own), options, |_| None)?;
                let slot = arrived.last().map(|own| own.slot.clone());
                self.receive(arrived, set)?;
                if let Some(slot) = slot {
                    self.take_socketed(own, &slot, &mut groups)?;
                }
            }
        }
        let guards = |gem: &&mut Gem| self.engine.skills().effects.get(&gem.skill_id).is_some_and(|own| own.name == GUARDIAN);
        if let Some(guardian) = guardian {
            let titled = |id: u32| self.build.item_sets.iter().any(|set| set.id == id && set.title == GUARDIAN);
            for gem in groups.iter_mut().flat_map(|group| &mut group.gems).filter(guards) {
                if gem.skill_minion_item_set.is_none_or(titled) {
                    gem.skill_minion_item_set = Some(guardian);
                }
            }
        }
        let mut tied = vec![None; groups.len()];
        let mut main = if options.skills { self.restore_order(&mut groups, &mut tied, old) } else { None };
        if had_none {
            main = Some(largest(&groups));
        }
        *self.groups_mut()? = groups;
        Ok(main)
    }

    fn poe1_gem(&self, own: &Value) -> Result<Option<Gem>> {
        let hybrid = &own["hybrid"];
        let listed = if hybrid.is_object() {
            let listed = self.called(&self.item_reader(false)?.clean(hybrid["baseTypeName"].as_str().unwrap_or_default()))?;
            match listed.filter(|_| hybrid["isVaalGem"] == true) {
                Some(base) => {
                    let book = self.engine.words().gem_book(self.engine.skills(), self.game())?;
                    book.gems.values().find(|own| own.row.is_vaal && own.row.second_effect.as_ref() == Some(&base.row.effect))
                }
                None => listed,
            }
        } else {
            self.called(&self.clean_name(own)?)?
        };
        let Some(listed) = listed else { return Ok(None) };
        let mut gem = self.gem_of(listed);
        for property in list(own, "properties") {
            let value = first_number(&shown(property)).map(|own| own as u32);
            match property["name"].as_str() {
                Some("Level") => gem.level = value.unwrap_or(gem.level),
                Some("Quality") => gem.quality = value.unwrap_or(0),
                _ => {}
            }
        }
        self.check_level(&mut gem);
        Ok(Some(gem))
    }

    fn take_socketed(&self, own: &Value, slot: &str, groups: &mut Vec<SocketGroup>) -> Result<()> {
        let mut linked: BTreeMap<u32, SocketGroup> = BTreeMap::new();
        for held in list(own, "socketedItems").iter().filter(|own| matches!(own["abyssJewel"], Value::Null | Value::Bool(false))) {
            let Some(gem) = self.poe1_gem(held)? else { continue };
            let Some(at) = held["socket"].as_u64().and_then(|at| whole(&own["sockets"][usize::try_from(at).ok()?]["group"])) else { continue };
            let group = linked.entry(at).or_insert_with(|| SocketGroup { enabled: true, main_active_skill: 1, slot: Some(slot.into()), ..Default::default() });
            group.gems.push(gem);
            if let Some(built_in) = held["builtInSupport"].as_str() {
                let name = gsub(&plain(built_in), "Supported by Level 1 ", "").into_owned();
                let book = self.engine.words().gem_book(self.engine.skills(), self.game())?;
                let name = book.imbued(&name).map_or(name, |own| own.row.name.clone());
                group.gems.retain(|gem| !gem.imbued);
                group.gems.insert(0, Gem { name_spec: name, level: 1, count: 1, enabled: true, enable_global: [true; 2], imbued: true, ..Default::default() });
            }
        }
        fn socketed(group: &SocketGroup) -> impl Iterator<Item = &Gem> {
            group.gems.iter().filter(|gem| !gem.imbued)
        }
        for mut group in linked.into_values() {
            let same = |own: &&mut SocketGroup| {
                let names = |group: &SocketGroup| socketed(group).map(|gem| gem.name_spec.to_lowercase()).collect::<Vec<_>>();
                own.slot.as_deref().is_none_or(|own| own == slot) && names(own) == names(&group)
            };
            let Some(known) = groups.iter_mut().find(same) else {
                groups.push(group);
                continue;
            };
            for (gem, new) in known.gems.iter_mut().filter(|gem| !gem.imbued).zip(socketed(&group)) {
                (gem.level, gem.quality) = (new.level, new.quality);
            }
            known.gems.retain(|gem| !gem.imbued);
            if known.slot.is_some() && group.gems.first().is_some_and(|gem| gem.imbued) {
                known.gems.insert(0, group.gems.remove(0));
            }
        }
        Ok(())
    }

    /// Joins an imported skill that an item or passive gives with the group that is already there for it.
    pub(super) fn merge_granted(&mut self) -> Result<bool> {
        let main = self.build.main_group_index();
        let given = |gem: &Gem| self.effect_of(gem).is_some_and(|own| own.from_item || own.from_tree);
        let groups = self.skill_set()?.groups.clone();
        let mut into: Vec<Option<usize>> = vec![None; groups.len()];
        for (at, group) in groups.iter().enumerate() {
            let Some(first) = group.gems.first().filter(|gem| group.source.is_none() && given(gem)) else { continue };
            let fits = |(place, own): &(usize, &SocketGroup)| {
                own.source.as_deref().is_some_and(|source| source != DEFAULT_ATTACK) && own.gems.len() == 1 && own.gems[0].skill_id == first.skill_id && !into.contains(&Some(*place))
            };
            into[at] = groups.iter().enumerate().find(fits).map(|(place, _)| place);
        }
        if into.iter().all(Option::is_none) {
            return Ok(false);
        }
        let mut out = groups.clone();
        for (at, target) in into.iter().enumerate() {
            if let Some(target) = target {
                out[*target].gems.extend(groups[at].gems.iter().skip(1).cloned());
            }
        }
        let main = into.get(main).copied().flatten().unwrap_or(main);
        let left = into.iter().take(main).filter(|own| own.is_none()).count();
        let mut merged = into.iter();
        out.retain(|_| merged.next().is_some_and(Option::is_none));
        *self.groups_mut()? = out;
        self.build.main_socket_group = left as u32 + 1;
        Ok(true)
    }

    /// Finds each old group again by its skills, so that a changed support does not lose the user's settings.
    fn restore_skills(&mut self, before: &mut [Before]) -> Result<()> {
        let mut groups = self.skill_set()?.groups.clone();
        let keys: Vec<Vec<String>> = groups.iter().map(|group| self.active_keys(group)).collect();
        let mut pairs = Vec::new();
        for (new, group) in groups.iter().enumerate().filter(|(new, _)| !keys[*new].is_empty()) {
            for (old, own) in before.iter().enumerate().filter(|(_, own)| own.active == keys[new]) {
                pairs.push((group.gems.len() + own.group.gems.len() - 2 * shared_gems(group, &own.group), old, new));
            }
        }
        pairs.sort_unstable();
        let mut ids: Vec<u32> = groups.iter().map(|group| group.id).collect();
        let mut taken = vec![false; groups.len()];
        for (_, old, new) in pairs {
            if before[old].place.is_some() || taken[new] {
                continue;
            }
            (before[old].place, taken[new]) = (Some(new), true);
            let own = &before[old].group;
            copy_skill_state(own, &mut groups[new]);
            if !ids.contains(&own.id) {
                groups[new].id = own.id;
                ids.push(own.id);
            }
        }
        *self.groups_mut()? = groups;
        let find = |of: fn(&Before) -> bool| {
            before.iter().filter(|own| of(own)).find_map(|own| {
                if let Some(place) = own.place {
                    return Some((place, own));
                }
                let active = own.group.main_active_skill.max(1) as usize - 1;
                let want = own.active.get(active).or(own.active.first())?;
                keys.iter().position(|keys| keys.contains(want)).map(|place| (place, own))
            })
        };
        let (main, calcs) = (find(|own| own.is_main), find(|own| own.is_calcs).map(|(place, _)| place));
        let mut index = main.as_ref().map(|(place, _)| *place);
        if main.as_ref().is_none_or(|(_, own)| own.place.is_none()) {
            let groups = &self.skill_set()?.groups;
            let skill = main.and_then(|(_, own)| own.skill.clone());
            let same = index.and_then(|index| redux_calc::active_skills_of(&groups[index], self.engine.skills()).iter().rposition(|(_, own)| Some(&own.id) == skill.as_ref()));
            let mut active = same.map(|own| own as u32 + 1);
            if active.is_none() {
                let enabled = || groups.iter().enumerate().filter(|(_, group)| group.enabled).map(|(at, _)| at).collect();
                if let Some((group, own)) = self.strongest_skill(&index.map_or_else(enabled, |index| vec![index]))? {
                    (index, active) = (Some(group), Some(own));
                }
            }
            if let Some((index, active)) = index.zip(active) {
                set_active(&mut self.groups_mut()?[index], active);
            }
        }
        let main = index.unwrap_or_else(|| self.skill_set().map_or(0, |set| largest(&set.groups)));
        self.build.main_socket_group = main as u32 + 1;
        set_calcs_group(&mut self.build, calcs.unwrap_or(main));
        Ok(())
    }

    /// The group and skill that deal the most. Damage per hit does not compare with DPS, so it wins only without any.
    pub(super) fn strongest_skill(&self, among: &[usize]) -> Result<Option<(usize, u32)>> {
        let mut best: Option<(usize, u32, f64, bool)> = None;
        let shown = self.counted();
        let active = self.build.active_skill_set;
        // PoB knows the skills of another weapon set only when a group there does more than a bare default attack.
        let does_more = |group: &&SocketGroup| group.enabled && (group.source.as_deref() != Some(DEFAULT_ATTACK) || group.gems.len() > 1 || group.include_in_full_dps);
        let others = self.skill_set()?.groups.iter().filter(does_more).map(|group| self.build.group_weapon_set(Some(group)));
        let calculated: BTreeSet<u32> = others.chain([self.build.active_weapon_set()]).collect();
        for &index in among {
            let group = self.skill_set()?.groups.get(index).ok_or_else(|| failed("unknown socket group"))?;
            if !calculated.contains(&self.build.group_weapon_set(Some(group))) {
                continue;
            }
            for skill in 1..=redux_calc::active_skills_of(group, self.engine.skills()).len() as u32 {
                let mut trial = shown.clone();
                trial.main_socket_group = index as u32 + 1;
                if let Some(own) = trial.skill_sets.iter_mut().find(|set| set.id == active).and_then(|set| set.groups.get_mut(index)) {
                    own.main_active_skill = skill;
                }
                let Ok(view) = self.engine.view_of(&trial) else { continue };
                let minion = self.engine.minion_of(&view);
                let damage = minion.as_ref().and_then(|(_, own)| own.get("CombinedDPS")).or_else(|| view.outputs.player.get("CombinedDPS")).unwrap_or(0.0);
                let per_hit = minion.as_ref().map_or(view.base.skill.show_average, |(base, _)| base.skill.show_average);
                let better = best.is_none_or(|(_, _, most, hit)| hit && !per_hit || hit == per_hit && damage > most);
                if damage > 0.0 && better {
                    best = Some((index, skill, damage, per_hit));
                }
            }
        }
        Ok(best.map(|(group, skill, _, _)| (group, skill)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(names: &[&str]) -> SocketGroup {
        let gem = |name: &&str| Gem { name_spec: name.to_string(), skill_id: name.to_string(), count: 1, enabled: true, ..Default::default() };
        SocketGroup { enabled: true, main_active_skill: 1, gems: names.iter().map(gem).collect(), ..Default::default() }
    }

    #[test]
    fn a_changed_support_keeps_the_settings_of_the_skill() {
        let mut old = group(&["Arc", "Faster Casting"]);
        (old.enabled, old.main_active_skill, old.gems[0].skill_part) = (false, 2, Some(3));
        old.unread.attrs.push((CALCS_SKILL.into(), "2".into()));
        let mut new = group(&["Arc", "Spell Echo"]);
        copy_skill_state(&old, &mut new);
        assert_eq!((new.enabled, new.main_active_skill, new.gems[0].skill_part), (false, 2, Some(3)));
        assert_eq!(super::super::skills::kept_number(&new, CALCS_SKILL), Some(2));
        assert_eq!(shared_gems(&old, &new), 1);
    }

    #[test]
    fn the_first_of_the_largest_groups_is_the_guess() {
        assert_eq!(largest(&[group(&["a"]), group(&["a", "b"]), group(&["c", "d"])]), 1);
    }
}
