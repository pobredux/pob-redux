use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default)]
pub struct HitSource {
    pub uses_per_second: f64,
    pub hit_speed: f64,
    pub unleashed: Option<f64>,
    pub combined_damage: f64,
    pub crit_damage: f64,
    pub ailment_threshold: f64,
    pub shock_chance: f64,
    pub ignite_chance: f64,
    pub ignite_damage: f64,
    pub freeze_buildup: f64,
    pub freeze_duration_mult: f64,
    pub energy_more: f64,
    pub strongest_share: [f64; 3],
    pub cull_multiplier: f64,
    pub own_cull_multiplier: f64,
    pub poison_unmitigated: f64,
    /// Damage per second and in all of one PoE1 poison.
    pub single_poison: Option<[f64; 2]>,
    pub every_stack_dps: Option<[f64; 3]>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct HeavyStun {
    pub buildup: f64,
    pub primed: Option<f64>,
    pub hits_per_second: f64,
    pub duration: f64,
}

impl HeavyStun {
    /// Seconds from one Heavy Stun to the next, or none when the enemy never gets Heavy Stunned.
    pub fn cycle(&self) -> Option<f64> {
        if self.buildup <= 0.0 || self.hits_per_second <= 0.0 {
            return None;
        }
        let filled = (1.0 / self.buildup).ceil();
        let hits = self.primed.map_or(filled, |primed| filled.min((primed / self.buildup).ceil() + 1.0));
        Some(hits / self.hits_per_second + self.duration)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CalcOutput {
    pub str_stat: f64,
    pub dex_stat: f64,
    pub int_stat: f64,
    pub life: f64,
    pub mana: f64,
    pub life_unreserved: f64,
    pub es_recovery_cap: f64,
    pub life_regen_rate: f64,
    pub mana_regen_rate: f64,
    pub es_regen_rate: f64,
    pub mana_unreserved: f64,
    pub energy_shield: f64,
    pub spirit: f64,
    pub ward: f64,
    pub life_regen: f64,
    pub mana_regen: f64,
    pub es_regen: f64,
    pub armour: f64,
    pub evasion: f64,
    pub deflection: f64,
    pub physical_damage_reduction: f64,
    pub evade_chance: f64,
    pub block_chance: f64,
    pub spell_block_chance: f64,
    pub blocks_per_second: f64,
    pub spell_suppression: f64,
    pub fire_resist: f64,
    pub cold_resist: f64,
    pub lightning_resist: f64,
    pub chaos_resist: f64,
    pub fire_resist_overcap: f64,
    pub cold_resist_overcap: f64,
    pub lightning_resist_overcap: f64,
    pub chaos_resist_overcap: f64,
    pub physical_max_hit: f64,
    pub fire_max_hit: f64,
    pub cold_max_hit: f64,
    pub lightning_max_hit: f64,
    pub chaos_max_hit: f64,
    pub total_ehp: f64,
    pub movement_speed_mod: f64,
    pub action_speed_mod: f64,
    pub effective_movement_speed_mod: f64,
    pub accuracy: f64,
    pub hit_chance: f64,
    pub crit_chance: f64,
    pub crit_multiplier: f64,
    pub speed: f64,
    pub average_hit: f64,
    pub hit_by_type: [f64; 5],
    pub off_hand_hit_by_type: [f64; 5],
    pub heavy_stun: HeavyStun,
    pub copied_damage: f64,
    pub impale_dps: f64,
    pub impales: bool,
    pub mana_cost: f64,
    pub unrounded_mana_cost: f64,
    pub life_cost: f64,
    pub hit_dps: f64,
    pub ignite_dps: f64,
    pub bleed_dps: f64,
    pub poison_dps: f64,
    pub poison_chance: f64,
    pub burning_ground_dps: f64,
    pub caustic_ground_dps: f64,
    pub total_dot_dps: f64,
    pub mirage_hit_dps: f64,
    pub mirage_impale_dps: f64,
    pub mirage_dot_dps: f64,
    pub mirage_skill_dot_dps: f64,
    pub skill_dot_dps: f64,
    pub decay_dps: f64,
    pub buffed_cast_speed: f64,
    pub combined_dps: f64,
    pub minion_combined_dps: f64,
    pub minion: Option<Box<CalcOutput>>,
    #[serde(skip)]
    pub hit_source: HitSource,
}
