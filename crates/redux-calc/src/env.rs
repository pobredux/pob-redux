use redux_core::{Build, ConfigValue, Game, PassiveTree};
use redux_mods::{EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModType, Modifier, WellKnownStats};

use crate::GameRules;

#[derive(Clone, Debug)]
pub struct EnemyConfig {
    pub level: u32,
    pub armour: f64,
    pub evasion: f64,
    pub accuracy: f64,
    pub phys_damage: f64,
    pub ele_damage: f64,
    pub chaos_damage: f64,
    pub fire_resist: f64,
    pub cold_resist: f64,
    pub lightning_resist: f64,
    pub chaos_resist: f64,
}

impl Default for EnemyConfig {
    fn default() -> Self {
        Self {
            level: 82,
            armour: 8000.0,
            evasion: 1200.0,
            accuracy: 900.0,
            phys_damage: 2200.0,
            ele_damage: 2200.0,
            chaos_damage: 900.0,
            fire_resist: 50.0,
            cold_resist: 50.0,
            lightning_resist: 50.0,
            chaos_resist: 30.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkillInput {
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
    pub damage_effectiveness: f64,
    pub base_crit_chance: f64,
    pub base_speed: f64,
}

impl Default for SkillInput {
    fn default() -> Self {
        Self {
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
            damage_effectiveness: 1.0,
            base_crit_chance: 5.0,
            base_speed: 1.4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CalcedBase {
    pub game: Game,
    pub rules: GameRules,
    pub level: u32,
    pub base_str: f64,
    pub base_dex: f64,
    pub base_int: f64,
    pub gear_armour: f64,
    pub gear_evasion: f64,
    pub gear_es: f64,
    pub gear_spirit: f64,
    pub stats: WellKnownStats,
    pub mod_db: ModDb,
    pub ctx: EvalContext,
    pub enemy: EnemyConfig,
    pub skill: SkillInput,
}

impl CalcedBase {
    pub fn compile(
        build: &Build,
        tree: Option<&PassiveTree>,
        parser: &ModParser,
        stat_count: usize,
        base_attrs: (u32, u32, u32),
        skill: SkillInput,
    ) -> Self {
        let rules = GameRules::for_game(build.game);
        let mut mod_db = ModDb::with_stat_capacity(stat_count);
        let mut gear_armour = 0.0;
        let mut gear_evasion = 0.0;
        let mut gear_es = 0.0;
        let mut gear_spirit = 0.0;
        let mut weapon_skill = skill;

        if let (Some(tree), Some(spec)) = (tree, build.active_spec_ref()) {
            for (node_id, line) in spec.stat_lines(tree) {
                let parsed = parser.parse_line(line, node_id);
                mod_db.extend(parsed.mods);
            }
        }

        for (slot, item) in build.equipped_items() {
            if let Some(a) = item.armour {
                gear_armour += a;
            }
            if let Some(e) = item.evasion {
                gear_evasion += e;
            }
            if let Some(es) = item.energy_shield {
                gear_es += es;
            }
            if let Some(sp) = item.spirit {
                gear_spirit += sp;
            }
            if slot == "Weapon 1" {
                if let (Some(lo), Some(hi)) = (item.phys_min, item.phys_max) {
                    weapon_skill.base_phys_min = lo;
                    weapon_skill.base_phys_max = hi;
                }
                if let Some(c) = item.crit_chance {
                    weapon_skill.base_crit_chance = c;
                }
                if let Some(aps) = item.attack_rate {
                    weapon_skill.base_speed = aps;
                }
            }
            for line in item.all_mod_lines() {
                let parsed = parser.parse_line(&line.text, 100_000 + item.id);
                mod_db.extend(parsed.mods);
            }
        }

        let mut ctx = EvalContext::with_flags(weapon_skill.flags, weapon_skill.keyword_flags);
        let mut enemy = EnemyConfig::default();

        if let Some(cs) = build.active_config_set_ref() {
            for blk in &cs.custom_mods {
                if !blk.enabled {
                    continue;
                }
                for line in blk.text.lines() {
                    let parsed = parser.parse_line(line, 900_000);
                    mod_db.extend(parsed.mods);
                }
            }
            apply_config_map(&cs.placeholders, &mut ctx, &mut enemy, parser);
            apply_config_map(&cs.inputs, &mut ctx, &mut enemy, parser);
        }

        if let Some(bandit) = build.bandit.as_deref() {
            match bandit {
                "Alira" => {
                    for stat in [
                        parser.stats.fire_resist,
                        parser.stats.cold_resist,
                        parser.stats.lightning_resist,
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

        Self {
            game: build.game,
            rules,
            level: build.level.max(1),
            base_str: base_attrs.0 as f64,
            base_dex: base_attrs.1 as f64,
            base_int: base_attrs.2 as f64,
            gear_armour,
            gear_evasion,
            gear_es,
            gear_spirit,
            stats: parser.stats,
            mod_db,
            ctx,
            enemy,
            skill: weapon_skill,
        }
    }
}

fn apply_config_map(
    map: &rustc_hash::FxHashMap<String, ConfigValue>,
    ctx: &mut EvalContext,
    enemy: &mut EnemyConfig,
    parser: &ModParser,
) {
    let c = parser.conds;
    for (k, v) in map {
        match (k.as_str(), v) {
            ("conditionKilledRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.killed_recently, *b),
            ("conditionCritRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.crit_recently, *b),
            ("conditionBeenHitRecently", ConfigValue::Bool(b)) => ctx.set_condition(c.been_hit_recently, *b),
            ("conditionFullLife", ConfigValue::Bool(b)) => ctx.set_condition(c.full_life, *b),
            ("conditionLowLife", ConfigValue::Bool(b)) => ctx.set_condition(c.low_life, *b),
            ("conditionFullEnergyShield", ConfigValue::Bool(b)) => ctx.set_condition(c.full_es, *b),
            ("conditionLowEnergyShield", ConfigValue::Bool(b)) => ctx.set_condition(c.low_es, *b),
            ("conditionMoving", ConfigValue::Bool(b)) => ctx.set_condition(c.moving, *b),
            ("conditionStationary", ConfigValue::Bool(b)) => ctx.set_condition(c.stationary, *b),
            ("conditionLeeching", ConfigValue::Bool(b)) => ctx.set_condition(c.leeching, *b),
            ("conditionFortified", ConfigValue::Bool(b)) => ctx.set_condition(c.fortified, *b),
            ("conditionEnemyBleeding", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_bleeding, *b),
            ("conditionEnemyIgnited", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_ignited, *b),
            ("conditionEnemyChilled", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_chilled, *b),
            ("conditionEnemyFrozen", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_frozen, *b),
            ("conditionEnemyShocked", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_shocked, *b),
            ("conditionEnemyPoisoned", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_poisoned, *b),
            ("conditionEnemyLowLife", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_low_life, *b),
            ("conditionEnemyFullLife", ConfigValue::Bool(b)) => ctx.set_condition(c.enemy_full_life, *b),
            ("buffOnslaught", ConfigValue::Bool(b)) => ctx.set_condition(c.onslaught, *b),
            ("enemyLevel", ConfigValue::Number(n)) => enemy.level = (*n).max(1.0) as u32,
            ("enemyArmour", ConfigValue::Number(n)) => enemy.armour = *n,
            ("enemyEvasion", ConfigValue::Number(n)) => enemy.evasion = *n,
            ("enemyFireResist", ConfigValue::Number(n)) => enemy.fire_resist = *n,
            ("enemyColdResist", ConfigValue::Number(n)) => enemy.cold_resist = *n,
            ("enemyLightningResist", ConfigValue::Number(n)) => enemy.lightning_resist = *n,
            ("enemyChaosResist", ConfigValue::Number(n)) => enemy.chaos_resist = *n,
            ("enemyPhysicalDamage", ConfigValue::Number(n)) => enemy.phys_damage = *n,
            ("enemyFireDamage" | "enemyColdDamage" | "enemyLightningDamage", ConfigValue::Number(n)) => {
                enemy.ele_damage = *n;
            }
            ("enemyChaosDamage", ConfigValue::Number(n)) => enemy.chaos_damage = *n,
            _ => {}
        }
    }
}
