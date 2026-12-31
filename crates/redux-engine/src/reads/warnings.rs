//! What the build cannot afford, and what it holds more of than it can use.

use std::collections::BTreeMap;

use rayon::prelude::*;
use redux_core::{Build, Result};
use redux_data::GrantedEffectDef;

use super::sidebar::Panel;
use super::skills::{Groups, ShownGroup};
use super::tree_state::WORN_ORDER;
use super::Read;

const MOST_SUPPORTS: usize = 5;

struct Cost {
    skill: String,
    life: f64,
    mana: f64,
    /// A skill that reserves a share of the pool pays its cost with that share.
    reserves_share: bool,
}

impl Panel<'_> {
    /// What the character has to pay a cost of life or mana with.
    pub(super) fn left_to_pay(&self, pool: &str) -> f64 {
        match pool {
            "Life" => self.value(false, "LifeUnreserved"),
            _ => self.value(false, "ManaUnreserved") + if self.shields_mana() { self.value(false, "EnergyShield") } else { 0.0 },
        }
    }
}

impl Read<'_> {
    fn costs(&self, build: &Build, groups: &Groups) -> Result<Vec<Cost>> {
        let effects = &self.engine.skills().effects;
        let is_used = |own: &&ShownGroup| own.index == groups.main || own.group.enabled && self.is_slot_active(build, own.group);
        let is_bare_attack = |own: &ShownGroup| own.group.source.as_deref() == Some("Default Attack") && own.gems.len() == 1 && !own.group.include_in_full_dps;
        let used = groups.list.iter().filter(is_used).filter(|own| own.index == groups.main || !is_bare_attack(own));
        let of_group = |own: &ShownGroup| -> Vec<_> { own.skills.iter().enumerate().map(|(place, skill)| (own.index, place, effects.get(&skill.effect))).collect() };
        let skills: Vec<_> = used.flat_map(of_group).collect();
        let set = build.active_skill_set_ref().map(|set| set.id);
        self.engine.with_calc_threads(|| {
            let one = |(group, place, effect): (usize, usize, Option<&GrantedEffectDef>)| {
                let mut chosen = build.clone();
                chosen.main_socket_group = group as u32 + 1;
                if let Some(own) = chosen.skill_sets.iter_mut().find(|own| Some(own.id) == set).and_then(|own| own.groups.get_mut(group)) {
                    own.main_active_skill = place as u32 + 1;
                }
                let out = self.engine.calculate_build(&chosen);
                let reserves_share = effect.is_some_and(|effect| effect.levels.values().any(|row| row.mana_reservation_percent.or(row.life_reservation_percent).is_some()));
                Cost { skill: effect.map_or_else(String::new, |effect| effect.name.clone()), life: out.life_cost, mana: out.mana_cost, reserves_share }
            };
            skills.into_par_iter().map(one).collect()
        })
    }

    pub(super) fn cost_warnings(&self, build: &Build, panel: &Panel, groups: &Groups) -> Result<Vec<String>> {
        let costs = self.costs(build, groups)?;
        let mut out = Vec::new();
        for (pool, cost) in [("Life", (|own: &Cost| own.life) as fn(&Cost) -> f64), ("Mana", |own| own.mana)] {
            let left = panel.left_to_pay(pool);
            let short: Vec<&str> = costs.iter().filter(|own| cost(own) > left && !own.reserves_share).map(|own| own.skill.as_str()).collect();
            if !short.is_empty() {
                let pool = if pool == "Mana" && panel.shields_mana() { "Energy Shield and Mana" } else { pool };
                out.push(format!("You do not have enough {pool} to use: {}", short.join(", ")));
            }
        }
        for (pool, share) in [("life", "LifeUnreservedPercent"), ("Mana", "ManaUnreservedPercent")] {
            if !self.is_poe2() && panel.value(false, share) < 0.0 && !costs.is_empty() {
                let all: Vec<&str> = costs.iter().map(|own| own.skill.as_str()).collect();
                out.push(format!("You do not have enough Unreserved {pool}% to use: {}", all.join(", ")));
            }
        }
        Ok(out)
    }

    pub(super) fn item_warnings(&self, build: &Build, panel: &Panel, groups: &Groups) -> Result<Vec<String>> {
        let mut out = Vec::new();
        if !self.config_is_on("ignoreJewelLimits")? {
            let mut used: BTreeMap<&str, u32> = BTreeMap::new();
            for (_, item) in build.socketed_jewels() {
                let Some(limit) = item.limit else { continue };
                let key = if item.base_name.contains("Timeless") { "Historic" } else { super::jewels::names_of(item).1.unwrap_or_default() };
                let count = used.entry(key).or_default();
                *count += 1;
                if *count > limit {
                    out.push(format!("You are exceeding jewel limit with the jewel {key}"));
                }
            }
        }
        if self.is_poe2() {
            self.poe2_gem_warnings(panel, groups, &mut out);
        } else {
            self.poe1_slot_warnings(build, groups, &mut out)?;
        }
        Ok(out)
    }

    fn poe2_gem_warnings(&self, panel: &Panel, groups: &Groups, out: &mut Vec<String>) {
        let is_shown_support = |own: &super::gems::Socketed| own.effect.is_some_and(|effect| effect.support && !effect.hidden);
        for own in groups.list.iter().filter(|own| own.group.enabled) {
            if own.gems.iter().filter(|(_, gem, own)| gem.enabled && is_shown_support(own)).count() > MOST_SUPPORTS {
                out.push(format!("You have too many gems in your {} socket group", own.display_label()));
            }
        }
        let most = 1.0 + self.total("MaxLineageCount").unwrap_or(0.0);
        let mut lineage: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for own in groups.list.iter().filter(|own| own.group.enabled) {
            for listed in own.gems.iter().filter(|(_, gem, _)| gem.enabled).filter_map(|(_, _, own)| own.listed).filter(|listed| listed.is_support && listed.is_lineage(self)) {
                lineage.entry(&listed.row.name).or_default().push(own.display_label());
            }
        }
        for (name, places) in lineage.into_iter().filter(|(_, places)| places.len() as f64 > most) {
            out.push(format!("You have too many {name} lineage support gems allocated. Max allowed is {most}. Locations: {}", places.join(", ")));
        }
        let is_granted = |own: &ShownGroup, place: usize| place == 0 && own.group.source.as_deref().is_some_and(|source| source == "Default Attack" || source.starts_with("Item:") || source.starts_with("Tree:"));
        let takes_a_slot = |own: &super::gems::Socketed| !own.effect.is_some_and(|effect| effect.support || effect.from_item || effect.from_tree);
        let is_counted = |own: &&ShownGroup| {
            own.group.enabled && own.gems.iter().enumerate().any(|(place, (_, gem, socketed))| gem.enabled && !is_granted(own, place) && takes_a_slot(socketed))
        };
        let used = groups.list.iter().filter(is_counted).count();
        let most = panel.skill_slots() + self.total("SkillSlots").unwrap_or(0.0);
        if used as f64 > most {
            out.push(format!("You have too many gem groups allocated. Max allowed is {most}. You have {used} non-item/non-granted gem groups allocated."));
        }
    }

    fn poe1_slot_warnings(&self, build: &Build, groups: &Groups, out: &mut Vec<String>) -> Result<()> {
        let mut worn = build.equipped_items();
        worn.sort_by_key(|(slot, _)| WORN_ORDER.iter().position(|own| own == slot).unwrap_or(WORN_ORDER.len()));
        for (slot, item) in &worn {
            let sockets = item.sockets.chars().filter(|own| matches!(own, 'R' | 'G' | 'B' | 'W')).count();
            let in_slot = groups.list.iter().filter(|own| own.group.enabled && own.group.source.is_none() && own.group.slot.as_deref() == Some(*slot));
            let gems = in_slot.flat_map(|own| &own.gems).filter(|(_, gem, own)| gem.enabled && own.listed.is_some()).count();
            if gems > sockets {
                out.push(format!("You have too many gems in your {slot} slot"));
            }
        }
        let mut bare = Vec::new();
        for (slot, item) in &worn {
            let Some(item) = self.read_item(item)? else { continue };
            let Some(base) = &item.base else { continue };
            if base.raw.get("cannotBeAnointed").truthy() || base.sub_type.as_deref() == Some("Talisman") || !(item.can_be_anointed || base.kind == "Amulet") {
                continue;
            }
            let lines = item.enchant_lines.iter().chain(&item.implicit_lines).chain(&item.explicit_lines).chain(&item.crucible_lines);
            let anoints = lines.filter(|own| own.line.contains("Allocates ") || base.sub_type.as_deref() == Some("Blightcore") && own.line.to_ascii_lowercase().starts_with("1 added passive skill is ")).count();
            match (1 + usize::from(item.extra_enchants)).saturating_sub(anoints) {
                0 => {}
                1 => bare.push(slot.to_string()),
                missing => bare.push(format!("{slot} ({missing} missing)")),
            }
        }
        if !bare.is_empty() {
            out.push(format!("You have eligible items missing an anoint: {}", bare.join(", ")));
        }
        Ok(())
    }
}
