use crate::ALLIES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drained {
    TypedAegis,
    ElementalAegis,
    SharedAegis,
    Guard,
    Ward,
    EnergyShield,
    EternalLife,
    Mana,
    LossPrevented,
    LossPreventedBelowHalf,
    Life,
    Overkill,
}

pub const DRAINED: usize = 12;

#[derive(Clone, Copy, Debug, Default)]
pub struct PoolLevels {
    pub allies: [f64; ALLIES.len()],
    pub typed_aegis: [f64; 5],
    pub elemental_aegis: f64,
    pub shared_aegis: f64,
    pub guard: f64,
    pub ward: f64,
    pub energy_shield: f64,
    pub mana: f64,
    pub life: f64,
}

/// What one hit takes from every pool, per damage type.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drain {
    pub taken: [f64; 5],
    pub lost: [[f64; DRAINED]; 5],
    pub lost_allies: [[f64; ALLIES.len()]; 5],
    pub left: PoolLevels,
    pub overkill: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct MaxHitSteps {
    pub hit: f64,
    pub enemy_multiplier: f64,
    pub taken_as: [f64; 5],
    pub pools: [f64; 5],
    pub approximate: bool,
    pub drain: Drain,
}

#[derive(Clone, Debug)]
pub struct DrainSteps {
    pub full: PoolLevels,
    pub enemy_hit: Drain,
    pub max_hits: [Option<MaxHitSteps>; 5],
}
