#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buildup {
    Freeze,
    HeavyStun,
}

/// Percentages of the bar that one hit fills. The lists hold the lowest, highest and average hit.
#[derive(Clone, Copy, Debug)]
pub struct BuildupSteps {
    pub poise: f64,
    pub hit: [f64; 3],
    pub crit: [f64; 3],
    pub average: f64,
}
