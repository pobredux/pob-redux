use redux_core::Game;
use redux_mods::stats::WellKnownStats;
use redux_mods::store::LayeredModStore;
use redux_mods::{CondId, EvalContext, LeechStats, LeechSteps, ModType, NoopBreakdown, ResourceLeech, StatId, LEECHED};

use crate::conversion::CHAOS;

/// In percent of the pool, for each resource in the order of `LEECHED`.
const MAX_INSTANCE: f64 = 10.0;
const MAX_RATE: [f64; LEECHED.len()] = [20.0, 20.0, 10.0];

pub(crate) struct Reader<'a> {
    pub store: &'a LayeredModStore<'a, 'a>,
    pub stats: &'a WellKnownStats,
    pub ctx: &'a EvalContext,
    pub is_crit: CondId,
    pub game: Game,
    /// What the uses of the skill add, in percent.
    pub life_from_physical: f64,
}

#[derive(Clone, Copy)]
pub(crate) enum Hitter {
    Player,
    /// A totem, or a trap or mine in PoE1, which leeches to the player only what says so.
    Ally,
    /// Only hits for the sake of ailments.
    Fake,
}

impl Reader<'_> {
    fn base(&self, stat: StatId, ctx: &EvalContext) -> f64 {
        self.store.sum(ModType::Base, stat, ctx, &mut NoopBreakdown)
    }

    fn flag(&self, stat: StatId, ctx: &EvalContext) -> bool {
        self.store.flag(stat, ctx)
    }

    fn scale(&self, stat: StatId) -> f64 {
        (1.0 + self.store.sum(ModType::Inc, stat, self.ctx, &mut NoopBreakdown) / 100.0) * self.store.more(stat, self.ctx, &mut NoopBreakdown)
    }

    fn percent(&self, own: &LeechStats, by: Hitter, ctx: &EvalContext) -> Option<[f64; 5]> {
        let barred = matches!(by, Hitter::Fake)
            || self.flag(own.cannot, ctx)
            || self.flag(own.cannot_from_enemy, ctx)
            || self.flag(own.cannot_gain, ctx);
        if barred {
            return None;
        }
        if matches!(by, Hitter::Ally) {
            return Some([self.base(own.to_player, ctx); 5]);
        }
        let from_any = self.base(own.of_damage, ctx) + self.base(own.of_enemy, ctx) / 100.0;
        let mut of_type = own.of_type.map(|stat| self.base(stat, ctx));
        if own.of_damage == self.stats.leech[0].of_damage {
            of_type[0] += self.life_from_physical;
        }
        let of_elements = self.base(own.of_elements, ctx);
        let is_elemental = |i: usize| i != 0 && i != CHAOS;
        Some(match self.game {
            Game::Poe1 => {
                let shield = own.of_damage == self.stats.leech[2].of_damage;
                let from_any = from_any + if shield { 0.0 } else { self.base(self.stats.damage_leech, ctx) };
                if self.flag(own.based_on[CHAOS], ctx) {
                    let mut only_chaos = [0.0; 5];
                    only_chaos[CHAOS] = from_any + of_type.iter().sum::<f64>() + of_elements;
                    only_chaos
                } else {
                    std::array::from_fn(|i| from_any + of_type[i] + if is_elemental(i) { of_elements } else { 0.0 })
                }
            }
            Game::Poe2 => {
                let by_elements = self.flag(own.based_on_elements, ctx);
                std::array::from_fn(|i| {
                    if i == 0 && self.flag(own.none_from_physical, ctx) {
                        return 0.0;
                    }
                    let takes_physical = i != 0 && ((is_elemental(i) && by_elements) || self.flag(own.based_on[i], ctx));
                    from_any
                        + of_type[i]
                        + if is_elemental(i) { of_elements } else { 0.0 }
                        + if takes_physical { of_type[0] } else { 0.0 }
                })
            }
        })
    }

    pub fn read(&self, by: Hitter, hits: LeechSteps) -> LeechSteps {
        let s = self.stats;
        let mut on_crit = self.ctx.clone();
        on_crit.set_condition(self.is_crit, true);
        let no_life_gain = self.flag(s.no_life_outside_leech, self.ctx);
        let resources = std::array::from_fn(|at| {
            let own = &s.leech[at];
            let gains = !matches!(by, Hitter::Ally) && !self.flag(own.cannot_gain, self.ctx) && !(at == 0 && no_life_gain);
            let on_hit = self.base(own.on_hit, self.ctx) + self.base(own.on_hit_of_enemy, self.ctx);
            ResourceLeech {
                percent: [self.ctx, &on_crit].map(|ctx| match by {
                    Hitter::Ally if at != 0 => None,
                    _ => self.percent(own, by, ctx),
                }),
                instant: self.base(own.instant, self.ctx).clamp(0.0, 100.0) / 100.0,
                rate: self.scale(own.rate),
                amount: self.scale(own.amount).max(0.0),
                max_instance: self.store.calc_value(own.max_instance, MAX_INSTANCE, self.ctx, &mut NoopBreakdown),
                max_rate: self.store.calc_value(own.max_rate, MAX_RATE[at], self.ctx, &mut NoopBreakdown),
                on_hit: if gains && !matches!(by, Hitter::Fake) { on_hit } else { 0.0 },
                on_kill: if gains { self.base(own.on_kill, self.ctx).floor() } else { 0.0 },
            }
        });
        LeechSteps {
            ghost_reaver: self.flag(s.ghost_reaver, self.ctx),
            immortal_ambition: self.flag(s.immortal_ambition, self.ctx),
            only_instant_life: self.flag(s.only_instant_life_leech, self.ctx),
            mana_recovers_shield: self.flag(s.mana_leech_recovers_es, self.ctx),
            resources,
            ..hits
        }
    }
}
