use redux_core::Game;
use redux_mods::{BreakdownSink, DamageStatTable, EvalContext, LayeredModStore, ModType, StatId, WellKnownStats};

pub const PHYS: usize = 0;
pub const LIGHT: usize = 1;
pub const COLD: usize = 2;
pub const FIRE: usize = 3;
pub const CHAOS: usize = 4;
const TYPES: usize = 5;
const ELEMENTAL: usize = 5;
const NON_CHAOS: usize = 6;
const ANY: usize = 7;

pub type TypeMatrix = [[f64; TYPES]; TYPES];

#[derive(Default)]
pub struct ConversionExtras {
    pub convert: TypeMatrix,
    pub gain: TypeMatrix,
    pub gain_only_cold: bool,
}

pub struct DamageConversion {
    pub convert: TypeMatrix,
    pub keep: [f64; TYPES],
    pub gain: TypeMatrix,
}

struct TypeSums<'a, 's, 'm, B> {
    store: &'a LayeredModStore<'s, 'm>,
    ctx: &'a EvalContext,
    sink: &'a mut B,
}

impl<B: BreakdownSink> TypeSums<'_, '_, '_, B> {
    fn total(&mut self, table: &DamageStatTable, from: usize, to: usize, any_type: bool) -> f64 {
        let mut add = |stat: StatId| self.store.sum(ModType::Base, stat, self.ctx, self.sink);
        let mut total = add(table[from][to]);
        if (LIGHT..=FIRE).contains(&from) {
            total += add(table[ELEMENTAL][to]);
        }
        if from != CHAOS {
            total += add(table[NON_CHAOS][to]);
        }
        if any_type {
            total += add(table[ANY][to]);
        }
        total
    }
}

impl DamageConversion {
    pub fn new<B: BreakdownSink>(
        game: Game,
        store: &LayeredModStore,
        s: &WellKnownStats,
        ctx: &EvalContext,
        extras: &ConversionExtras,
        sink: &mut B,
    ) -> Self {
        let mut sums = TypeSums { store, ctx, sink };
        let mut global = [[0.0; TYPES]; TYPES];
        let mut skill = [[0.0; TYPES]; TYPES];
        let mut gain = [[0.0; TYPES]; TYPES];
        let any_type = game == Game::Poe2;
        for from in 0..TYPES {
            let first = if any_type { 0 } else { from + 1 };
            for to in first..TYPES {
                global[from][to] =
                    (sums.total(&s.damage_convert, from, to, any_type) + extras.convert[from][to]).max(0.0);
                skill[from][to] = sums.total(&s.skill_damage_convert, from, to, any_type).max(0.0);
                let mut gained = (sums.total(&s.damage_gain, from, to, any_type) + extras.gain[from][to]).max(0.0);
                if any_type {
                    gained += sums.total(&s.skill_damage_gain, from, to, any_type).max(0.0);
                }
                let to = if extras.gain_only_cold { COLD } else { to };
                gain[from][to] += gained / 100.0;
            }
        }
        let convert = match game {
            Game::Poe1 => combine_poe1(&global, &skill),
            Game::Poe2 => combine_poe2(&global, &skill),
        };
        let keep = convert.map(|row| 1.0 - row.iter().sum::<f64>().min(1.0));
        Self { convert, keep, gain }
    }

    pub fn share(&self, from: usize, to: usize) -> f64 {
        self.convert[from][to] + self.gain[from][to]
    }

    // PoE1 keeps every damage type tag a bucket passed through along Physical, Lightning, Cold, Fire, Chaos.
    // `more` scales damage that arrives at a type from another one; `raw` already includes it.
    pub fn tagged_buckets(&self, raw: [f64; TYPES], more: [f64; TYPES]) -> [[f64; 32]; TYPES] {
        let mut buckets = [[0.0; 32]; TYPES];
        for (i, &amount) in raw.iter().enumerate() {
            buckets[i][1 << i] = amount;
        }
        for from in 0..TYPES {
            for tags in 1..32 {
                let arrived = if tags == 1 << from { 1.0 } else { more[from] };
                let amount = buckets[from][tags] * arrived;
                if amount <= 0.0 {
                    continue;
                }
                for to in from + 1..TYPES {
                    buckets[to][tags | 1 << to] += amount * self.share(from, to);
                }
                buckets[from][tags] = amount * self.keep[from];
            }
        }
        buckets
    }

    pub fn summed(&self, raw: [f64; TYPES]) -> [f64; TYPES] {
        let after: [f64; TYPES] = std::array::from_fn(|to| {
            raw[to] * self.keep[to] + (0..TYPES).map(|from| raw[from] * self.convert[from][to]).sum::<f64>()
        });
        std::array::from_fn(|to| after[to] + (0..TYPES).map(|from| after[from] * self.gain[from][to]).sum::<f64>())
    }
}

fn whole_percent(row: [f64; TYPES]) -> [f64; TYPES] {
    row.map(|pct| pct.round() / 100.0)
}

fn combine_poe1(global: &TypeMatrix, skill: &TypeMatrix) -> TypeMatrix {
    std::array::from_fn(|from| {
        let skill_total: f64 = skill[from].iter().sum();
        let global_total: f64 = global[from].iter().sum();
        let (skill_scale, global_scale) = if skill_total > 100.0 {
            (100.0 / skill_total, 0.0)
        } else if skill_total + global_total > 100.0 {
            (1.0, (100.0 - skill_total) / global_total)
        } else {
            (1.0, 1.0)
        };
        whole_percent(std::array::from_fn(|to| skill[from][to] * skill_scale + global[from][to] * global_scale))
    })
}

fn capped(row: &[f64; TYPES]) -> [f64; TYPES] {
    let total: f64 = row.iter().sum();
    let scale = if total > 100.0 { 100.0 / total } else { 1.0 };
    row.map(|pct| pct * scale / 100.0)
}

fn combine_poe2(global: &TypeMatrix, skill: &TypeMatrix) -> TypeMatrix {
    std::array::from_fn(|from| {
        let global = global.each_ref().map(capped);
        let own = capped(&skill[from]);
        let mut row = [0.0; TYPES];
        let unconverted = 1.0 - own.iter().sum::<f64>().min(1.0);
        for (via, share) in own.into_iter().enumerate() {
            let kept = 1.0 - global[via].iter().sum::<f64>().min(1.0);
            row[via] += share * kept;
            for to in 0..TYPES {
                row[to] += share * global[via][to];
            }
        }
        for to in 0..TYPES {
            row[to] += unconverted * global[from][to];
        }
        whole_percent(row.map(|share| share * 100.0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn skill_conversion_takes_priority_over_global_in_poe1() {
        let mut skill = TypeMatrix::default();
        let mut global = TypeMatrix::default();
        skill[PHYS][FIRE] = 60.0;
        global[PHYS][COLD] = 50.0;
        global[PHYS][LIGHT] = 30.0;
        let table = combine_poe1(&global, &skill);
        assert!(close(table[PHYS][FIRE], 0.60));
        assert!(close(table[PHYS][COLD], 0.25));
        assert!(close(table[PHYS][LIGHT], 0.15));
    }

    #[test]
    fn global_conversion_applies_after_skill_conversion_in_poe2() {
        let mut skill = TypeMatrix::default();
        let mut global = TypeMatrix::default();
        skill[PHYS][FIRE] = 80.0;
        global[FIRE][COLD] = 100.0;
        let table = combine_poe2(&global, &skill);
        assert!(close(table[PHYS][COLD], 0.80));
        assert!(close(table[PHYS][FIRE], 0.0));
    }

    #[test]
    fn buckets_remember_every_type_they_passed_through() {
        let mut conversion = DamageConversion { convert: TypeMatrix::default(), keep: [1.0; 5], gain: TypeMatrix::default() };
        conversion.convert[PHYS][COLD] = 1.0;
        conversion.keep[PHYS] = 0.0;
        conversion.gain[COLD][FIRE] = 0.5;
        let buckets = conversion.tagged_buckets([100.0, 0.0, 0.0, 0.0, 0.0], [1.0; 5]);
        assert!(close(buckets[COLD][0b00101], 100.0));
        assert!(close(buckets[FIRE][0b01101], 50.0));
        assert!(close(buckets[PHYS][1], 0.0));
    }
}
