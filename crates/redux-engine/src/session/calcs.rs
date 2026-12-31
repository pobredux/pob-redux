use redux_core::{Build, ConfigValue, Game, Gem, SocketGroup};
use redux_data::SkillDatabase;

use super::set_calcs_group;

const TWINS: [&str; 6] = ["skillPartCalcs", "skillStageCountCalcs", "skillMineCountCalcs", "skillMinionCalcs", "skillMinionItemSetCalcs", "skillMinionSkillCalcs"];
pub(super) const CALCS_SKILL: &str = "mainActiveSkillCalcs";
const GODS: [&str; 3] = ["bandit", "pantheonMajorGod", "pantheonMinorGod"];

fn follow_gem(gem: &mut Gem) {
    let text = |value: Option<u32>| value.map(|value| value.to_string());
    let own = [
        text(gem.skill_part),
        text(gem.skill_stage_count),
        text(gem.skill_mine_count),
        gem.skill_minion.clone(),
        text(gem.skill_minion_item_set),
        text(gem.skill_minion_skill),
    ];
    let base = gem.unread.attrs.iter().find(|(name, _)| name == "statSetIndex").map(|(_, value)| value.clone());
    gem.unread.attrs.retain(|(name, _)| !TWINS.contains(&name.as_str()) && name != "statSetIndexCalcs");
    gem.unread.attrs.extend(TWINS.iter().zip(own).filter_map(|(name, value)| Some((name.to_string(), value?))));
    gem.unread.attrs.extend(base.map(|value| ("statSetIndexCalcs".into(), value)));
    let lookups: Vec<String> = gem.unread.xml.iter().filter(|xml| xml.starts_with("<MinionSkillIndexLookup ")).map(|xml| xml.replace("MinionSkillIndexLookup", "MinionSkillIndexLookupCalcs")).collect();
    gem.unread.xml.retain(|xml| !xml.starts_with("<StatSetCalcsIndex") && !xml.starts_with("<MinionSkillIndexLookupCalcs"));
    let sets = gem.stat_sets.iter().map(|(effect, index)| format!("<StatSetCalcsIndex grantedEffect=\"{effect}\" index=\"{index}\"/>"));
    gem.unread.xml.extend(sets.chain(lookups));
}

/// A gem without minions or parts keeps no choice of one.
pub(super) fn settle_gems(build: &mut Build, skills: &SkillDatabase) {
    let active = build.active_skill_set;
    let gear: Vec<u32> = build.item_sets.iter().map(|set| set.id).collect();
    let (spectres, beasts, poe2) = (build.spectres.clone(), build.beasts.clone(), build.game == Game::Poe2);
    let groups = build.skill_sets.iter_mut().filter(|set| set.id == active).flat_map(|set| &mut set.groups).filter(|group| group.enabled);
    let effect_of = |gem: &Gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    let with_added = groups.flat_map(|group| {
        let added: Vec<String> = group.gems.iter().filter(|gem| gem.enabled).filter_map(effect_of).filter(|own| own.support).flat_map(|own| own.added_minions.iter().cloned()).collect();
        group.gems.iter_mut().map(move |gem| (gem, added.clone()))
    });
    for (gem, added) in with_added.filter(|(gem, _)| gem.enabled) {
        let Some(own) = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec).filter(|own| !own.support) else { continue };
        let grants_more = skills.gem_for_effect(&gem.gem_id, &own.id).is_some_and(|info| info.secondary_granted_effect_id.is_some() || info.additional_granted_effect_id.is_some() || !info.further_granted_effect_ids.is_empty());
        let summons = !own.minion_list.is_empty() || own.name.starts_with("Spectre") || own.name.starts_with("Companion") || own.id.starts_with("RaiseSpectre");
        if !summons && !grants_more {
            (gem.skill_minion, gem.skill_minion_item_set, gem.skill_minion_skill) = (None, None, None);
        }
        if !summons && gem.skill_minion.is_some() {
            let granted: Vec<&String> = skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).into_iter().flat_map(|own| &own.minion_list).collect();
            if !granted.is_empty() && !granted.iter().any(|id| gem.skill_minion.as_ref() == Some(id)) {
                gem.skill_minion = granted.first().map(|id| id.to_string());
            }
        }
        if summons {
            let kind = ["Companion", "Spectre"].into_iter().find(|kind| poe2 && own.name.starts_with(&format!("{kind}:")));
            let list = match kind {
                Some("Companion") => &beasts,
                Some(_) => &spectres,
                None if own.id.starts_with("RaiseSpectre") => &spectres,
                None => &own.minion_list,
            };
            let is_minion = |id: &String| list.contains(id) || added.contains(id);
            if gem.skill_minion.as_ref().map_or(kind.is_some(), |id| !is_minion(id)) {
                gem.skill_minion = list.first().or(added.first()).cloned();
            }
            if let Some((kind, minion)) = kind.zip(gem.skill_minion.as_ref().and_then(|id| skills.minions.get(id))) {
                gem.name_spec = format!("{kind}: {}", minion.name);
            } else if gem.name_spec == "Spectre: {0}" {
                gem.name_spec = "Summon Spectre".into();
            } else if gem.name_spec == "Companion: {0}" {
                gem.name_spec = "Tamed Companion".into();
            }
        }
        gem.skill_part = match own.parts_area.len() as u32 {
            0 | 1 if grants_more => gem.skill_part,
            0 | 1 => None,
            count => gem.skill_part.map(|part| part.min(count)),
        };
        if gem.skill_minion_item_set.is_some_and(|own| !gear.contains(&own)) {
            gem.skill_minion_item_set = gear.first().copied();
        }
    }
}

/// The main group cannot keep a skill it lost.
pub(super) fn settle_main_choice(build: &mut Build, skills: &SkillDatabase) {
    let (active, main, poe2) = (build.active_skill_set, build.main_group_index(), build.game == Game::Poe2);
    let Some(set) = build.skill_sets.iter_mut().find(|set| set.id == active) else { return };
    let last_of = |group: &SocketGroup| redux_calc::active_skills_of(group, skills).len() as u32;
    // In PoE2 PoB works out the cost of each skill as if its group were the main one.
    for group in set.groups.iter_mut().filter(|group| poe2 && group.enabled) {
        let last = last_of(group);
        group.main_active_skill = if last == 0 { group.main_active_skill } else { group.main_active_skill.min(last) };
    }
    let Some(group) = set.groups.get_mut(main) else { return };
    let last = last_of(group);
    if last == 0 {
        return;
    }
    group.main_active_skill = group.main_active_skill.min(last);
    for (_, value) in group.unread.attrs.iter_mut().filter(|(name, value)| name == CALCS_SKILL && value.parse().is_ok_and(|own: u32| own > last)) {
        *value = last.to_string();
    }
}

/// The Calcs tab shows the choices of the main view. Only its group and skill can differ.
pub(super) fn follow_main_view(build: &mut Build) {
    let active = build.active_skill_set;
    for gem in build.skill_sets.iter_mut().filter(|set| set.id == active).flat_map(|set| &mut set.groups).flat_map(|group| &mut group.gems) {
        follow_gem(gem);
    }
}

pub(super) fn start_on_main_skill(build: &mut Build) {
    let (active, main) = (build.active_skill_set, build.main_group_index());
    set_calcs_group(build, main);
    for group in build.skill_sets.iter_mut().filter(|set| set.id == active).flat_map(|set| &mut set.groups) {
        group.unread.attrs.retain(|(name, _)| name != CALCS_SKILL);
        group.unread.attrs.push((CALCS_SKILL.into(), group.main_active_skill.to_string()));
    }
}

/// Older PoE1 builds keep the bandit and the gods outside the options.
pub(super) fn take_gods(build: &mut Build) {
    if build.game != Game::Poe1 || build.config_sets.len() > 1 {
        return;
    }
    let saved = [&build.bandit, &build.pantheon_major, &build.pantheon_minor].map(|own| own.clone().filter(|own| own != "None"));
    let Some(set) = build.config_sets.first_mut() else { return };
    for (name, value) in GODS.iter().zip(saved) {
        if let Some(value) = value.filter(|_| !set.inputs.contains_key(*name)) {
            set.inputs.insert(name.to_string(), ConfigValue::String(value));
        }
    }
}

pub(super) fn show_gods(build: &mut Build) {
    if build.game != Game::Poe1 {
        return;
    }
    let set = build.active_config_set_ref();
    let chosen = GODS.map(|name| match set.and_then(|set| set.inputs.get(name)) {
        Some(ConfigValue::String(value)) => Some(value.clone()),
        _ => Some("None".into()),
    });
    [build.bandit, build.pantheon_major, build.pantheon_minor] = chosen;
}
