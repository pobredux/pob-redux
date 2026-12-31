use redux_core::{Game, Item};
use redux_data::ItemBaseDef;
use redux_mods::parser::normalize_numbers;
use redux_mods::{EvalContext, LayeredModStore, ModType, NoopBreakdown, StatId, WellKnownStats};

use crate::passive_radius::scaled;
use crate::regen::Pools;

#[derive(Clone, Copy, Debug, Default)]
struct LocalMods {
    duration_inc: f64,
    duration_more: f64,
    rate_inc: f64,
    instant: f64,
    instant_on_low_life: f64,
    keeps_life_effect: bool,
    keeps_mana_effect: bool,
}

impl LocalMods {
    fn read(&mut self, line: &str) -> bool {
        let (wording, numbers) = normalize_numbers(line);
        let amount = numbers.first().copied().unwrap_or(0.0);
        match wording.as_str() {
            "#% increased duration" => self.duration_inc += amount,
            "#% reduced duration" => self.duration_inc -= amount,
            "#% more duration" => self.duration_more *= 1.0 + amount / 100.0,
            "#% less duration" => self.duration_more *= 1.0 - amount / 100.0,
            "#% increased recovery rate" | "#% increased recovery speed" => self.rate_inc += amount,
            "#% reduced recovery rate" | "#% reduced recovery speed" => self.rate_inc -= amount,
            "instant recovery" => self.instant += 100.0,
            "#% of recovery applied instantly" | "#% of flask recovery applied instantly" => self.instant += amount,
            "instant recovery when on low life" => self.instant_on_low_life += 100.0,
            "effect is not removed when unreserved life is filled" => self.keeps_life_effect = true,
            "effect is not removed when unreserved mana is filled"
            | "this flask cannot be used but applies its effect constantly" => self.keeps_mana_effect = true,
            _ => return false,
        }
        true
    }
}

pub(crate) fn is_local(line: &str) -> bool {
    LocalMods::default().read(line)
}

#[derive(Clone, Debug)]
pub struct RecoveryFlask {
    life: f64,
    mana: f64,
    local: LocalMods,
    duration: f64,
    effect: f64,
    shared_effect_inc: f64,
    unique: bool,
}

impl RecoveryFlask {
    pub(crate) fn new(flask: &Item, base: &ItemBaseDef, amount: f64, effect: f64, shared_effect_inc: f64) -> Option<Self> {
        if base.flask_life + base.flask_mana <= 0.0 {
            return None;
        }
        let mut local = LocalMods { duration_more: 1.0, ..Default::default() };
        for line in flask.all_mod_lines() {
            local.read(&line.text.trim().to_ascii_lowercase());
        }
        let duration = base.flask_duration * (1.0 + local.duration_inc / 100.0) / (1.0 + local.rate_inc / 100.0) * local.duration_more;
        Some(Self {
            life: base.flask_life * amount,
            mana: base.flask_mana * amount,
            local,
            duration: (duration * 10.0).round() / 10.0,
            effect,
            shared_effect_inc,
            unique: flask.rarity.is_unique(),
        })
    }
}

struct Kind {
    recovery: StatId,
    rate: StatId,
    not_removed: StatId,
    instant: StatId,
}

/// What flasks recover without end, and the life among it that other pools take a share of.
pub(crate) fn from_flasks(
    flasks: &[RecoveryFlask],
    store: &LayeredModStore<'_, '_>,
    s: &WellKnownStats,
    game: Game,
    ctx: &EvalContext,
    low_life: bool,
) -> (Pools, f64) {
    let mut total = Pools { mana: 0.0, life: 0.0, energy_shield: 0.0 };
    if flasks.is_empty() {
        return (total, 0.0);
    }
    let sum = |ty: ModType, stat: StatId| store.sum(ty, stat, ctx, &mut NoopBreakdown);
    let more = |stat: StatId| store.more(stat, ctx, &mut NoopBreakdown);
    let flag = |stat: StatId| store.flag(stat, ctx);
    let duration = 1.0 + sum(ModType::Inc, s.flask_duration) / 100.0;
    let shared_rate = 1.0 + sum(ModType::Inc, s.flask_recovery_rate) / 100.0;

    let rate_of = |flask: &RecoveryFlask, base: f64, is_life: bool| {
        let kind = if is_life {
            Kind { recovery: s.flask_life_recovery, rate: s.flask_life_recovery_rate, not_removed: s.life_flask_not_removed, instant: s.life_flask_instant }
        } else {
            Kind { recovery: s.flask_mana_recovery, rate: s.flask_mana_recovery_rate, not_removed: s.mana_flask_not_removed, instant: s.mana_flask_instant }
        };
        let keeps_effect = if is_life { flask.local.keeps_life_effect } else { flask.local.keeps_mana_effect };
        let constant = is_life && !flask.unique && flag(s.life_flasks_constant);
        if base <= 0.0 || flask.duration <= 0.0 || !(keeps_effect || constant || flag(kind.not_removed)) {
            return 0.0;
        }
        let instant = match game {
            Game::Poe1 => {
                let on_low_life = if low_life { flask.local.instant_on_low_life } else { 0.0 };
                (flask.local.instant + on_low_life + sum(ModType::Base, kind.instant)).min(100.0)
            }
            Game::Poe2 if is_life && flag(s.life_flask_not_instant) => 0.0,
            Game::Poe2 => flask.local.instant,
        };
        let from_regen = if !is_life && flag(s.mana_regen_to_flask_mana) { sum(ModType::Inc, s.mana_regen) } else { 0.0 };
        let mut amount = base
            * (1.0 - instant / 100.0)
            * (1.0 + (sum(ModType::Inc, kind.recovery) + from_regen) / 100.0)
            * more(kind.recovery)
            * duration;
        let low_life_more = more(s.flask_life_recovery_low_life);
        if is_life && low_life_more > 1.0 {
            amount *= (low_life_more - 1.0) / (1.0 + flask.shared_effect_inc / 100.0) + 1.0;
        }
        let rate_more = if game == Game::Poe1 { more(kind.rate) } else { 1.0 };
        let lasts = flask.duration * duration / shared_rate / (1.0 + sum(ModType::Inc, kind.rate) / 100.0) / rate_more;
        amount / lasts
    };
    let strongest = |is_life: bool, share: f64| {
        flasks
            .iter()
            .map(|flask| {
                let base = if is_life { flask.life } else { flask.mana };
                let rate = rate_of(flask, base, is_life) * share;
                if flask.effect == 1.0 { rate } else { scaled(rate, flask.effect, None) }
            })
            .fold(0.0, f64::max)
    };

    if !flag(s.no_life_outside_leech) {
        if !flag(s.life_flask_not_life) {
            total.life += strongest(true, 1.0);
        }
        if flag(s.life_flask_to_es) {
            total.energy_shield += strongest(true, 1.0);
        }
        total.mana += strongest(true, sum(ModType::Base, s.life_flask_pct_to_mana) / 100.0);
    }
    total.mana += strongest(false, 1.0);
    if flag(s.mana_flask_to_life) {
        total.life += strongest(false, 1.0);
    }
    total.life += strongest(false, sum(ModType::Base, s.mana_flask_pct_to_life) / 100.0);
    (total, strongest(true, 1.0))
}
