use redux_core::{Build, ConfigValue, Game, Item, ItemRarity, PassiveTree};
use crate::radius_jewels::{PerAttribute, ToBow};
use crate::item_swap::UNWORN_CHARM;
use crate::flask_recovery::RecoveryFlask;
use std::borrow::Cow;
use crate::passive_radius::PassiveEffects;
use redux_data::{AbyssJewel, ConqueredKind, ConqueredNode, ItemBaseDef, ItemBaseIndex, SkillDatabase, TimelessJewel, ALLY_LINE};
use crate::gear_state::{attribute_conditions, AttributeOrder};
use redux_mods::{
    normalize_numbers, CondId, ConfigTarget, EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModTag, ModType,
    Modifier, NoopBreakdown, WellKnownStats,
};

use crate::gem_level::{GemParts, WeaponSetContext};
use crate::skill_eval::{
    apply_global_auras_and_buffs, apply_local_weapon_mod, finalize_weapon, is_weapon_slot,
    resolve_main_active_skill, LocalWeaponAccum, LocalWeaponStats, ReservationSummary,
};
use crate::rules::{ClusterSize, MAX_CRITICAL_WEAKNESS, PantheonGate, PANTHEON_BONUSES, POE2_SHRINE_BUFFS, SHRINE_BUFFS};
use crate::skill_scope::{scale_buff_value, scale_mod_value};
use crate::GameRules;

#[derive(Clone, Debug, serde::Serialize)]
pub struct EnemyConfig {
    pub level: u32,
    pub is_boss: bool,
    pub armour: f64,
    pub evasion: f64,
    pub accuracy: f64,
    pub phys_damage: f64,
    pub fire_damage: f64,
    pub cold_damage: f64,
    pub lightning_damage: f64,
    pub chaos_damage: f64,
    pub crit_chance: f64,
    pub crit_damage: f64,
    pub fire_resist: f64,
    pub cold_resist: f64,
    pub lightning_resist: f64,
    pub chaos_resist: f64,
    pub fire_pen: f64,
    pub cold_pen: f64,
    pub lightning_pen: f64,
    pub poise_threshold_more: f64,
    pub ailment_threshold_more: f64,
    pub skill_time: f64,
    pub skill_converts: [f64; 5],
    pub unblockable: bool,
    pub undodgeable: bool,
    pub unevadable: bool,
    pub unsuppressable: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum BossKind {
    None,
    Boss,
    Pinnacle,
    Uber,
}

impl BossKind {
    fn chosen(build: &Build) -> Self {
        match build.active_config_set_ref().and_then(|cs| cs.inputs.get("enemyIsBoss")) {
            Some(ConfigValue::String(kind)) => match kind.as_str() {
                "None" => Self::None,
                "Boss" => Self::Boss,
                "Uber" => Self::Uber,
                _ => Self::Pinnacle,
            },
            _ => Self::Pinnacle,
        }
    }
}

fn chosen_enemy_level(build: &Build) -> Option<u32> {
    match build.active_config_set_ref()?.inputs.get("enemyLevel") {
        Some(ConfigValue::Number(level)) if *level > 0.0 => Some(*level as u32),
        _ => None,
    }
}

/// The boss skill that hits the character, and whether it is the uber version.
fn chosen_boss_skill<'a>(build: &Build, bases: Option<&'a ItemBaseIndex>, kind: BossKind) -> Option<(&'a redux_data::BossSkill, bool)> {
    let Some(ConfigValue::String(name)) = build.active_config_set_ref()?.inputs.get("presetBossSkills") else { return None };
    let skill = bases?.boss_skills.get(name)?;
    Some((skill, kind == BossKind::Uber || kind == BossKind::Pinnacle && skill.text("earlierUber").is_some()))
}

fn boss_damage_roll(build: &Build) -> f64 {
    match build.active_config_set_ref().and_then(|set| set.inputs.get("enemyDamageRollRange")) {
        Some(ConfigValue::Number(roll)) => roll.clamp(0.0, 100.0),
        _ => 70.0,
    }
}

/// The numbers of the chosen enemy that the options show until the player sets their own. `None` is an empty box.
pub fn enemy_placeholders(build: &Build, bases: Option<&ItemBaseIndex>) -> Vec<(&'static str, Option<f64>)> {
    let rules = GameRules::for_game(build.game);
    let kind = BossKind::chosen(build);
    let mut enemy = EnemyConfig::for_boss(rules, kind, chosen_enemy_level(build), build.level);
    if let Some((skill, uber)) = chosen_boss_skill(build, bases, kind) {
        enemy.use_boss_skill(skill, uber, boss_damage_roll(build), rules.monster_damage(enemy.level));
    }
    let set = |value: f64| Some(value).filter(|value| *value != 0.0);
    let resist = |value: f64| (kind != BossKind::None).then_some(value);
    let level = match EnemyConfig::for_boss(rules, kind, None, 1).level {
        1 => (build.game == Game::Poe2).then_some(f64::from(build.level)),
        floor => Some(f64::from(floor)),
    };
    vec![
        ("enemyLevel", level),
        ("enemySpeed", Some(enemy.skill_time * 1000.0)),
        ("enemyCritChance", Some(enemy.crit_chance)),
        ("enemyCritDamage", Some(enemy.crit_damage)),
        ("enemyPhysicalDamage", set(enemy.phys_damage)),
        ("enemyLightningDamage", set(enemy.lightning_damage)),
        ("enemyColdDamage", set(enemy.cold_damage)),
        ("enemyFireDamage", set(enemy.fire_damage)),
        ("enemyChaosDamage", set(enemy.chaos_damage)),
        ("enemyLightningPen", set(enemy.lightning_pen)),
        ("enemyColdPen", set(enemy.cold_pen)),
        ("enemyFirePen", set(enemy.fire_pen)),
        ("enemyLightningResist", resist(enemy.lightning_resist)),
        ("enemyColdResist", resist(enemy.cold_resist)),
        ("enemyFireResist", resist(enemy.fire_resist)),
        ("enemyChaosResist", resist(enemy.chaos_resist)),
        ("enemyArmour", Some(enemy.armour)),
        ("enemyEvasion", Some(enemy.evasion)),
    ]
}

const MAX_ENEMY_LEVEL: u32 = 85;
const BOSS_SOURCE: u32 = 390_020;
pub(crate) const POE1_CLASSES: [&str; 7] = ["Scion", "Marauder", "Ranger", "Witch", "Duelist", "Templar", "Shadow"];

impl EnemyConfig {
    fn for_boss(rules: GameRules, kind: BossKind, level_input: Option<u32>, character_level: u32) -> Self {
        let poe1 = rules.game == Game::Poe1;
        let floor = match (kind, poe1) {
            (BossKind::None | BossKind::Boss, _) => None,
            (BossKind::Pinnacle, true) => Some(84),
            (BossKind::Uber, true) => Some(85),
            (_, false) => Some(82),
        };
        let level = level_input.or(floor).unwrap_or(character_level).clamp(1, MAX_ENEMY_LEVEL);
        let scaled_level = level.max(floor.unwrap_or(1));
        let damage_share = match kind {
            BossKind::None if poe1 => 1.0,
            BossKind::None => 1.0 / 4.40,
            BossKind::Boss => 4.0 / 4.40,
            BossKind::Pinnacle => 8.0 / 4.40,
            BossKind::Uber => 10.0 / 4.25,
        };
        let damage = (rules.monster_damage(scaled_level) * 1.5 * damage_share).round();
        let physical_only = poe1 && kind == BossKind::None;
        let elemental_damage = if physical_only { 0.0 } else { damage };
        let chaos_damage = (elemental_damage / if kind == BossKind::Uber { 4.0 } else { 2.5 }).round();
        let (elemental_resist, chaos_resist) = match (kind, poe1) {
            (BossKind::None, _) => (0.0, 0.0),
            (BossKind::Boss, true) => (40.0, 25.0),
            (BossKind::Boss, false) => (30.0, 0.0),
            (_, true) => (50.0, 30.0),
            (_, false) => (50.0, 0.0),
        };
        let penetration = match kind {
            BossKind::None | BossKind::Boss => 0.0,
            BossKind::Pinnacle => 3.0,
            BossKind::Uber => 8.0,
        };
        let (armour_scale, evasion_scale) = match kind {
            BossKind::None | BossKind::Boss => (1.0, 1.0),
            BossKind::Pinnacle => (1.5, 1374.0 / 1100.0),
            BossKind::Uber => (1.25, 816.0 / 700.0),
        };
        Self {
            level,
            is_boss: kind != BossKind::None,
            armour: (rules.monster_armour(scaled_level) * armour_scale).round(),
            evasion: (rules.monster_evasion(scaled_level) * evasion_scale).round(),
            accuracy: rules.monster_accuracy(level),
            phys_damage: damage,
            fire_damage: elemental_damage,
            cold_damage: elemental_damage,
            lightning_damage: elemental_damage,
            chaos_damage,
            crit_chance: 5.0,
            crit_damage: 30.0,
            fire_resist: elemental_resist,
            cold_resist: elemental_resist,
            lightning_resist: elemental_resist,
            chaos_resist,
            fire_pen: penetration,
            cold_pen: penetration,
            lightning_pen: penetration,
            ailment_threshold_more: match (poe1, kind) {
                (false, _) | (_, BossKind::None) => 1.0,
                (_, BossKind::Boss) => 5.88,
                _ => 5.04,
            },
            poise_threshold_more: match kind {
                BossKind::None => 1.0,
                BossKind::Boss => 6.0 * 3.13,
                BossKind::Pinnacle | BossKind::Uber => 6.0 * 9.38,
            },
            skill_time: 0.7,
            skill_converts: [0.0; 5],
            unblockable: false,
            undodgeable: false,
            unevadable: false,
            unsuppressable: false,
        }
    }

    fn use_boss_skill(&mut self, skill: &redux_data::BossSkill, uber: bool, roll: f64, monster_damage: f64) {
        let uber_scale = if uber { skill.number("UberDamageMultiplier").unwrap_or(1.0) } else { 1.0 };
        for (kind, damage) in [
            ("Physical", &mut self.phys_damage),
            ("Lightning", &mut self.lightning_damage),
            ("Cold", &mut self.cold_damage),
            ("Fire", &mut self.fire_damage),
            ("Chaos", &mut self.chaos_damage),
        ] {
            let scale = skill.pair(&format!("DamageMultipliers.{kind}")).map_or(0.0, |(low, per_roll)| low + roll * per_roll);
            *damage = (monster_damage * scale * uber_scale).round();
        }
        for (kind, pen) in [
            ("LightningPen", &mut self.lightning_pen),
            ("ColdPen", &mut self.cold_pen),
            ("FirePen", &mut self.fire_pen),
        ] {
            let uber_pen = skill.number(&format!("UberDamagePenetrations.{kind}")).filter(|_| uber);
            *pen = uber_pen.or_else(|| skill.number(&format!("DamagePenetrations.{kind}"))).unwrap_or(0.0);
        }
        let milliseconds = skill.number("UberSpeed").filter(|_| uber).or_else(|| skill.number("speed"));
        self.skill_time = milliseconds.map_or(self.skill_time, |ms| ms / 1000.0);
        self.crit_chance = skill.number("critChance").unwrap_or(self.crit_chance);
        let tier = if uber && skill.has_group("additionalStats.uber") { "uber" } else { "base" };
        let extra = |stat: &str| format!("additionalStats.{tier}.{stat}");
        self.skill_converts = ["", "Lightning", "Cold", "Fire", "Chaos"]
            .map(|kind| skill.number(&extra(&format!("PhysicalDamageSkillConvertTo{kind}"))).unwrap_or(0.0));
        let flag = |stat: &str| skill.text(&extra(stat)).is_some();
        self.unblockable = flag("CannotBeBlocked");
        self.undodgeable = flag("CannotBeDodged");
        self.unevadable = flag("CannotBeEvaded");
        self.unsuppressable = flag("CannotBeSuppressed");
    }
}

impl Default for EnemyConfig {
    fn default() -> Self {
        Self::for_boss(GameRules::for_game(Game::Poe2), BossKind::Pinnacle, None, 82)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RepeatMode {
    None,
    #[default]
    Average,
    Final,
    FinalForAll,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CombatOptions {
    pub repeats: RepeatMode,
    pub ruthless_max: bool,
    pub ignores_reduction: Option<bool>,
    pub excommunicated: Option<CondId>,
    pub brine_charges: Option<(redux_mods::StatId, Option<f64>)>,
    pub elusive_effect: Option<f64>,
    pub pierced: f64,
    pub pierce_count: Option<redux_mods::StatId>,
    pub forks: Option<ForkStats>,
    pub missing_energy_shield: Option<MissingEnergyShield>,
    pub always_low_energy_shield: bool,
    pub pierces_all: Option<(redux_mods::StatId, redux_mods::StatId)>,
    pub returning: Option<(redux_mods::StatId, redux_mods::StatId)>,
    pub bolt_frequency: Option<redux_mods::StatId>,
    pub projectiles_per_seal: Option<redux_mods::StatId>,
    pub spells_cost_energy_shield: Option<redux_mods::StatId>,
    pub skills_cost_energy_shield: Option<redux_mods::StatId>,
    pub equilibrium: Option<(redux_mods::StatId, [bool; 3])>,
}

#[derive(Clone, Copy, Debug)]
pub struct ForkStats {
    pub chosen: f64,
    pub cannot: redux_mods::StatId,
    pub once: redux_mods::StatId,
    pub twice: redux_mods::StatId,
    pub most: redux_mods::StatId,
    pub chance: redux_mods::StatId,
    pub forked: redux_mods::StatId,
    pub remaining: redux_mods::StatId,
}

#[derive(Clone, Copy, Debug)]
pub struct MissingEnergyShield {
    pub held_percent: f64,
    pub amount: redux_mods::StatId,
    pub guard_percent: redux_mods::StatId,
}

impl CombatOptions {
    fn configured(build: &Build, parser: &ModParser) -> Self {
        use crate::skill_eval::{config_checked, config_choice, config_number};
        if build.game == Game::Poe2 {
            return Self {
                forks: Some(ForkStats {
                    chosen: config_number(build, "skillForkCount").unwrap_or(0.0),
                    cannot: parser.extra_stat("CannotFork"),
                    once: parser.extra_stat("ForkOnce"),
                    twice: parser.extra_stat("ForkTwice"),
                    most: parser.extra_stat("ForkCountMax"),
                    chance: parser.extra_stat("ForkChance"),
                    forked: parser.extra_stat("ForkedCount"),
                    remaining: parser.extra_stat("ForkRemaining"),
                }),
                missing_energy_shield: Some(MissingEnergyShield {
                    held_percent: config_number(build, "energyShieldHeldPercent").unwrap_or(100.0).clamp(0.0, 100.0),
                    amount: parser.extra_stat("MissingEnergyShield"),
                    guard_percent: parser.extra_stat("GuardFromMissingEnergyShield"),
                }),
                always_low_energy_shield: config_checked(build, "conditionLowEnergyShield"),
                pierced: config_number(build, "skillPierceCount").unwrap_or(0.0),
                pierce_count: Some(parser.extra_stat("PierceCount")),
                pierces_all: Some((parser.extra_stat("PierceAllTargets"), parser.extra_stat("PierceChance"))),
                returning: config_checked(build, "returningProjectilesHit")
                    .then(|| (parser.extra_stat("ReturnChance"), parser.extra_stat("ProjectilesCannotReturn"))),
                bolt_frequency: Some(parser.extra_stat("BoltFrequency")),
                projectiles_per_seal: Some(parser.extra_stat("ProjectilesPerSeal")),
                spells_cost_energy_shield: Some(parser.extra_stat("SpellCostESInsteadOfMana")),
                ..Self::default()
            };
        }
        Self {
            forks: None,
            missing_energy_shield: None,
            always_low_energy_shield: false,
            pierces_all: Some((parser.extra_stat("PierceAllTargets"), parser.extra_stat("PierceChance"))),
            equilibrium: Some((
                parser.extra_stat("ElementalEquilibrium"),
                ["Fire", "Cold", "Lightning"].map(|kind| config_checked(build, &format!("enemyConditionHitBy{kind}Damage"))),
            )),
            returning: None,
            bolt_frequency: None,
            projectiles_per_seal: None,
            spells_cost_energy_shield: None,
            skills_cost_energy_shield: Some(parser.extra_stat("CostESInsteadOfManaOrLife")),
            repeats: match config_choice(build, "repeatMode") {
                Some("NONE") => RepeatMode::None,
                Some("FINAL") => RepeatMode::Final,
                Some("FINAL_DPS") => RepeatMode::FinalForAll,
                _ => RepeatMode::Average,
            },
            ruthless_max: config_choice(build, "ruthlessSupportMode") == Some("MAX"),
            ignores_reduction: match config_choice(build, "ChanceToIgnoreEnemyPhysicalDamageReductionMode") {
                Some("MAX") => Some(true),
                Some("MIN") => Some(false),
                _ => None,
            },
            excommunicated: parser.cond_id("CanExcommunicate").filter(|_| config_checked(build, "conditionEnemyExcommunicated")),
            brine_charges: config_checked(build, "useBrineCharges").then(|| {
                let chosen = config_number(build, "overrideBrineCharges").filter(|charges| *charges > 0.0);
                (parser.extra_stat("Multiplier:BrineCharge"), chosen)
            }),
            elusive_effect: config_number(build, "overrideBuffElusive").filter(|effect| *effect > 0.0),
            pierced: config_number(build, "skillPierceCount").unwrap_or(0.0),
            pierce_count: Some(parser.extra_stat("PierceCount")),
        }
    }
}

pub(crate) fn set_repeat_condition(build: &Build, parser: &ModParser, ctx: &mut EvalContext) {
    let repeats = CombatOptions::configured(build, parser).repeats;
    ctx.set_condition(parser.conds.average_repeat, repeats == RepeatMode::Average);
    if let Some(always_final) = parser.cond_id("alwaysFinalRepeat") {
        ctx.set_condition(always_final, matches!(repeats, RepeatMode::Final | RepeatMode::FinalForAll));
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CombatConfig {
    pub use_power_charges: bool,
    pub use_frenzy_charges: bool,
    pub use_endurance_charges: bool,
    pub use_rage: bool,
    pub override_power_charges: Option<f64>,
    pub override_frenzy_charges: Option<f64>,
    pub override_endurance_charges: Option<f64>,
    pub rage_stacks: f64,
    pub tailwind_stacks: f64,
    pub self_chill: Option<f64>,
    pub self_frozen: bool,
    pub enemy_block_chance: f64,
    pub enemy_brittle_effect: f64,
    pub enemy_phys_overwhelm: f64,
    pub broken_armour: f64,
    pub ignites_on_enemy: f64,
    pub bleeds_on_enemy: f64,
    pub sands_of_time_speed: f64,
    pub configured_low_life: bool,
    pub withered_stacks: f64,
    pub shocked_killed_recently: f64,
    pub resonance_count: f64,
    pub gale_force: f64,
    pub options: CombatOptions,
    pub shock_val: Option<f64>,
    pub fire_exposure: bool,
    pub cold_exposure: bool,
    pub lightning_exposure: bool,
    pub dual_wielding: bool,
    pub shield_wall_destroyed: Option<bool>,
    pub skill_stage_count: Option<f64>,
    pub enemy_level: u32,
    pub intensity_stacks: Option<f64>,
    pub overloaded_intensity: Option<f64>,
    pub inspiration_charges: Option<f64>,
    pub feeding_frenzy: bool,
    pub trauma_stacks: Option<f64>,
    pub attached_brands: f64,
    pub scorch_val: f64,
    pub nearby_allies: f64,
    pub scorch_stacks: f64,
    pub blade_stacks: Option<f64>,
    pub sigil_of_power_stages: Option<f64>,
    pub pride_max_effect: bool,
    pub disable_ehp_gain_on_block: bool,
    pub ehp_worst_of: f64,
    pub enemy_chill_effect: f64,
    pub enemy_sap_effect: f64,
    pub enemy_debilitated: bool,
    pub enemy_malignant_madness: bool,
    pub incoming_hits: crate::survival::IncomingHits,
    pub override_fortification: Option<f64>,
    pub override_totems_summoned: Option<f64>,
    pub enemy_resists: [Option<f64>; 3],
    pub withered_by_summoner: Option<(f64, f64, f64)>,
    pub scorched_by_summoner: f64,
    pub shocked_by_summoner: f64,
    pub chilled_by_summoner: Option<f64>,
    pub sapped_by_summoner: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct OffHandWeapon {
    pub weapon: LocalWeaponStats,
    pub main: LocalWeaponStats,
    pub damage_mult: f64,
    pub speed: f64,
    pub own_crit: bool,
    pub sets_attack_time: bool,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct RepeatStrikes {
    pub base: f64,
    pub per_power_charge: f64,
    pub more_speed: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ChargeDamage {
    pub kind: usize,
    pub is_max: bool,
    pub per_charge: f64,
    pub charges: redux_mods::StatId,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SkillInput {
    pub charge_damage: Vec<ChargeDamage>,
    pub sacrificed_life_as_chaos: f64,
    pub trauma_duration: f64,
    pub trauma_limit: f64,
    pub trauma_stacks: Option<f64>,
    pub skill_id: String,
    pub gem_level: u32,
    pub gem_quality: u32,
    #[serde(skip)]
    pub gem_level_parts: GemParts,
    #[serde(skip)]
    pub gem_quality_parts: GemParts,
    pub is_attack: bool,
    pub is_spell: bool,
    pub flags: ModFlags,
    pub keyword_flags: KeywordFlags,
    pub base_phys_min: f64,
    pub base_phys_max: f64,
    pub base_fire_min: f64,
    pub base_fire_max: f64,
    pub base_cold_min: f64,
    pub base_cold_max: f64,
    pub base_lightning_min: f64,
    pub base_lightning_max: f64,
    pub base_chaos_min: f64,
    pub base_chaos_max: f64,
    pub base_phys_dot: f64,
    pub phys_dot_life_share: f64,
    pub base_fire_dot: f64,
    pub base_cold_dot: f64,
    pub base_lightning_dot: f64,
    pub base_chaos_dot: f64,
    pub spell_damage_applies_to_dot: bool,
    pub dot_is_area: bool,
    pub dot_is_projectile: bool,
    pub dot_rule: DotRule,
    pub base_duration: f64,
    pub fuse_limit: Option<f64>,
    pub dps_per_chain: bool,
    pub dot_scales_with_aura: bool,
    pub damage_effectiveness: f64,
    /// How much of the weapon's own damage the attack deals.
    pub weapon_multiplier: f64,
    pub base_crit_chance: f64,
    pub base_speed: f64,
    pub dps_multiplier: f64,
    pub hits_with_both_weapons: bool,
    pub combined_speed: Option<f64>,
    pub explode_chance: Option<f64>,
    #[serde(skip)]
    pub off_hand: Option<OffHandWeapon>,
    pub weapon_accuracy_flat: f64,
    pub is_channeled: bool,
    pub charge_time: Option<f64>,
    pub show_average: bool,
    pub single_poison: bool,
    pub warcry_max: bool,
    pub mirage_count: f64,
    pub mirage_cooldown: Option<f64>,
    pub sequential_time_per_projectile: Option<f64>,
    pub fires_at_once: bool,
    pub darkness_cost: Option<f64>,
    pub impale_stacks: Option<f64>,
    pub cooldown: f64,
    /// Kept when the skill's own cooldown does not limit it.
    pub lists_cooldown: bool,
    pub cooldown_from_supports: bool,
    /// The cooldown of the skill before a trigger sets how often it is used.
    pub own_cooldown: Option<f64>,
    pub is_ballista: bool,
    pub removes_decay: bool,
    pub stored_uses: f64,
    pub trigger_rate: Option<f64>,
    pub used_on_death: bool,
    #[serde(skip)]
    pub meta_trigger: Option<Box<crate::meta_trigger::MetaTrigger>>,
    pub trigger_sources: Vec<String>,
    #[serde(skip)]
    pub link_trigger: Option<Box<crate::link_trigger::LinkTrigger>>,
    #[serde(skip)]
    pub event_trigger: Option<Box<crate::event_trigger::EventTrigger>>,
    pub lacks_channelling: bool,
    pub triggers_overlap: bool,
    pub is_triggered: bool,
    pub is_minion: bool,
    pub eviscerate_strikes_per_charge: f64,
    pub repeat_strikes: Option<RepeatStrikes>,
    pub has_cost: bool,
    pub base_mana_cost: f64,
    pub base_life_cost: f64,
    pub costs_mana_per_second: bool,
    /// Every cost of one use or minute, by its place in `redux_data::skills::COSTS`.
    pub costs: [f64; redux_data::skills::COSTS.len()],
    pub cost_multiplier: f64,
    pub rf_life_mult: f64,
    pub rf_mana_mult: f64,
    pub rf_es_mult: f64,
    pub life_as_base_chaos: f64,
    pub mana_as_base_lightning: f64,
    pub es_as_base_chaos: f64,
    pub crossbow_reload_time: f64,
    pub crossbow_bolt_count: f64,
    pub fixed_attack_speed: bool,
    pub fixed_cast_time: bool,
    pub use_time_override: f64,
    pub min_channel_time: f64,
    pub has_own_channel_time: bool,
    pub is_barrageable: bool,
    pub keeps_charges: bool,
    pub is_unleashable: bool,
    pub can_rapid_fire: bool,
    pub is_brand: bool,
    /// The parts of the blade's damage that Battlemage and Spellblade add to spells.
    pub energy_blade_shares: [f64; 3],
    pub blade_added: [[f64; 2]; 5],
    pub weapon_added: [[f64; 2]; 5],
    /// The part of the base damage PoB counts without naming it.
    pub corpse_damage: [f64; 5],
    pub own_interval: f64,
    pub energy_blade_speed: f64,
    pub brand_base_freq: f64,
    pub is_shield_skill: bool,
    pub never_repeats: bool,
    pub is_grenade: bool,
    pub uses_mortar_limit: bool,
    pub aggravates_bleeding: bool,
    pub triggered_by_trap: bool,
    pub base_poison_duration: f64,
    pub base_bleed_duration: f64,
    pub no_hit_damage: bool,
    pub hits: bool,
    pub hits_for_nothing: bool,
    pub deals_no_damage: bool,
    pub unscalable_phys: f64,
    pub unusable: bool,
    pub no_use_time: bool,
    pub crit_recently: Option<CondId>,
    pub heavy_stun_boost_rate: f64,
    pub used_by_something_else: bool,
    pub ignite_from_mana: f64,
    pub fake_hit_ailment: Option<FakeHitAilment>,
    pub poison_pile: PoisonPile,
    pub hit_interval: f64,
    pub min_hit_interval: f64,
    pub is_slam: bool,
    pub never_exertable: bool,
    pub used_by_clone: bool,
    pub no_aftershocks: bool,
    /// In tenths of a metre, before the area modifiers.
    pub radius: Option<f64>,
    pub radius_from_weapon: bool,
    pub is_strike: bool,
    pub ancestors_copy: bool,
    pub ancestral_call_boosts: bool,
    pub cadence: Option<HitCadence>,
    pub projectile_rule: ProjectileRule,
    pub rule: Option<Box<crate::skill_rules::SkillRule>>,
    pub ticks: Option<SkillTicks>,
    pub ramping_jumps: Option<(SkillTicks, f64)>,
    pub crit_pulse: Option<(f64, f64)>,
    pub embers: Option<(f64, f64)>,
    pub pacts: Vec<crate::skill_eval::PactKind>,
    pub is_beam_chain: bool,
    pub poison_is_skill_effect: bool,
    pub bleed_is_skill_effect: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum FakeHitAilment {
    Bleed,
    Poison,
    Ignite,
    Chill,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub enum PoisonPile {
    #[default]
    Limited,
    GasCloud,
    Necrotic,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub enum HitCadence {
    Fixed(f64),
    FasterPer100Mana(f64, f64),
    HitRate(f64),
    Scaled(f64),
    Casts(f64),
    CastSpeed(f64),
    VineGrowth { cast_time: f64, share: f64 },
    OwnCooldown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub enum ProjectileRule {
    #[default]
    None,
    AllHit,
    AllHitPlusOne,
    Overlapping(f64),
    Fusillade { more_per_previous: f64, delay: f64, hover: f64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub enum DotRule {
    #[default]
    Single,
    PerUse,
    Sustained { max: f64 },
    RisingBrand { period: f64, max_stages: f64, per_stage: f64, end_duration: f64 },
    BurningGround,
    CausticGround,
    CorruptingBlood,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct SkillTicks {
    pub duration: f64,
    pub period: f64,
}

impl Default for SkillInput {
    fn default() -> Self {
        Self {
            trauma_duration: 0.0,
            trauma_limit: f64::INFINITY,
            trauma_stacks: None,
            skill_id: String::new(),
            gem_level: 0,
            gem_quality: 0,
            gem_level_parts: GemParts::default(),
            gem_quality_parts: GemParts::default(),
            is_attack: true,
            is_spell: false,
            flags: ModFlags::ATTACK | ModFlags::HIT | ModFlags::MELEE,
            keyword_flags: KeywordFlags::ATTACK | KeywordFlags::HIT | KeywordFlags::PHYSICAL,
            base_phys_min: 50.0,
            base_phys_max: 100.0,
            base_fire_min: 0.0,
            base_fire_max: 0.0,
            base_cold_min: 0.0,
            base_cold_max: 0.0,
            base_lightning_min: 0.0,
            base_lightning_max: 0.0,
            base_chaos_min: 0.0,
            base_chaos_max: 0.0,
            base_phys_dot: 0.0,
            phys_dot_life_share: 0.0,
            base_fire_dot: 0.0,
            base_cold_dot: 0.0,
            base_lightning_dot: 0.0,
            base_chaos_dot: 0.0,
            spell_damage_applies_to_dot: false,
            dot_is_area: false,
            dot_is_projectile: false,
            dot_rule: DotRule::Single,
            base_duration: 0.0,
            fuse_limit: None,
            dps_per_chain: false,
            dot_scales_with_aura: false,
            damage_effectiveness: 1.0,
            weapon_multiplier: 1.0,
            base_crit_chance: 5.0,
            base_speed: 1.4,
            dps_multiplier: 1.0,
            hits_with_both_weapons: false,
            combined_speed: None,
            explode_chance: None,
            off_hand: None,
            weapon_accuracy_flat: 0.0,
            is_channeled: false,
            charge_time: None,
            show_average: false,
            single_poison: false,
            warcry_max: false,
            mirage_count: 1.0,
            mirage_cooldown: None,
            sequential_time_per_projectile: None,
            fires_at_once: false,
            darkness_cost: None,
            impale_stacks: None,
            cooldown: 0.0,
            lists_cooldown: false,
            cooldown_from_supports: false,
            own_cooldown: None,
            is_ballista: false,
            removes_decay: false,
            stored_uses: 1.0,
            trigger_rate: None,
            used_on_death: false,
            meta_trigger: None,
            trigger_sources: Vec::new(),
            link_trigger: None,
            event_trigger: None,
            lacks_channelling: false,
            triggers_overlap: false,
            is_triggered: false,
            is_minion: false,
            eviscerate_strikes_per_charge: 0.0,
            repeat_strikes: None,
            has_cost: false,
            base_mana_cost: 0.0,
            base_life_cost: 0.0,
            costs_mana_per_second: false,
            costs: Default::default(),
            cost_multiplier: 1.0,
            rf_life_mult: 0.0,
            rf_mana_mult: 0.0,
            rf_es_mult: 0.0,
            life_as_base_chaos: 0.0,
            mana_as_base_lightning: 0.0,
            charge_damage: Vec::new(),
            sacrificed_life_as_chaos: 0.0,
            es_as_base_chaos: 0.0,
            crossbow_reload_time: 0.0,
            crossbow_bolt_count: 1.0,
            fixed_attack_speed: false,
            fixed_cast_time: false,
            use_time_override: 0.0,
            min_channel_time: 0.0,
            has_own_channel_time: false,
            is_barrageable: false,
            keeps_charges: false,
            is_unleashable: false,
            can_rapid_fire: false,
            is_brand: false,
            energy_blade_shares: [0.0; 3],
            blade_added: [[0.0; 2]; 5],
            weapon_added: Default::default(),
            corpse_damage: [0.0; 5],
            own_interval: 0.0,
            energy_blade_speed: 1.6,
            brand_base_freq: 0.0,
            is_shield_skill: false,
            never_repeats: false,
            is_grenade: false,
            uses_mortar_limit: false,
            aggravates_bleeding: false,
            triggered_by_trap: false,
            base_poison_duration: 2.0,
            base_bleed_duration: 5.0,
            no_hit_damage: false,
            hits: true,
            hits_for_nothing: false,
            deals_no_damage: false,
            unscalable_phys: 0.0,
            unusable: false,
            no_use_time: false,
            crit_recently: None,
            heavy_stun_boost_rate: 0.0,
            used_by_something_else: false,
            ignite_from_mana: 0.0,
            fake_hit_ailment: None,
            poison_pile: PoisonPile::default(),
            hit_interval: 0.0,
            min_hit_interval: 0.0,
            is_slam: false,
            never_exertable: false,
            used_by_clone: false,
            no_aftershocks: false,
            radius: None,
            radius_from_weapon: false,
            is_strike: false,
            ancestors_copy: false,
            ancestral_call_boosts: false,
            cadence: None,
            projectile_rule: ProjectileRule::None,
            rule: None,
            ticks: None,
            ramping_jumps: None,
            crit_pulse: None,
            embers: None,
            pacts: Vec::new(),
            is_beam_chain: false,
            poison_is_skill_effect: false,
            bleed_is_skill_effect: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SlotDefence {
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
}

impl SkillInput {
    pub(crate) fn for_off_hand(&self, hand: &OffHandWeapon) -> Self {
        let (off, main, mult) = (&hand.weapon, &hand.main, hand.damage_mult);
        let mut skill = self.clone();
        skill.off_hand = None;
        skill.flags = (skill.flags & !main.mod_flags) | off.mod_flags;
        skill.base_phys_min += (off.phys_min - main.phys_min) * mult;
        skill.base_phys_max += (off.phys_max - main.phys_max) * mult;
        skill.base_fire_min += (off.fire_min - main.fire_min) * mult;
        skill.base_fire_max += (off.fire_max - main.fire_max) * mult;
        skill.base_cold_min += (off.cold_min - main.cold_min) * mult;
        skill.base_cold_max += (off.cold_max - main.cold_max) * mult;
        skill.base_lightning_min += (off.lightning_min - main.lightning_min) * mult;
        skill.base_lightning_max += (off.lightning_max - main.lightning_max) * mult;
        skill.base_chaos_min += (off.chaos_min - main.chaos_min) * mult;
        skill.base_chaos_max += (off.chaos_max - main.chaos_max) * mult;
        if !hand.own_crit {
            skill.base_crit_chance += off.crit_chance - main.crit_chance;
        }
        skill.base_speed = hand.speed;
        skill.weapon_accuracy_flat = off.accuracy_flat;
        skill
    }
}

#[derive(Clone, Debug)]
pub struct CalcedBase {
    pub heavy_stun_uptime: Option<HeavyStunUptime>,
    pub game: Game,
    pub rules: GameRules,
    pub level: u32,
    pub base_str: f64,
    pub base_dex: f64,
    pub base_int: f64,
    pub body_def: SlotDefence,
    pub helmet_def: SlotDefence,
    pub gloves_def: SlotDefence,
    pub boots_def: SlotDefence,
    pub shield_def: SlotDefence,
    pub es_given_as_life: [f64; 5],
    pub other_def: SlotDefence,
    pub gear_spirit: f64,
    pub gear_ward: f64,
    pub shield_ward: f64,
    pub gear_block: f64,
    pub main_weapon_crit: f64,
    pub main_weapon_phys: (f64, f64),
    pub main_weapon: Option<LocalWeaponStats>,
    pub off_weapon: Option<(LocalWeaponStats, String)>,
    pub movement_penalty: f64,
    pub ignores_movement_penalty: Option<CondId>,
    pub resist_penalty: f64,
    pub chaos_resist_penalty: f64,
    pub onslaught_scale: f64,
    pub combat: CombatConfig,
    pub reservation: ReservationSummary,
    pub stats: WellKnownStats,
    pub mod_db: ModDb,
    pub ctx: EvalContext,
    pub enemy: EnemyConfig,
    pub skill: SkillInput,
    pub attribute_conds: Vec<(AttributeOrder, CondId)>,
    pub accuracy_over_life: [Option<CondId>; 2],
    pub main_hand_attack: Option<CondId>,
    pub shock_multiplier: Option<redux_mods::StatId>,
    pub doubled_dual_wield_speed: Option<CondId>,
    pub doubled_dual_wield_block: Option<CondId>,
    pub condition_flags: Vec<(redux_mods::StatId, CondId)>,
    pub boosted: Option<CondId>,
    pub empowered: Option<CondId>,
    pub leeching_energy_shield: Option<CondId>,
    pub leeching_life: Option<CondId>,
    pub has_max_fortification: Option<redux_mods::StatId>,
    pub fortified_flag: Option<redux_mods::StatId>,
    pub enemy_debilitated: Option<CondId>,
    pub bleed_aggravated: Option<CondId>,
    pub enemy_slowed: Option<CondId>,
    pub maximum_rage: Option<CondId>,
    pub can_apply_exposure: [Option<CondId>; 3],
    pub exposed: [Option<CondId>; 4],
    pub exposure_applied: Option<CondId>,
    pub chill_multiplier: Option<redux_mods::StatId>,
    pub mana_burn_possible: Option<CondId>,
    pub tincture_needs_mana_burn: Option<CondId>,
    pub minion: Option<Box<crate::minion::MinionBase>>,
    pub ally_lives: crate::ally_life::AllyLives,
    pub recovery_flasks: Vec<RecoveryFlask>,
}

impl SkillInput {
    pub(crate) fn can_be_exerted(&self, game: Game) -> bool {
        game == Game::Poe1
            && self.is_attack
            && self.flags.contains(ModFlags::MELEE)
            && !self.is_channeled
            && !self.is_triggered
            && !self.never_exertable
            && !self.flags.contains(ModFlags::TOTEM)
    }
}

impl CalcedBase {
    pub fn charm_slots(&self) -> usize {
        charm_slots(&self.mod_db, &self.stats, &self.ctx)
    }

    pub fn deals_thorns(&self) -> bool {
        let s = &self.stats;
        let deals = |own: &Modifier| own.ty == ModType::Base && own.flags.contains(ModFlags::THORNS);
        [s.phys_min, s.phys_max, s.fire_min, s.fire_max, s.cold_min, s.cold_max, s.lightning_min, s.lightning_max, s.chaos_min, s.chaos_max]
            .into_iter()
            .any(|stat| self.mod_db.slice(stat).iter().any(deals))
    }

    pub fn minion_skill(&self) -> Option<(u32, &SkillInput)> {
        self.minion.as_ref().map(|minion| (minion.base.level, &minion.base.skill))
    }

    pub fn compile(
        build: &Build,
        tree: Option<&PassiveTree>,
        parser: &ModParser,
        stat_count: usize,
        base_attrs: (u32, u32, u32),
        skill: SkillInput,
    ) -> Self {
        Self::compile_with_bases(build, tree, None, parser, stat_count, base_attrs, skill)
    }

    pub fn compile_with_bases(
        build: &Build,
        tree: Option<&PassiveTree>,
        bases: Option<&ItemBaseIndex>,
        parser: &ModParser,
        stat_count: usize,
        base_attrs: (u32, u32, u32),
        skill: SkillInput,
    ) -> Self {
        Self::compile_full(build, tree, bases, None, parser, stat_count, base_attrs, skill)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compile_full(
        build: &Build,
        tree: Option<&PassiveTree>,
        bases: Option<&ItemBaseIndex>,
        skills: Option<&SkillDatabase>,
        parser: &ModParser,
        stat_count: usize,
        base_attrs: (u32, u32, u32),
        skill: SkillInput,
    ) -> Self {
        let own_skills = build.without_mercenary_skills();
        let mut connected = Cow::Borrowed(&*own_skills);
        if !build.weapon_sets_settled {
            connected = crate::passive_radius::without_orphans(&own_skills, tree);
        }
        crate::passive_radius::drop_items_the_tree_forbids(&mut connected, tree);
        if !build.weapon_sets_settled {
            crate::passive_radius::drop_groups_of_unworn_items(&mut connected);
            if let Some(skills) = skills {
                crate::gear_state::add_worn_item_skills(&mut connected, skills);
            }
        }
        crate::stonefist::transform_gloves(&mut connected, tree, bases);
        if let Some(skills) = skills {
            crate::gear_state::move_to_usable_sets(&mut connected, tree, bases, skills);
        }
        let build = connected.as_ref();
        let mut other_sets: Vec<WeaponSetContext> = Vec::new();
        if skills.is_some() {
            for swapped in other_weapon_set_builds(build) {
                let weapon_set = swapped.active_weapon_set();
                let stage =
                    Self::compile_stage(&swapped, tree, bases, skills, parser, stat_count, base_attrs, skill.clone(), None, None);
                if let Err(before_buffs) = stage {
                    let (mod_db, ctx) = *before_buffs;
                    other_sets.push(WeaponSetContext { weapon_set, mod_db, ctx });
                }
            }
        }
        let stage = |build: &Build| {
            let sets = Some(other_sets.as_slice());
            let compile = |mana| Self::compile_stage(build, tree, bases, skills, parser, stat_count, base_attrs, skill.clone(), sets, mana);
            let first = compile(None)?;
            if !first.reservation.needs_mana {
                return Ok(first);
            }
            compile(Some(crate::pipeline::calculate(&first, &[], &mut NoopBreakdown).mana))
        };
        let mut base =
            stage(build).unwrap_or_else(|_| unreachable!("only a swapped weapon set stops before buffs"));
        if let Some(skills) = skills.filter(|_| base.skill.skill_id == "UniqueMirageWarriors") {
            match crate::link_trigger::saviour_reflection(build, skills, |source| stage(source).ok()) {
                Some(reflection) => base = reflection,
                None => base.skill.unusable = true,
            }
        }
        if let (Some(meta), Some(skills)) = (base.skill.meta_trigger.take(), skills) {
            let mut sources = Vec::new();
            base.skill.trigger_rate = meta.rate(&base, build, skills, |source| stage(source).ok(), &mut sources);
            base.skill.trigger_sources = sources;
        }
        if base.skill.lacks_channelling {
            base.mod_db.drop_source(base.stats.damage, redux_mods::store::TRIGGER_BONUS_SOURCE);
        }
        let mut ally_ctx = base.ctx.clone();
        let richer_mercenary = parser.cond_id("MercenaryLifeHigherThanYours");
        if let Some(id) = richer_mercenary {
            ally_ctx.set_condition(id, true);
        }
        let link = base.skill.link_trigger.take();
        let (link_rate, ally_lives) = crate::parallel::join(
            || link.as_ref().zip(skills).and_then(|(link, skills)| link.rate(&base, build, skills, |source| stage(source).ok())),
            || {
                let compile = |summoner: &Build| stage(summoner).ok();
                skills.map(|skills| crate::ally_life::AllyLives::resolve(&base.mod_db, &ally_ctx, build, tree, skills, parser, compile))
            },
        );
        if let Some(link) = link.filter(|_| skills.is_some()) {
            if let Some(rate) = link_rate {
                base.skill.trigger_rate = Some(rate);
                base.skill.own_interval = link.own_interval();
                base.skill.used_on_death = link.on_death();
                base.skill.no_use_time = false;
                base.skill.show_average = base.skill.used_on_death;
                base.skill.cooldown = 0.0;
            }
        }
        let nova = base.minion.as_ref().and_then(|minion| minion.triggered_by_attacks(&base, build.main_group_index()));
        if let (Some(nova), Some(skills)) = (nova, skills) {
            let rate = nova.rate(&base, build, skills, |source| stage(source).ok());
            if let (Some(rate), Some(minion)) = (rate, base.minion.as_mut()) {
                let skill = &mut minion.base.skill;
                skill.trigger_rate = Some(rate);
                skill.no_use_time = false;
                skill.show_average = false;
                skill.cooldown = 0.0;
            }
        }
        if let Some(skills) = skills {
            let chosen = build.active_skill_set_ref().and_then(|set| set.groups.get(build.main_group_index()));
            let active = chosen.map_or(0, |group| group.main_active_skill.saturating_sub(1) as usize);
            base.settle_event_trigger(build, skills, &[(build.main_group_index(), active)], &|source| stage(source).ok());
        }
        if let Some(id) = richer_mercenary {
            base.ctx.set_condition(id, true);
        }
        if let Some(lives) = ally_lives {
            base.ally_lives = lives;
        }
        base
    }

    fn settle_event_trigger(
        &mut self,
        build: &Build,
        skills: &SkillDatabase,
        waiting: &[(usize, usize)],
        stage: &dyn Fn(&Build) -> Option<Self>,
    ) {
        let Some(event) = self.skill.event_trigger.take() else { return };
        let compile = |source: &Build| {
            let mut compiled = stage(source)?;
            let group = source.main_group_index();
            let active = source.active_skill_set_ref()?.groups.get(group)?.main_active_skill.saturating_sub(1) as usize;
            if let Some(meta) = compiled.skill.meta_trigger.take() {
                compiled.skill.trigger_rate = meta.rate(&compiled, source, skills, stage, &mut Vec::new());
            }
            let nested: Vec<_> = waiting.iter().copied().chain([(group, active)]).collect();
            compiled.settle_event_trigger(source, skills, &nested, stage);
            Some(compiled)
        };
        let mut sources = Vec::new();
        let rate = event.rate(self, build, skills, waiting, compile, &mut sources);
        self.skill.trigger_sources = sources;
        if let Some(rate) = rate {
            self.skill.trigger_rate = Some(rate);
            self.skill.no_use_time = false;
            self.skill.show_average = false;
            self.skill.cooldown = 0.0;
            if event.releases_stored_poison() && rate > 0.0 {
                self.skill.unscalable_phys = event.poison_capacity(self);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compile_stage(
        build: &Build,
        tree: Option<&PassiveTree>,
        bases: Option<&ItemBaseIndex>,
        skills: Option<&SkillDatabase>,
        parser: &ModParser,
        stat_count: usize,
        base_attrs: (u32, u32, u32),
        skill: SkillInput,
        other_sets: Option<&[WeaponSetContext]>,
        known_mana: Option<f64>,
    ) -> Result<Self, Box<(ModDb, EvalContext)>> {
        let scaled = crate::item_scaling::with_scaled_items(build, parser, bases);
        let build = scaled.as_ref();
        let rules = GameRules::for_game(build.game);
        let mut mod_db = ModDb::with_stat_capacity(stat_count);
        let mut body_def = SlotDefence::default();
        let mut helmet_def = SlotDefence::default();
        let mut gloves_def = SlotDefence::default();
        let mut boots_def = SlotDefence::default();
        let mut shield_def = SlotDefence::default();
        let mut other_def = SlotDefence::default();
        let mut gear_spirit = 0.0;
        let mut gear_ward = 0.0;
        let mut shield_ward = 0.0;
        let mut gear_block = 0.0;
        let mut movement_penalty = 0.0;
        let mut flask_onslaught_scale: Option<f64> = None;
        let mut weapon_skill = skill;
        let mut main_weapon: Option<LocalWeaponStats> = None;
        let mut offhand_weapon: Option<(LocalWeaponStats, &str)> = None;
        let mut mastery_counts: Vec<(redux_mods::StatId, f64)> = Vec::new();
        let mut conquest = Conquest::default();
        let mut passive_effects = PassiveEffects::default();
        let mut granted_passives = rustc_hash::FxHashSet::default();
        let mut radius_rules = RadiusRules::default();
        let mut keystones = KeystonesHeld::default();
        let mut held_effect = HeldEffect { focus: 0.0, wand_more: 1.0, wand_beside_bow: false };

        if let (Some(tree), Some(spec)) = (tree, build.active_spec_ref()) {
            let ws = build.active_weapon_set();
            let mut resolved_nodes =
                spec.resolved_stat_lines(tree, ws, &build.class_name, &build.ascend_class_name);
            conquest = Conquest::find(build, spec, tree, bases);
            conquest.rewrite(&mut resolved_nodes);
            keystones.take_allocated(&resolved_nodes, tree);
            let mut granting = apply_unnatural_instinct(build, spec, tree, &conquest, &mut resolved_nodes);
            if build.game == Game::Poe1 {
                let worn_lines = build.equipped_items().into_iter().flat_map(|(_, item)| item.all_mod_lines());
                let anointed = worn_lines.filter_map(|line| tree.notable_by_name(line.text.trim().strip_prefix("Allocates ")?));
                granting.extend(anointed.map(|node| node.id));
            }
            let mut jewel_rule_lines = resolved_nodes.clone();
            if let Some(node) = forbidden_notable(build, tree) {
                jewel_rule_lines.extend(node.stats.iter().map(|line| (node.id, line.clone())));
            }
            if build.game == Game::Poe1 {
                radius_rules = RadiusRules::read(build, parser, &jewel_rule_lines);
            }
            let mut node_attributes: rustc_hash::FxHashMap<u32, [f64; 3]> = rustc_hash::FxHashMap::default();
            let conquest_radius = if build.game == Game::Poe1 { LARGE_RADIUS } else { POE2_CONQUEST_RADIUS };
            let timeless_sockets: Vec<(u32, &'static [&'static str])> = conquering_jewels(build)
                .into_iter()
                .filter(|_| build.game == Game::Poe2 || conquest.nodes.is_empty())
                .filter_map(|(sid, item)| {
                    let repl = match build.game {
                        Game::Poe1 => timeless_conqueror_keystone_stats(item)?,
                        Game::Poe2 => poe2_conqueror_keystone_stats(item)?,
                    };
                    Some((sid, repl))
                })
                .collect();
            let mut masteries: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
            for node in spec.allocated.iter().filter_map(|&id| tree.node_by_id(id)) {
                if node.kind == redux_core::NodeKind::Mastery {
                    let replaced = spec.node_overrides.contains_key(&node.id);
                    let name = if replaced { "Runegraft Mastery" } else { node.name.as_str() };
                    *masteries.entry(name).or_default() += 1.0;
                }
            }
            mastery_counts.extend(
                parser.named_multiplier("AllocatedMasteryType").map(|stat| (stat, masteries.len() as f64)),
            );
            mastery_counts.extend(
                parser.named_multiplier("AllocatedMastery").map(|stat| (stat, masteries.values().sum::<f64>())),
            );
            let worn_set = &spec.weapon_set_nodes[ws.clamp(1, 3) as usize - 1];
            let notables = spec
                .allocated
                .iter()
                .filter(|&id| worn_set.contains(id) || !spec.weapon_set_nodes.iter().any(|set| set.contains(id)))
                .filter(|&&id| tree.node_by_id(id).is_some_and(|n| n.kind == redux_core::NodeKind::Notable))
                .count() as f64;
            mastery_counts.extend(parser.named_multiplier("AllocatedNotable").map(|stat| (stat, notables)));
            let connected = spec
                .allocated
                .iter()
                .filter_map(|&id| tree.node_by_id(id))
                .filter(|n| n.apply_to_armour && n.kind == redux_core::NodeKind::Notable)
                .count() as f64;
            mastery_counts.extend(parser.named_multiplier("AllocatedConnectedNotable").map(|stat| (stat, connected)));
            mastery_counts.extend(masteries.iter().filter_map(|(name, count)| {
                let var = format!("Allocated{}", name.replace(' ', ""));
                Some((parser.named_multiplier(&var)?, *count))
            }));
            let mut conquered_keystones: Vec<&[&str]> = Vec::new();
            let mut small_effect_inc = 0.0f64;
            let conqueror_of = |node: u32| {
                let is_keystone = || tree.node_by_id(node).is_some_and(|n| n.kind == redux_core::NodeKind::Keystone);
                let reaches = |socket: u32| tree.node_distance(node, socket).is_some_and(|d| d <= conquest_radius);
                timeless_sockets.iter().filter(|_| is_keystone()).find(|(socket, _)| reaches(*socket)).map(|(_, lines)| *lines)
            };
            held_effect.read(resolved_nodes.iter().filter(|(node, _)| conqueror_of(*node).is_none()).map(|(_, line)| line.as_str()));
            for &(node_id, ref line) in &resolved_nodes {
                if conqueror_of(node_id).is_some() {
                    continue;
                }
                let parsed = parser.parse_line(line, 0);
                for m in &parsed.mods {
                    if m.stat == parser.stats.small_passive_effect && m.ty == ModType::Inc {
                        small_effect_inc += m.value;
                    }
                }
            }
            passive_effects = PassiveEffects::new(build, tree, parser, small_effect_inc);
            granted_passives.extend(spec.allocated.iter().copied());
            let mut node_mods: Vec<Modifier> = Vec::new();
            let mut idx_node = 0usize;
            while idx_node < resolved_nodes.len() {
                let (node_id, ref line) = resolved_nodes[idx_node];
                if let Some(repl_lines) = conqueror_of(node_id) {
                    if !conquered_keystones.contains(&repl_lines) {
                        conquered_keystones.push(repl_lines);
                        keystones.take(repl_lines);
                        for &rline in repl_lines {
                            let parsed = parser.parse_line(rline, node_id);
                            mod_db.extend(parsed.mods);
                        }
                    }
                    idx_node += 1;
                    continue;
                }
                let mut parsed = parser.parse_line(line, node_id);
                if !parser.any_counts(&parsed.mods) {
                    let mut joined = line.trim().to_string();
                    let mut shown = None;
                    let following = resolved_nodes[idx_node + 1..].iter().take_while(|(id, _)| *id == node_id);
                    for (offset, (_, next)) in following.enumerate() {
                        if parser.any_counts(&parser.parse_line(next, node_id).mods) {
                            break;
                        }
                        joined = format!("{joined} {}", next.trim());
                        let joined_parsed = parser.parse_line(&joined, node_id);
                        if parser.any_counts(&joined_parsed.mods) {
                            parsed = joined_parsed;
                            idx_node += offset + 1;
                            shown = None;
                            break;
                        }
                        shown = shown.or(Some(joined_parsed.mods).filter(|mods| !mods.is_empty()));
                    }
                    parsed.mods.extend(shown.into_iter().flatten());
                }
                if !parser.any_counts(&parsed.mods) {
                    parsed.mods.extend(granted_to_allies(parser, line, node_id));
                }
                let is_mastery = tree.node_by_id(node_id).is_some_and(|n| n.kind == redux_core::NodeKind::Mastery);
                if !is_mastery && !conquest.nodes.contains_key(&node_id) {
                    radius_rules.convert(node_id, spec.node_overrides.contains_key(&node_id), tree, parser, &mut parsed.mods);
                }
                node_mods.extend(parsed.mods);
                if resolved_nodes.get(idx_node + 1).is_none_or(|(next, _)| *next != node_id) {
                    if let Some(node) = tree.node_by_id(node_id) {
                        passive_effects.apply(node, tree, &mut node_mods);
                        if !conquest.nodes.contains_key(&node_id) {
                            RadiusScale::apply_all(&radius_rules.scales, node, tree, &crate::passive_radius::fine_bases(parser), &mut node_mods);
                        }
                    }
                    if build.game == Game::Poe1 && spec.allocated.contains(&node_id) {
                        node_attributes.insert(node_id, attribute_totals(&node_mods, parser));
                    }
                    mod_db.extend(node_mods.drain(..));
                }
                idx_node += 1;
            }
            let cluster_notables = apply_poe1_cluster_jewels(build, spec, tree, bases, parser, &mut keystones, &mut mod_db);
            let notable_stat = parser.named_multiplier("AllocatedNotable");
            for (_, count) in mastery_counts.iter_mut().filter(|(stat, _)| Some(*stat) == notable_stat) {
                *count += cluster_notables as f64;
            }
            apply_radius_jewels(build, spec, tree, &conquest, &granting, &radius_rules.scales, parser, &mut mod_db);
            if build.game == Game::Poe1 {
                for node in granting.iter().filter(|id| !spec.allocated.contains(id)).filter_map(|&id| tree.node_by_id(id)).filter(|node| node.kind == redux_core::NodeKind::Notable) {
                    let mut mods = parse_wrapped_lines(parser, &conquest.granted_by(node), 200_000 + node.id);
                    radius_rules.apply(node, &conquest, tree, parser, &mut mods);
                    node_attributes.entry(node.id).or_insert_with(|| attribute_totals(&mods, parser));
                }
                apply_attribute_jewels(build, spec, tree, &conquest, &radius_rules, &node_attributes, parser, &mut mod_db);
                apply_plain_jewel_grants(build, tree, &conquest, &granting, &jewel_rule_lines, parser, &mut mod_db);
            }
            if !conquest.nodes.is_empty() {
                let devotion = parser.stats.devotion;
                let total = mod_db.overlay(&[]).sum(ModType::Base, devotion, &EvalContext::default(), &mut NoopBreakdown);
                mastery_counts.push((devotion, total));
                let tribute = parser.stats.tribute;
                let total = mod_db.overlay(&[]).sum(ModType::Base, tribute, &EvalContext::default(), &mut NoopBreakdown);
                mastery_counts.push((tribute, total));
            }
        }

        let can_use_bonded = mod_db
            .overlay(&[])
            .flag(parser.stats.can_use_bonded, &EvalContext::default());

        if let (Some(spec), Some(set), Some(bases)) = (build.active_spec_ref(), build.active_item_set_ref(), bases) {
            let takes_runes = |id: &u32| {
                tree.and_then(|t| t.node_by_id(*id))
                    .is_some_and(|node| node.stats.iter().any(|line| line.contains("tattoo Runes onto your body")))
            };
            if spec.allocated.iter().any(takes_runes) {
                for (slot, name) in &set.body_runes {
                    let place = slot.split(" Rune #").next().unwrap_or(slot).to_ascii_lowercase();
                    let fits = |m: &&redux_data::runes::AugmentMods| m.fits_body && (m.slot == place || m.slot == "armour");
                    let rune = bases.runes.get(name).and_then(|mods| mods.iter().find(fits));
                    for (_, line) in rune.into_iter().flat_map(|m| &m.lines) {
                        mod_db.extend(parser.parse_line(line, 220_000).mods);
                    }
                }
            }
        }

        let mut equipped = build.equipped_items();
        if build.game == Game::Poe2 && !held_effect.wand_beside_bow {
            let class = |item: &Item| bases.and_then(|bases| bases.for_item(item)).map(|base| base.item_class.as_str());
            let holds_bow = |slot: &str| equipped.iter().any(|&(other, item)| other == slot && class(item) == Some("Bow"));
            let bows = ["", " Swap", " Set 3"].map(|hand| (format!("Weapon 2{hand}"), holds_bow(&format!("Weapon 1{hand}"))));
            equipped.retain(|&(slot, item)| class(item) != Some("Wand") || !bows.iter().any(|(off, bow)| *bow && off == slot));
        }
        let jewels = build.active_jewels();
        let first_jewel = equipped.len() - jewels.len();
        let has_third_ring = mod_db.overlay(&[]).flag(parser.stats.additional_ring_slot, &EvalContext::default());
        let can_equip_coins = build.active_spec_ref().is_some_and(|spec| {
            spec.allocated.iter().filter_map(|&id| tree?.node_by_id(id)).any(|node| {
                node.stats.iter().any(|line| line.contains("Prospero's Coins") && line.starts_with("You can equip"))
            })
        });
        let mut active_flasks: Vec<(&str, &Item, Option<&ItemBaseDef>)> = Vec::new();
        let mut ring_mods: [Vec<Modifier>; 3] = Default::default();
        let mut ring1_mods: Vec<Modifier> = Vec::new();
        let mut ring2_mods: Vec<Modifier> = Vec::new();
        let mut reflect_ring1 = false;
        let mut reflect_ring2 = false;
        let mut forbidden_flame_notable: Option<String> = None;
        let mut forbidden_flesh_notable: Option<String> = None;
        let mut amulet_mods: Vec<Modifier> = Vec::new();
        let mut quiver_mods: Vec<Modifier> = Vec::new();
        let mut glove_mods: Vec<Modifier> = Vec::new();
        let mut boot_mods: Vec<Modifier> = Vec::new();
        let mut wand_mods: Vec<Modifier> = Vec::new();
        let mut legacy_lines: Vec<String> = Vec::new();
        let energy_blade = build.game == Game::Poe1
            && skills.is_some_and(|skills| crate::skill_eval::energy_blade_active(build, skills));
        let mut using_shield = false;
        let mut has_weapon2_weapon = false;
        let mut using_two_handed = false;
        let mut using_bow = false;
        let mut using_staff = false;
        let mut using_wand = false;
        let mut no_life_on_body = false;
        let mut affinity_counts: rustc_hash::FxHashMap<redux_mods::StatId, f64> =
            rustc_hash::FxHashMap::default();
        let mut flask_buffs: Vec<(String, Vec<Modifier>)> = Vec::new();
        let flasks_skip_player = equipped
            .iter()
            .flat_map(|(_, item)| item.all_mod_lines())
            .any(|line| line.text.eq_ignore_ascii_case("Flasks do not apply to you"));

        for (equipped_idx, &(slot, item)) in equipped.iter().enumerate() {
            if slot.starts_with("Ring 3") && !has_third_ring || slot.starts_with("Prospero's Coin") && !can_equip_coins {
                continue;
            }
            let effect_scale = match equipped_idx.checked_sub(first_jewel) {
                Some(j) => jewel_effect_scale(build, tree, bases, &jewels, jewels[j].0, item),
                None => socketed_abyss_scale(&equipped, slot),
            };
            let base_def = bases.and_then(|idx| idx.for_item(item));
            if slot.starts_with("Flask") {
                if !flasks_skip_player {
                    active_flasks.push((slot, item, base_def));
                }
                continue;
            }
            if slot.starts_with("Charm") {
                continue;
            }
            if build.game == Game::Poe2
                && !slot.contains("Jewel")
                && !slot.contains("Abyssal")
                && build.active_item_set_ref().and_then(|set| set.slots.get(slot)).is_none_or(|&worn| worn == item.id)
            {
                accumulate_poe2_affinity_tags(item, bases.map(|b| b.affix_tags.as_ref()), &parser.stats, &mut affinity_counts);
            }

            if slot == "Body Armour" {
                no_life_on_body = !crate::gear_state::has_life_line(slot, item);
            }

            if matches!(slot, "Weapon 1" | "Weapon 1 Swap" | "Weapon 1 Set 3") {
                if let Some(b) = base_def {
                    let cls = b.item_class.as_str();
                    if cls == "Bow" {
                        using_bow = true;
                        using_two_handed = true;
                    } else if cls == "Staff" || cls == "Warstaff" || cls == "Quarterstaff" {
                        using_staff = true;
                        using_two_handed = true;
                    } else if cls == "Wand" {
                        using_wand = true;
                    } else if crate::gear_state::is_two_handed(build.game, cls) {
                        using_two_handed = true;
                    }
                }
            }

            let is_armour_item = is_armour_or_shield_slot(slot, base_def, item);
            let is_weapon_item = !is_armour_item && is_weapon_slot(slot, base_def, item);
            let is_shield = matches!(slot, "Weapon 2" | "Weapon 2 Swap" | "Weapon 2 Set 3")
                && (base_def.is_some_and(|b| b.block.is_some()) || item.block.is_some());
            if is_shield {
                using_shield = true;
            } else if matches!(slot, "Weapon 2" | "Weapon 2 Swap" | "Weapon 2 Set 3")
                && base_def.is_some_and(|b| b.attack_rate.is_some())
            {
                has_weapon2_weapon = true;
            }

            let has_local_spirit = base_def.is_some_and(|b| b.spirit.is_some());
            let item_allows_bonded = item.all_mod_lines().any(|l| {
                l.text.to_ascii_lowercase().contains(crate::socketed_augments::IDOL_UNLOCK)
            });

            let mut loc = LocalItemAccum::default();
            let mut w_acc = LocalWeaponAccum::default();
            let mut item_mods_added: Vec<Modifier> = Vec::new();
            let is_ring = matches!(slot, "Ring 1" | "Ring 2" | "Ring 3");
            let is_amulet = slot == "Amulet";
            let is_quiver = base_def.is_some_and(|b| b.item_class == "Quiver");

            let is_focus = base_def.is_some_and(|b| b.item_class == "Focus");
            let merges_first = build.game == Game::Poe2
                && equipped_idx.checked_sub(first_jewel).is_some_and(|j| corrupted_jewel_effect(build, tree, &jewels, jewels[j].0, item) != 0.0);
            let held_scale = match base_def.map(|b| b.item_class.as_str()) {
                Some("Focus") if held_effect.focus != 0.0 => Some(held_effect.focus / 100.0),
                Some("Wand") if held_effect.wand_more != 1.0 => Some(held_effect.wand_more),
                _ if merges_first => Some(effect_scale),
                _ => None,
            };
            let mut held_mods: Vec<Modifier> = Vec::new();
            let replaced_by_energy_blade = energy_blade
                && is_weapon_item
                && matches!(slot, "Weapon 1" | "Weapon 1 Swap" | "Weapon 2" | "Weapon 2 Swap")
                && base_def.is_some_and(|b| b.item_class != "Bow");
            w_acc.no_phys = replaced_by_energy_blade;
            let item_lines: Vec<_> = item.all_mod_lines().filter(|_| !replaced_by_energy_blade).collect();
            let mut l_idx = 0usize;
            while l_idx < item_lines.len() {
                let line = item_lines[l_idx];
                l_idx += 1;
                let idol_unlocked =
                    item_allows_bonded && line.tags.iter().any(|t| t == crate::socketed_augments::OPEN_TO_IDOL_UNLOCK);
                if line.bonded && !can_use_bonded && !idol_unlocked {
                    continue;
                }
                let reworded = cached_wording(line.text.trim());
                let text = reworded.as_deref().unwrap_or(line.text.trim());
                let lower_raw = text.to_ascii_lowercase();
                let text = if let Some(rest) = strip_slot_prefix(text, "left ring slot: ") {
                    if slot == "Ring 1" {
                        rest
                    } else {
                        continue;
                    }
                } else if let Some(rest) = strip_slot_prefix(text, "right ring slot: ") {
                    if slot == "Ring 2" {
                        rest
                    } else {
                        continue;
                    }
                } else {
                    text
                };
                let quality_line = (build.game == Game::Poe1).then(|| per_quality_line(text, item.quality)).flatten();
                let text = quality_line.as_deref().unwrap_or(text);
                let lower_raw = if quality_line.is_some() || text.len() != lower_raw.len() {
                    text.to_ascii_lowercase()
                } else {
                    lower_raw
                };
                if lower_raw == "reflects opposite ring" {
                    if slot == "Ring 1" {
                        reflect_ring2 = true;
                    } else if slot == "Ring 2" {
                        reflect_ring1 = true;
                    }
                    continue;
                }
                if let Some(rest) = lower_raw.strip_prefix("allocates ") {
                    if let Some((notable_part, cond_part)) =
                        rest.split_once(" if you have the matching modifier on forbidden ")
                    {
                        let nname = notable_part.trim().to_string();
                        if cond_part.starts_with("flesh") {
                            forbidden_flame_notable = Some(nname);
                        } else if cond_part.starts_with("flame") {
                            forbidden_flesh_notable = Some(nname);
                        }
                        continue;
                    }
                }
                if let Some(notable_name) = text.strip_prefix("Allocates ") {
                    if let Some((tree, node)) = tree.and_then(|t| Some((t, t.notable_by_name(notable_name)?))) {
                        if granted_passives.insert(node.id) {
                            let lines = conquest.granted_by(node);
                            let mut mods = parse_wrapped_lines(parser, &lines, 200_000 + node.id);
                            passive_effects.apply(node, tree, &mut mods);
                            radius_rules.apply(node, &conquest, tree, parser, &mut mods);
                            mod_db.extend(mods);
                        }
                    }
                    continue;
                }
                if let Some(ks) = tree.and_then(|t| t.keystone_by_name(text)) {
                    let lines = if keystones.take(&ks.stats) { ks.stats.as_slice() } else { &[] };
                    for kline in lines {
                        let parsed = parser.parse_line(kline, 205_000 + ks.id);
                        mod_db.extend(parsed.mods);
                    }
                    continue;
                }
                if let Some(lines) = bases.and_then(|b| b.timeless.keystone_lines(text)) {
                    let lines = if keystones.take(lines) { lines } else { &[] };
                    for line in lines {
                        mod_db.extend(parser.parse_line(line, 100_000 + item.id).mods);
                    }
                    continue;
                }
                if is_armour_item
                    && apply_local_armour_mod(text, is_shield, item.ward.is_some() || base_def.is_some_and(|b| b.ward.is_some()), &mut loc)
                {
                    continue;
                }
                let hand_line = [(" Damage in Main Hand", "Weapon 1"), (" Damage in Off Hand", "Weapon 2")]
                    .into_iter()
                    .find_map(|(suffix, hand)| Some((text.strip_suffix(suffix)?, slot.starts_with(hand))));
                if let Some((added, in_this_hand)) = hand_line {
                    if in_this_hand {
                        apply_local_weapon_mod(&format!("{added} Damage"), &mut w_acc);
                    }
                    continue;
                }
                if is_weapon_item && apply_local_weapon_mod(text, &mut w_acc) {
                    continue;
                }
                if has_local_spirit && apply_local_spirit_mod(text, &mut loc) {
                    continue;
                }
                let certain = !text.contains("% chance to count");
                if let Some(grounds) = text.split_once("as being boosted by ").map(|(_, g)| g).filter(|_| certain) {
                    let grounds = grounds.trim_end_matches(" Ground").replace(" and ", " ");
                    for ground in grounds.split(',') {
                        let line = format!("as being boosted by {} Ground", ground.trim());
                        mod_db.extend(parser.parse_line(&line, 100_000 + item.id).mods);
                    }
                    continue;
                }
                let generic_hand = parser.cond_id("{Hand}Attack");
                let slot_hand = if slot.starts_with("Weapon 1") {
                    parser.cond_id("MainHandAttack")
                } else if slot.starts_with("Weapon 2") {
                    Some(parser.conds.off_hand_attack)
                } else {
                    None
                };
                let lower_text = text.to_ascii_lowercase();
                let only_in = |hand: &str| ["when", "while"].iter().any(|word| lower_text.ends_with(&format!(" {word} in {hand}")));
                if only_in("main hand") && !slot.starts_with("Weapon 1") || only_in("off hand") && !slot.starts_with("Weapon 2") {
                    continue;
                }
                let (parse_target, socket_mult) = if let Some(prefix) = lower_text
                    .strip_suffix(" per socket filled")
                    .or_else(|| lower_text.strip_suffix(" per socket filled."))
                {
                    let filled = if !item.runes.is_empty() {
                        item.runes.iter().filter(|rune| *rune != "None").count()
                    } else {
                        item.sockets
                            .split(|c: char| c.is_whitespace() || c == '-')
                            .filter(|t| *t == "S")
                            .count()
                    };
                    (prefix, filled as f64)
                } else if let Some((line, influence)) = lower_text.split_once(" if your opposite ring is a") {
                    let other = if slot == "Ring 1" { "Ring 2" } else { "Ring 1" };
                    let kind = influence.trim_start_matches("n ").trim().trim_end_matches(" item");
                    let matches =
                        build.equipped_items().iter().any(|(s, i)| *s == other && crate::gear_state::has_influence(i, &[kind]));
                    (line, if matches { 1.0 } else { 0.0 })
                } else {
                    (text, 1.0)
                };
                if socket_mult == 0.0 {
                    continue;
                }
                if build.game == Game::Poe1
                    && shares_only_with_allies(&lower_text)
                {
                    let shared = parser.parse_line(&format!("{ALLY_LINE}{lower_text}"), 100_000 + item.id).mods;
                    mod_db.extend(shared.into_iter().filter(|m| m.stat.minion_stat().is_some()));
                    continue;
                }
                let mut parsed = parser.parse_line(parse_target, 100_000 + item.id);
                if !parser.knows(parse_target, &parsed) && lower_raw != line.text.trim().to_ascii_lowercase() {
                    parsed = parser.parse_line(line.text.trim(), 100_000 + item.id);
                }
                if socket_mult == 1.0 && !parser.knows(parse_target, &parsed) && !parser.knows(line.text.trim(), &parsed) && l_idx < item_lines.len() {
                    let joined = format!("{} {}", text, item_lines[l_idx].text.trim());
                    let joined_parsed = parser.parse_line(&joined, 100_000 + item.id);
                    let next = item_lines[l_idx].text.trim();
                    let stands_alone = || parser.knows(next, &parser.parse_line(next, 0));
                    if parser.any_counts(&joined_parsed.mods) && !stands_alone() {
                        parsed = joined_parsed;
                        l_idx += 1;
                    }
                }
                for mut m in parsed.mods {
                    count_own_sockets(&mut m, parser, item);
                    if build.game == Game::Poe1 {
                        count_own_gems(&mut m, parser, build, skills, item, slot);
                    }
                    if !count_own_jewels(&mut m, parser, &equipped, slot) || !crate::gear_state::other_items_allow(&mut m, parser, &equipped, slot) {
                        continue;
                    }
                    if let (Some(generic), Some(hand)) = (generic_hand, slot_hand) {
                        for tag in &mut m.tags {
                            if let ModTag::Condition { id, .. } = tag {
                                if *id == generic {
                                    *id = hand;
                                }
                            }
                        }
                    }
                    if let Some(id) = slot_hand.filter(|_| m.stat == parser.stats.weapon_max_light_pct_of_es) {
                        m.tags.push(ModTag::Condition { id, neg: false });
                    }
                    if let Some(id) = slot_hand
                        .filter(|_| is_weapon_item && !lower_text.contains("global") && is_hand_local(&m, parser, build.game)) {
                        m.tags.push(ModTag::Condition { id, neg: false });
                    }
                    if socket_mult > 1.0 && matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                        m.value *= socket_mult;
                    }
                    if effect_scale != 1.0 && !merges_first && matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                        m.value = scale_mod_value(parser, &m, effect_scale);
                    }
                    if is_ring || is_amulet || is_quiver || matches!(slot, "Gloves" | "Boots") {
                        item_mods_added.push(m.clone());
                    }
                    if held_scale.is_some() {
                        held_mods.push(m);
                    } else {
                        mod_db.add(m);
                    }
                }
            }
            if let Some(change) = held_scale {
                for mut m in sum_alike(held_mods, parser) {
                    if matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                        let share = scale_mod_value(parser, &m, change);
                        m.value = if is_focus { m.value + share } else { share };
                    }
                    mod_db.add(m);
                }
            }
            if is_ring {
                if slot == "Ring 1" {
                    ring1_mods.extend(item_mods_added.iter().cloned());
                } else if slot == "Ring 2" {
                    ring2_mods.extend(item_mods_added.iter().cloned());
                }
                let worn = ["Ring 1", "Ring 2"].iter().position(|ring| *ring == slot).unwrap_or(2);
                ring_mods[worn].extend(item_mods_added);
            } else if is_amulet {
                amulet_mods.extend(item_mods_added);
            } else if is_quiver {
                quiver_mods.extend(item_mods_added);
            } else if slot == "Gloves" {
                glove_mods = item_mods_added;
            } else if slot == "Boots" {
                boot_mods = item_mods_added;
            } else if is_weapon_item && base_def.is_some_and(|b| b.item_class == "Wand") {
                wand_mods.extend(item_mods_added);
            }

            let mut item_def = SlotDefence::default();
            if is_armour_item {
                if let Some(b) = base_def.filter(|b| {
                    b.armour.is_some()
                        || b.evasion.is_some()
                        || b.energy_shield.is_some()
                        || b.block.is_some()
                        || loc.evasion_per_level + loc.es_per_level > 0.0
                }) {
                    let qual = if loc.no_quality_defences { 1.0 } else { 1.0 + item.quality as f64 / 100.0 };
                    let base_arm = interp_base(b.armour, item.armour_percentile);
                    let base_eva = interp_base(b.evasion, item.evasion_percentile);
                    let base_es = if without_energy_shield(build.game).contains(&item.name.as_str()) {
                        0.0
                    } else {
                        interp_base(b.energy_shield, item.es_percentile)
                    };

                    let arm_flat = base_arm + loc.armour_flat;
                    if arm_flat > 0.0 {
                        item_def.armour =
                            (arm_flat * (1.0 + loc.armour_inc / 100.0).max(0.0) * qual).round();
                    }
                    let eva_flat = base_eva + loc.evasion_flat + (loc.evasion_per_level * build.level as f64).floor();
                    if eva_flat > 0.0 {
                        item_def.evasion =
                            local_defence(build.game, eva_flat, loc.evasion_inc, qual);
                    }
                    let es_flat = base_es + loc.es_flat + (loc.es_per_level * build.level as f64).floor();
                    if es_flat > 0.0 {
                        item_def.energy_shield =
                            local_defence(build.game, es_flat, loc.es_inc, qual);
                    }
                    if let Some(blk) = b.block {
                        let b_total = ((blk as f64 + loc.block_flat)
                            * (1.0 + loc.block_inc / 100.0).max(0.0))
                        .floor();
                        let no_block = item.all_mod_lines().any(|line| line.text.trim() == "No Chance to Block");
                        gear_block += if no_block { 0.0 } else { b_total.max(0.0) };
                    }
                    movement_penalty += b.movement_penalty;
                } else {
                    item_def.armour = item.armour.unwrap_or(0.0);
                    item_def.evasion = item.evasion.unwrap_or(0.0);
                    item_def.energy_shield = item.energy_shield.unwrap_or(0.0);
                    if let Some(blk) = item.block {
                        gear_block += blk;
                    }
                }
            } else {
                item_def.armour = item.armour.unwrap_or(0.0);
                item_def.evasion = item.evasion.unwrap_or(0.0);
                item_def.energy_shield = item.energy_shield.unwrap_or(0.0);
                if let Some(blk) = item.block {
                    gear_block += blk;
                }
            }

            let target = match slot {
                "Body Armour" => &mut body_def,
                "Helmet" => &mut helmet_def,
                "Gloves" => &mut gloves_def,
                "Boots" => &mut boots_def,
                "Weapon 2" | "Weapon 2 Swap" | "Weapon 2 Set 3" => &mut shield_def,
                _ => &mut other_def,
            };
            target.armour += item_def.armour;
            target.evasion += item_def.evasion;
            target.energy_shield += item_def.energy_shield;

            match base_def.filter(|_| build.game == Game::Poe2 && is_armour_item) {
                Some(base) => {
                    let flat = base.ward.unwrap_or(0.0) + loc.ward_flat + (loc.ward_per_level * build.level as f64).floor();
                    let quality = if loc.no_quality_defences { 1.0 } else { 1.0 + item.quality as f64 / 100.0 };
                    gear_ward += (flat * (1.0 + loc.ward_inc / 100.0) * quality).round();
                }
                None => {
                    let ward = item.ward.unwrap_or(0.0);
                    gear_ward += ward;
                    if slot.starts_with("Weapon 2") {
                        shield_ward += ward;
                    }
                }
            }
            if let Some(sp) = base_def.and_then(|b| b.spirit) {
                if !item.all_mod_lines().any(|line| line.text.eq_ignore_ascii_case("Has no Spirit")) {
                    gear_spirit += ((sp + loc.spirit_flat) * (1.0 + loc.spirit_inc / 100.0).max(0.0)).round();
                }
            } else if let Some(sp) = item.spirit {
                gear_spirit += sp;
            }

            if build.game == Game::Poe2 && item.all_mod_lines().any(|line| line.text.trim().starts_with("Legacy of ")) {
                legacy_lines.extend(item.all_mod_lines().map(|line| line.text.trim().to_string()));
            }

            if matches!(slot, "Weapon 1" | "Weapon 1 Swap" | "Weapon 1 Set 3") && is_weapon_item {
                let w = finalize_weapon(build.game, item, base_def, &w_acc);
                weapon_skill.base_phys_min = w.phys_min;
                weapon_skill.base_phys_max = w.phys_max;
                weapon_skill.base_fire_min = w.fire_min;
                weapon_skill.base_fire_max = w.fire_max;
                weapon_skill.base_cold_min = w.cold_min;
                weapon_skill.base_cold_max = w.cold_max;
                weapon_skill.base_lightning_min = w.lightning_min;
                weapon_skill.base_lightning_max = w.lightning_max;
                weapon_skill.base_chaos_min = w.chaos_min;
                weapon_skill.base_chaos_max = w.chaos_max;
                weapon_skill.base_crit_chance = w.crit_chance;
                weapon_skill.base_speed = w.attack_rate;
                main_weapon = Some(w);
            } else if matches!(slot, "Weapon 2" | "Weapon 2 Swap" | "Weapon 2 Set 3")
                && is_weapon_item
                && !is_shield
            {
                offhand_weapon = Some((
                    finalize_weapon(build.game, item, base_def, &w_acc),
                    base_def.map_or("", |b| b.item_class.as_str()),
                ));
            }
        }

        if reflect_ring1 {
            ring_mods[1].extend(ring1_mods.iter().cloned());
            mod_db.extend(ring1_mods);
        }
        if reflect_ring2 {
            ring_mods[0].extend(ring2_mods.iter().cloned());
            mod_db.extend(ring2_mods);
        }
        if let (Some(fl), Some(fs)) = (forbidden_flame_notable, forbidden_flesh_notable) {
            if fl.eq_ignore_ascii_case(&fs) {
                if let Some(node) = tree.and_then(|t| t.ascendancy_notable_by_name(&fl)) {
                    for nline in &node.stats {
                        let parsed = parser.parse_line(nline, 210_000 + node.id);
                        mod_db.extend(parsed.mods);
                    }
                }
            }
        }

        let dual_wielding = has_weapon2_weapon;
        let mut ctx = EvalContext::with_flags(weapon_skill.flags, weapon_skill.keyword_flags);
        for (stat, count) in mastery_counts {
            ctx.set_stat_value(stat, count);
        }
        crate::gear_state::apply_gear_state(build, bases, parser, &mut ctx);
        for stat in [parser.stats.consumed_power_charge_effect, parser.stats.consumed_frenzy_charge_effect] {
            ctx.set_stat_value(stat, 100.0);
        }
        set_repeat_condition(build, parser, &mut ctx);
        ctx.set_condition(parser.conds.using_shield, using_shield);
        ctx.set_condition(parser.conds.dual_wielding, dual_wielding);
        ctx.set_condition(parser.conds.using_shield_or_dw, using_shield || dual_wielding);
        ctx.set_condition(parser.conds.using_two_handed, using_two_handed);
        ctx.set_condition(parser.conds.using_bow, using_bow);
        ctx.set_condition(parser.conds.using_staff, using_staff);
        ctx.set_condition(parser.conds.using_wand, using_wand);
        if build.game == Game::Poe2 {
            ctx.set_condition(parser.conds.using_flask, !active_flasks.is_empty());
            let holds = |amount: fn(&ItemBaseDef) -> f64| {
                active_flasks.iter().any(|(_, _, base)| base.is_some_and(|base| amount(base) > 0.0))
            };
            let kinds =
                [("UsingLifeFlask", holds(|base| base.flask_life)), ("UsingManaFlask", holds(|base| base.flask_mana))];
            for (name, used) in kinds {
                if let Some(cond) = parser.cond_id(name).filter(|_| used) {
                    ctx.set_condition(cond, true);
                }
            }
            if let Some(cond) = parser.cond_id(&format!("WeaponSet{}", build.active_weapon_set())) {
                ctx.set_condition(cond, true);
            }
        }
        ctx.set_condition(parser.conds.no_life_on_body_armour, no_life_on_body);
        for (st, count) in affinity_counts {
            ctx.set_stat_value(st, count);
        }

        let boss_kind = BossKind::chosen(build);
        let mut enemy = EnemyConfig::for_boss(rules, boss_kind, chosen_enemy_level(build), build.level);
        let mut combat = CombatConfig {
            dual_wielding,
            options: CombatOptions::configured(build, parser),
            ..CombatConfig::default()
        };
        let mut resist_penalty = rules.default_resist_penalty;
        let mut chaos_resist_penalty = rules.default_chaos_resist_penalty;

        if let Some(cs) = build.active_config_set_ref() {
            for blk in &cs.custom_mods {
                if !blk.enabled {
                    continue;
                }
                for line in blk.text.lines() {
                    let text = line.trim();
                    let granted = text.strip_prefix("Allocates ").and_then(|name| Some((tree?, tree?.notable_by_name(name)?)));
                    if let Some((tree, node)) = granted {
                        if granted_passives.insert(node.id) {
                            let lines = conquest.granted_by(node);
                            let mut mods = parse_wrapped_lines(parser, &lines, 200_000 + node.id);
                            passive_effects.apply(node, tree, &mut mods);
                            radius_rules.apply(node, &conquest, tree, parser, &mut mods);
                            mod_db.extend(mods);
                        }
                        continue;
                    }
                    if let Some(keystone) = tree.and_then(|t| t.keystone_by_name(text)) {
                        let lines = if keystones.take(&keystone.stats) { keystone.stats.as_slice() } else { &[] };
                        for line in lines {
                            mod_db.extend(parser.parse_line(line, 205_000 + keystone.id).mods);
                        }
                        continue;
                    }
                    if let Some(lines) = bases.and_then(|b| b.timeless.keystone_lines(text)) {
                        let lines = if keystones.take(lines) { lines } else { &[] };
                        for line in lines {
                            mod_db.extend(parser.parse_line(line, 205_000).mods);
                        }
                        continue;
                    }
                    if build.game == Game::Poe2 && text.starts_with("Legacy of ") {
                        legacy_lines.push(text.to_string());
                    }
                    let mut parsed = parser.parse_line(line, 900_000);
                    let lower = text.to_ascii_lowercase();
                    let only_allies = shares_only_with_allies(&lower) && build.game == Game::Poe1;
                    if only_allies {
                        parsed = parser.parse_line(&format!("{ALLY_LINE}{lower}"), 900_000);
                        if !parser.knows(&format!("{ALLY_LINE}{lower}"), &parsed) {
                            parsed = parser.parse_line(&format!("you and {lower}"), 900_000);
                        }
                    }
                    mod_db.extend(parsed.mods.into_iter().filter(|m| !only_allies || m.stat.minion_stat().is_some()));
                }
            }
            if let Some((skill, uber)) = chosen_boss_skill(build, bases, boss_kind) {
                enemy.use_boss_skill(skill, uber, boss_damage_roll(build), rules.monster_damage(enemy.level));
                if uber && matches!(cs.inputs.get("presetBossSkills"), Some(ConfigValue::String(name)) if name == "Atziri Flameblast") {
                    mod_db.add(Modifier::new(parser.stats.enemy_damage, ModType::Inc, 60.0).with_source(BOSS_SOURCE));
                }
            }
            if boss_kind == BossKind::Uber {
                mod_db.add(Modifier::new(parser.stats.enemy_damage_taken, ModType::More, -70.0).with_source(BOSS_SOURCE));
            }
            if let Some(percent) = crate::skill_eval::config_choice(build, "deliriousPercentage").and_then(|p| p.strip_suffix("Percent")?.parse::<f64>().ok()) {
                mod_db.add(Modifier::new(parser.stats.enemy_damage_taken, ModType::More, -0.8 * percent).with_source(BOSS_SOURCE + 1));
                mod_db.add(Modifier::new(parser.stats.enemy_damage, ModType::Inc, 0.3 * percent).with_source(BOSS_SOURCE + 1));
            }
            if let Some(cond) = parser.cond_id("UsingLifeFlask") {
                if mod_db.overlay(&[]).flag(parser.stats.no_life_outside_leech, &ctx) {
                    ctx.set_condition(cond, false);
                }
            }
            apply_config_map(
                &cs.placeholders,
                rules,
                false,
                false,
                &mut ctx,
                &mut enemy,
                &mut combat,
                &mut resist_penalty,
                &mut chaos_resist_penalty,
                parser,
            );
            apply_config_map(
                &cs.inputs,
                rules,
                true,
                true,
                &mut ctx,
                &mut enemy,
                &mut combat,
                &mut resist_penalty,
                &mut chaos_resist_penalty,
                parser,
            );
            if let Some(kind) = chosen_boss_skill(build, bases, boss_kind).and_then(|(skill, _)| skill.text("DamageType")) {
                combat.incoming_hits = crate::survival::IncomingHits::from_option(kind);
            }
        }

        active_flasks.sort_by_key(|&(slot, ..)| slot);

        if let Some(stat) = parser.named_multiplier("MergedFragments") {
            ctx.set_stat_value(stat, 1.0);
        }
        for name in ["Effective", "Combat", "Buffed"] {
            if let Some(id) = parser.cond_id(name) {
                ctx.set_condition(id, true);
            }
        }
        if ctx.condition(parser.conds.enemy_ignited) {
            ctx.set_condition(parser.conds.enemy_burning, true);
        }
        apply_config_targets(build, parser, &mut ctx);
        forget_missing_flasks(build, parser, &mut ctx);
        if let Some(doubled) = parser.named_multiplier("ArmourDoubled") {
            ctx.set_stat_value(doubled, 1.0);
        }
        ctx.set_condition(parser.conds.blood_stance, !ctx.condition(parser.conds.sand_stance));

        if enemy.is_boss {
            ctx.set_condition(parser.conds.enemy_rare_or_unique, true);
        }
        if let Some(id) = parser.cond_id("EnemyUnique") {
            ctx.set_condition(id, enemy.is_boss);
        }
        if let Some(id) = parser.cond_id("EnemyPinnacleBoss") {
            ctx.set_condition(id, matches!(boss_kind, BossKind::Pinnacle | BossKind::Uber));
        }

        if let Some(stat) = parser.named_multiplier("LifeFlaskRecovery") {
            let life = |(_, flask, base): &(&str, &Item, Option<&ItemBaseDef>)| {
                base.map_or(0.0, |base| base.flask_life * local_recovery(flask))
            };
            ctx.set_stat_value(stat, active_flasks.iter().map(life).fold(0.0, f64::max));
        }
        for &(slot, flask, base) in &active_flasks {
            let Some(base) = base else { continue };
            for (kind, amount) in [("Life", base.flask_life), ("Mana", base.flask_mana)] {
                let var = format!("{kind}{}MaxCharges", slot.replace(' ', ""));
                if let Some(stat) = parser.named_multiplier(&var).filter(|_| amount > 0.0) {
                    ctx.set_stat_value(stat, max_flask_charges(flask, base));
                }
            }
        }
        let mut max_life_flask_recovery = 0.0f64;
        let mut recovery_flasks: Vec<RecoveryFlask> = Vec::new();
        apply_embraced_madness(build, parser, &ctx, &mut mod_db);
        apply_damage_to_aura_effect(parser, &ctx, &mut mod_db);
        let has_genius = parser.condition_flag("Condition:CanHaveAlchemistGenius").is_some_and(|flag| mod_db.overlay(&[]).flag(flag, &ctx));
        if has_genius && crate::skill_eval::config_checked(build, "buffAlchemistsGenius") {
            let on_self = mod_db.overlay(&[]).sum(ModType::Inc, parser.stats.buff_effect_on_self, &ctx, &mut NoopBreakdown);
            for (stat, amount) in [(parser.stats.flask_effect, 10.0), (parser.stats.flask_charges_gained, 20.0)] {
                let bonus = (amount * (1.0 + on_self / 100.0)).floor();
                mod_db.add(Modifier::new(stat, ModType::Inc, bonus).with_source(390_008));
            }
        }
        if crate::skill_eval::config_checked(build, "buffLifetap") {
            mod_db.add(Modifier::new(parser.stats.flask_life_recovery, ModType::Inc, 20.0).with_source(900_000));
        }
        if !active_flasks.is_empty() {
            let global_flask_inc = mod_db.overlay(&[]).sum(
                ModType::Inc,
                parser.stats.flask_effect,
                &ctx,
                &mut NoopBreakdown,
            );
            let utility_disabled = mod_db
                .overlay(&[])
                .flag(parser.stats.utility_flasks_disabled, &EvalContext::default());
            if utility_disabled {
                let recovery_flask = active_flasks.iter().any(|(_, f, _)| {
                    recovers(f) && (build.game == Game::Poe2 || !crate::gear_state::recovers_instantly(f))
                });
                ctx.set_condition(parser.conds.using_flask, recovery_flask);
            }
            let gear = mod_db.overlay(&[]);
            let global_tincture_inc = gear.sum(ModType::Inc, parser.stats.tincture_effect, &ctx, &mut NoopBreakdown);
            let magic_flask_inc =
                gear.sum(ModType::Inc, parser.stats.flask_effect_magic_utility, &ctx, &mut NoopBreakdown);
            let magic_tincture_inc = gear.sum(ModType::Inc, parser.stats.tincture_effect_magic, &ctx, &mut NoopBreakdown);
            let mut tinctures_left = 1.0 + gear.sum(ModType::Base, parser.stats.tincture_limit, &ctx, &mut NoopBreakdown);
            let mana_burn_possible = parser.cond_id("ManaBurnPossible");
            let fine_bases = crate::passive_radius::fine_bases(parser);
            let enemy_taken = [parser.resolve_pob_stat("Enemy:DamageTaken", None), parser.resolve_pob_stat("Enemy:DamageTakenConsecratedGround", None)].concat();
            let tinctures_reach_ranged = gear.flag(parser.stats.tincture_ranged_weapons, &ctx);
            if build.game == Game::Poe2 {
                let guards = active_flasks.iter().filter_map(|(_, flask, def)| flask_guard(flask, (*def)?, &gear, &parser.stats, &ctx));
                let guards: Vec<Modifier> = guards.flatten().collect();
                mod_db.extend(guards);
            }
            let on_minions = |name: &str| build.game == Game::Poe1 && mod_db.overlay(&[]).flag(parser.extra_stat(name), &ctx);
            let (all_reach_minions, quicksilver_reaches_minions) =
                (on_minions("FlasksApplyToMinion"), on_minions("QuickSilverAppliesToAllies"));
            for (_, flask, base_def) in active_flasks {
                if utility_disabled && !recovers(flask) && base_def.is_none_or(|b| b.item_class != "Tincture") {
                    continue;
                }
                if let Some(life) = base_def.map(|base| base.flask_life).filter(|life| *life > 0.0) {
                    max_life_flask_recovery = max_life_flask_recovery.max(life * local_recovery(flask));
                    ctx.set_stat_value(parser.stats.life_flask_recovery, max_life_flask_recovery);
                }
                let is_tincture = base_def.is_some_and(|b| b.item_class == "Tincture");
                if is_tincture {
                    if tinctures_left <= 0.0 {
                        continue;
                    }
                    tinctures_left -= 1.0;
                }
                let mut local_effect_inc = 0.0f64;
                let mut buff_lines: Vec<String> = Vec::new();
                if let Some(b) = base_def {
                    buff_lines.extend(b.flask_buffs.iter().cloned());
                }
                let base_lines = buff_lines.len();
                for line in flask.all_mod_lines() {
                    let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
                    let (norm, nums) = normalize_numbers(&lower);
                    if ["increased", "reduced", "more", "less"].iter().any(|kind| norm == format!("#% {kind} duration")) {
                        continue;
                    }
                    if recovers(flask) && crate::flask_recovery::is_local(&lower) {
                        continue;
                    }
                    if is_tincture && norm == "#% increased cooldown recovery rate" {
                        continue;
                    }
                    if norm == "#% increased effect" {
                        if let Some(&v) = nums.first() {
                            local_effect_inc += v;
                            continue;
                        }
                    } else if norm == "#% reduced effect" {
                        if let Some(&v) = nums.first() {
                            local_effect_inc -= v;
                            continue;
                        }
                    }
                    let stripped = line
                        .text
                        .trim()
                        .strip_suffix(" during Effect")
                        .or_else(|| line.text.trim().strip_suffix(" during effect"))
                        .unwrap_or(line.text.trim());
                    match tree.and_then(|t| t.keystone_by_name(stripped)) {
                        Some(keystone) => {
                            let lines = if keystones.take(&keystone.stats) { keystone.stats.as_slice() } else { &[] };
                            for stat in lines {
                                mod_db.extend(parser.parse_line(stat, 150_000 + flask.id).mods);
                            }
                        }
                        None => buff_lines.push(stripped.to_string()),
                    }
                }
                let scale = if is_tincture {
                    let magic_inc = if flask.rarity == redux_core::ItemRarity::Magic { magic_tincture_inc } else { 0.0 };
                    (((1.0 + (local_effect_inc + global_tincture_inc + magic_inc) / 100.0).max(0.0)
                        * (1.0 + flask.quality as f64 / 100.0))
                        * 100.0)
                        .floor()
                        / 100.0
                } else {
                    let magic = build.game == Game::Poe1
                        && flask.rarity == redux_core::ItemRarity::Magic
                        && !recovers(flask);
                    let magic_inc = if magic { magic_flask_inc } else { 0.0 };
                    (1.0 + (local_effect_inc + global_flask_inc + magic_inc) / 100.0).max(0.0)
                };
                let amount = local_recovery(flask);
                recovery_flasks.extend(base_def.and_then(|base| RecoveryFlask::new(flask, base, amount, scale, global_flask_inc)));
                let mut flask_mods: Vec<Modifier> = Vec::new();
                let of_flask = ["FlaskChargesGained", "FlaskChargesUsed", "TinctureManaBurnRate", "TinctureCooldownRecovery"]
                    .map(|name| parser.resolve_pob_stat(name, None));
                let mut base_mods = 0;
                for (line_no, bline) in buff_lines.iter().enumerate() {
                    let mods_of = |line: &str| {
                        let mut mods = parser.parse_line(line, 150_000 + flask.id).mods;
                        mods.retain(|m| !parser.is_only_noted(m.stat));
                        mods
                    };
                    let mut mods = mods_of(bline);
                    if mods.is_empty() {
                        mods = mods_of(&format!("{bline} during Effect"));
                    }
                    for mut m in mods {
                        if of_flask.iter().any(|stats| stats.contains(&m.stat)) {
                            continue;
                        }
                        if m.stat == parser.stats.onslaught_flag {
                            ctx.set_condition(parser.conds.onslaught, true);
                            flask_onslaught_scale = Some(flask_onslaught_scale.map_or(scale, |other| other.max(scale)));
                            continue;
                        }
                        if matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                            let digits = fine_bases.iter().find(|(stat, _)| m.ty == ModType::Base && *stat == m.stat);
                            m.value = crate::passive_radius::scaled(m.value, scale, digits.map(|(_, digits)| *digits));
                        }
                        if let Some(id) = mana_burn_possible.filter(|_| is_tincture) {
                            m = m.with_tag(redux_mods::ModTag::Condition { id, neg: false });
                        }
                        if is_tincture && tinctures_reach_ranged && m.flags.contains(ModFlags::WEAPON_MELEE) {
                            let mut ranged = m.clone();
                            ranged.flags = (ranged.flags - ModFlags::WEAPON_MELEE) | ModFlags::WEAPON_RANGED;
                            flask_mods.push(ranged);
                        }
                        flask_mods.push(m);
                    }
                    if line_no < base_lines {
                        base_mods = flask_mods.len();
                    }
                }
                let own_mods = flask_mods.split_off(base_mods);
                let own_key = if flask.rarity.is_unique() {
                    flask.name.clone()
                } else {
                    let gains_charges = flask.all_mod_lines().any(|line| line.text.contains("chance to gain a Flask Charge when you deal"));
                    format!("{}{gains_charges}", effect_key(&own_mods))
                };
                let base_key = base_def.map_or(&flask.base_name, |b| &b.name);
                let reaches_minions =
                    !is_tincture && (all_reach_minions || quicksilver_reaches_minions && base_key == "Quicksilver Flask");
                for (key, mut mods) in [(base_key.clone(), flask_mods), (own_key, own_mods)] {
                    // PoB never merges what a flask does to enemies, so the same flask twice counts twice.
                    let (on_enemies, own): (Vec<Modifier>, Vec<Modifier>) = mods.into_iter().partition(|m| enemy_taken.contains(&m.stat));
                    mod_db.extend(on_enemies);
                    mods = own;
                    if reaches_minions {
                        let shared: Vec<Modifier> = mods.iter().cloned().map(Modifier::on_minion).collect();
                        mods.extend(shared);
                    }
                    merge_strongest(&mut flask_buffs, key, mods);
                }
            }
        }

        for (_, mods) in flask_buffs {
            mod_db.extend(mods);
        }

        apply_poe2_mageblood_legacies(&legacy_lines, parser, &mut mod_db);
        if build.game == Game::Poe2 {
            apply_charm_buffs(&equipped, bases, parser, &mut ctx, &mut mod_db);
        }

        let gear = mod_db.overlay(&[]);
        let requirements = [parser.stats.attribute_requirements, parser.stats.item_attribute_requirements];
        let requirement_inc: f64 =
            requirements.iter().map(|&stat| gear.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown)).sum();
        let requirement_more: f64 =
            requirements.iter().map(|&stat| gear.more(stat, &ctx, &mut NoopBreakdown)).product();
        for slot in ["Helmet", "Gloves", "Boots"] {
            if let Some(stat) = parser.named_multiplier(&format!("StrRequirementsOn{slot}")) {
                let needed = ctx.stat_value(stat) * (1.0 + requirement_inc / 100.0) * requirement_more;
                ctx.set_stat_value(stat, needed.floor());
            }
        }
        let bonus = |stat| gear.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown);
        let both_rings = bonus(parser.stats.ring_bonus_effect);
        let rings = parser.stats.each_ring_bonus_effect.map(|stat| both_rings + bonus(stat));
        let separate_pools = if build.game == Game::Poe2 { 3..5 } else { 0..0 };
        let mut pools: Vec<(f64, Vec<Modifier>)> = rings.into_iter().zip(ring_mods).collect();
        for (stat, mods) in [
            (parser.stats.amulet_bonus_effect, amulet_mods),
            (parser.stats.quiver_bonus_effect, quiver_mods),
            (parser.stats.glove_bonus_effect, glove_mods),
            (parser.stats.boot_bonus_effect, boot_mods),
        ] {
            pools.push((bonus(stat), mods));
        }
        let wand_effect = (1.0 + bonus(parser.stats.wand_bonus_effect) / 100.0)
            * gear.more(parser.stats.wand_bonus_effect, &ctx, &mut NoopBreakdown);
        pools.push(((wand_effect - 1.0) * 100.0, wand_mods));
        if gear.flag(parser.stats.hulking_form, &ctx) {
            for (name, ty, value, flags) in [
                ("Life", ModType::Inc, 7.0, ModFlags::empty()),
                ("DamageGainAsPhysical", ModType::Base, 10.0, ModFlags::empty()),
                ("AreaOfEffect", ModType::Inc, 10.0, ModFlags::ATTACK),
            ] {
                for stat in parser.resolve_pob_stat(name, None) {
                    mod_db.add(Modifier::new(stat, ty, value).with_flags(flags, KeywordFlags::empty()));
                }
            }
        }
        for (index, (effect, mods)) in pools.into_iter().enumerate() {
            if effect == 0.0 {
                continue;
            }
            let mods = if separate_pools.contains(&index) {
                mods
            } else {
                sum_alike(mods, parser)
            };
            let adds_share = matches!(index, 5 | 6);
            // PoB subtracts after adding, and the last bit decides a floor.
            let share = if adds_share { (1.0 + effect / 100.0) - 1.0 } else { effect / 100.0 };
            for mut m in mods {
                if matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                    m.value = if m.ty == ModType::More {
                        let scaled = if adds_share { m.value + scale_mod_value(parser, &m, share) } else { scale_mod_value(parser, &m, 1.0 + share) };
                        ((100.0 + scaled) / (100.0 + m.value) - 1.0) * 100.0
                    } else {
                        scale_mod_value(parser, &m, share)
                    };
                    if build.game == Game::Poe2 {
                        m.source_id = redux_mods::store::BONUS_EFFECT_SOURCE;
                    }
                    mod_db.add(m);
                }
            }
        }

        let s = parser.stats;
        let regen_share = mod_db.slice(s.light_radius_applies_to_life_regen).iter().map(|m| m.value / 100.0).fold(0.0, f64::max);
        for (flag, target, share, ailment) in [
            (s.light_radius_applies_to_life_regen, s.life_regen, regen_share, KeywordFlags::empty()),
            (s.light_radius_applies_to_damage, s.damage, 1.0, KeywordFlags::empty()),
            (s.light_radius_applies_to_accuracy, s.accuracy, 1.0, KeywordFlags::empty()),
            (s.light_radius_applies_to_area, s.area_of_effect, 0.5, KeywordFlags::empty()),
            (s.light_radius_applies_to_ignite, s.ailment_magnitude, 1.0, KeywordFlags::IGNITE),
        ] {
            if mod_db.overlay(&[]).flag(flag, &ctx) || (target == s.life_regen && share > 0.0) {
                let converted: Vec<Modifier> = mod_db
                    .slice(s.light_radius)
                    .iter()
                    .filter(|m| m.ty == ModType::Inc)
                    .map(|m| Modifier {
                        stat: target,
                        value: (m.value * share).floor(),
                        keyword_flags: m.keyword_flags | ailment,
                        ..m.clone()
                    })
                    .collect();
                mod_db.extend(converted);
            }
        }
        set_repeat_condition(build, parser, &mut ctx);
        if build.game == Game::Poe2 {
            let minimum = 5.0
                + mod_db.overlay(&[]).sum(
                    ModType::Base,
                    parser.stats.surrounded_minimum,
                    &ctx,
                    &mut NoopBreakdown,
                );
            if let Some(cond) = parser.cond_id("Surrounded") {
                if minimum <= 1.0 {
                    ctx.set_condition(cond, true);
                }
            }
            let hands_empty = !build
                .equipped_items()
                .iter()
                .any(|(slot, _)| slot.starts_with("Weapon"));
            let has_keystone = tree.is_some_and(|t| {
                t.keystone_by_name("Hollow Palm Technique")
                    .is_some_and(|n| build.active_spec_ref().is_some_and(|s| s.allocated.contains(&n.id)))
            });
            if let Some(cond) = parser.cond_id("HollowPalm") {
                if has_keystone && hands_empty {
                    ctx.set_condition(cond, true);
                }
            }
        }
        let mut all_attributes = 0.0;
        for (held, stat, flat) in [
            (parser.stats.granted_req_str, parser.stats.str_stat, base_attrs.0),
            (parser.stats.granted_req_dex, parser.stats.dex_stat, base_attrs.1),
            (parser.stats.granted_req_int, parser.stats.int_stat, base_attrs.2),
        ] {
            let total = mod_db.overlay(&[]).calc_value(stat, f64::from(flat), &ctx, &mut NoopBreakdown);
            ctx.set_stat_value(held, total.round().max(0.0));
            all_attributes += total.round().max(0.0);
        }
        ctx.set_stat_value(parser.stats.total_attr, all_attributes);
        let Some(other_sets) = other_sets else {
            return Err(Box::new((mod_db, ctx)));
        };
        if let Some(ConfigValue::String(element)) =
            build.active_config_set_ref().and_then(|c| c.inputs.get("waveOfConvictionExposureType"))
        {
            if let Some(id) = parser.cond_id(&format!("WaveOfConviction{element}ExposureActive")) {
                ctx.set_condition(id, true);
            }
        }
        let mut reservation = ReservationSummary::default();
        let mut link = crate::minion::MinionLink::default();
        let main_group = build.main_group_ref();
        let main_weapon_set = build.group_weapon_set(main_group);
        if let Some(sk_db) = skills {
            combat.sands_of_time_speed = crate::skill_eval::config_number(build, "sandsOfTimeSpeed").unwrap_or(30.0).clamp(1.0, 60.0);
            let chilled = build.active_config_set_ref().and_then(|set| set.inputs.get("conditionChilled"));
            if matches!(chilled, Some(ConfigValue::Bool(true))) {
                let unset = if build.game == Game::Poe1 { 0.0 } else { 30.0 };
                combat.self_chill = Some(crate::skill_eval::config_number(build, "conditionChilledEffect").unwrap_or(unset));
            } else if build.game == Game::Poe2 && crate::skill_eval::config_checked(build, "conditionOnChilledGround") {
                combat.self_chill = Some(30.0);
            }
            combat.self_frozen = crate::skill_eval::config_checked(build, "conditionFrozen");
            combat.enemy_block_chance = crate::skill_eval::config_number(build, "enemyBlockChance").unwrap_or(0.0).clamp(0.0, 100.0);
            if crate::skill_eval::config_checked(build, "conditionEnemyBrittle") {
                combat.enemy_brittle_effect =
                    crate::skill_eval::config_number(build, "conditionBrittleEffect").unwrap_or(0.0).clamp(0.0, 6.0);
            }
            combat.enemy_phys_overwhelm = crate::skill_eval::config_number(build, "enemyPhysicalOverwhelm").unwrap_or(0.0);
            combat.broken_armour = crate::skill_eval::config_number(build, "multiplierArmourBreak").unwrap_or(0.0).max(0.0);
            combat.ignites_on_enemy = crate::skill_eval::config_number(build, "multiplierIgniteOnEnemy").unwrap_or(0.0);
            combat.bleeds_on_enemy = crate::skill_eval::config_number(build, "multiplierBleedsOnEnemy").unwrap_or(0.0);
            crate::minion::add_worn_curse_effect(build, sk_db, parser, &mut mod_db);
            crate::pipeline::count_charges(&mod_db.overlay(&[]), &parser.stats, &combat, &ctx, &mut NoopBreakdown)
                .compare_stats(&parser.stats, &mut ctx);
            for (flag, cond) in parser.condition_flags() {
                let is = |name: &str| parser.cond_id(name) == Some(cond);
                if !(is("StarsAreAligned") || is("CanGainDarkWhispers")) || !mod_db.overlay(&[]).flag(flag, &ctx) {
                    continue;
                }
                ctx.set_condition(cond, true);
                if is("CanGainDarkWhispers") {
                    let whispers = crate::skill_eval::config_number(build, "multiplierDarkWhisper").unwrap_or(10.0);
                    let effect = 4.0 * whispers.clamp(0.0, 10.0);
                    mod_db.add(Modifier::new(parser.stats.curse_effect, ModType::Inc, effect).with_source(900_000));
                }
            }
            if build.game == Game::Poe2 {
                let extra = parser.extra_stat("ImpaleMaximumStacks");
                let most = 20.0 + mod_db.overlay(&[]).sum(ModType::Base, extra, &ctx, &mut NoopBreakdown);
                let impales = crate::skill_eval::config_number(build, "multiplierImpalesOnEnemy").unwrap_or(0.0);
                ctx.set_stat_value(parser.stats.impale_stacks_on_enemy, impales.floor().clamp(0.0, most.max(0.0)));
            }
            apply_pantheon(build, parser, &mut mod_db);
            let supports_from_afar = remote_support_lines(build, tree);
            // PoB adds the keystones of items after it decides which skills are disabled.
            let disables = !lines_in_use(build, tree, |line| line.ends_with(" are disabled")).is_empty();
            let usable = disables
                .then(|| crate::skill_eval::without_disabled_skills(build, sk_db, parser, &supports_from_afar, &mod_db, &ctx))
                .flatten();
            reservation = apply_global_auras_and_buffs(
                usable.as_ref().unwrap_or(build),
                sk_db,
                parser,
                &mut ctx,
                enemy.is_boss,
                combat.pride_max_effect,
                other_sets,
                &[1, 2, 3].map(|set| crate::gear_state::Hands::of_set(build, tree, bases, set)),
                &supports_from_afar,
                known_mana,
                &mut mod_db,
            );
            let hired = crate::mercenary::share_with_player(build, sk_db, parser, (bases, tree), enemy.is_boss, enemy.level, &reservation.mercenary_curses, &mut ctx, &mut mod_db);
            reservation.exposures.extend(hired.into_iter().flatten());
            combat.self_chill = combat.self_chill.into_iter().chain(reservation.self_chill).reduce(f64::max);
            crate::pipeline::set_worn_defences(
                &mut ctx,
                &parser.stats,
                [body_def, helmet_def, gloves_def, boots_def, shield_def],
            );
            suffer_skitterbot_ailments(&reservation, combat.self_chill, &parser.stats, &ctx, &mut mod_db);
            if let Some(barriers) = parser.named_multiplier("CrabBarrier") {
                let most = mod_db.overlay(&[]).sum(ModType::Base, parser.stats.crab_barriers_max, &ctx, &mut NoopBreakdown);
                let held = crate::skill_eval::config_number(build, "overrideCrabBarriers").map_or(most, |n| n.min(most));
                ctx.set_stat_value(barriers, held.max(0.0));
            }
            for (stat, option) in
                [(parser.stats.chained_count, "skillChainCount"), (parser.stats.pierced_count, "skillPierceCount")]
            {
                ctx.set_stat_value(stat, crate::skill_eval::config_number(build, option).unwrap_or(0.0));
            }
            let max_chill = {
                let store = mod_db.overlay(&[]);
                let raised = 30.0 + store.sum(ModType::Base, parser.stats.chill_max, &ctx, &mut NoopBreakdown);
                store.override_val(parser.stats.chill_max, &ctx, &mut NoopBreakdown).unwrap_or(raised)
            };
            combat.enemy_chill_effect = combat.enemy_chill_effect.max(reservation.enemy_chill);
            if build.game == Game::Poe1 {
                let store = mod_db.overlay(&[]);
                let mut inc = 0.0;
                store.for_each_matching(parser.stats.enemy_chill_effect, ModType::Inc, &ctx, |value, source| {
                    if !redux_mods::store::SKILL_SOURCES.contains(&source) {
                        inc += value;
                    }
                });
                let always = store.largest_base(parser.extra_stat("ChillBase"), &ctx) * (1.0 + inc / 100.0);
                let always = always.max(store.largest_base(parser.extra_stat("ChillOverride"), &ctx));
                let held = if ctx.condition(parser.conds.enemy_chilled) { combat.enemy_chill_effect } else { 0.0 };
                combat.enemy_chill_effect = held.max(always).min(max_chill).floor();
            }
            combat.enemy_level = enemy.level;
            let weapon_crit =
                mod_db.overlay(&[]).override_val(parser.stats.weapon_base_crit, &ctx, &mut NoopBreakdown);
            let with_crit = |weapon: LocalWeaponStats| LocalWeaponStats {
                crit_chance: weapon_crit.unwrap_or(weapon.crit_chance),
                ..weapon
            };
            let mut resolve = |build: &Build| resolve_main_active_skill(
                build,
                sk_db,
                parser,
                rules,
                main_weapon.map(with_crit),
                offhand_weapon.map(|(weapon, slot)| (with_crit(weapon), slot)),
                max_life_flask_recovery,
                &remote_support_lines(build, tree),
                Some(&crate::gear_state::Hands::of_set(build, tree, bases, main_weapon_set)),
                &mut ctx,
                &mut combat,
                &mut mod_db,
                &mut link,
            );
            let mut resolved = resolve(build);
            if resolved.is_none() {
                resolved = resolve(&attacking_by_default(build));
            }
            if let Some(resolved) = resolved {
                ctx.flags = resolved.flags;
                ctx.keyword_flags = resolved.keyword_flags;
                weapon_skill = resolved;
            }
        }
        for (var, stat) in parser.multiplier_caps() {
            let base_cap = if var == "DemonFlameMaximum" { 10.0 } else { 0.0 };
            let cap = base_cap + mod_db.overlay(&[]).sum(ModType::Base, stat, &ctx, &mut NoopBreakdown);
            if cap > 0.0 {
                ctx.set_stat_value(stat, cap);
            } else if let (true, Some(set), Some(db)) = (var.ends_with("Types"), build.active_skill_set_ref(), skills) {
                ctx.set_stat_value(stat, used_skill_types(set, db, if var == "AmmoTypes" { "CrossbowAmmoSkill" } else { "Grenade" }));
            }
        }

        if let Some(stat) = parser.named_multiplier("ExertingWarcryCount") {
            if weapon_skill.is_attack {
                let applies = |warcry: &&crate::skill_eval::ExertingWarcry| warcry.gate.is_none_or(|gate| ctx.condition(gate));
                let exerting = reservation.exerting_warcries.iter().filter(applies).count();
                ctx.set_stat_value(stat, exerting as f64);
            }
        }
        if let Some(stat) = parser.named_multiplier("ChillEffect").filter(|_| build.game == Game::Poe1) {
            ctx.set_stat_value(stat, combat.enemy_chill_effect);
        }
        if let (Some(db), Some(set)) = (skills, build.active_skill_set_ref()) {
            let gems = set.groups.iter().filter(|g| g.enabled).flat_map(|g| &g.gems).filter(|gem| gem.enabled);
            let persistent: Vec<_> = gems
                .filter_map(|gem| db.effects.get(&gem.skill_id))
                .filter(|eff| eff.has_skill_type("Minion") && eff.has_skill_type("Persistent"))
                .map(|eff| (eff.id.as_str(), eff.has_skill_type("CreatesUndeadMinion")))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            if build.game == Game::Poe2 {
                let weapon_slots = ["Weapon 2", "Weapon 1 Swap", "Weapon 2 Swap", "Weapon 1 Set 3", "Weapon 2 Set 3"];
                let single_weapon = build.active_item_set_ref().is_none_or(|items| {
                    !weapon_slots.iter().any(|slot| items.slots.get(*slot).is_some_and(|id| build.items.contains_key(id)))
                });
                set_support_colour_counts(set, single_weapon, db, parser, &mut ctx);
            }
            let undead = persistent.iter().filter(|(_, undead)| *undead).count();
            for (name, count) in [("PersistentMinionTypes", persistent.len()), ("PersistentUndeadMinionTypes", undead)] {
                if let Some(stat) = parser.named_multiplier(name) {
                    ctx.set_stat_value(stat, count as f64);
                }
            }
        }
        if let (Game::Poe1, Some(tree), Some(spec)) = (build.game, tree, build.active_spec_ref()) {
            for (index, class) in POE1_CLASSES.iter().enumerate() {
                let start = tree.class_start(index as u32).map(|start| tree.node(start));
                let connected = start.is_some_and(|start| {
                    start.neighbors.iter().map(|&near| tree.node(near)).any(|near| {
                        near.kind == redux_core::NodeKind::Normal && spec.allocated.contains(&near.id)
                    })
                });
                if let Some(cond) = parser.cond_id(&format!("ConnectedTo{class}Start")).filter(|_| connected) {
                    ctx.set_condition(cond, true);
                }
            }
        }
        for (_, jewel) in &jewels {
            if let Some(cond) = parser.cond_id(&format!("{}SocketedInTree", jewel.base_name)) {
                ctx.set_condition(cond, true);
            }
        }
        if let Some(stat) = parser.named_multiplier("GrandSpectrum") {
            let count = jewels.iter().filter(|(_, j)| j.name.contains("Grand Spectrum")).count();
            ctx.set_stat_value(stat, count as f64);
        }
        if let Some(stat) = parser.named_multiplier("GraspingVinesCount") {
            let vines = mod_db.overlay(&[]).sum(ModType::Base, stat, &ctx, &mut NoopBreakdown);
            ctx.set_stat_value(stat, vines);
        }
        if let Some(stat) = parser.named_multiplier("MissingBarkskinStacks") {
            let has_barkskin = build
                .active_skill_set_ref()
                .is_some_and(|set| set.groups.iter().flat_map(|g| &g.gems).any(|g| g.enabled && g.name_spec == "Barkskin"));
            let stacks = crate::skill_eval::config_number(build, "barkskinStacks").unwrap_or(0.0).clamp(0.0, 10.0);
            ctx.set_stat_value(stat, if has_barkskin { 10.0 - stacks } else { 0.0 });
            if let Some(grown) = parser.named_multiplier("BarkskinStacks").filter(|_| has_barkskin) {
                ctx.set_stat_value(grown, stacks);
            }
        }
        if let (Game::Poe2, Some(db), Some(set)) = (build.game, skills, build.active_skill_set_ref()) {
            set_mote_counts(set, db, parser, &mut ctx);
            drop_absent_companion(set, db, parser, &mut ctx);
        }
        if ctx.condition(parser.conds.convergence) && mod_db.overlay(&[]).flag(parser.stats.can_gain_convergence, &ctx) {
            let buff_effect =
                mod_db.overlay(&[]).sum(ModType::Inc, parser.stats.buff_effect_on_self, &ctx, &mut NoopBreakdown);
            let more = (30.0 * (1.0 + buff_effect / 100.0)).floor();
            mod_db.add(Modifier::new(parser.stats.elemental_damage, ModType::More, more));
        }
        if let Some(id) = parser.cond_id("OnConsecratedGround") {
            let sum = |stat| mod_db.overlay(&[]).sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown);
            let effect = 1.0 + sum(parser.stats.consecrated_effect) / 100.0;
            let accuracy = (sum(parser.stats.consecrated_accuracy) * effect).floor();
            let curses = parser.resolve_pob_stat("CurseEffectOnSelf", None).into_iter().map(|stat| (stat, ModType::Inc, -50.0 * effect));
            for (stat, ty, value) in
                [(parser.stats.life_regen_pct, ModType::Base, 5.0 * effect), (parser.stats.accuracy, ModType::Inc, accuracy)].into_iter().chain(curses)
            {
                let mut ground = Modifier::new(stat, ty, value);
                ground.tags.push(ModTag::Condition { id, neg: false });
                mod_db.add(ground);
            }
        }
        if let Some(id) = parser.cond_id("BearSkill") {
            for (stat, value) in [
                (parser.stats.armour, 10.0 * build.level as f64 + 10.0),
                (parser.stats.armour_applies_to_fire_pct, 30.0),
                (parser.stats.armour_applies_to_cold_pct, 30.0),
                (parser.stats.armour_applies_to_light_pct, 30.0),
            ] {
                let mut bear = Modifier::new(stat, ModType::Base, value);
                bear.tags.push(ModTag::Condition { id, neg: false });
                mod_db.add(bear);
            }
        }
        for (form, stat, value) in [
            ("WolfSkill", parser.stats.movement_speed, 30.0),
            ("WyvernSkill", parser.stats.es_recharge_faster, 50.0),
            ("WyvernSkill", parser.stats.stun_threshold, 50.0),
            ("WyvernSkill", parser.stats.ailment_threshold, 50.0),
        ] {
            if let Some(id) = parser.cond_id(form) {
                mod_db.add(Modifier::new(stat, ModType::Inc, value).with_tag(ModTag::Condition { id, neg: false }));
            }
        }
        apply_conditional_keystones(parser, tree, &mut mod_db);
        for tattoo in ["JourneyTattooBody", "JourneyTattooMind", "JourneyTattooSoul"] {
            if let Some(stat) = parser.named_multiplier(tattoo) {
                let allocated = mod_db.overlay(&[]).sum(ModType::Base, stat, &ctx, &mut NoopBreakdown);
                ctx.set_stat_value(stat, allocated);
            }
        }
        apply_critical_weakness(build, parser, &mut mod_db);
        apply_shrines(build, parser, &ctx, &mut mod_db);
        apply_config_buffs(build, parser, tree, &mut mod_db);
        if build.game == Game::Poe1 {
            apply_poe1_buffs(build, parser, &mut ctx, &mut mod_db);
        } else {
            apply_poe2_buffs(build, parser, &mut ctx, &mut mod_db);
            spend_darkness(build, parser, &weapon_skill, &mut ctx, &mut mod_db);
        }
        if let Some(can_be_elusive) = parser.condition_flag("Condition:CanBeElusive") {
            let from_gem = skills.is_some_and(|skills| {
                crate::skill_eval::gem_grants_elusive(build, skills, &crate::gear_state::Hands::of_set(build, tree, bases, build.active_weapon_set()))
            });
            if !from_gem && !mod_db.overlay(&[]).flag(can_be_elusive, &ctx) {
                ctx.set_condition(parser.conds.elusive, false);
            }
        }
        apply_party_effects(build, parser, &ctx, &mut mod_db);
        crate::minion::add_chaotic_might(parser, &mut mod_db);
        if build.game == Game::Poe1 && crate::skill_eval::config_checked(build, "conditionEnemyOnProfaneGround") {
            mod_db.add(Modifier::new(parser.stats.enemy_crit_chance_taken, ModType::Inc, 100.0).with_source(900_000));
            if let Some(id) = parser.cond_id("EnemyOnProfaneGround") {
                ctx.set_condition(id, true);
            }
        }
        for (condition, stat, ty, value) in [
            ("Debilitated", parser.stats.damage, ModType::More, -10.0),
            ("Debilitated", parser.stats.movement_speed, ModType::More, -20.0),
            ("MalignantMadness", parser.stats.damage, ModType::More, -10.0),
            ("MalignantMadness", parser.stats.action_speed, ModType::Inc, -10.0),
            ("Crushed", parser.stats.phys_damage_reduction, ModType::Base, -15.0),
        ] {
            if let Some(id) = parser.cond_id(condition) {
                let tag = ModTag::Condition { id, neg: false };
                mod_db.add(Modifier::new(stat, ty, value).with_source(900_000).with_tag(tag));
            }
        }
        if crate::skill_eval::config_checked(build, "conditionEnemyCrushed") {
            mod_db.add(Modifier::new(parser.stats.enemy_crushed, ModType::Flag, 1.0).with_source(900_000));
        }
        apply_guardian_items(build, parser, &ctx, &mut mod_db);
        apply_abyssal_wasting(parser, &ctx, &mut mod_db);
        let mut condition_flags = parser.condition_flags();
        if !weapon_skill.hits {
            condition_flags.retain(|&(_, cond)| parser.cond_id("EnemyAbyssalWasted") != Some(cond));
        }
        apply_own_blindness(parser, &ctx, &mut mod_db);
        if let Some(ConfigValue::String(element)) =
            build.active_config_set_ref().and_then(|c| c.inputs.get("elementalArmyExposureType"))
        {
            if let Some(i) = ["Fire", "Cold", "Lightning"].iter().position(|e| e == element) {
                mod_db.add(Modifier::new(parser.stats.exposure_chances[i], ModType::Base, 100.0).with_source(900_000));
            }
        }

        let bandit = build.active_config_set_ref().and_then(|c| match c.inputs.get("bandit") {
            Some(ConfigValue::String(choice)) => Some(choice.as_str()),
            _ => None,
        });
        if let Some(bandit) = bandit.or(build.bandit.as_deref().filter(|_| build.config_sets.len() < 2)) {
            match bandit {
                "Alira" => {
                    for stat in [
                        parser.stats.fire_resist,
                        parser.stats.cold_resist,
                        parser.stats.lightning_resist,
                        parser.stats.shared_elemental_resist,
                    ] {
                        mod_db.add(Modifier::new(stat, ModType::Base, 15.0));
                    }
                }
                "Oak" => {
                    mod_db.add(Modifier::new(parser.stats.life, ModType::Base, 40.0));
                }
                "Kraityn" => {
                    mod_db.add(Modifier::new(parser.stats.movement_speed, ModType::Inc, 8.0));
                }
                _ => {}
            }
        }

        share_minion_life(parser, &ctx, &mut mod_db);
        let mut es_given_as_life = [0.0; 5];
        if mod_db.overlay(&[]).flag(parser.stats.armour_es_to_life, &ctx) {
            let worn = [&mut body_def, &mut helmet_def, &mut gloves_def, &mut boots_def, &mut shield_def];
            for (worn, given) in worn.into_iter().zip(&mut es_given_as_life) {
                let life = std::mem::take(&mut worn.energy_shield);
                *given = life;
                mod_db.add(Modifier::new(parser.stats.life, ModType::Base, life));
            }
        }
        {
            let store = mod_db.overlay(&[]);
            if store.flag(parser.stats.no_body_armour_rating, &ctx) {
                body_def.armour = 0.0;
            }
            if store.flag(parser.stats.body_defences_to_ward, &ctx) {
                let percent =
                    store.sum(ModType::Base, parser.stats.body_defences_to_ward_percent, &ctx, &mut NoopBreakdown);
                let share = (percent / 100.0).min(1.0);
                gear_ward += (body_def.armour + body_def.evasion) * share;
                body_def.armour *= 1.0 - share;
                body_def.evasion *= 1.0 - share;
            }
        }
        let mut base = Self {
            game: build.game,
            rules,
            level: build.level.max(1),
            base_str: base_attrs.0 as f64,
            base_dex: base_attrs.1 as f64,
            base_int: base_attrs.2 as f64,
            body_def,
            helmet_def,
            gloves_def,
            boots_def,
            shield_def,
            es_given_as_life,
            other_def,
            gear_spirit,
            gear_ward,
            shield_ward,
            gear_block,
            main_weapon_crit: main_weapon.map_or(0.0, |w| w.crit_chance),
            main_weapon_phys: main_weapon.map_or((0.0, 0.0), |w| (w.phys_min, w.phys_max)),
            main_weapon,
            off_weapon: offhand_weapon.map(|(w, class)| (w, class.to_string())),
            movement_penalty,
            ignores_movement_penalty: parser.cond_id("IgnoreMovementPenalties"),
            resist_penalty,
            chaos_resist_penalty,
            onslaught_scale: flask_onslaught_scale.unwrap_or(1.0),
            combat,
            reservation,
            stats: parser.stats,
            mod_db,
            ctx,
            enemy,
            skill: weapon_skill,
            attribute_conds: attribute_conditions(parser),
            heavy_stun_uptime: HeavyStunUptime::configured(build, parser),
            accuracy_over_life: ["Main", "Off"]
                .map(|hand| parser.cond_id(&format!("{hand}HandAccRatingHigherThanMaxLife"))),
            main_hand_attack: parser.cond_id("MainHandAttack"),
            doubled_dual_wield_speed: parser.cond_id("DoubledInherentDualWieldingSpeed"),
            doubled_dual_wield_block: parser.cond_id("DoubledInherentDualWieldingBlock"),
            condition_flags,
            boosted: parser.cond_id("Boosted"),
            empowered: parser.cond_id("Empowered"),
            leeching_energy_shield: parser.cond_id("LeechingEnergyShield"),
            leeching_life: parser.cond_id("LeechingLife"),
            has_max_fortification: parser.condition_flag("Condition:HaveMaxFortification"),
            fortified_flag: parser.condition_flag("Condition:Fortified"),
            enemy_debilitated: parser.cond_id("EnemyDebilitated"),
            bleed_aggravated: parser.cond_id("EnemyBleedAggravated"),
            enemy_slowed: parser.cond_id("EnemySlowed"),
            maximum_rage: parser.cond_id("HaveMaximumRage"),
            exposed: ["EnemyHasFireExposure", "EnemyHasColdExposure", "EnemyHasLightningExposure", "EnemyHasExposure"]
                .map(|name| parser.cond_id(name)),
            exposure_applied: parser.cond_id("AppliedExposureRecently"),
            can_apply_exposure: ["CanApplyFireExposure", "CanApplyColdExposure", "CanApplyLightningExposure"]
                .map(|name| parser.cond_id(name)),
            shock_multiplier: parser.named_multiplier("ShockEffect").filter(|_| build.game == Game::Poe1),
            chill_multiplier: parser.named_multiplier("ChillEffect").filter(|_| build.game == Game::Poe2),
            mana_burn_possible: parser.cond_id("ManaBurnPossible"),
            tincture_needs_mana_burn: parser.cond_id("UsingTincture").filter(|_| {
                let config = build.active_config_set_ref().and_then(|config| config.inputs.get("conditionUsingTincture"));
                !matches!(config, Some(ConfigValue::Bool(true)))
            }),
            minion: None,
            ally_lives: Default::default(),
            recovery_flasks,
        };
        if let (Some(db), Some(summon)) = (skills, &link.summon) {
            base.minion = crate::minion::minion_base(&mut base, build, db, parser, (bases, tree), summon).map(Box::new);
        }
        Ok(base)
    }
}

fn other_weapon_set_builds(build: &Build) -> Vec<Build> {
    let active = build.active_weapon_set();
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    if build.game == Game::Poe1 {
        return Vec::new();
    }
    (1..=3)
        .filter(|&set| set != active)
        .filter_map(|set| {
            groups.iter().position(|g| {
                let bare_attack = g.source.as_deref() == Some("Default Attack") && g.gems.len() <= 1;
                g.enabled && build.group_weapon_set(Some(g)) == set && (!bare_attack || g.include_in_full_dps)
            })
        })
        .map(|index| Build { main_socket_group: index as u32 + 1, ..build.clone() })
        .collect()
}

#[derive(Default)]
struct LocalItemAccum {
    evasion_per_level: f64,
    es_per_level: f64,
    ward_per_level: f64,
    ward_flat: f64,
    ward_inc: f64,
    no_quality_defences: bool,
    armour_flat: f64,
    evasion_flat: f64,
    es_flat: f64,
    armour_inc: f64,
    evasion_inc: f64,
    es_inc: f64,
    block_flat: f64,
    block_inc: f64,
    spirit_flat: f64,
    spirit_inc: f64,
}

fn is_hand_local(m: &Modifier, parser: &ModParser, game: Game) -> bool {
    let s = parser.stats;
    let any_skill = m.flags.is_empty();
    let attack_keyword = m.keyword_flags.is_empty() || m.keyword_flags == KeywordFlags::ATTACK;
    let only_on_crit =
        matches!(m.tags.as_slice(), [ModTag::Condition { id, neg: false }] if Some(*id) == parser.cond_id("CriticalStrike"));
    if m.stat == s.poison_chance || m.stat == s.bleed_chance {
        return m.flags != ModFlags::SPELL && (m.tags.is_empty() || only_on_crit);
    }
    let becomes_local = m.stat == s.accuracy && any_skill
        || m.stat == s.crit_multiplier && any_skill && game == Game::Poe2
        || m.stat == s.impale_chance && m.flags != ModFlags::SPELL
        || m.flags == ModFlags::ATTACK && s.leech[..2].iter().any(|own| m.stat == own.on_hit || m.stat == own.of_type[0]);
    becomes_local && attack_keyword && m.tags.is_empty()
}

fn cached_wording(text: &str) -> Option<String> {
    if let Some(buff) = text
        .strip_prefix("You have ")
        .filter(|buff| buff.ends_with("Shrine Buff while affected by no Flasks"))
    {
        return Some(format!("Players have {buff}"));
    }
    if let Some((amount, scale)) = text.split_once(" Critical Strike Chance for Spells per ") {
        return Some(format!("{amount} Spell Critical Strike Chance per {scale}"));
    }
    let (range, damage) = text
        .strip_prefix("Adds ")?
        .strip_suffix(" Damage to Bow Attacks")?
        .rsplit_once(' ')?;
    Some(format!("{range} Added {damage} Damage with Bow Attacks"))
}

fn is_armour_or_shield_slot(slot: &str, base: Option<&ItemBaseDef>, item: &Item) -> bool {
    if matches!(slot, "Helmet" | "Body Armour" | "Gloves" | "Boots") {
        return true;
    }
    if matches!(slot, "Weapon 2" | "Weapon 2 Swap" | "Weapon 2 Set 3") {
        if let Some(b) = base {
            return b.armour.is_some()
                || b.evasion.is_some()
                || b.energy_shield.is_some()
                || b.block.is_some();
        }
        return item.armour.is_some()
            || item.evasion.is_some()
            || item.energy_shield.is_some()
            || item.block.is_some();
    }
    false
}

fn interp_base(range: Option<(u32, u32)>, percentile: Option<f64>) -> f64 {
    let Some((lo, hi)) = range else {
        return 0.0;
    };
    if lo == hi {
        return lo as f64;
    }
    let p = percentile.unwrap_or(1.0).clamp(0.0, 1.0);
    lo as f64 + (hi as f64 - lo as f64) * p
}

fn apply_local_armour_mod(
    text: &str,
    is_shield: bool,
    has_ward: bool,
    acc: &mut LocalItemAccum,
) -> bool {
    let lower = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Some((rest, levels)) = lower
        .strip_prefix("has +")
        .and_then(|l| l.strip_suffix(" player level").or_else(|| l.strip_suffix(" player levels")))
        .and_then(|l| l.split_once(" per ").or_else(|| Some((l.strip_suffix(" per")?, "1"))))
    {
        let Some((value, name)) = rest.split_once(" to ") else {
            return false;
        };
        let (Ok(value), Ok(levels)) = (value.parse::<f64>(), levels.parse::<f64>()) else {
            return false;
        };
        let value = value / levels.max(1.0);
        match name {
            "evasion rating" => acc.evasion_per_level += value,
            "maximum energy shield" => acc.es_per_level += value,
            "maximum runic ward" => acc.ward_per_level += value,
            _ => return false,
        }
        return true;
    }
    if lower.contains("global") || lower.contains(" while ") || lower.contains(" per ") || lower.contains(" if ") {
        return false;
    }
    if lower == "quality does not increase defences" {
        acc.no_quality_defences = true;
        return true;
    }
    let (norm, nums) = normalize_numbers(&lower);
    let Some(&v) = nums.first() else {
        return false;
    };
    let sign = if norm.contains(" reduced ") { -1.0 } else { 1.0 };
    let key = if sign < 0.0 {
        norm.replace(" reduced ", " increased ")
    } else {
        norm
    };
    if has_ward {
        match key.as_str() {
            "#% increased runic ward" | "#% increased ward" => {
                acc.ward_inc += v * sign;
                return true;
            }
            "# to runic ward" | "# to ward" | "# to maximum runic ward" => {
                acc.ward_flat += v;
                return true;
            }
            _ => {}
        }
    }
    match key.as_str() {
        "# to armour" => {
            acc.armour_flat += v;
            true
        }
        "# to evasion rating" => {
            acc.evasion_flat += v;
            true
        }
        "# to maximum energy shield" | "# to energy shield" => {
            acc.es_flat += v;
            true
        }
        "# to armour and evasion" | "# to armour and evasion rating" => {
            acc.armour_flat += v;
            acc.evasion_flat += v;
            true
        }
        "# to armour and energy shield" => {
            acc.armour_flat += v;
            acc.es_flat += v;
            true
        }
        "# to evasion and energy shield" | "# to evasion rating and energy shield" => {
            acc.evasion_flat += v;
            acc.es_flat += v;
            true
        }
        "# to armour, evasion and energy shield" | "# to armour, evasion rating and energy shield" => {
            acc.armour_flat += v;
            acc.evasion_flat += v;
            acc.es_flat += v;
            true
        }
        "#% increased armour" => {
            acc.armour_inc += v * sign;
            true
        }
        "#% increased evasion" | "#% increased evasion rating" => {
            acc.evasion_inc += v * sign;
            true
        }
        "#% increased energy shield" => {
            acc.es_inc += v * sign;
            true
        }
        "#% increased armour and evasion"
        | "#% increased armour and evasion rating"
        | "#% increased evasion rating and armour" => {
            acc.armour_inc += v * sign;
            acc.evasion_inc += v * sign;
            true
        }
        "#% increased armour and energy shield" => {
            acc.armour_inc += v * sign;
            acc.es_inc += v * sign;
            true
        }
        "#% increased evasion and energy shield" | "#% increased evasion rating and energy shield" => {
            acc.evasion_inc += v * sign;
            acc.es_inc += v * sign;
            true
        }
        "#% increased armour, evasion and energy shield"
        | "#% increased armour, evasion rating and energy shield" => {
            acc.armour_inc += v * sign;
            acc.evasion_inc += v * sign;
            acc.es_inc += v * sign;
            true
        }
        "#% chance to block" | "#% to block chance" if is_shield => {
            acc.block_flat += v;
            true
        }
        "#% increased block chance" | "#% increased chance to block" if is_shield => {
            acc.block_inc += v * sign;
            true
        }
        _ => false,
    }
}

fn apply_own_blindness(parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    let s = &parser.stats;
    let (Some(blinded), Some(immune)) = (parser.cond_id("Blinded"), parser.cond_id("CannotBeBlinded")) else {
        return;
    };
    let store = mod_db.overlay(&[]);
    if store.flag(s.ignore_blind_hit_chance, ctx) || store.flag(s.unaffected_by_blind, ctx) {
        return;
    }
    let base = if store.flag(s.blind_effect_reversed, ctx) { 20.0 } else { -20.0 };
    let inc = |stat| store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown);
    let more = (base * (1.0 + (inc(s.blind_effect) + inc(s.buff_effect_on_self)) / 100.0)).floor();
    for stat in [s.accuracy, s.evasion] {
        mod_db.add(
            Modifier::new(stat, ModType::More, more)
                .with_source(900_000)
                .with_tag(ModTag::Condition { id: blinded, neg: false })
                .with_tag(ModTag::Condition { id: immune, neg: true }),
        );
    }
}

fn apply_abyssal_wasting(parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    let s = &parser.stats;
    let inc = mod_db.overlay(&[]).sum(ModType::Inc, s.abyssal_wasting_effect, ctx, &mut NoopBreakdown);
    for (granted, stat) in [
        (s.abyssal_fire_resist, s.enemy_fire_resist),
        (s.abyssal_cold_resist, s.enemy_cold_resist),
        (s.abyssal_lightning_resist, s.enemy_lightning_resist),
    ] {
        for mut grant in mod_db.slice(granted).to_vec() {
            grant.stat = stat;
            let scaled = (grant.value * (100.0 + inc)).round() / 100.0;
            grant.value = scaled.trunc();
            mod_db.add(grant);
        }
    }
}

fn apply_local_spirit_mod(text: &str, acc: &mut LocalItemAccum) -> bool {
    let lower = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower.contains(" while ") || lower.contains(" per ") || lower.contains(" if ") {
        return false;
    }
    let (norm, nums) = normalize_numbers(&lower);
    let Some(&v) = nums.first() else {
        return false;
    };
    match norm.as_str() {
        "#% increased spirit" => {
            acc.spirit_inc += v;
            true
        }
        "#% reduced spirit" => {
            acc.spirit_inc -= v;
            true
        }
        "# to spirit" | "# to maximum spirit" => {
            acc.spirit_flat += v;
            true
        }
        _ => false,
    }
}

/// "Used a Ruby Flask recently" only counts for a character that has a Ruby Flask.
fn forget_missing_flasks(build: &Build, parser: &ModParser, ctx: &mut EvalContext) {
    let Some(set) = build.active_item_set_ref().filter(|_| build.game == Game::Poe1) else { return };
    for kind in ["Amethyst", "Ruby", "Sapphire", "Topaz"] {
        let name = format!("{kind} Flask");
        let mut flasks = set.slots.iter().filter(|(slot, _)| slot.starts_with("Flask")).filter_map(|(_, id)| build.items.get(id));
        if let Some(used) = parser.cond_id(&format!("Used{kind}FlaskRecently")).filter(|_| !flasks.any(|flask| flask.base_name.contains(&name) || flask.name.contains(&name))) {
            ctx.set_condition(used, false);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_config_map(
    map: &rustc_hash::FxHashMap<String, ConfigValue>,
    rules: GameRules,
    allow_enemy_scaling: bool,
    is_explicit_inputs: bool,
    ctx: &mut EvalContext,
    enemy: &mut EnemyConfig,
    combat: &mut CombatConfig,
    resist_penalty: &mut f64,
    chaos_resist_penalty: &mut f64,
    parser: &ModParser,
) {
    let game = rules.game;
    let c = parser.conds;

    for (k, v) in map {
        match (k.as_str(), v) {
            ("resistancePenalty", ConfigValue::Number(n)) => {
                *resist_penalty = *n;
                if game == Game::Poe1 {
                    *chaos_resist_penalty = *n;
                }
            }
            ("armourCalculationMode", ConfigValue::String(mode)) => {
                for (choice, var) in [("MAX", "ArmourMax"), ("AVERAGE", "ArmourAvg")] {
                    if let Some(id) = parser.cond_id(var) {
                        ctx.set_condition(id, mode == choice);
                    }
                }
            }
            ("conditionKilledRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.killed_recently, *b),
            ("conditionCritRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.crit_recently, *b),
            ("conditionBeenHitRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.been_hit_recently, *b),
            ("conditionHitRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.hit_recently, *b),
            ("conditionAttackedRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.attacked_recently, *b),
            ("conditionCastSpellRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.cast_spell_recently, *b),
            ("conditionUsingFlask", ConfigValue::Bool(b)) => ctx.set_condition(c.using_flask, *b),
            ("conditionFullLife", ConfigValue::Bool(b)) => ctx.set_condition(c.full_life, *b),
            ("conditionFullEnergyShield", ConfigValue::Bool(b)) => ctx.set_condition(c.full_es, *b),
            ("conditionLowEnergyShield", ConfigValue::Bool(b)) => ctx.set_condition(c.low_es, *b),
            ("conditionMoving", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.moving, *b);
            }
            ("conditionStationary", ConfigValue::Bool(_) | ConfigValue::Number(_)) => {
                let seconds = if let ConfigValue::Number(n) = v { n.max(0.0) } else { f64::from(matches!(v, ConfigValue::Bool(true))) };
                ctx.set_condition(c.stationary, seconds > 0.0);
                if let Some(stat) = parser.named_multiplier("StationarySeconds") {
                    ctx.set_stat_value(stat, seconds);
                }
            }
            ("conditionUsedWarcryRecently", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.used_warcry_recently, *b)
            }
            ("buffLifetap", ConfigValue::Bool(b)) => ctx.set_condition(c.lifetap, *b),
            ("conditionEnemyOnShockedGround", ConfigValue::Bool(true)) => ctx.set_condition(c.enemy_shocked, true),
            ("bloodSandStance", ConfigValue::String(s)) => {
                if s.eq_ignore_ascii_case("SAND") {
                    ctx.set_condition(c.sand_stance, true);
                    ctx.set_condition(c.blood_stance, false);
                } else if s.eq_ignore_ascii_case("BLOOD") {
                    ctx.set_condition(c.blood_stance, true);
                    ctx.set_condition(c.sand_stance, false);
                }
            }
            ("conditionEnemyChilledEffect", ConfigValue::Number(n)) => {
                combat.enemy_chill_effect = (*n).max(0.0);
            }
            ("overrideFortification", ConfigValue::Number(n)) => {
                combat.override_fortification = Some((*n).max(0.0));
            }
            ("TotemsSummoned", ConfigValue::Number(n)) => combat.override_totems_summoned = Some(*n),
            ("conditionSapEffect", ConfigValue::Number(n)) => {
                combat.enemy_sap_effect = n.clamp(0.0, 20.0).floor();
            }
            ("enemyDamageType", ConfigValue::String(kind)) => {
                combat.incoming_hits = crate::survival::IncomingHits::from_option(kind);
            }
            ("conditionEnemyDebilitated", ConfigValue::Bool(b)) => combat.enemy_debilitated = *b,
            ("infusedChannellingInfusion", ConfigValue::Bool(b)) => ctx.set_condition(c.infusion_active, *b),
            ("conditionEnemyMalignantMadness", ConfigValue::Bool(b)) => combat.enemy_malignant_madness = *b,
            ("conditionLeeching", ConfigValue::Bool(true)) => ctx.set_condition(c.leeching, true),
            ("conditionLeechingLife" | "conditionLeechingMana", ConfigValue::Bool(true)) => {
                ctx.set_condition(c.leeching, true);
                if let Some(cond) = parser.cond_id(k.trim_start_matches("condition")) {
                    ctx.set_condition(cond, true);
                }
            }
            ("conditionFortified" | "buffFortification", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.fortified, *b)
            }
            ("conditionEnemyBleeding", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_bleeding, *b),
            ("conditionEnemyIgnited", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_ignited, *b),
            ("conditionEnemyChilled", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_chilled, *b),
            ("conditionEnemyFrozen", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_frozen, *b),
            ("conditionEnemyShocked", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_shocked, *b),
            ("conditionEnemyPoisoned", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_poisoned, *b),
            ("conditionEnemyLowLife", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_low_life, *b),
            ("conditionEnemyFullLife", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_full_life, *b),
            ("conditionEnemyWithered", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_withered, *b),
            ("conditionEnemyScorched", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_scorched, *b),
            ("conditionEnemyBrittle", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_brittle, *b),
            ("conditionEnemySapped", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_sapped, *b),
            ("conditionEnemyBlinded", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_blinded, *b),
            ("conditionEnemyIntimidated" | "buffIntimidate", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.enemy_intimidated, *b)
            }
            ("conditionEnemyUnnerved" | "buffUnnerve", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.enemy_unnerved, *b)
            }
            ("conditionBlockedRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.blocked_recently, *b),
            ("conditionEnemyMoving", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_moving, *b),
            ("DisableEHPGainOnBlock", ConfigValue::Bool(b)) => combat.disable_ehp_gain_on_block = *b,
            ("conditionEnemyMaimed", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_maimed, *b),
            ("buffOnslaught", ConfigValue::Bool(b)) => ctx.set_condition(c.onslaught, *b),
            ("buffArcaneSurge", ConfigValue::Bool(b)) => ctx.set_condition(c.arcane_surge, *b),
            ("buffAdrenaline", ConfigValue::Bool(b)) => ctx.set_condition(c.adrenaline, *b),
            ("buffUnholyMight", ConfigValue::Bool(b)) => ctx.set_condition(c.unholy_might, *b),
            ("buffTailwind", ConfigValue::Bool(b)) => ctx.set_condition(c.tailwind, *b),
            ("usePowerCharges", ConfigValue::Bool(b)) => combat.use_power_charges = *b,
            ("useFrenzyCharges", ConfigValue::Bool(b)) => combat.use_frenzy_charges = *b,
            ("useEnduranceCharges", ConfigValue::Bool(b)) => combat.use_endurance_charges = *b,
            ("useRage", ConfigValue::Bool(b)) => combat.use_rage = *b,
            ("overridePowerCharges", ConfigValue::Number(n)) => combat.override_power_charges = Some(*n),
            ("overrideFrenzyCharges", ConfigValue::Number(n)) => combat.override_frenzy_charges = Some(*n),
            ("overrideEnduranceCharges", ConfigValue::Number(n)) => combat.override_endurance_charges = Some(*n),
            ("multiplierRage" | "multiplierRageStack", ConfigValue::Number(n)) => {
                combat.rage_stacks = (*n).max(0.0);
                if *n > 0.0 && is_explicit_inputs && game == Game::Poe2 {
                    combat.use_rage = true;
                }
            }
            ("bannerPlanted", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.banner_planted, *b);
            }
            ("conditionEnemyArmourBroken" | "conditionFullyBrokenArmour", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.enemy_armour_broken, *b);
            }
            ("multiplierTailwind", ConfigValue::Number(n)) => {
                combat.tailwind_stacks = (*n).clamp(0.0, 10.0);
                if *n > 0.0 {
                    ctx.set_condition(c.tailwind, true);
                }
            }
            ("multiplierWitheredStackCount", ConfigValue::Number(n)) => {
                combat.withered_stacks = (*n).max(0.0);
                if *n > 0.0 {
                    ctx.set_condition(c.enemy_withered, true);
                }
            }
            ("multiplierShockedEnemyKilledRecently", ConfigValue::Number(n)) => {
                combat.shocked_killed_recently = (*n).max(0.0);
            }
            ("configResonanceCount", ConfigValue::Number(n)) => {
                combat.resonance_count = (*n).clamp(0.0, if rules.game == Game::Poe1 { 50.0 } else { 300.0 });
            }
            ("multiplierGaleForce", ConfigValue::Number(n)) => {
                combat.gale_force = (*n).max(0.0);
            }
            ("shieldWallDestroyedByYou", ConfigValue::Bool(b)) => {
                combat.shield_wall_destroyed = Some(*b);
                ctx.set_condition(c.shield_wall_destroyed_by_you, *b);
            }
            ("sigilOfPowerStages", ConfigValue::Number(n)) => {
                combat.sigil_of_power_stages = Some((*n).max(0.0));
            }
            ("prideEffect", ConfigValue::String(s)) => {
                combat.pride_max_effect = s.eq_ignore_ascii_case("MAX");
            }
            (consumed @ ("conditionIgniteConsumed" | "conditionFreezeConsumed" | "conditionShockConsumed"), ConfigValue::Bool(b)) => {
                if let Some(consumed) = parser.cond_id(consumed.trim_start_matches("condition")) {
                    ctx.set_condition(consumed, *b);
                }
            }
            ("multiplierPoisonOnEnemy", ConfigValue::Number(n)) => {
                ctx.set_condition(c.poison_stacks_configured, *n > 0.0);
                ctx.set_stat_value(parser.stats.enemy_poison_stacks, *n);
                if *n >= 1.0 {
                    ctx.set_condition(c.enemy_poisoned, true);
                }
            }
            ("conditionEnemyHasOpenWeakness", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.enemy_has_open_weakness, *b);
            }
            ("conditionOpenWeaknessEnemyPresence", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.open_weakness_enemy_presence, *b);
            }
            ("skillStageCount", ConfigValue::Number(n)) => {
                combat.skill_stage_count = Some((*n).max(1.0));
            }
            ("conditionEnemyInPresence", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.enemy_in_presence, *b);
            }
            ("conditionBloodStance", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.blood_stance, *b);
            }
            ("conditionSandStance", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.sand_stance, *b);
                if *b {
                    ctx.set_condition(c.blood_stance, false);
                }
            }
            ("conditionConvergence" | "buffConvergence", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.convergence, *b);
            }
            ("intensifyIntensity" | "multiplierIntensity" | "configIntensity", ConfigValue::Number(n)) => {
                combat.intensity_stacks = Some((*n).max(0.0));
            }
            (
                "OverloadedIntensity" | "multiplierOverloadedIntensity" | "configOverloadedIntensity",
                ConfigValue::Number(n),
            ) => {
                combat.overloaded_intensity = Some((*n).clamp(0.0, 3.0));
            }
            ("feedingFrenzyFeedingFrenzyActive", ConfigValue::Bool(b)) => combat.feeding_frenzy = *b,
            ("overrideInspirationCharges" | "multiplierInspirationCharges" | "configInspirationCharges", ConfigValue::Number(n)) => {
                combat.inspiration_charges = Some((*n).max(0.0));
            }
            ("multiplierConfigBrandsAttachedToEnemy" | "BrandsAttachedToEnemy", ConfigValue::Number(n)) => {
                combat.attached_brands = n.max(0.0);
            }
            ("conditionScorchedEffect", ConfigValue::Number(n)) => combat.scorch_val = *n,
            ("multiplierNearbyAlly", ConfigValue::Number(n)) => combat.nearby_allies = *n,
            ("ScorchStacks", ConfigValue::Number(n)) => combat.scorch_stacks = *n,
            ("multiplierTrauma" | "multiplierTraumaStacks" | "traumaStacks", ConfigValue::Number(n)) => {
                combat.trauma_stacks = Some((*n).max(0.0));
            }
            ("multiplierBlade" | "bladeVortexBladeCount" | "configBladeCount", ConfigValue::Number(n)) => {
                combat.blade_stacks = Some((*n).max(0.0));
            }
            (
                "enemyConditionShockEffect" | "conditionEnemyShockEffect" | "conditionShockEffect",
                ConfigValue::Number(n),
            ) => {
                combat.shock_val = Some((*n).max(0.0));
            }
            ("conditionEnemyFireExposure", ConfigValue::Bool(b)) => combat.fire_exposure = *b,
            ("conditionEnemyColdExposure", ConfigValue::Bool(b)) => combat.cold_exposure = *b,
            ("conditionEnemyLightningExposure", ConfigValue::Bool(b)) => combat.lightning_exposure = *b,
            ("enemyArmour", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.armour = *n,
            ("enemyEvasion", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.evasion = *n,
            ("enemyFireResist", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.fire_resist = *n,
            ("enemyColdResist", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.cold_resist = *n,
            ("enemyLightningResist", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.lightning_resist = *n,
            ("enemyChaosResist", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.chaos_resist = *n,
            ("enemyFirePen", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.fire_pen = *n,
            ("enemyColdPen", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.cold_pen = *n,
            ("enemyLightningPen", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.lightning_pen = *n,
            ("conditionEnemyRareOrUnique", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_rare_or_unique, *b),
            ("conditionLowLife", ConfigValue::Bool(b)) => {
                ctx.set_condition(c.low_life, *b);
                combat.configured_low_life = *b;
                if *b {
                    ctx.set_condition(c.full_life, false);
                }
            }
            ("enemyPhysicalDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.phys_damage = *n,
            ("enemyFireDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.fire_damage = *n,
            ("enemyColdDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.cold_damage = *n,
            ("enemyLightningDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.lightning_damage = *n,
            ("enemyChaosDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.chaos_damage = *n,
            ("enemyCritChance", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.crit_chance = *n,
            ("enemyCritDamage", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.crit_damage = *n,
            ("enemySpeed", ConfigValue::Number(n)) if allow_enemy_scaling => enemy.skill_time = *n / 1000.0,
            ("EHPUnluckyWorstOf", ConfigValue::Number(n)) => combat.ehp_worst_of = *n,
            _ => {}
        }
    }
}

const POSSESSED: &str = "possessed by spirit of the ";

struct HeldEffect {
    focus: f64,
    wand_more: f64,
    wand_beside_bow: bool,
}

impl HeldEffect {
    fn read<'a>(&mut self, lines: impl Iterator<Item = &'a str>) {
        for line in lines {
            self.wand_beside_bow |= line == "You can equip a Wand while wielding a Bow";
            let Some((percent, rest)) = line.split_once("% ") else {
                continue;
            };
            let Ok(percent) = percent.parse::<f64>() else {
                continue;
            };
            match rest {
                "less bonuses gained from Equipped Wand" => self.wand_more *= 1.0 - percent / 100.0,
                "reduced bonuses gained from Equipped Focus" => self.focus -= percent,
                _ => {}
            }
        }
    }
}

fn sum_alike(mods: Vec<Modifier>, parser: &ModParser) -> Vec<Modifier> {
    let all_resists = parser.stats.shared_elemental_resist;
    let mut out: Vec<(String, Modifier)> = Vec::with_capacity(mods.len());
    let mut shared = Vec::new();
    for (index, m) in mods.iter().enumerate() {
        if m.stat == all_resists {
            shared.extend(index.saturating_sub(3)..=index);
        }
    }
    for (index, m) in mods.into_iter().enumerate() {
        if parser.gem_properties.iter().any(|property| property.stat == m.stat) {
            out.push((String::new(), m));
            continue;
        }
        let key = format!("{:?}", (shared.contains(&index), m.stat, m.ty, m.flags, m.keyword_flags, &m.tags));
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, same)) if matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) => same.value += m.value,
            _ => out.push((key, m)),
        }
    }
    out.into_iter().map(|(_, m)| m).collect()
}

fn add_wildwood_empowerments(
    equipped: &[(&str, &Item)],
    bases: Option<&ItemBaseIndex>,
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    const GRANTS_BONUSES: &str = "Grants Wildwood Empowerment Bonuses based on your Charms";
    let Some(bases) = bases else { return };
    let Some((_, source)) = equipped
        .iter()
        .find(|(_, item)| item.all_mod_lines().any(|line| line.text.trim().eq_ignore_ascii_case(GRANTS_BONUSES)))
    else {
        return;
    };
    let mut charms: Vec<String> = equipped
        .iter()
        .filter(|(slot, _)| slot.starts_with("Charm"))
        .filter_map(|(_, item)| match item.rarity {
            rarity if rarity.is_unique() => Some(item.name.to_ascii_lowercase()),
            _ => bases.get(&item.base_name).map(|base| base.name.to_ascii_lowercase()),
        })
        .collect();
    charms.sort_unstable();
    charms.dedup();
    for bonus in charms.iter().filter_map(|charm| bases.charm_empowerments.get(charm)).flatten() {
        mod_db.extend(parser.parse_line(bonus, 100_000 + source.id).mods);
    }
}

fn charm_slots(mod_db: &ModDb, stats: &WellKnownStats, ctx: &EvalContext) -> usize {
    let store = mod_db.overlay(&[]);
    let fixed = store.override_val(stats.charm_limit, ctx, &mut NoopBreakdown);
    fixed.unwrap_or_else(|| store.sum(ModType::Base, stats.charm_limit, ctx, &mut NoopBreakdown)).clamp(0.0, 6.0) as usize
}

fn apply_charm_buffs(
    equipped: &[(&str, &Item)],
    bases: Option<&ItemBaseIndex>,
    parser: &ModParser,
    ctx: &mut EvalContext,
    mod_db: &mut ModDb,
) {
    add_wildwood_empowerments(equipped, bases, parser, mod_db);
    let mut buffs: Vec<(String, Vec<Modifier>)> = Vec::new();
    let store = mod_db.overlay(&[]);
    let slots = charm_slots(mod_db, &parser.stats, ctx);
    let unusable = slots == 0 || store.flag(parser.stats.cannot_use_charms, ctx);
    let mut charms: Vec<&(&str, &Item)> = equipped.iter().filter(|(slot, _)| slot.starts_with("Charm")).collect();
    charms.sort_by_key(|(slot, _)| *slot);
    ctx.set_stat_value(parser.stats.empty_charms, slots.saturating_sub(charms.iter().filter(|(slot, _)| *slot != UNWORN_CHARM).count()) as f64);
    let effect = store.sum(ModType::Inc, parser.stats.charm_effect, ctx, &mut NoopBreakdown);
    let magic_effect = store.sum(ModType::Inc, parser.stats.magic_charm_effect, ctx, &mut NoopBreakdown);
    if unusable {
        if let Some(using) = parser.cond_id("UsingCharm") {
            ctx.set_condition(using, false);
        }
        return;
    }
    let of_charm = ["FlaskChargesGenerated", "FlaskChargesGained", "FlaskChargesUsed"].map(|name| parser.resolve_pob_stat(name, None));
    for &&(_, item) in charms.iter().take(slots) {
        let Some(base) = bases.and_then(|idx| idx.for_item(item)) else { continue };
        let own_lines: Vec<String> = item
            .all_mod_lines()
            .map(|line| line.text.trim())
            .map(|text| cached_wording(text).as_deref().unwrap_or(text).to_ascii_lowercase())
            .collect();
        let own_effect: f64 = own_lines
            .iter()
            .filter_map(|line| line.strip_suffix("% increased effect").and_then(|n| n.parse::<f64>().ok()))
            .sum();
        let magic = if item.rarity == ItemRarity::Magic { magic_effect } else { 0.0 };
        let scale = 1.0 + (effect + magic + own_effect) / 100.0;
        let mut scaled = |line: &str| -> Vec<Modifier> {
            if let Some((spirit, _)) = line.strip_prefix(POSSESSED).and_then(|rest| rest.split_once(' ')) {
                return parser.parse_line(&format!("{POSSESSED}{spirit} for 20 seconds on use"), 100_000 + item.id).mods.into_vec();
            }
            let mut mods = parser.parse_line(line, 100_000 + item.id).mods.into_vec();
            mods.retain_mut(|m| {
                if parser.is_only_noted(m.stat) {
                    return false;
                }
                if m.stat == parser.stats.onslaught_flag {
                    ctx.set_condition(parser.conds.onslaught, true);
                    return false;
                }
                if of_charm.iter().any(|stats| stats.contains(&m.stat)) {
                    return false;
                }
                if m.ty != ModType::Flag {
                    m.value = scale_mod_value(parser, m, scale);
                }
                true
            });
            mods
        };
        let granted = base.charm_buffs.iter().flat_map(|line| scaled(line)).collect();
        merge_strongest(&mut buffs, base.name.clone(), granted);
        let own: Vec<Modifier> = own_lines
            .iter()
            .filter(|line| !line.ends_with("% increased duration") && !line.ends_with("% reduced duration"))
            .flat_map(|line| {
                let whole = scaled(line);
                if whole.is_empty() { scaled(line.trim_end_matches(" during effect")) } else { whole }
            })
            .collect();
        let own_key = if item.rarity.is_unique() { item.name.clone() } else { effect_key(&own) };
        // PoB never merges what a charm does to minions, so the same charm twice counts twice.
        let (on_minions, own): (Vec<Modifier>, Vec<Modifier>) = own.into_iter().partition(|m| m.stat.minion_stat().is_some());
        buffs.push((String::new(), on_minions));
        merge_strongest(&mut buffs, own_key, own);
    }
    buffs.into_iter().for_each(|(_, mods)| mod_db.extend(mods));
}

fn drop_absent_companion(set: &redux_core::SkillSet, db: &SkillDatabase, parser: &ModParser, ctx: &mut EvalContext) {
    let gems = set.groups.iter().filter(|g| g.enabled).flat_map(|g| &g.gems).filter(|g| g.enabled);
    let has_companion = gems
        .filter_map(|gem| db.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
        .any(|effect| effect.has_skill_type("CreatesCompanion"));
    if let Some(present) = parser.cond_id("CompanionInPresence").filter(|_| !has_companion) {
        ctx.set_condition(present, false);
    }
}

pub(crate) fn count_gem_attributes(counts: &mut [f64; 3], attributes: [bool; 3]) {
    let amount = if attributes.iter().filter(|&&a| a).count() > 1 { 1.0 } else { 2.0 };
    for (count, needs) in counts.iter_mut().zip(attributes) {
        if needs {
            *count += amount;
        }
    }
}

#[derive(Clone, Debug)]
pub struct HeavyStunUptime {
    pub conds: Vec<CondId>,
    pub chosen: Option<f64>,
}

impl HeavyStunUptime {
    fn configured(build: &Build, parser: &ModParser) -> Option<Self> {
        if build.game == Game::Poe1 {
            return None;
        }
        let chosen = match crate::skill_eval::config_choice(build, "enemyHeavyStunUptime")? {
            "CALCULATED" => None,
            percent => Some(percent.parse::<f64>().ok().filter(|p| *p > 0.0 && *p < 100.0)? / 100.0),
        };
        let conds = ["EnemyHeavyStunned", "EnemyStunned", "EnemyImmobilised"].iter().filter_map(|name| parser.cond_id(name)).collect();
        Some(Self { conds, chosen })
    }
}

fn used_skill_types(set: &redux_core::SkillSet, db: &SkillDatabase, skill_type: &str) -> f64 {
    let gems = set.groups.iter().filter(|g| g.enabled).flat_map(|g| &g.gems).filter(|gem| gem.enabled);
    let used: std::collections::BTreeSet<&str> = gems
        .filter_map(|gem| {
            let own = db.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
            Some(db.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id))
        })
        .flatten()
        .filter(|eff| !eff.support && eff.has_skill_type(skill_type))
        .map(|eff| eff.id.as_str())
        .collect();
    used.len() as f64
}

fn set_mote_counts(set: &redux_core::SkillSet, db: &SkillDatabase, parser: &ModParser, ctx: &mut EvalContext) {
    let mut counts = [3.0; 3];
    let socketed = set.groups.iter().filter(|g| g.enabled).flat_map(|g| g.gems.iter().skip(usize::from(g.source.is_some())));
    for gem in socketed.filter(|g| g.enabled) {
        let variant = gem.variant_id.as_deref();
        let Some(effect) = db.resolve_effect(&gem.skill_id, &gem.gem_id, variant, &gem.name_spec) else {
            continue;
        };
        let Some(info) = db.gem_for_effect(&gem.gem_id, &effect.id) else {
            continue;
        };
        if db.granted_effects(&gem.gem_id, variant, &effect.id).all(|granted| granted.support) {
            continue;
        }
        count_gem_attributes(&mut counts, info.attributes);
    }
    for (attribute, count) in ["Strength", "Dexterity", "Intelligence"].iter().zip(counts) {
        if let Some(stat) = parser.named_multiplier(&format!("{attribute}MoteSkillCount")) {
            ctx.set_stat_value(stat, count);
        }
    }
}

fn local_recovery(flask: &Item) -> f64 {
    let mut local = (0.0, 1.0);
    for line in flask.all_mod_lines() {
        let (norm, nums) = normalize_numbers(&line.text.trim().to_ascii_lowercase());
        let Some(wording) = norm.strip_suffix(" amount recovered").or_else(|| norm.strip_suffix(" life recovered")).or_else(|| norm.strip_suffix(" mana recovered")) else {
            continue;
        };
        let amount = nums.first().copied().unwrap_or(0.0);
        match wording {
            "#% increased" => local.0 += amount,
            "#% reduced" => local.0 -= amount,
            "#% more" => local.1 *= 1.0 + amount / 100.0,
            "#% less" => local.1 *= 1.0 - amount / 100.0,
            _ => {}
        }
    }
    if flask.all_mod_lines().any(|line| line.text.eq_ignore_ascii_case("No Mana Recovery")) {
        return 0.0;
    }
    (1.0 + f64::from(flask.quality) / 100.0) * (1.0 + local.0 / 100.0) * local.1
}

fn max_flask_charges(flask: &Item, base: &ItemBaseDef) -> f64 {
    let (mut flat, mut increased) = (0.0, 0.0);
    for line in flask.all_mod_lines() {
        let (norm, nums) = normalize_numbers(&line.text.trim().to_ascii_lowercase());
        let amount = nums.first().copied().unwrap_or(0.0);
        match norm.as_str() {
            "#% increased charges" | "#% increased maximum charges" => increased += amount,
            "#% reduced charges" | "#% reduced maximum charges" => increased -= amount,
            "# to maximum charges" => flat += amount,
            _ => {}
        }
    }
    (base.flask_charges + flat) * (1.0 + increased / 100.0)
}

fn parse_wrapped_lines(parser: &ModParser, lines: &[String], source: u32) -> Vec<Modifier> {
    let mut mods = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let whole = (start + 1..=lines.len())
            .take_while(|&end| end == start + 1 || !parser.any_counts(&parser.parse_line(&lines[end - 1], source).mods))
            .map(|end| (end, parser.parse_line(&lines[start..end].join(" "), source).mods))
            .find(|(_, parsed)| parser.any_counts(parsed));
        let (end, parsed) = whole.unwrap_or_else(|| {
            let mut own = granted_to_allies(parser, &lines[start], source);
            own.extend(parser.parse_line(&lines[start], source).mods);
            (start + 1, own)
        });
        mods.extend(parsed);
        start = end;
    }
    mods
}

fn flask_guard(flask: &Item, base: &ItemBaseDef, store: &redux_mods::LayeredModStore, s: &WellKnownStats, ctx: &EvalContext) -> Option<[Modifier; 2]> {
    let sink = &mut NoopBreakdown;
    let total = local_recovery(flask);
    let duration = 1.0 + store.sum(ModType::Inc, s.flask_duration, ctx, sink) / 100.0;
    let from_regen =
        if store.flag(s.mana_regen_to_flask_mana, ctx) { store.sum(ModType::Inc, s.mana_regen, ctx, sink) } else { 0.0 };
    let limit = [
        (base.flask_life, s.flask_life_recovery, s.guard_from_life_flask, 0.0),
        (base.flask_mana, s.flask_mana_recovery, s.guard_from_mana_flask, from_regen),
    ]
    .into_iter()
    .map(|(amount, recovery, guard, extra)| {
        let increased = 1.0 + (store.sum(ModType::Inc, recovery, ctx, sink) + extra) / 100.0;
        let share = store.sum(ModType::Base, guard, ctx, sink) / 100.0;
        amount * total * increased * store.more(recovery, ctx, sink) * duration * share
    })
    .fold(0.0, f64::max);
    (limit > 0.0).then(|| {
        [(s.guard_absorb_rate, ModType::Base, 100.0), (s.guard_absorb_limit, ModType::Override, limit)]
            .map(|(stat, ty, value)| Modifier::new(stat, ty, value).with_source(150_000 + flask.id))
    })
}

fn recovers(flask: &Item) -> bool {
    ["Life Flask", "Mana Flask", "Hybrid Flask"].iter().any(|kind| flask.base_name.contains(kind))
}

pub(crate) fn apply_conditional_keystones(parser: &ModParser, tree: Option<&PassiveTree>, mod_db: &mut ModDb) {
    let mut granted: Vec<Modifier> = Vec::new();
    for (name, flag) in parser.keystone_flags() {
        let Some(keystone) = tree.and_then(|t| t.keystone_by_name(name.trim_start_matches(redux_data::mod_cache::KEYSTONE))) else {
            continue;
        };
        for grant in mod_db.slice(flag) {
            for mut m in keystone.stats.iter().flat_map(|line| parser.parse_line(line, 205_000 + keystone.id).mods) {
                m.tags.extend(grant.tags.iter().cloned());
                granted.push(m);
            }
        }
    }
    granted.sort_by_key(|m| (m.source_id, m.stat));
    mod_db.extend(granted);
}

fn share_minion_life(parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    let s = parser.stats;
    let store = mod_db.overlay(&[]);
    if !store.flag(s.minion_life_applies_to_player, ctx) {
        return;
    }
    let percent = Some(store.highest(s.improved_minion_life_applies_to_player, ctx)).filter(|p| *p > 0.0).unwrap_or(100.0);
    let shared: Vec<Modifier> = mod_db
        .minion_mods()
        .iter()
        .filter(|m| m.ty == ModType::Inc && m.stat.minion_stat() == Some(s.life))
        .map(|m| Modifier { stat: s.life, value: (m.value * percent / 100.0).floor(), ..m.clone() })
        .collect();
    mod_db.extend(shared);
}

fn apply_critical_weakness(build: &Build, parser: &ModParser, mod_db: &mut ModDb) {
    let Some(config) = build.active_config_set_ref() else {
        return;
    };
    if !matches!(config.inputs.get("conditionEnemyCriticalWeakness"), Some(ConfigValue::Bool(true))) {
        return;
    }
    let stacks = match config.inputs.get("enemyCriticalWeaknessStacks") {
        Some(ConfigValue::Number(n)) => n.clamp(0.0, MAX_CRITICAL_WEAKNESS),
        _ => MAX_CRITICAL_WEAKNESS,
    };
    mod_db.add(Modifier::new(parser.stats.enemy_crit_chance_taken, ModType::Base, stacks).with_source(900_000));
}

fn apply_poe1_buffs(build: &Build, parser: &ModParser, ctx: &mut EvalContext, mod_db: &mut ModDb) {
    use crate::skill_eval::{config_checked, config_number};
    let s = parser.stats;
    let mut mods: Vec<Modifier> = Vec::new();
    let store = mod_db.overlay(&[]);
    let base = |name: &str| store.sum(ModType::Base, parser.extra_stat(name), ctx, &mut NoopBreakdown);
    if let (Some(id), Some(stacks)) = (parser.cond_id("CanHaveSoulEater"), config_number(build, "multiplierSoulEater")) {
        let most = store.override_val(parser.extra_stat("SoulEaterMax"), ctx, &mut NoopBreakdown);
        let speed = 5.0 * stacks.clamp(0.0, most.unwrap_or(45.0 + base("SoulEaterMax")));
        mods.extend([ModFlags::ATTACK, ModFlags::CAST].map(|flags| {
            Modifier::new(s.speed, ModType::Inc, speed)
                .with_flags(flags, KeywordFlags::empty())
                .with_tag(ModTag::Condition { id, neg: false })
        }));
    }
    if config_checked(build, "buffWildSavagery") && store.flag(parser.extra_stat("WildSavagery"), ctx) {
        mods.push(Modifier::new(s.phys_damage, ModType::Inc, 100.0));
        mods.push(Modifier::new(s.action_speed, ModType::Inc, 10.0));
        mods.push(Modifier::new(s.ignore_phys_reduction, ModType::Flag, 1.0));
    }
    if let Some(id) = parser.cond_id("CanInflictHallowingFlame").filter(|_| config_checked(build, "conditionEnemyHallowingFlame")) {
        let increased = config_number(build, "conditionHallowingFlameMagnitude")
            .unwrap_or_else(|| store.sum(ModType::Inc, parser.extra_stat("HallowingFlameMagnitude"), ctx, &mut NoopBreakdown));
        let flames = config_number(build, "multiplierEnemyHallowingFlame").unwrap_or(1.0);
        let gain = (25.0 * (1.0 + increased / 100.0)).floor() * flames;
        mods.push(Modifier::new(s.phys_as_extra_fire, ModType::Base, gain).with_tag(ModTag::Condition { id, neg: false }));
    }
    if config_checked(build, "useBrineCharges") && store.flag(parser.extra_stat("CanGainBrineCharges"), ctx) {
        let tag = ModTag::Multiplier { stat: parser.extra_stat("Multiplier:BrineCharge"), div: 1.0, limit: None };
        for stat in ["PhysicalDamageGainAsCold", "PhysicalDamageGainAsLightning"].iter().flat_map(|name| parser.resolve_pob_stat(name, None)) {
            mods.push(Modifier::new(stat, ModType::Base, 4.0).with_tag(tag));
        }
    }
    let harbinger = || {
        let mut lines = build.equipped_items().into_iter().flat_map(|(_, item)| item.all_mod_lines());
        lines.any(|line| line.text.contains("Greater Harbinger of Time"))
    };
    if config_checked(build, "greaterHarbingerOfTimeSlipstream") && harbinger() {
        mods.push(Modifier::new(s.action_speed, ModType::Inc, 10.0));
    }
    let spirit = config_number(build, "overrideSpiritCharges").map(|charges| charges.min(base("SpiritChargesMax").max(0.0)));
    if let (Some(stat), Some(charges)) = (parser.named_multiplier("SpiritCharge"), spirit) {
        ctx.set_stat_value(stat, charges);
    }
    mod_db.extend(mods.into_iter().map(|m| m.with_source(900_000)));
}

pub fn engulfs_in_darkness(build: &Build) -> bool {
    build.active_skill_set_ref().is_some_and(|set| {
        let gems = set.groups.iter().filter(|group| group.enabled).flat_map(|group| &group.gems);
        gems.filter(|gem| gem.enabled).any(|gem| gem.skill_id.starts_with("EngulfedInDarkness"))
    })
}

/// The flag has one name among the calculated stats and another among those kept for display.
pub(crate) fn gains_darkness(parser: &ModParser) -> Option<redux_mods::StatId> {
    let name = "Condition:CanGainDarkness";
    parser.condition_flag(name).or_else(|| parser.resolve_pob_stat(name, None).first().copied())
}

fn spend_darkness(build: &Build, parser: &ModParser, skill: &SkillInput, ctx: &mut EvalContext, mod_db: &mut ModDb) {
    use crate::skill_eval::config_checked;
    let is = |name: &str, ctx: &EvalContext| parser.skill_type_conds.get(name).is_some_and(|&id| ctx.condition(id));
    let from_stealth = ["conditionInStealth", "conditionEclipseActive"].iter().any(|option| config_checked(build, option));
    let keeps_stealth = ["Triggered", "ThrowsTrap", "DoesNotBreakStealth"].iter().any(|name| is(name, ctx));
    let ambushes = from_stealth && is("Attack", ctx) && !keeps_stealth;
    let ambushing = parser.cond_id("Ambushing");
    if let Some(ambushing) = ambushing.filter(|_| ambushes) {
        ctx.set_condition(ambushing, true);
    }
    let store = mod_db.overlay(&[]);
    let capacity = parser.extra_stat("MaximumDarkness");
    let base = 30.0 + store.sum(ModType::Base, capacity, ctx, &mut NoopBreakdown);
    let maximum = (base * scaled(&store, capacity, ctx)).floor();
    let gains = gains_darkness(parser).is_some_and(|flag| store.flag(flag, ctx));
    if !(gains || engulfs_in_darkness(build) || maximum > 30.0) {
        return;
    }
    let held = crate::skill_eval::config_number(build, "multiplierDarkness").filter(|_| !config_checked(build, "conditionEclipseActive"));
    let held = held.unwrap_or(maximum).clamp(0.0, maximum);
    let with_support = skill.darkness_cost.is_some_and(|cost| held >= cost);
    if !(ambushes || with_support) {
        return;
    }
    if let Some(ambushing) = ambushing {
        ctx.set_condition(ambushing, true);
    }
    let spent = (held * scaled(&store, parser.extra_stat("DarknessEffect"), ctx)).round();
    for (var, given) in [("DarknessExpended", true), ("DarknessConsumedByAmbush", from_stealth)] {
        if let Some(stat) = parser.named_multiplier(var).filter(|_| given) {
            ctx.set_stat_value(stat, spent);
        }
    }
    let bonus = Modifier::new(parser.stats.damage, ModType::More, 2.0 * spent);
    mod_db.add(bonus.with_flags(ModFlags::ATTACK, KeywordFlags::empty()).with_source(900_002));
}

fn scaled(store: &redux_mods::LayeredModStore, stat: redux_mods::StatId, ctx: &EvalContext) -> f64 {
    (1.0 + store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown) / 100.0) * store.more(stat, ctx, &mut NoopBreakdown)
}

fn archon_buff(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &ModDb) -> Vec<Modifier> {
    let store = mod_db.overlay(&[]);
    let chosen = crate::skill_eval::config_choice(build, "buffArchon").unwrap_or("NONE");
    if !matches!(chosen, "Elemental" | "Nature" | "Undead") || !store.flag(parser.extra_stat(&format!("CanGain{chosen}Archon")), ctx) {
        return Vec::new();
    }
    let s = parser.stats;
    let effects = [parser.extra_stat("ArchonEffect"), s.buff_effect_on_self];
    let inc: f64 = effects.iter().map(|&stat| store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown)).sum();
    let more: f64 = effects.iter().map(|&stat| store.more(stat, ctx, &mut NoopBreakdown)).product();
    let effect = (1.0 + inc / 100.0) * more;
    let damage = (25.0 * effect).floor();
    let mut mods = Vec::new();
    let mut grant = |name: &str, ty: ModType, value: f64, flags: ModFlags| {
        let stats = parser.resolve_pob_stat(name, None);
        mods.extend(stats.into_iter().map(|stat| Modifier::new(stat, ty, value).with_flags(flags, KeywordFlags::empty())));
    };
    for (name, ty) in [
        ("CritChance", ModType::Inc),
        ("CritMultiplier", ModType::Inc),
        ("ElementalResist", ModType::Base),
        ("MovementSpeed", ModType::Inc),
    ] {
        let granted = store.sum(ty, parser.extra_stat(&format!("ArchonGrant:{name}")), ctx, &mut NoopBreakdown);
        grant(name, ty, (granted * effect).trunc(), ModFlags::empty());
    }
    let of_type = |name: &str| parser.skill_type_conds.get(name).map(|&id| ModTag::Condition { id, neg: false });
    match chosen {
        "Elemental" => {
            grant("ElementalDamage", ModType::More, damage, ModFlags::SPELL);
            grant("DealNoPhysical", ModType::Flag, 1.0, ModFlags::SPELL);
            grant("DealNoChaos", ModType::Flag, 1.0, ModFlags::SPELL);
            for name in ["EnemyFreezeBuildup", "EnemyIgniteChance", "EnemyShockChance"] {
                grant(name, ModType::More, (100.0 * effect).floor(), ModFlags::SPELL);
            }
        }
        "Nature" => {
            for (stat, value) in [(s.damage, damage), (s.duration, (200.0 * effect).floor())] {
                mods.extend(of_type("Plant").map(|plant| Modifier::new(stat, ModType::More, value).with_tag(plant)));
            }
        }
        _ => mods.extend(
            of_type("CreatesUndeadMinion").map(|undead| Modifier::new(s.damage, ModType::More, damage).with_tag(undead).on_minion()),
        ),
    }
    mods
}

fn apply_poe2_buffs(build: &Build, parser: &ModParser, ctx: &mut EvalContext, mod_db: &mut ModDb) {
    use crate::skill_eval::config_number;
    let s = parser.stats;
    let mana_held = config_number(build, "manaHeldPercent").unwrap_or(100.0).clamp(0.0, 100.0);
    let mut mods = vec![Modifier::new(s.mana_held_percent, ModType::Override, mana_held)];
    if let Some(stat) = parser.named_multiplier("MissingManaTenths") {
        ctx.set_stat_value(stat, ((100.0 - mana_held) / 10.0).floor());
    }
    let store = mod_db.overlay(&[]);
    if store.flag(parser.extra_stat("DefilerBuff"), ctx) {
        mods.push(Modifier::new(s.phys_damage, ModType::More, 10.0).with_flags(ModFlags::SPELL, KeywordFlags::empty()));
    }
    if store.flag(parser.extra_stat("CanGainValour"), ctx) {
        let most = 40.0 + store.sum(ModType::Base, s.maximum_valour, ctx, &mut NoopBreakdown);
        let valour = config_number(build, "multiplierValour").unwrap_or(0.0).min(most);
        let boosted = parser.resolve_pob_stat("ArmourAndEvasion", None);
        mods.extend(boosted.into_iter().map(|stat| Modifier::new(stat, ModType::More, valour)));
    }
    let wounds = config_number(build, "multiplierFesteringWounds").unwrap_or(0.0).min(20.0);
    mods.push(Modifier::new(s.ailment_magnitude, ModType::More, 2.0 * wounds).with_flags(ModFlags::empty(), KeywordFlags::POISON));
    mods.extend(archon_buff(build, parser, ctx, mod_db));
    if store.flag(parser.extra_stat("Mysticism"), ctx) {
        let effects = [s.buff_effect_on_self, parser.extra_stat("MysticismEffect")];
        let inc: f64 = effects.iter().map(|&stat| store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown)).sum();
        let more = (15.0 * (1.0 + inc / 100.0)).floor();
        mods.push(Modifier::new(s.damage, ModType::More, more).with_flags(ModFlags::SPELL, KeywordFlags::empty()));
        mods.push(Modifier::new(parser.extra_stat("SpellCostESInsteadOfMana"), ModType::Flag, 1.0));
    }
    let doubled = store.flag(parser.extra_stat("DoubleAdaptationEffect"), ctx);
    for stat in ["Fire", "Cold", "Lightning"].iter().filter_map(|element| parser.named_multiplier(&format!("{element}Adaptation"))) {
        if doubled {
            ctx.set_stat_value(stat, 2.0 * ctx.stat_value(stat));
        }
    }
    for (stat, option) in [
        (s.bolts_past_four_seconds, "multiplierBoltsReloadedPer4Seconds"),
        (s.bolts_past_eight_seconds, "multiplierBoltsReloadedPer8Seconds"),
    ] {
        if let Some(bolts) = config_number(build, option) {
            ctx.set_stat_value(stat, bolts);
        }
    }
    mod_db.extend(mods.into_iter().map(|m| m.with_source(900_000)));
}

fn apply_config_buffs(build: &Build, parser: &ModParser, tree: Option<&PassiveTree>, mod_db: &mut ModDb) {
    use crate::skill_eval::{config_checked, config_number};
    let checked = |option: &str| config_checked(build, option);
    let count = |option: &str| config_number(build, option).unwrap_or(0.0).max(0.0);
    let mut mods: Vec<(&str, ModType, f64)> = Vec::new();
    match build.game {
        Game::Poe1 => {
            if checked("conditionOnBrineGround") {
                mods.push(("PhysicalDamageGainAsCold", ModType::Base, 10.0));
                mods.push(("PhysicalDamageGainAsLightning", ModType::Base, 10.0));
            }
            if checked("conditionEnemyOnBrineGround") {
                mods.push(("Enemy:Evasion", ModType::Inc, -25.0));
                mods.push(("Enemy:SelfShockEffect", ModType::Inc, 30.0));
            }
            mods.push(("Enemy:PhysicalDamageConvertToCold", ModType::Base, 5.0 * count("multiplierBarnacleStacks").min(10.0)));
            let rampage = (count("multiplierRampage") / 20.0).floor().min(50.0);
            if let Some(id) = parser.cond_id("EverlastingSacrifice").filter(|_| checked("EverlastingSacrifice")) {
                for stat in ["ElementalResistMax", "ChaosResistMax"].iter().flat_map(|name| parser.resolve_pob_stat(name, None)) {
                    mod_db.add(
                        Modifier::new(stat, ModType::Base, 5.0)
                            .with_source(900_000)
                            .with_tag(ModTag::Condition { id, neg: false }),
                    );
                }
            }
            for (option, name) in [
                ("trapsPerThrow", "TrapThrowCount"),
                ("minesPerThrow", "MineThrowCount"),
            ] {
                mods.push((name, ModType::Override, count(option)));
            }
            if checked("waitForMaxSeals") {
                mods.push(("UseMaxUnleash", ModType::Flag, 1.0));
            }
            if crate::skill_eval::config_choice(build, "ailmentMode") == Some("CRIT") {
                mods.push(("AilmentsOnlyFromCrit", ModType::Flag, 1.0));
            }
            mods.push(("Damage", ModType::Inc, 2.0 * rampage));
            mods.push(("MovementSpeed", ModType::Inc, rampage));
        }
        Game::Poe2 => {
            if checked("conditionShocked") {
                mods.push(("DamageTaken", ModType::Inc, 15.0));
            }
            if checked("conditionEnemyOnProfaneGround") {
                let chance = Modifier::new(parser.stats.enemy_crit_chance_taken, ModType::Inc, 100.0);
                mod_db.add(chance.with_source(900_000));
            }
            if checked("conditionEnemyMaimed") {
                mods.push(("Enemy:Evasion", ModType::Inc, -15.0));
            }
            if checked("waitForMaxSeals") {
                mods.push(("UseMaxUnleash", ModType::Flag, 1.0));
            }
            if checked("punchThroughEasyTarget") {
                let taken = Modifier::new(parser.stats.enemy_proj_taken, ModType::Inc, 15.0);
                mod_db.add(taken.with_flags(ModFlags::ATTACK, KeywordFlags::empty()).with_source(900_000));
            }
            if checked("conditionEnemyPinned") {
                mods.push(("Enemy:CannotEvade", ModType::Flag, 1.0));
            }
            if checked("conditionSprinting") {
                mods.push(("MovementSpeedFromEvasion", ModType::Inc, 50.0));
            }
            if count("guardAmount") > 0.0 {
                mods.push(("GuardAbsorbRate", ModType::Base, 100.0));
                mods.push(("GuardAbsorbLimit", ModType::Override, count("guardAmount")));
            }
            mods.push(("Shadowcloak", ModType::Base, count("multiplierShadowcloak")));
            mods.push(("DamageGainAsRandom", ModType::Base, 2.0 * count("multiplierFaerieFireStackCount").min(10.0)));
            mods.push(("Enemy:PhysicalDamageReduction", ModType::Base, config_number(build, "enemyPhysicalReduction").unwrap_or(0.0)));
        }
    }
    if let Some(id) = parser.cond_id("HaveGamblesprint") {
        let unset = if build.game == Game::Poe1 { 30.0 } else { 20.0 };
        let rolled = config_number(build, "GamblesprintMovementSpeed").unwrap_or(unset);
        let speed = Modifier::new(parser.stats.movement_speed, ModType::Inc, rolled).with_source(900_000);
        mod_db.add(speed.with_tag(ModTag::Condition { id, neg: false }));
    }
    mods.push(("Enemy:BlindEffect", ModType::Override, count("overrideBuffBlinded")));
    for (name, ty, value) in mods.into_iter().filter(|m| m.2 != 0.0) {
        for stat in parser.resolve_pob_stat(name, None) {
            mod_db.add(Modifier::new(stat, ty, value).with_source(900_000));
        }
    }
    if build.game == Game::Poe2 && checked("conditionEnemyHaunted") {
        let damaging = KeywordFlags::BLEED | KeywordFlags::IGNITE | KeywordFlags::POISON;
        mod_db.add(
            Modifier::new(parser.stats.ailment_magnitude, ModType::More, 10.0)
                .with_flags(ModFlags::empty(), damaging)
                .with_source(900_000),
        );
    }
    for (option, keystone) in [("conditionHaveArborix", "Iron Reflexes"), ("conditionHaveVulconus", "Avatar of Fire")] {
        if !checked(option) {
            continue;
        }
        if let Some(keystone) = tree.and_then(|t| t.keystone_by_name(keystone)) {
            for line in &keystone.stats {
                mod_db.extend(parser.parse_line(line, 205_000 + keystone.id).mods);
            }
        }
    }
}

fn apply_poe2_shrines(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    let s = parser.stats;
    let chosen = ["shrineBuff", "shrineBuffSecond"].map(|option| crate::skill_eval::config_choice(build, option));
    let shrines = POE2_SHRINE_BUFFS.iter().filter(|shrine| chosen.contains(&Some(shrine.option)));
    let inc = |stat| mod_db.overlay(&[]).sum(ModType::Inc, stat, ctx, &mut NoopBreakdown);
    let effect = 1.0 + (inc(s.buff_effect_on_self) + inc(s.shrine_buff_effect)) / 100.0;
    let mut mods = Vec::new();
    for shrine in shrines {
        for (nth, &(name, ty, value)) in (0..).zip(shrine.mods) {
            let value = if ty == ModType::Override { value } else { (value * effect).floor() };
            let source = crate::minion::SHRINE_SOURCE + nth;
            mods.extend(parser.resolve_pob_stat(name, None).into_iter().map(|stat| Modifier::new(stat, ty, value).with_source(source)));
        }
        if shrine.option == "Replenishing" {
            let share = ModTag::PercentStat { stat: s.mana, percent: 10.0 * effect };
            mods.push(Modifier::new(s.mana_regen, ModType::Base, 1.0).with_source(crate::minion::SHRINE_SOURCE).with_tag(share));
        }
    }
    mod_db.extend(mods);
}

fn apply_shrines(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    if build.game != Game::Poe1 {
        return apply_poe2_shrines(build, parser, ctx, mod_db);
    }
    let config = build.active_config_set_ref();
    let s = parser.stats;
    let mut shrines: Vec<Modifier> = Vec::new();
    let store = mod_db.overlay(&[]);
    let effect = 1.0
        + [s.buff_effect_on_self, s.shrine_buff_effect]
            .into_iter()
            .map(|stat| store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown))
            .sum::<f64>()
            / 100.0;
    let active = |option: &str| {
        let granted = option
            .strip_prefix("buff")
            .and_then(|name| parser.condition_flag(&format!("Condition:{name}")))
            .is_some_and(|flag| store.flag(flag, ctx));
        granted || matches!(config.and_then(|config| config.inputs.get(option)), Some(ConfigValue::Bool(true)))
    };
    for shrine in SHRINE_BUFFS {
        if !active(shrine.option)
            || shrine.option.strip_prefix("buffLesser").is_some_and(|full| active(&format!("buff{full}")))
        {
            continue;
        }
        for (nth, &(name, ty, value)) in (0..).zip(shrine.mods) {
            let scaled = if name.contains("Regen") { value * effect } else { (value * effect).floor() };
            for stat in parser.resolve_pob_stat(name, None) {
                shrines.push(Modifier::new(stat, ty, scaled).with_source(crate::minion::SHRINE_SOURCE + nth));
            }
        }
    }
    for m in shrines {
        mod_db.add(m);
    }
}

fn suffer_skitterbot_ailments(
    bots: &ReservationSummary,
    chill: Option<f64>,
    s: &redux_mods::WellKnownStats,
    ctx: &EvalContext,
    mod_db: &mut ModDb,
) {
    let (shock, scorch, bonechill) = {
        let store = mod_db.overlay(&[]);
        let sum = |stat| store.sum(ModType::Base, stat, ctx, &mut NoopBreakdown);
        let shared = sum(s.avoid_ailments)
            + sum(s.avoid_elemental_ailments)
            + if store.flag(s.suppression_avoids_ailments, ctx) { sum(s.spell_suppression) / 2.0 } else { 0.0 };
        let shock_shared = if store.flag(s.shock_avoid_is_shared, ctx) { sum(s.avoid_shock) } else { 0.0 };
        let immune = |stat| store.flag(stat, ctx) || store.flag(s.elemental_ailment_immune, ctx);
        let suffered = |value: f64, effect, avoid: f64, immune: bool, max: f64| {
            let scale = (1.0 + store.sum(ModType::Inc, effect, ctx, &mut NoopBreakdown) / 100.0)
                * store.more(effect, ctx, &mut NoopBreakdown);
            if immune || avoid >= 100.0 { 0.0 } else { (value * scale).floor().clamp(0.0, max) }
        };
        (
            suffered(bots.self_shock, s.self_shock_effect, shared + sum(s.avoid_shock), immune(s.shock_immune), 50.0),
            suffered(
                bots.self_scorch,
                s.self_scorch_effect,
                shared + sum(s.avoid_scorch) + shock_shared,
                immune(s.scorch_immune),
                30.0,
            ),
            suffered(
                chill.filter(|_| bots.self_bonechill).unwrap_or(0.0),
                s.self_chill_effect,
                shared + sum(s.avoid_chill) + shock_shared,
                immune(s.chill_immune),
                store.override_val(s.chill_max, ctx, &mut NoopBreakdown).unwrap_or(30.0),
            ) * if store.flag(s.self_chill_reversed, ctx) { -1.0 } else { 1.0 },
        )
    };
    if bonechill != 0.0 {
        mod_db.add(Modifier::new(s.cold_damage_taken, ModType::Inc, bonechill).with_source(390_003));
    }
    if shock > 0.0 {
        mod_db.add(Modifier::new(s.damage_taken, ModType::Inc, shock).with_source(390_001));
    }
    if scorch > 0.0 {
        for stat in [s.fire_resist, s.cold_resist, s.lightning_resist] {
            mod_db.add(Modifier::new(stat, ModType::Base, -scorch).with_source(390_002));
        }
    }
}

fn apply_pantheon(build: &Build, parser: &ModParser, mod_db: &mut ModDb) {
    if build.game != Game::Poe1 {
        return;
    }
    let config = build.active_config_set_ref();
    let god = |option: &str, saved: &Option<String>| match config.and_then(|cs| cs.inputs.get(option)) {
        Some(ConfigValue::String(name)) => Some(name.clone()),
        _ => saved.clone().filter(|_| build.config_sets.len() < 2),
    };
    let gods = [
        god("pantheonMajorGod", &build.pantheon_major),
        god("pantheonMinorGod", &build.pantheon_minor),
    ];
    for bonus in PANTHEON_BONUSES {
        if !gods.iter().flatten().any(|g| g == bonus.god) {
            continue;
        }
        let tag = match bonus.gate {
            PantheonGate::Always => None,
            PantheonGate::When { cond, neg } => match parser.cond_id(cond) {
                Some(id) => Some(ModTag::Condition { id, neg }),
                None if neg => None,
                None => continue,
            },
            PantheonGate::Per { count, limit } => {
                let Some(stat) = parser.named_multiplier(count) else {
                    continue;
                };
                Some(ModTag::Multiplier { stat, div: 1.0, limit: Some(limit) })
            }
        };
        for stat in parser.resolve_pob_stat(bonus.stat, None) {
            let mut m = Modifier::new(stat, bonus.ty, bonus.value).with_source(700_000);
            m.tags.extend(tag);
            m.flags = bonus.flags;
            mod_db.add(m);
        }
    }
}

fn apply_unnatural_instinct(
    build: &Build,
    spec: &redux_core::PassiveSpec,
    tree: &PassiveTree,
    conquest: &Conquest,
    lines: &mut Vec<(u32, String)>,
) -> rustc_hash::FxHashSet<u32> {
    let mut granting = spec.allocated.iter().copied().collect::<rustc_hash::FxHashSet<u32>>();
    for (socket, jewel) in build.active_jewels() {
        if build.game != Game::Poe1 {
            continue;
        }
        let has_line = |wanted: &str| jewel.all_mod_lines().any(|line| line.text.trim() == wanted);
        let kinds = [("Small", redux_core::NodeKind::Normal), ("Notable", redux_core::NodeKind::Notable)];
        let named = |start: &str, end: &str| {
            kinds.iter().find(|(name, _)| has_line(&format!("{start} {name} {end}"))).map(|&(_, kind)| kind)
        };
        let silenced = named("Allocated", "Passive Skills in Radius grant nothing");
        let granted_kind = named("Grants all bonuses of Unallocated", "Passive Skills in Radius");
        if silenced.is_none() && granted_kind.is_none() {
            continue;
        }
        let radius = poe1_radius(jewel.radius.as_deref().or(Some("Small")));
        let affected = |node: &redux_core::Node, kind: Option<redux_core::NodeKind>| {
            Some(node.kind) == kind
                && node.ascendancy.is_none()
                && tree.node_distance(node.id, socket).is_some_and(|d| d <= radius)
        };
        let keeps = |id: &u32| {
            conquest.nodes.contains_key(id) || !tree.node_by_id(*id).is_some_and(|node| affected(node, silenced))
        };
        lines.retain(|(id, _)| keeps(id));
        granting.retain(keeps);
        for node in tree.nodes().iter().filter(|n| affected(n, granted_kind) && !spec.allocated.contains(&n.id)) {
            granting.insert(node.id);
            let stats = conquest.own_lines(node);
            let mut granted: Vec<(u32, String)> =
                stats.iter().flat_map(|(id, stat)| stat.lines().map(|line| (*id, line.to_string()))).collect();
            conquest.rewrite(&mut granted);
            if granted.is_empty() {
                granted = conquest.added(node.id);
            }
            lines.extend(granted);
        }
    }
    granting
}

fn shares_only_with_allies(line: &str) -> bool {
    ["allies within ", "nearby allies ", "nearby allies' "].iter().any(|prefix| line.starts_with(prefix))
}

fn granted_to_allies(parser: &ModParser, line: &str, source: u32) -> smallvec::SmallVec<[Modifier; 4]> {
    let line = line.trim().to_ascii_lowercase();
    if !shares_only_with_allies(&line) {
        return Default::default();
    }
    let mut mods = parser.parse_line(&format!("{ALLY_LINE}{line}"), source).mods;
    mods.retain(|m| m.stat.minion_stat().is_some());
    for m in mods.iter_mut().filter(|m| !m.reaches_allies()) {
        m.tags.retain(|tag| !matches!(tag, ModTag::MinionSide));
        m.tags.push(ModTag::AllySide);
    }
    mods
}

fn count_own_sockets(modifier: &mut Modifier, parser: &ModParser, item: &Item) {
    if !modifier.tags.iter().any(|tag| matches!(tag, ModTag::Multiplier { .. })) {
        return;
    }
    for (letter, colour) in [('R', "Red"), ('G', "Green"), ('B', "Blue"), ('W', "White")] {
        let own = crate::cache_bridge::resolve_multiplier_stat(parser, &format!("{colour}SocketIn{{SlotName}}"));
        let is_own = |tag: &ModTag| matches!(tag, ModTag::Multiplier { stat, .. } if Some(*stat) == own);
        if modifier.tags.iter().any(is_own) {
            modifier.tags.retain(|tag| !is_own(tag));
            modifier.value *= item.sockets.matches(letter).count() as f64;
        }
    }
}

fn count_own_gems(
    modifier: &mut Modifier,
    parser: &ModParser,
    build: &Build,
    skills: Option<&SkillDatabase>,
    item: &Item,
    slot: &str,
) {
    let counts = modifier.tags.iter().any(|tag| matches!(tag, ModTag::Multiplier { .. }));
    let Some(skills) = skills.filter(|_| counts) else { return };
    for (place, colour) in ["Red", "Green", "Blue"].into_iter().enumerate() {
        let own = parser.named_multiplier(&format!("Socketed{colour}GemsIn{{SlotName}}"));
        let is_own = |tag: &ModTag| matches!(tag, ModTag::Multiplier { stat, .. } if Some(*stat) == own);
        if !modifier.tags.iter().any(is_own) {
            continue;
        }
        let sockets = item.sockets.chars().filter(|c| "RGBW".contains(*c)).count();
        let groups = build.active_skill_set_ref().into_iter().flat_map(|set| &set.groups);
        let socketed = groups
            .filter(|group| group.enabled && group.source.is_none() && group.slot.as_deref() == Some(slot))
            .flat_map(|group| group.gems.iter().filter(|gem| gem.enabled));
        let colours = socketed.take(sockets).filter(|gem| {
            let info = skills
                .gem_for_variant(gem.variant_id.as_deref(), &gem.skill_id)
                .or_else(|| skills.gem_for_effect(&gem.gem_id, &gem.skill_id));
            info.is_some_and(|info| info.tags.contains(["strength", "dexterity", "intelligence"][place]))
        });
        modifier.value *= colours.count() as f64;
        modifier.tags.retain(|tag| !is_own(tag));
    }
}

fn count_own_jewels(modifier: &mut Modifier, parser: &ModParser, equipped: &[(&str, &Item)], slot: &str) -> bool {
    for kind in ["Ghastly", "Hypnotic", "Murderous", "Searching"] {
        let socketed = || {
            let own = equipped.iter().filter(|(s, _)| s.split_once(" Abyssal Socket").is_some_and(|(parent, _)| parent == slot));
            own.filter(|(_, jewel)| jewel.base_name.starts_with(kind)).count() as f64
        };
        if let Some(own) = crate::cache_bridge::resolve_multiplier_stat(parser, &format!("{kind}EyeJewelIn{{SlotName}}")) {
            let is_own = |tag: &ModTag| matches!(tag, ModTag::Multiplier { stat, .. } if *stat == own);
            if modifier.tags.iter().any(is_own) {
                modifier.tags.retain(|tag| !is_own(tag));
                modifier.value *= socketed();
            }
        }
        if let Some(own) = parser.cond_id(&format!("Have{kind}EyeJewelIn{{SlotName}}")) {
            let is_own = |tag: &ModTag| matches!(tag, ModTag::Condition { id, .. } if *id == own);
            if modifier.tags.iter().any(is_own) {
                modifier.tags.retain(|tag| !is_own(tag));
                if socketed() == 0.0 {
                    return false;
                }
            }
        }
    }
    true
}

fn apply_guardian_items(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    const SLOTS: [&str; 6] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots"];
    if build.game != Game::Poe1 {
        return;
    }
    let Some(item_set) = crate::minion::guardian_item_set(build) else {
        return;
    };
    let s = parser.stats;
    let on_self = [s.buff_effect_on_self, s.aura_effect_on_self];
    let store = mod_db.overlay(&[]);
    let inc: f64 = on_self.iter().map(|&e| store.sum(ModType::Inc, e, ctx, &mut NoopBreakdown)).sum();
    let more: f64 = on_self.iter().map(|&e| store.more(e, ctx, &mut NoopBreakdown)).product();
    let scale = (1.0 + inc / 100.0) * more;
    let worn: Vec<&Item> = SLOTS.iter().filter_map(|slot| build.items.get(item_set.slots.get(*slot)?)).collect();
    let scorch_inc: f64 = worn
        .iter()
        .flat_map(|item| item.all_mod_lines())
        .flat_map(|line| parser.parse_line(line.text.trim(), 0).mods)
        .filter(|m| m.stat == s.enemy_scorch_effect)
        .map(|m| m.value)
        .sum();
    for item in worn {
        for line in item.all_mod_lines() {
            let text = line.text.to_ascii_lowercase();
            let shared = ["allies within ", "you and allies within ", "nearby allies ", "you and nearby allies "]
                .iter()
                .any(|prefix| text.starts_with(prefix));
            let debuff = text.starts_with("enemies ") || text.starts_with("nearby enemies ") || text.starts_with("nearby enemy monsters ");
            let source = 720_000 + item.id;
            if !shared && !debuff {
                continue;
            }
            let mut parsed = parser.parse_line(&format!("{ALLY_LINE}{text}"), source).mods;
            if parsed.is_empty() {
                let spoken = match text.starts_with("allies ") || text.starts_with("nearby allies ") {
                    true => format!("You and {text}"),
                    false => line.text.trim().to_string(),
                };
                parsed = parser.parse_line(&spoken, source).mods;
            }
            for mut m in parsed {
                count_own_sockets(&mut m, parser, item);
                if m.stat == s.scorch_base {
                    m.stat = s.scorch_override;
                    m.value *= 1.0 + scorch_inc / 100.0;
                }
                if shared && matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                    m.value = scale_mod_value(parser, &m, scale);
                }
                mod_db.add(m);
            }
        }
    }
}

fn apply_damage_to_aura_effect(parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    use redux_mods::KeywordFlags as Kw;
    let s = parser.stats;
    let damage = [s.phys_damage, s.lightning_damage, s.cold_damage, s.fire_damage, s.chaos_damage];
    let keywords = [Kw::PHYSICAL, Kw::LIGHTNING, Kw::COLD, Kw::FIRE, Kw::CHAOS];
    for i in 0..5 {
        let store = mod_db.overlay(&[]);
        if !store.flag(s.damage_scales_aura[i], ctx) {
            continue;
        }
        let share = store.sum(ModType::Base, s.damage_scales_aura_share[i], ctx, &mut NoopBreakdown) / 100.0;
        let mut left = Some(store.highest(s.damage_scales_aura_limit[i], ctx)).filter(|limit| *limit > 0.0).unwrap_or(f64::INFINITY);
        let mut converted = Vec::new();
        store.for_each_matching(damage[i], ModType::Inc, ctx, |value, source| {
            let effect = (value * share).floor().min(left);
            left -= effect.max(0.0);
            converted.push((effect, source));
        });
        for (effect, source) in converted {
            mod_db.add(Modifier::new(s.aura_effect, ModType::Inc, effect).with_source(source).with_flags(ModFlags::empty(), keywords[i]));
        }
    }
}

fn apply_embraced_madness(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    if !parser.cond_id("AffectedByGloriousMadness").is_some_and(|id| ctx.condition(id)) {
        return;
    }
    let stacks = crate::skill_eval::config_number(build, "touchedDebuffsCount").unwrap_or(10.0).min(10.0);
    if parser.cond_id("CanInflictMania").is_some_and(|id| ctx.condition(id))
        || parser.condition_flag("Condition:CanInflictMania").is_some_and(|stat| mod_db.overlay(&[]).flag(stat, ctx))
    {
        let mania = crate::skill_eval::config_number(build, "maniaDebuffsCount").unwrap_or(15.0).min(15.0);
        mod_db.add(Modifier::new(parser.stats.enemy_damage_taken, ModType::Inc, 4.0 * mania).with_source(390_009));
    }
    for (name, per_stack) in [
        ("DamageTaken", 6.0),
        ("ActionSpeed", -6.0),
        ("FlaskEffect", -9.0),
        ("FlaskChargesGained", -9.0),
        ("LifeRecoveryRate", -9.0),
        ("EnergyShieldRecoveryRate", -9.0),
    ] {
        for stat in parser.resolve_pob_stat(name, None) {
            mod_db.add(Modifier::new(stat, ModType::Inc, per_stack * stacks).with_source(390_009));
        }
    }
}

fn apply_party_effects(build: &Build, parser: &ModParser, ctx: &EvalContext, mod_db: &mut ModDb) {
    let s = parser.stats;
    let store = mod_db.overlay(&[]);
    let on_self = [s.buff_effect_on_self, s.aura_effect_on_self];
    let inc: f64 = on_self.iter().map(|&e| store.sum(ModType::Inc, e, ctx, &mut NoopBreakdown)).sum();
    let more: f64 = on_self.iter().map(|&e| store.more(e, ctx, &mut NoopBreakdown)).product();
    let other_effects = build
        .party_auras
        .lines()
        .map(str::trim)
        .skip_while(|l| *l != "otherEffects")
        .take_while(|l| *l != "---");
    for line in other_effects {
        let fields: Vec<&str> = line.split('|').collect();
        let &[_, effect, value, _, name, ty, "-", "-", ..] = fields.as_slice() else {
            continue;
        };
        let ty = match ty {
            "BASE" => ModType::Base,
            "INC" => ModType::Inc,
            "MORE" => ModType::More,
            "FLAG" => ModType::Flag,
            "MAX" => ModType::Override,
            _ => continue,
        };
        let value = if value == "true" { 1.0 } else { value.parse().unwrap_or(0.0) };
        let unscalable = ty == ModType::Flag || line.contains("unscalable=true");
        let scale = if unscalable { 1.0 } else { (effect.parse().unwrap_or(100.0) + inc) / 100.0 * more };
        for stat in parser.resolve_pob_stat(name, None) {
            let shared = Modifier::new(stat, ty, scale_buff_value(name, value, scale)).with_source(710_000);
            mod_db.add(shared.clone().on_ally());
            mod_db.add(shared);
        }
    }
}

fn attacking_by_default(build: &Build) -> Build {
    let gem = redux_core::Gem {
        skill_id: if build.game == Game::Poe1 { "Melee" } else { "MeleeUnarmedPlayer" }.to_string(),
        level: 1,
        count: 1,
        enabled: true,
        enable_global: [true, true],
        ..Default::default()
    };
    let own_group = build.main_group_ref().cloned().unwrap_or_default();
    let group = redux_core::SocketGroup { enabled: true, main_active_skill: 1, gems: vec![gem], source: None, slot: None, ..own_group };
    let mut own = build.clone();
    let active = own.active_skill_set_ref().map_or(0, |set| set.id);
    if let Some(set) = own.skill_sets.iter_mut().find(|set| set.id == active) {
        set.groups.push(group);
        own.main_socket_group = set.groups.len() as u32;
    }
    own
}

fn apply_config_targets(build: &Build, parser: &ModParser, ctx: &mut EvalContext) {
    ctx.set_stat_value(
        parser.stats.enemy_distance,
        match build.game {
            Game::Poe1 => crate::skill_eval::config_number(build, "projectileDistance").unwrap_or(40.0),
            Game::Poe2 => crate::skill_eval::config_number(build, "enemyDistance").unwrap_or(20.0),
        },
    );
    if ctx.condition(parser.conds.banner_planted) {
        if let Some(valour) = crate::cache_bridge::resolve_multiplier_stat(parser, "BannerValour") {
            let placed = crate::skill_eval::config_number(build, "bannerValour").unwrap_or(0.0);
            ctx.set_stat_value(valour, placed.min(50.0));
        }
        if let Some(near_banner) = parser.cond_id("AffectedByPlacedBanner") {
            ctx.set_condition(near_banner, true);
        }
    }
    let config = build.active_config_set_ref();
    let chosen = |option: &str| {
        config.and_then(|cs| cs.inputs.get(option).or_else(|| cs.placeholders.get(option)))
    };
    let mut counts: rustc_hash::FxHashMap<redux_mods::StatId, f64> = rustc_hash::FxHashMap::default();
    let mut apply_target = |target: &ConfigTarget, input: f64| {
        match *target {
            ConfigTarget::Condition(id, None) if input != 0.0 => ctx.set_condition(id, true),
            ConfigTarget::Condition(id, Some((min, max))) if (min..=max).contains(&input) => {
                ctx.set_condition(id, true);
            }
            ConfigTarget::Condition(..) => {}
            ConfigTarget::Fixed(stat, value) => *counts.entry(stat).or_default() += value,
            ConfigTarget::Input(stat, max) => *counts.entry(stat).or_default() += input.min(max),
            ConfigTarget::Offset { stat, min, max, sign, offset } => {
                *counts.entry(stat).or_default() += input.min(max).max(min) * sign + offset;
            }
        }
    };
    for (option, targets) in &parser.config_choices {
        let choice = match chosen(option) {
            Some(ConfigValue::String(choice)) => choice.clone(),
            Some(ConfigValue::Number(n)) => n.to_string(),
            Some(_) => continue,
            None => match parser.config_default_choices.iter().find(|(own, _)| own == option) {
                Some((_, choice)) => choice.clone(),
                None => continue,
            },
        };
        for (_, target) in targets.iter().filter(|(value, _)| *value == choice) {
            apply_target(target, 1.0);
        }
    }
    let mut apply = |option: &str, input: f64| {
        let input = match option {
            "configSpectralTigerCount" => input.min(5.0),
            "configSpectralWolfCount" => input.min(10.0),
            _ => input,
        };
        for target in parser.config_targets.get(option).into_iter().flatten() {
            apply_target(target, input);
        }
    };
    let stunned_or_warcry_gated = |option: &str| {
        let needs_recent = match option {
            "multiplierWarcryUsedRecently" => "conditionUsedWarcryRecently",
            "multiplierStunnedRecently" => "conditionStunnedRecently",
            _ => return false,
        };
        build.game == Game::Poe2 && !matches!(chosen(needs_recent), Some(ConfigValue::Bool(true)))
    };
    for option in parser.config_targets.keys() {
        if stunned_or_warcry_gated(option) {
            continue;
        }
        match chosen(option) {
            Some(ConfigValue::Bool(true)) => apply(option, 1.0),
            Some(ConfigValue::Number(n)) => apply(option, *n),
            _ => {}
        }
    }
    for option in &parser.config_default_on {
        if chosen(option).is_none() {
            apply(option, 1.0);
        }
    }
    for (option, value) in &parser.config_default_values {
        if chosen(option).is_none() && !stunned_or_warcry_gated(option) {
            apply(option, *value);
        }
    }
    for (stat, count) in counts {
        ctx.set_stat_value(stat, count);
    }
}

fn percent_before(item: &Item, suffix: &str) -> f64 {
    item.all_mod_lines()
        .filter_map(|l| l.text.to_ascii_lowercase().split_once(suffix)?.0.trim().parse::<f64>().ok())
        .sum()
}

pub(crate) fn corrupted_jewel_effect(
    build: &Build,
    tree: Option<&PassiveTree>,
    jewels: &[(u32, &Item)],
    socket: u32,
    item: &Item,
) -> f64 {
    let sinister = build.game == Game::Poe2 && redux_core::build::ITEM_GRANTED_SOCKETS.contains(&socket);
    let holds_jewel_itself = build.game == Game::Poe2
        && tree.and_then(|tree| tree.node_by_id(socket)).is_some_and(|node| node.kind != redux_core::NodeKind::Socket);
    let suffix = match item.rarity {
        ItemRarity::Magic => "% increased effect of jewel socket passive skills containing corrupted magic jewels",
        ItemRarity::Rare => "% increased effect of jewel socket passive skills containing corrupted rare jewels",
        _ => return 0.0,
    };
    if !item.corrupted || sinister || holds_jewel_itself {
        return 0.0;
    }
    jewels.iter().map(|(_, jewel)| percent_before(jewel, suffix)).sum::<f64>() / 100.0
}

fn jewel_effect_scale(
    build: &Build,
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    jewels: &[(u32, &Item)],
    socket: u32,
    item: &Item,
) -> f64 {
    let sinister = build.game == Game::Poe2 && redux_core::build::ITEM_GRANTED_SOCKETS.contains(&socket);
    let mut scale = 1.0 + corrupted_jewel_effect(build, tree, jewels, socket, item);
    if let Some(node) = tree.and_then(|tree| tree.node_by_id(socket)) {
        const SOCKETED: &str = "% increased effect of bonuses gained from socketed jewel";
        scale += node.stats.iter().filter_map(|line| line.to_ascii_lowercase().strip_suffix(SOCKETED)?.parse::<f64>().ok()).sum::<f64>() / 100.0;
    }
    let per_node: f64 = item
        .all_mod_lines()
        .filter_map(|l| {
            let lower = l.text.to_ascii_lowercase();
            let rest = lower.strip_prefix("this jewel's socket has ")?;
            rest.split_once("% increased effect per allocated passive skill between")?.0.parse::<f64>().ok()
        })
        .sum();
    if per_node > 0.0 && !sinister {
        if let (Some(tree), Some(spec)) = (tree, build.active_spec_ref()) {
            let distance = match &build.settled_distances {
                Some(settled) => settled.get(&socket).copied().unwrap_or(0),
                None => spec.distance_to_class_start(tree, socket, &cluster_links(build, tree, bases)),
            };
            scale += f64::from(distance) * per_node / 100.0;
        }
    }
    scale
}

fn socketed_abyss_scale(equipped: &[(&str, &Item)], slot: &str) -> f64 {
    let Some((parent, _)) = slot.split_once(" Abyssal Socket") else {
        return 1.0;
    };
    equipped
        .iter()
        .find(|(s, _)| *s == parent)
        .map_or(1.0, |(_, item)| 1.0 + percent_before(item, "% increased effect of socketed abyss jewels") / 100.0)
}

fn apply_poe1_cluster_jewels(
    build: &Build,
    spec: &redux_core::PassiveSpec,
    tree: &PassiveTree,
    bases: Option<&ItemBaseIndex>,
    parser: &ModParser,
    keystones: &mut KeystonesHeld,
    mod_db: &mut ModDb,
) -> usize {
    let mut notable_count = 0;
    if build.game != Game::Poe1 {
        return notable_count;
    }
    for (socket_id, jewel) in build.active_jewels() {
        if !jewel.base_name.contains("Cluster Jewel") {
            continue;
        }
        let size = ClusterSize::of_base(&jewel.base_name);
        let Some(prefix) = cluster_subgraph_prefix(build, tree, socket_id, size.index()) else {
            continue;
        };
        let allocated = |position: u32| spec.allocated.contains(&(prefix + position));
        let cluster = ClusterLayout::read(jewel, size, tree, bases);
        if let Some(node) = cluster.keystone {
            if allocated(0) && keystones.take(&node.stats) {
                add_node_stats(node, prefix, parser, mod_db);
            }
            continue;
        }

        for (node, &position) in cluster.notables.iter().zip(&cluster.notable_positions) {
            if allocated(position) {
                notable_count += 1;
                add_node_stats(node, prefix + position, parser, mod_db);
            }
        }
        let scale = 1.0 + cluster.effect_inc / 100.0;
        for &position in cluster.small_positions.iter().filter(|&&position| allocated(position)) {
            for grant in &cluster.small_grants {
                for mut m in parser.parse_line(grant, prefix + position).mods {
                    if matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                        m.value = scale_mod_value(parser, &m, scale);
                    }
                    mod_db.add(m);
                }
            }
        }
    }
    notable_count
}

/// The allocated notables and keystones that cluster jewels add, with the id each has on the tree.
pub fn cluster_passives<'a>(build: &'a Build, tree: &'a PassiveTree, bases: Option<&ItemBaseIndex>) -> Vec<(u32, &'a redux_core::Node)> {
    let Some(spec) = build.active_spec_ref().filter(|_| build.game == Game::Poe1) else { return Vec::new() };
    let mut out = Vec::new();
    for (socket, jewel) in build.active_jewels().into_iter().filter(|(_, jewel)| jewel.base_name.contains("Cluster Jewel")) {
        let size = ClusterSize::of_base(&jewel.base_name);
        let Some(prefix) = cluster_subgraph_prefix(build, tree, socket, size.index()) else { continue };
        let cluster = ClusterLayout::read(jewel, size, tree, bases);
        match cluster.keystone {
            Some(node) => out.push((prefix, node)),
            None => out.extend(cluster.notable_positions.iter().map(|position| prefix + position).zip(cluster.notables)),
        }
    }
    out.retain(|(id, _)| spec.allocated.contains(id));
    out
}

struct ClusterLayout<'a> {
    effect_inc: f64,
    small_grants: Vec<&'a str>,
    notables: Vec<&'a redux_core::Node>,
    keystone: Option<&'a redux_core::Node>,
    sockets: usize,
    notable_positions: Vec<u32>,
    small_positions: Vec<u32>,
}

impl<'a> ClusterLayout<'a> {
    fn read(jewel: &'a Item, size: ClusterSize, tree: &'a PassiveTree, bases: Option<&ItemBaseIndex>) -> Self {
        let mut node_count = None;
        let mut sockets = 0usize;
        let mut nothingness = 0usize;
        let mut effect_inc = 0.0f64;
        let mut small_grants: Vec<&str> = Vec::new();
        let mut notables: Vec<&redux_core::Node> = Vec::new();
        let mut keystone = None;
        for line in jewel.all_mod_lines() {
            let text = line.text.trim();
            let lower = text.to_ascii_lowercase();
            let (norm, nums) = normalize_numbers(&lower);
            let first = nums.first().copied().unwrap_or(0.0);
            if let Some(grant) = text
                .strip_prefix("Added Small Passive Skills grant: ")
                .or_else(|| text.strip_prefix("Added Small Passive Skills also grant: "))
            {
                small_grants.push(grant);
            } else if lower.contains("added passive skill") && lower.contains("jewel socket") {
                sockets = first as usize;
            } else if let Some(name) = text.strip_prefix("1 Added Passive Skill is ") {
                notables.extend(tree.notable_by_name(name));
            } else if norm.starts_with("adds # jewel socket passive skill") {
                sockets = first as usize;
            } else if norm.starts_with("adds # small passive skill") {
                nothingness = first as usize;
            } else if norm.starts_with("adds # passive skill") {
                node_count = Some(size.clamp_nodes(first as usize));
            } else if let Some(name) = text.strip_prefix("Adds ") {
                keystone = keystone.or_else(|| tree.keystone_by_name(name));
            } else if norm == "added small passive skills have #% increased effect" {
                effect_inc += first;
            }
        }
        notables.sort_by_key(|n| bases.and_then(|b| b.cluster_notable_order(&n.name)));
        let nodes = node_count.unwrap_or(sockets + notables.len() + nothingness);
        let notable_positions = size.notable_positions(nodes, sockets, notables.len());
        let small_positions = size.small_positions(nodes, sockets, &notable_positions);
        Self { effect_inc, small_grants, notables, keystone, sockets, notable_positions, small_positions }
    }
}

/// A cluster in a larger socket has its sockets on the smaller ring. Older saves hold them on the larger one.
pub fn move_old_cluster_sockets(build: &mut Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) {
    let index = build.active_spec.saturating_sub(1);
    let Some(spec) = build.specs.get_mut(index) else { return };
    let taken = |id: &&u32| spec.allocated.contains(id) && tree.node_by_id(**id).is_some_and(|node| node.expansion_jewel.is_some());
    let mut parents: Vec<u32> = spec.jewel_sockets.keys().filter(taken).copied().collect();
    parents.sort_unstable_by_key(|id| (std::cmp::Reverse(tree.node_by_id(*id).and_then(|node| node.expansion_jewel).map(|own| own.size)), *id));
    for parent in parents {
        let jewel = spec.jewel_sockets.get(&parent).and_then(|id| build.items.get(id)).filter(|jewel| jewel.base_name.contains("Cluster Jewel"));
        let Some((jewel, size)) = jewel.map(|jewel| (jewel, ClusterSize::of_base(&jewel.base_name))).filter(|(_, size)| in_larger_socket(tree, parent, *size)) else { continue };
        for (_, slot) in size.socket_slots(ClusterLayout::read(jewel, size, tree, bases).sockets) {
            move_socket(spec, socket_inside(tree, parent, slot), downsized_socket(tree, parent, slot));
        }
    }
}

fn move_socket(spec: &mut redux_core::PassiveSpec, from: Option<u32>, to: Option<u32>) -> Option<u32> {
    let (from, to) = (from?, to?);
    if !spec.jewel_sockets.contains_key(&to) {
        spec.jewel_sockets.remove(&from).map(|jewel| spec.jewel_sockets.insert(to, jewel));
    }
    if spec.allocated.remove(&from) {
        spec.allocated.insert(to);
    }
    Some(to)
}

/// Jewels in the sockets of a cluster jewel that is gone or has fewer sockets leave with them.
pub(crate) fn drop_lost_cluster_sockets(build: &mut Build, socket: u32, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) {
    let index = build.active_spec.saturating_sub(1);
    let index = if index < build.specs.len() { index } else { 0 };
    let Some(spec) = build.specs.get_mut(index) else { return };
    let new = spec.jewel_sockets.get(&socket).and_then(|id| build.items.get(id)).filter(|jewel| jewel.base_name.contains("Cluster Jewel"));
    let slots = new.map(|jewel| (ClusterSize::of_base(&jewel.base_name), jewel)).filter(|(size, _)| in_larger_socket(tree, socket, *size));
    let slots = slots.map(|(size, jewel)| size.socket_slots(ClusterLayout::read(jewel, size, tree, bases).sockets));
    let mut moved: Vec<u32> = Vec::new();
    for (_, slot) in slots.into_iter().flatten() {
        moved.extend(move_socket(spec, socket_inside(tree, socket, slot), downsized_socket(tree, socket, slot)));
    }
    let mut parents = vec![socket];
    while let Some(parent) = parents.pop() {
        let jewel = spec.jewel_sockets.get(&parent).and_then(|id| build.items.get(id));
        let slots = jewel.filter(|jewel| jewel.base_name.contains("Cluster Jewel")).map(|jewel| {
            let size = ClusterSize::of_base(&jewel.base_name);
            size.socket_slots(ClusterLayout::read(jewel, size, tree, bases).sockets)
        });
        let child = |id: &u32| tree.node_by_id(*id).and_then(|n| n.expansion_jewel).filter(|e| e.parent == Some(parent));
        let has = |index: u8| slots.iter().flatten().any(|&(_, slot)| slot == index);
        let lost: Vec<u32> = spec.jewel_sockets.keys().filter(|id| !moved.contains(id) && child(id).is_some_and(|e| !has(e.index))).copied().collect();
        for id in lost {
            spec.jewel_sockets.remove(&id);
            parents.push(id);
        }
    }
}

pub fn cluster_links(
    build: &Build,
    tree: &PassiveTree,
    bases: Option<&ItemBaseIndex>,
) -> rustc_hash::FxHashMap<u32, Vec<u32>> {
    let mut links: rustc_hash::FxHashMap<u32, Vec<u32>> = rustc_hash::FxHashMap::default();
    for cluster in cluster_parts(build, tree, bases) {
        let mut ring: Vec<(u32, u32)> = cluster.notables.iter().map(|&(at, _)| at).chain(cluster.small.iter().copied()).map(|at| (at, cluster.first_id + at)).collect();
        ring.extend(&cluster.sockets);
        ring.sort_unstable();
        let mut join = |a: u32, b: u32| {
            links.entry(a).or_default().push(b);
            links.entry(b).or_default().push(a);
        };
        for pair in ring.windows(2) {
            join(pair[0].1, pair[1].1);
        }
        if cluster.keystone.is_some() {
            join(cluster.parent, cluster.first_id);
        }
        if let (Some(first), Some(last)) = (ring.first(), ring.last()) {
            join(cluster.parent, first.1);
            if cluster.size > 0 {
                join(first.1, last.1);
            }
        }
    }
    links
}

/// The passives one PoE1 cluster jewel adds to the tree, by their place on its ring.
#[derive(Clone, Debug, Default)]
pub struct ClusterParts {
    pub parent: u32,
    pub first_id: u32,
    /// 0 for a small cluster, 1 for medium and 2 for large.
    pub size: u32,
    pub keystone: Option<u32>,
    pub notables: Vec<(u32, u32)>,
    pub small: Vec<u32>,
    pub sockets: Vec<(u32, u32)>,
}

pub fn cluster_parts(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) -> Vec<ClusterParts> {
    let mut out = Vec::new();
    let jewels = build.active_jewels();
    let clusters: rustc_hash::FxHashMap<u32, &Item> = jewels.into_iter().filter(|(_, jewel)| jewel.base_name.contains("Cluster Jewel")).collect();
    let on_tree = |id: &u32| tree.node_by_id(*id).and_then(|node| node.expansion_jewel).is_none_or(|own| own.parent.is_none());
    let mut open: Vec<u32> = clusters.keys().copied().filter(on_tree).collect();
    let mut joined: rustc_hash::FxHashSet<u32> = rustc_hash::FxHashSet::default();
    while let Some(parent) = open.pop() {
        let Some(jewel) = clusters.get(&parent).filter(|_| joined.insert(parent)) else { continue };
        let size = ClusterSize::of_base(&jewel.base_name);
        let Some(prefix) = cluster_subgraph_prefix(build, tree, parent, size.index()) else {
            continue;
        };
        let cluster = ClusterLayout::read(jewel, size, tree, bases);
        let sockets = size.socket_slots(cluster.sockets).into_iter();
        let sockets: Vec<(u32, u32)> = sockets.filter_map(|(position, slot)| Some((position, cluster_socket(build, tree, parent, size, slot)?))).collect();
        open.extend(sockets.iter().map(|&(_, socket)| socket));
        out.push(ClusterParts {
            parent,
            first_id: prefix,
            size: size.index(),
            keystone: cluster.keystone.map(|node| node.id),
            notables: cluster.notable_positions.iter().copied().zip(cluster.notables.iter().map(|node| node.id)).collect(),
            small: cluster.small_positions,
            sockets,
        });
    }
    out
}

pub(crate) fn remote_support_lines(build: &Build, tree: Option<&PassiveTree>) -> Vec<String> {
    lines_in_use(build, tree, |line| line.starts_with("skills ") && line.contains(" are supported by level "))
}

fn lines_in_use(build: &Build, tree: Option<&PassiveTree>, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let nodes = tree.zip(build.active_spec_ref()).map(|(tree, spec)| {
        spec.allocated
            .iter()
            .filter_map(|&id| tree.node_by_id(id))
            .flat_map(|node| node.stats.iter().map(String::as_str))
    });
    let items = build.equipped_items();
    nodes
        .into_iter()
        .flatten()
        .chain(items.iter().flat_map(|(_, item)| item.all_mod_lines().map(|line| line.text.as_str())))
        .map(|line| line.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|line| wanted(line))
        .collect()
}

// PoB multiplies the two scales together first in PoE2, which decides how an exact half rounds.
fn local_defence(game: Game, flat: f64, increased: f64, quality: f64) -> f64 {
    let scale = (1.0 + increased / 100.0).max(0.0);
    match game {
        Game::Poe1 => flat * scale * quality,
        Game::Poe2 => flat * (scale * quality),
    }
    .round()
}

fn repeats_basic_attack(groups: &[&redux_core::SocketGroup], index: usize) -> bool {
    let gem_ids = |group: &redux_core::SocketGroup| group.gems.iter().map(|gem| gem.gem_id.clone()).collect::<Vec<_>>();
    let own = gem_ids(groups[index]);
    own.first().is_some_and(|id| id.contains("SkillGemPlayerDefault"))
        && groups[..index].iter().any(|group| group.slot == groups[index].slot && gem_ids(group) == own)
}

fn set_support_colour_counts(
    set: &redux_core::SkillSet,
    single_weapon: bool,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
) {
    let mut counts = [0u32; 3];
    let groups: Vec<_> = set.groups.iter().filter(|g| g.enabled).collect();
    let counted = (0..groups.len()).filter(|&index| !single_weapon || !repeats_basic_attack(&groups, index));
    for gem in counted.flat_map(|index| &groups[index].gems).filter(|gem| gem.enabled) {
        let support = skills
            .resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
            .filter(|eff| eff.support && !eff.hidden);
        if let Some(count) = support.and_then(|eff| counts.get_mut(usize::from(eff.color).wrapping_sub(1))) {
            *count += 1;
        }
    }
    let most = counts.into_iter().max().unwrap_or(0);
    for (colour, count) in ["Red", "Green", "Blue"].into_iter().zip(counts) {
        if let Some(stat) = parser.named_multiplier(&format!("{colour}SupportGems")) {
            ctx.set_stat_value(stat, f64::from(count));
        }
        let majority = count == most && counts.iter().filter(|c| **c == most).count() == 1;
        for (kind, holds) in [("MostNumerous", most > 0 && count == most), ("Majority", majority)] {
            if let Some(cond) = parser.cond_id(&format!("{kind}{colour}SocketedSupports")) {
                ctx.set_condition(cond, holds);
            }
        }
    }
}

/// The keystones that already count, by their lines. A second source of one adds nothing.
#[derive(Default)]
struct KeystonesHeld(rustc_hash::FxHashSet<String>);

impl KeystonesHeld {
    fn take<T: AsRef<str>>(&mut self, lines: &[T]) -> bool {
        let lines: Vec<&str> = lines.iter().map(AsRef::as_ref).collect();
        lines.is_empty() || self.0.insert(lines.join("\n").to_ascii_lowercase())
    }

    fn take_allocated(&mut self, resolved: &[(u32, String)], tree: &PassiveTree) {
        for group in resolved.chunk_by(|a, b| a.0 == b.0) {
            if tree.node_by_id(group[0].0).is_some_and(|node| node.kind == redux_core::NodeKind::Keystone) {
                let lines: Vec<&str> = group.iter().map(|(_, line)| line.as_str()).collect();
                self.take(&lines);
            }
        }
    }
}

fn add_node_stats(node: &redux_core::Node, source: u32, parser: &ModParser, mod_db: &mut ModDb) {
    for line in &node.stats {
        mod_db.extend(parser.parse_line(line, source).mods);
    }
}

const LARGE_RADIUS: f64 = 1800.0;
pub(crate) const POE2_CONQUEST_RADIUS: f64 = 1260.0;

/// PoB conquers passives when the tree changes, so a trial change keeps what the build's own jewels conquered.
fn conquering_jewels(build: &Build) -> Vec<(u32, &redux_core::Item)> {
    let Some(spec) = build.active_spec_ref() else { return Vec::new() };
    // PoB lets every PoE1 timeless jewel conquer, past the limit of one too.
    let sockets: Vec<u32> = match (&build.settled_distances, build.game) {
        (Some(held), _) => held.keys().copied().collect(),
        (None, Game::Poe1) => spec.jewel_sockets.keys().filter(|socket| spec.allocated.contains(socket)).copied().collect(),
        (None, Game::Poe2) => return build.active_jewels(),
    };
    let mut jewels: Vec<_> = sockets.into_iter().filter_map(|socket| Some((socket, build.items.get(spec.jewel_sockets.get(&socket)?)?))).collect();
    jewels.sort_unstable_by_key(|(socket, _)| *socket);
    jewels
}

/// What timeless jewels turn passives into, keystones included.
pub fn conquered_passives(build: &Build, tree: &PassiveTree, bases: &ItemBaseIndex) -> rustc_hash::FxHashMap<u32, ConqueredNode> {
    let Some(spec) = build.active_spec_ref() else { return Default::default() };
    let mut nodes = Conquest::find(build, spec, tree, Some(bases)).nodes;
    if build.game == Game::Poe2 {
        for (socket, item) in conquering_jewels(build) {
            let Some(change) = poe2_conqueror_keystone(item).and_then(|id| bases.timeless.turned_into(id)) else { continue };
            for node in tree.nodes() {
                let is_near = || node.ascendancy.is_none() && tree.node_distance(node.id, socket).is_some_and(|d| d <= POE2_CONQUEST_RADIUS);
                match node.kind {
                    redux_core::NodeKind::Keystone if is_near() => _ = nodes.insert(node.id, change.clone()),
                    redux_core::NodeKind::OnlyImage if is_near() => _ = nodes.entry(node.id).or_default(),
                    _ => {}
                }
            }
        }
    }
    nodes
}

fn poe2_conqueror_keystone(item: &Item) -> Option<&'static str> {
    poe2_conqueror_keystone_stats(item)?;
    item.all_mod_lines().find_map(|line| {
        Some(match line.text.split_whitespace().next_back()?.to_ascii_lowercase().as_str() {
            "vorana" => "kalguur_keystone_1",
            "medved" => "kalguur_keystone_2",
            "olroth" => "kalguur_keystone_3",
            "amanamu" => "abyss_keystone_1",
            "kulemak" => "abyss_keystone_2",
            "kurgal" => "abyss_keystone_3",
            "tecrod" => "abyss_keystone_4",
            "ulaman" => "abyss_keystone_5",
            _ => return None,
        })
    })
}

#[derive(Default)]
struct Conquest {
    nodes: rustc_hash::FxHashMap<u32, ConqueredNode>,
    keystones: rustc_hash::FxHashSet<u32>,
    tattoos: rustc_hash::FxHashMap<u32, String>,
}

impl Conquest {
    fn find(
        build: &Build,
        spec: &redux_core::PassiveSpec,
        tree: &PassiveTree,
        bases: Option<&ItemBaseIndex>,
    ) -> Self {
        let tattoos = spec.node_overrides.iter().map(|(id, over)| (*id, over.text.clone())).collect();
        let mut found = Self { tattoos, ..Self::default() };
        if build.game == Game::Poe2 {
            found.conquer_poe2(build, spec, tree, bases);
            return found;
        }
        let Some(data) = bases.map(|b| &b.timeless).filter(|d| !d.is_empty()) else {
            return found;
        };
        for (socket, item) in conquering_jewels(build) {
            let Some(jewel) = item.all_mod_lines().find_map(|l| AbyssJewel::from_line(&l.text)) else {
                continue;
            };
            let is_base_socket = tree
                .node_by_id(socket)
                .is_some_and(|n| n.expansion_jewel.as_ref().is_none_or(|meta| meta.parent.is_none()));
            if !is_base_socket {
                continue;
            }
            let path = if jewel.follows_path() { spec.path_to_class_start(tree, socket, &Default::default()) } else { Vec::new() };
            let changes = data.abyss_changes(jewel, socket, &path).into_iter();
            found.nodes.extend(changes.filter(|(id, _)| {
                tree.node_by_id(*id).is_some_and(|n| n.kind != redux_core::NodeKind::Mastery)
            }));
        }
        for (socket, item) in conquering_jewels(build) {
            if !item.all_mod_lines().any(|l| l.text.starts_with("Passives in radius are Conquered by")) {
                continue;
            }
            let Some(jewel) = item.all_mod_lines().find_map(|l| TimelessJewel::from_line(&l.text)) else {
                continue;
            };
            let in_radius = tree.nodes().iter().filter(|n| {
                n.ascendancy.is_none() && tree.node_distance(n.id, socket).is_some_and(|d| d <= LARGE_RADIUS)
            });
            for node in in_radius {
                let kind = match node.kind {
                    redux_core::NodeKind::Notable => ConqueredKind::Notable,
                    redux_core::NodeKind::Keystone => ConqueredKind::Keystone,
                    redux_core::NodeKind::Normal
                        if spec.node_overrides.contains_key(&node.id)
                            || matches!(node.name.as_str(), "Strength" | "Dexterity" | "Intelligence") =>
                    {
                        ConqueredKind::Attribute
                    }
                    redux_core::NodeKind::Normal => ConqueredKind::Small,
                    _ => continue,
                };
                let change = data.conquer(jewel, node.id, kind).unwrap_or_default();
                if kind == ConqueredKind::Keystone {
                    found.keystones.insert(node.id);
                }
                found.nodes.insert(node.id, change);
            }
        }
        found
    }

    fn conquer_poe2(&mut self, build: &Build, spec: &redux_core::PassiveSpec, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) {
        for (socket, item) in conquering_jewels(build) {
            if poe2_conqueror_keystone_stats(item).is_none() {
                continue;
            }
            let extra = |kind: &str| -> Vec<String> {
                let prefix = format!("Conquered {kind} Passive Skills also grant ");
                item.all_mod_lines().filter_map(|l| l.text.trim().strip_prefix(prefix.as_str()).map(str::to_string)).collect()
            };
            let (extra_attribute, extra_small) = (extra("Attribute"), extra("Small"));
            let by_abyss = item.all_mod_lines().any(|l| l.text.trim() == "Passives in radius are Conquered by the Abyssals");
            let notables = bases.map(|b| seeded_notables(&b.timeless, spec, socket, item)).unwrap_or_default();
            for node in tree.nodes() {
                let counts = matches!(node.kind, redux_core::NodeKind::Notable | redux_core::NodeKind::Normal);
                if !counts || node.ascendancy.is_some() || tree.node_distance(node.id, socket).is_none_or(|d| d > POE2_CONQUEST_RADIUS) {
                    continue;
                }
                let is_attribute = matches!(node.name.as_str(), "Strength" | "Dexterity" | "Intelligence" | "Attribute");
                let (replaces, mut lines) = match (by_abyss && node.kind == redux_core::NodeKind::Normal, is_attribute) {
                    (false, _) => (false, Vec::new()),
                    (true, true) => (false, vec!["+3 to Tribute".to_string()]),
                    (true, false) => (true, vec!["+5 to Tribute".to_string()]),
                };
                if let Some(seeded) = notables.get(&node.id).filter(|_| node.kind == redux_core::NodeKind::Notable) {
                    self.nodes.insert(node.id, seeded.clone());
                    continue;
                }
                if node.kind == redux_core::NodeKind::Normal {
                    lines.extend_from_slice(if is_attribute { &extra_attribute } else { &extra_small });
                }
                let becomes = replaces.then(|| "abyss_small_tribute".to_string());
                self.nodes.insert(node.id, ConqueredNode { replaces, becomes, own_lines: usize::from(replaces), lines });
            }
        }
    }

    fn added(&self, node: u32) -> Vec<(u32, String)> {
        let lines = self.nodes.get(&node).map(|change| change.lines.as_slice()).unwrap_or_default();
        lines.iter().map(|line| (node, line.clone())).collect()
    }

    fn own_lines(&self, node: &redux_core::Node) -> Vec<(u32, String)> {
        match self.tattoos.get(&node.id) {
            Some(text) => {
                let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
                lines.map(|line| (node.id, line.to_string())).collect()
            }
            None => node.stats.iter().map(|stat| (node.id, stat.clone())).collect(),
        }
    }

    fn granted_by(&self, node: &redux_core::Node) -> Vec<String> {
        let mut lines = self.own_lines(node);
        self.rewrite(&mut lines);
        if lines.is_empty() {
            lines = self.added(node.id);
        }
        lines.into_iter().map(|(_, line)| line).collect()
    }

    fn rewrite(&self, lines: &mut Vec<(u32, String)>) {
        if self.nodes.is_empty() {
            return;
        }
        let old = std::mem::take(lines);
        let mut keystones: Vec<&[String]> = Vec::new();
        for group in old.chunk_by(|a, b| a.0 == b.0) {
            let node = group[0].0;
            if let Some(change) = self.nodes.get(&node).filter(|_| self.keystones.contains(&node)) {
                // A keystone counts once, however many passives turned into it.
                if keystones.contains(&change.lines.as_slice()) {
                    continue;
                }
                keystones.push(&change.lines);
            }
            if !self.nodes.get(&node).is_some_and(|change| change.replaces) {
                lines.extend_from_slice(group);
            }
            lines.extend(self.added(node));
        }
    }
}

fn without_energy_shield(game: Game) -> &'static [&'static str] {
    match game {
        Game::Poe1 => &["Tabula Rasa", "Skin of the Loyal", "Skin of the Lords", "The Apostate"],
        Game::Poe2 => &["Geofri's Sanctuary"],
    }
}

struct RadiusConversion {
    socket: u32,
    radius: f64,
    from: Vec<redux_mods::StatId>,
    to: redux_mods::StatId,
    ty: ModType,
    factor: f64,
    of_attribute: bool,
}

impl RadiusConversion {
    fn takes(&self, own: &Modifier, is_tattoo: bool) -> bool {
        own.ty == self.ty && self.from.contains(&own.stat) && !(is_tattoo && self.of_attribute)
    }

    /// Each modifier turns once, so two jewels that swap a pair of stats do not undo each other.
    fn apply_all<'a>(all: impl Iterator<Item = &'a Self> + Clone, mods: &mut [Modifier], is_tattoo: bool) {
        for m in mods {
            let Some(own) = all.clone().find(|own| own.takes(m, is_tattoo)) else { continue };
            m.stat = own.to;
            m.value = if own.factor == 1.0 { m.value } else { (m.value * own.factor).floor() };
        }
    }
}

pub(crate) fn poe1_radius(label: Option<&str>) -> f64 {
    match label {
        Some("Small") => 960.0,
        Some("Medium") => 1440.0,
        Some("Very Large") => 2400.0,
        Some("Massive") => 2880.0,
        _ => LARGE_RADIUS,
    }
}

fn is_plain_jewel(jewel: &Item) -> bool {
    !jewel.rarity.is_unique()
}

pub fn forbidden_notable<'a>(build: &Build, tree: &'a PassiveTree) -> Option<&'a redux_core::Node> {
    let granted_by = |side: &str| {
        build.active_jewels().into_iter().find_map(|(_, jewel)| {
            jewel.all_mod_lines().find_map(|line| {
                let (name, other) = line
                    .text
                    .trim()
                    .strip_prefix("Allocates ")?
                    .split_once(" if you have the matching modifier on Forbidden ")?;
                (other == side).then(|| name.to_string())
            })
        })
    };
    let name = granted_by("Flesh")?;
    (granted_by("Flame")? == name).then(|| tree.ascendancy_notable_by_name(&name)).flatten()
}

fn plain_jewel_line(lines: &[(u32, String)], wanted: &str) -> Option<(f64, String)> {
    lines.iter().enumerate().find_map(|(at, (node, line))| {
        let rest = line.trim().strip_prefix("Non-Unique Jewels cause ")?.strip_prefix(wanted)?;
        let next = lines.get(at + 1).filter(|(id, _)| id == node).map_or("", |(_, next)| next.trim());
        let (label, effect) = rest.trim().split_once(" Radius to")?;
        Some((poe1_radius(Some(label)), format!("{} {next}", effect.trim()).trim().replace('\n', " ")))
    })
}

fn attribute_totals(mods: &[Modifier], parser: &ModParser) -> [f64; 3] {
    let s = parser.stats;
    [s.str_stat, s.dex_stat, s.int_stat]
        .map(|stat| mods.iter().filter(|m| m.stat == stat && m.ty == ModType::Base).map(|m| m.value).sum())
}

struct RadiusScale {
    socket: u32,
    radius: f64,
    increased: f64,
    silences_notables: bool,
    /// What notables grant in place of their own lines.
    notables_grant: Option<Vec<Modifier>>,
    /// The only passives it counts for.
    only: Option<rustc_hash::FxHashSet<u32>>,
}

impl RadiusScale {
    fn reaches(&self, node: &redux_core::Node, tree: &PassiveTree) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(&node.id)) && tree.node_distance(node.id, self.socket).is_some_and(|d| d <= self.radius)
    }

    fn effect_on(scales: &[Self], node: &redux_core::Node, tree: &PassiveTree) -> Option<f64> {
        let near = || scales.iter().filter(|r| r.reaches(node, tree));
        if node.kind == redux_core::NodeKind::Notable && near().any(|r| r.silences_notables || r.notables_grant.is_some()) {
            return None;
        }
        Some(1.0 + near().map(|r| r.increased).sum::<f64>() / 100.0)
    }

    fn apply_all(scales: &[Self], node: &redux_core::Node, tree: &PassiveTree, fine_bases: &[(redux_mods::StatId, i32)], mods: &mut Vec<Modifier>) {
        use redux_core::NodeKind;
        if scales.is_empty() || matches!(node.kind, NodeKind::Keystone | NodeKind::Mastery) || node.ascendancy.is_some() {
            return;
        }
        let near = || scales.iter().filter(|r| r.reaches(node, tree));
        if node.kind == NodeKind::Notable && near().any(|r| r.silences_notables) {
            mods.clear();
            return;
        }
        if node.kind == NodeKind::Notable && near().any(|r| r.notables_grant.is_some()) {
            mods.clear();
            mods.extend(near().filter_map(|r| r.notables_grant.as_ref()).flatten().cloned());
            return;
        }
        let increased: f64 = near().map(|r| r.increased).sum();
        if increased != 0.0 {
            for m in mods.iter_mut().filter(|m| matches!(m.ty, ModType::Base | ModType::Inc | ModType::More)) {
                let digits = fine_bases.iter().find(|(stat, _)| m.ty == ModType::Base && *stat == m.stat).map(|&(_, digits)| digits);
                m.value = crate::passive_radius::scaled(m.value, 1.0 + increased / 100.0, digits);
            }
        }
    }
}

#[derive(Default)]
struct RadiusRules {
    conversions: Vec<RadiusConversion>,
    scales: Vec<RadiusScale>,
    bows: Vec<ToBow>,
}

impl RadiusRules {
    fn read(build: &Build, parser: &ModParser, lines: &[(u32, String)]) -> Self {
        let s = parser.stats;
        let mut conversions = radius_conversions(build, parser);
        let transformed = plain_jewel_line(lines, "Increases and Reductions to other Damage Types in a ");
        if let Some((radius, _)) = transformed.filter(|(_, effect)| effect.starts_with("be Transformed to apply to Fire Damage")) {
            let from = [s.phys_damage, s.cold_damage, s.lightning_damage, s.chaos_damage, s.elemental_damage];
            conversions.extend(build.active_jewels().into_iter().filter(|(_, jewel)| is_plain_jewel(jewel)).map(
                |(socket, _)| RadiusConversion {
                    socket,
                    radius,
                    from: from.to_vec(),
                    to: s.fire_damage,
                    ty: ModType::Inc,
                    factor: 1.0,
                    of_attribute: false,
                },
            ));
        }
        let mut scales = Vec::new();
        for (socket, jewel) in build.active_jewels() {
            let increased = jewel
                .all_mod_lines()
                .filter_map(|line| {
                    let text = line.text.trim();
                    text.strip_suffix("% increased Effect of non-Keystone Passive Skills in Radius")?.parse::<f64>().ok()
                })
                .sum();
            let silences_notables = jewel
                .all_mod_lines()
                .any(|line| line.text.trim() == "Notable Passive Skills in Radius grant nothing");
            let radius = poe1_radius(jewel.radius.as_deref());
            let notables_grant = crate::radius_jewels::notables_grant(jewel, parser);
            if increased != 0.0 || silences_notables || notables_grant.is_some() {
                scales.push(RadiusScale { socket, radius, increased, silences_notables, notables_grant, only: None });
            }
            let of_tattoos = jewel.all_mod_lines().filter_map(|line| line.text.trim().strip_suffix("% increased effect of Tattoos in Radius")?.parse::<f64>().ok());
            for increased in of_tattoos {
                let only = build.active_spec_ref().map(|spec| spec.node_overrides.keys().copied().collect());
                scales.push(RadiusScale { socket, radius, increased, silences_notables: false, notables_grant: None, only });
            }
        }
        let bows = build.active_jewels().into_iter().filter_map(|(socket, jewel)| ToBow::read(socket, jewel)).collect();
        Self { conversions, scales, bows }
    }

    fn convert(&self, node: u32, is_tattoo: bool, tree: &PassiveTree, parser: &ModParser, mods: &mut [Modifier]) {
        let near = self.conversions.iter().filter(|own| tree.node_distance(node, own.socket).is_some_and(|d| d <= own.radius));
        RadiusConversion::apply_all(near, mods, is_tattoo);
        if self.bows.iter().any(|own| own.reaches(tree, node)) {
            ToBow::apply(mods, parser);
        }
    }

    /// The modifiers of a passive that is no part of the resolved tree.
    fn apply(&self, node: &redux_core::Node, conquest: &Conquest, tree: &PassiveTree, parser: &ModParser, mods: &mut Vec<Modifier>) {
        if conquest.nodes.contains_key(&node.id) || self.is_empty() {
            return;
        }
        self.convert(node.id, false, tree, parser, mods);
        RadiusScale::apply_all(&self.scales, node, tree, &crate::passive_radius::fine_bases(parser), mods);
    }

    fn is_empty(&self) -> bool {
        self.conversions.is_empty() && self.scales.is_empty() && self.bows.is_empty()
    }
}

fn apply_plain_jewel_grants(
    build: &Build,
    tree: &PassiveTree,
    conquest: &Conquest,
    granting: &rustc_hash::FxHashSet<u32>,
    lines: &[(u32, String)],
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    let Some((radius, effect)) = plain_jewel_line(lines, "Small and Notable Passive Skills in a ") else {
        return;
    };
    let Some(granted) = effect.strip_prefix("also grant ") else {
        return;
    };
    for (socket, jewel) in build.active_jewels().into_iter().filter(|(_, jewel)| is_plain_jewel(jewel)) {
        let grants = |id: &&u32| {
            !conquest.nodes.contains_key(*id)
                && tree.node_by_id(**id).is_some_and(|node| {
                    matches!(node.kind, redux_core::NodeKind::Normal | redux_core::NodeKind::Notable)
                        && node.ascendancy.is_none()
                })
                && tree.node_distance(**id, socket).is_some_and(|d| d <= radius)
        };
        let count = granting.iter().filter(grants).count() as f64;
        mod_db.extend(parser.parse_line(granted, 270_000 + jewel.id).mods.into_iter().map(|mut m| {
            m.value *= count;
            m
        }));
    }
}

fn granted_at_threshold<'t>(tree: &PassiveTree, socket: u32, radius: f64, line: &'t str) -> Option<&'t str> {
    let (condition, granted) = line.strip_prefix("With ")?.split_once(" in Radius, ")?;
    let condition = condition.strip_prefix("at least ").unwrap_or(condition);
    let (needed, attributes) = condition.split_once(' ')?;
    let needed: f64 = needed.parse().ok()?;
    let attributes: Vec<&str> = attributes.strip_prefix("total ").unwrap_or(attributes).split(" and ").collect();
    let near = |node: &&redux_core::Node| {
        node.kind != redux_core::NodeKind::Mastery
            && node.ascendancy.is_none()
            && tree.node_distance(node.id, socket).is_some_and(|distance| distance <= radius)
    };
    let total: f64 = tree
        .nodes()
        .iter()
        .filter(near)
        .flat_map(|node| &node.stats)
        .filter_map(|stat| {
            let (amount, given) = stat.strip_prefix('+')?.split_once(" to ")?;
            let matching = attributes.iter().filter(|&&wanted| given.eq_ignore_ascii_case("all Attributes") || given.contains(wanted));
            Some(amount.parse::<f64>().ok()? * matching.count() as f64)
        })
        .sum();
    (total >= needed).then_some(granted)
}

#[allow(clippy::too_many_arguments)]
fn apply_attribute_jewels(
    build: &Build,
    spec: &redux_core::PassiveSpec,
    tree: &PassiveTree,
    conquest: &Conquest,
    rules: &RadiusRules,
    allocated: &rustc_hash::FxHashMap<u32, [f64; 3]>,
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    for (socket, jewel) in build.active_jewels() {
        let radius = poe1_radius(jewel.radius.as_deref());
        for line in jewel.all_mod_lines() {
            if let Some(granted) = granted_at_threshold(tree, socket, radius, line.text.trim()) {
                let prismatic = granted.strip_prefix("Prismatic Skills deal ");
                let mut mods = parser.parse_line(prismatic.unwrap_or(granted), 270_000 + jewel.id).mods;
                if prismatic.is_some() {
                    let Some(&id) = parser.skill_type_conds.get("RandomElement") else { continue };
                    mods.iter_mut().for_each(|m| m.tags.push(ModTag::Condition { id, neg: false }));
                }
                mod_db.extend(mods);
                continue;
            }
            let near = |id: u32| tree.node_distance(id, socket).is_some_and(|d| d <= radius);
            let totals = allocated.iter().filter(|(id, _)| near(**id)).map(|(_, totals)| *totals);
            mod_db.extend(crate::radius_jewels::melee_bonus(line.text.trim(), parser, 270_000 + jewel.id, totals));
            let Some(own) = PerAttribute::read(line.text.trim()) else { continue };
            let index = own.attribute;
            let total: f64 = if own.is_allocated {
                allocated.iter().filter(|(id, _)| near(**id)).map(|(_, totals)| totals[index]).sum()
            } else {
                tree.nodes()
                    .iter()
                    .filter(|n| n.ascendancy.is_none() && n.kind != redux_core::NodeKind::Mastery)
                    .filter(|n| !spec.allocated.contains(&n.id) && near(n.id))
                    .map(|node| {
                        let mut mods: Vec<Modifier> =
                            conquest.granted_by(node).iter().flat_map(|text| parser.parse_line(text, node.id).mods).collect();
                        rules.apply(node, conquest, tree, parser, &mut mods);
                        attribute_totals(&mods, parser)[index]
                    })
                    .sum()
            };
            mod_db.extend(own.mods(parser, 270_000 + jewel.id, total));
        }
    }
}

fn radius_conversions(build: &Build, parser: &ModParser) -> Vec<RadiusConversion> {
    let s = parser.stats;
    let mut out = Vec::new();
    for (socket, jewel) in build.active_jewels() {
        let radius = poe1_radius(jewel.radius.as_deref());
        let text = jewel.all_mod_lines().map(|l| l.text.trim()).collect::<Vec<_>>().join(" ");
        let mut add = |from: &[redux_mods::StatId], to, ty, factor, of_attribute| {
            out.push(RadiusConversion { socket, radius, from: from.to_vec(), to, ty, factor, of_attribute });
        };
        let attributes = [("Strength", s.str_stat), ("Dexterity", s.dex_stat), ("Intelligence", s.int_stat)];
        for (from_name, from) in attributes {
            for (to_name, to) in attributes {
                if text.contains(&format!("{from_name} from Passives in Radius is Transformed to {to_name}")) {
                    add(&[from], to, ModType::Base, 1.0, true);
                }
            }
        }
        for part in text.split("Increases and Reductions to ").skip(1) {
            let Some((from, rest)) = part.split_once(" in Radius are Transformed to apply to ") else {
                continue;
            };
            let factor = rest
                .split_once("% of their value")
                .and_then(|(head, _)| head.rsplit(' ').next()?.parse::<f64>().ok())
                .map_or(1.0, |percent| percent / 100.0);
            let (from, to) = match from {
                "Life" if rest.starts_with("Energy Shield") => (vec![s.life], s.energy_shield),
                "Life" => (vec![s.life], s.mana),
                "Evasion Rating" => (vec![s.evasion], s.armour),
                "Energy Shield" => (vec![s.energy_shield], s.armour),
                "Physical Damage" => (vec![s.phys_damage], s.cold_damage),
                "Cold Damage" => (vec![s.cold_damage], s.phys_damage),
                "other Damage Types" => {
                    let others =
                        [s.phys_damage, s.cold_damage, s.lightning_damage, s.chaos_damage, s.elemental_damage];
                    (others.to_vec(), s.fire_damage)
                }
                _ => continue,
            };
            add(&from, to, ModType::Inc, factor, false);
        }
    }
    out
}

fn resistance_grants(jewel: &Item) -> Vec<(&'static str, &'static str, ModType, f64)> {
    let text = jewel.all_mod_lines().map(|l| l.text.trim()).collect::<Vec<_>>().join(" ");
    let mut grants = Vec::new();
    for part in text.split("Passives granting ").skip(1) {
        let Some(element) = ["Fire", "Cold", "Lightning"].into_iter().find(|e| part.starts_with(e)) else {
            continue;
        };
        for (phrase, name, ty) in [
            ("also grant increased Maximum Life at ", "Life", ModType::Inc),
            ("also grant increased Maximum Energy Shield at ", "EnergyShield", ModType::Inc),
            ("also grant increased Maximum Mana at ", "Mana", ModType::Inc),
            ("also grant Chance to Block Attack Damage at ", "BlockChance", ModType::Base),
            ("also grant Chance to Block Spell Damage at ", "SpellBlockChance", ModType::Base),
            ("also grant Chance to Suppress Spell Damage at ", "SpellSuppressionChance", ModType::Base),
            ("also grant Lightning Damage Converted to Chaos Damage at ", "LightningDamageConvertToChaos", ModType::Base),
            ("also grant Fire Damage Converted to Chaos Damage at ", "FireDamageConvertToChaos", ModType::Base),
            ("also grant Cold Damage Converted to Chaos Damage at ", "ColdDamageConvertToChaos", ModType::Base),
        ] {
            let percent = part.split_once(phrase).and_then(|(_, rest)| rest.split_once('%')?.0.parse().ok());
            if let Some(percent) = percent {
                grants.push((element, name, ty, percent));
            }
        }
    }
    grants
}

const WITH_SHIELD: &str = " while holding a Shield";

fn resistance_line_value(line: &str, element: &str) -> Option<f64> {
    let line = line.trim().trim_end_matches(WITH_SHIELD);
    let (value, rest) = line.strip_prefix('+')?.split_once("% to ").or_else(|| line.strip_prefix('+')?.split_once("% "))?;
    let applies = matches!(rest, "all Elemental Resistances" | "Elemental Resistances")
        || rest.strip_suffix(" Resistance").or_else(|| rest.strip_suffix(" Resistances")).is_some_and(|names| {
            names.split(" and ").any(|n| n == element)
        });
    applies.then(|| value.parse().ok()).flatten()
}

#[allow(clippy::too_many_arguments)]
fn apply_radius_jewels(
    build: &Build,
    spec: &redux_core::PassiveSpec,
    tree: &PassiveTree,
    conquest: &Conquest,
    granting: &rustc_hash::FxHashSet<u32>,
    scales: &[RadiusScale],
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    let node_lines = spec.resolved_stat_lines(
        tree,
        build.active_weapon_set(),
        &build.class_name,
        &build.ascend_class_name,
    );
    for (socket_id, jewel) in build.active_jewels() {
        for (element, name, ty, percent) in resistance_grants(jewel) {
            for with_shield in [false, true] {
                let granted: f64 = node_lines
                    .iter()
                    .filter(|(node, line)| !conquest.nodes.contains_key(node) && line.trim().ends_with(WITH_SHIELD) == with_shield)
                    .filter(|(node, _)| tree.node_distance(*node, socket_id).is_some_and(|d| d <= 1800.0))
                    .filter_map(|(_, line)| resistance_line_value(line, element))
                    .map(|value| (value * percent / 100.0).floor())
                    .sum();
                let needs = parser.cond_id("UsingShield").filter(|_| with_shield);
                for stat in parser.resolve_pob_stat(name, None).into_iter().filter(|_| granted != 0.0) {
                    let mut grant = Modifier::new(stat, ty, granted).with_source(270_000 + jewel.id);
                    grant.tags.extend(needs.map(|id| ModTag::Condition { id, neg: false }));
                    mod_db.add(grant);
                }
            }
        }
        if build.game == Game::Poe2 {
            continue;
        }
        let radius = poe1_radius(jewel.radius.as_deref());
        for line in jewel.all_mod_lines() {
            let text = line.text.trim();
            let (kind_filter, grant_text) = if let Some(rest) = text
                .strip_prefix("Passive Skills in Radius also grant ")
                .or_else(|| text.strip_prefix("Passive Skills in Radius also grant: "))
                .or_else(|| text.strip_prefix("Allocated Passive Skills in Radius also grant "))
            {
                (0u8, rest)
            } else if let Some(rest) = text.strip_prefix("Notable Passive Skills in Radius also grant ") {
                (1u8, rest)
            } else if let Some(rest) = text.strip_prefix("Small Passive Skills in Radius also grant ") {
                (2u8, rest)
            } else {
                continue;
            };
            let reached = granting
                .iter()
                .filter(|&&nid| {
                    nid != socket_id
                        && !conquest.nodes.contains_key(&nid)
                        && tree.node_distance(nid, socket_id).is_some_and(|d| d <= radius)
                        && tree.node_by_id(nid).is_some_and(|n| match kind_filter {
                            1 => n.kind == redux_core::NodeKind::Notable,
                            2 => n.kind == redux_core::NodeKind::Normal,
                            _ => matches!(n.kind, redux_core::NodeKind::Normal | redux_core::NodeKind::Notable),
                        })
                })
                .filter_map(|&nid| RadiusScale::effect_on(scales, tree.node_by_id(nid)?, tree));
            let scales_reached: Vec<f64> = reached.collect();
            if scales_reached.is_empty() {
                continue;
            }
            let parsed = parser.parse_line(grant_text, 270_000 + jewel.id);
            let fine_bases = crate::passive_radius::fine_bases(parser);
            for m in parsed.mods {
                let digits = fine_bases.iter().find(|(stat, _)| m.ty == ModType::Base && *stat == m.stat).map(|&(_, digits)| digits);
                if !matches!(m.ty, ModType::Base | ModType::Inc | ModType::More) {
                    mod_db.add(m);
                    continue;
                }
                for &scale in &scales_reached {
                    let mut own = m.clone();
                    if scale != 1.0 {
                        own.value = crate::passive_radius::scaled(m.value, scale, digits);
                    }
                    mod_db.add(own);
                }
            }
        }
    }
}

fn socket_inside(tree: &PassiveTree, parent: u32, index: u8) -> Option<u32> {
    let inside = |n: &&redux_core::Node| n.expansion_jewel.is_some_and(|e| e.parent == Some(parent) && e.index == index);
    tree.nodes().iter().find(inside).map(|n| n.id)
}

fn in_larger_socket(tree: &PassiveTree, parent: u32, size: ClusterSize) -> bool {
    tree.node_by_id(parent).and_then(|node| node.expansion_jewel).is_some_and(|held| size.index() < u32::from(held.size))
}

fn downsized_socket(tree: &PassiveTree, parent: u32, slot: u8) -> Option<u32> {
    let smaller = socket_inside(tree, parent, 1).or_else(|| socket_inside(tree, parent, 0))?;
    socket_inside(tree, smaller, slot)
}

fn cluster_socket(build: &Build, tree: &PassiveTree, parent: u32, size: ClusterSize, slot: u8) -> Option<u32> {
    let direct = socket_inside(tree, parent, slot);
    if !in_larger_socket(tree, parent, size) {
        return direct;
    }
    let downsized = downsized_socket(tree, parent, slot);
    // Builds saved before PoB matched the game keep the socket of the larger cluster.
    let old_save = |id: &u32| build.active_spec_ref().is_some_and(|spec| spec.allocated.contains(id));
    direct.filter(|id| old_save(id) && !downsized.is_some_and(|down| old_save(&down))).or(downsized)
}

fn cluster_subgraph_prefix(build: &Build, tree: &PassiveTree, socket_id: u32, size_idx: u32) -> Option<u32> {
    if socket_id >= 0x10000 {
        return Some((socket_id & !0x3F) | (size_idx << 4));
    }
    let mut cur = socket_id;
    let mut large_idx = None;
    let from_small = tree.node_by_id(socket_id)?.expansion_jewel?.size == 0;
    let mut med_idx = 0u32;
    for _ in 0..4 {
        let node = tree.node_by_id(cur)?;
        let ej = node.expansion_jewel?;
        if ej.size == 2 {
            let holds_medium = |(id, jewel): (u32, &Item)| id == cur && jewel.base_name.contains("Medium Cluster Jewel");
            if cur != socket_id && from_small && build.active_jewels().into_iter().any(holds_medium) {
                med_idx = 0;
            }
            large_idx = Some(ej.index as u32);
            break;
        }
        if ej.size == 1 {
            med_idx = ej.index as u32;
        }
        cur = ej.parent?;
    }
    let l = large_idx?;
    Some(0x10000 | (l << 6) | (med_idx << 9) | (size_idx << 4))
}

fn accumulate_poe2_affinity_tags(
    item: &Item,
    affix_tags: Option<&redux_data::AffixTags>,
    stats: &redux_mods::WellKnownStats,
    counts: &mut rustc_hash::FxHashMap<redux_mods::StatId, f64>,
) {
    let lines: Vec<_> =
        item.all_mod_lines().filter(|l| !matches!(l.kind, redux_core::ModLineKind::Rune | redux_core::ModLineKind::Enchant)).collect();
    let mut seen: rustc_hash::FxHashSet<redux_mods::StatId> = rustc_hash::FxHashSet::default();
    if lines.iter().any(|l| !l.tags.is_empty()) {
        seen.extend(lines.iter().flat_map(|l| &l.tags).filter_map(|tag| stats.affinity_stat(tag)));
    } else if let Some(affix_tags) = affix_tags {
        let shared = lines.iter().flat_map(|l| affix_tags.shared_by_wording(l.text.trim()));
        seen.extend(shared.filter_map(|tag| stats.affinity_stat(tag)));
    }
    for stat in seen {
        *counts.entry(stat).or_insert(0.0) += 1.0;
    }
}

fn seeded_notables(
    data: &redux_data::TimelessData,
    spec: &redux_core::PassiveSpec,
    socket: u32,
    item: &Item,
) -> rustc_hash::FxHashMap<u32, ConqueredNode> {
    let lines = || item.all_mod_lines().map(|line| line.text.trim().to_ascii_lowercase());
    let jewel = lines().find_map(|line| {
        let kind = match line.rsplit(' ').next()? {
            "vorana" | "medved" | "olroth" => "kalguur",
            "amanamu" | "kulemak" | "kurgal" | "tecrod" | "ulaman" => "abyss",
            _ => return None,
        };
        Some((kind, line.split_whitespace().find_map(|word| word.parse::<u32>().ok())?))
    });
    let Some((kind, seed)) = jewel else {
        return Default::default();
    };
    let desecrated: Vec<String> =
        lines().filter_map(|line| line.strip_prefix("one conquered notable passive skill becomes ").map(str::to_string)).collect();
    let version = spec.tree_version.as_deref().unwrap_or_default();
    let notables = data.seeded.notables(version, kind, seed, socket, &desecrated).into_iter();
    let with_lines = notables.filter_map(|(node, notable)| {
        let change = match notable {
            redux_data::SeededNotable::Legion(id) => data.turned_into(&id)?,
            redux_data::SeededNotable::Desecrated(name, lines) => {
                ConqueredNode { replaces: true, becomes: Some(name), own_lines: lines.len(), lines }
            }
        };
        Some((node, change))
    });
    with_lines.collect()
}

pub(crate) fn poe2_conqueror_keystone_stats(item: &Item) -> Option<&'static [&'static str]> {
    item.all_mod_lines().any(|line| line.text.contains("Passives in radius are Conquered by")).then_some(())?;
    item.all_mod_lines().find_map(|line| {
        let name = line.text.split_whitespace().next_back()?.to_ascii_lowercase();
        let stats: &[&str] = match name.as_str() {
            "vorana" => &["Gain no inherent bonus from Strength", "1% increased Energy Shield per 2 Strength"],
            "medved" => &["Gain no inherent bonus from Dexterity", "1% increased Armour per 2 Dexterity"],
            "olroth" => &["Gain no inherent bonus from Intelligence", "1% increased Evasion Rating per 2 Intelligence"],
            "amanamu" => &[
                "When taking damage from Hits, 20% of Life Loss is prevented, then 150% of Life Loss prevented this way is Lost over 4 seconds",
            ],
            "kulemak" => &[
                "You deal 1% more Damage per 2 total Power of your Undead Minions",
                "Undead Minions have 25% less maximum Life",
            ],
            "kurgal" => &["Mana Recovery from Regeneration Overflows maximum Mana", "50% less Mana Regeneration Rate"],
            "tecrod" => &[
                "Regenerate 1 Life per second per 16 Life spent in the past 4 seconds",
                "20% more Life Cost of Skills",
            ],
            "ulaman" => &[],
            _ => return None,
        };
        Some(stats)
    })
}

fn timeless_conqueror_keystone_stats(item: &Item) -> Option<&'static [&'static str]> {
    let mut is_timeless = item.base_name.eq_ignore_ascii_case("Timeless Jewel")
        || matches!(
            item.name.as_str(),
            "Militant Faith"
                | "Glorious Vanity"
                | "Lethal Pride"
                | "Brutal Restraint"
                | "Elegant Hubris"
        );
    let mut conqueror: Option<&'static [&'static str]> = None;
    for line in item.all_mod_lines() {
        let t = line.text.trim();
        if t.eq_ignore_ascii_case("Historic") || t.contains("Passives in radius are Conquered by") {
            is_timeless = true;
        }
        if t.contains("Dominus") {
            conqueror = Some(&["3% more Spell Damage per Power Charge"]);
        } else if t.contains("Maxarius") {
            conqueror = Some(&[
                "Armour applies to Fire, Cold and Lightning Damage taken from Hits instead of Physical Damage",
                "-15% to all maximum Elemental Resistances",
            ]);
        } else if t.contains("Avarius") {
            conqueror = Some(&["80% of Maximum Mana is Converted to twice that amount of Armour"]);
        } else if t.contains("Xibaqua") {
            conqueror = Some(&[
                "All Damage taken bypasses Energy Shield",
                "50% of Elemental Damage taken as Chaos Damage",
                "+5% to maximum Chaos Resistance",
            ]);
        } else if t.contains("Doryani") {
            conqueror = Some(&[
                "50% of Non-Chaos Damage taken bypasses Energy Shield",
                "Gain 15% of Maximum Life as Extra Maximum Energy Shield",
            ]);
        } else if t.contains("Ahuana") {
            conqueror = Some(&[]);
        } else if t.contains("Rakiata") {
            conqueror = Some(&[
                "50% of Cold and Lightning Damage taken as Fire Damage",
                "50% less Cold Resistance",
                "50% less Lightning Resistance",
            ]);
        } else if t.contains("Kaom") || t.contains("Akoya") || t.contains("Balbala") || t.contains("Cadiro") || t.contains("Victario") {
            conqueror = Some(&[]);
        } else if t.contains("Nasima") {
            conqueror = Some(&["25% more Melee Critical Strike Chance"]);
        } else if t.contains("Asenath") {
            conqueror = Some(&["Your Critical Strike Chance is Lucky"]);
        } else if t.contains("Caspiro") {
            conqueror = Some(&["Gain no inherent bonuses from Attributes"]);
        }
    }
    if is_timeless {
        conqueror
    } else {
        None
    }
}

fn apply_poe2_mageblood_legacies(lines: &[String], parser: &ModParser, mod_db: &mut ModDb) {
    let mut counts: rustc_hash::FxHashMap<&str, u32> = rustc_hash::FxHashMap::default();
    let mut dup_inc = 0.0f64;
    for line in lines {
        let t = line.as_str();
        if let Some(kind) = t.strip_prefix("Legacy of ") {
            *counts.entry(kind).or_insert(0) += 1;
        } else {
            let l = t.to_ascii_lowercase();
            if l.contains("duplicate") && l.contains("legacy") {
                let (_, nums) = normalize_numbers(&l);
                if let Some(&v) = nums.first() {
                    dup_inc = v;
                }
            }
        }
    }
    if counts.is_empty() {
        return;
    }
    let total_dups: u32 = counts.values().map(|&c| c.saturating_sub(1)).sum();
    let scale = 1.0 + (total_dups as f64 * dup_inc) / 100.0;
    let s = parser.stats;
    for (kind, _) in counts {
        match kind {
            "Amethyst" => mod_db.add(Modifier::new(s.chaos_resist, ModType::Base, (45.0 * scale).floor())),
            "Basalt" => mod_db.add(Modifier::new(s.armour, ModType::Inc, (150.0 * scale).floor())),
            "Bismuth" => {
                let v = (45.0 * scale).floor();
                for stat in [s.fire_resist, s.cold_resist, s.lightning_resist, s.shared_elemental_resist] {
                    mod_db.add(Modifier::new(stat, ModType::Base, v));
                }
            }
            "Diamond" => mod_db.add(Modifier::new(s.crit_chance, ModType::Inc, (75.0 * scale).floor())),
            "Gold" => {
                for stat in parser.resolve_pob_stat("LootRarity", None) {
                    mod_db.add(Modifier::new(stat, ModType::Inc, (45.0 * scale).floor()));
                }
            }
            "Granite" => mod_db.add(Modifier::new(s.armour, ModType::Base, (2000.0 * scale).floor())),
            "Jade" => mod_db.add(Modifier::new(s.evasion, ModType::Base, (2000.0 * scale).floor())),
            "Quicksilver" => mod_db.add(Modifier::new(s.movement_speed, ModType::Inc, (30.0 * scale).floor())),
            "Ruby" => {
                mod_db.add(Modifier::new(s.fire_resist, ModType::Base, (60.0 * scale).floor()));
                mod_db.add(Modifier::new(s.fire_resist_max, ModType::Base, (5.0 * scale).floor()));
            }
            "Sapphire" => {
                mod_db.add(Modifier::new(s.cold_resist, ModType::Base, (60.0 * scale).floor()));
                mod_db.add(Modifier::new(s.cold_resist_max, ModType::Base, (5.0 * scale).floor()));
            }
            "Topaz" => {
                mod_db.add(Modifier::new(s.lightning_resist, ModType::Base, (60.0 * scale).floor()));
                mod_db.add(Modifier::new(s.lightning_resist_max, ModType::Base, (5.0 * scale).floor()));
            }
            "Silver" => {
                for stat in [s.speed, s.warcry_speed, s.totem_placement_speed] {
                    mod_db.add(Modifier::new(stat, ModType::Inc, (30.0 * scale).floor()));
                }
            }
            "Stibnite" => mod_db.add(Modifier::new(s.evasion, ModType::Inc, (150.0 * scale).floor())),
            "Sulphur" => mod_db.add(Modifier::new(s.damage, ModType::Inc, (60.0 * scale).floor())),
            _ => {}
        }
    }
}

fn effect_key(mods: &[Modifier]) -> String {
    mods.iter().map(|m| format!("{:?}{:?}{:?}{:?}{:?}&", m.stat, m.ty, m.flags, m.keyword_flags, m.tags)).collect()
}

fn merge_strongest(groups: &mut Vec<(String, Vec<Modifier>)>, key: String, mods: Vec<Modifier>) {
    let index = groups.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
        groups.push((key, Vec::new()));
        groups.len() - 1
    });
    let merged = &mut groups[index].1;
    for m in mods {
        let same = merged.iter_mut().find(|o| {
            o.stat == m.stat
                && o.ty == m.ty
                && o.flags == m.flags
                && o.keyword_flags == m.keyword_flags
                && o.tags == m.tags
        });
        match same {
            Some(o) if m.value > o.value => *o = m,
            Some(_) => {}
            None => merged.push(m),
        }
    }
}

fn per_quality_line(text: &str, quality: u32) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let (granted, step) = lower.strip_suffix("% quality")?.rsplit_once(" per ")?;
    let step: f64 = step.parse().ok().filter(|n| *n > 0.0)?;
    let granted = granted.strip_prefix("grants ").unwrap_or(granted);
    let start = granted.find(|c: char| c.is_ascii_digit())?;
    let end = granted[start..].find(|c: char| !c.is_ascii_digit())? + start;
    if granted[end..].starts_with('.') {
        return None;
    }
    let value: f64 = granted[start..end].parse().ok()?;
    let steps = (f64::from(quality) / step).floor();
    let kind = granted[end..].replace("increased accuracy", "increased global accuracy rating");
    Some(format!("{}{}{kind}", &granted[..start], value * steps))
}

fn strip_slot_prefix<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &line[prefix.len()..])
}


#[cfg(test)]
mod tests {
    use super::*;
    use redux_mods::StatInterner;

    #[test]
    fn a_jewel_line_joined_with_the_next_still_moves_damage_to_fire() {
        let build = redux_core::parse_build_xml(
            r#"<PathOfBuilding><Build level="90"/><Tree activeSpec="1"><Spec treeVersion="3_30" nodes="26725"><Sockets><Socket nodeId="26725" itemId="1"/></Sockets></Spec></Tree>
<Items><Item id="1">Rarity: RARE
Test Bliss
Crimson Jewel
Implicits: 0
10% increased Cold Damage</Item></Items></PathOfBuilding>"#,
        )
        .unwrap();
        let parser = ModParser::new(&mut StatInterner::new());
        let alone = "Non-Unique Jewels cause Increases and Reductions to other Damage Types in a Large Radius to be Transformed to apply to Fire Damage";
        let joined = format!("{alone} Non-Unique Jewels cause Small and Notable Passive Skills in a Large Radius to also grant +4 to Strength");
        for line in [alone.to_string(), joined] {
            assert_eq!(RadiusRules::read(&build, &parser, &[(1, line)]).conversions.len(), 1);
        }
    }
}
