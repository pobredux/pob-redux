use redux_calc::CalcOutput;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ScoreWeights {
    pub dps: f64,
    pub life: f64,
    pub ehp: f64,
}

impl ScoreWeights {
    pub const BALANCED: Self = Self { dps: 1.0, life: 1.0, ehp: 1.0 };
    pub const DEFENCE: Self = Self { dps: 0.5, life: 1.5, ehp: 1.5 };
    pub const DAMAGE: Self = Self { dps: 2.0, life: 0.6, ehp: 0.6 };
}

pub fn score_candidate(
    base: &CalcOutput,
    cand: &CalcOutput,
    w: ScoreWeights,
    chaos_target: f64,
) -> f64 {
    let ratio = |a: f64, b: f64| -> f64 {
        if a > 0.0 && b > 0.0 {
            (a / b).ln()
        } else {
            0.0
        }
    };
    let base_pool = (base.life + base.energy_shield).max(1.0);
    let cand_pool = (cand.life + cand.energy_shield).max(1.0);

    let mut s = w.dps * ratio(cand.combined_dps, base.combined_dps)
        + w.life * ratio(cand_pool, base_pool)
        + w.ehp * ratio(cand.total_ehp, base.total_ehp);

    let res_penalty = |r: f64| (75.0 - r).max(0.0) * 0.02;
    s -= res_penalty(cand.fire_resist) - res_penalty(base.fire_resist);
    s -= res_penalty(cand.cold_resist) - res_penalty(base.cold_resist);
    s -= res_penalty(cand.lightning_resist) - res_penalty(base.lightning_resist);

    let chaos_pen = |r: f64| (chaos_target - r).max(0.0) * 0.01;
    s -= chaos_pen(cand.chaos_resist) - chaos_pen(base.chaos_resist);

    let ms_loss = (base.movement_speed_mod - cand.movement_speed_mod).max(0.0);
    s -= ms_loss * 2.0;
    s
}
