use redux_core::{Build, Gem, MercenaryGroups, PassiveTree, SocketGroup};
use redux_data::{GrantedEffectDef, ItemBaseIndex, MinionDef, SkillDatabase, SkillModMapping};
use redux_mods::store::BUFF_SOURCES;
use redux_mods::{CondId, EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModType, Modifier, NoopBreakdown};
use rustc_hash::FxHashMap;

use crate::full_dps::slot_in_use;
use crate::gear_state::Hands;
use crate::gem_level::highest_level_at;
use crate::minion::{outfit, MinionSummon, SocketedSkills, Summoning, BASE_SOURCE};
use crate::skill_eval::{ExposureSource, GUARD_SKILLS, config_checked, config_choice, config_number, push_skill_mod};

const MERCENARY_LEVEL: u32 = 84;

pub fn mercenary_level(build: &Build) -> u32 {
    config_number(build, "mercenaryLevel").map_or(MERCENARY_LEVEL, |level| level as u32).clamp(1, 100)
}

/// The stats a hired mercenary gains with level, which the game never shows.
pub(crate) fn mercenary_stats(build: &Build, skills: &SkillDatabase, enemy_level: u32) -> FxHashMap<String, f64> {
    let Some(known) = config_choice(build, "mercenaryBuild").and_then(|kind| skills.mercenary_builds.get(kind)) else {
        return FxHashMap::default();
    };
    let level = f64::from(mercenary_level(build).max(enemy_level.min(68)).clamp(24, MERCENARY_LEVEL));
    let at = |[early, middle, late]: [f64; 3]| {
        let (from, to, start, span) = if level > 68.0 { (middle, late, 68.0, 16.0) } else { (early, middle, 24.0, 44.0) };
        (from + (to - from) * (level - start) / span).floor()
    };
    known.iter().map(|(stat, values)| (stat.clone(), at(*values))).filter(|(_, value)| *value != 0.0).collect()
}

pub(crate) fn can_equip(build: &Build, tree: Option<&PassiveTree>, slot: &str, item: &redux_core::Item) -> bool {
    if !item.rarity.is_unique() {
        return true;
    }
    if item.name.contains("Kalandra's Touch") {
        return false;
    }
    let kind = match slot.split_once(" Abyssal Socket").map_or(slot, |(parent, _)| parent) {
        "Ring 1" | "Ring 2" => "Rings",
        "Weapon 1" | "Weapon 2" => "Weapons, Shields and Quivers",
        "Helmet" => "Helmets",
        "Amulet" => "Amulets",
        "Belt" => "Belts",
        other => other,
    };
    let allowed = format!("Your Mercenary can equip Unique {kind}");
    let nodes = tree.zip(build.active_spec_ref()).into_iter().flat_map(|(tree, spec)| spec.allocated.iter().filter_map(|id| tree.node_by_id(*id)));
    nodes.flat_map(|node| &node.stats).any(|line| line.eq_ignore_ascii_case(&allowed))
}

pub(crate) fn add_own_mods(
    parser: &ModParser,
    build: &Build,
    skills: &SkillDatabase,
    def: &MinionDef,
    enemy_level: u32,
    ctx: &mut EvalContext,
    mod_db: &mut ModDb,
) {
    const DAMAGE_SCALING_LEVELS: [f64; 2] = [45.0, 83.0];
    const ATTACK_SCALING: f64 = 100.0;
    const DOT_TAKEN: f64 = -80.0;
    const AILMENT_CUTS: [(KeywordFlags, f64); 3] =
        [(KeywordFlags::IGNITE, -72.0), (KeywordFlags::BLEED, -86.0), (KeywordFlags::POISON, -50.0)];
    let level = f64::from(mercenary_level(build));
    let taper = ((level - DAMAGE_SCALING_LEVELS[0]) / (DAMAGE_SCALING_LEVELS[1] - DAMAGE_SCALING_LEVELS[0])).clamp(0.0, 1.0);
    let s = parser.stats;
    let mut add = |name: &str, ty: &str, value: f64, flags: ModFlags, keywords: KeywordFlags| {
        push_skill_mod(parser, mod_db, name, ty, value, flags.bits(), keywords.bits(), &[], BASE_SOURCE);
    };
    let (any, no_keyword) = (ModFlags::empty(), KeywordFlags::empty());
    add("Damage", "MORE", def.permanent_damage_penalty * taper, any, no_keyword);
    add("Damage", "MORE", ATTACK_SCALING * taper, ModFlags::ATTACK, no_keyword);
    add("DamageTakenOverTime", "MORE", DOT_TAKEN, any, no_keyword);
    for (ailment, cut) in AILMENT_CUTS {
        add("Damage", "MORE", cut, any, ailment);
    }
    let penalty = match enemy_level {
        68.. => -60.0,
        46.. => -30.0,
        _ => 0.0,
    };
    for stat in [s.fire_resist, s.cold_resist, s.lightning_resist, s.chaos_resist] {
        mod_db.add(Modifier::new(stat, ModType::Base, penalty).with_source(BASE_SOURCE));
    }
    for (stat, value) in mercenary_stats(build, skills, enemy_level) {
        for mapping in skills.mercenary_stat_map.get(&stat).or_else(|| skills.global_stat_map.get(&stat)).into_iter().flatten() {
            match mapping {
                SkillModMapping::Mod { name, ty, value: fixed, flags, keyword_flags, div, mult, tags, global_effect: None, .. } => {
                    let value = fixed.unwrap_or(value * mult / div.max(1e-9));
                    push_skill_mod(parser, mod_db, name, ty, value, *flags, *keyword_flags, tags, BASE_SOURCE);
                }
                SkillModMapping::Flag { name, global_effect: None, tags } => {
                    if let Some(id) = name.strip_prefix("Condition:").and_then(|var| parser.cond_id(var)) {
                        ctx.set_condition(id, true);
                    }
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, tags, BASE_SOURCE);
                }
                _ => {}
            }
        }
    }
}

fn leading_group(hired: &MercenaryGroups) -> Option<usize> {
    let fights = |group: &SocketGroup| group.mercenary && group.enabled;
    hired.chosen.filter(|index| hired.groups.get(*index).is_some_and(fights)).or_else(|| hired.groups.iter().position(fights))
}

pub(crate) fn hire(summoning: &Summoning<'_>, kind: String) -> Option<MinionSummon> {
    let hired = summoning.build.mercenary_groups.as_ref()?;
    let level = mercenary_level(summoning.build);
    let group = hired.groups.get(leading_group(hired)?)?;
    let effect = |gem: &Gem| summoning.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    let (supports, skills): (Vec<&Gem>, Vec<&Gem>) =
        group.gems.iter().filter(|gem| gem.enabled && effect(gem).is_some()).partition(|gem| effect(gem).is_some_and(|eff| eff.support));
    let gem = skills.get((group.main_active_skill.max(1) as usize).min(skills.len()).checked_sub(1)?)?;
    let own = effect(gem)?;
    let level_of_skill = if own.levels.len() > 1 { highest_level_at(own, level) } else { 1 };
    let gem = Gem { skill_id: own.id.clone(), level: level_of_skill, corrupt_level: 0, quality: 0, ..(*gem).clone() };
    Some(MinionSummon {
        kind,
        level,
        monster: false,
        skill_index: 0,
        supports: supports.into_iter().cloned().collect(),
        damage_effectiveness: 1.0,
        summoner: summoning.eff.id.clone(),
        gear: summoning.gear(),
        attributes: [0.0; 3],
        life_adds_toughness: false,
        socketed: Some(SocketedSkills { skills: vec![gem], distinct: 0 }),
    })
}

pub(crate) fn fighting_build(build: &Build, skills: &SkillDatabase, level: u32) -> Option<Build> {
    let hired = build.mercenary_groups.as_ref()?;
    let mut own = build.clone();
    own.level = level;
    own.items.clear();
    own.item_sets.clear();
    own.config_sets.clear();
    own.mercenary_groups = None;
    let mut groups = hired.groups.clone();
    for group in &mut groups {
        group.enabled &= group.mercenary;
        for gem in &mut group.gems {
            let Some(eff) = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec) else { continue };
            gem.skill_id = eff.id.clone();
            gem.quality = 0;
            if !eff.support {
                gem.level = if eff.levels.len() > 1 { highest_level_at(eff, level) } else { 1 };
            }
        }
    }
    own.main_socket_group = leading_group(hired)? as u32 + 1;
    let mut set = own.active_skill_set_ref()?.clone();
    set.groups = groups;
    own.active_skill_set = set.id;
    own.skill_sets = vec![set];
    Some(own)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn use_skills(
    build: &Build,
    own: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    hands: &Hands,
    enemy_is_boss: bool,
    curses: &[String],
    ctx: &mut EvalContext,
    mod_db: &mut ModDb,
) -> (Vec<CondId>, Vec<ExposureSource>) {
    let own = &usable_skills(build, own, skills, curses);
    // The mercenary's version converts to lightning, the element whose resistance it then lowers.
    if let Some(id) = parser.cond_id("WaveOfConvictionLightningExposureActive") {
        ctx.set_condition(id, true);
    }
    let before = ctx.clone();
    let held = [hands.clone(), hands.clone(), hands.clone()];
    let used = crate::skill_eval::apply_global_auras_and_buffs(own, skills, parser, ctx, enemy_is_boss, false, &[], &held, &[], None, mod_db);
    let gained = |id: &CondId| ctx.condition(*id) && !before.condition(*id);
    (parser.enemy_conds().into_iter().chain(affecting_auras(own, skills, parser)).filter(gained).collect(), used.exposures)
}

/// An aura affects an ally once, the player's own first; PoB gives an ally's warcries and guard skills to no one.
fn usable_skills(build: &Build, own: &Build, skills: &SkillDatabase, curses: &[String]) -> Build {
    let effect = |gem: &Gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec).filter(|eff| eff.is_aura());
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let used: Vec<&str> = groups
        .iter()
        .filter(|group| group.enabled && !group.mercenary && slot_in_use(build, group))
        .flat_map(|group| &group.gems)
        .filter(|gem| gem.enabled)
        .filter_map(|gem| effect(gem).map(|eff| eff.name.as_str()))
        .collect();
    let mut own = own.clone();
    for gem in own.skill_sets.iter_mut().flat_map(|set| &mut set.groups).flat_map(|group| &mut group.gems) {
        let of_no_use = skills.effects.get(&gem.skill_id).is_some_and(|eff| eff.has_skill_type("Warcry") || GUARD_SKILLS.contains(&eff.rule_id()) || (eff.is_curse() || eff.is_mark()) && !curses.contains(&eff.id));
        if of_no_use || effect(gem).is_some_and(|eff| used.contains(&eff.name.as_str())) {
            gem.enabled = false;
        }
    }
    own
}

fn affecting_auras(own: &Build, skills: &SkillDatabase, parser: &ModParser) -> Vec<CondId> {
    let groups = own.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let gems = groups.iter().filter(|group| group.enabled).flat_map(|group| &group.gems).filter(|gem| gem.enabled);
    let auras = gems.filter_map(|gem| skills.effects.get(&gem.skill_id)).filter(|eff| eff.is_aura());
    let names = auras.map(|eff| format!("AffectedBy{}", eff.name.replace(' ', "")));
    names.chain(std::iter::once("AffectedByAura".to_string())).filter_map(|name| parser.cond_id(&name)).collect()
}

pub fn uncalculated_mercenary(build: &Build, skills: &SkillDatabase) -> Option<&'static str> {
    if !build.mercenary_fights() {
        return None;
    }
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let used = |mercenary: bool, wanted: &dyn Fn(&SocketGroup, &GrantedEffectDef) -> bool| {
        groups.iter().filter(|group| group.enabled && group.mercenary == mercenary && slot_in_use(build, group)).any(|group| {
            group.gems.iter().filter(|gem| gem.enabled).any(|gem| {
                skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec).is_some_and(|eff| wanted(group, eff))
            })
        })
    };
    if used(true, &|group, eff| group.include_in_full_dps && !eff.support && eff.is_minion()) {
        return Some("Full DPS counts minions of the mercenary, which are not calculated natively");
    }
    if config_checked(build, "linkedToMinion") && used(false, &|_, eff| eff.has_skill_type("Link")) {
        return Some("a Link skill on the mercenary is not calculated natively");
    }
    let shares_buff = |_: &SocketGroup, eff: &GrantedEffectDef| eff.rule_id() == "SigilOfPower";
    if used(true, &shares_buff) && used(false, &shares_buff) {
        return Some("the same buff from the player and the mercenary is not calculated natively");
    }
    None
}

pub(crate) fn is_called(build: &Build) -> bool {
    called_by(build).is_some()
}

fn calling_gem(build: &Build) -> Option<&Gem> {
    build.mercenary_groups.as_ref()?;
    called_by(build)
}

fn called_by(build: &Build) -> Option<&Gem> {
    let groups = build.active_skill_set_ref()?.groups.iter().filter(|group| group.enabled && slot_in_use(build, group));
    groups.flat_map(|group| &group.gems).find(|gem| gem.enabled && gem.skill_id == "CallMercenary")
}

pub(crate) fn curses<'a>(build: &Build, skills: &'a SkillDatabase) -> Vec<(&'a str, &'a str, bool, usize)> {
    let hired = calling_gem(build).and(build.mercenary_groups.as_ref());
    let groups = hired.iter().flat_map(|hired| &hired.groups).filter(|group| group.mercenary && group.enabled);
    let gems = groups.flat_map(|group| group.gems.iter().enumerate()).filter(|(_, gem)| gem.enabled);
    gems.filter_map(|(place, gem)| {
        let eff = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
        (!eff.support && (eff.is_curse() || eff.is_mark())).then_some((eff.id.as_str(), eff.name.as_str(), eff.is_mark(), place))
    })
    .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn share_with_player(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    data: (Option<&ItemBaseIndex>, Option<&PassiveTree>),
    enemy_is_boss: bool,
    enemy_level: u32,
    curses: &[String],
    ctx: &mut EvalContext,
    mod_db: &mut ModDb,
) -> Option<Vec<ExposureSource>> {
    let gem = calling_gem(build)?;
    let eff = skills.effects.get("CallMercenary")?;
    let nothing = (FxHashMap::default(), FxHashMap::default());
    let summoning = Summoning { build, skills, gem, eff, level_requirement: 1, gem_level: 1, enemy_level, stats: &nothing.0, data: &nothing.1 };
    let summon = summoning.summon(Vec::new(), Vec::new())?;
    let own = fighting_build(build, skills, summon.level)?;
    let worn = outfit(build, skills, parser, data, &summon, ctx, enemy_level)?;
    let (mut own_db, mut own_ctx) = (worn.mod_db, worn.ctx);
    for stat in [parser.stats.buff_effect_on_self, parser.stats.aura_effect_on_self] {
        let inc = mod_db.overlay(&[]).sum(ModType::Inc, stat, ctx, &mut NoopBreakdown);
        own_db.add(Modifier::new(stat, ModType::Inc, inc).with_source(BASE_SOURCE).on_minion());
    }
    let (conds, exposures) = use_skills(build, &own, skills, parser, worn.hands.as_ref()?, enemy_is_boss, curses, &mut own_ctx, &mut own_db);
    for id in conds {
        ctx.set_condition(id, true);
    }
    if let Some(stat) = parser.named_multiplier("CurseOnEnemy") {
        ctx.set_stat_value(stat, ctx.stat_value(stat) + curses.len() as f64);
    }
    if let Some(id) = parser.cond_id("HaveMercenary") {
        ctx.set_condition(id, true);
    }
    let auras: Vec<Modifier> = own_db.minion_mods().iter().filter(|m| m.reaches_allies()).filter_map(|m| m.settle(&own_ctx)).collect();
    let on_enemy = parser.stats.enemy_side();
    let debuffs = own_db.into_modifiers().into_iter().filter(|m| on_enemy.contains(&m.stat) && BUFF_SOURCES.contains(&m.source_id));
    let on_minions: Vec<Modifier> = auras.iter().cloned().map(Modifier::on_minion).collect();
    mod_db.extend(auras.into_iter().chain(on_minions).chain(debuffs));
    Some(exposures)
}
