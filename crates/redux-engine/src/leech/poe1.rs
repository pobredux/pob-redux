use redux_mods::LeechSteps;

use super::{each, give, of_each, Each, Hands, Numbers, Pools, LIFE, SHIELD};

/// Of the pool, each second.
pub(crate) const BASE_RATE: f64 = 0.02;

#[derive(Clone, Debug)]
pub(crate) struct Leech {
    pub shows_average: bool,
    pub hits_per_second: f64,
    pub pools: Pools,
    pub rate_scale: Each,
    pub max_rate_percent: Each,
    pub max_rate: Each,
    max_instance: Each,
    pub instant: Each,
    pub instant_share: Each,
    pub instant_rate: Each,
    pub duration: Each,
    pub instances: Each,
    /// What a hit gives, then what a second of hitting gives.
    per_hit: Each,
    pub rate: Each,
    on_hit: Each,
    on_hit_rate: Each,
    on_kill: Each,
}

struct Hand {
    instant: Each,
    instant_share: Each,
    duration: Each,
}

impl Hand {
    fn new(steps: &LeechSteps, pools: &Pools, max_instance: &Each) -> Self {
        let mut leeched = [0.0; 3];
        let mut from_reaver = 0.0;
        for pass in 0..2 {
            let share = if pass == 1 { steps.crit_chance } else { 1.0 - steps.crit_chance };
            let of_pass = |resource: usize| match steps.resources[resource].percent[pass] {
                Some(percent) => percent.iter().zip(&steps.average[pass]).map(|(percent, dealt)| percent.max(0.0) / 100.0 * dealt).sum::<f64>(),
                None => 0.0,
            };
            for (resource, total) in leeched.iter_mut().enumerate() {
                if resource == LIFE && steps.ghost_reaver {
                    if steps.resources[SHIELD].percent[pass].is_some() {
                        from_reaver += of_pass(LIFE).min(max_instance[SHIELD]) * share;
                    }
                } else {
                    *total += of_pass(resource).min(max_instance[resource]) * share;
                }
            }
        }
        leeched[SHIELD] += from_reaver;
        let instant_share = each(|resource| steps.resources[resource].instant);
        let instant = each(|resource| leeched[resource] * instant_share[resource]);
        let duration = each(|resource| {
            let pool = pools.size[resource];
            if pool == 0.0 { 0.0 } else { leeched[resource] * (1.0 - instant_share[resource]) / pool / BASE_RATE }
        });
        Self { instant, instant_share, duration }
    }
}

impl Leech {
    pub fn new(hands: Hands, pools: Pools) -> Self {
        let main = hands.main;
        let of_pool = |percent: fn(&redux_mods::ResourceLeech) -> f64| each(|at| pools.size[at] * percent(&main.resources[at]) / 100.0);
        let max_instance = of_pool(|resource| resource.max_instance);
        let max_rate = of_pool(|resource| resource.max_rate);
        let own = Hand::new(main, &pools, &max_instance);
        let other = hands.off.map(|off| (off, Hand::new(off, &pools, &max_instance)));
        let share = if hands.both_hit { 1.0 } else { 0.5 };
        let combined = |value: &dyn Fn(&LeechSteps, &Hand, usize) -> f64| {
            each(|at| match &other {
                Some((off, hand)) => (value(main, &own, at) + value(off, hand, at)) * share,
                None => value(main, &own, at),
            })
        };
        let instant = combined(&|_, hand, at| hand.instant[at]);
        let instant_share = combined(&|_, hand, at| hand.instant_share[at]);
        let instant_rate = combined(&|steps, hand, at| hand.instant[at] * steps.hits_per_second);
        let duration = combined(&|_, hand, at| hand.duration[at]);
        let mut instances = combined(&|steps, hand, at| hand.duration[at] * steps.hits_per_second);
        let on_hit = combined(&|steps, _, at| steps.resources[at].on_hit);
        let on_hit_rate = combined(&|steps, _, at| steps.resources[at].on_hit * steps.hits_per_second);
        let on_kill = combined(&|steps, _, at| steps.resources[at].on_kill);
        let rate_scale = each(|at| main.resources[at].rate);
        let mut per_hit = each(|at| pools.size[at] * BASE_RATE * rate_scale[at]);
        let mut rate = each(|at| instances[at] * per_hit[at]);
        if main.immortal_ambition {
            rate[SHIELD] += rate[LIFE];
            per_hit[SHIELD] += per_hit[LIFE];
        }
        if main.immortal_ambition || main.only_instant_life {
            rate[LIFE] = 0.0;
            per_hit[LIFE] = 0.0;
        }
        if main.only_instant_life {
            instances[LIFE] = 0.0;
        }
        Self {
            shows_average: main.shows_average,
            hits_per_second: hands.off.map_or(main.hits_per_second, |off| (main.hits_per_second + off.hits_per_second) / 2.0),
            pools,
            rate_scale,
            max_rate_percent: each(|at| main.resources[at].max_rate),
            max_rate,
            max_instance,
            per_hit: each(|at| instant[at] + per_hit[at].min(max_rate[at]) * duration[at] * pools.recovery[at]),
            rate: each(|at| instant_rate[at] + rate[at].min(max_rate[at]) * pools.recovery[at]),
            instant,
            instant_share,
            instant_rate,
            duration,
            instances,
            on_hit,
            on_hit_rate,
            on_kill,
        }
    }

    pub(super) fn numbers(&self) -> Numbers {
        let mut all = Vec::new();
        give(&mut all, of_each!("Max", "LeechInstance"), self.max_instance);
        give(&mut all, of_each!("Max", "LeechRate"), self.max_rate);
        give(&mut all, of_each!("LeechInstant"), self.instant);
        give(&mut all, of_each!("LeechInstantProportion"), self.instant_share);
        give(&mut all, of_each!("LeechInstantRate"), self.instant_rate);
        give(&mut all, of_each!("LeechDuration"), self.duration);
        give(&mut all, of_each!("LeechInstances"), self.instances);
        give(&mut all, of_each!("LeechPerHit"), self.per_hit);
        give(&mut all, of_each!("LeechRate"), self.rate);
        give(&mut all, of_each!("OnHit"), self.on_hit);
        give(&mut all, of_each!("OnHitRate"), self.on_hit_rate);
        give(&mut all, of_each!("OnKill"), self.on_kill);
        if self.shows_average {
            give(&mut all, of_each!("LeechGainPerHit"), each(|at| self.per_hit[at] + self.on_hit[at]));
        } else {
            give(&mut all, of_each!("LeechGainRate"), each(|at| self.rate[at] + self.on_hit_rate[at]));
        }
        all
    }
}
