use redux_mods::LeechSteps;

use super::{each, give, of_each, Each, Hands, Numbers, Pools, LIFE, MANA, SHIELD};

/// A hit leeches as if it dealt no more than this.
pub(crate) const DAMAGE_CAP: f64 = 40_000.0;
/// In seconds.
pub(crate) const BASE_DURATION: f64 = 1.0;
const SLOWEST: f64 = 0.01;

/// The lowest, highest and average amount.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Amount {
    pub least: f64,
    pub most: f64,
    pub average: f64,
}

/// One damage type of a normal or critical hit.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counted {
    pub damage: [f64; 2],
    pub share: [f64; 2],
    pub leechable: [f64; 2],
    pub percent: Each,
}

/// Where the best of several rolls ends up.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Roll {
    pub count: f64,
    pub place: f64,
    pub amount: f64,
}

impl Roll {
    fn best_of(count: f64, amount: Amount) -> Self {
        if amount.most <= 0.0 || count <= 0.0 {
            return Self { count, ..Self::default() };
        }
        if count <= 1.0 {
            return Self { count, place: 0.5, amount: (amount.least + amount.most) / 2.0 };
        }
        let place = count / (count + 1.0);
        Self { count, place, amount: amount.least + place * (amount.most - amount.least) }
    }
}

/// The strongest instance one can expect to have at a time.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Strongest {
    pub active: f64,
    /// The chance that it comes from a critical hit.
    pub from_crit: f64,
    pub normal: Roll,
    pub crit: Roll,
    pub amount: f64,
}

impl Strongest {
    fn new([normal, crit]: [Amount; 2], crit_chance: f64, instances: f64) -> Self {
        let crits = if crit.most > 0.0 { instances * crit_chance } else { 0.0 };
        let normals = if normal.most > 0.0 { instances * (1.0 - crit_chance) } else { 0.0 };
        let active = crits + normals;
        if instances <= 0.0 || active <= 0.0 {
            return Self::default();
        }
        let from_crit = 1.0 - (1.0 - crits / active).powf(active.max(1.0));
        let crit = Roll::best_of(crits, crit);
        let normal = Roll::best_of(if normal.most > 0.0 { active } else { 0.0 }, normal);
        Self { active, from_crit, normal, crit, amount: from_crit * crit.amount + (1.0 - from_crit) * normal.amount }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OfHand {
    /// Of a normal hit, then of a critical one.
    pub amounts: [Amount; 2],
    pub average: f64,
    pub instant_share: f64,
    pub duration: f64,
    pub instances: f64,
    pub strongest: Strongest,
    /// PoB's effective base leech.
    pub effective: f64,
    pub range: [f64; 2],
}

#[derive(Clone, Debug)]
pub(crate) struct Hand {
    pub crit_chance: f64,
    pub hits_per_second: f64,
    pub hardest_hit: f64,
    /// The damage types of a normal hit, then of a critical one.
    pub types: [[Counted; 5]; 2],
    pub resources: [OfHand; 3],
}

impl Hand {
    fn new(steps: &LeechSteps, hits_per_second: f64) -> Self {
        let mut types = [[Counted::default(); 5]; 2];
        let mut amounts = [[Amount::default(); 2]; 3];
        for pass in 0..2 {
            let total: f64 = steps.average[pass].iter().sum();
            for (i, counted) in types[pass].iter_mut().enumerate() {
                let mut percent = each(|resource| steps.resources[resource].percent[pass].map_or(0.0, |percent| percent[i]));
                if steps.ghost_reaver {
                    percent[SHIELD] += std::mem::take(&mut percent[LIFE]);
                }
                let damage = [steps.least[pass][i], steps.most[pass][i]];
                *counted = Counted { damage, percent, ..Counted::default() };
                if damage[1] <= 0.0 || total <= 0.0 {
                    continue;
                }
                let average = steps.average[pass][i];
                for (end, dealt) in damage.into_iter().enumerate() {
                    let whole_hit = total - average + dealt;
                    counted.share[end] = if whole_hit > 0.0 { dealt / whole_hit } else { 0.0 };
                    counted.leechable[end] = whole_hit.min(DAMAGE_CAP) * counted.share[end];
                }
                let leechable = total.min(DAMAGE_CAP) * average / total;
                for (percent, amounts) in percent.into_iter().zip(&mut amounts).filter(|(percent, _)| *percent > 0.0) {
                    let amount = &mut amounts[pass];
                    amount.least += counted.leechable[0] * percent / 100.0;
                    amount.most += counted.leechable[1] * percent / 100.0;
                    amount.average += leechable * percent / 100.0;
                }
            }
        }
        let crit_chance = steps.crit_chance;
        let resources = std::array::from_fn(|at| {
            let own = &steps.resources[at];
            let [normal, crit] = amounts[at];
            let from_mana = if at == SHIELD && steps.mana_recovers_shield { steps.resources[MANA].instant } else { 0.0 };
            let instant_share = (own.instant + from_mana).min(1.0);
            let all_instant = instant_share >= 1.0;
            let duration = if all_instant { 0.0 } else { BASE_DURATION / own.rate.max(SLOWEST) };
            let instances = match () {
                () if all_instant => 0.0,
                () if steps.shows_average => 1.0,
                () => duration * hits_per_second,
            };
            let average = crit_chance * crit.average + (1.0 - crit_chance) * normal.average;
            let strongest = Strongest::new([normal, crit], crit_chance, instances);
            let range = if crit_chance >= 1.0 || (normal.most <= 0.0 && crit.most > 0.0) {
                [crit.least, crit.most]
            } else if crit_chance <= 0.0 {
                [normal.least, normal.most]
            } else {
                [normal.least.min(crit.least), normal.most.max(crit.most)]
            };
            OfHand {
                amounts: [normal, crit],
                average,
                instant_share,
                duration,
                instances,
                strongest,
                effective: if all_instant { average } else { strongest.amount },
                range,
            }
        });
        let of_pass = |pass: usize| steps.most[pass].iter().sum::<f64>();
        let hardest_hit = if crit_chance > 0.0 { of_pass(0).max(of_pass(1)) } else { of_pass(0) };
        Self { crit_chance, hits_per_second, hardest_hit, types, resources }
    }

    pub(super) fn numbers(&self) -> Numbers {
        let mut all = Vec::new();
        give(&mut all, of_each!("LeechBaseEffective"), each(|at| self.resources[at].effective));
        give(&mut all, of_each!("LeechBaseMin"), each(|at| self.resources[at].range[0]));
        give(&mut all, of_each!("LeechBaseMax"), each(|at| self.resources[at].range[1]));
        all
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Weapons {
    One,
    /// Both weapons hit with each use.
    Both,
    Alternating,
    /// Alternating so slowly that no two instances meet.
    Apart,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Recovered {
    /// What the strongest instance of each weapon gives, and how many of them are active.
    pub hands: [f64; 2],
    pub hand_averages: [f64; 2],
    pub active: [f64; 2],
    pub strongest: f64,
    pub average: f64,
    pub instant_share: f64,
    pub duration: f64,
    pub instances: f64,
    pub amount_scale: f64,
    pub rate_scale: f64,
    pub recovery: f64,
    pub over_time_whole: f64,
    pub over_time: f64,
    pub instant: f64,
    pub total: f64,
    pub over_time_rate: f64,
    pub instant_rate: f64,
    pub rate: f64,
    pub per_hit: f64,
    pub on_hit: f64,
    pub on_hit_rate: f64,
    pub on_kill: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Leech {
    pub shows_average: bool,
    pub hits_per_second: f64,
    /// In percent.
    pub enemy_resistance: f64,
    pub main: Hand,
    pub off: Option<Hand>,
    pub weapons: [Weapons; 3],
    pub resources: [Recovered; 3],
}

impl Leech {
    pub fn new(hands: Hands, pools: Pools, enemy_resistance: f64) -> Self {
        let steps = hands.main;
        let shows_average = steps.shows_average;
        let share = if hands.off.is_some() { 0.5 } else { 1.0 };
        let main = Hand::new(steps, steps.hits_per_second * share);
        let off = hands.off.map(|off| Hand::new(off, off.hits_per_second * share));
        let hits_per_second = hands.off.map_or(steps.hits_per_second, |off| (steps.hits_per_second + off.hits_per_second) / 2.0);
        let gets_through = (1.0 - enemy_resistance / 100.0).max(0.0);
        let mut weapons = [Weapons::One; 3];
        let mut resources: [Recovered; 3] = std::array::from_fn(|at| {
            let own = &main.resources[at];
            let with_off = |value: fn(&redux_mods::ResourceLeech) -> f64| {
                let own = value(&steps.resources[at]);
                hands.off.map_or(own, |off| (own + value(&off.resources[at])) / 2.0)
            };
            let on_hit = with_off(|resource| resource.on_hit);
            let mut found = Recovered {
                amount_scale: steps.resources[at].amount,
                rate_scale: steps.resources[at].rate,
                recovery: pools.recovery[at],
                on_hit,
                on_hit_rate: hands.off.map_or(on_hit * steps.hits_per_second, |off| {
                    let rate = |steps: &LeechSteps| steps.resources[at].on_hit * steps.hits_per_second;
                    (rate(steps) + rate(off)) / 2.0
                }),
                on_kill: with_off(|resource| resource.on_kill),
                hands: [own.strongest.amount, 0.0],
                hand_averages: [own.average, 0.0],
                active: [own.strongest.active, 0.0],
                strongest: own.strongest.amount,
                average: own.average,
                instant_share: own.instant_share,
                duration: own.duration,
                instances: own.strongest.active,
                ..Recovered::default()
            };
            if let Some(off) = &off {
                weapons[at] = found.add_hand(&main, off, at, hands.both_hit, shows_average);
            }
            found.recover(gets_through, hits_per_second, shows_average);
            found
        });
        if steps.only_instant_life {
            let life = &mut resources[LIFE];
            (life.instances, life.over_time_rate, life.total, life.rate, life.per_hit) = (0.0, 0.0, life.instant, life.instant_rate, life.instant);
        }
        if steps.immortal_ambition {
            let life = resources[LIFE];
            let shield = &mut resources[SHIELD];
            shield.rate += life.rate;
            shield.total += life.total;
            shield.per_hit += life.per_hit;
            let life = &mut resources[LIFE];
            (life.rate, life.total, life.per_hit) = (0.0, 0.0, 0.0);
        }
        Self { shows_average, hits_per_second, enemy_resistance, main, off, weapons, resources }
    }

    pub(super) fn numbers(&self) -> Numbers {
        let mut all = Vec::new();
        let of = |value: fn(&Recovered) -> f64| each(|at| value(&self.resources[at]));
        if self.off.is_none() {
            all.extend(self.main.numbers());
        }
        give(&mut all, of_each!("LeechInstantProportion"), of(|own| own.instant_share));
        give(&mut all, of_each!("LeechAmountAvg"), of(|own| own.average));
        give(&mut all, of_each!("LeechDuration"), of(|own| own.duration));
        give(&mut all, of_each!("LeechInstances"), of(|own| own.instances));
        give(&mut all, of_each!("LeechAmountInstant"), of(|own| own.instant));
        give(&mut all, of_each!("LeechRateInstant"), of(|own| own.instant_rate));
        give(&mut all, of_each!("LeechRateOverTime"), of(|own| own.over_time_rate));
        give(&mut all, of_each!("LeechAmountTotal"), of(|own| own.total));
        give(&mut all, of_each!("LeechRateTotal"), of(|own| own.rate));
        give(&mut all, of_each!("LeechAmountPerHit"), of(|own| own.per_hit));
        give(&mut all, of_each!("OnHit"), of(|own| own.on_hit));
        give(&mut all, of_each!("OnHitRate"), of(|own| own.on_hit_rate));
        give(&mut all, of_each!("OnKill"), of(|own| own.on_kill));
        if self.shows_average {
            give(&mut all, of_each!("LeechGainPerHit"), of(|own| own.per_hit + own.on_hit));
        } else {
            give(&mut all, of_each!("LeechGainRate"), of(|own| own.rate + own.on_hit_rate));
        }
        all
    }
}

impl Recovered {
    fn add_hand(&mut self, main: &Hand, off: &Hand, at: usize, both_hit: bool, shows_average: bool) -> Weapons {
        let [own, other] = [&main.resources[at], &off.resources[at]];
        self.instant_share = (own.instant_share + other.instant_share) / 2.0;
        self.average = (own.average + other.average) / 2.0;
        if self.instant_share < 1.0 && self.duration <= 0.0 {
            self.duration = other.duration;
        }
        self.hands[1] = other.strongest.amount;
        self.hand_averages[1] = other.average;
        self.active[1] = other.strongest.active;
        let strongest = self.hands[0].max(self.hands[1]);
        if both_hit {
            let pooled = if self.hands[0] > 0.0 && self.hands[1] > 0.0 {
                let amounts = [0, 1].map(|pass| {
                    let [own, other] = [own.amounts[pass], other.amounts[pass]];
                    Amount { least: (own.least + other.least) / 2.0, most: (own.most + other.most) / 2.0, average: 0.0 }
                });
                let instances = self.active[0].max(1.0) + self.active[1].max(1.0);
                Strongest::new(amounts, (main.crit_chance + off.crit_chance) / 2.0, instances).amount
            } else {
                0.0
            };
            self.strongest = strongest.max(pooled);
            self.instances = self.active[0].max(self.active[1]);
            if shows_average {
                self.average = own.average + other.average;
            }
            return Weapons::Both;
        }
        if shows_average {
            self.active = self.active.map(|active| active / 2.0);
        }
        self.instances = self.active[0] + self.active[1];
        if self.instances > 0.0 && (self.instances < 1.0 || shows_average) {
            self.strongest = (self.hands[0] * self.active[0] + self.hands[1] * self.active[1]) / self.instances;
            return Weapons::Apart;
        }
        self.strongest = strongest;
        Weapons::Alternating
    }

    fn recover(&mut self, gets_through: f64, hits_per_second: f64, shows_average: bool) {
        let average = self.average * self.amount_scale * gets_through;
        let later = 1.0 - self.instant_share;
        let uptime = self.instances.min(1.0);
        self.instant = average * self.instant_share;
        self.instant_rate = if shows_average { 0.0 } else { self.instant * hits_per_second };
        self.over_time_whole = self.strongest * self.amount_scale * gets_through;
        self.over_time = self.over_time_whole * later;
        self.over_time_rate = if self.duration > 0.0 { self.over_time / self.duration * self.recovery * uptime } else { 0.0 };
        self.total = self.over_time + self.instant;
        self.rate = self.instant_rate + self.over_time_rate;
        self.per_hit = self.instant + if shows_average { self.over_time * uptime } else { average * later } * self.recovery;
    }
}
