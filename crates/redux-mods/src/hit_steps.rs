/// What one hand's hit damage is made of. Damage types go in the order Physical, Lightning, Cold, Fire, Chaos,
/// and pairs hold the lowest and highest roll.
#[derive(Clone, Debug, Default)]
pub struct HitSteps {
    pub from_weapon: bool,
    pub unscalable: bool,
    pub base_multiplier: f64,
    pub added_multiplier: f64,
    pub types: [TypeSteps; 5],
    /// Increased percentages and more multipliers for all damage, and for elemental damage.
    pub general: (f64, f64),
    pub elemental: (f64, f64),
    pub convert: [[f64; 5]; 5],
    pub gain: [[f64; 5]; 5],
    pub keep: [f64; 5],
    pub any_more: [f64; 2],
    pub double_chance: f64,
    pub triple_chance: f64,
    pub ruthless: f64,
    pub fist_of_war: f64,
    pub ancestral_boost: f64,
    pub ancestral_boost_source: &'static str,
    pub warcry: f64,
    pub lucky_hits: bool,
    pub lucky_crits: bool,
    /// Extra damage rolls of a normal and a critical hit; below zero the lower roll counts.
    pub extra_rolls: [f64; 2],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TypeSteps {
    pub source: [f64; 2],
    pub added: [f64; 2],
    /// Base damage PoB adds without a line of its own.
    pub unlisted: f64,
    pub increased: f64,
    pub more: f64,
    pub own_more: [f64; 2],
    pub dealt: bool,
    /// What the hit does on average when it is not critical.
    pub average: f64,
    pub enemy: EnemySteps,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EnemySteps {
    /// The damage type whose resistance counts.
    pub resisted_as: usize,
    pub equals_yours: bool,
    pub resist: f64,
    pub penetration: f64,
    pub least_penetrated: f64,
    pub cannot_penetrate: bool,
    pub ignores_positive: bool,
    /// The share of hits that meet the resistance.
    pub counted: f64,
    pub inverted: f64,
    pub taken_increased: f64,
    pub taken_more: f64,
}
