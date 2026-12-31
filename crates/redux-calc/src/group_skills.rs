//! The skills a socket group gives the player, as the skill lists show them.

use redux_core::{Build, Game, ItemSet, PassiveTree, SocketGroup};
use redux_data::bases::ItemBaseIndex;
use redux_data::skills::{GrantedEffectDef, SkillDatabase, SkillModMapping};
use rustc_hash::FxHashMap;

use crate::gear_state::Hands;
use crate::skill_eval::{active_candidates, stage_limit, with_slot_supports};
use crate::skill_scope::compatible_supports;

#[derive(Clone, Debug, Default)]
pub struct GroupSkill {
    /// The place of the gem in its group.
    pub gem: usize,
    pub effect: String,
    pub supports: Vec<String>,
    /// The weapons of the group's weapon set cannot use it.
    pub is_disabled: bool,
    pub why_disabled: Option<&'static str>,
    pub has_stages: bool,
    pub uses_mines: bool,
    pub minions: Vec<String>,
    pub minion: Option<String>,
    pub minion_skills: Vec<String>,
    /// How many of the minion skills are gems of the group.
    pub socketed_skills: usize,
    pub is_from_item: bool,
}

/// The thorns skill that each Barbs support adds.
const BARBS: [(&str, &str); 3] = [
    ("SupportBarbsPlayer", "TriggeredBarbsPlayer"),
    ("SupportBarbsPlayerTwo", "TriggeredBarbsPlayerTwo"),
    ("SupportBarbsPlayerThree", "TriggeredBarbsPlayerThree"),
];

/// Skills that a skill or a support gives to its minions, by the start of its id.
const ADDED_BY_SKILLS: [(&str, &str); 3] = [
    ("SummonSentinelOfRadiance", "GuardianSentinelFireAura"),
    ("SupportInfernalLegion", "InfernalLegion"),
    ("SupportMinionInstability", "MinionInstability"),
];

/// Skills that a line of a passive or an item adds to every minion.
const ADDED_TO_MINIONS: [(&str, &str); 3] = [
    ("minions explode when reduced to low life", "MinionInstability"),
    ("your minions spread caustic ground on death", "SiegebreakerCausticGround"),
    ("your minions spread burning ground on death", "ReplicaSiegebreakerBurningGround"),
];

pub struct GroupReader<'a> {
    pub build: &'a Build,
    pub tree: Option<&'a PassiveTree>,
    pub bases: Option<&'a ItemBaseIndex>,
    pub skills: &'a SkillDatabase,
    /// The lines of the taken passives and worn items, in lower case.
    pub lines: &'a [String],
}

impl GroupReader<'_> {
    /// Why the weapons of an item set cannot use a skill of the companion that wears it.
    pub fn companion_problem(&self, set: Option<&ItemSet>, effect: &GrantedEffectDef, summon: &GroupSkill) -> Option<&'static str> {
        let weapon_set = set.map_or(1, |set| set.weapon_set);
        let mut wearer = self.build.clone();
        wearer.active_item_set = set.or(self.build.item_sets.first())?.id;
        let supports = summon.supports.iter().filter_map(|id| self.skills.effects.get(id)).filter(|own| own.can_support(self.build.game, effect));
        Hands::of_set(&wearer, None, self.bases, weapon_set).why_unusable(self.build.game, effect, supports)
    }

    pub fn skills_of(&self, group: &SocketGroup) -> Vec<GroupSkill> {
        let groups = self.build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        let linked = with_slot_supports(self.build, self.skills, groups, group);
        let linked = linked.as_ref().unwrap_or(group);
        let hands = Hands::of_set(self.build, self.tree, self.bases, self.build.group_weapon_set(Some(group)));
        let (candidates, _) = active_candidates(self.build, self.skills, linked);
        let mut found = Vec::with_capacity(candidates.len());
        for candidate in &candidates {
            let (gem, eff) = (candidate.gem, candidate.eff);
            let source = candidate.granted_by.unwrap_or(gem);
            let Some(place) = linked.gems.iter().position(|own| std::ptr::eq(own, source)).filter(|&place| place < group.gems.len()) else { continue };
            let own = self.skills.resolve_effect(&source.skill_id, &source.gem_id, source.variant_id.as_deref(), &source.name_spec);
            let grants = own.is_some_and(|own| own.id == eff.id || self.skills.granted_effects(&source.gem_id, source.variant_id.as_deref(), &own.id).any(|other| other.id == eff.id));
            if !grants {
                continue;
            }
            let supports: Vec<&GrantedEffectDef> = compatible_supports(self.build.game, self.skills, linked, gem, eff).map(|(_, support)| support).collect();
            let part = gem.skill_part.unwrap_or(1);
            let (stats, _) = self.skills.eval_skill_stats(self.build.game, eff, gem.level.max(1), gem.quality, self.build.level);
            let mut skill = GroupSkill {
                gem: place,
                effect: eff.id.clone(),
                is_from_item: eff.from_item || group.source.as_deref().is_some_and(|own| own.starts_with("Item:")),
                why_disabled: hands.why_unusable(self.build.game, eff, supports.iter().copied()),
                has_stages: stage_limit(self.skills, eff, &stats, part) > 0.0 || has_buff_stages(self.skills, eff, &stats),
                uses_mines: eff.has_base_flag("mine") || supports.iter().any(|support| support.add_flags.iter().any(|flag| flag == "mine")),
                ..GroupSkill::default()
            };
            skill.is_disabled = skill.why_disabled.is_some();
            if self.build.game == Game::Poe1 {
                (skill.is_disabled, skill.has_stages, skill.uses_mines) = (false, false, false);
            }
            self.add_minions(&mut skill, linked, eff, &supports, gem.skill_minion.as_deref());
            skill.supports = supports.into_iter().map(|support| support.id.clone()).collect();
            found.push(skill);
        }
        for (place, gem) in group.gems.iter().enumerate().filter(|(_, gem)| gem.enabled) {
            let own = self.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
            let thorns = own.and_then(|own| BARBS.iter().find(|(support, _)| *support == own.id)).map(|(_, thorns)| *thorns);
            if let Some(effect) = thorns.filter(|effect| !found.iter().any(|skill| skill.effect == *effect)) {
                found.push(GroupSkill { gem: place, effect: effect.to_string(), ..GroupSkill::default() });
            }
        }
        found
    }

    /// The skills that the groups of the mercenary hold, or its plain attack.
    fn mercenary_skills(&self) -> Vec<String> {
        let groups = self.build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        let leader = self.build.mercenary_leader();
        let own = groups.iter().enumerate().filter(|(index, group)| group.mercenary && (group.enabled || leader == Some(*index))).flat_map(|(_, group)| self.skills_of(group));
        let own: Vec<String> = own.map(|skill| skill.effect).collect();
        if own.is_empty() { vec!["Melee".into()] } else { own }
    }

    fn add_minions(&self, skill: &mut GroupSkill, group: &SocketGroup, eff: &GrantedEffectDef, supports: &[&GrantedEffectDef], chosen: Option<&str>) {
        let kinds = crate::minion::chosen_monsters(self.build, eff).unwrap_or(&eff.minion_list);
        skill.minions = kinds.clone();
        for kind in supports.iter().flat_map(|support| &support.added_minions) {
            if self.build.game == Game::Poe2 || !skill.minions.contains(kind) {
                skill.minions.push(kind.clone());
            }
        }
        let kind = skill.minions.iter().find(|kind| Some(kind.as_str()) == chosen).or(skill.minions.first());
        skill.minion = kind.cloned();
        if eff.id == "CallMercenary" {
            skill.minion_skills = self.mercenary_skills();
            return;
        }
        let Some(minion) = kind.and_then(|kind| self.skills.minions.get(kind)) else { return };
        let socketed = eff.minion_skill_support.as_ref().and_then(|id| self.skills.effects.get(id));
        for gem in socketed.into_iter().flat_map(|_| group.gems.iter().skip(1)).filter(|gem| gem.enabled) {
            let own = self.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
            let accepts = |own: &&GrantedEffectDef| {
                let fits_palm = !eff.minion_hollow_palm || own.weapon_types.iter().any(|kind| kind == "Quarterstaff");
                !own.support && fits_palm && socketed.is_some_and(|support| support.accepts_socketed(own))
            };
            let Some(own) = own.filter(accepts) else { continue };
            skill.minion_skills.push(own.id.clone());
            let paired = self.skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).filter(|other| other.id != own.id);
            skill.minion_skills.extend(paired.filter(accepts).map(|other| other.id.clone()));
        }
        skill.socketed_skills = skill.minion_skills.len();
        skill.minion_skills.extend(minion.skills.iter().filter(|id| self.skills.effects.contains_key(*id)).cloned());
        let of_supports = [&eff].into_iter().chain(supports).filter_map(|own| ADDED_BY_SKILLS.iter().find(|(start, _)| own.id.starts_with(start)));
        skill.minion_skills.extend(of_supports.map(|(_, id)| id.to_string()).filter(|id| self.skills.effects.contains_key(id)));
        let added = ADDED_TO_MINIONS.iter().filter(|(start, _)| self.lines.iter().any(|line| line.starts_with(start)));
        skill.minion_skills.extend(added.map(|(_, id)| id.to_string()).filter(|id| self.skills.effects.contains_key(id)));
        if skill.minion_skills.is_empty() {
            skill.minion_skills.push(if self.build.game == Game::Poe2 { "MeleeAtAnimationSpeed" } else { "Melee" }.to_string());
        }
    }

    /// Which of the first `count` weapon sets have the weapons that the chosen skill of a group needs.
    pub fn usable_sets(&self, group: &SocketGroup, skill: Option<&GroupSkill>, count: u32) -> Vec<bool> {
        let effect = skill.and_then(|skill| self.skills.effects.get(&skill.effect));
        let Some((skill, effect)) = skill.zip(effect) else { return vec![true; count as usize] };
        debug_assert!(skill.gem < group.gems.len());
        let supports = || skill.supports.iter().filter_map(|id| self.skills.effects.get(id));
        (1..=count).map(|set| Hands::of_set(self.build, self.tree, self.bases, set).can_use(self.build.game, effect, supports())).collect()
    }

    pub fn keeps_every_set(&self, group: &SocketGroup, skills: &[GroupSkill]) -> bool {
        skills.iter().any(|skill| {
            let (Some(effect), Some(gem)) = (self.skills.effects.get(&skill.effect), group.gems.get(skill.gem)) else { return false };
            let (stats, _) = self.skills.eval_skill_stats(self.build.game, effect, gem.level.max(1), gem.quality, self.build.level);
            crate::reservation::has_skill_data(self.skills, effect, &stats, "reservesInAllWeaponSets")
        })
    }
}

/// PoB joins the skill's name without its spaces, so "Sigil of Power" never finds "SigilOfPowerMaxStages".
fn has_buff_stages(skills: &SkillDatabase, eff: &GrantedEffectDef, stats: &FxHashMap<String, f64>) -> bool {
    let wanted = format!("Multiplier:{}MaxStages", eff.name.split_whitespace().collect::<String>());
    stats.iter().filter(|(_, value)| **value > 0.0).filter_map(|(stat, _)| skills.stat_mappings(eff, stat)).flatten().any(|own| {
        matches!(own, SkillModMapping::Mod { name, global_effect: Some(_), .. } if *name == wanted)
    })
}

/// The level at which an item grants the skill of a group.
pub fn level_from_item(build: &Build, group: &SocketGroup, skill: &str) -> Option<u32> {
    crate::gear_state::granted_level(build, group, skill)
}

impl GroupSkill {
    /// True when a support works on the skill as the group's other supports leave it.
    pub fn accepts(&self, game: Game, skills: &SkillDatabase, support: &GrantedEffectDef, imbued: bool) -> bool {
        let Some(effect) = skills.effects.get(&self.effect) else { return false };
        if support.from_item && (effect.from_item || self.is_from_item) {
            return false;
        }
        let mut types = effect.skill_types.clone();
        if !imbued {
            types.extend(self.supports.iter().filter_map(|id| skills.effects.get(id)).flat_map(|own| own.add_skill_types.iter().cloned()));
        }
        let socketed = || self.minion_skills.iter().take(self.socketed_skills).filter_map(|id| skills.effects.get(id));
        if support.id == "SupportBladeEruptionPlayer" {
            let own = GrantedEffectDef { ignore_minion_types: true, ..support.clone() };
            return own.can_support_as(game, effect, &effect.skill_types) || socketed().any(|effect| own.can_support(game, effect));
        }
        support.can_support_as(game, effect, &types) || !support.ignore_minion_types && socketed().any(|own| support.can_support(game, own))
    }
}
