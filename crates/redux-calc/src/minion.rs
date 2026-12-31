use redux_core::{Build, Game, Gem, ItemSet, PassiveTree, SocketGroup};
use redux_data::{HIDDEN_MINION, GrantedEffectDef, ItemBaseIndex, MinionDef, SkillDatabase, SkillModMapping, SkillModTag};
use redux_mods::store::{BUFF_SOURCES, SKILL_SOURCES};
use redux_mods::{BreakdownSink, CondId, EvalContext, KeywordFlags, ModDb, ModTag, ModFlags, ModParser, ModType, Modifier, NoopBreakdown, StatId, WellKnownStats};
use rustc_hash::FxHashMap;

use crate::env::{CalcedBase, SlotDefence};
use crate::gear_state::{squire_can_hold, Hands};
use crate::gem_level::{highest_level_at, GemRanker};
use crate::link_trigger::LinkTrigger;
use crate::mercenary;
use crate::skill_eval::{config_checked, config_number, push_skill_mod, resolve_main_active_skill, weapon_class_flags, LocalWeaponStats, ReservationSummary};
use crate::skill_scope::scale_buff_value;
use crate::{CalcOutput, SkillInput};

const LIFE_TO_TOUGHNESS: &str = "combined_life_+%_instead_applies_%_to_monster_difficulty_tankiness_+%";
pub(crate) const BASE_SOURCE: u32 = 800_000;
const GUARDIAN_SOURCE: u32 = 720_000;
const ITEM_SOURCES: std::ops::Range<u32> = 100_000..150_000;
const FROM_SUMMONER_SKILL: u32 = 100_000;
const KEYSTONE_SOURCES: std::ops::Range<u32> = 205_000..271_000;
pub(crate) const SHRINE_SOURCE: u32 = 730_000;
const SHRINE_SOURCES: std::ops::Range<u32> = SHRINE_SOURCE..SHRINE_SOURCE + 100;

const CONFIG_CONDITIONS: [(&str, &str); 10] = [
    ("minionsConditionFullLife", "FullLife"),
    ("minionsConditionLowLife", "LowLife"),
    ("minionsConditionFullEnergyShield", "FullEnergyShield"),
    ("minionsConditionLeechingEnergyShield", "Leeching"),
    ("minionBuffOnslaught", "Onslaught"),
    ("minionbuffUnholyMight", "UnholyMight"),
    ("minionbuffChaoticMight", "ChaoticMight"),
    ("conditionOnConsecratedGround", "OnConsecratedGround"),
    ("minionConditionOnProfaneGround", "OnProfaneGround"),
    ("minionConditionOnBrineGround", "OnBrineGround"),
];

const CONFIG_MODS: [(&str, &str, &str, f64); 5] = [
    ("feedingFrenzyFeedingFrenzyActive", "Damage", "MORE", 10.0),
    ("feedingFrenzyFeedingFrenzyActive", "Speed", "INC", 10.0),
    ("feedingFrenzyFeedingFrenzyActive", "MovementSpeed", "INC", 10.0),
    ("minionConditionOnBrineGround", "PhysicalDamageGainAsCold", "BASE", 10.0),
    ("minionConditionOnBrineGround", "PhysicalDamageGainAsLightning", "BASE", 10.0),
];

#[derive(Clone, Debug)]
pub struct MinionSummon {
    pub kind: String,
    pub level: u32,
    pub monster: bool,
    pub skill_index: usize,
    pub supports: Vec<Gem>,
    pub damage_effectiveness: f64,
    pub summoner: String,
    pub gear: Option<ItemSet>,
    pub attributes: [f64; 3],
    pub life_adds_toughness: bool,
    pub socketed: Option<SocketedSkills>,
}

#[derive(Clone, Debug, Default)]
pub struct SocketedSkills {
    pub skills: Vec<Gem>,
    pub distinct: u32,
}

#[derive(Default)]
pub struct MinionLink<'a> {
    pub summoner: Option<&'a GrantedEffectDef>,
    pub summon: Option<MinionSummon>,
    pub socketed: bool,
}

#[derive(Clone, Debug)]
pub struct MinionBase {
    pub base: CalcedBase,
    pub enemy_conds: Vec<CondId>,
    pub shared_counts: Vec<StatId>,
    pub guardian: bool,
    pub hostile: bool,
    pub spectre: Option<u32>,
    pub companion: bool,
    pub hidden: Option<CondId>,
    pub life_adds_toughness: bool,
    pub claw_crit: [(StatId, StatId, ModType); 2],
    pub mercenary: bool,
}

pub(crate) struct Summoning<'a> {
    pub build: &'a Build,
    pub skills: &'a SkillDatabase,
    pub gem: &'a Gem,
    pub eff: &'a GrantedEffectDef,
    pub level_requirement: u32,
    pub gem_level: u32,
    pub enemy_level: u32,
    pub stats: &'a FxHashMap<String, f64>,
    pub data: &'a FxHashMap<&'a str, f64>,
}

pub(crate) fn socketed_skills(
    ranker: &GemRanker<'_>,
    source: &Gem,
    summoner: &GrantedEffectDef,
    ctx: &EvalContext,
    mod_db: &ModDb,
) -> Option<SocketedSkills> {
    let (game, skills) = (ranker.build.game, ranker.skills);
    let support = skills.effects.get(summoner.minion_skill_support.as_ref()?)?;
    let accepts = |eff: &GrantedEffectDef| {
        support.accepts_socketed(eff) && (!summoner.minion_hollow_palm || eff.weapon_types.iter().any(|ty| ty == "Quarterstaff"))
    };
    let mut found = SocketedSkills::default();
    for gem in ranker.group.gems.iter().filter(|gem| gem.enabled && !std::ptr::eq(*gem, source)) {
        let Some(own) = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec) else {
            continue;
        };
        if own.support || !accepts(own) {
            continue;
        }
        if !found.skills.iter().any(|known| known.skill_id == own.id) {
            found.distinct += 1;
        }
        let paired = skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).filter(|eff| eff.id != own.id);
        for eff in std::iter::once(own).chain(paired.filter(|eff| !eff.support && game == Game::Poe2 && accepts(eff))) {
            let rank = ranker.rank(gem, eff, ctx, mod_db);
            found.skills.push(Gem {
                skill_id: eff.id.clone(),
                level: rank.level,
                corrupt_level: 0,
                quality: rank.quality.percent,
                enable_global: [true, true],
                ..gem.clone()
            });
        }
    }
    Some(found)
}

pub(crate) fn summons_minion(build: &Build, eff: &GrantedEffectDef) -> bool {
    chosen_monsters(build, eff).map_or(!eff.minion_list.is_empty(), |kinds| !kinds.is_empty())
}

pub(crate) fn chosen_monsters<'a>(build: &'a Build, eff: &GrantedEffectDef) -> Option<&'a Vec<String>> {
    match build.game {
        Game::Poe1 => (eff.minion_list.is_empty() && eff.id.starts_with("RaiseSpectre")).then_some(&build.spectres),
        Game::Poe2 if eff.name.starts_with("Spectre") => Some(&build.spectres),
        Game::Poe2 if eff.name.starts_with("Companion") => Some(&build.beasts),
        Game::Poe2 => None,
    }
}

pub(crate) fn raised_spectre<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    gem: &Gem,
    eff: &GrantedEffectDef,
) -> Option<&'a MinionDef> {
    let raises = match build.game {
        Game::Poe1 => eff.id.starts_with("RaiseSpectre"),
        Game::Poe2 => eff.name.starts_with("Spectre"),
    };
    if !raises {
        return None;
    }
    let chosen = build.spectres.iter().find(|kind| Some(kind.as_str()) == gem.skill_minion.as_deref());
    skills.minions.get(chosen.or(build.spectres.first())?)
}

pub(crate) fn add_chaotic_might(parser: &ModParser, mod_db: &mut ModDb) {
    let active = [SkillModTag::Condition { var: "ChaoticMight".into(), neg: false }];
    push_skill_mod(parser, mod_db, "PhysicalDamageGainAsChaos", "BASE", 30.0, 0, 0, &active, BASE_SOURCE + 2);
}

impl Summoning<'_> {
    pub fn summon(&self, supports: Vec<Gem>, added: Vec<(String, u32)>) -> Option<MinionSummon> {
        let monsters = chosen_monsters(self.build, self.eff);
        let own = monsters.unwrap_or(&self.eff.minion_list);
        let kinds: Vec<&String> = own.iter().chain(added.iter().map(|(kind, _)| kind)).collect();
        let kind = kinds
            .iter()
            .find(|kind| Some(kind.as_str()) == self.gem.skill_minion.as_deref())
            .or(kinds.first())?
            .to_string();
        let def = self.skills.minions.get(&kind)?;
        if def.mercenary {
            return mercenary::hire(self, kind);
        }
        let level = if let Some(&offset) = self.data.get("minionPlayerLevelOffset") {
            (f64::from(self.build.level) + offset).max(1.0) as u32
        } else if self.data.contains_key("minionLevelIsEnemyLevel") {
            self.enemy_level
        } else if let Some(&cap) = self.stats.get("minion_actor_level_is_user_level_up_to_maximum") {
            self.build.level.min(cap as u32)
        } else if let Some(&(_, level)) = added.iter().find(|(added, _)| *added == kind && !own.contains(added)) {
            level
        } else if self.build.game == Game::Poe2 {
            let by_gem = if self.gem_level <= 40 { 2 * self.gem_level } else { 1 };
            self.data.get("minionLevel").map_or(by_gem, |&level| level as u32)
        } else {
            self.data.get("minionLevel").map_or(self.level_requirement, |&level| level as u32)
        };
        Some(MinionSummon {
            kind,
            level: level.clamp(1, 100),
            monster: monsters.is_some(),
            skill_index: self.gem.skill_minion_skill.unwrap_or(1).max(1) as usize - 1,
            supports,
            damage_effectiveness: 1.0 + self.data.get("minionDamageEffectiveness").copied().unwrap_or(0.0) / 100.0,
            summoner: self.eff.id.clone(),
            gear: self.gear(),
            attributes: self.attributes(),
            life_adds_toughness: self.stats.contains_key(LIFE_TO_TOUGHNESS),
            socketed: None,
        })
    }

    fn attributes(&self) -> [f64; 3] {
        let Some(per_gem) = self.data.get("squireAttributesPerGem") else {
            return [0.0; 3];
        };
        let base = self.data.get("squireAttributes").copied().unwrap_or(0.0);
        let usable = self.skills.effects.get("SquireCompanionSupport");
        let gems = self.build.main_group_ref().map_or(&[][..], |group| &group.gems);
        let mut counts = [0.0; 3];
        for gem in gems.iter().skip(1).filter(|gem| gem.enabled) {
            let effect = self.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
            let Some(effect) = effect.filter(|eff| eff.support || usable.is_some_and(|sup| sup.can_support(self.build.game, eff))) else {
                continue;
            };
            if let Some(info) = self.skills.gem_for_effect(&gem.gem_id, &effect.id) {
                crate::env::count_gem_attributes(&mut counts, info.attributes);
            }
        }
        counts.map(|count| base + count * per_gem)
    }

    pub(crate) fn gear(&self) -> Option<ItemSet> {
        let worn = self.build.active_item_set_ref();
        let slots: Vec<&str> = if self.data.contains_key("minionUseBowAndQuiver") {
            vec!["Weapon 1", "Weapon 2"]
        } else if self.data.contains_key("minionUseMainHandWeapon") {
            vec!["Weapon 1"]
        } else {
            self.eff.minion_uses.iter().map(String::as_str).collect()
        };
        let set = if self.eff.minion_has_item_set {
            let chosen = self.build.item_sets.iter().find(|set| Some(set.id) == self.gem.skill_minion_item_set);
            chosen.or(self.build.item_sets.first())?
        } else {
            worn?
        };
        let second = if self.eff.minion_has_item_set { set.weapon_set == 2 } else { self.build.active_weapon_set() == 2 };
        let item_in = |slot: &str| {
            let swapped = format!("{slot} Swap");
            set.slots.get(if second && slot.starts_with("Weapon") { swapped.as_str() } else { slot }).copied()
        };
        let mut slots: FxHashMap<String, u32> =
            slots.into_iter().filter_map(|slot| Some((slot.to_string(), item_in(slot)?))).collect();
        if self.eff.id == "CallMercenary" {
            let jewels = set.slots.iter().filter_map(|(slot, id)| {
                let (parent, socket) = slot.split_once(" Abyssal Socket ")?;
                let held = parent.strip_suffix(" Swap").unwrap_or(parent);
                let worn = !held.starts_with("Weapon") || second == parent.ends_with("Swap");
                worn.then(|| (format!("{held} Abyssal Socket {socket}"), *id))
            });
            slots.extend(jewels);
        }
        (!slots.is_empty()).then(|| ItemSet { id: 1, weapon_set: 1, slots, ..Default::default() })
    }
}

pub(crate) fn guardian_item_set(build: &Build) -> Option<&ItemSet> {
    let gem = guardian_gem(build)?;
    let chosen = build.item_sets.iter().find(|set| Some(set.id) == gem.skill_minion_item_set);
    chosen.or(build.item_sets.first())
}

fn guardian_gem(build: &Build) -> Option<&Gem> {
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let in_use = |(index, group): &(usize, &SocketGroup)| {
        let away = group.slot.as_deref().is_some_and(|slot| crate::skill_eval::is_swapped_out(slot, build.active_weapon_set()));
        group.enabled && (!away || *index == build.main_group_index())
    };
    groups
        .iter()
        .enumerate()
        .filter(in_use)
        .flat_map(|(_, group)| &group.gems)
        .filter(|gem| gem.enabled && gem.skill_id.starts_with("AnimateGuardian") && gem.skill_id != "AnimateGuardiansWeapon")
        .find(|gem| gem.skill_minion.as_deref().is_none_or(|kind| kind == "AnimatedArmour"))
}

pub(crate) fn add_worn_curse_effect(build: &Build, skills: &SkillDatabase, parser: &ModParser, mod_db: &mut ModDb) {
    let guardian = guardian_gem(build);
    let weapon = build
        .main_group_ref()
        .and_then(|group| group.gems.iter().find(|gem| gem.enabled && gem.skill_id.trim_start_matches("Vaal").starts_with("AnimateWeapon")));
    for gem in guardian.into_iter().chain(weapon) {
        let Some(eff) = skills.effects.get(&gem.skill_id) else {
            continue;
        };
        let chosen = build.item_sets.iter().find(|set| Some(set.id) == gem.skill_minion_item_set);
        let Some(set) = chosen.or(build.item_sets.first()) else {
            continue;
        };
        for item in eff.minion_uses.iter().filter_map(|slot| build.items.get(set.slots.get(slot)?)) {
            let mods = item.all_mod_lines().flat_map(|line| parser.parse_line(line.text.trim(), GUARDIAN_SOURCE + item.id).mods);
            mod_db.extend(mods.filter(|m| m.stat == parser.stats.curse_effect));
        }
    }
}

fn wear(
    gear: &ItemSet,
    build: &Build,
    parser: &ModParser,
    bases: Option<&ItemBaseIndex>,
    tree: Option<&PassiveTree>,
) -> CalcedBase {
    let mut bare = build.clone();
    bare.specs.clear();
    bare.config_sets.clear();
    bare.skill_sets.clear();
    bare.bandit = None;
    bare.pantheon_major = None;
    bare.pantheon_minor = None;
    bare.active_item_set = gear.id;
    bare.item_sets = vec![gear.clone()];
    let mut worn = CalcedBase::compile_with_bases(&bare, tree, bases, parser, 0, (0, 0, 0), SkillInput::default());
    crate::env::apply_conditional_keystones(parser, tree, &mut worn.mod_db);
    worn
}

const INFERNAL_LEGION: &str = "InfernalLegion";

fn infernal_legion_burn(build: &Build, skills: &SkillDatabase, summon: &MinionSummon) -> Option<f64> {
    if build.game != Game::Poe1 {
        return None;
    }
    summon.supports.iter().find_map(|gem| {
        let eff = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
        let (stats, _) = skills.eval_skill_stats(build.game, eff, gem.level, gem.quality, build.level);
        stats.get("support_minion_instability_minion_base_fire_area_damage_per_minute").map(|per_minute| per_minute / 60.0)
    })
}

fn hidden_level_scaling(skills: &SkillDatabase, level: u32) -> f64 {
    const SPECTRE_BEAST_DAMAGE: f64 = 1.25;
    let at = |table: &[f64]| table.get(level as usize - 1).copied().unwrap_or(1.0);
    let ratio = at(&skills.ally_damage) / at(&skills.monster_damage) * SPECTRE_BEAST_DAMAGE;
    (ratio * 100.0).round() - 100.0
}

fn base_life(game: Game, def: &MinionDef, skills: &SkillDatabase, summon: &MinionSummon) -> f64 {
    if let Some(per_level) = def.life_per_level {
        return (per_level * f64::from(summon.level)).floor();
    }
    let table = match def.life_scaling.as_deref() {
        _ if def.hostile => &skills.monster_life[0],
        Some("AltLife1") => &skills.monster_life[1],
        Some("AltLife2") => &skills.monster_life[2],
        _ if summon.monster && game == Game::Poe1 => &skills.monster_life[0],
        _ => &skills.ally_life,
    };
    (table.get(summon.level as usize - 1).copied().unwrap_or(0.0) * def.life).floor()
}

fn natural_energy_shield(game: Game, def: &MinionDef, skills: &SkillDatabase, summon: &MinionSummon) -> f64 {
    const ENERGY_SHIELD_PER_LIFE: f64 = 0.4;
    if game == Game::Poe2 {
        return 0.0;
    }
    let table = if summon.monster || def.hostile { &skills.monster_life[0] } else { &skills.ally_life };
    let life = (table.get(summon.level as usize - 1).copied().unwrap_or(0.0) * def.life).floor();
    (life * def.energy_shield * ENERGY_SHIELD_PER_LIFE).floor()
}

fn natural_weapon(game: Game, def: &MinionDef, skills: &SkillDatabase, summon: &MinionSummon) -> LocalWeaponStats {
    let table = if summon.monster || def.hostile { &skills.monster_damage } else { &skills.ally_damage };
    let whole = |value: f64| if game == Game::Poe2 { value.floor() } else { value.round() };
    let level_damage = table.get(summon.level as usize - 1).copied().unwrap_or(0.0);
    let mut damage = def.damage * if game == Game::Poe2 { level_damage.floor() } else { level_damage };
    if !def.damage_ignores_attack_speed {
        damage *= def.attack_time;
    }
    LocalWeaponStats {
        phys_min: whole(damage * (1.0 - def.damage_spread)),
        phys_max: whole(damage * (1.0 + def.damage_spread)),
        crit_chance: if game == Game::Poe2 { def.crit_chance } else { 5.0 },
        attack_rate: 1.0 / def.attack_time.max(0.05),
        mod_flags: def.weapon_type.as_deref().map_or(ModFlags::UNARMED, |class| ModFlags::WEAPON | weapon_class_flags(class)),
        ..Default::default()
    }
}

fn unarmed_weapon(class: &str) -> LocalWeaponStats {
    LocalWeaponStats {
        phys_min: 2.0,
        phys_max: match class {
            "Warrior" => 8.0,
            "Scion" | "Duelist" | "Mercenary" | "Druid" => 6.0,
            _ => 5.0,
        },
        crit_chance: 5.0,
        attack_rate: 1.65,
        mod_flags: ModFlags::UNARMED,
        ..Default::default()
    }
}

pub(crate) struct Outfit {
    pub mod_db: ModDb,
    pub ctx: EvalContext,
    pub worn: Option<CalcedBase>,
    pub hands: Option<Hands>,
}

pub(crate) fn outfit(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    (bases, tree): (Option<&ItemBaseIndex>, Option<&PassiveTree>),
    summon: &MinionSummon,
    player_ctx: &EvalContext,
    enemy_level: u32,
) -> Option<Outfit> {
    let def = skills.minions.get(&summon.kind)?;
    let summoner = skills.effects.get(&summon.summoner);
    let s = parser.stats;
    let checks_weapons = summoner.is_some_and(|eff| eff.minion_checks_weapons);
    let gear = summon.gear.clone().map(|mut gear| {
        let class = |id: &u32| build.items.get(id).and_then(|item| bases?.for_item(item)).map(|base| base.item_class.as_str());
        gear.slots.retain(|slot, id| {
            !checks_weapons || !slot.starts_with("Weapon") || class(id).is_some_and(|class| squire_can_hold(build.game, class))
        });
        gear
    });
    let gear = gear.map(|mut gear| {
        gear.slots.retain(|slot, id| !def.mercenary || build.items.get(id).is_some_and(|item| mercenary::can_equip(build, tree, slot, item)));
        gear
    });
    let hands = (checks_weapons || def.mercenary).then(|| {
        let mut wearer = build.clone();
        wearer.specs.clear();
        wearer.item_sets = gear.iter().cloned().collect();
        wearer.active_item_set = 1;
        Hands::of_set(&wearer, None, bases, 1)
    });
    let worn = gear.as_ref().map(|gear| wear(gear, build, parser, bases, tree));
    let mut ctx = worn.as_ref().map(|worn| worn.ctx.clone()).unwrap_or_default();
    crate::env::set_repeat_condition(build, parser, &mut ctx);
    if let Some(kind) = parser.cond_id(&format!("MinionType:{}", summon.kind)) {
        ctx.set_condition(kind, true);
    }
    if let Some(hidden) = parser.cond_id(HIDDEN_MINION).filter(|_| def.hidden) {
        ctx.set_condition(hidden, true);
    }
    if def.mercenary {
        for stance in [parser.conds.blood_stance, parser.conds.sand_stance] {
            ctx.set_condition(stance, false);
        }
    }
    if summon.supports.iter().any(|gem| gem.skill_id == "SupportKurgalsLeashPlayer") {
        ctx.set_condition(parser.conds.unholy_might, true);
    }
    ctx.set_condition(parser.conds.banner_planted, player_ctx.condition(parser.conds.banner_planted));
    let enemy_conds = parser.enemy_conds();
    for &id in &enemy_conds {
        ctx.set_condition(id, player_ctx.condition(id));
    }
    ctx.set_stat_value(s.enemy_distance, player_ctx.stat_value(s.enemy_distance));

    for (option, condition) in CONFIG_CONDITIONS {
        if let Some(id) = parser.cond_id(condition).filter(|_| config_checked(build, option)) {
            ctx.set_condition(id, true);
        }
    }

    let mut mod_db = ModDb::default();
    if let Some(worn) = &worn {
        let mut shared_debuffs = if summon.summoner.starts_with("AnimateGuardian") { s.enemy_side().to_vec() } else { Vec::new() };
        shared_debuffs.retain(|stat| ![s.enemy_fire_exposure, s.enemy_cold_exposure, s.enemy_lightning_exposure].contains(stat));
        let own_mods = worn.mod_db.clone().into_modifiers().into_iter().filter(|m| {
            [ITEM_SOURCES, KEYSTONE_SOURCES, SHRINE_SOURCES].iter().any(|own| own.contains(&m.source_id)) && m.stat.minion_stat().is_none() && !shared_debuffs.contains(&m.stat)
        });
        mod_db.extend(own_mods);
    }
    for (option, name, ty, value) in CONFIG_MODS {
        if config_checked(build, option) && !(def.mercenary && option.starts_with("feedingFrenzy")) {
            push_skill_mod(parser, &mut mod_db, name, ty, value, 0, 0, &[], BASE_SOURCE + 1);
        }
    }
    if def.mercenary {
        let accuracy = def.accuracy_per_level * f64::from(summon.level);
        mod_db.add(Modifier::new(s.accuracy, ModType::Base, accuracy).with_source(BASE_SOURCE));
        mercenary::add_own_mods(parser, build, skills, def, enemy_level, &mut ctx, &mut mod_db);
    } else {
        mod_db.add(Modifier::new(s.cannot_be_evaded, ModType::Flag, 1.0).with_source(BASE_SOURCE));
    }
    if let Some(id) = parser.cond_id("OnConsecratedGround") {
        let regen = Modifier::new(s.life_regen_pct, ModType::Base, 5.0).with_source(BASE_SOURCE);
        mod_db.add(regen.with_tag(ModTag::Condition { id, neg: false }));
    }
    add_chaotic_might(parser, &mut mod_db);
    if build.game == Game::Poe2 && summon.monster {
        let scaling = hidden_level_scaling(skills, summon.level);
        push_skill_mod(parser, &mut mod_db, "Damage", "MORE", scaling, 0, 0, &[], BASE_SOURCE);
    }
    if build.game == Game::Poe2 {
        let converted = def.energy_shield * 100.0;
        push_skill_mod(parser, &mut mod_db, "LifeConvertToEnergyShield", "BASE", converted, 0, 0, &[], BASE_SOURCE);
    }
    for m in &def.mods {
        if let SkillModMapping::Mod { name, value: Some(value), .. } = m {
            if let Some(id) = name.strip_prefix("Condition:").and_then(|var| parser.cond_id(var)) {
                ctx.set_condition(id, *value != 0.0);
                continue;
            }
        }
        if let SkillModMapping::Mod { name, ty, value: Some(value), flags, keyword_flags, tags, .. } = m {
            push_skill_mod(parser, &mut mod_db, name, ty, *value, *flags, *keyword_flags, tags, BASE_SOURCE);
        }
    }

    Some(Outfit { mod_db, ctx, worn, hands })
}

pub(crate) fn minion_base(
    player: &mut CalcedBase,
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    (bases, tree): (Option<&ItemBaseIndex>, Option<&PassiveTree>),
    summon: &MinionSummon,
) -> Option<MinionBase> {
    let def = skills.minions.get(&summon.kind)?;
    let burn = infernal_legion_burn(build, skills, summon);
    let extra = burn.map(|_| INFERNAL_LEGION);
    let socketed = summon.socketed.as_ref().map_or(&[][..], |own| &own.skills);
    let known: Vec<&str> = def.skills.iter().map(String::as_str).chain(extra).filter(|id| skills.effects.contains_key(*id)).collect();
    let fallback = if build.game == Game::Poe2 { "MeleeAtAnimationSpeed" } else { "Melee" };
    let skill_index = summon.skill_index.min((socketed.len() + known.len()).saturating_sub(1));
    let own_gem = socketed.get(skill_index);
    let natural = skill_index.checked_sub(socketed.len()).and_then(|index| known.get(index)).copied();
    let skill_id = own_gem.map(|gem| gem.skill_id.as_str()).or(natural).unwrap_or(fallback);
    let idle = !def.mercenary && summon.socketed.is_some() && own_gem.is_none() && natural.is_none();
    let eff = skills.effects.get(skill_id)?;
    let summoner = skills.effects.get(&summon.summoner);
    let skill_level = if eff.levels.len() > 1 { highest_level_at(eff, summon.level) } else { 1 };

    let mut own = build.clone();
    own.level = summon.level;
    own.items.clear();
    own.item_sets.clear();
    own.main_socket_group = 1;
    let gem = own_gem.cloned().unwrap_or_else(|| Gem {
        skill_id: skill_id.to_string(),
        level: skill_level,
        count: 1,
        enabled: true,
        enable_global: [true, true],
        ..Default::default()
    });
    let group = SocketGroup {
        enabled: true,
        main_active_skill: 1,
        gems: std::iter::once(gem).chain(summon.supports.iter().cloned()).collect(),
        ..Default::default()
    };
    let mut set = own.active_skill_set_ref()?.clone();
    set.groups = vec![group];
    own.active_skill_set = set.id;
    own.skill_sets = vec![set];

    let s = parser.stats;
    let Outfit { mut mod_db, mut ctx, worn, hands } = outfit(build, skills, parser, (bases, tree), summon, &player.ctx, player.combat.enemy_level)?;
    if def.mercenary {
        own = mercenary::fighting_build(build, skills, summon.level)?;
        mercenary::use_skills(build, &own, skills, parser, hands.as_ref()?, player.enemy.is_boss, &[], &mut ctx, &mut mod_db);
        let on_enemy = parser.stats.enemy_side();
        let kept = std::mem::take(&mut mod_db).into_modifiers().into_iter().filter(|m| !on_enemy.contains(&m.stat) || !BUFF_SOURCES.contains(&m.source_id));
        mod_db.extend(kept.collect::<Vec<_>>());
    }
    let enemy_conds = parser.enemy_conds();
    let mut combat = player.combat;
    combat.use_power_charges = config_checked(build, "minionsUsePowerCharges");
    combat.use_frenzy_charges = config_checked(build, "minionsUseFrenzyCharges");
    combat.use_endurance_charges = config_checked(build, "minionsUseEnduranceCharges");
    combat.override_power_charges = config_number(build, "minionsOverridePowerCharges");
    combat.override_frenzy_charges = config_number(build, "minionsOverrideFrenzyCharges");
    combat.override_endurance_charges = config_number(build, "minionsOverrideEnduranceCharges");
    combat.use_rage = false;
    combat.rage_stacks = 0.0;
    combat.tailwind_stacks = 0.0;
    combat.resonance_count = 0.0;
    combat.inspiration_charges = None;
    combat.self_chill = None;
    combat.dual_wielding = worn.as_ref().is_some_and(|worn| worn.combat.dual_wielding);
    combat.override_fortification = None;

    if let Some(id) = parser.cond_id("HollowPalm").filter(|_| summoner.is_some_and(|eff| eff.minion_hollow_palm)) {
        ctx.set_condition(id, true);
    }
    let unarmed = summoner.and_then(|eff| eff.minion_unarmed_class.as_deref()).map(unarmed_weapon);
    if let Some(distinct) = summon.socketed.as_ref().map(|own| own.distinct) {
        if let Some(stat) = parser.named_multiplier("SocketedMinionSkills") {
            ctx.set_stat_value(stat, f64::from(distinct));
        }
    }
    let mut link = MinionLink { summoner, summon: None, socketed: own_gem.is_some() };
    let mut weapon = worn.as_ref().and_then(|worn| worn.main_weapon).or(unarmed).unwrap_or_else(|| natural_weapon(build.game, def, skills, summon));
    if !summon.monster && !def.mercenary && player.mod_db.overlay(&[]).flag(parser.extra_stat("NonSpectreMinionsUseParentMainHandAttackTime"), &player.ctx) {
        weapon.attack_rate = player.main_weapon.map(|own| own.attack_rate).filter(|&rate| rate > 0.0).unwrap_or(weapon.attack_rate);
    }
    let mut skill = resolve_main_active_skill(
        &own,
        skills,
        parser,
        player.rules,
        Some(weapon),
        worn.as_ref().and_then(|worn| worn.off_weapon.as_ref()).map(|(weapon, class)| (*weapon, class.as_str())),
        0.0,
        &[],
        hands.as_ref(),
        &mut ctx,
        &mut combat,
        &mut mod_db,
        &mut link,
    )?;
    if let Some(burn) = burn.filter(|_| skill_id == INFERNAL_LEGION) {
        skill.base_fire_dot = burn;
        skill.dot_is_area = true;
    }
    if build.game == Game::Poe2 {
        if skill.is_attack && !summon.monster && unarmed.is_none() && !summoner.is_some_and(|eff| eff.name.contains("Companion")) {
            skill.damage_effectiveness *= def.damage;
        }
    } else if skill.damage_effectiveness == 1.0 {
        skill.damage_effectiveness = summon.damage_effectiveness;
    }
    skill.unusable |= idle;
    let summoner_db = player.mod_db.overlay(&[]);
    if def.umbral_well_buff.is_some()
        && summoner_db.flag(parser.stats.umbral_well, &player.ctx)
        && summoner_db.sum(ModType::Base, parser.stats.umbral_well_buff, &player.ctx, &mut NoopBreakdown) > 0.0
    {
        mod_db.add(Modifier::new(parser.stats.deal_no_damage, ModType::Flag, 1.0).with_source(350_000));
    }
    skill.is_minion = false;
    skill.flags |= ModFlags::MINION;
    skill.keyword_flags |= KeywordFlags::MINION;
    ctx.flags = skill.flags;
    ctx.keyword_flags = skill.keyword_flags;

    let mut rules = player.rules;
    rules.life_base = base_life(build.game, def, skills, summon);
    rules.life_per_level = 0.0;
    rules.base_evasion = 0.0;
    if def.mercenary {
        rules.mana_base = 200.0;
        rules.mana_per_level = def.mana_per_level;
        rules.acc_per_level = 0.0;
    }
    if build.game == Game::Poe1 {
        rules.base_crit_multiplier_pct = 130.0;
        rules.crit_ailment_dot_multi = 0.3;
    }
    let companion = skills.effects.get(&summon.summoner).is_some_and(|eff| eff.has_skill_type("Companion"));
    let resists = if companion && summon.monster { def.companion_resists } else { def.resists };
    for (stat, resist) in [s.fire_resist, s.cold_resist, s.lightning_resist, s.chaos_resist].into_iter().zip(resists) {
        mod_db.add(Modifier::new(stat, ModType::Base, resist).with_source(BASE_SOURCE));
    }
    let at_level = |table: &[f64]| table.get(summon.level as usize - 1).copied().unwrap_or(0.0);
    let natural_def = SlotDefence {
        armour: (at_level(&skills.monster_armour) * def.armour).round(),
        evasion: (at_level(&skills.monster_evasion) * def.evasion).round(),
        energy_shield: natural_energy_shield(build.game, def, skills, summon),
    };
    let player_db = std::mem::take(&mut player.mod_db);
    for chance in parser.stats.exposure_chances {
        if player_db.overlay(&[]).sum(ModType::Base, chance, &player.ctx, &mut NoopBreakdown) > 0.0 {
            mod_db.add(Modifier::new(chance, ModType::Base, 100.0).with_source(BASE_SOURCE));
        }
    }
    let none = SlotDefence::default();
    let slot = |pick: fn(&CalcedBase) -> SlotDefence| worn.as_ref().map_or(none, pick);
    let base = CalcedBase {
        rules,
        level: summon.level,
        base_str: summon.attributes[0],
        base_dex: summon.attributes[1],
        base_int: summon.attributes[2],
        body_def: slot(|worn| worn.body_def),
        helmet_def: slot(|worn| worn.helmet_def),
        gloves_def: slot(|worn| worn.gloves_def),
        boots_def: slot(|worn| worn.boots_def),
        shield_def: slot(|worn| worn.shield_def),
        other_def: natural_def,
        gear_spirit: 0.0,
        gear_ward: 0.0,
        gear_block: worn.as_ref().map_or(0.0, |worn| worn.gear_block),
        shield_ward: 0.0,
        movement_penalty: worn.as_ref().map_or(0.0, |worn| worn.movement_penalty),
        ignores_movement_penalty: None,
        resist_penalty: 0.0,
        chaos_resist_penalty: 0.0,
        onslaught_scale: 1.0,
        combat,
        reservation: ReservationSummary {
            has_pride: player.reservation.has_pride,
            exposures: player.reservation.exposures.clone(),
            config_exposure_effect: player.reservation.config_exposure_effect,
            can_expose: player.reservation.can_expose,
            enemy_chill: player.reservation.enemy_chill,
            ..Default::default()
        },
        mod_db,
        ctx,
        skill,
        minion: None,
        recovery_flasks: Vec::new(),
        ..player.clone()
    };
    player.mod_db = player_db;
    let shared_counts = parser.named_multiplier("GrandSpectrum").into_iter().collect();
    let guardian = summon.summoner.starts_with("AnimateGuardian") && summon.summoner != "AnimateGuardiansWeapon";
    let spectre = summon.summoner.starts_with("RaiseSpectre").then(|| crate::skill_eval::NOT_ON_CASTER + build.main_socket_group);
    Some(MinionBase { base, enemy_conds, shared_counts, guardian, hostile: def.hostile, spectre, companion, hidden: parser.cond_id(HIDDEN_MINION), life_adds_toughness: summon.life_adds_toughness, mercenary: def.mercenary, claw_crit: [
        (parser.extra_stat("ClawCritChanceAppliesToMinions"), parser.stats.crit_chance, ModType::Inc),
        (parser.extra_stat("ClawCritMultiplierAppliesToMinions"), parser.stats.crit_multiplier, ModType::Base),
    ] })
}

impl CalcedBase {
    fn share_worn_defences(&mut self, summoner: &CalcedBase, summoner_ctx: &EvalContext) {
        let s = self.stats;
        let store = summoner.mod_db.overlay(&[]);
        if store.flag(s.self_auras_not_allies, summoner_ctx) {
            return;
        }
        let worn = [summoner.body_def, summoner.helmet_def, summoner.gloves_def, summoner.boots_def, summoner.shield_def];
        let armour = (s.armour, s.ally_armour_from_items, s.ally_armour_from_body, worn.map(|slot| slot.armour));
        let evasion = (s.evasion, s.ally_evasion_from_items, s.ally_evasion_from_body, worn.map(|slot| slot.evasion));
        for (stat, from_items, from_body, values) in [armour, evasion] {
            let share = |stat| store.sum(ModType::Base, stat, summoner_ctx, &mut NoopBreakdown) / 100.0;
            let gained = (values.iter().sum::<f64>() * share(from_items) + values[0] * share(from_body)).floor();
            if gained > 0.0 {
                self.mod_db.add(Modifier::new(stat, ModType::Base, gained).with_source(BASE_SOURCE));
            }
        }
    }

    fn gain_from_summoner(&mut self, summoner: &CalcedBase, summoner_ctx: &EvalContext, companion: bool) {
        let s = self.stats;
        let store = self.mod_db.overlay(&[]);
        let gigantic = store.flag(s.gigantic, &self.ctx);
        let shares_crit = self.skill.is_attack && store.flag(s.attack_crit_from_summoner, &self.ctx);
        if shares_crit && summoner.main_weapon.is_some() {
            self.skill.base_crit_chance = summoner.main_weapon_crit;
        }
        let weapon_sources: Vec<u32> = self
            .mod_db
            .slice(s.gains_parent_weapon)
            .iter()
            .filter(|m| self.skill.is_attack && m.applies(&self.ctx))
            .map(|m| m.source_id.checked_sub(FROM_SUMMONER_SKILL).filter(|id| SKILL_SOURCES.contains(id)).unwrap_or(m.source_id))
            .collect();
        if gigantic {
            self.mod_db.add(Modifier::new(s.damage, ModType::More, 20.0).with_source(BASE_SOURCE));
            self.mod_db.add(Modifier::new(s.life, ModType::More, 20.0).with_source(BASE_SOURCE));
        }
        let granted = summoner.mod_db.overlay(&[]);
        let share = |stat| match summoner.game {
            Game::Poe1 => granted.sum(ModType::Base, stat, summoner_ctx, &mut NoopBreakdown) / 100.0,
            Game::Poe2 => f64::from(u8::from(granted.flag(stat, summoner_ctx))),
        };
        let strength = share(s.str_to_minions)
            + 0.5 * share(s.half_str_to_minions)
            + if companion { share(s.str_to_companions) } else { 0.0 };
        let dexterity = share(s.dex_to_minions) + if companion { share(s.dex_to_companions) } else { 0.0 };
        for (stat, share) in [(s.str_stat, strength), (s.dex_stat, dexterity)] {
            let gained = (summoner_ctx.stat_value(stat) * share).round();
            if gained != 0.0 {
                self.mod_db.add(Modifier::new(stat, ModType::Base, gained).with_source(BASE_SOURCE));
            }
        }
        self.gain_rallied_damage(summoner);
        let Some(weapon) = summoner.main_weapon.filter(|_| !weapon_sources.is_empty()) else {
            return;
        };
        let mut shares: Vec<(u32, f64)> = Vec::new();
        for m in summoner.mod_db.slice(s.parent_weapon_share) {
            if !m.applies(summoner_ctx) || !weapon_sources.contains(&m.source_id) {
                continue;
            }
            match shares.iter_mut().find(|(source, _)| *source == m.source_id) {
                Some((_, share)) => *share += m.value,
                None => shares.push((m.source_id, m.value)),
            }
        }
        self.mod_db.extend(weapon_damage(&s, weapon).map(|(stat, damage)| {
            let gained = shares.iter().map(|(_, share)| (damage * share / 100.0).ceil()).sum();
            Modifier::new(stat, ModType::Base, gained).with_source(BASE_SOURCE)
        }));
    }

    fn gain_rallied_damage(&mut self, summoner: &CalcedBase) {
        let Some((rally, weapon)) = summoner.reservation.rallied_minions.zip(summoner.main_weapon) else {
            return;
        };
        self.mod_db.extend(weapon_damage(&summoner.stats, weapon).map(|(stat, damage)| {
            let gained = scale_buff_value("Damage", damage * rally.weapon_damage_pct / 100.0, rally.effect);
            Modifier::new(stat, ModType::Base, gained)
                .with_flags(ModFlags::empty(), KeywordFlags::ATTACK)
                .with_source(350_000)
        }));
    }
}

fn weapon_damage(s: &WellKnownStats, weapon: LocalWeaponStats) -> impl Iterator<Item = (StatId, f64)> {
    let added = [
        (s.phys_min, weapon.phys_min),
        (s.phys_max, weapon.phys_max),
        (s.fire_min, weapon.fire_min),
        (s.fire_max, weapon.fire_max),
        (s.cold_min, weapon.cold_min),
        (s.cold_max, weapon.cold_max),
        (s.lightning_min, weapon.lightning_min),
        (s.lightning_max, weapon.lightning_max),
        (s.chaos_min, weapon.chaos_min),
        (s.chaos_max, weapon.chaos_max),
    ];
    added.into_iter().filter(|(_, damage)| *damage > 0.0)
}

pub(crate) struct SharedEnemy {
    pub resists: [Option<f64>; 3],
    pub withered: (f64, f64, f64),
    pub scorch: f64,
    pub shock: f64,
    pub sap: f64,
    pub chill: Option<f64>,
    pub granted_resists: [f64; 4],
}

impl MinionBase {
    pub(crate) fn triggered_by_attacks(&self, summoner: &CalcedBase, group: usize) -> Option<LinkTrigger> {
        if self.base.skill.skill_id != "RelicTriggeredNova" {
            return None;
        }
        let recovery = self.base.stats.cooldown_recovery;
        let shared: f64 = summoner
            .mod_db
            .minion_mods()
            .iter()
            .filter_map(|m| m.settle(&summoner.ctx))
            .filter(|m| m.stat == recovery && m.ty == ModType::Inc && m.applies(&self.base.ctx))
            .map(|m| m.value)
            .sum();
        let own = self.base.mod_db.overlay(&[]).sum(ModType::Inc, recovery, &self.base.ctx, &mut NoopBreakdown);
        Some(LinkTrigger::by_attack_hits(group, self.base.skill.cooldown, (1.0 + (shared + own) / 100.0).max(0.05), summoner.stats.repeat_count))
    }

    pub(crate) fn can_wither(&self, summoner: &CalcedBase) -> bool {
        let might = StatId::grants_condition(redux_mods::WellKnownConds::new().unholy_might);
        let grants = |stat: StatId| stat == might || stat == self.base.stats.unholy_might_flag || stat == self.base.stats.can_wither;
        summoner.mod_db.minion_mods().iter().any(|m| m.stat.minion_stat().is_some_and(grants) && m.applies(&summoner.ctx))
            || self.base.game == Game::Poe2 && self.base.mod_db.overlay(&[]).flag(self.base.stats.can_wither, &self.base.ctx)
    }

    pub(crate) fn calculate<B: BreakdownSink>(
        &self,
        summoner: &CalcedBase,
        ctx: &EvalContext,
        enemy: &SharedEnemy,
        overlay: &[Modifier],
        sink: &mut B,
    ) -> CalcOutput {
        let mut minion = self.base.clone();
        minion.combat.enemy_resists = enemy.resists;
        minion.combat.withered_by_summoner = Some(enemy.withered);
        minion.combat.scorched_by_summoner = enemy.scorch;
        minion.combat.shocked_by_summoner = enemy.shock;
        minion.combat.sapped_by_summoner = enemy.sap;
        minion.combat.chilled_by_summoner = enemy.chill;
        let own_auras = match (self.guardian, self.spectre) {
            (true, _) => GUARDIAN_SOURCE..GUARDIAN_SOURCE + 10_000,
            (_, Some(own)) => own..own + 1,
            _ => 0..0,
        };
        if summoner.mod_db.overlay(&[]).flag(summoner.stats.self_auras_not_allies, ctx) {
            if let Some(id) = self.hidden {
                minion.ctx.set_condition(id, true);
            }
        }
        for (i, can) in minion.reservation.can_expose.iter_mut().enumerate() {
            *can |= summoner.can_apply_exposure[i].is_some_and(|cond| ctx.condition(cond))
                || !summoner.mod_db.slice(summoner.stats.exposure_chances[i]).is_empty();
        }
        for &id in &self.enemy_conds {
            minion.ctx.set_condition(id, ctx.condition(id));
        }
        minion.ctx.set_condition(redux_mods::WellKnownConds::new().enemy_has_open_weakness, false);
        for &id in &self.shared_counts {
            minion.ctx.set_stat_value(id, ctx.stat_value(id));
        }
        let shared: Vec<StatId> = summoner.stats.enemy_side().to_vec();
        let enemy_mods = shared.iter().flat_map(|&stat| summoner.mod_db.slice(stat));
        let hired = if self.mercenary { summoner.mod_db.mercenary_mods() } else { &[] };
        let added = overlay.iter().filter(|m| m.stat.minion_stat().is_some() || shared.contains(&m.stat));
        let (granted, mut settled): (Vec<Modifier>, Vec<Modifier>) =
            summoner.mod_db.minion_mods().iter().filter(|m| !own_auras.contains(&m.source_id) && (!self.mercenary || m.reaches_allies())).chain(hired).chain(enemy_mods).chain(added).filter_map(|m| m.settle(ctx)).partition(|m| m.stat.granted_condition().is_some());
        for m in granted {
            if let Some(id) = m.stat.granted_condition().filter(|_| m.applies(&minion.ctx)) {
                minion.ctx.set_condition(id, true);
            }
        }
        settled.sort_by_key(|m| !SKILL_SOURCES.contains(&m.source_id));
        for (flag, stat, ty) in self.claw_crit {
            if !self.mercenary && summoner.mod_db.overlay(&[]).flag(flag, ctx) {
                let on_claws = summoner.mod_db.slice(stat).iter().filter(|m| m.ty == ty && m.flags.contains(ModFlags::CLAW));
                settled.extend(on_claws.filter_map(|m| m.settle(ctx)).map(|mut m| {
                    m.flags = ModFlags::empty();
                    m
                }));
            }
        }
        minion.mod_db.extend(settled.into_iter().map(|mut m| {
            if SKILL_SOURCES.contains(&m.source_id) && !shared.contains(&m.stat) {
                m.source_id += FROM_SUMMONER_SKILL;
            }
            m
        }));
        let s = summoner.stats;
        for (stat, resist) in [s.fire_resist, s.cold_resist, s.lightning_resist, s.chaos_resist].into_iter().zip(enemy.granted_resists) {
            if resist != 0.0 && !self.mercenary {
                minion.mod_db.add(Modifier::new(stat, ModType::Base, resist).with_source(BASE_SOURCE));
            }
        }
        minion.share_worn_defences(summoner, ctx);
        let fortification = ctx.stat_value(s.mult_fortification);
        if fortification > 0.0 && minion.mod_db.overlay(&[]).flag(s.fortification_from_summoner, &minion.ctx) {
            minion.ctx.set_condition(redux_mods::WellKnownConds::new().fortified, true);
            minion.mod_db.add(Modifier::new(s.max_fortification, ModType::Base, (fortification - 20.0).max(0.0)).with_source(BASE_SOURCE));
            minion.combat.override_fortification = Some(fortification);
        }
        if self.life_adds_toughness {
            let life = summoner.stats.life;
            let mods = std::mem::take(&mut minion.mod_db).into_modifiers();
            minion.mod_db.extend(mods.into_iter().filter(|m| m.stat != life || m.ty != ModType::Inc));
        }
        if self.mercenary {
            minion.gain_rallied_damage(summoner);
        } else {
            minion.gain_from_summoner(summoner, ctx, self.companion);
        }
        minion.mod_db.single_skill_list = true;
        let overcap = s.fire_resist_overcap;
        let life_from_overcap =
            |m: &Modifier| m.tags.iter().any(|tag| matches!(tag, ModTag::Multiplier { stat, .. } if *stat == overcap));
        if minion.mod_db.slice(s.life).iter().any(life_from_overcap) {
            let first = crate::pipeline::calculate(&minion, &[], &mut NoopBreakdown);
            minion.ctx.set_stat_value(overcap, first.fire_resist_overcap);
        }
        sink.modifiers(&minion.mod_db);
        crate::pipeline::calculate(&minion, &[], sink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_of_the_guardians_weapon_is_no_guardian() {
        let gem = |skill: &str| Gem { skill_id: skill.into(), enabled: true, ..Default::default() };
        let guardian = |skills: &[&str]| {
            let mut build = Build::empty(redux_core::Game::Poe1);
            let group = SocketGroup { enabled: true, gems: skills.iter().map(|skill| gem(skill)).collect(), ..Default::default() };
            build.skill_sets = vec![redux_core::SkillSet { id: 1, groups: vec![group], ..Default::default() }];
            build.active_skill_set = 1;
            guardian_gem(&build).map(|gem| gem.skill_id.clone())
        };
        assert_eq!(guardian(&["AnimateGuardiansWeapon"]), None);
        assert_eq!(guardian(&["AnimateGuardiansWeapon", "AnimateGuardian"]).as_deref(), Some("AnimateGuardian"));
    }
}
