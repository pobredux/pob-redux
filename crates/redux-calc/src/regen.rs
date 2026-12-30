use redux_core::Game;
use std::cell::RefCell;

use redux_mods::store::SKILL_SOURCES;
use redux_mods::{BreakdownSink, EvalContext, LayeredModStore, ModType, StatId, WellKnownStats};

const MANA: usize = 0;
const LIFE: usize = 1;
const ENERGY_SHIELD: usize = 2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pools {
    pub mana: f64,
    pub life: f64,
    pub energy_shield: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RegenBonus {
    pub mana_pct: f64,
    pub mana_inc: f64,
    pub mana_more: f64,
    pub life_inc: f64,
    pub life_more: f64,
}

struct Resource {
    regen: StatId,
    regen_pct: StatId,
    no_regen: StatId,
    cannot_gain: StatId,
    unaffected: StatId,
    degen: StatId,
    degen_pct: StatId,
    tincture_degen: Option<StatId>,
    recovery: StatId,
    recovery_rate: StatId,
    recovery_per_regen: StatId,
    overflow: StatId,
    increases_move_to: &'static [usize],
    move_flags: Vec<StatId>,
    also_recovers: Vec<(usize, StatId)>,
}

fn resources(s: &WellKnownStats) -> [Resource; 3] {
    [
        Resource {
            regen: s.mana_regen,
            regen_pct: s.mana_regen_pct,
            no_regen: s.no_mana_regen,
            cannot_gain: s.cannot_gain_mana,
            unaffected: s.unaffected_by_mana_regen,
            degen: s.mana_degen,
            degen_pct: s.mana_degen_pct,
            tincture_degen: Some(s.mana_degen_pct_tincture),
            recovery: s.mana_recovery,
            recovery_rate: s.mana_recovery_rate,
            recovery_per_regen: s.mana_recovery_per_regen,
            overflow: s.overflow_mana_recovery,
            increases_move_to: &[LIFE, ENERGY_SHIELD],
            move_flags: vec![s.mana_regen_to_life_regen, s.mana_regen_to_es_regen],
            also_recovers: vec![(LIFE, s.mana_regen_recovers_life), (ENERGY_SHIELD, s.mana_regen_recovers_es)],
        },
        Resource {
            regen: s.life_regen,
            regen_pct: s.life_regen_pct,
            no_regen: s.no_life_regen,
            cannot_gain: s.cannot_gain_life,
            unaffected: s.unaffected_by_life_regen,
            degen: s.life_degen,
            degen_pct: s.life_degen_pct,
            tincture_degen: Some(s.life_degen_pct_tincture),
            recovery: s.life_recovery,
            recovery_rate: s.life_recovery_rate,
            recovery_per_regen: s.life_recovery_per_regen,
            overflow: s.overflow_life_recovery,
            increases_move_to: &[ENERGY_SHIELD],
            move_flags: vec![s.life_regen_to_es_regen],
            also_recovers: vec![(ENERGY_SHIELD, s.life_regen_recovers_es)],
        },
        Resource {
            regen: s.es_regen,
            regen_pct: s.es_regen_pct,
            no_regen: s.no_es_regen,
            cannot_gain: s.cannot_gain_es,
            unaffected: s.unaffected_by_es_regen,
            degen: s.es_degen,
            degen_pct: s.es_degen_pct,
            tincture_degen: None,
            recovery: s.es_recovery,
            recovery_rate: s.es_recovery_rate,
            recovery_per_regen: s.es_recovery_per_regen,
            overflow: s.overflow_es_recovery,
            increases_move_to: &[],
            move_flags: Vec::new(),
            also_recovers: Vec::new(),
        },
    ]
}

const SHOWN: [[&str; 9]; 3] = [
    [
        "StepManaRegenBase",
        "StepManaRegenIncreased",
        "StepManaRegenMore",
        "StepManaRegenRecoveryRate",
        "StepManaRegenRate",
        "StepManaRegenKept",
        "ManaDegen",
        "ManaRecovery",
        "StepManaOverflow",
    ],
    [
        "StepLifeRegenBase",
        "StepLifeRegenIncreased",
        "StepLifeRegenMore",
        "StepLifeRegenRecoveryRate",
        "StepLifeRegenRate",
        "StepLifeRegenKept",
        "LifeDegen",
        "LifeRecovery",
        "StepLifeOverflow",
    ],
    [
        "StepEnergyShieldRegenBase",
        "StepEnergyShieldRegenIncreased",
        "StepEnergyShieldRegenMore",
        "StepEnergyShieldRegenRecoveryRate",
        "StepEnergyShieldRegenRate",
        "StepEnergyShieldRegenKept",
        "EnergyShieldDegen",
        "EnergyShieldRecovery",
        "StepEnergyShieldOverflow",
    ],
];

fn to_tenth(value: f64) -> f64 {
    (value * 10.0 + 0.5).floor() / 10.0
}

fn cut_to_hundredth(value: f64) -> f64 {
    (value * 100.0).floor() / 100.0
}

/// The net recovery of each pool, then what regeneration alone gives it.
pub(crate) fn net_recovery<B: BreakdownSink>(
    store: &LayeredModStore<'_, '_>,
    s: &WellKnownStats,
    game: Game,
    ctx: &EvalContext,
    [pools, from_flasks]: [Pools; 2],
    bonus: RegenBonus,
    sink: &mut B,
) -> [Pools; 2] {
    let sink = RefCell::new(sink);
    let of_character = |ty: ModType, stat: StatId| {
        let mut total = 0.0;
        let sink = &mut **sink.borrow_mut();
        sink.begin(stat, ty);
        store.for_each_matching(stat, ty, ctx, |value, source| {
            if !SKILL_SOURCES.contains(&source) {
                total += value;
                sink.record(stat, ty, value, source);
            }
        });
        total
    };
    let more = |stat: StatId| store.more(stat, ctx, &mut **sink.borrow_mut());
    let zealots_oath = store.flag(s.zealots_oath, ctx);
    let totals = [pools.mana, pools.life, pools.energy_shield];
    let mut moved_inc = [bonus.mana_inc, bonus.life_inc, 0.0];
    let mut extra_flat = [0.0; 3];
    let mut extra_pct = [bonus.mana_pct, 0.0, 0.0];
    let mut extra_recovery = [from_flasks.mana, from_flasks.life, from_flasks.energy_shield];
    let mut extra_overflow = [0.0; 3];
    let extra_more = [bonus.mana_more, bonus.life_more, 1.0];
    let mut net = [0.0; 3];
    let mut rates = [0.0; 3];

    for (i, r) in resources(s).iter().enumerate() {
        let total = totals[i];
        let rate_capped = i == LIFE && store.flag(s.no_life_outside_leech, ctx);
        let recovery_mod = if rate_capped {
            1.0
        } else {
            (1.0 + of_character(ModType::Inc, r.recovery_rate) / 100.0) * more(r.recovery_rate)
        };
        let mut regenerated = 0.0;
        let mut factors = [0.0, 1.0, 1.0];
        let regenerates = !store.flag(r.no_regen, ctx) && !store.flag(r.cannot_gain, ctx);
        if regenerates && game == Game::Poe1 && i == LIFE && zealots_oath {
            extra_flat[ENERGY_SHIELD] += of_character(ModType::Base, r.regen).max(0.0);
            extra_pct[ENERGY_SHIELD] += of_character(ModType::Base, r.regen_pct).max(0.0);
        } else if regenerates {
            let mut inc = moved_inc[i] + of_character(ModType::Inc, r.regen);
            let mut regen_more = more(r.regen) * extra_more[i];
            if game == Game::Poe2 {
                inc += of_character(ModType::Inc, r.recovery_rate);
                regen_more *= more(r.recovery_rate);
            }
            for (&target, &flag) in r.increases_move_to.iter().zip(&r.move_flags) {
                if store.flag(flag, ctx) {
                    moved_inc[target] += inc;
                    inc = 0.0;
                }
            }
            let flat = of_character(ModType::Base, r.regen);
            let pct = of_character(ModType::Base, r.regen_pct);
            if i == LIFE && game == Game::Poe1 {
                let shared = of_character(ModType::Base, s.life_regen_applies_to_es).clamp(0.0, 100.0) / 100.0;
                extra_flat[ENERGY_SHIELD] += cut_to_hundredth(flat * shared);
                extra_pct[ENERGY_SHIELD] += cut_to_hundredth(pct * shared);
            }
            let regen_base = flat + extra_flat[i] + total * (pct + extra_pct[i]) / 100.0;
            let regen = regen_base * (1.0 + inc / 100.0) * regen_more;
            factors = [regen_base, 1.0 + inc / 100.0, regen_more];
            for &(target, flag) in &r.also_recovers {
                if store.flag(flag, ctx) {
                    extra_recovery[target] += regen;
                }
            }
            regenerated = to_tenth(if game == Game::Poe1 { regen * recovery_mod } else { regen });
        }
        rates[i] = regenerated;
        let tincture = r.tincture_degen.map_or(0.0, |stat| of_character(ModType::Base, stat));
        let degen = of_character(ModType::Base, r.degen)
            + total * of_character(ModType::Base, r.degen_pct) / 100.0
            + (total * tincture / 100.0).max(tincture);
        let degen = degen.max(0.0) * (1.0 + of_character(ModType::Inc, r.degen) / 100.0) * more(r.degen);
        let recovered = (of_character(ModType::Base, r.recovery)
            + extra_recovery[i]
            + regenerated * of_character(ModType::Base, r.recovery_per_regen))
            * recovery_mod;
        let kept = if store.flag(r.unaffected, ctx) { 0.0 } else { regenerated };
        let overflow = of_character(ModType::Base, r.overflow);
        net[i] = kept - degen + recovered + overflow + extra_overflow[i];
        if B::RECORDS {
            let [base, increased, more] = factors;
            let values = [base, increased, more, recovery_mod, regenerated, kept, degen, recovered, overflow + extra_overflow[i]];
            sink.borrow_mut().outputs(std::array::from_fn::<_, 9, _>(|at| (SHOWN[i][at], values[at])));
        }
        if game == Game::Poe2 && i == LIFE && zealots_oath && net[i] > 0.0 {
            extra_overflow[ENERGY_SHIELD] += net[i] - recovered;
            net[i] = 0.0;
        }
    }
    [net, rates].map(|of| Pools { mana: of[MANA], life: of[LIFE], energy_shield: of[ENERGY_SHIELD] })
}
