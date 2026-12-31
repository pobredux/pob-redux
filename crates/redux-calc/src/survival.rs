use redux_core::Game;
use redux_mods::{Ally, Drain, DrainSteps, Drained, MaxHitSteps, PoolLevels, ALLIES};

pub const DAMAGE_TYPES: usize = 5;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IncomingHits {
    pub melee: f64,
    pub projectile: f64,
    pub spell: f64,
    pub spell_projectile: f64,
    pub untyped: f64,
    pub over_time: bool,
}

impl Default for IncomingHits {
    fn default() -> Self {
        Self { melee: 0.25, projectile: 0.25, spell: 0.25, spell_projectile: 0.25, untyped: 0.0, over_time: false }
    }
}

impl IncomingHits {
    pub fn from_option(kind: &str) -> Self {
        let only = Self { melee: 0.0, projectile: 0.0, spell: 0.0, spell_projectile: 0.0, untyped: 0.0, over_time: false };
        match kind {
            "Melee" => Self { melee: 1.0, ..only },
            "Projectile" => Self { projectile: 1.0, ..only },
            "Spell" => Self { spell: 1.0, ..only },
            "SpellProjectile" => Self { spell_projectile: 1.0, ..only },
            "Untyped" => Self { untyped: 1.0, ..only },
            "DamageOverTime" => Self { untyped: 1.0, over_time: true, ..only },
            _ => Self::default(),
        }
    }

    pub fn attacks(self) -> f64 {
        self.melee + self.projectile
    }

    pub fn spells(self) -> f64 {
        self.spell + self.spell_projectile
    }

    pub fn projectiles(self) -> f64 {
        self.projectile + self.spell_projectile
    }

    pub fn blend(self, [melee, projectile, spell, spell_projectile, untyped]: [f64; 5]) -> f64 {
        self.melee * melee
            + self.projectile * projectile
            + self.spell * spell
            + self.spell_projectile * spell_projectile
            + self.untyped * untyped
    }
}

pub const PHYSICAL: usize = 0;
pub const LIGHTNING: usize = 1;
pub const COLD: usize = 2;
pub const FIRE: usize = 3;
pub const CHAOS: usize = 4;

const SPEED_UP: f64 = 8.0;
const ROUNDING_RESIDUE: f64 = 1e-9;
const LIMITED_SPEED_UP: f64 = 4.0;
const MAX_DAMAGE: f64 = 100_000_000.0;
const MAX_ITERATIONS: u32 = 50;
const MAX_UNBATCHED_ITERATIONS: u32 = 1000;
const SMOOTHING_PASSES: usize = 8;

type PerType = [f64; DAMAGE_TYPES];

#[derive(Clone, Copy, Debug, Default)]
pub struct IncomingType {
    pub enemy_damage: f64,
    pub enemy_mult: f64,
    pub taken_as: PerType,
    pub resist_mult: f64,
    pub own_resist_mult: f64,
    pub reduction: f64,
    pub reduction_max: f64,
    pub overwhelm: f64,
    pub armour: f64,
    pub flat: f64,
    pub taken_mult: f64,
    pub mana_share: f64,
    pub es_bypass: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AllyPool {
    pub life: f64,
    pub share: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GainWhenHit {
    pub life: f64,
    pub mana: f64,
    pub energy_shield: f64,
    pub missing_life: f64,
    pub missing_mana: f64,
}

impl GainWhenHit {
    fn any(&self) -> bool {
        [self.life, self.mana, self.energy_shield, self.missing_life, self.missing_mana]
            .iter()
            .any(|v| *v != 0.0)
    }
}

#[derive(Clone, Debug)]
pub struct Survival {
    pub game: Game,
    pub armour_ratio: f64,
    pub types: [IncomingType; DAMAGE_TYPES],
    pub life: f64,
    pub life_unreserved: f64,
    pub life_recoverable: f64,
    pub loss_prevented_pct: f64,
    pub loss_prevented_below_half_pct: f64,
    pub mana: f64,
    pub energy_shield: f64,
    pub ward: f64,
    pub ward_bypass: f64,
    pub ward_keep_chance: f64,
    pub ward_ignored_below: f64,
    pub es_protects_mana: bool,
    pub eternal_life: bool,
    pub mana_before_life: bool,
    pub chaos_doubles_es: bool,
    pub shared_aegis: f64,
    pub typed_aegis: PerType,
    pub elemental_aegis: f64,
    pub guard: f64,
    pub guard_rate: f64,
    pub recoups: bool,
    pub allies: [AllyPool; ALLIES.len()],
}

#[derive(Clone, Copy, Debug)]
struct Pools {
    life: f64,
    mana: f64,
    energy_shield: f64,
    ward: f64,
    ward_active: f64,
    shared_aegis: f64,
    typed_aegis: PerType,
    elemental_aegis: f64,
    guard: f64,
    allies: [f64; ALLIES.len()],
    overkill: f64,
    remaining: f64,
}

struct Batch {
    cycles: f64,
    iterations: u32,
    ran: bool,
    speed_up: f64,
}

impl Batch {
    fn new(limited: bool) -> Self {
        Self { cycles: 1.0, iterations: 0, ran: false, speed_up: if limited { LIMITED_SPEED_UP } else { SPEED_UP } }
    }
}

trait Tally {
    fn lost(&mut self, _kind: usize, _from: Drained, _amount: f64) {}
    fn lost_ally(&mut self, _kind: usize, _ally: usize, _amount: f64) {}
    fn taken(&mut self, _kind: usize, _amount: f64) {}
    fn hit_ends(&mut self, _game: Game) {}
}

struct NoTally;

impl Tally for NoTally {}

impl Tally for Drain {
    fn lost(&mut self, kind: usize, from: Drained, amount: f64) {
        self.lost[kind][from as usize] += amount;
    }

    fn lost_ally(&mut self, kind: usize, ally: usize, amount: f64) {
        self.lost_allies[kind][ally] += amount;
    }
}

/// What the hits up to death add up to, without what allies took.
#[derive(Clone, Copy, Debug, Default)]
pub struct TakenDamage {
    pub recoupable: PerType,
    pub life_loss_prevented: f64,
    pub life_loss_prevented_below_half: f64,
}

impl Tally for TakenDamage {
    fn lost(&mut self, _kind: usize, from: Drained, amount: f64) {
        match from {
            Drained::LossPrevented => self.life_loss_prevented += amount,
            Drained::LossPreventedBelowHalf => self.life_loss_prevented_below_half += amount,
            _ => {}
        }
    }

    fn taken(&mut self, kind: usize, amount: f64) {
        self.recoupable[kind] += amount;
    }

    fn hit_ends(&mut self, game: Game) {
        if game == Game::Poe1 {
            self.life_loss_prevented = self.life_loss_prevented.ceil();
            self.life_loss_prevented_below_half = self.life_loss_prevented_below_half.ceil();
        }
    }
}

/// PoB leaves out a pool that lost less than one point.
fn noted(used: f64, lost: f64) -> f64 {
    if used >= 1.0 { lost } else { 0.0 }
}

fn is_elemental(kind: usize) -> bool {
    matches!(kind, LIGHTNING | COLD | FIRE)
}

impl Survival {
    fn floor(&self, value: f64) -> f64 {
        if self.game == Game::Poe1 { value.floor() } else { value }
    }

    fn life_hit_pool(&self, life: f64) -> f64 {
        let half = self.life * 0.5;
        let above = (life - half).max(0.0);
        let kept = 1.0 - self.loss_prevented_pct / 100.0;
        above / kept + life.min(half) / (1.0 - self.loss_prevented_below_half_pct / 100.0) / kept
    }

    fn prevents_loss(&self) -> bool {
        self.loss_prevented_pct > 0.0 || self.loss_prevented_below_half_pct > 0.0
    }

    fn fresh(&self) -> Pools {
        Pools {
            life: self.life_recoverable,
            mana: self.mana.max(0.0),
            energy_shield: self.energy_shield.max(0.0),
            ward: self.ward.max(0.0),
            ward_active: if self.ward > 0.0 { 1.0 } else { 0.0 },
            shared_aegis: self.shared_aegis,
            typed_aegis: self.typed_aegis,
            elemental_aegis: self.elemental_aegis,
            guard: self.guard,
            allies: self.allies.map(|ally| ally.life),
            overkill: 0.0,
            remaining: 0.0,
        }
    }

    fn armour_reduction(&self, armour: f64, hit: f64) -> f64 {
        if armour <= 0.0 {
            0.0
        } else {
            armour / (armour + hit * self.armour_ratio)
        }
    }

    fn total_reduction(&self, kind: &IncomingType, raw: f64, rounded: bool) -> f64 {
        let hit = if self.game == Game::Poe1 { raw * kind.own_resist_mult } else { raw };
        let armour = self.armour_reduction(kind.armour, hit);
        let armour = if rounded { (armour * 100.0).round() / 100.0 } else { armour };
        ((armour.min(kind.reduction_max) + kind.reduction).min(kind.reduction_max) - kind.overwhelm).max(0.0)
    }

    pub fn configured_raw(&self) -> PerType {
        let mut raw = [0.0; DAMAGE_TYPES];
        for source in &self.types {
            for (total, share) in raw.iter_mut().zip(source.taken_as) {
                *total += source.enemy_damage * source.enemy_mult * share;
            }
        }
        raw
    }

    pub fn configured_reduction(&self, kind: usize) -> f64 {
        self.total_reduction(&self.types[kind], self.configured_raw()[kind], true)
    }

    /// What armour alone takes off the configured hit, as PoB rounds it.
    pub fn configured_armour_reduction(&self, kind: usize) -> f64 {
        let (own, raw) = (&self.types[kind], self.configured_raw()[kind]);
        let hit = if self.game == Game::Poe1 { raw * own.own_resist_mult } else { raw };
        ((self.armour_reduction(own.armour, hit) * 100.0).round() / 100.0).min(own.reduction_max)
    }

    pub fn configured_hit(&self) -> PerType {
        let raw = self.configured_raw();
        std::array::from_fn(|i| {
            let kind = &self.types[i];
            let mitigated = raw[i] * (kind.resist_mult * (1.0 - self.total_reduction(kind, raw[i], true)));
            (mitigated + kind.flat).max(0.0) * kind.taken_mult
        })
    }

    fn drain_guards<T: Tally>(&self, pools: &mut Pools, kind: usize, mut damage: f64, tally: &mut T) -> f64 {
        for (at, (left, ally)) in pools.allies.iter_mut().zip(&self.allies).enumerate().filter(|(_, (left, _))| **left > 0.0) {
            let used = (damage * ally.share).min(*left);
            tally.lost_ally(kind, at, noted(used, used));
            *left = self.floor(*left - used);
            damage -= used;
        }
        tally.taken(kind, damage);
        let used = damage.min(pools.typed_aegis[kind]);
        pools.typed_aegis[kind] -= used;
        tally.lost(kind, Drained::TypedAegis, noted(used, used));
        damage -= used;
        if is_elemental(kind) {
            let used = damage.min(pools.elemental_aegis);
            pools.elemental_aegis -= used;
            tally.lost(kind, Drained::ElementalAegis, noted(used, used));
            damage -= used;
        }
        let used = damage.min(pools.shared_aegis);
        pools.shared_aegis -= used;
        tally.lost(kind, Drained::SharedAegis, noted(used, used));
        damage -= used;
        if pools.guard > 0.0 {
            let used = (damage * self.guard_rate).min(pools.guard);
            pools.guard = self.floor(pools.guard - used);
            tally.lost(kind, Drained::Guard, noted(used, used));
            damage -= used;
        }
        damage
    }

    fn prevent_loss<T: Tally>(&self, pools: &mut Pools, kind: usize, mut damage: f64, tally: &mut T) -> f64 {
        if !self.prevents_loss() {
            return damage;
        }
        let prevented = self.loss_prevented_pct / 100.0;
        let below_prevented = self.loss_prevented_below_half_pct / 100.0;
        let kept = 1.0 - prevented;
        let below_kept = 1.0 - below_prevented;
        let half = self.life * 0.5;
        let above_pool = (pools.life - half).max(0.0) / kept;
        let capacity = above_pool + pools.life.min(half).max(0.0) / below_kept / kept;
        if capacity < damage {
            pools.overkill += damage - capacity;
            damage = capacity;
        }
        // Survival depends on the last bit of leftover life, so the rounding order has to match PoB's.
        if self.loss_prevented_below_half_pct <= 0.0 {
            tally.lost(kind, Drained::LossPrevented, damage * self.loss_prevented_pct / 100.0);
            return damage - damage * self.loss_prevented_pct / 100.0;
        }
        let split = damage.min(above_pool);
        pools.life -= split * kept;
        damage -= split;
        tally.lost(kind, Drained::Life, split * kept);
        tally.lost(kind, Drained::LossPrevented, split * prevented);
        if pools.life <= half {
            tally.lost(kind, Drained::LossPrevented, damage * prevented);
            damage -= damage * prevented;
            tally.lost(kind, Drained::LossPreventedBelowHalf, damage * below_prevented);
            damage -= damage * below_prevented;
        }
        damage
    }

    fn reduce_poe1<T: Tally>(&self, mut pools: Pools, damage: &PerType, tally: &mut T) -> Pools {
        let ward_before = pools.ward;
        let total: f64 = damage.iter().sum();
        let hit_pool = self.life_hit_pool(pools.life);
        let mut mana_left = [f64::INFINITY; DAMAGE_TYPES];
        let mut es_left = [f64::INFINITY; DAMAGE_TYPES];
        for i in (0..DAMAGE_TYPES).filter(|&i| damage[i] > 0.0) {
            let (share, bypass) = (self.types[i].mana_share, self.types[i].es_bypass);
            let max_mana = if share < 1.0 { hit_pool / (1.0 - share) - hit_pool } else { f64::INFINITY };
            let mana = max_mana.min(pools.mana);
            let with_mana = hit_pool + mana;
            if self.es_protects_mana && bypass < 1.0 {
                es_left[i] = (max_mana * (1.0 - bypass))
                    .min(pools.energy_shield)
                    .min(with_mana / (1.0 - (1.0 - bypass) * share) - with_mana)
                    .floor();
                mana_left[i] = (max_mana - es_left[i]).min(mana).floor();
            } else {
                es_left[i] = if bypass > 0.0 {
                    (with_mana / bypass - with_mana).min(pools.energy_shield)
                } else {
                    pools.energy_shield
                }
                .floor();
                mana_left[i] = mana.floor();
            }
        }
        for i in (0..DAMAGE_TYPES).filter(|&i| damage[i] > 0.0) {
            let (share, bypass) = (self.types[i].mana_share, self.types[i].es_bypass);
            let mut left = self.drain_guards(&mut pools, i, damage[i].ceil(), tally);
            if pools.ward > 0.0 && total >= ward_before * self.ward_ignored_below {
                let used = (left * (1.0 - self.ward_bypass)).min(pools.ward);
                pools.ward -= used;
                left -= used * pools.ward_active;
                tally.lost(i, Drained::Ward, noted(used * pools.ward_active, used * pools.ward_active));
            }
            if pools.energy_shield > 0.0 && !self.es_protects_mana && bypass < 1.0 {
                let used = (left * (1.0 - bypass)).min(es_left[i]);
                es_left.iter_mut().for_each(|pool| *pool = (*pool - used).max(0.0));
                pools.energy_shield -= used;
                left -= used;
                tally.lost(i, Drained::EnergyShield, noted(used, used));
            }
            if share > 0.0 {
                let mut to_mana = (left * share).ceil();
                if self.es_protects_mana && pools.energy_shield > 0.0 && bypass < 1.0 {
                    let used = (to_mana * (1.0 - bypass)).min(es_left[i]).ceil();
                    es_left.iter_mut().for_each(|pool| *pool = (*pool - used).max(0.0).floor());
                    pools.energy_shield -= used;
                    left -= used;
                    to_mana -= used;
                    tally.lost(i, Drained::EnergyShield, noted(used, used));
                }
                let used = to_mana.min(mana_left[i]).ceil();
                mana_left.iter_mut().for_each(|pool| *pool = (*pool - used).max(0.0).floor());
                pools.mana -= used;
                left -= used;
                tally.lost(i, Drained::Mana, noted(used, used));
            }
            left = self.prevent_loss(&mut pools, i, left, tally);
            let used = left.min(pools.life.max(0.0));
            pools.life -= used;
            pools.overkill += left - used;
            tally.lost(i, Drained::Life, used);
            tally.lost(i, Drained::Overkill, noted(left - used, left - used));
        }
        let lowest = |values: &PerType| {
            let low = values.iter().copied().fold(f64::INFINITY, f64::min);
            if low.is_finite() { low } else { 0.0 }
        };
        let life_pool = if pools.life >= 1.0 { self.life_hit_pool(pools.life) } else { 0.0 };
        pools.remaining = life_pool + lowest(&mana_left) + lowest(&es_left);
        if pools.ward < ward_before {
            pools.ward = if self.ward_keep_chance > 0.0 { ward_before } else { 0.0 };
            pools.ward_active *= self.ward_keep_chance;
        }
        pools.life = pools.life.floor();
        pools.mana = pools.mana.floor();
        pools.energy_shield = pools.energy_shield.floor();
        pools.overkill = pools.overkill.ceil();
        pools
    }

    fn reduce_poe2<T: Tally>(&self, mut pools: Pools, damage: &PerType, tally: &mut T) -> Pools {
        let mana_first = self.mana_before_life && pools.mana > pools.life;
        let mut left = [0.0; DAMAGE_TYPES];
        for i in (0..DAMAGE_TYPES).filter(|&i| damage[i] > 0.0) {
            left[i] = self.drain_guards(&mut pools, i, damage[i], tally);
        }
        let mut mana_left = f64::INFINITY;
        let mut es_left = f64::INFINITY;
        for i in (0..DAMAGE_TYPES).rev().filter(|&i| left[i] > 0.0) {
            let mut damage = left[i];
            let bypass = self.types[i].es_bypass;
            let share = if mana_first { 1.0 } else { self.types[i].mana_share };
            let es_cost = if i == CHAOS && self.chaos_doubles_es { 2.0 } else { 1.0 };
            let hit_pool = self.life_hit_pool(pools.life);
            let mana_pool = if share < 1.0 {
                (hit_pool / (1.0 - share) - hit_pool).min(pools.mana)
            } else {
                pools.mana
            };
            if pools.energy_shield > 0.0 && self.eternal_life {
                let used = damage.min(pools.energy_shield / (1.0 - bypass) / es_cost);
                pools.energy_shield -= used * (1.0 - bypass) * es_cost;
                es_left = es_left.min(pools.energy_shield);
                damage -= used;
                tally.lost(i, Drained::EnergyShield, noted(used, used * (1.0 - bypass) * es_cost));
                tally.lost(i, Drained::EternalLife, noted(used, used * bypass));
            } else if pools.energy_shield > 0.0 && bypass < 1.0 {
                let behind = mana_pool + hit_pool;
                let pool = if bypass > 0.0 {
                    (behind / bypass * es_cost - behind).min(pools.energy_shield)
                } else {
                    pools.energy_shield
                };
                let used = (damage * (1.0 - bypass)).min(pool / es_cost);
                es_left = es_left.min(pool - used * es_cost);
                pools.energy_shield -= used * es_cost;
                damage -= used;
                tally.lost(i, Drained::EnergyShield, noted(used, used * es_cost));
            }
            if share > 0.0 && pools.mana > 0.0 {
                let used = (damage * share).min(mana_pool);
                mana_left = mana_left.min(mana_pool - used);
                pools.mana -= used;
                damage -= used;
                tally.lost(i, Drained::Mana, noted(used, used));
            } else {
                mana_left = 0.0;
            }
            let overkill = pools.overkill;
            damage = self.prevent_loss(&mut pools, i, damage, tally);
            let excess = pools.overkill - overkill;
            if self.ward_bypass <= 0.0 && pools.life > 0.0 && pools.ward > 0.0 && excess > 0.0 {
                let to_ward = (damage - (pools.life - 1.0)).max(0.0) + excess;
                damage = pools.life - 1.0 + to_ward;
                pools.overkill = overkill;
            }
            if pools.life > 0.0 {
                let used = damage.min(pools.life - 1.0);
                pools.life -= used;
                damage -= used;
                tally.lost(i, Drained::Life, used.max(0.0));
                if self.ward_bypass <= 0.0 {
                    let used = damage.min(pools.ward);
                    pools.ward -= used;
                    damage -= used;
                    tally.lost(i, Drained::Ward, noted(used, used));
                }
                if damage > 0.0 {
                    let used = damage.min(pools.life);
                    pools.life -= used;
                    damage -= used;
                    tally.lost(i, Drained::Life, used.max(0.0));
                }
            }
            pools.overkill += damage;
            tally.lost(i, Drained::Overkill, noted(pools.overkill - overkill, pools.overkill - overkill));
        }
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        let ward = if self.ward_bypass <= 0.0 { pools.ward } else { 0.0 };
        pools.remaining = self.life_hit_pool(pools.life) + finite(mana_left) + finite(es_left) + ward;
        pools
    }

    fn levels(pools: &Pools) -> PoolLevels {
        PoolLevels {
            allies: pools.allies,
            typed_aegis: pools.typed_aegis,
            elemental_aegis: pools.elemental_aegis,
            shared_aegis: pools.shared_aegis,
            guard: pools.guard,
            ward: pools.ward,
            energy_shield: pools.energy_shield,
            mana: pools.mana,
            life: pools.life,
        }
    }

    fn drain(&self, taken: PerType) -> Drain {
        let mut drain = Drain { taken, ..Drain::default() };
        let after = self.reduce_with(self.fresh(), &taken, &mut drain);
        Drain { left: Self::levels(&after), overkill: after.overkill, ..drain }
    }

    /// How the configured hit and the largest survivable hits (in PoB's rounding) empty the pools.
    pub fn drain_steps(&self, max_hits: PerType) -> DrainSteps {
        let pools: PerType = std::array::from_fn(|i| self.total_hit_pool(i));
        let max_hits = std::array::from_fn(|source| {
            let (hit, kind) = (max_hits[source], &self.types[source]);
            hit.is_finite().then(|| MaxHitSteps {
                hit,
                enemy_multiplier: kind.enemy_mult,
                taken_as: kind.taken_as,
                pools,
                approximate: kind.taken_as.iter().any(|&share| share > 0.0 && share != 1.0),
                drain: self.drain(self.taken_from(source, hit * kind.enemy_mult)),
            })
        });
        let mut full = Self::levels(&self.fresh());
        for (life, ally) in full.allies.iter_mut().zip(&self.allies).filter(|(_, ally)| self.game == Game::Poe1 && ally.share <= 0.0) {
            *life = ally.share;
        }
        DrainSteps { full, enemy_hit: self.drain(self.configured_hit()), max_hits }
    }

    fn reduce_with<T: Tally>(&self, mut pools: Pools, damage: &PerType, tally: &mut T) -> Pools {
        pools.overkill = 0.0;
        let mut after = match self.game {
            Game::Poe1 => self.reduce_poe1(pools, damage, tally),
            Game::Poe2 => self.reduce_poe2(pools, damage, tally),
        };
        if after.life.abs() < ROUNDING_RESIDUE {
            after.life = 0.0;
        }
        after
    }

    fn total_left(pools: &Pools) -> f64 {
        pools.life + pools.mana + pools.energy_shield + pools.ward + pools.shared_aegis + pools.typed_aegis.iter().sum::<f64>() + pools.elemental_aegis + pools.guard
    }

    pub fn hits_to_die(&self, damage: &PerType, gain: Option<GainWhenHit>) -> f64 {
        let gain = gain.filter(GainWhenHit::any);
        self.count_hits(damage, gain, &mut Batch::new(self.limits_batches(gain)), &mut NoTally)
    }

    fn limits_batches(&self, gain: Option<GainWhenHit>) -> bool {
        self.prevents_loss() || self.recoups || self.mana_before_life || gain.is_some()
    }

    pub fn taken_until_dead(&self, damage: &PerType, gain: Option<GainWhenHit>) -> TakenDamage {
        let gain = gain.filter(GainWhenHit::any);
        let mut taken = TakenDamage::default();
        self.count_hits(damage, gain, &mut Batch::new(self.limits_batches(gain)), &mut taken);
        taken
    }

    /// PoB counts these hits before it looks at recoup, so only prevented life loss slows the batches.
    pub fn damaging_hits_to_die(&self, damage: &PerType) -> f64 {
        self.count_hits(damage, None, &mut Batch::new(self.prevents_loss()), &mut NoTally)
    }

    fn recover(&self, pools: &mut Pools, gain: &GainWhenHit, hits: f64, cap: f64) {
        pools.life = (pools.life + gain.life * hits).min(cap * self.life_recoverable);
        pools.mana = (pools.mana + gain.mana * hits).min(cap * self.mana.max(0.0));
        pools.energy_shield = (pools.energy_shield + gain.energy_shield * hits).min(cap * self.energy_shield);
    }

    fn recover_missing(&self, pools: &mut Pools, gain: &GainWhenHit, hits: f64, cap: f64) {
        if gain.missing_life != 0.0 {
            let gained = gain.missing_life * (self.life_unreserved - pools.life) * hits;
            pools.life = (pools.life + gained).min(cap * self.life_recoverable);
        }
        if gain.missing_mana != 0.0 {
            let gained = gain.missing_mana * (self.mana.max(0.0) - pools.mana) * hits;
            pools.mana = (pools.mana + gained).min(cap * self.mana.max(0.0));
        }
    }

    fn count_hits<T: Tally>(&self, damage: &PerType, gain: Option<GainWhenHit>, batch: &mut Batch, tally: &mut T) -> f64 {
        let per_hit: f64 = damage.iter().sum();
        if per_hit <= 0.0 {
            return f64::INFINITY;
        }
        let poe1 = self.game == Game::Poe1;
        if poe1 && self.ward_keep_chance >= 1.0 && self.ward > 0.0 && per_hit < self.ward {
            return f64::INFINITY;
        }
        let mut pools = self.fresh();
        if batch.cycles > 1.0 && (!poe1 || self.ward_keep_chance < 1.0) {
            pools.ward = 0.0;
            pools.ward_active = 0.0;
        }
        let unbatched = !poe1 && gain.is_some_and(|g| g.missing_life > 0.0);
        let max_iterations = if unbatched { MAX_UNBATCHED_ITERATIONS } else { MAX_ITERATIONS };
        let mut previous = Self::total_left(&pools);
        let mut multiplier = 1.0;
        let mut hits = 0.0;
        while pools.life > 0.0 && batch.iterations < max_iterations {
            batch.iterations += 1;
            if let Some(gain) = &gain {
                let grouped = multiplier * batch.cycles;
                if grouped > 1.0 {
                    if poe1 {
                        self.recover_missing(&mut pools, gain, grouped - 1.0, grouped);
                    }
                    self.recover(&mut pools, gain, grouped - 1.0, grouped);
                }
                self.recover_missing(&mut pools, gain, 1.0, 1.0);
            }
            pools = self.reduce_with(pools, &damage.map(|d| d * multiplier), tally);
            tally.hit_ends(self.game);
            if pools.life > 0.0 && per_hit >= MAX_DAMAGE {
                return f64::INFINITY;
            }
            if let Some(gain) = gain.as_ref().filter(|_| pools.life > 0.0) {
                self.recover(&mut pools, gain, 1.0, 1.0);
            }
            if unbatched && pools.life > 0.0 {
                let left = Self::total_left(&pools);
                if previous - left < 0.001 {
                    return f64::INFINITY;
                }
                previous = left;
            }
            multiplier = 1.0;
            let ward_active = poe1 && self.ward_keep_chance < 1.0 && pools.ward_active > 0.01;
            if !unbatched && !batch.ran && !ward_active && pools.life > 0.0 && batch.iterations < max_iterations {
                let repeated = gain.map(|g| GainWhenHit { missing_life: 0.0, missing_mana: 0.0, ..g });
                let mut inner = Batch {
                    cycles: batch.cycles * batch.speed_up,
                    iterations: batch.iterations,
                    ran: false,
                    speed_up: batch.speed_up,
                };
                let grouped = self.count_hits(&damage.map(|d| d * batch.speed_up), repeated, &mut inner, &mut NoTally);
                multiplier = ((grouped - 1.0) * batch.speed_up - 1.0).max(1.0);
                if multiplier.is_infinite() {
                    return f64::INFINITY;
                }
                batch.iterations = inner.iterations;
                batch.ran = true;
            }
            hits += multiplier;
        }
        if pools.life == 0.0 && batch.cycles == 1.0 {
            hits -= pools.overkill / per_hit;
        }
        if pools.life >= 0.0 && per_hit * hits >= MAX_DAMAGE {
            return f64::INFINITY;
        }
        hits.max(0.0)
    }

    fn total_hit_pool(&self, i: usize) -> f64 {
        let kind = &self.types[i];
        let hit_pool = self.life_hit_pool(self.life_recoverable);
        let (share, bypass) = (kind.mana_share, kind.es_bypass);
        let mana = self.mana.max(0.0);
        let es_cost = if i == CHAOS && self.chaos_doubles_es { 2.0 } else { 1.0 };
        let max_mana = if share < 1.0 { hit_pool / (1.0 - share) - hit_pool } else { f64::INFINITY };
        let mut pool = hit_pool;
        if share > 0.0 {
            let usable = self.floor(mana.min(max_mana));
            let es = if self.es_protects_mana && bypass < 1.0 {
                (max_mana * (1.0 - bypass))
                    .min(self.energy_shield)
                    .min((hit_pool + usable) / (1.0 - (1.0 - bypass) * share) - (hit_pool + usable))
                    .floor()
            } else {
                0.0
            };
            pool += self.floor(usable.min(max_mana - es)) + es;
        }
        if self.mana_before_life && mana > self.life_recoverable {
            pool = pool.max(hit_pool + mana);
        }
        if self.eternal_life {
            pool += self.energy_shield / (1.0 - bypass) / es_cost;
        } else if !self.es_protects_mana && bypass < 1.0 {
            if bypass > 0.0 {
                let protected = self.energy_shield / (1.0 - bypass) * bypass / es_cost;
                pool = (pool - protected).max(0.0) + pool.min(protected) / bypass;
            } else {
                pool += self.energy_shield / es_cost;
            }
        }
        if self.ward_bypass <= 0.0 {
            pool += self.ward;
        } else if self.game == Game::Poe1 {
            let protected = self.ward / (1.0 - self.ward_bypass) * self.ward_bypass;
            pool = (pool - protected).max(0.0) + pool.min(protected) / self.ward_bypass;
        }
        let typed = self.typed_aegis[i];
        pool += self.shared_aegis.max(typed + if is_elemental(i) { self.elemental_aegis } else { 0.0 });
        if self.guard_rate >= 1.0 {
            pool += self.guard;
        } else if self.guard_rate > 0.0 {
            let protected = self.guard / self.guard_rate * (1.0 - self.guard_rate);
            pool = (pool - protected).max(0.0) + pool.min(protected) / (1.0 - self.guard_rate);
        }
        let shield = Ally::FrostShield as usize;
        let mut order: [usize; ALLIES.len()] = std::array::from_fn(|at| at);
        if self.game == Game::Poe1 {
            order.reverse();
        } else {
            order[..=shield].rotate_right(1);
        }
        for ally in order.iter().map(|&at| &self.allies[at]).filter(|ally| ally.life > 0.0 && ally.share > 0.0) {
            if ally.share >= 1.0 {
                pool += ally.life;
            } else {
                let protected = ally.life / ally.share * (1.0 - ally.share);
                pool = (pool - protected).max(0.0) + pool.min(protected) / (1.0 - ally.share);
            }
        }
        pool
    }

    fn part_max_hit(&self, i: usize, share: f64, pool: f64) -> f64 {
        let kind = &self.types[i];
        if share <= 0.0 {
            return if kind.flat.max(0.0) * kind.taken_mult >= pool { 0.0 } else { f64::INFINITY };
        }
        if kind.taken_mult <= 0.0 || kind.resist_mult <= 0.0 {
            return f64::INFINITY;
        }
        let kept = 1.0 - kind.reduction + kind.overwhelm;
        if kind.armour <= 0.0 && share == 1.0 {
            let kept = 1.0 - (kind.reduction - kind.overwhelm).max(0.0);
            return (pool / (kind.resist_mult * kept) - kind.flat).max(0.0) / kind.taken_mult;
        }
        let scale = share * kind.resist_mult;
        let reachable = (pool / kind.taken_mult - kind.flat) / scale;
        let unreduced = pool / share / kind.resist_mult / kind.taken_mult * (1.0 - kind.flat * kind.taken_mult / pool);
        let ratio = self.armour_ratio * if self.game == Game::Poe1 { scale } else { share };
        let a = ratio * kept;
        let b = kind.armour * (kept - 1.0) - reachable * ratio;
        let c = -reachable * kind.armour;
        let raw = ((b * b - 4.0 * a * c).max(0.0).sqrt() - b) / (2.0 * a);
        raw.min(unreduced / (1.0 - kind.reduction_max + kind.overwhelm)).max(unreduced).floor()
    }

    fn taken_from(&self, source: usize, raw: f64) -> PerType {
        std::array::from_fn(|i| {
            let kind = &self.types[i];
            let share = self.types[source].taken_as[i];
            if share <= 0.0 && kind.flat == 0.0 {
                return 0.0;
            }
            let part = raw * share;
            let mitigated = part * kind.resist_mult * (1.0 - self.total_reduction(kind, part, false));
            ((mitigated + kind.flat).max(0.0) * kind.taken_mult).round()
        })
    }

    pub fn max_hit(&self, source: usize) -> f64 {
        let taken_as = self.types[source].taken_as;
        let pools: PerType = std::array::from_fn(|i| self.total_hit_pool(i));
        let mut lowest = f64::INFINITY;
        let mut smooth = false;
        for i in (0..DAMAGE_TYPES).filter(|&i| taken_as[i] > 0.0 || self.types[i].flat != 0.0) {
            lowest = lowest.min(self.part_max_hit(i, taken_as[i], pools[i]));
            smooth |= taken_as[i] > 0.0 && taken_as[i] != 1.0;
        }
        let enemy_mult = self.types[source].enemy_mult;
        if lowest.is_infinite() || enemy_mult <= 0.0 {
            return f64::INFINITY;
        }
        if smooth {
            lowest = self.smoothed(source, lowest, &pools);
        }
        (lowest / enemy_mult).round()
    }

    fn smoothed(&self, source: usize, mut incoming: f64, hit_pools: &PerType) -> f64 {
        let mut previous: Option<f64> = None;
        for pass in 0..SMOOTHING_PASSES {
            let damage = self.taken_from(source, incoming);
            let left = self.reduce_with(self.fresh(), &damage, &mut NoTally);
            let overkill = left.overkill - left.remaining.floor();
            let mut ratio = 0.0f64;
            for (i, pool) in hit_pools.iter().enumerate() {
                let present = damage[i] > 0.0 || (self.game == Game::Poe2 && self.types[source].taken_as[i] > 0.0);
                if present && *pool > 0.0 {
                    ratio = ratio.max((overkill + pool) / pool);
                }
            }
            if ratio <= 0.0 {
                ratio = 1.0;
            }
            let step = match previous.filter(|p| *p != 0.0) {
                Some(before) => ((overkill - before) / before).abs().min(2.0),
                None => 1.0,
            };
            let adjust = if step > 1.0 {
                -overkill / step
            } else if pass > 0 {
                -overkill * step
            } else {
                0.0
            };
            previous = Some(overkill);
            incoming = (incoming + adjust) / ratio.sqrt();
            if overkill.abs() < 1.0 {
                break;
            }
        }
        incoming
    }
}
