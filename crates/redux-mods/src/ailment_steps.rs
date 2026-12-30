/// The ailments that deal damage, in the order their steps are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamagingAilment {
    Bleed,
    Ignite,
    Poison,
}

/// What one hand's damaging ailment is made of. Pairs hold a normal and a critical hit, or the lowest and highest roll.
#[derive(Clone, Copy, Debug, Default)]
pub struct AilmentSteps {
    pub chance: [f64; 2],
    pub crit_chance: f64,
    pub ranges: [[f64; 2]; 2],
    pub dot_multi: [f64; 2],
    pub hit_chance: f64,
    pub dps_multiplier: f64,
    pub hit_rate: f64,
    pub has_cooldown: bool,
    pub totems: f64,
    pub configured: Option<f64>,
    /// How many poisons one application leaves.
    pub applied: f64,
    pub stacks: f64,
    pub max_stacks: f64,
    pub base_duration: f64,
    pub duration_multiplier: f64,
    pub expiry: f64,
    pub rate: f64,
    pub percent_per_second: f64,
    pub magnitude: f64,
    pub ruthless: f64,
    pub fist_of_war: f64,
    pub warcry: f64,
    /// The damage type whose resistance counts.
    pub resisted_as: usize,
    pub resist: f64,
    pub taken_increased: f64,
    pub taken_more: f64,
    pub dps: f64,
}
