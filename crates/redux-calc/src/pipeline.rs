use redux_core::Game;
use redux_mods::store::{BUFF_SOURCES, SHIELD_FROM_DEFENCES, SKILL_SOURCES};
use redux_mods::{Buildup, BuildupSteps, 
    Ally, ALLIES,
    AilmentSteps, BreakdownSink, DamagingAilment, EnemySteps, EvalContext, HitSteps, LeechSteps, ModFlags, LayeredModStore, ModType, Modifier, NoopBreakdown, StatId, TypeSteps, WellKnownConds,
};

use crate::regen::{net_recovery, Pools, RegenBonus};
use crate::conversion::{ConversionExtras, DamageConversion, CHAOS, COLD, FIRE, LIGHT, PHYS};
use crate::env::{RepeatMode, DotRule, FakeHitAilment, HitCadence, PoisonPile, ProjectileRule, SkillInput, SkillTicks, SlotDefence};
use crate::leech::{Hitter, Reader};
use crate::output::{HeavyStun, HitSource};
use crate::skill_eval::PactKind;
use crate::{survival, CalcOutput, CalcedBase};

type TaggedBuckets = [[f64; 32]; 5];

pub(crate) const SERVER_TICK_RATE: f64 = 1.0 / 0.033;

struct StepNames;

impl StepNames {
    const ENEMY_IN: [&'static str; 5] = ["StepPhysicalEnemyIn", "StepLightningEnemyIn", "StepColdEnemyIn", "StepFireEnemyIn", "StepChaosEnemyIn"];
    const ENEMY_MULT: [&'static str; 5] = ["StepPhysicalEnemyMult", "StepLightningEnemyMult", "StepColdEnemyMult", "StepFireEnemyMult", "StepChaosEnemyMult"];
    const UNLUCKY: [&'static str; 5] = ["StepPhysicalUnlucky", "StepLightningUnlucky", "StepColdUnlucky", "StepFireUnlucky", "StepChaosUnlucky"];
    const PENETRATION: [&'static str; 5] = ["StepPhysicalPenetration", "StepLightningPenetration", "StepColdPenetration", "StepFirePenetration", "StepChaosPenetration"];
    const RESIST_MULT: [&'static str; 5] = ["StepPhysicalResistMult", "StepLightningResistMult", "StepColdResistMult", "StepFireResistMult", "StepChaosResistMult"];
    const REDUCTION: [&'static str; 5] = ["StepPhysicalReduction", "StepLightningReduction", "StepColdReduction", "StepFireReduction", "StepChaosReduction"];
    const OVERWHELM: [&'static str; 5] = ["StepPhysicalOverwhelm", "StepLightningOverwhelm", "StepColdOverwhelm", "StepFireOverwhelm", "StepChaosOverwhelm"];
    const ARMOUR_SHARE: [&'static str; 5] = ["StepPhysicalArmourShare", "StepLightningArmourShare", "StepColdArmourShare", "StepFireArmourShare", "StepChaosArmourShare"];
    const ARMOUR: [&'static str; 5] = ["StepPhysicalArmourReduction", "StepLightningArmourReduction", "StepColdArmourReduction", "StepFireArmourReduction", "StepChaosArmourReduction"];
    const OTHER_ARMOUR: [&'static str; 5] = ["StepPhysicalOtherArmour", "StepLightningOtherArmour", "StepColdOtherArmour", "StepFireOtherArmour", "StepChaosOtherArmour"];
    const FLAT: [&'static str; 5] = ["StepPhysicalFlatTaken", "StepLightningFlatTaken", "StepColdFlatTaken", "StepFireFlatTaken", "StepChaosFlatTaken"];
    const TAKEN: [&'static str; 5] = ["StepPhysicalOwnTaken", "StepLightningOwnTaken", "StepColdOwnTaken", "StepFireOwnTaken", "StepChaosOwnTaken"];
    const TAKEN_AS: [[&'static str; 5]; 5] = [
        ["StepPhysicalTakenAsPhysical", "StepPhysicalTakenAsLightning", "StepPhysicalTakenAsCold", "StepPhysicalTakenAsFire", "StepPhysicalTakenAsChaos"],
        ["StepLightningTakenAsPhysical", "StepLightningTakenAsLightning", "StepLightningTakenAsCold", "StepLightningTakenAsFire", "StepLightningTakenAsChaos"],
        ["StepColdTakenAsPhysical", "StepColdTakenAsLightning", "StepColdTakenAsCold", "StepColdTakenAsFire", "StepColdTakenAsChaos"],
        ["StepFireTakenAsPhysical", "StepFireTakenAsLightning", "StepFireTakenAsCold", "StepFireTakenAsFire", "StepFireTakenAsChaos"],
        ["StepChaosTakenAsPhysical", "StepChaosTakenAsLightning", "StepChaosTakenAsCold", "StepChaosTakenAsFire", "StepChaosTakenAsChaos"],
    ];
    const ARMOUR_USED: [&'static str; 5] = ["StepPhysicalArmourUsed", "StepLightningArmourUsed", "StepColdArmourUsed", "StepFireArmourUsed", "StepChaosArmourUsed"];
    const TAKEN_HIT: [&'static str; 5] = ["StepPhysicalTakenHit", "StepLightningTakenHit", "StepColdTakenHit", "StepFireTakenHit", "StepChaosTakenHit"];
}

fn settled(value: f64) -> f64 {
    (value * 1e9).round() / 1e9
}

fn worst_rolls(mut chance: f64, mut worst_of: f64) -> f64 {
    while worst_of > 1.0 {
        chance = chance / 100.0 * chance;
        worst_of /= 2.0;
    }
    chance
}

fn thrown_per_use(store: &LayeredModStore, stat: StatId, cooldown: f64, ctx: &EvalContext) -> f64 {
    if let Some(count) = store.override_val(stat, ctx, &mut NoopBreakdown) {
        count
    } else if cooldown > 0.0 {
        1.0
    } else {
        store.calc_value(stat, 1.0, ctx, &mut NoopBreakdown).max(1.0)
    }
}

fn ailment_magnitude_mod<B: BreakdownSink>(
    base: &CalcedBase,
    store: &LayeredModStore,
    ailment: StatId,
    ctx: &EvalContext,
    sink: &mut B,
) -> f64 {
    let any = base.stats.ailment_magnitude;
    let inc = store.sum(ModType::Inc, ailment, ctx, sink) + store.sum(ModType::Inc, any, ctx, sink);
    (1.0 + inc / 100.0).max(0.0) * store.more(ailment, ctx, sink) * store.more(any, ctx, sink)
}

fn character_effect(store: &LayeredModStore, stat: StatId, ctx: &EvalContext) -> f64 {
    let (mut inc, mut more) = (0.0, 1.0);
    let own = |source: &u32| !SKILL_SOURCES.contains(source);
    store.for_each_matching(stat, ModType::Inc, ctx, |value, source| inc += if own(&source) { value } else { 0.0 });
    store.for_each_matching(stat, ModType::More, ctx, |value, source| more *= if own(&source) { 1.0 + value / 100.0 } else { 1.0 });
    (1.0 + inc / 100.0) * more
}

fn enemy_chill_poe2<B: BreakdownSink>(
    base: &CalcedBase,
    store: &LayeredModStore,
    ctx: &EvalContext,
    sink: &mut B,
) -> f64 {
    let magnitude = ailment_magnitude_mod(base, store, base.stats.enemy_chill_effect, &without_crit(ctx), sink);
    let most = store.override_val(base.stats.chill_max, ctx, sink)
        .unwrap_or_else(|| 50.0 + store.sum(ModType::Base, base.stats.chill_max, ctx, sink));
    (30.0 * magnitude).max(base.combat.enemy_chill_effect).min(most).max(0.0).floor()
}

fn without_crit(ctx: &EvalContext) -> EvalContext {
    let mut ctx = ctx.clone();
    ctx.set_condition(WellKnownConds::new().crit_cond, false);
    ctx
}

#[derive(Default)]
struct SkillCost {
    mana: f64,
    life: f64,
    unrounded_mana: f64,
    steps: Option<CostSteps>,
}

struct CostSteps {
    multiplier: f64,
    without_multiplier: f64,
    any_more: f64,
    from_life: f64,
    conversion: f64,
    mana: CostPart,
    life: CostPart,
}

struct CostPart {
    base: f64,
    increased: f64,
    more: f64,
    efficiency: f64,
    flat: f64,
}

fn skill_cost(base: &CalcedBase, store: &LayeredModStore, ctx: &EvalContext) -> SkillCost {
    let s = &base.stats;
    let skill = &base.skill;
    if !skill.has_cost && base.game == Game::Poe2 || store.flag(s.has_no_cost, ctx) {
        return SkillCost::default();
    }
    let sum = |ty, stat| store.sum(ty, stat, ctx, &mut NoopBreakdown);
    if base.combat.options.skills_cost_energy_shield.is_some_and(|stat| store.flag(stat, ctx)) {
        let any_resource = sum(ModType::Base, s.cost).max(0.0);
        return SkillCost { mana: any_resource, life: any_resource, ..SkillCost::default() };
    }
    let more = |stat| store.more(stat, ctx, &mut NoopBreakdown);
    let multiplier = (skill.cost_multiplier * 10_000.0).floor() / 10_000.0;
    let from_life = (sum(ModType::Base, s.hybrid_life_cost) / 100.0).min(1.0);
    let extra_life = sum(ModType::Base, s.mana_cost_as_extra_life) / 100.0;
    let [own_mana_cost, own_life_cost] = if skill.has_cost { [skill.base_mana_cost, skill.base_life_cost] } else { [0.0, 0.0] };
    let base_mana = own_mana_cost + sum(ModType::Base, s.mana_cost_base);
    let flat_base_mana = sum(ModType::Base, s.mana_cost_no_mult);
    let mana = (base_mana * multiplier).floor() + flat_base_mana;
    let own_life = (own_life_cost + sum(ModType::Base, s.life_cost_base)) * multiplier;
    let pays_life = base.game == Game::Poe1 && store.flag(s.cost_life_instead_of_mana, ctx);
    let life = if pays_life {
        own_life.floor() + mana
    } else if base.game == Game::Poe1 {
        own_life.floor() + (mana * (from_life + extra_life)).round()
    } else if from_life > 0.0 || extra_life > 0.0 {
        (own_life + (mana * from_life).round() + mana * extra_life).round()
    } else {
        own_life.floor()
    };
    let toward_zero_change = |cost: f64, factor: f64| {
        let scaled = cost * factor;
        (if factor < 1.0 { scaled.ceil() } else { scaled.floor() }).max(0.0)
    };
    let increased = |stat| 1.0 + (sum(ModType::Inc, stat) + sum(ModType::Inc, s.cost)) / 100.0;
    let divisor = |efficiency| {
        (1.0 + (sum(ModType::Inc, efficiency) + sum(ModType::Inc, s.cost_efficiency)) / 100.0)
            * more(efficiency)
            * more(s.cost_efficiency)
    };
    let finish = |cost: f64, stat, efficiency| {
        let (increased, efficiency) = (increased(stat), divisor(efficiency));
        let cost = [increased, more(stat), more(s.cost)].into_iter().fold(cost, toward_zero_change);
        (cost / efficiency).max(0.0).round()
    };
    let part = |base, stat, efficiency, flat| CostPart {
        base,
        increased: increased(stat),
        more: more(stat),
        efficiency: divisor(efficiency),
        flat,
    };
    let own_life_base = own_life_cost + sum(ModType::Base, s.life_cost_base);
    let steps = |life_base, life_flat, mana_flat, conversion| {
        Some(CostSteps {
            multiplier,
            without_multiplier: flat_base_mana,
            any_more: more(s.cost),
            from_life,
            conversion,
            mana: part(base_mana, s.mana_cost, s.mana_cost_efficiency, mana_flat),
            life: part(life_base, s.life_cost, s.life_cost_efficiency, life_flat),
        })
    };
    if pays_life {
        let flat = sum(ModType::Base, s.life_cost) + sum(ModType::Base, s.cost) + sum(ModType::Base, s.mana_cost).max(0.0);
        let life = (finish(life, s.life_cost, s.life_cost_efficiency) + flat).max(0.0);
        return SkillCost { life, steps: steps(own_life_base + base_mana, flat, 0.0, 0.0), ..SkillCost::default() };
    }
    let converts = from_life > 0.0 || extra_life > 0.0;
    let flat_mana = sum(ModType::Base, s.mana_cost) + sum(ModType::Base, s.cost);
    let flat_life = sum(ModType::Base, s.life_cost) + sum(ModType::Base, s.cost);
    let unrounded = (base_mana * multiplier + flat_base_mana) * increased(s.mana_cost) * more(s.mana_cost) * more(s.cost)
        / divisor(s.mana_cost_efficiency);
    let mana = (finish(mana, s.mana_cost, s.mana_cost_efficiency) + flat_mana).max(0.0);
    let converted = (flat_mana.max(0.0) * from_life).round();
    let life = (finish(life, s.life_cost, s.life_cost_efficiency) + flat_life + converted).max(0.0);
    SkillCost {
        mana: (mana * (1.0 - from_life)).floor(),
        life,
        unrounded_mana: (unrounded.max(0.0) + flat_mana).max(0.0) * (1.0 - from_life),
        steps: steps(if converts { base_mana } else { own_life_base }, flat_life + converted, flat_mana, from_life + extra_life),
    }
}

pub(crate) struct ChargeCounts {
    pub power: [f64; 3],
    pub frenzy: [f64; 3],
    pub endurance: [f64; 3],
}

impl ChargeCounts {
    pub(crate) fn compare_stats(&self, s: &redux_mods::WellKnownStats, ctx: &mut EvalContext) {
        for (stats, values) in [
            ([s.mult_power_charge, s.power_charges_min, s.power_charges_max], self.power),
            ([s.mult_frenzy_charge, s.frenzy_charges_min, s.frenzy_charges_max], self.frenzy),
            ([s.mult_endurance_charge, s.endurance_charges_min, s.endurance_charges_max], self.endurance),
        ] {
            for (stat, value) in stats.into_iter().zip(values) {
                ctx.set_stat_value(stat, value);
            }
        }
        ctx.set_stat_value(s.mult_power_charge_max, self.power[2]);
    }
}

pub(crate) fn count_charges<B: BreakdownSink>(
    store: &redux_mods::LayeredModStore,
    s: &redux_mods::WellKnownStats,
    combat: &crate::env::CombatConfig,
    ctx: &EvalContext,
    sink: &mut B,
) -> ChargeCounts {
    let p_max = store
        .override_val(s.power_charges_max, ctx, sink)
        .unwrap_or_else(|| 3.0 + store.sum(ModType::Base, s.power_charges_max, ctx, sink))
        .max(0.0);
    let f_max = if store.flag(s.max_frenzy_eq_power, ctx) {
        p_max
    } else {
        store
            .override_val(s.frenzy_charges_max, ctx, sink)
            .unwrap_or_else(|| 3.0 + store.sum(ModType::Base, s.frenzy_charges_max, ctx, sink))
            .max(0.0)
    };
    let e_max = if store.flag(s.max_end_eq_frenzy, ctx) {
        f_max
    } else {
        store
            .override_val(s.endurance_charges_max, ctx, sink)
            .unwrap_or_else(|| 3.0 + store.sum(ModType::Base, s.endurance_charges_max, ctx, sink))
            .max(0.0)
    };
    let p_min = store.sum(ModType::Base, s.power_charges_min, ctx, sink).clamp(0.0, p_max);
    let f_min = store.sum(ModType::Base, s.frenzy_charges_min, ctx, sink).clamp(0.0, f_max);
    let e_min = store.sum(ModType::Base, s.endurance_charges_min, ctx, sink).clamp(0.0, e_max);
    let power_charges = if store.flag(s.count_max_power_charges, ctx) {
        p_max
    } else if store.flag(s.power_to_absorption, ctx) {
        0.0
    } else if combat.use_power_charges {
        combat.override_power_charges.unwrap_or(p_max).max(p_min)
    } else {
        p_min
    };
    let frenzy_charges = if store.flag(s.count_max_frenzy_charges, ctx) {
        f_max
    } else if combat.use_frenzy_charges {
        combat.override_frenzy_charges.unwrap_or(f_max).max(f_min)
    } else {
        f_min
    };
    let endurance_charges = if store.flag(s.count_max_endurance_charges, ctx) {
        e_max
    } else if combat.use_endurance_charges {
        combat.override_endurance_charges.unwrap_or(e_max).max(e_min)
    } else {
        e_min
    };
    ChargeCounts {
        power: [power_charges, p_min, p_max],
        frenzy: [frenzy_charges, f_min, f_max],
        endurance: [endurance_charges, e_min, e_max],
    }
}

pub fn calculate<B: BreakdownSink>(base: &CalcedBase, overlay: &[Modifier], sink: &mut B) -> CalcOutput {
    let together = calculate_with_mirages(base, overlay, sink);
    CalcOutput {
        hit_dps: together.hit_dps - together.mirage_hit_dps,
        impale_dps: together.impale_dps - together.mirage_impale_dps,
        ..together
    }
}

fn calculate_with_mirages<B: BreakdownSink>(base: &CalcedBase, overlay: &[Modifier], sink: &mut B) -> CalcOutput {
    let boosted = heavy_stun_boost(base, overlay);
    let base = boosted.as_ref().unwrap_or(base);
    let normal = calculate_hands(base, overlay, sink);
    let Some(uptime) = &base.heavy_stun_uptime else {
        return normal;
    };
    let calculated = || normal.heavy_stun.cycle().map_or(0.0, |cycle| normal.heavy_stun.duration / cycle);
    let share = uptime.chosen.unwrap_or_else(calculated);
    let mut stunned = base.clone();
    for &cond in &uptime.conds {
        stunned.ctx.set_condition(cond, true);
    }
    let stunned = calculate_hands(&stunned, overlay, &mut NoopBreakdown);
    let blend = |read: fn(&CalcOutput) -> f64| read(&normal) + (read(&stunned) - read(&normal)) * share;
    CalcOutput {
        speed: blend(|o| o.speed),
        average_hit: blend(|o| o.average_hit),
        hit_dps: blend(|o| o.hit_dps),
        impale_dps: blend(|o| o.impale_dps),
        poison_dps: blend(|o| o.poison_dps),
        burning_ground_dps: blend(|o| o.burning_ground_dps),
        caustic_ground_dps: blend(|o| o.caustic_ground_dps),
        bleed_dps: blend(|o| o.bleed_dps),
        ignite_dps: blend(|o| o.ignite_dps),
        total_dot_dps: blend(|o| o.total_dot_dps),
        combined_dps: blend(|o| o.combined_dps),
        hit_chance: blend(|o| o.hit_chance),
        crit_chance: blend(|o| o.crit_chance),
        crit_multiplier: blend(|o| o.crit_multiplier),
        ..normal
    }
}

fn calculate_hands<B: BreakdownSink>(base: &CalcedBase, overlay: &[Modifier], sink: &mut B) -> CalcOutput {
    let sustained = sustained_trauma(base, &base.skill, false, overlay);
    let main_skill = sustained.as_ref().unwrap_or(&base.skill);
    let Some(hand) = &base.skill.off_hand else {
        return calculate_hand(base, main_skill, false, overlay, HitPass::Average, sink);
    };
    let off_skill = base.skill.for_off_hand(hand);
    let sustained = sustained_trauma(base, &off_skill, true, overlay);
    let off_skill = sustained.unwrap_or(off_skill);
    let main_speed = calculate_hand(base, main_skill, false, overlay, HitPass::Average, &mut NoopBreakdown).speed;
    let off_speed = calculate_hand(base, &off_skill, true, overlay, HitPass::Average, &mut NoopBreakdown).speed;
    let speed = combined_speed(main_speed, off_speed, hand.sets_attack_time);
    let shared = |skill: &SkillInput| SkillInput { combined_speed: Some(speed), ..skill.clone() };
    let main = calculate_hand(base, &shared(main_skill), false, overlay, HitPass::Average, sink);
    let off_skill = shared(&off_skill);
    let off = match sink.off_hand_sink() {
        Some(own) => calculate_hand(base, &off_skill, true, overlay, HitPass::Average, own),
        None => calculate_hand(base, &off_skill, true, overlay, HitPass::Average, &mut NoopBreakdown),
    };
    combine_hands(main, off, base.skill.hits_with_both_weapons, hand.sets_attack_time, base.game)
}

fn heavy_stun_boost(base: &CalcedBase, overlay: &[Modifier]) -> Option<CalcedBase> {
    let skill = &base.skill;
    if base.game == Game::Poe1
        || skill.is_minion
        || skill.trigger_rate.is_some()
        || skill.used_by_something_else
        || skill.flags.contains(ModFlags::TOTEM)
        || !base.mod_db.overlay(overlay).flag(base.stats.boost_on_heavy_stun, &base.ctx)
    {
        return None;
    }
    let cycle = calculate_hands(base, overlay, &mut NoopBreakdown).heavy_stun.cycle()?;
    let mut boosted = base.clone();
    boosted.skill.heavy_stun_boost_rate = 1.0 / cycle;
    Some(boosted)
}

fn sustained_trauma(
    base: &CalcedBase,
    skill: &SkillInput,
    is_off_hand: bool,
    overlay: &[Modifier],
) -> Option<SkillInput> {
    if skill.trauma_duration <= 0.0 || skill.trauma_stacks.is_some() {
        return None;
    }
    let s = base.stats;
    let store = base.mod_db.overlay(overlay);
    let hand = calculate_hand(base, skill, is_off_hand, overlay, HitPass::Average, &mut NoopBreakdown);
    let duration = skill.trauma_duration
        * (1.0 + store.sum(ModType::Inc, s.duration, &base.ctx, &mut NoopBreakdown) / 100.0).max(0.0)
        * store.more(s.duration, &base.ctx, &mut NoopBreakdown);
    let extra = store.sum(ModType::Base, s.extra_trauma, &base.ctx, &mut NoopBreakdown).min(100.0) / 100.0;
    let repeats = 1.0 + store.sum(ModType::Base, s.repeat_count, &base.ctx, &mut NoopBreakdown).max(0.0);
    let share = if skill.hits_with_both_weapons { 0.5 } else { 1.0 };
    let stacks = (1.0 + extra) * hand.hit_chance / 100.0 * hand.speed / repeats * duration * share;
    Some(SkillInput { trauma_stacks: Some(stacks), ..skill.clone() })
}

fn combined_speed(main: f64, off: f64, off_sets_speed: bool) -> f64 {
    if off_sets_speed { off } else { 2.0 / (1.0 / main.max(1e-9) + 1.0 / off.max(1e-9)) }
}

fn combine_hands(main: CalcOutput, off: CalcOutput, both_hit: bool, off_sets_speed: bool, game: Game) -> CalcOutput {
    let share = if both_hit { 1.0 } else { 0.5 };
    let average_share = if game == Game::Poe2 { 0.5 } else { share };
    let speed = combined_speed(main.speed, off.speed, off_sets_speed);
    let per_hit = |f: fn(&CalcOutput) -> f64| {
        (f(&main) / main.speed.max(1e-9) + f(&off) / off.speed.max(1e-9)) * share * speed
    };
    let hit_dps = per_hit(|o| o.hit_dps);
    let impale_dps = per_hit(|o| o.impale_dps);
    let mirage_hit_dps = per_hit(|o| o.mirage_hit_dps);
    let mirage_impale_dps = per_hit(|o| o.mirage_impale_dps);
    let strongest = |ailment: usize, f: fn(&CalcOutput) -> f64| {
        let (high, low) = (f(&main).max(f(&off)), f(&main).min(f(&off)));
        let top_share = if low <= 0.0 { 1.0 } else { off.hit_source.strongest_share[ailment] };
        high * top_share + low * (1.0 - top_share)
    };
    let [bleed_dps, ignite_dps, poison_dps] = if game == Game::Poe1 {
        [
            strongest(0, |o| o.bleed_dps),
            strongest(1, |o| o.ignite_dps),
            (main.poison_dps + off.poison_dps) * share,
        ]
    } else {
        [strongest(0, |o| o.bleed_dps), strongest(1, |o| o.ignite_dps), strongest(2, |o| o.poison_dps)]
    };
    let average_hit = (main.average_hit + off.average_hit) * average_share;
    let at_shared_speed = |own: f64, other: f64| if own == other { own } else { own * speed / main.speed.max(1e-9) };
    let ground_dps = |o: &CalcOutput| o.burning_ground_dps + o.caustic_ground_dps;
    let burning_ground_dps =
        if off.burning_ground_dps > 0.0 { off.burning_ground_dps } else { main.burning_ground_dps };
    let poison_weights = [&main, &off].map(|o| o.poison_chance * o.hit_chance / 100.0);
    let weight_total = if both_hit { 1.0 } else { poison_weights[0] + poison_weights[1] };
    let single_poison = match [&main, &off].map(|o| o.hit_source.single_poison) {
        [Some(on), Some(with_off)] => Some([0, 1].map(|at| {
            (on[at] * poison_weights[0] + with_off[at] * poison_weights[1]) / weight_total.max(1e-9)
        })),
        [on, with_off] => on.or(with_off),
    };
    let caustic_ground_dps = (main.caustic_ground_dps * poison_weights[0]
        + off.caustic_ground_dps * poison_weights[1])
        / weight_total.max(1e-9);
    let skill_dot = main.total_dot_dps - main.bleed_dps - main.ignite_dps - main.poison_dps - ground_dps(&main);
    let every_stack = |ailment: usize, f: fn(&CalcOutput) -> f64, shown: f64| {
        let stacks = game == Game::Poe2 && off.hit_source.strongest_share[ailment] < 1.0;
        if stacks { (f(&main) + f(&off)) / 2.0 } else { shown }
    };
    let all_ignites = every_stack(1, |o| o.ignite_dps, ignite_dps);
    let all_poisons = every_stack(2, |o| o.poison_dps, poison_dps);
    let total_dot_dps =
        (skill_dot + bleed_dps + all_ignites + all_poisons + burning_ground_dps + caustic_ground_dps).min(DOT_DPS_CAP);
    let shown = main.hit_dps + main.impale_dps + main.total_dot_dps;
    let main_uncut = main.combined_dps / main.hit_source.cull_multiplier.max(1.0);
    let cull = off.hit_source.cull_multiplier.max(1.0);
    let combined_dps = if shown > 0.0 && (main_uncut - main.average_hit - main.copied_damage).abs() < main.average_hit * 1e-9 {
        (average_hit + (main.copied_damage + off.copied_damage) * average_share) * cull
    } else if shown > 0.0 {
        (hit_dps + impale_dps + total_dot_dps) * main_uncut / shown * cull
    } else {
        main.combined_dps
    };
    CalcOutput {
        speed,
        average_hit,
        hit_dps,
        impale_dps,
        impales: main.impales || off.impales,
        mirage_hit_dps,
        mirage_impale_dps,
        heavy_stun: HeavyStun { buildup: (main.heavy_stun.buildup + off.heavy_stun.buildup) / 2.0, ..main.heavy_stun },
        poison_dps,
        burning_ground_dps,
        caustic_ground_dps,
        bleed_dps,
        ignite_dps,
        total_dot_dps,
        combined_dps,
        hit_chance: (main.hit_chance + off.hit_chance) / 2.0,
        crit_chance: (main.crit_chance + off.crit_chance) / 2.0,
        crit_multiplier: (main.crit_multiplier + off.crit_multiplier) / 2.0,
        hit_source: HitSource {
            combined_damage: (main.hit_source.combined_damage + off.hit_source.combined_damage) * share,
            crit_damage: (main.hit_source.crit_damage + off.hit_source.crit_damage) * share,
            shock_chance: (main.hit_source.shock_chance + off.hit_source.shock_chance) / 2.0,
            every_stack_dps: Some([bleed_dps, all_ignites, all_poisons]),
            cull_multiplier: off.hit_source.cull_multiplier,
            own_cull_multiplier: off.hit_source.own_cull_multiplier,
            poison_unmitigated: strongest(2, |o| o.hit_source.poison_unmitigated),
            single_poison,
            uses_per_second: at_shared_speed(main.hit_source.uses_per_second, off.hit_source.uses_per_second),
            hit_speed: at_shared_speed(main.hit_source.hit_speed, off.hit_source.hit_speed),
            ..main.hit_source
        },
        off_hand_hit_by_type: off.hit_by_type,
        ..main
    }
}

struct DefenceSources {
    life: f64,
    mana: f64,
    fixed_mana: f64,
    energy_shield_becomes_mana: bool,
    evasion_becomes_armour: bool,
}

struct DefencePools {
    gear: [[f64; 5]; 4],
    global: [f64; 4],
    fixed: [f64; 4],
}

impl DefencePools {
    const ARMOUR: usize = 0;
    const EVASION: usize = 1;
    const ENERGY_SHIELD: usize = 2;
    const WARD: usize = 3;

    fn poe2<B: BreakdownSink>(
        base: &CalcedBase,
        store: &LayeredModStore,
        s: &redux_mods::WellKnownStats,
        ctx: &EvalContext,
        base_evasion: f64,
        sources: &DefenceSources,
        sink: &mut B,
    ) -> Self {
        let mut rate = |stat| store.sum(ModType::Base, stat, ctx, sink).max(0.0);
        let worn = [&base.body_def, &base.helmet_def, &base.gloves_def, &base.boots_def, &base.shield_def];
        let mut pools = Self {
            gear: [
                worn.map(|slot| slot.armour),
                worn.map(|slot| slot.evasion),
                worn.map(|slot| slot.energy_shield),
                [0.0; 5],
            ],
            global: [
                base.other_def.armour + rate(s.armour),
                base_evasion + base.other_def.evasion + rate(s.evasion),
                base.other_def.energy_shield + rate(s.energy_shield),
                0.0,
            ],
            fixed: [0.0; 4],
        };
        let to_evasion = rate(s.armour_convert_to_evasion).min(100.0);
        pools.shift(Self::ARMOUR, Some(Self::EVASION), to_evasion, to_evasion);
        let configured = rate(s.evasion_convert_to_armour).min(100.0);
        let to_armour = if sources.evasion_becomes_armour { 100.0 } else { configured };
        pools.shift(Self::EVASION, Some(Self::ARMOUR), to_armour, to_armour + rate(s.eva_as_extra_armour));
        if sources.energy_shield_becomes_mana {
            pools.shift(Self::ENERGY_SHIELD, None, 100.0, 0.0);
        }
        let from_life = [
            (Self::ARMOUR, rate(s.life_convert_to_armour).min(100.0) + rate(s.life_gain_as_armour)),
            (Self::ENERGY_SHIELD, rate(s.life_convert_to_es).min(100.0) + rate(s.life_gain_as_es)),
            (Self::WARD, rate(s.life_gain_as_ward)),
        ];
        for (pool, percent) in from_life {
            pools.global[pool] += (sources.life * percent / 100.0).round();
        }
        for (pool, percent) in [(Self::ARMOUR, rate(s.mana_gain_as_armour)), (Self::ENERGY_SHIELD, rate(s.mana_gain_as_es))] {
            pools.global[pool] += (sources.mana * percent / 100.0).round();
            pools.fixed[pool] += (sources.fixed_mana * percent / 100.0).round();
        }
        pools
    }

    fn shift(&mut self, from: usize, to: Option<usize>, lost: f64, gained: f64) {
        let left = 1.0 - lost / 100.0;
        for slot in 0..5 {
            if let Some(to) = to {
                self.gear[to][slot] += self.gear[from][slot] * gained / 100.0;
            }
            self.gear[from][slot] *= left;
        }
        if let Some(to) = to {
            self.global[to] += self.global[from] * gained / 100.0;
        }
        self.global[from] *= left;
    }
}

const RUTHLESS_BLOW_SHARE: f64 = 0.33;
const RESIST_FLOOR: f64 = -200.0;

pub(crate) fn set_worn_defences(ctx: &mut EvalContext, s: &redux_mods::WellKnownStats, worn: [SlotDefence; 5]) {
    let [body, helmet, gloves, boots, shield] = worn;
    ctx.set_stat_value(s.armour_on_body, body.armour);
    ctx.set_stat_value(s.evasion_on_body, body.evasion);
    ctx.set_stat_value(s.armour_and_evasion_on_body, body.armour + body.evasion);
    ctx.set_stat_value(s.es_on_body, body.energy_shield);
    ctx.set_stat_value(s.armour_on_helmet, helmet.armour);
    ctx.set_stat_value(s.lowest_defence_on_helmet, helmet.armour.min(helmet.evasion));
    ctx.set_stat_value(s.lowest_defence_on_boots, boots.armour.min(boots.evasion));
    ctx.set_stat_value(s.evasion_on_helmet, helmet.evasion);
    ctx.set_stat_value(s.es_on_helmet, helmet.energy_shield);
    ctx.set_stat_value(s.armour_on_gloves, gloves.armour);
    ctx.set_stat_value(s.evasion_on_gloves, gloves.evasion);
    ctx.set_stat_value(s.es_on_gloves, gloves.energy_shield);
    ctx.set_stat_value(s.armour_on_boots, boots.armour);
    ctx.set_stat_value(s.evasion_on_boots, boots.evasion);
    ctx.set_stat_value(s.es_on_boots, boots.energy_shield);
    ctx.set_stat_value(s.armour_on_shield, shield.armour);
    ctx.set_stat_value(s.evasion_on_shield, shield.evasion);
    ctx.set_stat_value(s.es_on_shield, shield.energy_shield);
    ctx.set_stat_value(s.armour_on_all, worn.iter().map(|d| d.armour).sum());
    ctx.set_stat_value(s.evasion_on_all, worn.iter().map(|d| d.evasion).sum());
    ctx.set_stat_value(s.es_on_all, worn.iter().map(|d| d.energy_shield).sum());
    ctx.set_stat_value(
        s.armour_plus_evasion_on_shield,
        shield.armour + shield.evasion,
    );
}

fn chaos_resistance<B: BreakdownSink>(
    store: &LayeredModStore,
    base: &CalcedBase,
    ctx: &EvalContext,
    sink: &mut B,
) -> (f64, f64) {
    let (r, s) = (&base.rules, &base.stats);
    let cap = store
        .override_val(s.chaos_resist_max, ctx, sink)
        .unwrap_or((r.default_resist_cap + store.sum(ModType::Base, s.chaos_resist_max, ctx, sink)).min(r.hard_resist_cap));
    let flat = base.chaos_resist_penalty + store.sum(ModType::Base, s.chaos_resist, ctx, sink);
    let doubled = if store.flag(s.chaos_res_doubled, ctx) { 2.0 } else { 1.0 };
    let scale = (1.0 + store.sum(ModType::Inc, s.chaos_resist, ctx, sink) / 100.0) * store.more(s.chaos_resist, ctx, sink);
    let total = store.override_val(s.chaos_resist, ctx, sink).unwrap_or(flat * scale.max(0.0) * doubled).trunc();
    (total.clamp(RESIST_FLOOR, cap), (total - cap).max(0.0))
}

fn accuracy_versus_enemy<B: BreakdownSink>(
    store: &redux_mods::LayeredModStore,
    s: &redux_mods::WellKnownStats,
    level_and_dexterity: f64,
    ctx: &EvalContext,
    sink: &mut B,
) -> f64 {
    let base = level_and_dexterity
        + store.sum(ModType::Base, s.accuracy, ctx, sink)
        + store.sum(ModType::Base, s.accuracy_vs_enemy, ctx, sink);
    let inc = store.sum(ModType::Inc, s.accuracy, ctx, sink) + store.sum(ModType::Inc, s.accuracy_vs_enemy, ctx, sink);
    let more = store.more(s.accuracy, ctx, sink) * store.more(s.accuracy_vs_enemy, ctx, sink);
    (base * (1.0 + inc / 100.0) * more).floor().max(0.0)
}

fn accuracy_at_range<B: BreakdownSink>(
    store: &redux_mods::LayeredModStore,
    s: &redux_mods::WellKnownStats,
    ctx: &EvalContext,
    distance: f64,
    sink: &mut B,
) -> f64 {
    const FALLOFF_START: f64 = 20.0;
    const FALLOFF_END: f64 = 90.0;
    let distance = distance.clamp(FALLOFF_START, FALLOFF_END);
    let effect = (1.0 + store.sum(ModType::Inc, s.accuracy_penalty, ctx, sink) / 100.0) * store.more(s.accuracy_penalty, ctx, sink);
    let most = (90.0 * effect).floor();
    1.0 - (distance - FALLOFF_START) / (FALLOFF_END - FALLOFF_START) * most / 100.0
}

fn whole_percent(mult: f64) -> f64 {
    (mult * 100.0).round() / 100.0
}

#[derive(Clone, Copy, PartialEq)]
enum HitPass {
    Average,
    CritOnly,
    Ancestor,
    AncestorCrit,
    Mirage(f64),
    MirageCrit(f64),
}

impl HitPass {
    fn only_crits(self) -> bool {
        matches!(self, HitPass::CritOnly | HitPass::AncestorCrit | HitPass::MirageCrit(_))
    }

    fn crit_half(self) -> Self {
        match self {
            HitPass::Ancestor => HitPass::AncestorCrit,
            HitPass::Mirage(share) => HitPass::MirageCrit(share),
            _ => HitPass::CritOnly,
        }
    }

    fn mirage_share(self) -> Option<f64> {
        match self {
            HitPass::Mirage(share) | HitPass::MirageCrit(share) => Some(share),
            _ => None,
        }
    }

    fn is_ancestor(self) -> bool {
        matches!(self, HitPass::Ancestor | HitPass::AncestorCrit)
    }
}

fn calculate_hand<B: BreakdownSink>(
    base: &CalcedBase,
    skill: &SkillInput,
    is_off_hand: bool,
    overlay: &[Modifier],
    pass: HitPass,
    sink: &mut B,
) -> CalcOutput {
    let s = base.stats;
    let r = base.rules;
    let conds = WellKnownConds::new();
    let store = base.mod_db.overlay(overlay);

    let mut ctx = base.ctx.clone();
    if is_off_hand {
        ctx.flags = skill.flags;
        ctx.set_condition(conds.off_hand_attack, true);
    }
    if let Some(cond) = base.main_hand_attack {
        ctx.set_condition(cond, skill.is_attack && !ctx.condition(conds.off_hand_attack));
    }
    if let Some(stacks) = skill.trauma_stacks {
        ctx.set_stat_value(s.mult_trauma, stacks.min(skill.trauma_limit));
    }
    let lvl = base.level as f64;
    ctx.set_stat_value(s.mult_level, lvl);
    for stat in [s.lightning_ground_boost_chance, s.cold_ground_boost_chance, s.fire_ground_boost_chance] {
        ctx.set_stat_value(stat, store.sum(ModType::Base, stat, &ctx, sink).min(100.0));
    }
    ctx.set_stat_value(s.light_radius_inc, store.sum(ModType::Inc, s.light_radius, &ctx, sink).max(0.0));
    let mut worn = [base.body_def, base.helmet_def, base.gloves_def, base.boots_def, base.shield_def];
    for (worn, given) in worn.iter_mut().zip(base.es_given_as_life) {
        worn.energy_shield += given;
    }
    set_worn_defences(&mut ctx, &s, worn);

    let charges = count_charges(&store, &s, &base.combat, &ctx, sink);
    charges.compare_stats(&s, &mut ctx);
    let ChargeCounts {
        power: [power_charges, p_min, p_max],
        frenzy: [frenzy_charges, f_min, f_max],
        endurance: [endurance_charges, e_min, e_max],
    } = charges;
    let converts_to_affliction = store.flag(s.frenzy_to_affliction, &ctx);
    let (affliction_charges, frenzy_charges) = if converts_to_affliction {
        let kept = if store.flag(s.count_max_frenzy_charges, &ctx) { f_max } else { 0.0 };
        (if base.combat.use_frenzy_charges { frenzy_charges } else { 0.0 }, kept)
    } else {
        (0.0, frenzy_charges)
    };
    let affliction_more = 1.0 + AFFLICTION_AILMENT_DAMAGE * affliction_charges / 100.0;
    let converts_to_brutal = store.flag(s.endurance_to_brutal, &ctx);
    let uses_brutal = converts_to_brutal && base.combat.use_endurance_charges;
    let brutal_charges = if uses_brutal { endurance_charges } else { 0.0 };
    let endurance_charges = if converts_to_brutal && !store.flag(s.count_max_endurance_charges, &ctx) {
        0.0
    } else {
        endurance_charges
    };
    let max_rage = ((30.0 + store.sum(ModType::Base, s.rage_max, &ctx, sink))
        * (1.0 + store.sum(ModType::Inc, s.rage_max, &ctx, sink) / 100.0)
        * store.more(s.rage_max, &ctx, sink))
    .max(0.0);
    if let Some(cond) = base.mana_burn_possible {
        ctx.set_condition(cond, true);
    }
    let mut gains_rage = store.flag(s.can_gain_rage, &ctx) || store.sum(ModType::Base, s.rage_regen, &ctx, sink) > 0.0;
    if !gains_rage {
        let before = ctx.stat_value(s.str_stat);
        let strength = store.calc_value(s.str_stat, base.base_str, &ctx, &mut NoopBreakdown).round();
        ctx.set_stat_value(s.str_stat, strength);
        gains_rage = store.flag(s.can_gain_rage, &ctx);
        ctx.set_stat_value(s.str_stat, before);
    }
    let min_rage = store.sum(ModType::Base, s.minimum_rage, &ctx, sink).clamp(0.0, max_rage);
    let mut rage_stacks = if !gains_rage {
        0.0
    } else if base.combat.rage_stacks > 0.0 {
        base.combat.rage_stacks.clamp(min_rage, max_rage)
    } else if base.combat.use_rage {
        max_rage
    } else {
        min_rage
    };
    let rage_effect_mult =
        (1.0 + store.sum(ModType::Inc, s.rage_effect, &ctx, sink) / 100.0).max(0.0) * store.more(s.rage_effect, &ctx, sink);
    let mut rage_effect_stacks =
        store.override_val(s.rage_effect, &ctx, sink).unwrap_or_else(|| (rage_stacks * rage_effect_mult + 1e-9).floor());
    let tailwind_stacks = if base.game == Game::Poe2 {
        if base.combat.tailwind_stacks > 0.0 {
            base.combat.tailwind_stacks
        } else if ctx.condition(conds.tailwind) {
            10.0
        } else {
            0.0
        }
    } else {
        0.0
    };
    let max_fortification = (20.0 + store.sum(ModType::Base, s.max_fortification, &ctx, sink)).max(0.0);
    let least_fortification = store.sum(ModType::Base, s.min_fortification, &ctx, sink).clamp(0.0, max_fortification);
    let flagged = |flag: Option<redux_mods::StatId>| flag.is_some_and(|flag| store.flag(flag, &ctx));
    let is_fortified = ctx.condition(conds.fortified) || flagged(base.fortified_flag);
    let fortification = if !is_fortified && least_fortification <= 0.0 {
        0.0
    } else if let Some(stacks) = base.combat.override_fortification {
        stacks.clamp(0.0, max_fortification)
    } else if is_fortified || store.flag(s.always_max_fortification, &ctx) || flagged(base.has_max_fortification) {
        max_fortification
    } else {
        least_fortification
    };
    if B::RECORDS && base.game == Game::Poe1 && (is_fortified || least_fortification > 0.0) {
        let least = if flagged(base.has_max_fortification) { max_fortification } else { least_fortification };
        sink.outputs([("StepMostFortification", max_fortification), ("StepLeastFortification", least), ("StepFortification", fortification)]);
    }
    if fortification > 0.0 {
        ctx.set_condition(conds.fortified, true);
    }
    let fort_above_20 = (fortification - 20.0).max(0.0);
    let withered_cap = match base.game {
        Game::Poe1 => 15.0,
        Game::Poe2 => 10.0,
    };
    let withered_stacks = if base.combat.withered_stacks > 0.0 {
        base.combat.withered_stacks.min(withered_cap)
    } else if ctx.condition(conds.enemy_withered) {
        withered_cap
    } else {
        0.0
    };

    ctx.set_stat_value(s.mult_power_charge, power_charges);
    ctx.set_stat_value(s.mult_power_charge_max, p_max);
    let removable_power = (power_charges - p_min).max(0.0);
    let extra_power = if removable_power > 0.0 {
        store.sum(ModType::Base, s.extra_consumable_power_charges, &ctx, sink)
    } else {
        0.0
    };
    ctx.set_stat_value(s.mult_removable_power, removable_power + extra_power);
    if let Some(stat) = base.chill_multiplier.filter(|_| base.game == Game::Poe2 && ctx.condition(conds.enemy_chilled)) {
        ctx.set_stat_value(stat, enemy_chill_poe2(base, &store, &ctx, sink));
    }
    ctx.set_stat_value(s.mult_removable_frenzy, (frenzy_charges - f_min).max(0.0));
    ctx.set_stat_value(s.mult_removable_endurance, (endurance_charges - e_min).max(0.0));
    ctx.set_stat_value(
        s.mult_removable_total,
        power_charges + frenzy_charges + endurance_charges - p_min - f_min - e_min,
    );
    ctx.set_stat_value(s.mult_frenzy_charge, frenzy_charges);
    ctx.set_stat_value(s.mult_endurance_charge, endurance_charges);
    ctx.set_stat_value(s.mult_total_charges, power_charges + frenzy_charges + endurance_charges);
    ctx.set_stat_value(s.mult_rage, rage_stacks);
    if let Some(maximum) = base.maximum_rage.filter(|_| rage_stacks > 0.0 && rage_stacks >= max_rage) {
        ctx.set_condition(maximum, true);
    }
    ctx.set_stat_value(s.mult_rage_effect, rage_effect_stacks);
    ctx.set_stat_value(s.mult_fortification, fortification);
    ctx.set_stat_value(s.fortification_above_20, fort_above_20);
    ctx.set_stat_value(s.mult_withered, withered_stacks);
    ctx.set_stat_value(s.mult_tailwind, tailwind_stacks);
    ctx.set_stat_value(s.mult_shocked_killed_recently, base.combat.shocked_killed_recently);
    ctx.set_stat_value(s.mult_resonance, base.combat.resonance_count);
    ctx.set_stat_value(s.mult_gale_force, base.combat.gale_force);
    if let Some(stat) = base.combat.options.pierce_count {
        let most = store.sum(ModType::Base, stat, &ctx, sink)
            + match base.combat.options.pierces_all {
                Some((all, _)) if store.flag(all, &ctx) => 100.0,
                Some((_, chance)) => store.sum(ModType::Base, chance, &ctx, sink) / 100.0,
                None => 0.0,
            };
        ctx.set_stat_value(s.pierced_count, base.combat.options.pierced.min(most));
        ctx.set_stat_value(stat, most);
    }
    if let Some(forks) = base.combat.options.forks {
        let most = if store.flag(forks.cannot, &ctx) {
            0.0
        } else if store.flag(forks.once, &ctx) {
            let limit = if store.flag(forks.twice, &ctx) { 2.0 } else { 1.0 };
            store.sum(ModType::Base, forks.most, &ctx, sink).min(limit)
        } else {
            store.sum(ModType::Base, forks.chance, &ctx, sink).clamp(0.0, 100.0) / 100.0
        };
        let forked = forks.chosen.min(most.ceil());
        ctx.set_stat_value(forks.forked, forked);
        ctx.set_stat_value(forks.remaining, (most - forked).max(0.0));
    }
    if let Some((stat, chosen)) = base.combat.options.brine_charges {
        ctx.set_stat_value(stat, chosen.unwrap_or(e_max.max(0.0)));
    }
    if ctx.condition(conds.used_warcry_recently) {
        ctx.set_stat_value(
            s.mult_warcries_recently,
            base.reservation.exerting_warcry_count.max(1) as f64,
        );
    }
    if base.game == Game::Poe2 {
        let area = (1.0 + store.sum(ModType::Inc, s.presence_aoe, &ctx, sink) / 100.0).max(0.0);
        let radius = (40.0 * (area * store.more(s.presence_aoe, &ctx, sink)).sqrt()).floor();
        let distance = ctx.stat_value_opt(s.enemy_distance).unwrap_or(0.0);
        ctx.set_condition(conds.enemy_in_presence, radius >= distance);
    }
    for _ in 0..2 {
        if store.flag(s.leech_life_on_full, &ctx) && !store.flag(s.ghost_reaver, &ctx) {
            ctx.set_condition(conds.leeching, true);
            if let Some(cond) = base.leeching_life {
                ctx.set_condition(cond, true);
            }
        }
        if store.flag(s.leech_es_on_full, &ctx) {
            ctx.set_condition(conds.leeching, true);
            if let Some(cond) = base.leeching_energy_shield {
                ctx.set_condition(cond, true);
            }
        }
        // One flag can depend on another that sorts after it.
        for &(flag, cond) in base.condition_flags.iter().chain(&base.condition_flags) {
            if !ctx.condition(cond) && store.flag(flag, &ctx) {
                ctx.set_condition(cond, true);
            }
        }
    }
    let uses_totems = skill.flags.contains(ModFlags::TOTEM) && !skill.unusable;
    if uses_totems || base.reservation.has_totem {
        let limit = store.sum(ModType::Base, s.active_totem_limit, &ctx, sink)
            + store.sum(ModType::Base, s.active_ballista_limit, &ctx, sink);
        let limit = match base.game {
            Game::Poe1 => limit + 1.0,
            Game::Poe2 => store
                .override_val(s.active_totem_limit, &ctx, sink)
                .unwrap_or_else(|| limit * store.more(s.active_totem_limit, &ctx, sink)),
        };
        let configured = base.combat.override_totems_summoned.filter(|_| base.game == Game::Poe1);
        let configured = configured.or_else(|| store.override_val(s.totems_summoned, &ctx, sink));
        let highest = configured.unwrap_or(limit.max(base.reservation.totem_limit));
        let uses_totems = uses_totems && !skill.uses_mortar_limit;
        ctx.set_stat_value(s.active_totem_limit, limit);
        ctx.set_stat_value(s.totems_near_enemy, highest);
        ctx.set_stat_value(s.totems_summoned, if uses_totems { configured.unwrap_or(limit) } else { highest });
    }
    ctx.set_stat_value(s.mult_auras_heralds, base.reservation.aura_herald_count as f64);
    ctx.set_stat_value(s.mult_heralds, base.reservation.herald_count as f64);
    if rage_stacks > 0.0 && store.flag(s.intimidate_while_rage, &ctx) {
        ctx.set_condition(conds.enemy_intimidated, true);
    }
    let ele_ailments = [
        conds.enemy_ignited,
        conds.enemy_chilled,
        conds.enemy_frozen,
        conds.enemy_shocked,
        conds.enemy_scorched,
        conds.enemy_brittle,
        conds.enemy_sapped,
    ]
    .into_iter()
    .filter(|&c| ctx.condition(c))
    .count() as f64;
    let all_ailments = ele_ailments
        + [conds.enemy_bleeding, conds.enemy_poisoned]
            .into_iter()
            .filter(|&c| ctx.condition(c))
            .count() as f64;
    let slows_enemy = [s.enemy_temporal_chains, s.enemy_action_speed, s.enemy_movement_speed]
        .into_iter()
        .any(|stat| store.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown) < 0.0);
    let slowed_by_effect = slows_enemy || ctx.condition(conds.enemy_chilled) || ctx.condition(conds.enemy_maimed);
    if let Some(slowed) = base.enemy_slowed.filter(|_| slowed_by_effect) {
        ctx.set_condition(slowed, true);
    }
    ctx.set_stat_value(s.mult_ele_ailments_on_enemy, ele_ailments);
    ctx.set_stat_value(s.mult_ailments_on_enemy, all_ailments);
    if all_ailments > 0.0 {
        ctx.set_condition(conds.enemy_has_ailment, true);
    }

    let omni_enabled = store.flag(s.omni_enabled, &ctx);
    let (str_val, dex_val, int_val) = if omni_enabled {
        let attributes = [s.str_stat, s.dex_stat, s.int_stat];
        let mut converted = |ty: ModType| {
            let total: f64 = attributes.iter().map(|stat| store.sum(ty, *stat, &ctx, sink)).sum();
            total - store.sum(ty, s.attribute_overlap, &ctx, sink)
        };
        let gained = converted(ModType::Base);
        let increased = converted(ModType::Inc);
        ctx.set_stat_value(s.omni, (gained * (1.0 + increased / 100.0)).round().max(0.0));
        (base.base_str, base.base_dex, base.base_int)
    } else {
        let attributes = |ctx: &redux_mods::EvalContext, sink: &mut B| {
            [(s.str_stat, base.base_str), (s.dex_stat, base.base_dex), (s.int_stat, base.base_int)]
                .map(|(stat, flat)| store.calc_value(stat, flat, ctx, sink).round().max(0.0))
        };
        // An attribute bonus can depend on which attribute is higher, so the order needs a first pass.
        let first = attributes(&ctx, sink);
        for &(order, cond) in &base.attribute_conds {
            ctx.set_condition(cond, order.holds(first));
        }
        let [sv, dv, iv] = attributes(&ctx, sink);
        (sv, dv, iv)
    };
    ctx.set_stat_value(s.str_stat, str_val);
    ctx.set_stat_value(s.dex_stat, dex_val);
    ctx.set_stat_value(s.int_stat, int_val);
    if base.game == Game::Poe1 {
        const BASE_LEECH_RATE: f64 = 20.0;
        let leech_rate = store.calc_value(s.max_life_leech_rate, BASE_LEECH_RATE, &ctx, sink);
        ctx.set_stat_value(s.max_life_leech_rate_pct, leech_rate);
        if B::RECORDS {
            sink.outputs([("MaxLifeLeechRatePercent", leech_rate)]);
        }
    }
    ctx.set_stat_value(s.total_attr, str_val + dex_val + int_val);
    ctx.set_stat_value(s.lowest_attr, str_val.min(dex_val).min(int_val));
    for &(order, cond) in &base.attribute_conds {
        ctx.set_condition(cond, order.holds([str_val, dex_val, int_val]));
    }
    for &(flag, cond) in &base.condition_flags {
        if !ctx.condition(cond) && store.flag(flag, &ctx) {
            ctx.set_condition(cond, true);
        }
    }

    let ci = store.flag(s.chaos_inoculation, &ctx);
    if ci {
        ctx.set_condition(conds.full_life, true);
    }
    let blood_magic = store.flag(s.blood_magic, &ctx);
    let eldritch_battery = store.flag(s.eldritch_battery, &ctx);
    let iron_reflexes = store.flag(s.iron_reflexes, &ctx);
    let resolute_technique = store.flag(s.resolute_technique, &ctx);
    let crit_recently = skill.crit_recently.filter(|_| skill.base_crit_chance > 0.0 && !resolute_technique && !store.flag(s.never_crit, &ctx));
    let elemental_overload = store.flag(s.elemental_overload, &ctx) || {
        let mut after_crit = ctx.clone();
        if let Some(cond) = crit_recently {
            after_crit.set_condition(cond, true);
        }
        store.flag(s.elemental_overload, &after_crit)
    };
    let glancing_blows = store.flag(s.glancing_blows, &ctx);
    let no_attr_bonuses = store.flag(s.no_attribute_bonuses, &ctx);
    let no_str_bonuses = no_attr_bonuses || store.flag(s.no_str_bonuses, &ctx);
    let no_dex_bonuses = no_attr_bonuses || store.flag(s.no_dex_bonuses, &ctx);
    let no_int_bonuses = no_attr_bonuses || store.flag(s.no_int_bonuses, &ctx);
    let no_str_life = no_str_bonuses || store.flag(s.no_str_bonus_to_life, &ctx);
    let no_int_mana = no_int_bonuses || store.flag(s.no_int_bonus_to_mana, &ctx);
    let unscoped = EvalContext { flags: ModFlags::empty(), keyword_flags: redux_mods::KeywordFlags::empty(), ..ctx.clone() };
    let always_onslaught = ctx.condition(conds.onslaught);
    let mut has_onslaught = always_onslaught || store.flag(s.onslaught_flag, &unscoped);
    if has_onslaught {
        ctx.set_condition(conds.onslaught, true);
    }
    let has_arcane_surge = ctx.condition(conds.arcane_surge) || store.flag(s.arcane_surge_flag, &ctx);
    if has_arcane_surge && base.game == Game::Poe2 {
        ctx.set_condition(conds.arcane_surge, true);
    }
    let has_adrenaline = ctx.condition(conds.adrenaline);
    let has_unholy_might = ctx.condition(conds.unholy_might) || store.flag(s.unholy_might_flag, &unscoped);
    if has_unholy_might {
        ctx.set_condition(conds.unholy_might, true);
    }
    let has_poe1_tailwind = base.game == Game::Poe1 && ctx.condition(conds.tailwind);

    let attribute_bonus_mult = if store.flag(s.doubled_attribute_bonuses, &ctx) { 2.0 } else { 1.0 };
    let str_life_bonus = if no_str_life {
        0.0
    } else {
        let halved = if store.flag(s.halves_life_from_strength, &ctx) { 0.5 } else { 1.0 };
        (str_val * r.life_per_str * halved * attribute_bonus_mult).floor()
    };
    if base.game == Game::Poe2 {
        ctx.set_stat_value(s.chaos_resist, chaos_resistance(&store, base, &ctx, sink).0);
    }
    let life_conv_es_pct = store
        .sum(ModType::Base, s.life_convert_to_es, &ctx, sink)
        .clamp(0.0, 100.0);
    let life_converted_pct =
        (life_conv_es_pct + store.sum(ModType::Base, s.life_convert_to_armour, &ctx, sink)).clamp(0.0, 100.0);
    let life_base_raw = r.life_base
        + r.life_per_level * lvl
        + str_life_bonus
        + store.sum(ModType::Base, s.life, &ctx, sink);
    let life_inc = store.sum(ModType::Inc, s.life, &ctx, sink);
    let life_more = store.more(s.life, &ctx, sink);
    let life_before_ci = if let Some(fixed) = store.override_val(s.life, &ctx, sink).filter(|_| !ci) {
        fixed
    } else {
        (life_base_raw * (1.0 - life_converted_pct / 100.0) * (1.0 + life_inc / 100.0).max(0.0) * life_more)
            .round()
    };
    let life = if ci { 1.0 } else { life_before_ci };

    let extra_life_res_pct = store.sum(ModType::Base, s.extra_life_reserved, &ctx, sink).max(0.0);
    let life_reserved_total = base.reservation.life_reserved_pct + extra_life_res_pct;
    let life_reserved = (base.reservation.life_reserved_flat + (life * life_reserved_total / 100.0).ceil()).max(0.0);
    let life_unreserved = life - life_reserved;
    ctx.set_stat_value(s.life_reserved, life_reserved.min(life));

    let gear_es_raw = base.body_def.energy_shield
        + base.helmet_def.energy_shield
        + base.gloves_def.energy_shield
        + base.boots_def.energy_shield
        + base.shield_def.energy_shield
        + base.other_def.energy_shield
        + store.sum(ModType::Base, s.energy_shield, &ctx, sink);

    let int_mana_bonus = if no_int_mana {
        0.0
    } else {
        (int_val * r.mana_per_int * attribute_bonus_mult).floor()
    };
    let eb_mana_base = if eldritch_battery && base.game == Game::Poe2 {
        gear_es_raw
    } else {
        0.0
    };
    ctx.set_stat_value(s.life, life);
    let mana_base_raw = r.mana_base
        + r.mana_per_level * lvl
        + int_mana_bonus
        + eb_mana_base
        + store.sum(ModType::Base, s.mana, &ctx, sink);
    let mana_inc = store.sum(ModType::Inc, s.mana, &ctx, sink);
    let mana_more = store.more(s.mana, &ctx, sink);
    let fixed_mana = if eldritch_battery && base.game == Game::Poe2 {
        store.sum(ModType::Base, s.energy_shield_total, &ctx, sink)
    } else {
        0.0
    };
    let mana = if blood_magic {
        0.0
    } else if let Some(ov) = store.override_val(s.mana, &ctx, sink) {
        ov.round()
    } else {
        let left = 1.0 - store.sum(ModType::Base, s.mana_convert_to_armour, &ctx, sink) / 100.0;
        (mana_base_raw * (1.0 + mana_inc / 100.0).max(0.0) * mana_more * left + fixed_mana).round()
    };

    let extra_mana_res_pct = store.sum(ModType::Base, s.extra_mana_reserved, &ctx, sink).max(0.0);
    let mana_reservations = if blood_magic || mana <= 0.0 {
        0.0
    } else {
        let total_pct = base.reservation.mana_reserved_pct + extra_mana_res_pct;
        base.reservation.mana_reserved_flat + (mana * total_pct / 100.0).ceil()
    };
    let mana_reserved = mana_reservations.clamp(0.0, mana.max(0.0));
    if let Some(cond) = base.mana_burn_possible {
        let burns = mana > mana_reservations && store.sum(ModType::Base, s.tinctures_no_mana_burn, &ctx, sink) < 100.0;
        let applies = burns || store.flag(s.weeping_wounds_tinctures, &ctx);
        ctx.set_condition(cond, applies);
        if let Some(active) = base.tincture_needs_mana_burn.filter(|_| !applies) {
            ctx.set_condition(active, false);
        }
        let still_gains_rage = store.flag(s.can_gain_rage, &ctx) || store.sum(ModType::Base, s.rage_regen, &ctx, sink) > 0.0;
        if gains_rage && !still_gains_rage {
            gains_rage = false;
            (rage_stacks, rage_effect_stacks) = (0.0, 0.0);
            ctx.set_stat_value(s.mult_rage, 0.0);
            ctx.set_stat_value(s.mult_rage_effect, 0.0);
            if let Some(maximum) = base.maximum_rage {
                ctx.set_condition(maximum, false);
            }
        }
    }
    ctx.set_stat_value(s.mana_reserved, mana_reserved);

    let mana_unreserved = (mana - mana_reserved).max(0.0);
    let shield_blk_inc = store.sum(ModType::Inc, s.block_from_shield, &ctx, sink);
    let base_shield_blk = if base.gear_block > 0.0 {
        store
            .override_val(s.shield_base_block_override, &ctx, sink)
            .unwrap_or(base.gear_block)
    } else {
        base.gear_block
    };
    let shield_block = (base.gear_block * (1.0 + shield_blk_inc / 100.0).max(0.0)).floor();
    let eff_gear_block = (base_shield_blk * (1.0 + shield_blk_inc / 100.0).max(0.0)).floor();
    let base_block_cap = if base.game == Game::Poe2 { 50.0 } else { 75.0 };
    let block_cap = store
        .override_val(s.block_chance_max, &ctx, sink)
        .unwrap_or_else(|| base_block_cap + store.sum(ModType::Base, s.block_chance_max, &ctx, sink))
        .clamp(0.0, 90.0);
    let mana_held = mana_unreserved / mana.max(1.0) * store.override_val(s.mana_held_percent, &ctx, sink).unwrap_or(100.0);
    let block_from_mana =
        store.sum(ModType::Base, s.block_per_ten_pct_mana, &ctx, sink) * (mana_held / 10.0).floor();
    let spell_block_cap = if store.flag(s.spell_block_max_is_block_max, &ctx) {
        block_cap
    } else if base.game == Game::Poe2 {
        let shared = store.override_val(s.block_chance_max, &ctx, sink);
        let added = [s.spell_block_chance_max, s.block_chance_max].map(|stat| store.sum(ModType::Base, stat, &ctx, sink));
        shared.unwrap_or(base_block_cap + added.iter().sum::<f64>()).clamp(0.0, 90.0)
    } else {
        (75.0 + store.sum(ModType::Base, s.spell_block_chance_max, &ctx, sink)).clamp(0.0, 90.0)
    };
    let lucky_block = store.flag(s.block_is_lucky, &ctx);
    let block_per_5_shield = store.sum(ModType::Base, s.block_per_5_shield_block, &ctx, sink);
    let block_mastery_bonus = if base.gear_block > 0.0 && block_per_5_shield > 0.0 {
        (shield_block / 5.0).floor() * block_per_5_shield
    } else {
        0.0
    };
    let doubled_block = base.doubled_dual_wield_block.is_some_and(|c| ctx.condition(c));
    let inherent_block = match (base.game, base.combat.dual_wielding, doubled_block) {
        (Game::Poe1, true, _) if store.flag(s.no_inherent_block, &ctx) => 0.0,
        (Game::Poe1, true, true) => 40.0,
        (Game::Poe1, true, false) => 20.0,
        _ => 0.0,
    };
    let raw_block = store.calc_value(
        s.block_chance,
        eff_gear_block + block_mastery_bonus + inherent_block + block_from_mana,
        &ctx,
        sink,
    );
    let raw_block = raw_block.round();
    let uncapped_block = if store.flag(s.max_block_if_not_blocked, &ctx) {
        block_cap
    } else if glancing_blows {
        raw_block * 2.0
    } else {
        raw_block
    };
    let blocks_attacks = !store.flag(s.cannot_block_attacks, &ctx);
    let base_block = if blocks_attacks { uncapped_block.clamp(0.0, block_cap) } else { 0.0 };
    let block_overcap = (uncapped_block - block_cap).max(0.0);
    let luck_rolls = if store.flag(s.extreme_luck, &ctx) { 3 } else { 2 };
    let median_luck = store.flag(s.unexciting, &ctx);
    let rolled_block = |chance: f64, lucky: bool, unlucky: bool| {
        let p = chance / 100.0;
        let rolled = match (lucky, unlucky) {
            (true, true) | (false, false) => p,
            _ if median_luck => 3.0 * p.powi(2) - 2.0 * p.powi(3),
            (true, false) => 1.0 - (1.0 - p).powi(luck_rolls),
            (false, true) => p.powi(luck_rolls),
        };
        rolled * 100.0
    };
    let unlucky_block = store.flag(s.block_unlucky, &ctx);
    let spell_lucky = store.flag(s.spell_block_lucky, &ctx) || (base.game == Game::Poe2 && lucky_block);
    let spell_unlucky = store.flag(s.spell_block_unlucky, &ctx);
    let block_chance = rolled_block(base_block, lucky_block, unlucky_block);
    let block_scale = (1.0 + store.sum(ModType::Inc, s.block_chance, &ctx, sink) / 100.0) * store.more(s.block_chance, &ctx, sink);
    let extra_projectile_block =
        if blocks_attacks { store.sum(ModType::Base, s.projectile_block, &ctx, sink) * block_scale } else { 0.0 };
    let raw_projectile_block = (base_block + extra_projectile_block).clamp(0.0, block_cap.max(base_block));
    let projectile_block_chance = rolled_block(raw_projectile_block, lucky_block, unlucky_block);
    ctx.set_stat_value(s.block_chance, base_block);
    ctx.set_stat_value(s.block_overcap, block_overcap);
    let vc_mult = store.sum(ModType::Base, s.versatile_combatant, &ctx, sink);
    let sblk_per_5 = store.sum(ModType::Base, s.spell_block_per_5_block, &ctx, sink);
    let sblk_from_atk = block_overcap * vc_mult
        + if base_block > 0.0 && sblk_per_5 > 0.0 {
            (base_block / 5.0).floor() * sblk_per_5
        } else {
            0.0
        };
    let raw_spell_block =
        ((sblk_from_atk + store.sum(ModType::Base, s.spell_block_chance, &ctx, sink)) * block_scale).round();
    let base_spell_block = if store.flag(s.cannot_block_spells, &ctx) {
        0.0
    } else if store.flag(s.max_spell_block_if_not_blocked, &ctx) {
        spell_block_cap
    } else if store.flag(s.spell_block_is_block, &ctx) {
        base_block
    } else {
        (if glancing_blows { raw_spell_block * 2.0 } else { raw_spell_block }).clamp(0.0, spell_block_cap)
    };
    let spell_block_overcap = if store.flag(s.max_spell_block_if_not_blocked, &ctx) {
        0.0
    } else if store.flag(s.spell_block_is_block, &ctx) {
        block_overcap
    } else {
        (raw_spell_block - spell_block_cap).max(0.0)
    };
    ctx.set_stat_value(s.spell_block_chance, base_spell_block);
    let es_spell_block_inc = if store.flag(s.es_inc_by_spell_block, &ctx) {
        base_spell_block
    } else {
        0.0
    };
    let int_es_inc = if no_int_bonuses || store.flag(s.no_int_bonus_to_es, &ctx) { 0.0 } else { (int_val * r.es_inc_per_int).floor() };
    let es_inc_global = store.sum(ModType::Inc, s.energy_shield, &ctx, sink) + es_spell_block_inc + int_es_inc;
    let es_resist_inc = if store.flag(s.es_by_uncapped_cold, &ctx) {
        let scale = (1.0 + store.sum(ModType::Inc, s.cold_resist, &ctx, sink) / 100.0) * store.more(s.cold_resist, &ctx, sink);
        let from_fire = if store.flag(s.coal_stoker, &ctx) {
            let own = store.sum(ModType::Base, s.fire_resist, &ctx, sink);
            0.5 * (own - store.sum(ModType::Base, s.shared_elemental_resist, &ctx, sink))
        } else {
            0.0
        };
        (base.resist_penalty + from_fire + store.sum(ModType::Base, s.cold_resist, &ctx, sink)) * scale.max(0.0)
    } else if store.flag(s.es_by_chaos, &ctx) {
        chaos_resistance(&store, base, &ctx, sink).0
    } else {
        0.0
    };
    let es_inc_global = es_inc_global + es_resist_inc;
    let es_more = store.more(s.energy_shield, &ctx, sink);

    let mana_gain_es_pct = store.sum(ModType::Base, s.mana_gain_as_es, &ctx, sink).max(0.0);
    let es_from_mana = if mana_gain_es_pct > 0.0 && !blood_magic {
        let base_conv = mana_base_raw * mana_gain_es_pct / 100.0;
        base_conv * (1.0 + (mana_inc + es_inc_global) / 100.0).max(0.0) * mana_more * es_more
    } else {
        0.0
    };

    let life_gain_es_pct =
        (store.sum(ModType::Base, s.life_gain_as_es, &ctx, sink) + life_conv_es_pct).max(0.0);
    let es_from_life = if life_gain_es_pct > 0.0 {
        if ci {
            1.0
        } else {
            let base_conv = life_base_raw * life_gain_es_pct / 100.0;
            base_conv * (1.0 + (life_inc + es_inc_global) / 100.0).max(0.0) * life_more * es_more
        }
    } else {
        0.0
    };

    let es_to_ward = store.flag(s.es_to_ward, &ctx);
    let es_flat_global =
        base.other_def.energy_shield + store.sum(ModType::Base, s.energy_shield, &ctx, sink);
    let es_slot_total = |val: f64, slot_stat: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
        if val <= 0.0 {
            return 0.0;
        }
        let slot_inc = slot_stat.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
        if es_to_ward {
            return val * es_more;
        }
        val * ((1.0 + (es_inc_global + slot_inc) / 100.0).max(0.0) * es_more)
    };
    let raw_energy_shield = (es_slot_total(base.helmet_def.energy_shield, Some(s.es_from_helmet), sink)
        + es_slot_total(base.gloves_def.energy_shield, Some(s.es_from_gloves), sink)
        + es_slot_total(base.boots_def.energy_shield, Some(s.es_from_boots), sink)
        + es_slot_total(base.body_def.energy_shield, Some(s.es_from_body), sink)
        + es_slot_total(base.shield_def.energy_shield, Some(s.es_from_shield), sink)
        + es_slot_total(es_flat_global, None, sink)
        + es_from_mana
        + es_from_life
        + store.sum(ModType::Base, s.energy_shield_total, &ctx, sink))
    .round();

    let defence_pools = |sink: &mut B, ctx: &EvalContext| {
        let sources = DefenceSources {
            life: if ci { 1.0 } else { life_base_raw },
            mana: if blood_magic { 0.0 } else { mana_base_raw },
            fixed_mana: if blood_magic { 0.0 } else { fixed_mana },
            energy_shield_becomes_mana: eldritch_battery,
            evasion_becomes_armour: iron_reflexes,
        };
        DefencePools::poe2(base, &store, &s, ctx, r.base_evasion, &sources, sink)
    };
    let raw_energy_shield = if base.game == Game::Poe2 {
        let pools = defence_pools(sink, &ctx);
        let gear: f64 = [s.es_from_body, s.es_from_helmet, s.es_from_gloves, s.es_from_boots, s.es_from_shield]
            .into_iter()
            .zip(pools.gear[DefencePools::ENERGY_SHIELD])
            .map(|(stat, value)| es_slot_total(value, Some(stat), sink) * store.more(stat, &ctx, sink))
            .sum();
        if B::RECORDS {
            sink.outputs([("StepEnergyShieldConverted", pools.global[DefencePools::ENERGY_SHIELD] - es_flat_global)]);
        }
        let total = gear
            + es_slot_total(pools.global[DefencePools::ENERGY_SHIELD], None, sink)
            + pools.fixed[DefencePools::ENERGY_SHIELD]
            + if eldritch_battery { 0.0 } else { store.sum(ModType::Base, s.energy_shield_total, &ctx, sink) };
        store.override_val(s.energy_shield, &ctx, sink).unwrap_or(total).max(0.0).round()
    } else {
        if B::RECORDS {
            sink.outputs([("StepEnergyShieldConverted", es_from_mana + es_from_life)]);
        }
        raw_energy_shield
    };

    let es_equal_life_pct = store.sum(ModType::Base, s.es_equal_to_life_pct, &ctx, sink);
    let energy_shield = if es_equal_life_pct > 0.0 {
        (life * (es_equal_life_pct / 100.0)).ceil()
    } else {
        raw_energy_shield
    };
    let energy_shield = if store.flag(s.no_es, &ctx) { 0.0 } else { energy_shield };

    ctx.set_stat_value(s.life, life);
    ctx.set_stat_value(s.mana, mana);
    ctx.set_stat_value(s.energy_shield, energy_shield);
    if let Some(missing) = base.combat.options.missing_energy_shield {
        ctx.set_stat_value(missing.amount, energy_shield * (1.0 - missing.held_percent / 100.0));
    }

    ctx.set_stat_value(s.life_unreserved, life_unreserved);
    if life > 0.0 {
        let shown = match base.reservation.main_skill_life {
            Some((pct, flat)) => (pct + flat / life * 100.0).floor(),
            None => life_reserved / life * 100.0,
        };
        ctx.set_stat_value(s.life_reserved_pct, shown.min(100.0));
    }
    if mana > 0.0 {
        ctx.set_stat_value(s.mana_reserved_pct, mana_reserved / mana * 100.0);
    }
    ctx.set_stat_value(s.mana_unreserved, mana_unreserved);
    let mana_held = store.override_val(s.mana_held_percent, &ctx, sink).unwrap_or(100.0);
    ctx.set_stat_value(s.mana_current, (mana_unreserved.max(0.0) * mana_held / 100.0).floor());
    if let Some((stat, percent)) = base.reservation.cloak_mana_spent {
        ctx.set_stat_value(stat, ctx.stat_value(stat) + (mana_unreserved * percent / 100.0).floor());
    }
    ctx.set_stat_value(
        s.mult_sigil_of_power_stage,
        base.combat.sigil_of_power_stages.unwrap_or(4.0),
    );
    let ele_hit_ailments = [
        conds.enemy_ignited,
        conds.enemy_chilled,
        conds.enemy_frozen,
        conds.enemy_shocked,
        conds.enemy_scorched,
        conds.enemy_brittle,
        conds.enemy_sapped,
    ]
    .iter()
    .filter(|&&c| ctx.condition(c))
    .count() as f64;
    ctx.set_stat_value(s.mult_ele_hit_ailments, ele_hit_ailments);
    let usual_low = if base.game == Game::Poe1 { 0.50 } else { 0.35 };
    let low_at = |configured: f64| if configured > 0.0 { configured } else { usual_low };
    let low_life_at = low_at(store.sum(ModType::Base, s.low_life_percentage, &ctx, sink));
    if !(ci && base.game == Game::Poe2) && life > 0.0 && life_unreserved / life <= low_life_at {
        ctx.set_condition(conds.low_life, true);
    }
    let low_mana_at = low_at(store.sum(ModType::Base, s.low_mana_percentage, &ctx, sink));
    if mana > 0.0 && mana_unreserved / mana <= low_mana_at {
        ctx.set_condition(conds.low_mana, true);
        let unscoped = EvalContext { flags: ModFlags::empty(), keyword_flags: redux_mods::KeywordFlags::empty(), ..ctx.clone() };
        has_onslaught = always_onslaught || store.flag(s.onslaught_flag, &unscoped);
        ctx.set_condition(conds.onslaught, has_onslaught);
    }
    if store.flag(s.count_as_low_life, &ctx) {
        ctx.set_condition(conds.low_life, true);
        ctx.set_condition(conds.full_life, false);
    }
    let SkillCost { mana: mana_cost, life: life_cost, unrounded_mana: unrounded_mana_cost, steps: cost_steps } =
        if pass.mirage_share().is_some() { SkillCost::default() } else { skill_cost(base, &store, &ctx) };
    let spends_shield =
        base.combat.options.spells_cost_energy_shield.is_some_and(|stat| skill.is_spell && store.flag(stat, &ctx));
    let mana_cost = if spends_shield { 0.0 } else { mana_cost };
    if let Some(steps) = cost_steps.filter(|_| B::RECORDS && !spends_shield) {
        sink.outputs([
            ("StepCostMultiplier", steps.multiplier),
            ("StepCostMore", steps.any_more),
            ("StepCostFromLife", steps.from_life),
            ("StepCostConversion", steps.conversion),
            ("StepManaCostUnmultiplied", steps.without_multiplier),
            ("StepManaCostBase", steps.mana.base),
            ("StepManaCostIncreased", steps.mana.increased),
            ("StepManaCostMore", steps.mana.more),
            ("StepManaCostEfficiency", steps.mana.efficiency),
            ("StepManaCostFlat", steps.mana.flat),
            ("StepLifeCostBase", steps.life.base),
            ("StepLifeCostIncreased", steps.life.increased),
            ("StepLifeCostMore", steps.life.more),
            ("StepLifeCostEfficiency", steps.life.efficiency),
            ("StepLifeCostFlat", steps.life.flat),
        ]);
    }
    ctx.set_stat_value(s.mana_cost, mana_cost);
    ctx.set_stat_value(s.life_cost, life_cost);
    let drains_life = skill.costs_mana_per_second
        && store.sum(ModType::Base, s.hybrid_life_cost, &ctx, sink)
            + store.sum(ModType::Base, s.mana_cost_as_extra_life, &ctx, sink)
            > 0.0;
    ctx.set_stat_value(s.any_life_cost, if drains_life { life_cost.max(1.0) } else { life_cost });
    let life_recoverable = if ci {
        1.0
    } else if store.flag(s.damage_reserves_life, &ctx) {
        life.max(1.0)
    } else {
        let cap = if base.combat.configured_low_life {
            (life * low_life_at).min(life_unreserved)
        } else {
            life_unreserved
        };
        cap.max(1.0)
    };
    let life_loss_prevented = store
        .sum(ModType::Base, s.life_loss_prevented, &ctx, sink)
        .clamp(0.0, 99.0);
    let life_loss_below_half = store
        .sum(ModType::Base, s.life_loss_below_half_prevented, &ctx, sink)
        .clamp(0.0, 99.0);

    let mut gear_spirit = base.gear_spirit;
    if store.flag(s.no_gear_spirit, &ctx) {
        gear_spirit = 0.0;
        store.for_each_matching(s.spirit, ModType::Base, &ctx, |value, source| {
            if (100_000..150_000).contains(&source) {
                gear_spirit -= value;
            }
        });
    }
    let spirit = store.calc_value(s.spirit, r.spirit_base + gear_spirit, &ctx, sink).round();
    ctx.set_stat_value(s.spirit, spirit);
    let ward_from_life = if base.game == Game::Poe2 {
        let converted = defence_pools(sink, &ctx).global[DefencePools::WARD];
        let inc = store.sum(ModType::Inc, s.ward, &ctx, sink);
        converted * (1.0 + inc / 100.0).max(0.0) * store.more(s.ward, &ctx, sink)
    } else if ci {
        0.0
    } else {
        let pct = store.sum(ModType::Base, s.life_gain_as_ward, &ctx, sink).max(0.0);
        if pct > 0.0 {
            let ward_inc = store.sum(ModType::Inc, s.ward, &ctx, sink);
            let ward_more = store.more(s.ward, &ctx, sink);
            (life_base_raw * pct / 100.0)
                * (1.0 + (life_inc + ward_inc) / 100.0).max(0.0)
                * life_more
                * ward_more
        } else {
            0.0
        }
    };
    let shield_ward = base.shield_ward * store.sum(ModType::Inc, s.ward_from_shield, &ctx, sink) / 100.0
        * store.more(s.ward, &ctx, sink);
    let armour_items_ward = (base.gear_ward - base.shield_ward) * store.sum(ModType::Inc, s.ward_from_armour_items, &ctx, sink) / 100.0
        * store.more(s.ward, &ctx, sink);
    let es_ward = if es_to_ward {
        let shared: f64 = store.shared_values(ModType::Inc, s.ward, s.energy_shield, &ctx).into_iter().sum();
        (base.gear_ward + store.sum(ModType::Base, s.ward, &ctx, sink)) * (es_inc_global - shared) / 100.0
            * store.more(s.ward, &ctx, sink)
    } else {
        0.0
    };
    let ward = store.calc_value(s.ward, base.gear_ward, &ctx, sink) + ward_from_life + shield_ward + es_ward + armour_items_ward;
    let ward = if base.game == Game::Poe1 { ward.max(0.0).floor() } else { ward.round() };

    ctx.set_stat_value(s.ward, ward);

    let arcane_surge_effect_mult = {
        let mut sum = |ty, stat| store.sum(ty, stat, &ctx, sink);
        let mut effect =
            100.0 + sum(ModType::Inc, s.arcane_surge_effect) + sum(ModType::Inc, s.buff_effect_on_self);
        if base.game == Game::Poe1 {
            effect += sum(ModType::Inc, s.flask_effect) * sum(ModType::Base, s.flask_effect_to_arcane_surge) / 100.0;
        }
        (effect / 100.0).max(0.0)
    };
    let [arcane_surge_regen, arcane_surge_cast_speed] =
        match base.game {
            Game::Poe1 => [(s.arcane_surge_mana_regen, 30.0), (s.arcane_surge_cast_speed, 20.0)],
            Game::Poe2 => [(s.arcane_surge_mana_regen, 20.0), (s.arcane_surge_cast_speed, 15.0)],
        }
        .map(|(stat, default)| {
            let granted = store.highest(stat, &ctx);
            arcane_surge_effect_mult * if granted > 0.0 { granted } else { default }
        });
    let mut regen_bonus = RegenBonus {
        mana_pct: match base.game {
            Game::Poe1 => 1.75,
            Game::Poe2 if store.flag(s.no_inherent_mana_regen, &ctx) => 0.0,
            Game::Poe2 => 4.0,
        },
        mana_inc: 0.0,
        mana_more: 1.0,
        life_inc: 0.0,
        life_more: 1.0,
    };
    if has_arcane_surge {
        let surge_more = whole_percent(1.0 + arcane_surge_regen / 100.0);
        match base.game {
            Game::Poe1 => {
                regen_bonus.mana_inc = arcane_surge_regen;
                regen_bonus.life_inc =
                    store.sum(ModType::Inc, s.arcane_surge_also_life_regen, &ctx, sink) * arcane_surge_effect_mult;
            }
            Game::Poe2 if store.flag(s.arcane_surge_life_regen, &ctx) => regen_bonus.life_more = surge_more,
            Game::Poe2 => regen_bonus.mana_more = surge_more,
        }
    }
    let forged_in_flame = store.flag(s.forged_in_flame, &ctx);
    let coal_stoker = store.flag(s.coal_stoker, &ctx);
    let melding = store.flag(s.melding_of_the_flesh, &ctx);

    let fire_max_mod = store.sum(ModType::Base, s.fire_resist_max, &ctx, sink);
    let from_fire_max = if forged_in_flame {
        fire_max_mod - store.sum(ModType::Base, s.shared_elemental_resist_max, &ctx, sink)
    } else {
        0.0
    };
    let cold_max_mod = store.sum(ModType::Base, s.cold_resist_max, &ctx, sink) + from_fire_max;
    let light_max_mod = store.sum(ModType::Base, s.lightning_resist_max, &ctx, sink) + from_fire_max;
    let mut fixed_cap = |stat, max_mod: f64| {
        store.override_val(stat, &ctx, sink).unwrap_or((r.default_resist_cap + max_mod).min(r.hard_resist_cap))
    };
    let mut fire_cap = fixed_cap(s.fire_resist_max, fire_max_mod);
    let mut cold_cap = fixed_cap(s.cold_resist_max, cold_max_mod);
    let mut light_cap = fixed_cap(s.lightning_resist_max, light_max_mod);
    if melding {
        let hi = fire_cap.max(cold_cap).max(light_cap);
        fire_cap = hi;
        cold_cap = hi;
        light_cap = hi;
    }

    let fire_mod = store.sum(ModType::Base, s.fire_resist, &ctx, sink);
    let fire_only = fire_mod - store.sum(ModType::Base, s.shared_elemental_resist, &ctx, sink);
    let coal_extra = if coal_stoker { fire_only * 0.5 } else { 0.0 };
    let resist_inc = [s.fire_resist, s.cold_resist, s.lightning_resist].map(|stat| store.sum(ModType::Inc, stat, &ctx, sink));
    let from_fire_inc = if coal_stoker { (resist_inc[0] - store.sum(ModType::Inc, s.shared_elemental_resist, &ctx, sink)) * 0.5 } else { 0.0 };
    let mut resist_scale = |stat, inc: f64| ((1.0 + inc / 100.0) * store.more(stat, &ctx, sink)).max(0.0);
    let resist_scales = [
        resist_scale(s.fire_resist, resist_inc[0]),
        resist_scale(s.cold_resist, resist_inc[1] + from_fire_inc),
        resist_scale(s.lightning_resist, resist_inc[2] + from_fire_inc),
    ];
    let fixed_resists = [s.fire_resist, s.cold_resist, s.lightning_resist].map(|stat| store.override_val(stat, &ctx, sink));
    let fire_total = (base.resist_penalty + fire_mod)
        * resist_scales[0];
    let cold_total = (base.resist_penalty
        + coal_extra
        + store.sum(ModType::Base, s.cold_resist, &ctx, sink))
        * resist_scales[1];
    let light_total = (base.resist_penalty
        + coal_extra
        + store.sum(ModType::Base, s.lightning_resist, &ctx, sink))
        * resist_scales[2];
    let [fire_total, cold_total, light_total] = [
        fixed_resists[0].unwrap_or(fire_total),
        fixed_resists[1].unwrap_or(cold_total),
        fixed_resists[2].unwrap_or(light_total),
    ];
    let fire_resist = fire_total.clamp(RESIST_FLOOR, fire_cap).trunc();
    let fire_resist_overcap = (fire_total - fire_cap).max(0.0).trunc();
    let cold_resist = cold_total.clamp(RESIST_FLOOR, cold_cap).trunc();
    let cold_resist_overcap = (cold_total - cold_cap).max(0.0).trunc();
    let lightning_resist = light_total.clamp(RESIST_FLOOR, light_cap).trunc();
    let lightning_resist_overcap = (light_total - light_cap).max(0.0).trunc();
    for (stat, value) in [
        (s.fire_resist_total, fire_total.trunc()),
        (s.cold_resist_total, cold_total.trunc()),
        (s.lightning_resist_total, light_total.trunc()),
        (s.fire_resist, fire_resist),
        (s.cold_resist, cold_resist),
        (s.lightning_resist, lightning_resist),
        (s.fire_resist_overcap, fire_resist_overcap),
        (s.cold_resist_overcap, cold_resist_overcap),
        (s.missing_fire_resist, fire_cap - fire_resist),
        (s.missing_cold_resist, cold_cap - cold_resist),
        (s.missing_lightning_resist, light_cap - lightning_resist),
        (s.missing_ele_resist, fire_cap + cold_cap + light_cap - fire_resist - cold_resist - lightning_resist),
    ] {
        ctx.set_stat_value(stat, value);
    }
    let (chaos_resist, chaos_resist_overcap) = chaos_resistance(&store, base, &ctx, sink);
    ctx.set_stat_value(s.chaos_resist, chaos_resist);

    let tailwind_eva_inc = tailwind_stacks * 10.0;
    let dex_evasion_inc = if no_dex_bonuses || store.flag(s.no_dex_evasion, &ctx) {
        0.0
    } else {
        (dex_val * r.evasion_inc_per_dex).floor()
    };
    let evasion_by_resists = if store.flag(s.evasion_by_overcapped_cold, &ctx) { cold_resist_overcap } else { 0.0 }
        + if store.flag(s.evasion_by_uncapped_cold, &ctx) { cold_total } else { 0.0 }
        + if store.flag(s.evasion_by_uncapped_lightning, &ctx) { light_total } else { 0.0 }
        + if store.flag(s.evasion_by_overcapped_lightning, &ctx) { lightning_resist_overcap } else { 0.0 };
    let eva_inc_global = store.sum(ModType::Inc, s.evasion, &ctx, sink) + tailwind_eva_inc + evasion_by_resists + dex_evasion_inc;
    let fort_arm_eva_more =
        1.0 + (fort_above_20 * store.sum(ModType::Base, s.armour_eva_more_per_fort_above_20, &ctx, sink)) / 100.0;
    let eva_more = store.more_beside(s.evasion, s.armour_with_evasion, &ctx) * fort_arm_eva_more;
    let armour_by_resists = if store.flag(s.armour_by_overcapped_fire, &ctx) { fire_resist_overcap } else { 0.0 }
        + if store.flag(s.armour_by_uncapped_fire, &ctx) { fire_total } else { 0.0 };
    let arm_inc_global = store.sum(ModType::Inc, s.armour, &ctx, sink) + armour_by_resists;
    let arm_more = store.more_beside(s.armour, s.armour_with_evasion, &ctx) * fort_arm_eva_more;
    let eva_flat_global =
        r.base_evasion + base.other_def.evasion + store.sum(ModType::Base, s.evasion, &ctx, sink);
    let impale_armour = if base.game == Game::Poe1
        && store.sum(ModType::Base, s.impale_chance, &ctx, sink) > 0.0
    {
        store.sum(ModType::Base, s.armour_if_impaled_recently, &ctx, sink)
    } else {
        0.0
    };
    let arm_flat_global = base.other_def.armour
        + store.sum(ModType::Base, s.armour, &ctx, sink)
        + impale_armour;

    let mana_gain_arm_pct = store.sum(ModType::Base, s.mana_gain_as_armour, &ctx, sink).max(0.0)
        + store.sum(ModType::Base, s.mana_convert_to_armour, &ctx, sink).max(0.0);
    let arm_from_mana = if mana_gain_arm_pct > 0.0 && !blood_magic {
        (2.0 * mana_base_raw * mana_gain_arm_pct / 100.0)
            * (1.0 + (mana_inc + arm_inc_global) / 100.0).max(0.0)
            * mana_more
            * arm_more
    } else {
        0.0
    };
    let life_gain_arm_pct = store.sum(ModType::Base, s.life_gain_as_armour, &ctx, sink).max(0.0);
    let arm_from_life = if life_gain_arm_pct > 0.0 && !ci {
        (life_base_raw * life_gain_arm_pct / 100.0)
            * (1.0 + (life_inc + arm_inc_global) / 100.0).max(0.0)
            * life_more
            * arm_more
    } else {
        0.0
    };

    if B::RECORDS && base.game == Game::Poe1 {
        sink.outputs([("StepArmourConverted", arm_from_mana + arm_from_life)]);
    }
    let (armour, evasion) = if base.game == Game::Poe2 {
        let pools = defence_pools(sink, &ctx);
        if B::RECORDS {
            sink.outputs([
                ("StepArmourConverted", pools.global[DefencePools::ARMOUR] - arm_flat_global),
                ("StepEvasionConverted", pools.global[DefencePools::EVASION] - eva_flat_global),
            ]);
        }
        let mut total = |pool: usize, stats: [redux_mods::StatId; 5], inc: f64, more: f64| {
            let gear: f64 = stats
                .into_iter()
                .zip(pools.gear[pool])
                .filter(|(_, value)| *value > 0.0)
                .map(|(stat, value)| {
                    let slot_inc = store.sum(ModType::Inc, stat, &ctx, sink);
                    value * (1.0 + (inc + slot_inc) / 100.0).max(0.0) * store.more(stat, &ctx, sink)
                })
                .sum();
            ((gear + pools.global[pool] * (1.0 + inc / 100.0).max(0.0)) * more + pools.fixed[pool]).round().max(0.0)
        };
        let armour_slots =
            [s.armour_from_body, s.armour_from_helmet, s.armour_from_gloves, s.armour_from_boots, s.armour_from_shield];
        let evasion_slots =
            [s.evasion_from_body, s.evasion_from_helmet, s.evasion_from_gloves, s.evasion_from_boots, s.evasion_from_shield];
        (
            total(DefencePools::ARMOUR, armour_slots, arm_inc_global, arm_more),
            total(DefencePools::EVASION, evasion_slots, eva_inc_global, eva_more),
        )
    } else if iron_reflexes {
        let shared_inc: f64 = store.sum(ModType::Inc, s.armour_with_evasion, &ctx, sink);
        let shared_more = fort_arm_eva_more * store.more(s.armour_with_evasion, &ctx, sink);
        let ir_slot = |arm_v: f64,
                       eva_v: f64,
                       arm_st: Option<redux_mods::StatId>,
                       eva_st: Option<redux_mods::StatId>,
                       sink: &mut B|
         -> f64 {
            let s_arm_inc = arm_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let s_eva_inc = eva_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let s_shared_inc: f64 = arm_st
                .zip(eva_st)
                .map_or(0.0, |(a, b)| store.shared_values(ModType::Inc, a, b, &ctx).iter().sum());
            let s_arm_more = arm_st.map_or(1.0, |st| store.more(st, &ctx, sink));
            let from_arm = if arm_v > 0.0 {
                arm_v * (1.0 + (arm_inc_global + s_arm_inc) / 100.0).max(0.0) * arm_more * s_arm_more
            } else {
                0.0
            };
            let from_eva = if eva_v > 0.0 {
                eva_v
                    * (1.0 + (arm_inc_global + eva_inc_global - shared_inc + s_arm_inc + s_eva_inc - s_shared_inc) / 100.0)
                        .max(0.0)
                    * arm_more
                    * s_arm_more
                    * eva_more
                    / shared_more.max(1e-9)
            } else {
                0.0
            };
            from_arm + from_eva
        };
        let total_arm = (ir_slot(
            base.body_def.armour,
            base.body_def.evasion,
            Some(s.armour_from_body),
            Some(s.evasion_from_body),
            sink,
        ) + ir_slot(
            base.helmet_def.armour,
            base.helmet_def.evasion,
            Some(s.armour_from_helmet),
            Some(s.evasion_from_helmet),
            sink,
        ) + ir_slot(
            base.gloves_def.armour,
            base.gloves_def.evasion,
            Some(s.armour_from_gloves),
            Some(s.evasion_from_gloves),
            sink,
        ) + ir_slot(
            base.boots_def.armour,
            base.boots_def.evasion,
            Some(s.armour_from_boots),
            Some(s.evasion_from_boots),
            sink,
        ) + ir_slot(
            base.shield_def.armour,
            base.shield_def.evasion,
            Some(s.armour_from_shield),
            Some(s.evasion_from_shield),
            sink,
        ) + ir_slot(arm_flat_global, eva_flat_global, None, None, sink)
            + arm_from_mana
            + arm_from_life)
            .round();
        (total_arm, 0.0)
    } else {
        let arm_slot = |v: f64, st: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
            if v <= 0.0 {
                return 0.0;
            }
            let s_inc = st.map_or(0.0, |id| store.sum(ModType::Inc, id, &ctx, sink));
            let s_more = st.map_or(1.0, |id| store.more(id, &ctx, sink));
            v * ((1.0 + (arm_inc_global + s_inc) / 100.0).max(0.0) * (arm_more * s_more))
        };
        let eva_slot = |v: f64, st: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
            if v <= 0.0 {
                return 0.0;
            }
            let s_inc = st.map_or(0.0, |id| store.sum(ModType::Inc, id, &ctx, sink));
            v * ((1.0 + (eva_inc_global + s_inc) / 100.0).max(0.0) * eva_more)
        };
        let total_arm = (arm_slot(base.helmet_def.armour, Some(s.armour_from_helmet), sink)
            + arm_slot(base.gloves_def.armour, Some(s.armour_from_gloves), sink)
            + arm_slot(base.boots_def.armour, Some(s.armour_from_boots), sink)
            + arm_slot(base.body_def.armour, Some(s.armour_from_body), sink)
            + arm_slot(base.shield_def.armour, Some(s.armour_from_shield), sink)
            + arm_slot(arm_flat_global, None, sink)
            + arm_from_mana
            + arm_from_life)
            .round();
        let total_eva = (eva_slot(base.helmet_def.evasion, Some(s.evasion_from_helmet), sink)
            + eva_slot(base.gloves_def.evasion, Some(s.evasion_from_gloves), sink)
            + eva_slot(base.boots_def.evasion, Some(s.evasion_from_boots), sink)
            + eva_slot(base.body_def.evasion, Some(s.evasion_from_body), sink)
            + eva_slot(base.shield_def.evasion, Some(s.evasion_from_shield), sink)
            + eva_slot(eva_flat_global, None, sink))
            .round();
        let eva_extra_arm_pct = store.sum(ModType::Base, s.eva_as_extra_armour, &ctx, sink).max(0.0);
        let extra_arm_from_eva = if eva_extra_arm_pct > 0.0 && total_eva > 0.0 {
            (total_eva * eva_extra_arm_pct / 100.0).round()
        } else {
            0.0
        };
        (total_arm + extra_arm_from_eva, total_eva)
    };

    ctx.set_stat_value(s.armour, armour);
    ctx.set_stat_value(s.evasion, evasion);
    ctx.set_stat_value(s.lowest_armour_evasion, armour.min(evasion));
    ctx.set_stat_value(s.lowest_life_mana, life.min(mana));
    let accuracy_per_dex = store.override_val(s.dex_accuracy_bonus, &ctx, sink).unwrap_or(r.acc_per_dex);
    let dex_accuracy = if no_dex_bonuses { 0.0 } else { dex_val * accuracy_per_dex * attribute_bonus_mult };
    let acc_base = dex_accuracy + ((lvl - 1.0) * r.acc_per_level);
    let accuracy_total = store.calc_value(s.accuracy, acc_base, &ctx, sink);
    let accuracy = accuracy_total.round();
    ctx.set_stat_value(s.accuracy, accuracy);
    if let Some(cond) = base.accuracy_over_life[usize::from(ctx.condition(conds.off_hand_attack))] {
        ctx.set_condition(cond, accuracy > life);
    }
    if base.enemy.is_boss && store.flag(s.reveals_weaknesses, &ctx) {
        ctx.set_condition(conds.enemy_has_open_weakness, true);
    }
    let blind_mult = if ctx.condition(conds.enemy_blinded) {
        let effect = 1.0 + store.sum(ModType::Inc, s.enemy_blind_effect, &ctx, sink) / 100.0;
        let effect = store.override_val(s.enemy_blind_effect, &ctx, sink).map_or(effect, |chosen| effect.min(chosen / 100.0));
        1.0 + (-20.0 * effect).floor() / 100.0
    } else {
        1.0
    };
    let mut enemy_rating = |rating: f64, stat: redux_mods::StatId| {
        let inc = store.sum(ModType::Inc, stat, &ctx, sink);
        let rating = rating + store.sum(ModType::Base, stat, &ctx, sink);
        (rating * (1.0 + inc / 100.0).max(0.0) * store.more(stat, &ctx, sink) * blind_mult).round()
    };
    let enemy_accuracy = enemy_rating(base.enemy.accuracy, s.enemy_accuracy_mod);
    let enemy_evasion = enemy_rating(base.enemy.evasion, s.enemy_evasion_mod);
    if skill.is_attack && skill.fake_hit_ailment.is_none() && store.flag(s.hit_chance_can_exceed_100, &ctx) {
        let versus_enemy = accuracy_versus_enemy(&store, &s, acc_base, &ctx, sink);
        let scale = (1.0 + store.sum(ModType::Inc, s.hit_chance_mod, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.hit_chance_mod, &ctx, sink);
        let excess = (r.hit_chance_uncapped(versus_enemy, enemy_evasion) * scale - 100.0).max(0.0);
        if excess > 0.0 {
            ctx.set_stat_value(s.mult_excess_hit_chance, excess);
        }
    }

    let deflection_from = (evasion * store.sum(ModType::Base, s.deflection_from_evasion_pct, &ctx, sink)
        + armour * store.sum(ModType::Base, s.deflection_from_armour_pct, &ctx, sink))
        / 100.0;
    let deflection = store.calc_value(s.deflection, deflection_from, &ctx, sink);
    ctx.set_stat_value(s.deflection, deflection);
    let single_deflect = r.deflect_chance(deflection, enemy_accuracy);
    let deflect_chance = if store.flag(s.always_deflect, &ctx) {
        100.0
    } else if store.flag(s.deflect_lucky, &ctx) {
        (1.0 - (1.0 - single_deflect / 100.0).powi(2)) * 100.0
    } else {
        single_deflect
    };
    ctx.set_stat_value(s.stat_deflect_chance, deflect_chance);
    let deflect_effect =
        (r.default_deflect_effect + store.sum(ModType::Base, s.deflect_effect, &ctx, sink))
            .clamp(0.0, 100.0);

    let end_pdr = if base.game == Game::Poe1 {
        endurance_charges * 4.0
    } else {
        0.0
    };
    let end_edr = if base.game == Game::Poe1 {
        endurance_charges * 4.0
    } else {
        0.0
    };
    let adr_pdr = if has_adrenaline { 10.0 } else { 0.0 };
    let fixed_pdr = store.override_val(s.phys_damage_reduction, &unscoped, sink).map(|percent| percent / 100.0);
    let summed_pdr = (store.sum(ModType::Base, s.phys_damage_reduction, &unscoped, sink) + end_pdr + adr_pdr) / 100.0;
    let flat_pdr = fixed_pdr.unwrap_or(summed_pdr);
    let ele_dr = (store.sum(ModType::Base, s.ele_damage_reduction, &ctx, sink) + end_edr)
        .clamp(0.0, 90.0)
        / 100.0;

    let evasion_against = s.evasion_against.map(|stat| {
        let scale = (1.0 + store.sum(ModType::Inc, stat, &ctx, sink) / 100.0).max(0.0) * store.more(stat, &ctx, sink);
        if scale == 1.0 { evasion } else { (evasion * scale).round().max(0.0) }
    });
    let evade_from_ward = store.sum(ModType::Base, s.evade_from_ward, &ctx, sink);
    let from_ward = |own: f64| if evade_from_ward > 0.0 { ward * evade_from_ward / 100.0 } else { own };
    let mut evades = |evasion: f64, own: &[StatId]| if store.flag(s.cannot_evade, &ctx) || base.enemy.unevadable {
        0.0
    } else if store.flag(s.always_evade, &ctx) {
        1.0
    } else {
        let chance = r.evade_chance(evasion, enemy_accuracy) + store.sum(ModType::Base, s.evade_chance, &ctx, sink) / 100.0;
        let mut increased = store.sum(ModType::Inc, s.evade_chance, &ctx, sink);
        let mut more = store.more(s.evade_chance, &ctx, sink);
        for &stat in own {
            increased += store.sum(ModType::Inc, stat, &ctx, sink);
            more *= store.more(stat, &ctx, sink);
        }
        let scale = (1.0 + increased / 100.0) * more;
        let cap = Some(store.highest(s.evade_chance_cap, &ctx)).filter(|cap| *cap > 0.0).map_or(0.95, |cap| cap / 100.0);
        let chance = (chance * scale).clamp(0.0, cap);
        if store.flag(s.evade_unlucky, &ctx) { chance * chance } else { chance }
    };
    let evade_frac = evades(from_ward(evasion), &[]);
    let [melee, projectile, spell, spell_projectile] = s.evade_chance_against;
    let evade_against = [
        evades(from_ward(evasion_against[0]), &[melee]),
        evades(from_ward(evasion_against[1]), &[projectile]),
        evades(evasion_against[2], &[spell]),
        evades(evasion_against[3], &[projectile, spell_projectile]),
    ];
    let spells_evaded = f64::from(base.game == Game::Poe2);
    let evade_kinds = [evade_against[0], evade_against[1], evade_against[2] * spells_evaded, evade_against[3] * spells_evaded, 0.0];
    let base_spell_block = if base.game == Game::Poe2 {
        let mult = (1.0 + store.sum(ModType::Inc, s.block_chance, &ctx, sink) / 100.0) * store.more(s.block_chance, &ctx, sink);
        let cap = block_cap + store.sum(ModType::Base, s.spell_block_chance_max, &ctx, sink);
        let total = uncapped_block.clamp(0.0, block_cap) + store.sum(ModType::Base, s.spell_block_chance, &ctx, sink) * mult;
        if store.flag(s.cannot_block_spells, &ctx) { 0.0 } else { total.round().clamp(0.0, cap) }
    } else {
        base_spell_block
    };
    let poe2_projectile_block = {
        let mult = (1.0 + store.sum(ModType::Inc, s.block_chance, &ctx, sink) / 100.0) * store.more(s.block_chance, &ctx, sink);
        (base_block + extra_projectile_block * mult).clamp(0.0, block_cap)
    };
    let spell_block_chance = rolled_block(base_spell_block, spell_lucky, spell_unlucky);
    let full_spell_suppression = store.calc_value(s.spell_suppression, 0.0, &ctx, sink);
    let spell_suppression = full_spell_suppression.min(100.0);
    let worst_of = base.combat.ehp_worst_of.max(1.0);
    let unlucky_poe1 = |chance: f64| {
        let p = chance / 100.0;
        100.0 * if median_luck { 3.0 * p.powi(2) - 2.0 * p.powi(3) } else { p.powf(worst_of / 2.0 + 1.0) }
    };
    let eff_spell_suppression = if base.enemy.unsuppressable {
        0.0
    } else if worst_of > 1.0 {
        match base.game {
            Game::Poe1 => unlucky_poe1(spell_suppression.max(0.0)),
            Game::Poe2 => worst_rolls(spell_suppression.max(0.0), worst_of),
        }
    } else if store.flag(s.spell_suppression_lucky, &ctx) {
        rolled_block(spell_suppression.max(0.0), true, false).clamp(0.0, 100.0)
    } else {
        spell_suppression
    };
    let suppression_effect = (r.default_suppression_effect
        + store.sum(ModType::Base, s.spell_suppression_effect, &ctx, sink))
    .clamp(0.0, 100.0);

    let eff_fortification = fortification;
    let fortify_mult = if eff_fortification > 0.0 {
        (1.0 - eff_fortification / 100.0).max(0.0)
    } else {
        1.0
    };
    let taken_inc_all =
        store.sum(ModType::Inc, s.damage_taken, &ctx, sink) + store.sum(ModType::Inc, s.hit_damage_taken, &ctx, sink);
    let taken_more_all =
        store.more(s.damage_taken, &ctx, sink) * (store.more(s.hit_damage_taken, &ctx, sink) * fortify_mult * 100.0).round() / 100.0;
    let allies = ALLIES.map(|ally| {
        let mut redirected = store.sum(ModType::Base, s.ally_redirects[ally as usize], &ctx, sink);
        if ally == Ally::Companion {
            redirected += store.sum(ModType::Base, s.companion_taken_deflected, &ctx, sink) * deflect_chance / 100.0;
        }
        let ally_life = match ally {
            Ally::FrostShield => store.sum(ModType::Base, s.frost_shield_life, &ctx, sink),
            _ => base.ally_lives.life(ally, redirected),
        };
        if ally == Ally::Mercenary && ally_life <= life {
            redirected = 0.0;
        }
        survival::AllyPool { life: ally_life, share: (redirected * ally.hit_share() / 100.0).clamp(0.0, 1.0) }
    });
    let hit_mix = base.combat.incoming_hits;
    let attack_taken = (
        store.sum(ModType::Inc, s.attack_damage_taken, &ctx, sink),
        store.more(s.attack_damage_taken, &ctx, sink),
    );
    let spell_taken = (
        store.sum(ModType::Inc, s.spell_damage_taken, &ctx, sink),
        store.more(s.spell_damage_taken, &ctx, sink),
    );
    let fully_suppressed = base.game == Game::Poe1 && spell_suppression >= 100.0 && !base.enemy.unsuppressable;
    let full_suppress_hit_mult = if fully_suppressed {
        1.0 - (suppression_effect / 100.0) * hit_mix.spells()
    } else {
        1.0
    };
    let sure_deflect = base.game == Game::Poe2 && deflect_chance >= 100.0;
    let sure_deflect_mult = if sure_deflect { 1.0 - deflect_effect / 100.0 } else { 1.0 };
    let mut taken_mult = |type_stat: redux_mods::StatId| -> f64 {
        let inc = taken_inc_all + store.sum(ModType::Inc, type_stat, &ctx, sink);
        let more = taken_more_all * store.more(type_stat, &ctx, sink);
        let from = |(source_inc, source_more): (f64, f64)| ((1.0 + (inc + source_inc) / 100.0) * more * source_more).max(0.0);
        (from(attack_taken) * hit_mix.attacks() + from(spell_taken) * hit_mix.spells() + from((0.0, 1.0)) * hit_mix.untyped)
            * full_suppress_hit_mult
    };
    let taken_mults = [
        taken_mult(s.phys_damage_taken),
        taken_mult(s.lightning_damage_taken),
        taken_mult(s.cold_damage_taken),
        taken_mult(s.fire_damage_taken),
        if ci { 0.0 } else { taken_mult(s.chaos_damage_taken) },
    ]
    .map(|taken| taken * sure_deflect_mult);

    let mom_flag = store.flag(s.mind_over_matter, &ctx);
    let explicit_mom_pct = store
        .sum(ModType::Base, s.damage_taken_from_mana, &ctx, sink)
        .clamp(0.0, 100.0);
    let mom_pct = if explicit_mom_pct > 0.0 {
        explicit_mom_pct
    } else if mom_flag {
        match base.game {
            Game::Poe1 => 40.0,
            Game::Poe2 => 100.0,
        }
    } else {
        0.0
    };
    let eternal_life = store.flag(s.eternal_life, &ctx);
    let all_bypasses = store.flag(s.unblocked_bypasses_es, &ctx);
    let inherent_chaos_bypass = if base.game == Game::Poe1 && !store.flag(s.chaos_not_bypass, &ctx) { 100.0 } else { 0.0 };
    let bypass_share = |stat, inherent: f64, sink: &mut B| {
        let usual = |sink: &mut B| store.override_val(stat, &ctx, sink).unwrap_or_else(|| inherent + store.sum(ModType::Base, stat, &ctx, sink));
        if all_bypasses { 1.0 } else { usual(sink).clamp(0.0, 100.0) / 100.0 }
    };
    let es_bypass = bypass_share(s.es_bypass, 0.0, sink);
    let [lightning_es_bypass, cold_es_bypass, fire_es_bypass] = s.elemental_es_bypass.map(|stat| bypass_share(stat, 0.0, sink));
    let chaos_es_bypass = bypass_share(s.chaos_es_bypass, inherent_chaos_bypass, sink);
    let recoverable_es = [(s.armour_caps_es, armour), (s.evasion_caps_es, evasion)]
        .into_iter()
        .filter(|&(flag, _)| store.flag(flag, &ctx))
        .fold(energy_shield, |cap, (_, defence)| cap.min(defence));
    let recoverable_es = if base.game == Game::Poe1 && ctx.condition(conds.low_es) {
        recoverable_es.min(energy_shield * 0.5)
    } else if base.combat.options.always_low_energy_shield {
        recoverable_es.min(energy_shield * 0.35)
    } else {
        recoverable_es
    };
    let sw_pct = store
        .override_val(s.sorcery_ward_pct, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.sorcery_ward_pct, &ctx, sink));
    let ceremonial = store.flag(s.ceremonial_ablution, &ctx);
    let sorcery_ward = if sw_pct > 0.0 {
        ((armour + evasion) * sw_pct / 100.0).ceil()
    } else {
        0.0
    };
    let shared_aegis = store
        .sum(ModType::Base, s.aegis_value, &ctx, sink)
        .max(store.highest(s.aegis_value, &ctx))
        .max(if ceremonial { sorcery_ward } else { 0.0 });
    let ele_aegis = store
        .sum(ModType::Base, s.ele_aegis_value, &ctx, sink)
        .max(store.highest(s.ele_aegis_value, &ctx))
        .max(if !ceremonial { sorcery_ward } else { 0.0 });
    let guard_from_missing = base.combat.options.missing_energy_shield.map_or(0.0, |missing| {
        store.sum(ModType::Base, missing.guard_percent, &ctx, sink) / 100.0 * ctx.stat_value(missing.amount)
    });
    let guard_limit = match base.game {
        Game::Poe1 => store.sum(ModType::Base, s.guard_absorb_limit, &ctx, sink).max(0.0),
        Game::Poe2 => {
            let cap = 2.0 * if store.flag(s.guard_max_from_es, &ctx) { energy_shield } else { life };
            store.highest(s.guard_absorb_limit, &ctx).max(guard_from_missing).min(cap)
        }
    };
    let guard_rate = store
        .override_val(s.guard_absorb_rate, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.guard_absorb_rate, &ctx, sink))
        .max(if guard_from_missing > 0.0 { 100.0 } else { 0.0 })
        .clamp(0.0, 100.0)
        / 100.0;
    let phys_mom_extra = store.sum(ModType::Base, s.phys_taken_from_mana, &ctx, sink);
    let fire_mom_extra = store.sum(ModType::Base, s.fire_taken_from_mana, &ctx, sink);
    let cold_mom_extra = store.sum(ModType::Base, s.cold_taken_from_mana, &ctx, sink);
    let light_mom_extra = store.sum(ModType::Base, s.lightning_taken_from_mana, &ctx, sink);
    let chaos_mom_extra = store.sum(ModType::Base, s.chaos_taken_from_mana, &ctx, sink);

    let transcendence = store.flag(s.armour_applies_to_ele_instead, &ctx);
    let armour_ele_pct = if transcendence {
        1.0
    } else {
        store.sum(ModType::Base, s.armour_applies_to_ele_pct, &ctx, sink) / 100.0
    };
    let armour_fire_pct = (armour_ele_pct
        + store.sum(ModType::Base, s.armour_applies_to_fire_pct, &ctx, sink) / 100.0)
        .max(0.0);
    let armour_cold_pct = (armour_ele_pct
        + store.sum(ModType::Base, s.armour_applies_to_cold_pct, &ctx, sink) / 100.0)
        .max(0.0);
    let armour_light_pct = (armour_ele_pct
        + store.sum(ModType::Base, s.armour_applies_to_light_pct, &ctx, sink) / 100.0)
        .max(0.0);
    let cap_applies = |pct: f64| if base.game == Game::Poe1 { pct.min(1.0) } else { pct };
    let [armour_fire_pct, armour_cold_pct, armour_light_pct] =
        [armour_fire_pct, armour_cold_pct, armour_light_pct].map(cap_applies);
    let malediction_less = if store.flag(s.enemy_malediction, &ctx) { 10.0 } else { 0.0 };
    let maddening_less = if store.flag(s.enemy_maddening_presence, &ctx) { 10.0 } else { 0.0 };
    let configured_sap = if ctx.condition(conds.enemy_sapped) { base.combat.enemy_sap_effect } else { 0.0 };
    let ground_sap = store.sum(ModType::Base, s.sap_base, &ctx, sink)
        * character_effect(&store, s.enemy_sap_effect, &ctx);
    let sap_lands = base.game == Game::Poe2 || !store.flag(s.enemy_elemental_ailment_immune, &ctx);
    let configured_sap = if sap_lands { configured_sap } else { 0.0 };
    let ground_sap = if sap_lands { ground_sap } else { 0.0 };
    let sap = configured_sap.max(ground_sap).min(20.0).floor().max(base.combat.sapped_by_summoner);
    let mut ailment_damage_mult = 1.0 - sap / 100.0;
    let debilitated = base.combat.enemy_debilitated || base.enemy_debilitated.is_some_and(|c| ctx.condition(c));
    for weakened in [debilitated, base.combat.enemy_malignant_madness] {
        ailment_damage_mult *= if weakened { 0.9 } else { 1.0 };
    }
    if ctx.condition(conds.enemy_chilled) && store.flag(s.chill_less_damage_dealt, &ctx) {
        let chill = match base.game {
            Game::Poe2 if base.combat.enemy_chill_effect <= 0.0 => 15.0,
            _ => base.combat.enemy_chill_effect.floor(),
        };
        ailment_damage_mult *= 1.0 - chill / 200.0;
    }
    let intimidate = 10.0 * (1.0 + store.sum(ModType::Inc, s.intimidate_effect, &ctx, sink) / 100.0).max(0.0);
    let intimidated_less = if base.game == Game::Poe2 && ctx.condition(conds.enemy_intimidated) { intimidate } else { 0.0 };
    let mut enemy_damage_mult = |stats: &[redux_mods::StatId]| -> f64 {
        let mut inc = -malediction_less - maddening_less - intimidated_less;
        let mut more = 1.0;
        for &stat in stats {
            inc += store.sum(ModType::Inc, stat, &ctx, sink);
            let to_enemy = if stat == s.enemy_damage { ailment_damage_mult } else { 1.0 };
            more *= store.more_with(stat, &ctx, 1.0, to_enemy, sink);
        }
        ((1.0 + inc / 100.0) * more).max(0.0)
    };
    let enemy_phys_mult = enemy_damage_mult(&[s.enemy_damage, s.enemy_phys_damage]);
    let enemy_ele_mult = enemy_damage_mult(&[s.enemy_damage, s.enemy_ele_damage]);
    let excommunicated = base.combat.options.excommunicated.is_some_and(|cond| ctx.condition(cond));
    let enemy_chaos_mult = if excommunicated { 0.0 } else { enemy_damage_mult(&[s.enemy_damage]) };
    let gained_ele_mult = enemy_damage_mult(&[s.enemy_damage, s.enemy_phys_damage, s.enemy_ele_damage]);
    let ele_to_chaos = store.sum(ModType::Base, s.ele_taken_as_chaos, &ctx, sink);
    let mut taken_as = [
        [
            0.0,
            store.sum(ModType::Base, s.phys_taken_as_lightning, &ctx, sink),
            store.sum(ModType::Base, s.phys_taken_as_cold, &ctx, sink),
            store.sum(ModType::Base, s.phys_taken_as_fire, &ctx, sink),
            store.sum(ModType::Base, s.phys_taken_as_chaos, &ctx, sink),
        ],
        [
            store.sum(ModType::Base, s.lightning_taken_as_phys, &ctx, sink),
            0.0,
            store.sum(ModType::Base, s.lightning_taken_as_cold, &ctx, sink),
            store.sum(ModType::Base, s.light_taken_as_fire, &ctx, sink),
            store.sum(ModType::Base, s.lightning_taken_as_chaos, &ctx, sink) + ele_to_chaos,
        ],
        [
            store.sum(ModType::Base, s.cold_taken_as_phys, &ctx, sink),
            store.sum(ModType::Base, s.cold_taken_as_lightning, &ctx, sink),
            0.0,
            store.sum(ModType::Base, s.cold_taken_as_fire, &ctx, sink),
            store.sum(ModType::Base, s.cold_taken_as_chaos, &ctx, sink) + ele_to_chaos,
        ],
        [
            store.sum(ModType::Base, s.fire_taken_as_phys, &ctx, sink),
            store.sum(ModType::Base, s.fire_taken_as_lightning, &ctx, sink),
            store.sum(ModType::Base, s.fire_taken_as_cold, &ctx, sink),
            0.0,
            store.sum(ModType::Base, s.fire_taken_as_chaos, &ctx, sink) + ele_to_chaos,
        ],
        [
            store.sum(ModType::Base, s.chaos_taken_as_phys, &ctx, sink),
            store.sum(ModType::Base, s.chaos_taken_as_lightning, &ctx, sink),
            store.sum(ModType::Base, s.chaos_taken_as_cold, &ctx, sink),
            store.sum(ModType::Base, s.chaos_taken_as_fire, &ctx, sink),
            0.0,
        ],
    ];
    for (i, row) in taken_as.iter_mut().enumerate() {
        row[i] = (100.0 - row.iter().sum::<f64>()).max(0.0);
        row.iter_mut().for_each(|share| *share /= 100.0);
    }

    let avg_evade_raw = hit_mix.blend(evade_kinds);
    let avg_evade_not_hit = worst_rolls(avg_evade_raw * 100.0, worst_of) / 100.0;
    let enemy_crit_inc =
        store.sum(ModType::Inc, s.enemy_crit_inc, &ctx, sink) + store.sum(ModType::Inc, s.enemy_own_crit_inc, &ctx, sink);
    let enemy_crit_chance =
        (base.enemy.crit_chance * (1.0 + enemy_crit_inc / 100.0) * (1.0 - avg_evade_not_hit)).clamp(0.0, 100.0);
    let enemy_crit_chance = if store.flag(s.enemy_never_crit, &ctx) {
        0.0
    } else if store.flag(s.enemy_always_crit, &ctx) {
        100.0
    } else if store.flag(s.enemy_crit_unlucky, &ctx) {
        enemy_crit_chance * enemy_crit_chance / 100.0
    } else {
        enemy_crit_chance
    };
    let crit_reduction = store.sum(ModType::Base, s.reduce_crit_damage, &ctx, sink).min(100.0);
    let enemy_hit_ctx = EvalContext { flags: ctx.flags | ModFlags::HIT, ..ctx.clone() };
    let enemy_crit_damage = ((base.enemy.crit_damage + store.sum(ModType::Base, s.enemy_crit_bonus, &enemy_hit_ctx, sink))
        * (1.0 + store.sum(ModType::Inc, s.enemy_crit_bonus, &enemy_hit_ctx, sink) / 100.0)
        * store.more(s.enemy_crit_bonus, &enemy_hit_ctx, sink))
    .max(0.0);
    let enemy_crit_effect =
        1.0 + (enemy_crit_chance / 100.0) * (enemy_crit_damage / 100.0) * (1.0 - crit_reduction / 100.0);
    let crit_share = 1.0 - (1.0 - enemy_crit_chance / 100.0) / enemy_crit_effect;
    let deflect_vs_crits = store.sum(ModType::Base, s.deflect_effect_vs_crits, &ctx, sink);
    let deflect_effect =
        deflect_effect + ((deflect_effect + deflect_vs_crits).min(100.0) - deflect_effect) * crit_share;

    let mut armour_defence = store.highest(s.armour_defence, &ctx);
    if store.flag(s.suppression_defends, &ctx) {
        let share = store.override_val(s.suppression_defends_share, &ctx, sink).unwrap_or(0.0);
        let armour = store.override_val(s.suppression_defends_armour, &ctx, sink).unwrap_or(100.0);
        if share * spell_suppression >= 100.0 * 100.0 {
            armour_defence = armour_defence.max(armour - 100.0);
        }
    }
    let crit_defence = store.highest(s.armour_defence_crits, &ctx);
    if crit_defence > armour_defence {
        armour_defence += (crit_defence - armour_defence) * crit_share;
    }
    let defended_armour = armour * (1.0 + armour_defence / 100.0);
    let armour_chaos_pct = store.sum(ModType::Base, s.armour_applies_to_chaos_pct, &ctx, sink) / 100.0;
    let armour_shares = [
        if transcendence || store.flag(s.armour_skips_phys, &ctx) { 0.0 } else { 1.0 },
        armour_light_pct,
        armour_cold_pct,
        armour_fire_pct,
        armour_chaos_pct,
    ];
    let mut other_armour = [
        (s.evasion_applies_physical, s.es_applies_physical),
        (s.evasion_applies_lightning, s.es_applies_lightning),
        (s.evasion_applies_cold, s.es_applies_cold),
        (s.evasion_applies_fire, s.es_applies_fire),
        (s.evasion_applies_chaos, s.es_applies_chaos),
    ]
    .map(|(from_evasion, from_es)| {
        evasion * store.sum(ModType::Base, from_evasion, &ctx, sink) / 100.0
            + energy_shield * store.sum(ModType::Base, from_es, &ctx, sink) / 100.0
    });
    for (total, share) in other_armour.iter_mut().zip(armour_shares) {
        let share = if base.game == Game::Poe1 { share.min(1.0) } else { share };
        *total = (*total + defended_armour * share).max(0.0);
    }
    let phys_from_ward = store.sum(ModType::Base, s.phys_reduction_from_ward, &ctx, sink);
    if phys_from_ward > 0.0 {
        other_armour[0] = ward * phys_from_ward / 100.0;
    }

    let reduction_max = store
        .override_val(s.damage_reduction_max, &ctx, sink)
        .unwrap_or(90.0)
        / 100.0;
    let phys_reduction_max = match store.highest(s.phys_reduction_cap, &ctx) {
        cap if cap > 0.0 => reduction_max.min(cap / 100.0),
        _ => reduction_max,
    };
    let reduction_caps = [phys_reduction_max, reduction_max, reduction_max, reduction_max, reduction_max];
    let hit_pdr = fixed_pdr.unwrap_or(flat_pdr + store.sum(ModType::Base, s.phys_reduction_when_hit, &ctx, sink) / 100.0);
    let flat_reductions = [hit_pdr, ele_dr, ele_dr, ele_dr, 0.0];
    let reductions: [f64; 5] = std::array::from_fn(|i| flat_reductions[i].clamp(0.0, reduction_caps[i]));

    let resist_mult = |resist: f64, pen: f64| {
        let after = match base.game {
            Game::Poe2 if resist > 0.0 => (resist - pen).max(0.0),
            Game::Poe2 => resist,
            Game::Poe1 => resist - pen,
        };
        1.0 - after / 100.0
    };
    let enemy_pen = |blocked, pen: f64| if hit_mix.over_time || store.flag(blocked, &ctx) { 0.0 } else { pen };
    let penetration = [
        0.0,
        enemy_pen(s.no_lightning_pen, base.enemy.lightning_pen),
        enemy_pen(s.no_cold_pen, base.enemy.cold_pen),
        enemy_pen(s.no_fire_pen, base.enemy.fire_pen),
        0.0,
    ];
    let resist_mults = [
        1.0,
        if store.flag(s.lightning_res_ignored, &ctx) {
            1.0
        } else {
            resist_mult(lightning_resist, penetration[survival::LIGHTNING])
        },
        resist_mult(cold_resist, penetration[survival::COLD]),
        resist_mult(fire_resist, penetration[survival::FIRE]),
        if ci { 0.0 } else { resist_mult(chaos_resist, 0.0) },
    ];

    let flat_all = store.sum(ModType::Base, s.damage_taken, &ctx, sink)
        + store.sum(ModType::Base, s.hit_damage_taken, &ctx, sink)
        + store.sum(ModType::Base, s.flat_taken_spells, &ctx, sink) * hit_mix.spells();
    let mut flats = [
        s.phys_damage_taken,
        s.lightning_damage_taken,
        s.cold_damage_taken,
        s.fire_damage_taken,
        s.chaos_damage_taken,
    ]
    .map(|stat| flat_all + store.sum(ModType::Base, stat, &ctx, sink));
    flats[survival::PHYSICAL] += store.sum(ModType::Base, s.flat_taken_attacks, &ctx, sink) * hit_mix.attacks()
        + store.sum(ModType::Base, s.flat_taken_projectiles, &ctx, sink) * hit_mix.projectile;

    let enemy = &base.enemy;
    let enemy_ctx = EvalContext { keyword_flags: redux_mods::KeywordFlags::all() & !redux_mods::KeywordFlags::MATCH_ALL, ..ctx.clone() };
    let mut enemy_sum = |stat| store.sum(ModType::Base, stat, &enemy_ctx, sink);
    let enemy_phys_in =
        enemy.phys_damage + (enemy_sum(s.enemy_added_phys_min) + enemy_sum(s.enemy_added_phys_max)) / 2.0;
    let enemy_lightning_in =
        enemy.lightning_damage + (enemy_sum(s.enemy_added_lightning_min) + enemy_sum(s.enemy_added_lightning_max)) / 2.0;
    let enemy_cold_in = enemy.cold_damage + (enemy_sum(s.enemy_added_cold_min) + enemy_sum(s.enemy_added_cold_max)) / 2.0;
    let enemy_fire_in = enemy.fire_damage + (enemy_sum(s.enemy_added_fire_min) + enemy_sum(s.enemy_added_fire_max)) / 2.0;
    let enemy_chaos_in = enemy.chaos_damage + (enemy_sum(s.enemy_added_chaos_min) + enemy_sum(s.enemy_added_chaos_max)) / 2.0;
    let converted = [
        0.0,
        enemy_sum(s.enemy_phys_convert_to_lightning),
        enemy_sum(s.enemy_phys_convert_to_cold),
        enemy_sum(s.enemy_phys_convert_to_fire),
        enemy_sum(s.enemy_phys_convert_to_chaos),
    ];
    let skill_total: f64 = enemy.skill_converts.iter().sum();
    let skill_scale = if skill_total > 100.0 { 100.0 / skill_total } else { 1.0 };
    let skill_converted = skill_total * skill_scale;
    let total_converted: f64 = converted.iter().sum();
    let conversion_room = 100.0 - skill_converted;
    let conversion_scale = if total_converted > conversion_room { conversion_room / total_converted } else { 1.0 };
    let phys_kept = 1.0 - (total_converted * conversion_scale + skill_converted) / 100.0;
    let elemental_bonus = match base.game {
        Game::Poe1 => 1.0 + ((f64::from(enemy.level) - 20.0) * 5.0).clamp(0.0, 300.0) / 100.0,
        Game::Poe2 => 1.0,
    };
    let by_skill: [f64; 5] = std::array::from_fn(|i| {
        enemy.skill_converts[i] * skill_scale * if i == survival::CHAOS { 1.0 } else { elemental_bonus }
    });
    let gained = [
        0.0,
        enemy_sum(s.enemy_gain_as_lightning) + enemy_sum(s.enemy_phys_gain_as_lightning),
        enemy_sum(s.enemy_gain_as_cold) + enemy_sum(s.enemy_phys_gain_as_cold),
        enemy_sum(s.enemy_gain_as_fire) + enemy_sum(s.enemy_phys_gain_as_fire),
        enemy_sum(s.enemy_gain_as_chaos) + enemy_sum(s.enemy_phys_gain_as_chaos),
    ];
    let enemy_gains: [f64; 5] =
        std::array::from_fn(|i| enemy_phys_in * (gained[i] + converted[i] * conversion_scale + by_skill[i]) / 100.0);
    let kept = [phys_kept, 1.0, 1.0, 1.0, 1.0];
    let enemy_damage_in = [
        enemy_phys_in,
        enemy_lightning_in,
        enemy_cold_in,
        enemy_fire_in,
        enemy_chaos_in,
    ];
    let total_enemy_dmg_in = enemy_damage_in.iter().sum::<f64>().max(1.0);
    let unlucky = store.sum(ModType::Base, s.enemy_unlucky_damage, &ctx, sink);
    let unlucky_mults = [
        s.enemy_unlucky_phys,
        s.enemy_unlucky_lightning,
        s.enemy_unlucky_cold,
        s.enemy_unlucky_fire,
        s.enemy_unlucky_chaos,
    ]
    .map(|stat| {
        let chance = (unlucky + store.sum(ModType::Base, stat, &ctx, sink)).min(100.0);
        1.0 - chance / 100.0 * 0.2 / 3.0
    });
    let enemy_mults = [enemy_phys_mult, enemy_ele_mult, enemy_ele_mult, enemy_ele_mult, enemy_chaos_mult];
    let gained_mults = [0.0, gained_ele_mult, gained_ele_mult, gained_ele_mult, enemy_phys_mult];
    let mana_shares = [phys_mom_extra, light_mom_extra, cold_mom_extra, fire_mom_extra, chaos_mom_extra]
        .map(|extra: f64| (mom_pct + extra).clamp(0.0, 100.0) / 100.0);
    let bypasses = [es_bypass, lightning_es_bypass, cold_es_bypass, fire_es_bypass, chaos_es_bypass];
    let incoming = |weight: f64| {
        std::array::from_fn(|i| survival::IncomingType {
            enemy_damage: (enemy_damage_in[i] * kept[i] + enemy_gains[i] * gained_mults[i] / enemy_mults[i].max(1e-9)) * weight * unlucky_mults[i],
            enemy_mult: enemy_mults[i],
            taken_as: taken_as[i],
            resist_mult: resist_mults[i],
            own_resist_mult: if i == survival::CHAOS { resist_mult(chaos_resist, 0.0) } else { resist_mults[i] },
            reduction: reductions[i],
            reduction_max: reduction_caps[i],
            overwhelm: if i == survival::PHYSICAL { base.combat.enemy_phys_overwhelm / 100.0 } else { 0.0 },
            armour: other_armour[i],
            flat: flats[i],
            taken_mult: taken_mults[i],
            mana_share: mana_shares[i],
            es_bypass: bypasses[i],
        })
    };
    let pools = survival::Survival {
        game: base.game,
        armour_ratio: r.armour_hit_factor,
        types: incoming(enemy_crit_effect),
        life,
        life_unreserved,
        life_recoverable,
        loss_prevented_pct: life_loss_prevented,
        loss_prevented_below_half_pct: life_loss_below_half,
        mana: mana_unreserved,
        energy_shield: recoverable_es,
        ward,
        ward_bypass: store.sum(ModType::Base, s.ward_bypass, &ctx, sink) / 100.0,
        ward_ignored_below: store.sum(ModType::Base, s.ward_bypass_below, &ctx, sink) / 100.0,
        ward_keep_chance: (store.sum(ModType::Base, s.ward_keep, &ctx, sink) / 100.0).min(1.0),
        es_protects_mana: eldritch_battery && base.game == Game::Poe1,
        eternal_life,
        mana_before_life: store.flag(s.mana_before_life, &ctx),
        chaos_doubles_es: base.game == Game::Poe2 && !store.flag(s.chaos_not_double_es, &ctx),
        shared_aegis,
        typed_aegis: [
            store.highest(s.phys_aegis_value, &ctx),
            store.highest(s.lightning_aegis_value, &ctx),
            store.highest(s.cold_aegis_value, &ctx),
            store.highest(s.fire_aegis_value, &ctx),
            0.0,
        ],
        elemental_aegis: ele_aegis,
        guard: guard_limit,
        guard_rate: if guard_limit > 0.0 { guard_rate } else { 0.0 },
        recoups: s.recoups.iter().map(|&stat| store.sum(ModType::Base, stat, &ctx, sink)).sum::<f64>() > 0.0,
        allies,
    };
    let shadowcloak = store.sum(ModType::Base, s.shadowcloak, &ctx, sink);
    let phys_max_hit = pools.max_hit(survival::PHYSICAL)
        + if shadowcloak > 0.0 { (shadowcloak / enemy_phys_mult.max(1e-9)).round() } else { 0.0 };
    let fire_max_hit = pools.max_hit(survival::FIRE);
    let cold_max_hit = pools.max_hit(survival::COLD);
    let lightning_max_hit = pools.max_hit(survival::LIGHTNING);
    let chaos_max_hit = if ci { f64::INFINITY } else { pools.max_hit(survival::CHAOS) };

    let block_taken_base = store.sum(ModType::Base, s.block_effect_taken, &ctx, sink);
    let block_mit_pct = if block_taken_base > 0.0 {
        (100.0 - block_taken_base).clamp(0.0, 100.0)
    } else if glancing_blows {
        35.0
    } else {
        100.0
    };
    let block_kinds = match base.game {
        _ if base.enemy.unblockable => [0.0; 5],
        Game::Poe1 if worst_of > 1.0 => {
            [base_block, raw_projectile_block, base_spell_block, base_spell_block, base_block].map(unlucky_poe1)
        }
        Game::Poe1 => [block_chance, projectile_block_chance, spell_block_chance, spell_block_chance, block_chance],
        Game::Poe2 => {
            let luck = if lucky_block && worst_of > 1.0 { 2.0 } else { 1.0 };
            let melee = if luck > 1.0 { base_block } else { block_chance };
            let spell_projectile = base_spell_block.max(poe2_projectile_block);
            let [projectile, spell, spell_projectile] =
                [poe2_projectile_block, base_spell_block, spell_projectile].map(|chance| worst_rolls(chance, worst_of));
            let melee = worst_rolls(melee, worst_of / luck);
            [melee, projectile, spell, spell_projectile, melee]
        }
    };
    let avg_block_frac = hit_mix.blend(block_kinds) / 100.0;
    let block_effect = 1.0 - avg_block_frac * (block_mit_pct / 100.0);
    let suppress_frac = if fully_suppressed {
        0.0
    } else {
        (eff_spell_suppression / 100.0) * hit_mix.spells()
    };
    let suppression_effect = 1.0 - suppress_frac * (suppression_effect / 100.0);
    let deflect_effect_mult = if base.game == Game::Poe2 && deflect_chance > 0.0 && !sure_deflect {
        1.0 - (deflect_chance * deflect_effect) / 10_000.0
    } else {
        1.0
    };
    let avoid_projectiles = store.sum(ModType::Base, s.avoid_projectiles, &ctx, sink).clamp(0.0, 75.0);
    let avoid_types = [s.avoid_phys, s.avoid_lightning, s.avoid_cold, s.avoid_fire, s.avoid_chaos]
        .map(|stat| store.sum(ModType::Base, stat, &ctx, sink).clamp(0.0, 75.0));
    let typed_avoidance = avoid_types.iter().any(|&chance| chance > 0.0);
    let configured = pools.configured_hit();
    if B::RECORDS {
        sink.drain_steps(pools.drain_steps([phys_max_hit, lightning_max_hit, cold_max_hit, fire_max_hit, chaos_max_hit]));
    }
    let avoided: [f64; survival::DAMAGE_TYPES] = std::array::from_fn(|i| {
        if typed_avoidance {
            worst_rolls((avoid_types[i] + avoid_projectiles * hit_mix.projectiles()).min(75.0), worst_of)
        } else {
            0.0
        }
    });
    let mitigated: [f64; survival::DAMAGE_TYPES] = std::array::from_fn(|i| {
        configured[i] * (block_effect * suppression_effect * deflect_effect_mult * (1.0 - avoided[i] / 100.0))
    });
    let gain = if base.combat.disable_ehp_gain_on_block {
        None
    } else {
        let suppressed_share = eff_spell_suppression / 100.0 * hit_mix.spells();
        let life_gains = !store.flag(s.no_life_outside_leech, &ctx);
        let life_on_block = store.sum(ModType::Base, s.life_on_block, &ctx, sink)
            + (life * store.sum(ModType::Base, s.life_on_block_pct, &ctx, sink) / 100.0).ceil();
        let life_on_suppress = store.sum(ModType::Base, s.life_on_suppress, &ctx, sink);
        let es_on_block = store.sum(ModType::Base, s.es_on_block, &ctx, sink)
            + store.sum(ModType::Base, s.es_on_spell_block, &ctx, sink) * hit_mix.spells()
            + (energy_shield * store.sum(ModType::Base, s.es_on_block_pct, &ctx, sink) / 100.0).ceil()
            + (armour * store.sum(ModType::Base, s.es_on_block_armour_pct, &ctx, sink) / 100.0).ceil();
        let gain = survival::GainWhenHit {
            life: if life_gains { life_on_block * avg_block_frac + life_on_suppress * suppressed_share } else { 0.0 },
            mana: store.sum(ModType::Base, s.mana_on_block, &ctx, sink) * avg_block_frac,
            energy_shield: es_on_block * avg_block_frac
                + store.sum(ModType::Base, s.es_on_suppress, &ctx, sink) * suppressed_share,
            missing_life: store.sum(ModType::Base, s.missing_life_before_hit, &ctx, sink) / 100.0,
            missing_mana: store.sum(ModType::Base, s.missing_mana_before_hit, &ctx, sink) / 100.0,
        };
        let survives_one = base.game == Game::Poe2 || pools.hits_to_die(&configured, None) > 1.0;
        survives_one.then_some(gain)
    };
    let num_mitigated_hits = pools.hits_to_die(&mitigated, gain);
    if B::RECORDS && !hit_mix.over_time && num_mitigated_hits.is_finite() {
        let taken = pools.taken_until_dead(&mitigated, gain);
        let companion = &pools.allies[Ally::Companion as usize];
        sink.outputs([
            ("PhysicalRecoupableDamageTaken", taken.recoupable[survival::PHYSICAL]),
            ("LightningRecoupableDamageTaken", taken.recoupable[survival::LIGHTNING]),
            ("ColdRecoupableDamageTaken", taken.recoupable[survival::COLD]),
            ("FireRecoupableDamageTaken", taken.recoupable[survival::FIRE]),
            ("ChaosRecoupableDamageTaken", taken.recoupable[survival::CHAOS]),
            ("LifeLossLostOverTime", taken.life_loss_prevented),
            ("LifeBelowHalfLossLostOverTime", taken.life_loss_prevented_below_half),
            ("StepCompanionLife", companion.life),
            ("StepCompanionShare", companion.share * 100.0),
        ]);
    }

    let atk_dodge = store.sum(ModType::Base, s.attack_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let dodge_from_suppression = if store.flag(s.suppression_to_dodge, &ctx) {
        store.sum(ModType::Base, s.spell_suppression, &ctx, sink) / 2.0
    } else {
        0.0
    };
    let spl_dodge =
        (store.sum(ModType::Base, s.spell_dodge, &ctx, sink) + dodge_from_suppression).clamp(0.0, 75.0) / 100.0;
    let elusive_effect = {
        let mut inc = store.sum(ModType::Inc, s.elusive_effect, &ctx, sink)
            + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink)
            + store.highest(s.elusive_effect, &ctx);
        if !skill.unusable && store.flag(s.supported_by_nightblade, &ctx) {
            inc += store.sum(ModType::Inc, s.nightblade_elusive_effect, &ctx, sink);
        }
        let start = (1.0 + inc / 100.0).max(0.0)
            * store.more(s.elusive_effect, &ctx, sink)
            * store.more(s.buff_effect_on_self, &ctx, sink);
        let lowest = store.override_val(s.elusive_effect_min, &ctx, sink).unwrap_or(0.0) / 100.0;
        let rise_time = store.sum(ModType::Base, s.elusive_rise_time, &ctx, sink);
        let rate_of_rise = 0.2 / (1.0 + store.sum(ModType::Inc, s.elusive_loss_slower, &ctx, sink) / 100.0);
        if let Some(chosen) = base.combat.options.elusive_effect {
            (chosen / 100.0).min(start + rate_of_rise * rise_time)
        } else if rise_time > 0.0 {
            let rate = rate_of_rise;
            let peak = start + rate * rise_time;
            let fall_time = (peak - lowest) / rate;
            ((start + peak) / 2.0 * rise_time + (peak + lowest) / 2.0 * fall_time) / (rise_time + fall_time)
        } else {
            (start + lowest) / 2.0
        }
    };
    let elusive = base.game == Game::Poe1 && ctx.condition(conds.elusive);
    let elusive_avoid = if elusive {
        (15.0 * elusive_effect).floor()
    } else {
        0.0
    };
    let avoid_all = (store.sum(ModType::Base, s.avoid_all_damage, &ctx, sink) + elusive_avoid)
        .clamp(0.0, 75.0)
        / 100.0;
    let avoid_projectile = if typed_avoidance { 0.0 } else { avoid_projectiles / 100.0 };
    let [atk_dodge, spl_dodge] = [atk_dodge, spl_dodge].map(|dodge| if base.enemy.undodgeable { 0.0 } else { dodge });
    let dodge_kinds = [atk_dodge, atk_dodge, spl_dodge, spl_dodge, 0.0];
    let not_evaded: [f64; 5] = std::array::from_fn(|kind| (1.0 - evade_kinds[kind]) * (1.0 - dodge_kinds[kind]));
    let mut through = not_evaded;
    through[1] *= 1.0 - avoid_projectile;
    through[3] *= 1.0 - avoid_projectile;
    let missed: [f64; 5] = std::array::from_fn(|kind| {
        let avoided = if matches!(kind, 1 | 3) { avoid_projectile } else { 0.0 };
        100.0 - not_evaded[kind] * (1.0 - avoid_all) * (1.0 - avoided) * 100.0
    });
    let blocked = hit_mix.blend(std::array::from_fn(|kind| not_evaded[kind] * block_kinds[kind])) / 100.0;
    let enemy_slow = {
        let mut slow_mult = 1.0;
        store.for_each_matching(s.slow_magnitude, ModType::Inc, &ctx, |value, source| {
            if !SKILL_SOURCES.contains(&source) {
                slow_mult += value / 100.0;
            }
        });
        store.for_each_matching(s.slow_magnitude, ModType::More, &ctx, |value, source| {
            if !SKILL_SOURCES.contains(&source) {
                slow_mult *= 1.0 + value / 100.0;
            }
        });
        let chains = (store.sum(ModType::Inc, s.enemy_temporal_chains, &ctx, sink) * slow_mult).max(-75.0);
        let is_chilled = ctx.condition(conds.enemy_chilled);
        let slowed_by_ailments = match base.game {
            Game::Poe1 => {
                let chill = if is_chilled { base.combat.enemy_chill_effect } else { 0.0 };
                chill + if ctx.condition(conds.enemy_frozen) { 70.0 } else { 0.0 }
            }
            Game::Poe2 => {
                let chill = if is_chilled { enemy_chill_poe2(base, &store, &ctx, sink) } else { 0.0 };
                chill * slow_mult * if base.enemy.is_boss { 0.5 } else { 1.0 }
            }
        };
        if B::RECORDS {
            let frozen = if base.game == Game::Poe1 && ctx.condition(conds.enemy_frozen) { 70.0 } else { 0.0 };
            sink.outputs([("StepEnemyChillSlow", slowed_by_ailments - frozen), ("StepEnemyFreezeSlow", frozen)]);
        }
        let maddened = [base.combat.enemy_malignant_madness, store.flag(s.enemy_maddening_presence, &ctx)];
        let maddened = maddened.iter().filter(|&&on| on).count() as f64 * 10.0;
        chains + store.sum(ModType::Inc, s.enemy_action_speed, &ctx, sink) - slowed_by_ailments - maddened
    };
    let enemy_skill_time = base.enemy.skill_time / (1.0 + enemy_slow / 100.0).max(0.0);
    let blocks_per_second = blocked * (1.0 + enemy_slow / 100.0).max(0.0) / base.enemy.skill_time.max(0.001);
    let avoided_hits = worst_rolls(100.0 * (1.0 - hit_mix.blend(through) * (1.0 - avoid_all)), worst_of);
    let hit_through_prob = (1.0 - avoided_hits / 100.0).max(1e-6);
    let total_num_hits = num_mitigated_hits / hit_through_prob;
    let total_ehp = if hit_mix.over_time { 0.0 } else { total_num_hits * total_enemy_dmg_in };

    let avoid_chill = store.sum(ModType::Base, s.avoid_chill, &ctx, sink)
        + store.sum(ModType::Base, s.avoid_ailments, &ctx, sink)
        + store.sum(ModType::Base, s.avoid_elemental_ailments, &ctx, sink)
        + if store.flag(s.shock_avoid_is_shared, &ctx) { store.sum(ModType::Base, s.avoid_shock, &ctx, sink) } else { 0.0 }
        + if store.flag(s.suppression_avoids_ailments, &ctx) { spell_suppression / 2.0 } else { 0.0 };
    let chill_avoided = base.game == Game::Poe1 && (avoid_chill >= 100.0
            || store.flag(s.chill_immune, &ctx)
            || store.flag(s.elemental_ailment_immune, &ctx));
    let chill_action_speed = base.combat.self_chill.filter(|_| !chill_avoided).map_or(0.0, |chill| {
        let effect = (1.0 + store.sum(ModType::Inc, s.self_chill_effect, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.self_chill_effect, &ctx, sink);
        let max = store.override_val(s.chill_max, &ctx, sink).unwrap_or(30.0);
        let slow = (chill * effect).floor().min(max);
        let potency = (1.0 + store.sum(ModType::Inc, s.slow_effect_on_self, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.slow_effect_on_self, &ctx, sink);
        if store.flag(s.self_chill_reversed, &ctx) { slow } else { -slow * potency }
    });
    let freeze_action_speed = if base.combat.self_frozen {
        let effect = (1.0 + store.sum(ModType::Inc, s.self_chill_effect, &ctx, sink) / 100.0)
            * store.more(s.self_chill_effect, &ctx, sink);
        -(70.0 * effect).floor().max(0.0)
    } else {
        0.0
    };
    let action_speed_inc = store.sum(ModType::Inc, s.action_speed, &ctx, sink)
        + chill_action_speed
        + freeze_action_speed
        + if has_poe1_tailwind {
            let inc = store.sum(ModType::Inc, s.tailwind_effect_on_self, &ctx, sink)
                + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink);
            (8.0 * (1.0 + inc / 100.0)).floor()
        } else {
            0.0
        };
    let minimum_action_speed = store.highest(s.minimum_action_speed, &ctx) / 100.0;
    let action_speed_mult = (1.0 + action_speed_inc / 100.0).max(0.25).max(minimum_action_speed);

    let onslaught_scale = base.onslaught_scale
        + (store.sum(ModType::Inc, s.onslaught_effect, &ctx, sink) + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink))
            / 100.0;
    let onslaught_ms = if has_onslaught {
        let base_ms = match base.game {
            Game::Poe1 => 20.0,
            Game::Poe2 => 10.0,
        };
        (base_ms * onslaught_scale).floor()
    } else {
        0.0
    };
    let adr_ms = if has_adrenaline { 25.0 } else { 0.0 };
    let tailwind_ms = tailwind_stacks * 1.0;
    let elusive_ms = if elusive { (30.0 * elusive_effect).floor() } else { 0.0 };
    let surge_ms = if has_arcane_surge && base.game == Game::Poe1 && store.flag(s.arcane_surge_moves, &ctx) {
        arcane_surge_cast_speed
    } else {
        0.0
    };
    let lasting_ms = store.sum(ModType::Inc, s.speed_from_evasion, &ctx, sink);
    let on_foot = EvalContext { flags: ModFlags::empty(), keyword_flags: redux_mods::KeywordFlags::empty(), ..ctx.clone() };
    let ms_inc =
        store.sum(ModType::Inc, s.movement_speed, &on_foot, sink) + lasting_ms + onslaught_ms + adr_ms + tailwind_ms + elusive_ms + surge_ms;
    let ms_more = store.more(s.movement_speed, &on_foot, sink);
    let movement_penalty =
        if base.ignores_movement_penalty.is_some_and(|c| ctx.condition(c)) { 0.0 } else { base.movement_penalty };
    let movement_speed_mod = match base.game {
        Game::Poe2 if store.flag(s.only_sprint_speed, &ctx) => {
            let mut without = ctx.clone();
            without.set_stat_value(s.spirit, 0.0);
            let from_spirit = store.sum(ModType::Inc, s.movement_speed, &ctx, sink)
                - store.sum(ModType::Inc, s.movement_speed, &without, sink);
            1.0 + (lasting_ms + from_spirit) / 100.0
        }
        Game::Poe1 if store.override_val(s.movement_speed, &ctx, sink).is_some() => {
            store.override_val(s.movement_speed, &ctx, sink).unwrap_or(1.0)
        }
        Game::Poe1 => {
            (1.0 + (ms_inc - movement_penalty) / 100.0).max(0.0) * ms_more
        }
        Game::Poe2 => {
            let v = (1.0 - movement_penalty / 100.0)
                * (1.0 + ms_inc / 100.0).max(0.0)
                * ms_more;
            (v * 1000.0).round() / 1000.0
        }
    };

    let eff = skill.damage_effectiveness;
    let eb_min = store.sum(ModType::Base, s.energy_blade_min, &ctx, sink);
    let eb_max = store.sum(ModType::Base, s.energy_blade_max, &ctx, sink);
    let uses_shield = !is_off_hand && ctx.condition(conds.off_hand_attack);
    let use_energy_blade = skill.is_attack && eb_max > 0.0 && !uses_shield;
    let blade_damage = if eb_max > 0.0 {
        let more = store.more(s.energy_blade_damage, &ctx, sink);
        [eb_min, eb_max].map(|amount| (amount * more).floor())
    } else {
        [0.0; 2]
    };
    let own_energy_blade = blade_damage.map(|amount| if use_energy_blade { amount * eff } else { 0.0 });
    let spell_blade = blade_damage.map(|amount| skill.energy_blade_shares.iter().map(|share| (amount * share).floor()).sum::<f64>() * eff);
    if B::RECORDS && blade_damage[1] > 0.0 {
        let added = blade_damage.map(|amount| skill.energy_blade_shares.iter().map(|share| (amount * share).floor()).sum::<f64>());
        sink.outputs([("StepBladeMin", added[0]), ("StepBladeMax", added[1])]);
    }
    let min_dmg_more = store.more(s.min_damage, &ctx, sink);
    let max_dmg_more = store.more(s.max_damage, &ctx, sink);
    let min_phys_more = store.more(s.min_phys_damage, &ctx, sink);
    let max_phys_more = store.more(s.max_phys_damage, &ctx, sink);
    let min_light_more = store.more(s.min_light_damage, &ctx, sink);
    let max_light_more = store.more(s.max_light_damage, &ctx, sink);
    let mut spreads = [0.0f64; 5];
    let pride_impale_extra = if base.reservation.has_pride {
        store.sum(ModType::Base, s.pride_impale_stacks, &ctx, sink)
    } else {
        0.0
    };
    let most_impales = (5.0 + store.sum(ModType::Base, s.impale_stacks_max, &ctx, sink) + pride_impale_extra).max(0.0)
        * (1.0 + store.sum(ModType::Base, s.impale_extra_duration_chance, &ctx, sink) / 100.0);
    let impales_on_enemy = skill.impale_stacks.map_or(most_impales, |stacks| stacks.min(most_impales));
    if base.game == Game::Poe1 {
        ctx.set_stat_value(s.impale_stacks_on_enemy, impales_on_enemy);
    }
    let added_as = if store.flag(s.added_damage_as_lightning, &ctx) {
        Some(s.lightning_min)
    } else if store.flag(s.added_damage_as_cold, &ctx) {
        Some(s.cold_min)
    } else {
        None
    };
    let mut add_avg = |min_stat, max_stat, base_min: f64, base_max: f64, sink: &mut B| -> f64 {
        let (min_dmg_more, max_dmg_more) = if base.game == Game::Poe2 {
            (1.0, 1.0)
        } else if min_stat == s.phys_min {
            (min_dmg_more * min_phys_more, max_dmg_more * max_phys_more)
        } else if min_stat == s.lightning_min {
            (min_dmg_more * min_light_more, max_dmg_more * max_light_more)
        } else {
            (min_dmg_more, max_dmg_more)
        };
        let types = [s.phys_min, s.lightning_min, s.cold_min, s.fire_min, s.chaos_min];
        let kind = types.iter().position(|t| *t == min_stat);
        let from_charges = |is_max: bool| -> f64 {
            let own = skill.charge_damage.iter().filter(|d| Some(d.kind) == kind && d.is_max == is_max);
            own.map(|d| d.per_charge * ctx.stat_value(d.charges)).sum()
        };
        let from_weapon = |end: usize| -> f64 {
            let own = kind.map_or(0.0, |kind| skill.weapon_added[kind][end]);
            match added_as {
                None => 0.0,
                Some(target) if target == min_stat => skill.weapon_added.iter().map(|added| added[end]).sum::<f64>() - own,
                Some(_) => -own,
            }
        };
        let (base_min, base_max) =
            (base_min + from_charges(false) + from_weapon(0), base_max + from_charges(true) + from_weapon(1));
        let maxima = [s.phys_max, s.lightning_max, s.cold_max, s.fire_max, s.chaos_max];
        let mut added = |own, all: [redux_mods::StatId; 5]| match added_as {
            None => store.sum(ModType::Base, own, &ctx, sink),
            Some(target) => {
                let types = if target == min_stat { &all[..] } else { &[own][..] };
                store.gathered_added(own, types, target == min_stat, skill.skill_id.starts_with("ElementalHit"), &ctx)
            }
        };
        let lo = (base_min + added(min_stat, types) * eff) * min_dmg_more;
        let hi = (base_max + added(max_stat, maxima) * eff) * max_dmg_more;
        if let Some(i) = kind {
            spreads[i] = (hi - lo).max(0.0) * 0.5;
        }
        ((lo + hi) * 0.5).max(0.0)
    };
    let weapon_acc_phys = if skill.is_attack && !skill.is_shield_skill && skill.weapon_accuracy_flat > 0.0 {
        let pct = store.sum(ModType::Base, s.weapon_acc_as_phys_pct, &ctx, sink);
        if pct > 0.0 {
            (skill.weapon_accuracy_flat * pct / 100.0).ceil() * eff
        } else {
            0.0
        }
    } else {
        0.0
    };
    let weapon_phys_to_spells = if skill.is_spell {
        let share = store.sum(ModType::Base, s.weapon_phys_to_spells_pct, &ctx, sink) / 100.0;
        let (low, high) = base.main_weapon_phys;
        ((low * share).floor() * eff, (high * share).floor() * eff)
    } else {
        (0.0, 0.0)
    };
    if B::RECORDS && eff > 0.0 {
        sink.outputs([("StepWeaponPhysicalMin", weapon_phys_to_spells.0 / eff), ("StepWeaponPhysicalMax", weapon_phys_to_spells.1 / eff)]);
    }
    let (mana_chaos_min, mana_chaos_max) = if skill.is_attack {
        let m100 = (mana / 100.0).floor();
        (
            store.sum(ModType::Base, s.atk_chaos_min_per_100_mana, &ctx, sink) * m100 * eff,
            store.sum(ModType::Base, s.atk_chaos_max_per_100_mana, &ctx, sink) * m100 * eff,
        )
    } else {
        (0.0, 0.0)
    };
    let ephem_light_max = if skill.is_attack {
        let pct = store.sum(ModType::Base, s.weapon_max_light_pct_of_es, &ctx, sink);
        if pct > 0.0 {
            (energy_shield * (pct / 100.0)).ceil() * eff
        } else {
            0.0
        }
    } else {
        0.0
    };
    let mut pool_damage = [0.0; 5];
    pool_damage[CHAOS] = life * skill.life_as_base_chaos + energy_shield * skill.es_as_base_chaos;
    pool_damage[LIGHT] = (mana * skill.mana_as_base_lightning).ceil();
    let sacrificed_life = (life_unreserved * skill.sacrificed_life_as_chaos).floor();
    pool_damage[CHAOS] += sacrificed_life * eff;
    if B::RECORDS {
        sink.outputs([("StepSacrificedLife", sacrificed_life)]);
    }
    if let Some(rule) = &skill.rule {
        let (kind, amount) = rule.added_base(&skill.skill_id, life, mana_unreserved);
        pool_damage[kind] += amount;
    }
    let (raw_phys, raw_fire, raw_cold, raw_light, raw_chaos) = if use_energy_blade {
        (
            add_avg(s.phys_min, s.phys_max, 0.0, 0.0, sink),
            add_avg(s.fire_min, s.fire_max, 0.0, 0.0, sink),
            add_avg(s.cold_min, s.cold_max, 0.0, 0.0, sink),
            add_avg(s.lightning_min, s.lightning_max, own_energy_blade[0], own_energy_blade[1], sink),
            add_avg(s.chaos_min, s.chaos_max, mana_chaos_min, mana_chaos_max, sink),
        )
    } else {
        (
            add_avg(
                s.phys_min,
                s.phys_max,
                skill.base_phys_min + weapon_acc_phys + weapon_phys_to_spells.0,
                skill.base_phys_max + weapon_acc_phys + weapon_phys_to_spells.1,
                sink,
            ),
            add_avg(s.fire_min, s.fire_max, skill.base_fire_min + pool_damage[FIRE], skill.base_fire_max + pool_damage[FIRE], sink),
            add_avg(s.cold_min, s.cold_max, skill.base_cold_min, skill.base_cold_max, sink),
            add_avg(
                s.lightning_min,
                s.lightning_max,
                skill.base_lightning_min + pool_damage[LIGHT] + spell_blade[0],
                skill.base_lightning_max + pool_damage[LIGHT] + ephem_light_max + spell_blade[1],
                sink,
            ),
            add_avg(
                s.chaos_min,
                s.chaos_max,
                skill.base_chaos_min + mana_chaos_min + pool_damage[CHAOS],
                skill.base_chaos_max + mana_chaos_max + pool_damage[CHAOS],
                sink,
            ),
        )
    };

    let avatar_of_fire = store.flag(s.avatar_of_fire, &ctx);
    let eviscerate_strikes = if skill.eviscerate_strikes_per_charge > 0.0 {
        skill.eviscerate_strikes_per_charge
            * (frenzy_charges - f_min).max(0.0)
            * ctx.stat_value(s.consumed_frenzy_charge_effect)
            / 100.0
    } else {
        0.0
    };
    let eviscerate_speed_more = if eviscerate_strikes > 0.0 {
        eviscerate_strikes / (1.0 + eviscerate_strikes / 5.8)
    } else {
        1.0
    };
    let sequence_strikes = skill.repeat_strikes.map_or(eviscerate_strikes, |repeat| {
        let consumed = ctx.stat_value(s.mult_removable_power) * ctx.stat_value(s.consumed_power_charge_effect) / 100.0;
        repeat.base + repeat.per_power_charge * consumed
    });
    let strikes_per_use = if sequence_strikes > 0.0 { sequence_strikes } else { 1.0 };
    if B::RECORDS {
        sink.outputs([("StepStrikes", strikes_per_use)]);
    }
    let repeat_speed_more = skill
        .repeat_strikes
        .filter(|_| strikes_per_use > 1.0)
        .map_or(1.0, |repeat| strikes_per_use / (1.0 + (strikes_per_use - 1.0) / (1.0 + repeat.more_speed / 100.0)));
    let fort_atk_spd_inc = if skill.is_attack {
        fort_above_20 * store.sum(ModType::Base, s.atk_speed_per_fort_above_20, &ctx, sink)
    } else {
        0.0
    };
    let minion_spd_inc = if skill.is_attack && store.flag(s.minion_speed_applies_to_player, &ctx) {
        let frenzied = if base.combat.feeding_frenzy { 10.0 } else { 0.0 };
        store.sum(ModType::Inc, s.minion_speed, &ctx, sink) + frenzied
    } else {
        0.0
    };
    let sands_of_time_inc = if store.flag(s.sands_of_time, &ctx) {
        let effect = 1.0 + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink) / 100.0;
        if B::RECORDS {
            sink.outputs([("StepTimeArea", ((61.0 - base.combat.sands_of_time_speed) * effect).floor())]);
        }
        (base.combat.sands_of_time_speed * effect).floor()
    } else {
        0.0
    };
    let acts = !ctx.flags.contains(ModFlags::THORNS);
    let mut speed_inc = store.sum(ModType::Inc, s.speed, &ctx, sink)
        + fort_atk_spd_inc
        + sands_of_time_inc
        + minion_spd_inc
        + if has_onslaught && acts {
            (20.0 * onslaught_scale).floor()
        } else {
            0.0
        }
        + if has_adrenaline && acts { 25.0 } else { 0.0 }
        + tailwind_stacks * 2.0;
    let buffed_cast_speed = if has_onslaught { (20.0 * onslaught_scale).floor() } else { 0.0 }
        + if has_adrenaline { 25.0 } else { 0.0 }
        + match base.game {
            Game::Poe1 => frenzy_charges * 4.0 + if has_arcane_surge { arcane_surge_cast_speed } else { 0.0 },
            Game::Poe2 => 0.0,
        };
    let is_totem = skill.flags.contains(ModFlags::TOTEM);
    let own_action_speed = match !is_totem {
        true if skill.is_triggered => 1.0,
        true => action_speed_mult,
        false if has_poe1_tailwind => 1.08,
        false => 1.0,
    };
    let mut speed_more = store.more(s.speed, &ctx, sink);
    if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        speed_inc += frenzy_charges * 4.0;
    }
    if has_arcane_surge && (skill.is_spell || ctx.flags.contains(ModFlags::CAST)) {
        speed_inc += arcane_surge_cast_speed;
    }
    if ctx.keyword_flags.contains(redux_mods::KeywordFlags::WARCRY) {
        let shared = sands_of_time_inc + if has_onslaught { (20.0 * onslaught_scale).floor() } else { 0.0 };
        speed_inc = store.sum(ModType::Inc, s.warcry_speed, &ctx, sink) + shared;
        speed_more = store.more(s.warcry_speed, &ctx, sink);
    }
    if skill.is_attack && store.flag(s.cast_speed_applies_to_attacks, &ctx) {
        let improved = store.highest(s.improved_cast_speed_applies_to_attacks, &ctx);
        let share = if improved > 0.0 { improved / 100.0 } else { 1.0 };
        let mut any_ctx = ctx.clone();
        any_ctx.flags = ModFlags::empty();
        any_ctx.keyword_flags = redux_mods::KeywordFlags::empty();
        let mut cast_ctx = any_ctx.clone();
        cast_ctx.flags = ModFlags::CAST;
        let mut cast_only = store.sum(ModType::Inc, s.speed, &cast_ctx, &mut NoopBreakdown)
            - store.sum(ModType::Inc, s.speed, &any_ctx, &mut NoopBreakdown);
        if has_onslaught {
            cast_only += (20.0 * onslaught_scale).floor();
        }
        if base.game == Game::Poe1 {
            cast_only += frenzy_charges * 4.0;
            if has_arcane_surge {
                cast_only += arcane_surge_cast_speed;
            }
        }
        speed_inc += cast_only * share;
    }
    if base.game == Game::Poe1 && base.combat.dual_wielding && skill.is_attack && !skill.flags.contains(ModFlags::MINION) {
        let doubled = base.doubled_dual_wield_speed.is_some_and(|c| ctx.condition(c));
        speed_more *= if doubled { 1.20 } else { 1.10 };
    }
    let sequential_shots = skill.sequential_time_per_projectile.map(|_| {
        if store.flag(s.single_projectile, &ctx) {
            1.0
        } else {
            ((1.0 + store.sum(ModType::Base, s.projectile_count, &ctx, sink)) * store.more(s.projectile_count, &ctx, sink))
                .floor()
                .max(1.0)
        }
    });
    let sequential_time = 1.0
        + skill.sequential_time_per_projectile.unwrap_or(0.0) * sequential_shots.unwrap_or(0.0) / 100.0;
    let mut use_timing = None;
    let throws_mines = skill.flags.contains(ModFlags::MINE);
    let throws_traps = skill.flags.contains(ModFlags::TRAP);
    let raw_speed = if let Some(tr) = skill.trigger_rate {
        tr
    } else if throws_traps && !throws_mines {
        let mut t_inc = store.sum(ModType::Inc, s.trap_throwing_speed, &ctx, sink);
        if store.flag(s.cast_speed_applies_to_traps, &ctx) {
            let mut cast_ctx = ctx.clone();
            cast_ctx.flags = ModFlags::CAST;
            cast_ctx.keyword_flags = redux_mods::KeywordFlags::empty();
            t_inc += store.sum(ModType::Inc, s.speed, &cast_ctx, &mut NoopBreakdown) + buffed_cast_speed;
        }
        let t_more = store.more(s.trap_throwing_speed, &ctx, sink);
        let throwing_time = store.more(s.trap_throwing_time, &ctx, sink);
        let speed = (skill.base_speed / throwing_time * (1.0 + t_inc / 100.0).max(0.0) * t_more * action_speed_mult)
            .clamp(0.05, SERVER_TICK_RATE);
        let count = thrown_per_use(&store, s.trap_throw_count, skill.cooldown, &ctx);
        if B::RECORDS {
            sink.outputs([("StepThrowTime", 1.0 / speed), ("StepThrowCount", count)]);
        }
        speed * count
    } else if throws_mines {
        let m_inc = store.sum(ModType::Inc, s.mine_laying_speed, &ctx, sink);
        let m_more = store.more(s.mine_laying_speed, &ctx, sink);
        let count = thrown_per_use(&store, s.mine_throw_count, skill.cooldown, &ctx);
        let throwing_time = store.more(s.mine_throwing_time, &ctx, sink) * (1.0 + (count - 1.0).max(0.0) * 0.1);
        let laying_speed = (1.0 + m_inc / 100.0).max(0.0) * m_more * action_speed_mult;
        let traps = if throws_traps { thrown_per_use(&store, s.trap_throw_count, skill.cooldown, &ctx) } else { 1.0 };
        let speed = skill.base_speed / throwing_time * laying_speed;
        let speed = speed.clamp(0.05, SERVER_TICK_RATE);
        if B::RECORDS {
            sink.outputs([("StepThrowTime", 1.0 / speed), ("StepThrowCount", count)]);
        }
        speed * count * traps
    } else if let Some(charge_time) = skill.charge_time {
        let moving = if skill.flags.contains(ModFlags::TOTEM) { 1.0 } else { movement_speed_mod };
        (own_action_speed * moving / charge_time).max(0.05)
    } else {
        let sk_speed = if use_energy_blade {
            skill.energy_blade_speed
        } else {
            skill.base_speed
        };
        let speed_mult = if skill.fixed_attack_speed {
            1.0
        } else {
            (1.0 + speed_inc / 100.0).max(0.0) * speed_more * whole_percent(eviscerate_speed_more * repeat_speed_more)
        };
        let added_time = store.sum(ModType::Base, s.total_attack_time, &ctx, sink)
            + store.sum(ModType::Base, s.total_cast_time, &ctx, sink);
        let use_time = 1.0 / (sk_speed * whole_percent(speed_mult)).max(1e-9) + added_time;
        use_timing = Some((sk_speed, speed_mult, added_time));
        (own_action_speed / use_time.max(1e-9) / sequential_time).max(0.05)
    };
    let mut use_interval = 0.0;
    let base_eff_speed = if skill.fixed_cast_time {
        skill.base_speed
    } else if skill.cooldown > 0.0 {
        let cdr_inc = store.sum(ModType::Inc, s.cooldown_recovery, &ctx, sink)
            + if skill.is_grenade {
                store.sum(ModType::Inc, s.grenade_cdr, &ctx, sink)
            } else {
                0.0
            };
        let recovery = (1.0 + cdr_inc / 100.0) * store.more(s.cooldown_recovery, &ctx, sink);
        let taken_off = if skill.cooldown_from_supports {
            0.0
        } else {
            store.sum(ModType::Base, s.cooldown_from_temporalis, &ctx, sink)
        };
        let mut cooldown = (skill.cooldown + taken_off) / recovery.max(0.05);
        if taken_off != 0.0 {
            cooldown = cooldown.max(crate::skill_scope::TEMPORALIS_FLOOR);
        }
        let stores_uses =
            skill.stored_uses > 1.0 || store.sum(ModType::Base, s.additional_cooldown_uses, &ctx, sink) > 0.0;
        if !stores_uses || throws_traps && base.game == Game::Poe1 {
            cooldown = (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
        }
        use_interval = cooldown;
        if B::RECORDS {
            sink.outputs([("StepCooldown", cooldown)]);
        }
        let repeats = if skill.never_repeats { 1.0 } else { 1.0 + store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0) };
        if store.override_val(s.cooldown_recovery, &ctx, sink) == Some(0.0) {
            raw_speed
        } else {
            raw_speed.min(repeats / cooldown.max(0.033))
        }
    } else {
        raw_speed
    };
    let speed = if skill.crossbow_reload_time > 0.0 {
        let bolt_count = (skill.crossbow_bolt_count
            + store.sum(ModType::Base, s.crossbow_bolt_count, &ctx, sink))
            * (1.0 + store.sum(ModType::Inc, s.crossbow_bolt_count, &ctx, sink) / 100.0)
            * store.more(s.crossbow_bolt_count, &ctx, sink);
        let bolt_count = bolt_count.floor().max(0.0);
        let rel_inc = store.sum(ModType::Inc, s.reload_speed, &ctx, sink) + speed_inc;
        let rel_more = store.more(s.reload_speed, &ctx, sink) * speed_more;
        let eff_reload = skill.crossbow_reload_time
            / ((1.0 + rel_inc / 100.0).max(0.05) * rel_more);
        let instant = store.sum(ModType::Base, s.instant_reload_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
        let consumed = 1.0 - store.sum(ModType::Base, s.ammo_not_consumed_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
        let reload_per_bolt = eff_reload * (1.0 - instant) * consumed / bolt_count;
        let bolts_per_second = if consumed > 0.0 {
            bolt_count / (bolt_count / consumed / base_eff_speed.max(0.05) + eff_reload * (1.0 - instant))
        } else {
            0.0
        };
        if B::RECORDS && bolt_count > 0.0 {
            sink.outputs([
                ("StepFiringRate", base_eff_speed),
                ("StepReloadTime", eff_reload),
                ("StepReloadsPerSecond", bolts_per_second / bolt_count),
            ]);
        }
        for (stat, seconds) in [(s.bolts_past_four_seconds, 4.0), (s.bolts_past_eight_seconds, 8.0)] {
            if ctx.stat_value_opt(stat).is_none() {
                ctx.set_stat_value(stat, bolts_per_second * seconds);
            }
        }
        if bolt_count > 0.0 {
            1.0 / (1.0 / base_eff_speed.max(0.05) + reload_per_bolt)
        } else {
            0.0
        }
    } else {
        base_eff_speed
    };
    let speed = if skill.use_time_override > 0.0 {
        1.0 / skill.use_time_override
    } else if skill.min_channel_time > 0.0 && skill.is_channeled && !skill.has_own_channel_time {
        speed.min(1.0 / skill.min_channel_time)
    } else if base.game == Game::Poe1 && !skill.is_channeled {
        let repeats = if skill.never_repeats { 0.0 } else { store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0) };
        speed.min(SERVER_TICK_RATE * (1.0 + repeats))
    } else {
        speed
    };
    ctx.set_condition(conds.long_attack_time, base.game == Game::Poe1 && skill.is_attack && speed < 1.0);
    let bolt_rate = base.combat.options.bolt_frequency.map_or(1.0, |stat| {
        (1.0 + store.sum(ModType::Inc, stat, &ctx, sink) / 100.0).max(0.05) * store.more(stat, &ctx, sink)
    });
    let hit_interval = (skill.hit_interval / bolt_rate).max(skill.min_hit_interval);
    let enemy_distance = ctx.stat_value_opt(s.enemy_distance).unwrap_or(0.0);
    let accuracy_hit_chance = if !skill.is_attack || skill.no_hit_damage && !skill.deals_no_damage || resolute_technique || store.flag(s.cannot_be_evaded, &ctx) {
        1.0
    } else {
        let scale = (1.0 + store.sum(ModType::Inc, s.hit_chance_mod, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.hit_chance_mod, &ctx, sink);
        let mut versus_enemy = accuracy_versus_enemy(&store, &s, acc_base, &ctx, sink);
        if base.game == Game::Poe2 && !store.flag(s.no_accuracy_distance_penalty, &ctx) {
            versus_enemy = (versus_enemy * accuracy_at_range(&store, &s, &ctx, enemy_distance, sink)).floor();
        }
        if B::RECORDS && base.game == Game::Poe2 && !store.flag(s.hit_chance_can_exceed_100, &ctx) {
            let full = accuracy_versus_enemy(&store, &s, acc_base, &ctx, &mut NoopBreakdown);
            let has_penalty = !store.flag(s.no_accuracy_distance_penalty, &ctx);
            let chance_at = |distance: f64| {
                let kept = if has_penalty { accuracy_at_range(&store, &s, &ctx, distance, &mut NoopBreakdown) } else { 1.0 };
                r.hit_chance((full * kept).floor(), enemy_evasion) * scale * 100.0
            };
            sink.hit_outputs([
                ("StepHitChanceAt2m", chance_at(20.0)),
                ("StepHitChanceAt5m", chance_at(50.0)),
                ("StepHitChanceAt9m", chance_at(90.0)),
            ]);
        }
        (r.hit_chance(versus_enemy, enemy_evasion) * scale).min(1.0)
    };
    let config_exposure = match base.game {
        Game::Poe1 => 10.0,
        Game::Poe2 => 30.0,
    };
    let exposure_on_self = if base.game == Game::Poe2 && base.enemy.is_boss { 0.5 } else { 1.0 };
    let extra_exposure = store.sum(ModType::Base, s.extra_exposure, &ctx, sink).abs();
    let exposure_min = store.override_val(s.exposure_min, &ctx, sink).map_or(0.0, f64::abs);
    let generic_exposure_inc = store.sum(ModType::Inc, s.exposure_effect, &ctx, sink);
    let exposure = |i: usize, stat: redux_mods::StatId, configured: bool, sink: &mut B| -> f64 {
        let (inflicted, extra) = [
            (s.enemy_fire_exposure, s.extra_fire_exposure),
            (s.enemy_cold_exposure, s.extra_cold_exposure),
            (s.enemy_lightning_exposure, s.extra_lightning_exposure),
        ][i];
        let extra_exposure = extra_exposure + store.sum(ModType::Base, extra, &ctx, sink).abs();
        if base.combat.options.equilibrium.is_some_and(|(flag, hit)| hit[i] && store.flag(flag, &ctx)) {
            return 0.0;
        }
        let inflicted = (store.largest_base(inflicted, &ctx), 0.0);
        let global_inc = generic_exposure_inc
            + match base.game {
                Game::Poe1 => store.sum(ModType::Inc, stat, &ctx, sink),
                Game::Poe2 => base
                    .mod_db
                    .slice(stat)
                    .iter()
                    .filter(|m| m.ty == ModType::Inc && !SKILL_SOURCES.contains(&m.source_id) && m.applies(&ctx))
                    .map(|m| m.value)
                    .sum(),
            };
        let can_inflict = match base.game {
            Game::Poe1 => store.sum(ModType::Base, s.exposure_chances[i], &ctx, sink) > 0.0,
            Game::Poe2 => {
                base.reservation.can_expose[i]
                    || base.can_apply_exposure[i].is_some_and(|cond| ctx.condition(cond))
                    || !base.mod_db.slice(s.exposure_chances[i]).is_empty()
            }
        };
        let configured = (configured && can_inflict).then_some((config_exposure, base.reservation.config_exposure_effect[i]));
        let best = base
            .reservation
            .exposures
            .iter()
            .map(|e| {
                let per_armour = e.per_armour.map_or(0.0, |per| per.of(ctx.stat_value(s.armour)));
                (e.magnitude[i].max(per_armour), e.effect_inc[i])
            })
            .map(|exposure| (exposure, 1.0))
            .chain(configured.map(|exposure| (exposure, 0.0)))
            .chain(std::iter::once((inflicted, 2.0)))
            .filter(|((magnitude, _), _)| *magnitude > 0.0)
            .map(|((magnitude, inc), kind)| {
                let applied = (magnitude + extra_exposure) * (1.0 + (global_inc + inc) / 100.0) * exposure_on_self;
                (if base.game == Game::Poe2 { applied.floor() } else { applied }, kind)
            })
            .fold((0.0, 0.0), |best, found| if found.0 > best.0 { found } else { best });
        let (best, kind) = best;
        if B::RECORDS {
            let name = ["StepFireExposureKind", "StepColdExposureKind", "StepLightningExposureKind"][i];
            sink.outputs([(name, kind)]);
        }
        if best > 0.0 {
            -best.max(exposure_min)
        } else {
            0.0
        }
    };
    let fire_exposure = exposure(0, s.fire_exposure_effect, base.combat.fire_exposure, sink);
    let cold_exposure = exposure(1, s.cold_exposure_effect, base.combat.cold_exposure, sink);
    let lightning_exposure =
        exposure(2, s.lightning_exposure_effect, base.combat.lightning_exposure, sink);
    let any_exposure = fire_exposure + cold_exposure + lightning_exposure;
    for (exposure, cond) in [fire_exposure, cold_exposure, lightning_exposure, any_exposure].into_iter().zip(base.exposed) {
        if let Some(cond) = cond.filter(|_| exposure != 0.0) {
            ctx.set_condition(cond, true);
        }
    }
    if let Some(cond) = base.exposure_applied.filter(|_| any_exposure != 0.0) {
        ctx.set_condition(cond, true);
    }
    let regen_ctx = EvalContext { flags: ModFlags::empty(), keyword_flags: redux_mods::KeywordFlags::empty(), ..ctx.clone() };
    let low_life = ctx.condition(conds.low_life);
    let (from_flasks, from_life_flask) = crate::flask_recovery::from_flasks(&base.recovery_flasks, &store, &s, base.game, &regen_ctx, low_life);
    if B::RECORDS {
        sink.outputs([("StepLifeFlaskRate", from_life_flask)]);
    }
    let recoverable = [Pools { mana, life, energy_shield }, from_flasks];
    let [recovery, regeneration] = net_recovery(&store, &s, base.game, &regen_ctx, recoverable, regen_bonus, sink);
    let can_be_blocked = !skill.no_hit_damage || skill.deals_no_damage;
    if let Some(cond) = crit_recently {
        ctx.set_condition(cond, true);
    }
    let hit_chance = skill.explode_chance.unwrap_or(accuracy_hit_chance)
        * if can_be_blocked { 1.0 - base.combat.enemy_block_chance / 100.0 } else { 1.0 };
    let fuse_explosion_time = skill.fuse_limit.map(|limit| {
        let duration = skill.base_duration
            * (1.0 + store.sum(ModType::Inc, s.duration, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.duration, &ctx, sink);
        let totems = if skill.flags.contains(ModFlags::TOTEM) { ctx.stat_value(s.totems_summoned) } else { 1.0 };
        let rate = hit_chance * speed * totems * sequential_shots.unwrap_or(1.0);
        let configured = ctx.stat_value(s.mult_skill_stages);
        let fuses = if configured > 0.0 { configured } else { ((rate * duration).floor() + 1.0).min(limit) };
        ctx.set_stat_value(s.mult_skill_stages, fuses);
        ctx.set_stat_value(s.mult_skill_stages_after_first, fuses - 1.0);
        if configured > 0.0 && configured < limit { duration } else { duration.min(limit / rate.max(1e-9)) }
    });
    let seal_flag = if base.game == Game::Poe1 { s.has_seals } else { s.damage_seal };
    let seals = (store.flag(seal_flag, &ctx) && (base.game == Game::Poe2 || skill.can_rapid_fire) && skill.trigger_rate.is_none()).then(|| {
        let own_frequency = store.sum(ModType::Base, s.seal_gain_frequency, &ctx, sink);
        let base_time = match base.game {
            Game::Poe1 => own_frequency,
            Game::Poe2 => {
                own_frequency / 100.0 / skill.base_speed + store.sum(ModType::Base, s.seal_gain_interval, &ctx, sink)
            }
        };
        let gain = (1.0 + store.sum(ModType::Inc, s.seal_gain_frequency, &ctx, sink) / 100.0)
            * store.more(s.seal_gain_frequency, &ctx, sink);
        let interval = (base_time / gain.max(0.05)).max(1e-9);
        let damage = (1.0 + store.sum(ModType::Inc, s.seal_repeat_penalty, &ctx, sink) / 100.0)
            * store.more(s.seal_repeat_penalty, &ctx, sink);
        let casts = skill.base_speed
            * 1.1
            * (1.0 + speed_inc / 100.0)
            * store.more(s.speed, &ctx, sink)
            * if base.game == Game::Poe1 { action_speed_mult } else { 1.0 };
        let count = store.sum(ModType::Base, s.seal_count, &ctx, sink);
        if B::RECORDS {
            sink.outputs([("StepSealInterval", interval), ("StepSealCount", count)]);
        }
        if store.flag(s.use_max_unleash, &ctx) {
            (1.0 + count * damage, Some((interval * count).max(casts)))
        } else {
            let paced_by_itself = base.game == Game::Poe2 && (skill.cadence.is_some() || skill.hit_interval > 0.0);
            (if paced_by_itself { 1.0 } else { 1.0 + damage / interval / casts.max(1e-9) }, None)
        }
    });
    let skill_duration_mod = (1.0 + store.sum(ModType::Inc, s.duration, &ctx, sink) / 100.0).max(0.0)
        * store.more(s.duration, &ctx, sink);
    let extra_projectiles =
        (store.sum(ModType::Base, s.projectile_count, &ctx, sink) * store.more(s.projectile_count, &ctx, sink)).floor();
    let projectiles = if store.flag(s.single_projectile, &ctx) {
        1.0
    } else {
        ((1.0 + store.sum(ModType::Base, s.projectile_count, &ctx, sink))
            * store.more(s.projectile_count, &ctx, sink))
        .floor()
        .max(1.0)
    };
    let rule = skill.rule.as_ref().map(|rule| {
        let thrown = thrown_per_use(&store, s.trap_throw_count, skill.cooldown, &ctx);
        let view = crate::skill_rules::RuleView {
            store: &store,
            stats: &s,
            ctx: &ctx,
            projectiles,
            duration_mod: skill_duration_mod,
            base_cooldown: skill.cooldown,
            throw_time: thrown / raw_speed,
        };
        rule.outcome(&skill.skill_id, &view)
    });
    let paced_apart_from_casts = skill.cadence.is_some()
        || skill.hit_interval > 0.0
        || fuse_explosion_time.is_some()
        || rule.as_ref().is_some_and(|rule| rule.hit_time.is_some());
    let seals = seals.filter(|_| base.game == Game::Poe2 || !paced_apart_from_casts);
    let salvo_wait = base.combat.options.projectiles_per_seal.filter(|&per_seal| {
        store.flag(s.use_max_unleash, &ctx) && store.sum(ModType::Base, per_seal, &ctx, sink) > 0.0
    });
    let hit_rate_for_dps = if salvo_wait.is_some() && hit_interval <= 0.0 {
        let own = store.sum(ModType::Base, s.seal_gain_frequency, &ctx, sink) / 100.0 / skill.base_speed.max(1e-9)
            + store.sum(ModType::Base, s.seal_gain_interval, &ctx, sink);
        let gain = (1.0 + store.sum(ModType::Inc, s.seal_gain_frequency, &ctx, sink) / 100.0)
            * store.more(s.seal_gain_frequency, &ctx, sink);
        gain.max(0.05) / (own * store.sum(ModType::Base, s.seal_count, &ctx, sink)).max(1e-9)
    } else if let Some((_, Some(time))) = seals {
        1.0 / time
    } else if skill.used_on_death {
        speed
    } else if let Some(time) = fuse_explosion_time {
        1.0 / time.max(1e-9)
    } else if let Some(time) = rule.as_ref().and_then(|rule| rule.hit_time) {
        1.0 / time
    } else if let Some(cadence) = skill.cadence {
        if let (true, HitCadence::Casts(casts)) = (B::RECORDS && base.game == Game::Poe2, cadence) {
            sink.outputs([("StepChannelTime", (casts / raw_speed.max(1e-9)).max(skill.min_channel_time))]);
        }
        match cadence {
            HitCadence::Fixed(time) => 1.0 / time,
            HitCadence::FasterPer100Mana(time, inc) => (1.0 + inc * (mana / 100.0).floor() / 100.0) / time,
            HitCadence::HitRate(time) => {
                let inc = speed_inc + store.sum(ModType::Inc, s.hit_rate, &ctx, sink);
                (1.0 + inc / 100.0).max(0.0) * store.more(s.hit_rate, &ctx, sink) / time
            }
            HitCadence::Scaled(time) => {
                (1.0 + store.sum(ModType::Inc, s.skill_cadence, &ctx, sink) / 100.0).max(0.0) / time
            }
            HitCadence::Casts(casts)
                if base.game == Game::Poe2 && skill.is_channeled && !skill.is_triggered && speed < raw_speed =>
            {
                1.0 / (casts / raw_speed.max(1e-9)).max(skill.min_channel_time).max(use_interval)
            }
            HitCadence::Casts(casts) if skill.min_channel_time > 0.0 => {
                1.0 / (casts / speed.max(1e-9)).max(skill.min_channel_time)
            }
            HitCadence::Casts(casts) if base.game == Game::Poe1 && use_interval > 0.0 => {
                let hit_time = casts / speed.max(1e-9);
                1.0 / if skill.is_triggered { hit_time.max(use_interval) } else { hit_time + use_interval }
            }
            HitCadence::Casts(casts) => speed / casts,
            HitCadence::OwnCooldown if use_interval > 0.0 => 1.0 / use_interval,
            HitCadence::OwnCooldown => speed,
            HitCadence::CastSpeed(time) => (1.0 + speed_inc / 100.0).max(0.0) * speed_more / time,
            HitCadence::VineGrowth { cast_time, share } => {
                let grown = if skill.is_triggered || skill.flags.contains(ModFlags::TOTEM) {
                    (1.0 + speed_inc / 100.0).max(0.0) * speed_more / cast_time
                } else {
                    speed
                };
                let lasting = (skill.base_duration * skill_duration_mod * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
                let uptime = if skill.is_triggered { (speed * lasting).min(1.0) } else { 1.0 };
                grown * uptime / share
            }
        }
    } else if hit_interval > 0.0 {
        1.0 / hit_interval
    } else if skill.is_brand && skill.brand_base_freq > 0.0 {
        let b_inc = speed_inc + store.sum(ModType::Inc, s.brand_activation_freq, &ctx, sink);
        let b_more = store.more(s.brand_activation_freq, &ctx, sink);
        ((1.0 / skill.brand_base_freq) * (1.0 + b_inc / 100.0).max(0.05) * b_more).max(0.05)
    } else if skill.min_channel_time > 0.0 && skill.is_channeled && !(skill.has_own_channel_time && skill.no_hit_damage) {
        let time = skill.min_channel_time.max(1.0 / speed.max(0.05));
        if B::RECORDS && base.game == Game::Poe2 && skill.has_own_channel_time {
            sink.outputs([("StepChannelTime", time)]);
        }
        1.0 / time
    } else if skill.no_use_time {
        0.0
    } else {
        speed
    };
    {
        let beam_chains = if skill.flags.contains(ModFlags::PROJECTILE) {
            0.0
        } else {
            store.sum(ModType::Base, s.beam_chain_count_max, &ctx, sink)
        };
        let from_projectiles =
            if base.game == Game::Poe1 && store.flag(s.projectiles_become_chains, &ctx) { extra_projectiles } else { 0.0 };
        let chains = store.sum(ModType::Base, s.chain_count_max, &ctx, sink) + beam_chains + from_projectiles;
        let chains = (chains * store.more(s.chain_count_max, &ctx, sink)).max(0.0);
        let chained = ctx.stat_value(s.chained_count).min(chains);
        ctx.set_stat_value(s.chained_count, chained);
        ctx.set_stat_value(s.chain_remaining, chains - chained);
    }
    let chain_hits = if skill.dps_per_chain {
        let chains = store.sum(ModType::Base, s.chain_count_max, &ctx, sink) + extra_projectiles;
        1.0 + (chains * store.more(s.chain_count_max, &ctx, sink) + 0.0001).floor()
    } else {
        1.0
    };
    let trigger_overlaps = match skill.trigger_rate {
        Some(rate) if skill.triggers_overlap => rate * skill.base_duration * skill_duration_mod,
        _ => 1.0,
    };
    let mut volley_rate = f64::INFINITY;
    let (projectile_hits, projectile_more) = match skill.projectile_rule {
        ProjectileRule::None => (1.0, 1.0),
        ProjectileRule::AllHit => (projectiles, 1.0),
        ProjectileRule::AllHitPlusOne => (projectiles + 1.0, 1.0),
        ProjectileRule::Overlapping(overlap) => (projectiles.min(overlap), 1.0),
        ProjectileRule::Fusillade { more_per_previous, delay, hover } => {
            let speed = skill.combined_speed.unwrap_or(speed);
            const SERVER_TICK: f64 = 0.033;
            let cycle = (hover + delay * (projectiles - 1.0)) * skill_duration_mod;
            let max_rate = 1.0 / ((cycle / SERVER_TICK).ceil() * SERVER_TICK).max(SERVER_TICK);
            volley_rate = max_rate;
            if B::RECORDS {
                sink.outputs([("StepFusilladeRate", max_rate)]);
            }
            (
                projectiles * (max_rate / speed.max(0.05)).min(1.0),
                1.0 + more_per_previous * (projectiles - 1.0) / 200.0,
            )
        }
    };
    let projectile_hits = match sequential_shots.filter(|_| !skill.fires_at_once) {
        Some(_) if fuse_explosion_time.is_some() => 1.0,
        Some(shots) => shots,
        None => projectile_hits,
    };
    let whole_ticks = |t: SkillTicks| (t.duration * skill_duration_mod / t.period + 0.001).floor();
    let summoned_copies: Vec<(f64, f64)> = {
        let base_sum = |stat, sink: &mut B| store.sum(ModType::Base, stat, &ctx, sink);
        let follows_attack_speed =
            fuse_explosion_time.is_none() && !matches!(skill.cadence, Some(HitCadence::Fixed(_) | HitCadence::FasterPer100Mana(..) | HitCadence::Scaled(_)));
        let slowed = |rate: f64| match use_timing.filter(|_| skill.cooldown <= 0.0) {
            Some((base, mult, added)) => {
                let time = |mult: f64| 1.0 / (base * whole_percent(mult)).max(1e-9) + added;
                time(mult) / time(mult * rate)
            }
            None => rate,
        };
        let slowed = |rate: f64| {
            let volleys = |speed: f64| (volley_rate / speed.max(0.05)).min(1.0);
            let share = slowed(rate);
            share * volleys(speed * share) / volleys(speed)
        };
        let archer_less_speed = 1.0 + base_sum(s.mirage_archer_less_speed, sink) / 100.0;
        let archer_rate = if skill.is_triggered && use_timing.is_none() && speed > 0.0 {
            skill.base_speed * whole_percent((1.0 + speed_inc / 100.0).max(0.0) * speed_more) * archer_less_speed / speed
        } else if follows_attack_speed {
            slowed(archer_less_speed)
        } else {
            1.0
        };
        let archers = base_sum(s.mirage_archer_count, sink) * archer_rate;
        let archer_damage = base_sum(s.mirage_archer_less_damage, sink);
        let wisp_damage = base_sum(s.sacred_wisps_less_damage, sink);
        let wisp_attack_chance = slowed(if base.enemy.is_boss { 0.5 } else { 0.25 });
        let wisps = (2.0 + base_sum(s.sacred_wisps_count, sink)) * wisp_attack_chance;
        [(archer_damage, archers), (wisp_damage, wisps)]
            .into_iter()
            .filter(|(less, _)| *less != 0.0)
            .map(|(less, copies)| ((1.0 + less / 100.0).max(0.0), copies))
            .collect()
    };
    let mirage_rate = skill
        .mirage_cooldown
        .map_or(1.0, |cooldown| whole_percent(1.0 / cooldown.max(1.0 / speed.max(0.05))));
    let added_projectiles = |ctx: &EvalContext, sink: &mut B| -> f64 {
        let chances = [(s.projectile_count, 1.0), (s.two_projectiles_chance, 0.02), (s.surpassing_projectile_chance, 0.01)];
        chances.map(|(stat, each)| store.sum(ModType::Base, stat, ctx, sink) * each).iter().sum()
    };
    let ember_more = skill.embers.map_or(1.0, |(count, per_previous)| {
        let fired = if store.flag(s.single_projectile, &ctx) { 1.0 } else { (1.0 + added_projectiles(&ctx, sink)) * store.more(s.projectile_count, &ctx, sink) };
        1.0 + per_previous * ((count + fired - 1.0 + 1e-9).floor().max(1.0) - 1.0) / 200.0
    });
    let casts = speed / (1.0 + store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0));
    let mut fanaticism_more = 1.0;
    store.for_each_matching(s.speed, ModType::More, &ctx, |value, source| {
        if source == crate::skill_eval::FANATICISM_SOURCE {
            fanaticism_more *= 1.0 + value / 100.0;
        }
    });
    let pact_uptime = |p: &crate::skill_eval::Pact, ctx: &EvalContext| {
        if skill.no_use_time {
            return 1.0;
        }
        let no_mods = redux_mods::ModDb::default();
        let late = no_mods.overlay(&p.conditional_cast_speed);
        let cast_rate = p.base_cast_rate
            * (1.0 + (p.cast_speed_inc + buffed_cast_speed + late.sum(ModType::Inc, s.speed, ctx, &mut NoopBreakdown)) / 100.0).max(0.0)
            * p.cast_speed_more
            * late.more(s.speed, ctx, &mut NoopBreakdown)
            * fanaticism_more
            * action_speed_mult;
        let cycle = p.cooldown + 1.0 / cast_rate.clamp(0.05, SERVER_TICK_RATE);
        ((p.empowers / casts.max(0.05) / cycle).min(1.0) * p.stored_uses).min(1.0)
    };
    if skill.is_beam_chain {
        let beidat = base.reservation.pacts.iter().find(|p| p.kind == PactKind::Beidat && skill.pacts.contains(&p.kind));
        let added = beidat.map_or(0.0, |p| p.beam_chains * pact_uptime(p, &ctx)) * store.more(s.chain_count_max, &ctx, sink);
        ctx.set_stat_value(s.chain_remaining, ctx.stat_value(s.chain_remaining) + added);
    }
    let pact_more = |p: &crate::skill_eval::Pact| 1.0 + p.damage_more * pact_uptime(p, &ctx) / 100.0;
    let pact_product = |skipped: PactKind| -> f64 {
        let applied = |p: &&crate::skill_eval::Pact| p.kind != skipped && skill.pacts.contains(&p.kind);
        base.reservation.pacts.iter().filter(applied).map(pact_more).product()
    };
    let hit_pact_more = pact_product(PactKind::Ghorr);
    let dot_pact_more = pact_product(PactKind::Beidat);
    let ghorr_more = base.reservation.pacts.iter().find(|p| p.kind == PactKind::Ghorr && skill.pacts.contains(&p.kind));
    let ghorr_more = ghorr_more.map_or(1.0, pact_more);
    let skill_rule_more = projectile_more
        * rule.as_ref().map_or(1.0, |rule| rule.more)
        * ember_more
        * hit_pact_more
        * skill
            .ramping_jumps
            .map_or(1.0, |(t, pct)| (pct * whole_ticks(t) / 100.0).max(1.0));
    let mut warcry_ctx = ctx.clone();
    warcry_ctx.flags = ModFlags::empty();
    warcry_ctx.keyword_flags = redux_mods::KeywordFlags::WARCRY;
    let mut shared_warcry_speed = 0.0;
    let mut warcry_speed_from_buffs = 0.0;
    store.for_each_matching(s.warcry_speed, ModType::Inc, &warcry_ctx, |value, source| {
        if !SKILL_SOURCES.contains(&source) {
            shared_warcry_speed += value;
        }
        if BUFF_SOURCES.contains(&source) {
            warcry_speed_from_buffs += value;
        }
    });
    let mut recovery_from_buffs = 0.0;
    store.for_each_matching(s.cooldown_recovery, ModType::Inc, &warcry_ctx, |value, source| {
        if BUFF_SOURCES.contains(&source) {
            recovery_from_buffs += value;
        }
    });
    let warcry_uptime = |warcry: &crate::skill_eval::EmpoweringWarcry, required: ModFlags| {
        if warcry.gain <= 0.0 || skill.is_triggered && !skill.used_by_clone || !skill.flags.contains(required) {
            return 0.0;
        }
        let buffed = sands_of_time_inc + if has_onslaught { (20.0 * onslaught_scale).floor() } else { 0.0 };
        let shared = if warcry.in_other_weapon_set { warcry_speed_from_buffs } else { shared_warcry_speed };
        let warcry_speed = (1.0 + (warcry.speed_inc + shared + buffed) / 100.0) * warcry.speed_more * action_speed_mult;
        let cycle = (warcry.cooldown_with(recovery_from_buffs) + warcry.cast_time / warcry_speed.max(0.05)).max(0.01);
        let speed = skill.combined_speed.unwrap_or(speed);
        if skill.warcry_max {
            return 1.0;
        }
        ((warcry.empowers / speed.max(0.05) / cycle).min(1.0) * warcry.stored_uses).min(1.0)
    };
    let infernal = &base.reservation.infernal_cry;
    let whispers = &base.reservation.whispers_of_the_damned;
    let infernal_uptime = warcry_uptime(infernal, ModFlags::MELEE);
    let whispers_uptime = warcry_uptime(whispers, ModFlags::ATTACK);
    let howl = &base.reservation.arctic_howl;
    let howl_uptime = warcry_uptime(howl, ModFlags::ATTACK);
    let mut strike_boost_uptime = |rate: StatId| {
        let counts = base.game == Game::Poe2 && skill.is_strike && !skill.is_triggered && !pass.is_ancestor();
        if !counts {
            return 0.0;
        }
        let rate = store.sum(ModType::Base, rate, &ctx, sink);
        let speed = skill.combined_speed.unwrap_or(speed);
        if rate > 0.0 && skill.warcry_max { 1.0 } else { (rate * strikes_per_use / speed.max(0.05)).min(1.0) }
    };
    let vampiric_uptime = strike_boost_uptime(s.vampiric_boost_rate);
    let holyflame_uptime = strike_boost_uptime(s.holyflame_boost_rate);
    let strike_boost_uptime = vampiric_uptime.max(holyflame_uptime);
    if B::RECORDS && base.game == Game::Poe2 {
        sink.outputs([
            ("StepInfernalUptime", infernal_uptime),
            ("StepInfernalCount", if infernal.gain > 0.0 { infernal.empowers } else { 0.0 }),
            ("StepWhispersUptime", whispers_uptime),
            ("StepWhispersCount", if whispers.gain > 0.0 { whispers.empowers } else { 0.0 }),
            ("StepHowlUptime", howl_uptime),
            ("StepHowlCount", if howl.gain > 0.0 { howl.empowers } else { 0.0 }),
            ("StepVampiricUptime", vampiric_uptime),
            ("StepHolyflameUptime", holyflame_uptime),
        ]);
    }
    let empowered_uptime = infernal_uptime.max(whispers_uptime).max(strike_boost_uptime);
    let whispers_chaos = whispers.gain * whispers_uptime / 100.0;
    let infernal_fire = infernal.gain * infernal_uptime / 100.0;

    let archmage_pct_per_100 =
        store.sum(ModType::Base, s.archmage_extra_lightning_per_100_mana, &ctx, sink);
    let archmage_extra_light = if archmage_pct_per_100 > 0.0 && skill.is_spell {
        (mana / 100.0).floor() * archmage_pct_per_100 / 100.0
    } else {
        0.0
    };
    let unholy_poe2_chaos = if has_unholy_might && base.game == Game::Poe2 {
        let magnitude = 100.0 + store.sum(ModType::Base, s.unholy_might_magnitude, &ctx, sink);
        let effect = 1.0 + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink) / 100.0;
        0.30 * effect * magnitude / 100.0
    } else {
        0.0
    };

    let ancestral_call_cooldown = store.sum(ModType::Base, s.ancestral_call_cooldown, &ctx, sink);
    let called_rate = if skill.ancestral_call_boosts && ancestral_call_cooldown > 0.0 {
        1.0 / ancestral_call_cooldown
            + skill.heavy_stun_boost_rate
            + store.sum(ModType::Base, s.ancestral_boost_rate, &ctx, sink).max(0.0)
    } else {
        0.0
    };
    let boost_uptime = if base.game == Game::Poe1 {
        0.0
    } else if store.flag(s.max_boosted_uptime, &ctx) {
        1.0
    } else if !skill.is_strike || skill.ancestors_copy {
        let rate = store.sum(ModType::Base, s.ancestral_boost_rate, &ctx, sink).max(0.0)
            + skill.heavy_stun_boost_rate
            + if skill.is_slam || skill.ancestors_copy {
                let interval = if skill.is_slam { s.fist_of_war_cooldown } else { s.ancestral_call_cooldown };
                let cooldown = store.sum(ModType::Base, interval, &ctx, sink);
                if cooldown > 0.0 { 1.0 / cooldown } else { 0.0 }
            } else {
                0.0
            };
        let every_second = (skill.is_slam && store.flag(s.ancestral_empowerment, &ctx))
            || ((skill.ancestors_copy || skill.ancestral_call_boosts)
                && store.flag(s.every_second_strike_boosted, &ctx));
        let paced = (rate * strikes_per_use / skill.combined_speed.unwrap_or(speed).max(0.05)).min(1.0);
        (paced + if every_second { 0.5 } else { 0.0 }).min(1.0)
    } else {
        0.0
    };
    let boosted_strike = skill.is_strike
        && (skill.heavy_stun_boost_rate > 0.0
            || store.sum(ModType::Base, s.ancestral_boost_rate, &ctx, sink) > 0.0
            || store.flag(s.every_second_strike_boosted, &ctx));
    if let Some(cond) = base.empowered.filter(|_| skill.is_attack && (boost_uptime > 0.0 || called_rate > 0.0 || boosted_strike)) {
        ctx.set_condition(cond, true);
    }

    let block_extra_fire =
        block_chance * store.sum(ModType::Base, s.all_as_extra_fire_per_block, &ctx, sink) / 100.0;
    // PoB takes shock and scorch from the player only, whatever the minion inflicts.
    let is_poe1_minion = base.game == Game::Poe1 && base.combat.withered_by_summoner.is_some();
    let poe1_shock_effect = {
        let own_hit_shocks = !store.flag(s.cannot_shock, &ctx) && store.flag(s.checks_highest_damage, &ctx);
        let mut inc = 0.0;
        store.for_each_matching(s.enemy_shock_effect, ModType::Inc, &unscoped, |value, source| {
            if own_hit_shocks || !SKILL_SOURCES.contains(&source) {
                inc += value;
            }
        });
        if store.flag(s.mana_applies_to_shock, &ctx) {
            let improved = store.highest(s.mana_shock_share, &ctx);
            let share = if improved > 0.0 { improved / 100.0 } else { 1.0 };
            store.for_each_matching(s.mana, ModType::Inc, &unscoped, |value, source| {
                if !SKILL_SOURCES.contains(&source) {
                    inc += (value * share).floor();
                }
            });
        }
        let mut more = 1.0;
        store.for_each_matching(s.enemy_shock_effect, ModType::More, &unscoped, |value, source| {
            if own_hit_shocks || !SKILL_SOURCES.contains(&source) {
                more *= 1.0 + value / 100.0;
            }
        });
        (1.0 + inc / 100.0) * more
    };
    let guaranteed_shock = if is_poe1_minion {
        base.combat.shocked_by_summoner
    } else if base.game == Game::Poe1 {
        let from_hits = store.largest_base(s.shock_base, &ctx) * poe1_shock_effect;
        from_hits.max(store.largest_base(s.shock_override, &ctx))
    } else {
        let inflicted = if ctx.condition(conds.enemy_shocked) { 20.0 } else { 0.0 };
        let magnitude = ailment_magnitude_mod(base, &store, s.enemy_shock_effect, &without_crit(&ctx), sink);
        (inflicted * magnitude).max(store.largest_base(s.shock_override, &ctx))
    };
    let least_shock = if B::RECORDS || ctx.condition(conds.enemy_shocked) {
        let effect = match base.game {
            Game::Poe1 => poe1_shock_effect,
            Game::Poe2 => ailment_magnitude_mod(base, &store, s.enemy_shock_effect, &without_crit(&ctx), sink),
        };
        store.sum(ModType::Base, s.shock_minimum, &ctx, sink) * effect
    } else {
        0.0
    };
    let minimum_shock = if ctx.condition(conds.enemy_shocked) { least_shock } else { 0.0 };
    let guaranteed_shock = guaranteed_shock.max(minimum_shock);
    let enemy_armour = ((base.enemy.armour + store.sum(ModType::Base, s.enemy_armour, &ctx, sink))
        * (1.0 + store.sum(ModType::Inc, s.enemy_armour, &ctx, sink) / 100.0).max(0.0)
        * store.more(s.enemy_armour, &ctx, sink))
    .max(0.0);
    let ailments_cannot_land = base.game == Game::Poe1 && store.flag(s.enemy_elemental_ailment_immune, &ctx);
    let guaranteed_shock = if ailments_cannot_land { 0.0 } else { guaranteed_shock };
    let shock_inc = if ailments_cannot_land {
        0.0
    } else if is_poe1_minion && guaranteed_shock > 0.0 {
        guaranteed_shock
    } else if guaranteed_shock > 0.0 {
        let max = store.override_val(s.shock_max, &ctx, sink).unwrap_or(if base.game == Game::Poe1 { 50.0 } else { 100.0 });
        let max = max + store.sum(ModType::Base, s.shock_max, &ctx, sink);
        guaranteed_shock.max(base.combat.shock_val.unwrap_or(0.0)).min(max).floor()
    } else if ctx.condition(conds.enemy_shocked) {
        let max = store.override_val(s.shock_max, &ctx, sink).unwrap_or(f64::MAX);
        base.combat.shock_val.unwrap_or(0.0).min(max)
    } else {
        0.0
    };
    // A chance to shock, unlike a fixed shock, does not make the enemy shocked.
    let is_shocked = is_poe1_minion || ctx.condition(conds.enemy_shocked) || store.largest_base(s.shock_override, &ctx) > 0.0;
    let shock_taken = if is_shocked { shock_inc } else { 0.0 };
    if let Some(stat) = base.shock_multiplier {
        ctx.set_stat_value(stat, shock_inc);
    }
    let ailment_ctx = ctx.clone();
    if pass.only_crits() {
        ctx.set_condition(conds.crit_cond, true);
    }
    let conversion = {
        let mut extras = ConversionExtras {
            gain_only_cold: store.flag(s.damage_gain_is_only_cold, &ctx),
            ..Default::default()
        };
        let phys_to_random = store.sum(ModType::Base, s.phys_to_random, &ctx, sink) / 3.0;
        let phys_as_random = store.sum(ModType::Base, s.phys_as_random, &ctx, sink) / 3.0;
        let phys_as_cold_or_light = store.sum(ModType::Base, s.phys_as_cold_or_lightning, &ctx, sink) / 2.0;
        for to in [LIGHT, COLD, FIRE] {
            extras.convert[PHYS][to] += phys_to_random;
            extras.gain[PHYS][to] += phys_as_random + if to == FIRE { 0.0 } else { phys_as_cold_or_light };
        }
        match base.game {
            Game::Poe1 => {
                if has_unholy_might {
                    extras.convert[PHYS][CHAOS] += 100.0;
                }
            }
            Game::Poe2 => {
                let random = store.sum(ModType::Base, s.all_as_random, &ctx, sink) / 3.0;
                for row in &mut extras.gain {
                    row[FIRE] += random + 100.0 * (block_extra_fire + infernal_fire);
                    row[COLD] += random;
                    row[LIGHT] += random + 100.0 * archmage_extra_light;
                    row[CHAOS] += 100.0 * (unholy_poe2_chaos + whispers_chaos);
                }
            }
        }
        let mut conversion = DamageConversion::new(base.game, &store, &s, &ctx, &extras, sink);
        let burned = conversion.keep[PHYS] * holyflame_uptime;
        conversion.convert[PHYS][FIRE] += burned;
        conversion.keep[PHYS] -= burned;
        conversion
    };
    let howl_cold = [howl.gain, howl.gain_max].map(|amount| amount * howl_uptime * eff);
    spreads[COLD] += (howl_cold[1] - howl_cold[0]) * 0.5;
    let raw = [raw_phys, raw_light, raw_cold + (howl_cold[0] + howl_cold[1]) * 0.5, raw_fire, raw_chaos];

    let frenzy_more = if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        1.0 + 0.04 * frenzy_charges
    } else {
        1.0
    };
    let rage_flag = if store.flag(s.rage_spell_damage, &ctx) { ModFlags::SPELL } else { ModFlags::ATTACK };
    let rage_affects_skill = if store.flag(s.rage_spell_damage, &ctx) { skill.is_spell } else { skill.flags.contains(ModFlags::ATTACK) };
    let rage_more = if rage_effect_stacks > 0.0 && rage_affects_skill {
        1.0 + rage_effect_stacks / 100.0
    } else {
        1.0
    };
    let arcane_surge_more = if has_arcane_surge && skill.is_spell && base.game == Game::Poe1 {
        let dmg_pct = store
            .override_val(s.arcane_surge_damage, &ctx, sink)
            .unwrap_or_else(|| store.sum(ModType::Base, s.arcane_surge_damage, &ctx, sink));
        1.0 + (dmg_pct * arcane_surge_effect_mult) / 100.0
    } else {
        1.0
    };
    let repeat_count = if skill.never_repeats { 0.0 } else { store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0) };
    let repeats = base.combat.options.repeats;
    let repeat_avg_more = if repeat_count < 1.0 || repeats == RepeatMode::None {
        1.0
    } else if repeats != RepeatMode::Average {
        let last = match repeat_count.round() as u32 {
            1 => store.more(s.repeat_one_dmg, &ctx, sink),
            2 => store.more(s.repeat_two_dmg, &ctx, sink),
            3 => store.more(s.repeat_three_dmg, &ctx, sink),
            _ => 1.0,
        };
        let growth = (store.more(s.repeat_per_dmg, &ctx, sink) - 1.0) * repeat_count.round();
        last * (1.0 + growth) * store.more(s.repeat_final_dmg, &ctx, sink)
    } else {
        let r1 = store.more(s.repeat_one_dmg, &ctx, sink);
        let r2 = store.more(s.repeat_two_dmg, &ctx, sink);
        let r3 = store.more(s.repeat_three_dmg, &ctx, sink);
        let n = repeat_count.round() as u32;
        let listed = match n {
            1 => (1.0 + r1) / 2.0,
            2 => (1.0 + r1 + r2) / 3.0,
            _ => (f64::from(n) - 2.0 + r1 + r2 + r3) / (f64::from(n) + 1.0),
        };
        let total = f64::from(n) + 1.0;
        let last = store.more(s.repeat_final_dmg, &ctx, sink);
        let step = (store.more(s.repeat_per_dmg, &ctx, sink) - 1.0) * 100.0;
        let growing = if last > 1.0 && step > 0.0 {
            let earlier = (100.0 + step * (total - 2.0) / 2.0) * (total - 1.0);
            (earlier + (100.0 + step * (total - 1.0)) * last) / (total + last - 1.0) / 100.0
        } else {
            1.0 + step * (total - 1.0) / 200.0
        };
        (growing * (listed + (last - 1.0) / total) * 1e9).round() / 1e9
    };
    let adr_dmg_inc = if has_adrenaline { 100.0 } else { 0.0 };

    let spell_to_atk = (skill.flags.contains(ModFlags::ATTACK) && store.flag(s.spell_damage_applies_to_attacks, &ctx)).then(|| {
        let improved = store.highest(s.improved_spell_damage_applies_to_attacks, &ctx);
        if improved > 0.0 { improved / 100.0 } else { 1.0 }
    });
    let mut damage_inc_only_for = |flag: ModFlags| {
        let mut flagged = ctx.clone();
        flagged.flags = flag;
        flagged.keyword_flags = redux_mods::KeywordFlags::empty();
        let with_flag = store.sum(ModType::Inc, s.damage, &flagged, sink);
        flagged.flags = ModFlags::empty();
        with_flag - store.sum(ModType::Inc, s.damage, &flagged, sink)
    };
    let spell_to_atk_inc = spell_to_atk.map_or(0.0, |share| damage_inc_only_for(ModFlags::SPELL).max(0.0) * share);
    let thorns_to_atk_inc = if skill.is_attack && store.flag(s.thorns_damage_applies_to_attacks, &ctx) {
        damage_inc_only_for(ModFlags::THORNS)
    } else {
        0.0
    };

    let proj_speed_uses = [
        (ModFlags::BOW, s.proj_speed_applies_to_bow_dmg),
        (ModFlags::PROJECTILE, s.proj_speed_applies_to_proj_dmg),
    ]
    .into_iter()
    .filter(|&(flag, stat)| skill.flags.contains(flag) && store.flag(stat, &ctx))
    .count() as f64;
    let evasion_to_spell_inc = if (skill.is_spell || spell_to_atk.is_some()) && store.flag(s.evasion_applies_to_spell_damage, &ctx) {
        let unflagged = redux_mods::EvalContext {
            flags: ModFlags::empty(),
            keyword_flags: redux_mods::KeywordFlags::empty(),
            ..ctx.clone()
        };
        let share = if skill.is_spell { 1.0 } else { spell_to_atk.unwrap_or(0.0) };
        (store.sum(ModType::Inc, s.evasion, &unflagged, sink) + dex_evasion_inc) * share
    } else {
        0.0
    };
    let proj_speed_to_bow_inc = if proj_speed_uses > 0.0 {
        let unflagged = redux_mods::EvalContext {
            flags: ModFlags::empty(),
            keyword_flags: redux_mods::KeywordFlags::empty(),
            ..ctx.clone()
        };
        store.sum(ModType::Inc, s.projectile_speed, &unflagged, sink) * proj_speed_uses
    } else {
        0.0
    };
    let bonus_ratio = store.sum(ModType::Base, s.str_bonus_ratio, &ctx, sink);
    let bonus_ratio = if bonus_ratio > 0.0 { bonus_ratio } else { r.melee_phys_inc_per_str };
    let str_bonus = if no_str_bonuses {
        0.0
    } else {
        ((str_val + store.sum(ModType::Base, s.dex_int_to_melee, &ctx, sink)) * bonus_ratio).floor()
    };
    let has_iron_will = base.game == Game::Poe1 && store.flag(s.iron_will, &ctx);
    let strength_boosts_attacks = has_iron_will && spell_to_atk.is_some();
    let melee_str_phys_inc = if strength_boosts_attacks || no_str_bonuses {
        0.0
    } else if skill.flags.contains(ModFlags::MELEE)
        || skill.is_attack && skill.flags.contains(ModFlags::PROJECTILE) && store.flag(s.iron_grip, &ctx)
    {
        str_bonus
    } else {
        0.0
    };

    let transfig_mind_inc = if store.flag(s.transfig_mind, &ctx) { (mana_inc * 0.30).floor() } else { 0.0 };
    let own_es_inc = es_inc_global - store.sum(ModType::Inc, s.global_defences, &ctx, sink);
    let transfig_soul_inc = if store.flag(s.transfig_soul, &ctx) { (own_es_inc * 0.30).floor() } else { 0.0 };
    let transfig_inc = (if skill.is_attack && store.flag(s.transfig_body, &ctx) {
        (life_inc * 0.30).floor()
    } else {
        0.0
    }) + transfig_mind_inc + (if skill.is_spell || spell_to_atk.is_some() {
        transfig_soul_inc * spell_to_atk.unwrap_or(1.0)
    } else {
        0.0
    });

    let can_exert = skill.can_be_exerted(base.game);
    let exert_uptime = |w: &crate::skill_eval::ExertingWarcry| {
        if !can_exert || w.gate.is_some_and(|gate| !ctx.condition(gate)) {
            return 0.0;
        }
        let cycle = (w.cooldown + w.cast_time / action_speed_mult).max(0.05);
        if skill.warcry_max {
            return 1.0;
        }
        ((w.exerts / speed.max(0.05) / cycle).min(1.0) * w.stored_uses).min(1.0)
    };
    let warcries = &base.reservation.exerting_warcries;
    let exerted_uptime = warcries.iter().map(&exert_uptime).fold(0.0, f64::max);
    let intimidating_uptime = warcries
        .iter()
        .filter(|w| w.intimidating && skill.mirage_cooldown.is_none())
        .map(&exert_uptime)
        .fold(0.0, f64::max);
    let exerted_uptime = if skill.mirage_cooldown.is_some() { 1.0 } else { exerted_uptime };
    let (exert_inc, exert_more, exert_attack_more) = if exerted_uptime > 0.0 {
        let wc: f64 = warcries.iter().map(&exert_uptime).sum();
        let inc = store.sum(ModType::Inc, s.exert_increase, &ctx, sink);
        let scaled = |more: f64| 1.0 + (more - 1.0) * exerted_uptime;
        let m_attack = scaled(store.more(s.exert_attack_increase, &ctx, sink));
        let m_base = scaled(store.more(s.exert_increase, &ctx, sink)) * m_attack;
        let oe_per = (store.more(s.overexertion_more, &ctx, sink) - 1.0) * 100.0;
        let ec_per = (store.more(s.echoes_exert_more, &ctx, sink) - 1.0) * 100.0;
        let m_oe = if oe_per > 0.0 { 1.0 + (oe_per * wc) / 100.0 } else { 1.0 };
        let m_ec = if ec_per > 0.0 { 1.0 + (ec_per * wc) / 100.0 } else { 1.0 };
        (inc * exerted_uptime, m_base * m_oe * m_ec, m_attack)
    } else {
        (0.0, 1.0, 1.0)
    };
    let ailment_exert_inc = if skill.mirage_cooldown.is_some() { 0.0 } else { exert_inc };
    let rallying_more: f64 = warcries
        .iter()
        .find(|w| w.rallying_pct_per_ally > 0.0)
        .map_or(1.0, |w| 1.0 + base.combat.nearby_allies.min(5.0) * w.rallying_pct_per_ally / 100.0 * exert_uptime(w));
    let fist_of_war_pct = store.sum(ModType::Base, s.fist_of_war_more, &ctx, sink);
    let fist_of_war_cooldown = store.sum(ModType::Base, s.fist_of_war_cooldown, &ctx, sink);
    if B::RECORDS && base.game == Game::Poe1 && skill.is_slam {
        let more = warcries.iter().map(|w| (w.area_more * exert_uptime(w) + 1e-9).floor()).fold(0.0, f64::max);
        sink.outputs([("StepExertedArea", more)]);
    }
    let fist_of_war_more = if base.game == Game::Poe1 && skill.is_slam && fist_of_war_cooldown > 0.0 {
        let uptime = if skill.warcry_max { 1.0 } else { (1.0 / speed.max(0.05) / fist_of_war_cooldown).min(1.0) };
        if B::RECORDS {
            sink.outputs([("StepBoostedUptime", uptime)]);
        }
        1.0 + fist_of_war_pct / 100.0 * uptime
    } else {
        1.0
    };

    let minion_dmg_inc = if store.flag(s.minion_dmg_applies_to_player, &ctx) {
        let improved = store.highest(s.improved_minion_damage_applies_to_player, &ctx);
        store.sum(ModType::Inc, s.minion_damage, &ctx, sink) * if improved > 0.0 { improved / 100.0 } else { 1.0 }
    } else {
        0.0
    };
    let companion_dmg_inc = if store.flag(s.companion_damage_applies_to_player, &ctx) {
        store.sum(ModType::Inc, s.companion_damage, &ctx, sink)
    } else {
        0.0
    };
    let brand_dmg_inc = if skill.is_brand {
        store.sum(ModType::Inc, s.brand_damage, &ctx, sink)
    } else {
        0.0
    };
    let shield_skill_inc = if skill.is_shield_skill {
        store.sum(ModType::Inc, s.shield_skill_damage, &ctx, sink)
            + (block_chance / 2.0).floor()
                * store.sum(ModType::Base, s.shield_skill_dmg_per_2_block, &ctx, sink)
    } else {
        0.0
    };
    let grenade_dmg_inc = if skill.is_grenade {
        store.sum(ModType::Inc, s.grenade_damage, &ctx, sink)
    } else {
        0.0
    };
    let iron_will_inc = match spell_to_atk {
        Some(share) if strength_boosts_attacks => str_bonus * share,
        _ if has_iron_will && skill.is_spell => str_bonus,
        _ => 0.0,
    };
    let boost_effect = 1.0 + store.sum(ModType::Base, s.ancestral_boost_effect, &ctx, sink);
    let boost_damage_uptime = boost_uptime;
    let boost_uptime = boost_uptime.max((called_rate * strikes_per_use / skill.combined_speed.unwrap_or(speed).max(0.05)).min(1.0));
    let ancestral_boost_more = if skill.is_strike { 1.0 } else { 1.0 + 0.30 * boost_effect * boost_damage_uptime };
    let ancestor_hits = if skill.ancestors_copy { 2.0 * boost_uptime } else { 0.0 };
    let empowered_uptime = empowered_uptime.max(boost_uptime);
    let (boost_uptime, empowered_uptime) =
        if pass.is_ancestor() { (1.0, 1.0) } else { (boost_uptime, empowered_uptime) };
    if B::RECORDS && base.game == Game::Poe2 {
        let area = if skill.is_strike { 0.0 } else { 25.0 * boost_effect * boost_uptime };
        sink.outputs([("StepBoostedUptime", boost_uptime), ("StepBoostedArea", area), ("StepBoostEffect", boost_effect), ("StepEmpoweredUptime", empowered_uptime)]);
    }
    let any_boost_uptime = boost_uptime.max(strike_boost_uptime);
    let boosted_inc = if any_boost_uptime > 0.0 {
        let attack_inc = store.sum(ModType::Inc, s.ancestral_boost_damage, &ctx, sink);
        let boosted_only = match base.boosted {
            Some(cond) if !ctx.condition(cond) => {
                let mut boosted_ctx = ctx.clone();
                boosted_ctx.set_condition(cond, true);
                if B::RECORDS {
                    let area = |ctx: &EvalContext| store.sum(ModType::Inc, s.area_of_effect, ctx, &mut NoopBreakdown);
                    sink.outputs([("StepBoostedSkillArea", (area(&boosted_ctx) - area(&ctx)) * any_boost_uptime)]);
                }
                store.sum(ModType::Inc, s.damage, &boosted_ctx, sink) - store.sum(ModType::Inc, s.damage, &ctx, sink)
            }
            _ => 0.0,
        };
        attack_inc * boost_uptime + boosted_only * any_boost_uptime
    } else {
        0.0
    };
    let empowered_inc = if skill.is_attack && empowered_uptime > 0.0 {
        store.sum(ModType::Inc, s.empowered_increase, &ctx, sink) * empowered_uptime
    } else {
        0.0
    };
    let gen_inc = store.sum(ModType::Inc, s.damage, &ctx, sink)
        + empowered_inc
        + boosted_inc
        + companion_dmg_inc
        + spell_to_atk_inc
        + thorns_to_atk_inc
        + proj_speed_to_bow_inc
        + evasion_to_spell_inc
        + transfig_inc
        + adr_dmg_inc
        + exert_inc
        + minion_dmg_inc
        + brand_dmg_inc
        + shield_skill_inc
        + grenade_dmg_inc
        + iron_will_inc;
    let point_blank_more = if skill.is_attack
        && skill.flags.contains(ModFlags::PROJECTILE)
        && store.flag(s.point_blank, &ctx)
    {
        let distance = ctx.stat_value_opt(s.enemy_distance).unwrap_or(40.0);
        1.0 + 0.3 * if distance < 35.0 { ((35.0 - distance) / 25.0).min(1.0) } else { -((distance - 35.0) / 85.0).min(1.0) }
    } else {
        1.0
    };
    let far_shot_more = if skill.is_attack
        && skill.flags.contains(ModFlags::PROJECTILE)
        && store.flag(s.far_shot, &ctx)
    {
        match base.game {
            Game::Poe1 => {
                let distance = ctx.stat_value_opt(s.enemy_distance).unwrap_or(40.0);
                1.0 + if distance < 25.0 {
                    -0.2 * ((25.0 - distance) / 15.0).min(1.0)
                } else {
                    0.6 * ((distance - 25.0) / 45.0).min(1.0)
                }
            }
            Game::Poe2 => 1.20,
        }
    } else {
        1.0
    };
    let ruthless_share = if base.combat.options.ruthless_max { 1.0 } else { RUTHLESS_BLOW_SHARE };
    let ruthless_hit_pct = store.sum(ModType::Base, s.ruthless_hit_more, &ctx, sink);
    let ruthless_hit_more = if ruthless_hit_pct > 0.0 {
        1.0 + (ruthless_hit_pct / 100.0) * ruthless_share
    } else {
        1.0
    };
    let eviscerate_dmg_more = if eviscerate_strikes > 1.0 {
        ((1.0 + (eviscerate_strikes - 1.0) * 0.025) * 100.0).round() / 100.0
    } else {
        1.0
    };
    let freezing_pulse_more = if base.game == Game::Poe1 && skill.skill_id == "FreezingPulse" {
        let speed_mod = (1.0 + store.sum(ModType::Inc, s.projectile_speed, &ctx, sink) / 100.0)
            * store.more(s.projectile_speed, &ctx, sink);
        let distance = ctx.stat_value_opt(s.enemy_distance).unwrap_or(40.0);
        1.0 - 0.5 * (distance / (60.0 * speed_mod.max(0.01))).min(1.0)
    } else {
        1.0
    };
    let character_more = frenzy_more * rage_more * arcane_surge_more;
    let skill_more = freezing_pulse_more * skill_rule_more * point_blank_more * far_shot_more * repeat_avg_more * exert_more;
    let skill_more = skill_more * pass.mirage_share().unwrap_or(1.0);
    let fewer_uses = if repeats == RepeatMode::Final { 1.0 + repeat_count.round() } else { 1.0 }
        * if base.combat.options.ruthless_max && ruthless_hit_pct > 0.0 { 3.0 } else { 1.0 };
    let own_dps_mult = 1.0 / fewer_uses
        * seals.filter(|_| base.game == Game::Poe1).map_or(skill.dps_multiplier, |(mult, _)| mult) * mirage_rate * skill.mirage_count * chain_hits * projectile_hits * trigger_overlaps * rule.as_ref().map_or(1.0, |rule| rule.hits) * skill.ticks.map_or(1.0, |t| 1.0 + whole_ticks(t));
    let blow_more = ruthless_hit_more * rallying_more * fist_of_war_more;
    let (typed_blow_more, hit_blow_more) = match base.game {
        Game::Poe1 => (1.0, blow_more),
        Game::Poe2 => (blow_more, 1.0),
    };
    let gen_more = store.more_with(s.damage, &ctx, skill_more, character_more, sink)
        * typed_blow_more
        * ancestral_boost_more
        * eviscerate_dmg_more;
    let eo_ele_more = if elemental_overload && !resolute_technique && skill.base_crit_chance > 0.0 {
        1.40
    } else {
        1.0
    };
    let res_above_75 =
        (fire_resist - 75.0).max(0.0) + (cold_resist - 75.0).max(0.0) + (lightning_resist - 75.0).max(0.0);
    let nebulis_ele_inc = res_above_75 * store.sum(ModType::Base, s.ele_dmg_per_res_above_75, &ctx, sink);
    let ele_inc = store.sum(ModType::Inc, s.elemental_damage, &ctx, sink) + nebulis_ele_inc;
    let ele_more = store.more_with(s.elemental_damage, &ctx, 1.0, eo_ele_more, sink);
    let ele_pen = store.sum(ModType::Base, s.elemental_penetration, &ctx, sink);

    let scorch = if ailments_cannot_land {
        0.0
    } else if is_poe1_minion {
        base.combat.scorched_by_summoner
    } else if base.game == Game::Poe1 {
        let from_hits = store.largest_base(s.scorch_base, &ctx) * character_effect(&store, s.enemy_scorch_effect, &ailment_ctx);
        let configured = if ctx.condition(conds.enemy_scorched) { base.combat.scorch_val } else { 0.0 };
        let stacks = if store.flag(s.scorch_can_stack, &ctx) { base.combat.scorch_stacks.clamp(1.0, 2.0) } else { 1.0 };
        from_hits
            .max(store.largest_base(s.scorch_override, &ctx))
            .max(configured)
            .min(30.0)
            .floor()
            * stacks
    } else {
        0.0
    };
    let malediction_inc = if store.flag(s.enemy_malediction, &ctx) { 10.0 } else { 0.0 };
    let eff_enemy_fire_res = base.enemy.fire_resist
        - scorch
        + store.sum(ModType::Base, s.enemy_fire_resist, &ctx, sink)
        + fire_exposure;
    let eff_enemy_cold_res = base.enemy.cold_resist
        - scorch
        + store.sum(ModType::Base, s.enemy_cold_resist, &ctx, sink)
        + cold_exposure;
    let eff_enemy_light_res = base.enemy.lightning_resist
        - scorch
        + store.sum(ModType::Base, s.enemy_lightning_resist, &ctx, sink)
        + lightning_exposure;
    let eff_enemy_chaos_res =
        base.enemy.chaos_resist + store.sum(ModType::Base, s.enemy_chaos_resist, &ctx, sink);

    let capped_resist = |configured: f64, resist: f64| resist.min(configured.clamp(75.0, 90.0));
    let resist_or_override = |stat: redux_mods::StatId, rctx: &redux_mods::EvalContext, summed: f64, sink: &mut B| {
        let scale = (1.0 + store.sum(ModType::Inc, stat, rctx, sink) / 100.0) * store.more(stat, rctx, sink);
        store.override_val(stat, rctx, sink).unwrap_or(summed * scale.max(0.0)).max(ENEMY_RESIST_FLOOR)
    };
    let summed_enemy_fire_res = eff_enemy_fire_res;
    let own_or = |flag: redux_mods::StatId, own: f64, enemy: f64| if store.flag(flag, &ctx) { own } else { enemy };
    let eff_enemy_fire_res = resist_or_override(s.enemy_fire_resist, &ctx, eff_enemy_fire_res, sink);
    let eff_enemy_fire_res = own_or(s.enemy_fire_resist_equals_yours, fire_resist, eff_enemy_fire_res);
    let eff_enemy_fire_res = capped_resist(base.enemy.fire_resist, base.combat.enemy_resists[0].unwrap_or(eff_enemy_fire_res));
    let eff_enemy_cold_res = resist_or_override(s.enemy_cold_resist, &ctx, eff_enemy_cold_res, sink);
    let eff_enemy_cold_res = own_or(s.enemy_cold_resist_equals_yours, cold_resist, eff_enemy_cold_res);
    let eff_enemy_cold_res = capped_resist(base.enemy.cold_resist, base.combat.enemy_resists[1].unwrap_or(eff_enemy_cold_res));
    let eff_enemy_light_res = resist_or_override(s.enemy_lightning_resist, &ctx, eff_enemy_light_res, sink);
    let eff_enemy_light_res = own_or(s.enemy_lightning_resist_equals_yours, lightning_resist, eff_enemy_light_res);
    let eff_enemy_light_res = capped_resist(base.enemy.lightning_resist, base.combat.enemy_resists[2].unwrap_or(eff_enemy_light_res));
    let eff_enemy_chaos_res = resist_or_override(s.enemy_chaos_resist, &ctx, eff_enemy_chaos_res, sink);
    let eff_enemy_chaos_res = capped_resist(base.enemy.chaos_resist, eff_enemy_chaos_res);

    let enemy_proj_inc = if skill.flags.contains(ModFlags::PROJECTILE) {
        store.sum(ModType::Inc, s.enemy_proj_taken, &ctx, sink)
    } else {
        0.0
    };
    let enemy_trap_mine_inc = if skill.flags.intersects(ModFlags::TRAP | ModFlags::MINE) {
        store.sum(ModType::Inc, s.enemy_trap_mine_taken, &ctx, sink)
    } else {
        0.0
    };
    let unnerve_inc = if skill.is_spell && ctx.condition(conds.enemy_unnerved) {
        10.0
    } else {
        0.0
    };
    let intimidate_inc = if (skill.is_attack || base.game == Game::Poe2) && ctx.condition(conds.enemy_intimidated) {
        intimidate
    } else {
        0.0
    };
    let armour_fully_broken =
        base.game == Game::Poe2 && ctx.condition(conds.enemy_armour_broken) && base.combat.broken_armour < 1.0;
    let fba_inc = if armour_fully_broken {
        let eff = (1.0 + store.sum(ModType::Inc, s.fully_broken_armour_effect, &ctx, sink) / 100.0).max(0.0);
        25.0 * eff
    } else {
        0.0
    };
    let fba_all_hits = fba_inc > 0.0 && store.flag(s.fully_broken_armour_all_hits, &ctx);
    let chill_taken = if !ctx.condition(conds.enemy_chilled) {
        0.0
    } else if base.game == Game::Poe2 {
        enemy_chill_poe2(base, &store, &ailment_ctx, sink)
    } else {
        base.combat.enemy_chill_effect
    };
    let chill_taken = base.combat.chilled_by_summoner.unwrap_or(chill_taken);
    if B::RECORDS {
        let most = store.override_val(s.shock_max, &ctx, sink).unwrap_or(if base.game == Game::Poe1 { 50.0 } else { 100.0 });
        let most = most + store.sum(ModType::Base, s.shock_max, &ctx, sink);
        let shock = if ailments_cannot_land { 0.0 } else { shock_inc.max(least_shock.min(most)) };
        sink.outputs([("CurrentShock", shock.floor()), ("CurrentChill", chill_taken.floor())]);
    }
    let chill_cold_inc = if store.flag(s.chill_cold_taken, &ctx) { chill_taken } else { 0.0 };
    let consecrated_inc = (store.sum(ModType::Inc, s.enemy_consecrated_taken, &ctx, sink)
        * (1.0 + store.sum(ModType::Inc, s.consecrated_effect, &ctx, sink) / 100.0))
        .floor();
    let enemy_taken_inc_all = store.sum(ModType::Inc, s.enemy_damage_taken, &ctx, sink)
        + consecrated_inc
        + if store.flag(s.chill_all_taken, &ctx) { chill_taken } else { 0.0 }
        + enemy_proj_inc
        + enemy_trap_mine_inc
        + shock_taken
        + malediction_inc
        + unnerve_inc
        + intimidate_inc
        + if fba_all_hits { fba_inc } else { 0.0 };
    let open_weakness_more = if ctx.condition(conds.enemy_has_open_weakness) {
        1.20
    } else {
        1.0
    };
    let attack_taken = if base.game == Game::Poe1 { intimidate_inc } else { 0.0 };
    let hit_only_taken = enemy_proj_inc + enemy_trap_mine_inc + unnerve_inc + attack_taken;
    let enemy_taken_more_all = store.more(s.enemy_damage_taken, &ctx, sink) * open_weakness_more;
    let mut over_time = ctx.clone();
    over_time.flags &= !(ModFlags::ATTACK | ModFlags::SPELL | ModFlags::HIT);
    let dot_taken_more = store.more(s.enemy_damage_taken, &over_time, sink) / store.more(s.enemy_damage_taken, &ctx, sink).max(1e-9);
    let own_wither = has_unholy_might || store.flag(s.can_wither, &ctx);
    let minion_withers = !own_wither && base.minion.as_ref().is_some_and(|minion| minion.can_wither(base));
    let can_wither = own_wither || minion_withers;
    let withered_inc = if withered_stacks > 0.0 && can_wither {
        let per = match base.game {
            Game::Poe1 => 6.0,
            Game::Poe2 => 5.0,
        };
        let effect = if own_wither { store.sum(ModType::Inc, s.wither_effect, &ctx, sink) } else { 0.0 };
        let eff_mult = (1.0 + effect / 100.0).max(0.0);
        withered_stacks * (per * eff_mult).floor()
    } else {
        0.0
    };
    if B::RECORDS {
        sink.outputs([
            ("StepEnemyBlind", (blind_mult - 1.0) * 100.0),
            ("StepEnemyScorch", scorch),
            ("StepEnemyFireExposure", fire_exposure),
            ("StepEnemyColdExposure", cold_exposure),
            ("StepEnemyLightningExposure", lightning_exposure),
            ("StepEnemyChillCold", chill_cold_inc),
            ("StepEnemyShock", shock_inc),
            ("StepEnemyMalediction", malediction_inc),
            ("StepEnemyUnnerve", if ctx.condition(conds.enemy_unnerved) { 10.0 } else { 0.0 }),
            ("StepEnemyIntimidate", if ctx.condition(conds.enemy_intimidated) { intimidate } else { 0.0 }),
            ("StepEnemyConsecrated", consecrated_inc),
            ("StepEnemyWither", withered_inc),
            ("StepEnemyDebilitate", if debilitated { 10.0 } else { 0.0 }),
            ("StepEnemySap", sap),
            ("StepEnemyOpenWeakness", (open_weakness_more - 1.0) * 100.0),
        ]);
    }
    let (wither_hit_inc, wither_fire_hit_inc, wither_dot_inc) = match base.game {
        Game::Poe1 => (withered_inc.max(base.combat.withered_by_summoner.unwrap_or_default().0), 0.0, 0.0),
        Game::Poe2 if base.combat.withered_by_summoner.is_some() => base.combat.withered_by_summoner.unwrap_or_default(),
        Game::Poe2 if minion_withers => (0.0, 0.0, withered_inc),
        Game::Poe2 => (
            if store.flag(s.withered_adds_chaos_hit_taken, &ctx) { withered_inc } else { 0.0 },
            if store.flag(s.withered_adds_fire_hit_taken, &ctx) { withered_inc } else { 0.0 },
            withered_inc,
        ),
    };
    let enemy_taken = |st: redux_mods::StatId, extra_inc: f64, sink: &mut B| -> f64 {
        let inc = enemy_taken_inc_all + extra_inc + store.sum(ModType::Inc, st, &ctx, sink);
        let more = enemy_taken_more_all * store.more(st, &ctx, sink);
        (1.0 + inc / 100.0).max(0.0) * more
    };
    let over_time_increased = |st: redux_mods::StatId, extra_inc: f64, sink: &mut B| -> f64 {
        enemy_taken_inc_all + extra_inc + store.sum(ModType::Inc, st, &ctx, sink)
    };
    let enemy_taken_over_time = |st: redux_mods::StatId, extra_inc: f64, sink: &mut B| -> f64 {
        let own_more = store.more(st, &over_time, sink) / store.more(st, &ctx, sink).max(1e-9);
        dot_taken_more * own_more * enemy_taken(st, extra_inc, sink)
    };

    let power_crit_inc = if base.game == Game::Poe1 {
        power_charges * 50.0
    } else {
        0.0
    };
    let brittle_base_crit = if ailments_cannot_land { 0.0 } else {
        let inflicted = store.largest_base(s.brittle_base, &ctx) * character_effect(&store, s.enemy_brittle_effect, &unscoped);
        inflicted.max(base.combat.enemy_brittle_effect)
    };
    let enemy_extra_crit = store.sum(ModType::Base, s.enemy_crit_chance_taken, &ctx, sink);
    let never_crit = resolute_technique || store.flag(s.never_crit, &ctx);
    let accuracy_check = if base.game == Game::Poe2 { accuracy_hit_chance } else { 1.0 };
    let fixed_crit = store.override_val(s.crit_chance, &ctx, sink).filter(|_| !never_crit);
    let mut crit_parts = None;
    let crit_before_accuracy = if never_crit {
        0.0
    } else if let Some(chance) = fixed_crit {
        chance.clamp(0.0, 100.0)
    } else {
        let sk_crit = if use_energy_blade {
            7.0
        } else if skill.is_spell {
            if store.flag(s.spell_crit_eq_weapon, &ctx) && (base.main_weapon_crit > 0.0 || base.game == Game::Poe1) {
                base.main_weapon_crit
            } else {
                store
                    .override_val(s.spell_base_crit_override, &ctx, sink)
                    .unwrap_or(skill.base_crit_chance)
            }
        } else {
            skill.base_crit_chance
        };
        let base_c = sk_crit + store.sum(ModType::Base, s.crit_chance, &ctx, sink) + brittle_base_crit;
        let inc_c = store.sum(ModType::Inc, s.crit_chance, &ctx, sink)
            + power_crit_inc
            + store.sum(ModType::Inc, s.enemy_crit_chance_taken, &ctx, sink)
            + if store.flag(s.crit_by_overcapped_lightning, &ctx) { lightning_resist_overcap } else { 0.0 };
        let more_c = store.more(s.crit_chance, &ctx, sink);
        let (added, taken) = match base.game {
            Game::Poe1 => (enemy_extra_crit, 0.0),
            Game::Poe2 => (0.0, enemy_extra_crit),
        };
        let chance = (base_c + added) * (1.0 + inc_c / 100.0).max(0.0) * more_c + taken;
        let cap = store.override_val(s.crit_chance_cap, &ctx, sink).unwrap_or(100.0);
        if B::RECORDS && chance <= cap && taken == 0.0 && !store.flag(s.spell_crit_eq_weapon, &ctx) {
            crit_parts = Some([sk_crit, base_c + added - sk_crit, 1.0 + inc_c / 100.0, more_c]);
        }
        ((chance * 100.0).round() / 100.0).clamp(0.0, cap)
    };
    let always_crits = fixed_crit.is_some_and(|chance| chance >= 100.0);
    let raw_crit_chance = crit_before_accuracy * if always_crits { 1.0 } else { accuracy_check };
    let lucky_crit = store.flag(s.crit_is_lucky, &ctx)
        || (skill.is_spell && store.flag(s.spell_crit_is_lucky, &ctx));
    let pre_bif_crit = if lucky_crit {
        let p = raw_crit_chance / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        raw_crit_chance
    };
    let bifurcate_crit = !never_crit && store.flag(s.bifurcate_crit, &ctx);
    let rolled_crit = if bifurcate_crit {
        let p = pre_bif_crit / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        pre_bif_crit
    };
    let base_crit_share = rolled_crit / 100.0;
    let rolled_crit = match skill.crit_pulse {
        Some((interval, _)) if !never_crit => ((interval - 1.0) * rolled_crit + 100.0) / interval,
        _ => rolled_crit,
    };
    let guaranteed_crits = [
        (3.0, s.every_3_use_crit),
        (4.0, s.every_4_use_crit),
        (5.0, s.every_5_use_crit),
        (6.0, s.every_6_use_crit),
    ];
    let rolled_crit = guaranteed_crits
        .into_iter()
        .filter(|&(_, flag)| base.game == Game::Poe1 && !never_crit && skill.crit_pulse.is_none() && store.flag(flag, &ctx))
        .fold(rolled_crit, |chance, (uses, _)| ((uses - 1.0) * chance + 100.0) / uses);
    let inevitable_crit =
        base.game == Game::Poe2 && rolled_crit > 0.0 && store.flag(s.inevitable_crits, &ctx);
    let crit_chance = if inevitable_crit || fixed_crit.is_some_and(|chance| chance >= 100.0) {
        100.0
    } else if base.game == Game::Poe1 {
        rolled_crit * accuracy_hit_chance
    } else {
        rolled_crit
    };
    let crit_roll_mult = if inevitable_crit {
        let p = rolled_crit / 100.0;
        let crits_per_hit = if bifurcate_crit { 2.0 * pre_bif_crit / rolled_crit } else { 1.0 };
        ((p + 0.5 * (1.0 - p) * p) * crits_per_hit * 100.0).round() / 100.0
    } else if bifurcate_crit && rolled_crit > 0.0 {
        let p = pre_bif_crit / 100.0;
        1.0 + (p * p) / (rolled_crit / 100.0)
    } else {
        1.0
    };
    let no_crit_extra = elemental_overload || store.flag(s.no_crit_extra_damage, &ctx);
    let enemy_extra_multi = store.sum(ModType::Base, s.enemy_crit_multi_taken, &ctx, sink);
    let nightblade_crit_multi = if elusive && store.flag(s.supported_by_nightblade, &ctx) {
        let nb_base = store.sum(ModType::Base, s.nightblade_elusive_crit_mult, &ctx, sink);
        (nb_base * elusive_effect).floor()
    } else {
        0.0
    };
    let crit_multiplier = if no_crit_extra {
        1.0
    } else {
        match base.game {
            Game::Poe1 => {
                let own = match store.override_val(s.crit_multiplier, &ctx, sink) {
                    Some(fixed) => fixed - 100.0,
                    None => {
                        r.base_crit_multiplier_pct - 100.0
                            + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink)
                            + nightblade_crit_multi
                    }
                };
                let bonus_pct = own + enemy_extra_multi;
                let more_cm = store.more(s.crit_multiplier, &ctx, sink) * crit_roll_mult;
                (1.0 + (bonus_pct * more_cm) / 100.0).max(1.0)
            }
            Game::Poe2 => {
                let bonus_base = (r.base_crit_multiplier_pct - 100.0)
                    + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink);
                let bonus_inc = store.sum(ModType::Inc, s.crit_multiplier, &ctx, sink);
                let bonus_more = store.more(s.crit_multiplier, &ctx, sink);
                let bonus = match store.override_val(s.crit_multiplier, &ctx, sink) {
                    Some(fixed) if inevitable_crit => fixed / 100.0,
                    Some(fixed) => fixed / 100.0 * crit_roll_mult,
                    None => bonus_base / 100.0 * (1.0 + bonus_inc / 100.0).max(0.0) * bonus_more * crit_roll_mult,
                };
                // Binary fractions decide the ties, so the sum runs in PoB's order.
                let hundredths = ((bonus + enemy_extra_multi / 100.0) * 100.0 + 0.5).floor();
                (1.0 + hundredths / 100.0).max(1.0)
            }
        }
    };
    let crit_effect = 1.0 + (crit_chance / 100.0) * (crit_multiplier - 1.0);
    let splits_crits = !pass.only_crits() && crit_chance > 0.0 && store.depends_on(conds.crit_cond);
    let crits_in_pass = match pass {
        _ if pass.only_crits() => 1.0,
        _ if splits_crits => 0.0,
        _ => crit_chance / 100.0,
    };
    let pass_crit_effect = 1.0 + crits_in_pass * (crit_multiplier - 1.0);
    let pulse_more = skill.crit_pulse.map_or(1.0, |(interval, more)| {
        let multiplier = if never_crit { 1.0 } else { crit_multiplier };
        let normal = (interval - 1.0) * (1.0 + base_crit_share * (multiplier - 1.0));
        let pulse = (normal + (1.0 + more / 100.0) * multiplier) / (interval * crit_effect);
        store.more_with(s.damage, &ctx, skill_more * pulse, character_more, &mut NoopBreakdown)
            / store.more_with(s.damage, &ctx, skill_more, character_more, &mut NoopBreakdown)
    });

    let invert_any_ele = store.sum(ModType::Base, s.invert_ele_res_chance, &ctx, sink);
    let [invert_fire, invert_cold, invert_light] =
        [s.invert_fire_res_chance, s.invert_cold_res_chance, s.invert_lightning_res_chance]
            .map(|stat| ((invert_any_ele + store.sum(ModType::Base, stat, &ctx, sink)) / 100.0).clamp(0.0, 1.0));
    let invert_chaos = (store.sum(ModType::Base, s.invert_chaos_res_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
    let unpenetrable_ele = store.flag(s.cannot_ele_pen_ignore, &ctx);
    let ignore_positive_ele = store.flag(s.ignore_non_negative_ele_res, &ctx);
    let ignore_ele_all = store.flag(s.ignore_ele_res, &ctx);
    let mut crit_ctx = ctx.clone();
    crit_ctx.set_condition(conds.crit_cond, true);
    let ignore_fire = ignore_ele_all || store.flag(s.ignore_fire_res, &ctx) || store.flag(s.enemy_ignored_fire_res, &ctx);
    let ignore_cold = ignore_ele_all || store.flag(s.ignore_cold_res, &ctx) || store.flag(s.enemy_ignored_cold_res, &ctx);
    let ignore_light = ignore_ele_all || store.flag(s.ignore_lightning_res, &ctx) || store.flag(s.enemy_ignored_lightning_res, &ctx);
    let pen_floor = store.sum(ModType::Base, s.elemental_penetration_minimum, &ctx, sink);
    let penetrated = |res: f64, pen: f64, floor: f64| match base.game {
        Game::Poe1 => res - pen,
        Game::Poe2 if res > floor => (res - pen).max(floor),
        Game::Poe2 => res,
    };
    let ignore_any_ele = store.sum(ModType::Base, s.ignore_ele_res_chance, &ctx, sink);
    let [fire_kept, cold_kept, light_kept, chaos_kept] = [
        (s.ignore_fire_res_chance, ignore_any_ele),
        (s.ignore_cold_res_chance, ignore_any_ele),
        (s.ignore_lightning_res_chance, ignore_any_ele),
        (s.ignore_chaos_res_chance, 0.0),
    ]
    .map(|(stat, shared)| 1.0 - (store.sum(ModType::Base, stat, &ctx, sink) + shared).clamp(0.0, 100.0) / 100.0);
    let ele_res_hit_mult = |res: f64, pen: f64, ignored: bool, kept: f64, inverts: f64| -> f64 {
        if ignored && !unpenetrable_ele {
            return 1.0;
        }
        let effective = |res: f64| match (unpenetrable_ele, ignore_positive_ele && res >= 0.0) {
            (true, _) => res,
            (false, true) => 0.0,
            (false, false) => penetrated(res, pen, pen_floor),
        };
        let normal = 1.0 - effective(res) * kept / 100.0;
        if inverts > 0.0 {
            let inverted = 1.0 - effective(-res) * kept / 100.0;
            normal * (1.0 - inverts) + inverted * inverts
        } else {
            normal
        }
    };

    let phys_inc =
        melee_str_phys_inc + store.sum(ModType::Inc, s.phys_damage, &ctx, sink);
    let vampiric_more = whole_percent(1.0 + 0.3 * vampiric_uptime);
    let phys_more = store.more(s.phys_damage, &ctx, sink) * vampiric_more;
    let fire_inc = store.sum(ModType::Inc, s.fire_damage, &ctx, sink);
    let fire_more = store.more(s.fire_damage, &ctx, sink);
    let cold_inc = store.sum(ModType::Inc, s.cold_damage, &ctx, sink);
    let cold_more = store.more(s.cold_damage, &ctx, sink);
    let light_inc = store.sum(ModType::Inc, s.lightning_damage, &ctx, sink);
    let light_more = store.more(s.lightning_damage, &ctx, sink);
    let chaos_inc = store.sum(ModType::Inc, s.chaos_damage, &ctx, sink);
    let chaos_more = store.more(s.chaos_damage, &ctx, sink);

    let mixed = |amounts: &[f64; 5], to: usize| {
        amounts[to] * conversion.keep[to] + (0..5).map(|from| amounts[from] * conversion.share(from, to)).sum::<f64>()
    };
    let mut spread_shares: [f64; 5] = std::array::from_fn(|i| {
        let average = mixed(&raw, i);
        if average > 0.0 { mixed(&spreads, i) / average } else { 0.0 }
    });
    let after_rounding = ancestral_boost_more * typed_blow_more;
    let mut rolls = [[0.0; 2]; 5];
    let mut poe1_sources: Option<(TaggedBuckets, TaggedBuckets)> = None;
    let (phys_hit_pre_mit, fire_hit_pre_mit, cold_hit_pre_mit, light_hit_pre_mit, chaos_hit_pre_mit) =
        if base.game == Game::Poe1 {
            let arriving = |more: f64| [1.0, if raw[1] > 0.0 { more } else { 1.0 }, 1.0, 1.0, 1.0];
            let lows = conversion.tagged_buckets(std::array::from_fn(|i| raw[i] - spreads[i]), arriving(min_light_more));
            let highs = conversion.tagged_buckets(std::array::from_fn(|i| raw[i] + spreads[i]), arriving(max_light_more));
            let combined = |share: fn(f64, f64) -> f64| -> TaggedBuckets {
                std::array::from_fn(|i| std::array::from_fn(|tags| share(lows[i][tags], highs[i][tags])))
            };
            let [pb, lb, cb, fb, chb] = combined(|low, high| (low + high) * 0.5);
            let spread_buckets = combined(|low, high| (high - low) * 0.5);
            let scaling = DamageScaling {
                gen: (gen_inc, gen_more),
                ele: (ele_inc, ele_more),
                types: [
                    (phys_inc, phys_more),
                    (light_inc, light_more),
                    (cold_inc, cold_more),
                    (fire_inc, fire_more),
                    (chaos_inc, chaos_more),
                ],
            };
            let mut whole = |i: usize, average: &_| {
                let keep = conversion.keep[i];
                if keep <= 0.0 {
                    return 0.0;
                }
                let (average, spread) = (scaling.apply(average, 0), scaling.apply(&spread_buckets[i], 0));
                let (low, high) = (((average - spread) / keep).round(), ((average + spread) / keep).round());
                if low + high > 0.0 {
                    spread_shares[i] = (high - low) / (high + low);
                }
                rolls[i] = [low * keep, high * keep];
                (low + high) * 0.5 * keep
            };
            let hits = (whole(0, &pb), whole(3, &fb), whole(2, &cb), whole(1, &lb), whole(4, &chb));
            poe1_sources = Some(([pb, lb, cb, fb, chb], spread_buckets));
            hits
        } else {
            let types = [
                (gen_inc + phys_inc, phys_more, (min_phys_more, max_phys_more)),
                (gen_inc + ele_inc + light_inc, ele_more * light_more, (min_light_more, max_light_more)),
                (gen_inc + ele_inc + cold_inc, ele_more * cold_more, (1.0, 1.0)),
                (gen_inc + ele_inc + fire_inc, ele_more * fire_more, (1.0, 1.0)),
                (gen_inc + chaos_inc, chaos_more, (1.0, 1.0)),
            ];
            let lows = conversion.summed(std::array::from_fn(|i| raw[i] - spreads[i]));
            let highs = conversion.summed(std::array::from_fn(|i| raw[i] + spreads[i]));
            let hits: [f64; 5] = std::array::from_fn(|i| {
                let (inc, more, (min_more, max_more)) = types[i];
                let (inc, more) = ((1.0 + inc / 100.0).max(0.0), gen_more * more / after_rounding);
                let low = (lows[i] * inc * more * (min_more * min_dmg_more)).round();
                let high = (highs[i] * inc * more * (max_more * max_dmg_more)).round();
                let average = (low + high) * 0.5 * after_rounding;
                spread_shares[i] = if average > 0.0 { (high - low) / (high + low) } else { 0.0 };
                rolls[i] = [low * after_rounding, high * after_rounding];
                average
            });
            if skill.unscalable_phys > 0.0 {
                rolls = [[0.0; 2]; 5];
                rolls[0] = [skill.unscalable_phys; 2];
                (skill.unscalable_phys, 0.0, 0.0, 0.0, 0.0)
            } else {
                (hits[0], hits[3], hits[2], hits[1], hits[4])
            }
        };
    let deals = [s.deal_no_phys, s.deal_no_light, s.deal_no_cold, s.deal_no_fire, s.deal_no_chaos]
        .map(|disabled| if store.flag(disabled, &ctx) || store.flag(s.deal_no_damage, &ctx) { 0.0 } else { 1.0 });
    let phys_hit_pre_mit = phys_hit_pre_mit * deals[0];
    let light_hit_pre_mit = light_hit_pre_mit * deals[1];
    let cold_hit_pre_mit = cold_hit_pre_mit * deals[2];
    let fire_hit_pre_mit = fire_hit_pre_mit * deals[3];
    let chaos_hit_pre_mit = chaos_hit_pre_mit * deals[4];
    if let Some((sources, spreads)) = &mut poe1_sources {
        for (i, dealt) in deals.into_iter().enumerate() {
            sources[i].iter_mut().chain(&mut spreads[i]).for_each(|v| *v *= dealt);
        }
    }

    let (luck, ailment_luck, normal_luck, crit_luck, luck_of_last) = {
        let any = store.flag(s.lucky_hits, &ctx);
        let ele = store.flag(s.lucky_ele_hits, &ctx);
        let general = store.sum(ModType::Base, s.lucky_hits_chance, &ctx, sink);
        let unlucky = if store.flag(s.unlucky_hits, &ctx) { 1.0 } else { 0.0 };
        let gain = if store.flag(s.unexciting, &ctx) {
            0.0
        } else if store.flag(s.extreme_luck, &ctx) {
            0.5
        } else {
            1.0 / 3.0
        };
        let crits = store.flag(s.lucky_crits, &ctx);
        let non_crit_lightning = store.flag(s.lucky_lightning_non_crits, &ctx);
        let by_type = [
            (false, store.sum(ModType::Base, s.lucky_phys_chance, &ctx, sink)),
            (
                ele || store.flag(s.lucky_lightning_hits, &ctx),
                store.sum(ModType::Base, s.lucky_lightning_chance, &ctx, sink),
            ),
            (ele || store.flag(s.lucky_cold_hits, &ctx), 0.0),
            (ele || store.flag(s.lucky_fire_hits, &ctx), 0.0),
            (store.flag(s.lucky_chaos_hits, &ctx), 0.0),
        ];
        let crit_chance_lucky = store.sum(ModType::Base, s.crit_lucky_chance, &ctx, sink);
        let crit_share = crits_in_pass * crit_multiplier / pass_crit_effect;
        let rolled = |general: f64, crit_chance_lucky: f64, crit_share: f64| std::array::from_fn::<f64, 5, _>(|i| {
            let (always, chance) = by_type[i];
            let lucky = |forced: bool, extra: f64| {
                let chance = if forced || any || always { 1.0 } else { ((chance + general + extra) / 100.0).min(1.0) };
                (chance - unlucky) * gain * spread_shares[i]
            };
            1.0 + crit_share * lucky(crits, crit_chance_lucky) + (1.0 - crit_share) * lucky(non_crit_lightning && i == 1, 0.0)
        });
        let hit = rolled(general, crit_chance_lucky, crit_share);
        let of_ailment = if base.game == Game::Poe2 { rolled(0.0, 0.0, crit_share) } else { hit };
        let last = (0..5).rev().find(|i| deals[*i] > 0.0).unwrap_or(CHAOS);
        let gained = if store.flag(s.extreme_luck, &ctx) { 2.0 } else { 1.0 } * if store.flag(s.unexciting, &ctx) { 0.0 } else { 1.0 };
        let luck_of_last = [non_crit_lightning && last == LIGHT, crits].map(|forced| {
            let chance = if forced || any || by_type[last].0 { 1.0 } else { ((by_type[last].1 + general) / 100.0).min(1.0) };
            (chance - unlucky) * gained
        });
        (hit, of_ailment, rolled(general, 0.0, 0.0), rolled(general, crit_chance_lucky, 1.0), luck_of_last)
    };
    let phys_hit_pre_mit = phys_hit_pre_mit * luck[0];
    let light_hit_pre_mit = light_hit_pre_mit * luck[1];
    let cold_hit_pre_mit = cold_hit_pre_mit * luck[2];
    let fire_hit_pre_mit = fire_hit_pre_mit * luck[3];
    let chaos_hit_pre_mit = chaos_hit_pre_mit * luck[4];

    let intimidating_dd = intimidating_uptime * 100.0;
    let exert_dd = store.sum(ModType::Base, s.exert_double_damage, &ctx, sink) * exerted_uptime;
    let dd_on_crit = store.sum(ModType::Base, s.double_damage_on_crit, &ctx, sink) * crit_chance / 100.0;
    let td_on_crit = store.sum(ModType::Base, s.triple_damage_on_crit, &ctx, sink) * crit_chance / 100.0;
    let td_chance =
        (store.sum(ModType::Base, s.triple_damage_chance, &ctx, sink) + td_on_crit + 3.0 * brutal_charges).clamp(0.0, 100.0);
    let dd_chance = (store.sum(ModType::Base, s.double_damage_chance, &ctx, sink) + dd_on_crit + intimidating_dd + exert_dd)
        .clamp(0.0, 100.0)
        * (1.0 - td_chance / 100.0);
    let scaled_damage_mult = if skill.unscalable_phys > 0.0 {
        1.0
    } else {
        (1.0 + dd_chance / 100.0 + 2.0 * td_chance / 100.0) * hit_blow_more
    };
    let crushed = if store.flag(s.enemy_crushed, &ctx) { -15.0 } else { 0.0 };
    let (armour_mult, normal_hit_armour_mult, crit_armour_mult) = {
        let size = if pass.is_ancestor() { 0.5 } else { 1.0 };
        let hit = phys_hit_pre_mit.max(1.0) * scaled_damage_mult * size;
        let ignored = if store.flag(s.ignore_phys_reduction, &ctx) {
            1.0
        } else {
            let chance = store.sum(ModType::Base, s.ignore_phys_reduction_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
            match base.combat.options.ignores_reduction {
                Some(always) if chance > 0.0 && chance < 1.0 => f64::from(u8::from(always)),
                _ => chance,
            }
        };
        let flat = (store.sum(ModType::Base, s.enemy_phys_reduction, &ctx, sink)
            + store.sum(ModType::Base, s.enemy_own_phys_reduction, &ctx, sink)
            + crushed)
            / 100.0;
        let partly = store.sum(ModType::Base, s.partial_ignore_phys_reduction, &ctx, sink) / 100.0;
        let counted =
            1.0 - (store.sum(ModType::Base, s.ignore_armour_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
        let armour = if armour_fully_broken {
            if store.flag(s.arm_break_below_zero, &ctx) { -enemy_armour } else { 0.0 }
        } else {
            (enemy_armour - base.combat.broken_armour - store.sum(ModType::Base, s.enemy_ignored_armour, &ctx, sink)).max(0.0)
        };
        let least = if base.game == Game::Poe2 { -1.0 } else { 0.0 };
        let taken = |h: f64| {
            let reduction = (r.armour_mitigation(armour, h) * counted + flat).clamp(least, ENEMY_PHYS_REDUCTION_CAP);
            1.0 - if ignored >= 1.0 { 0.0 } else if reduction > 0.0 { reduction * (1.0 - ignored - partly).max(0.0) } else { reduction }
        };
        let normal = taken(hit);
        let crit = taken(hit * crit_multiplier);
        let mixed = ((1.0 - crits_in_pass) * normal + crits_in_pass * crit_multiplier * crit) / pass_crit_effect;
        (mixed, normal, crit)
    };
    let phys_hit = phys_hit_pre_mit
        * armour_mult
        * enemy_taken(s.enemy_phys_taken, if fba_all_hits { 0.0 } else { fba_inc }, sink);
    let fire_pen_overcap_cap = store.override_val(s.fire_pen_overcap, &ctx, sink).unwrap_or(0.0);
    let fire_pen_overcap_rate = store.sum(ModType::Base, s.fire_pen_per_overcap_fire_res, &ctx, sink);
    let fire_pen_from_overcap = if fire_pen_overcap_cap > 0.0 {
        fire_resist_overcap.min(fire_pen_overcap_cap)
    } else if fire_pen_overcap_rate > 0.0 {
        (fire_resist_overcap * fire_pen_overcap_rate).min(200.0)
    } else {
        0.0
    };
    let fire_pen =
        ele_pen + store.sum(ModType::Base, s.fire_penetration, &ctx, sink) + fire_pen_from_overcap;
    let cold_pen = ele_pen + store.sum(ModType::Base, s.cold_penetration, &ctx, sink);
    let light_pen = ele_pen + store.sum(ModType::Base, s.lightning_penetration, &ctx, sink);
    let mut ele_defence = [
        (eff_enemy_fire_res, fire_pen),
        (eff_enemy_cold_res, cold_pen),
        (eff_enemy_light_res, light_pen),
    ];
    let chaos_pen = store.sum(ModType::Base, s.chaos_penetration, &ctx, sink);
    let highest = store.flag(s.chaos_uses_highest_res, &ctx);
    let mut chaos_defence = (eff_enemy_chaos_res, chaos_pen);
    if highest || store.flag(s.chaos_uses_lowest_res, &ctx) {
        for own in ele_defence {
            if (highest && own.0 > chaos_defence.0) || (!highest && own.0 < chaos_defence.0) {
                chaos_defence = own;
            }
        }
    }
    let (hit_chaos_res, chaos_pen) = chaos_defence;
    if store.flag(s.ele_uses_lowest_res, &ctx) {
        let lowest = ele_defence.into_iter().fold(ele_defence[0], |a, b| if b.0 < a.0 { b } else { a });
        ele_defence = ele_defence.map(|own| if lowest.0 < own.0 { lowest } else { own });
    }
    let [(hit_fire_res, fire_pen), (hit_cold_res, cold_pen), (hit_light_res, light_pen)] = ele_defence;
    let fire_effect = enemy_taken(s.enemy_fire_taken, wither_fire_hit_inc, sink)
        * ele_res_hit_mult(hit_fire_res, fire_pen, ignore_fire, fire_kept, invert_fire);
    let cold_effect = enemy_taken(s.enemy_cold_taken, chill_cold_inc, sink)
        * ele_res_hit_mult(hit_cold_res, cold_pen, ignore_cold, cold_kept, invert_cold);
    let light_effect = enemy_taken(s.enemy_lightning_taken, 0.0, sink)
        * ele_res_hit_mult(hit_light_res, light_pen, ignore_light, light_kept, invert_light);
    let [fire_hit, cold_hit, light_hit] =
        [fire_hit_pre_mit * fire_effect, cold_hit_pre_mit * cold_effect, light_hit_pre_mit * light_effect];
    let chaos_hit = chaos_hit_pre_mit
        * [(hit_chaos_res, 1.0 - invert_chaos), (-hit_chaos_res, invert_chaos)]
            .map(|(res, share)| (1.0 - penetrated(res, chaos_pen, 0.0) * chaos_kept / 100.0) * share)
            .iter()
            .sum::<f64>()
        * enemy_taken(s.enemy_chaos_taken, wither_hit_inc, sink);

    let own_hits = [phys_hit, light_hit, cold_hit, fire_hit, chaos_hit];
    let hit_by_type = own_hits.map(|hit| hit * scaled_damage_mult);
    if pass.only_crits() {
        return CalcOutput { hit_by_type: own_hits, ..CalcOutput::default() };
    }
    let mut crit_hits = own_hits;
    let [phys_hit, light_hit, cold_hit, fire_hit, chaos_hit] = if splits_crits {
        let crits = calculate_hand(base, skill, is_off_hand, overlay, pass.crit_half(), &mut NoopBreakdown).hit_by_type;
        let share = crit_chance / 100.0;
        crit_hits = crits;
        std::array::from_fn(|i| {
            (own_hits[i] * (1.0 - share) + crits[i] * share * crit_multiplier) / crit_effect
        })
    } else {
        own_hits
    };
    let base_hit_pre_dd = if avatar_of_fire {
        fire_hit.max(0.0)
    } else {
        (phys_hit + fire_hit + cold_hit + light_hit + chaos_hit).max(0.0)
    };
    let base_hit = base_hit_pre_dd * scaled_damage_mult;
    let average_hit = base_hit * crit_effect * hit_chance * pulse_more;
    if pass.mirage_share().is_some() {
        return CalcOutput { average_hit, ..CalcOutput::default() };
    }
    let summoned_copies = summoned_copies
        .iter()
        .map(|(less, copies)| {
            let copy = calculate_hand(base, skill, is_off_hand, overlay, HitPass::Mirage(*less), &mut NoopBreakdown);
            copies * copy.average_hit / average_hit.max(1e-9)
        })
        .sum::<f64>();
    let skill_dps_mult = (1.0 + summoned_copies) * own_dps_mult;

    let repeats_per_seal = store.sum(ModType::Base, s.repeats_per_seal, &ctx, sink);
    let seal_cooldown = (store.sum(ModType::Base, s.seal_gain_frequency, &ctx, sink) / 100.0 / skill.base_speed.max(1e-9)
        + store.sum(ModType::Base, s.seal_gain_interval, &ctx, sink))
        / ((1.0 + store.sum(ModType::Inc, s.seal_gain_frequency, &ctx, sink) / 100.0)
            * store.more(s.seal_gain_frequency, &ctx, sink))
        .max(0.05);
    if B::RECORDS && base.game == Game::Poe2 {
        sink.outputs([("StepSealCooldown", seal_cooldown)]);
    }
    let seal_repeats = if repeats_per_seal > 0.0 && speed > 0.0 && seal_cooldown > 0.0 && !skill.is_channeled && !skill.is_triggered {
        let from_projectiles = if store.flag(s.projectiles_add_repeats, &ctx) {
            let count = 1.0 + added_projectiles(&ctx, sink);
            (count * store.more(s.projectile_count, &ctx, sink) - 1.0).max(0.0)
        } else {
            0.0
        };
        let most = store.sum(ModType::Base, s.seal_count, &ctx, sink);
        let (seals, slowdown) = if store.flag(s.use_max_unleash, &ctx) {
            (most, 0.0)
        } else {
            let per_use = 1.0 / speed / seal_cooldown;
            let growth = 0.05 * repeats_per_seal * per_use;
            let sustained = if growth < 1.0 { per_use * (1.0 + 0.05 * from_projectiles) / (1.0 - growth) } else { most };
            (sustained.min(most), 0.05)
        };
        if B::RECORDS {
            sink.outputs([("SealRepeats", seals * repeats_per_seal + from_projectiles)]);
        }
        Some((seals * repeats_per_seal + from_projectiles, slowdown))
    } else {
        None
    };
    let hits_per_use = 1.0 + seal_repeats.map_or(0.0, |(repeats, _)| repeats);
    let seal_repeat_mult = seal_repeats.map_or(1.0, |(repeats, slowdown)| hits_per_use / (1.0 + slowdown * repeats));
    let barrage_dps_mult = match base.reservation.barrage.filter(|_| skill.is_barrageable && speed > 0.0) {
        Some(barrage) => {
            let kept = store.sum(ModType::Base, s.frenzy_charges_min, &ctx, sink);
            let spent = if skill.keeps_charges { 0.0 } else { (frenzy_charges - kept).max(0.0) };
            let repeats = barrage.repeats + barrage.repeats_per_charge * spent;
            let channel_time = skill.has_own_channel_time.then(|| {
                let casts = if let Some(HitCadence::Casts(casts)) = skill.cadence { casts } else { 1.0 };
                let limited = base.game == Game::Poe2 && !skill.is_triggered && speed < raw_speed;
                let (channel_speed, wait) = if limited { (raw_speed, use_interval) } else { (speed, 0.0) };
                let channel_time = (casts / channel_speed).max(skill.min_channel_time);
                (channel_time, channel_time.max(wait))
            });
            let use_time = channel_time.map_or(1.0 / speed, |(_, interval)| interval);
            let attack_time = channel_time.map_or(1.0 / raw_speed, |(channel, _)| channel);
            let cooldown = (barrage.cooldown + attack_time * barrage.cooldown_per_attack_time)
                .min(barrage.max_cooldown)
                / barrage.recovery;
            1.0 + repeats / hits_per_use * barrage.repeat_damage * (use_time / cooldown).min(1.0)
        }
        None => 1.0,
    };
    let brand_attached_mult = if skill.is_brand {
        let limit = (1.0 + store.sum(ModType::Base, s.brands_attached_max, &ctx, sink)).max(1.0);
        if base.combat.attached_brands > 0.0 { limit.min(base.combat.attached_brands) } else { limit }
    } else {
        1.0
    };
    let echo_repeat_mult =
        if base.game == Game::Poe2 && !skill.is_channeled && !skill.is_triggered {
        let echo_chance = store.sum(ModType::Base, s.spell_echo_chance, &ctx, sink).clamp(0.0, 100.0)
            + store.sum(ModType::Base, s.ready_stance_echo_chance, &ctx, sink).clamp(0.0, 100.0) * 0.5;
        let rep_chance = store.sum(ModType::Base, s.repeat_chance, &ctx, sink).clamp(0.0, 100.0)
            + 100.0 * store.sum(ModType::Base, s.guaranteed_repeats, &ctx, sink).max(0.0);
        if echo_chance > 0.0 || rep_chance > 0.0 {
            (1.0 + (echo_chance + rep_chance) / 100.0) / (1.0 + rep_chance * 0.0005)
        } else {
            1.0
        }
    } else {
        1.0
    };
    let mut impales = false;
    let impale_dps = if base.game == Game::Poe1 && deals[0] > 0.0 {
        let mut chance =
            |ctx: &EvalContext| store.sum(ModType::Base, s.impale_chance, ctx, sink).clamp(0.0, 100.0) / 100.0;
        let crit = crit_chance / 100.0;
        let imp_chance = chance(&ctx) * (1.0 - crit) + chance(&crit_ctx) * crit;
        impales = chance(&ctx) + chance(&crit_ctx) > 0.0;
        if imp_chance > 0.0 {
            let while_bleeding = store.sum(ModType::Inc, s.impale_effect_on_bleed, &ctx, sink)
                * (store.sum(ModType::Base, s.bleed_chance, &ctx, sink) / 100.0).min(1.0);
            let imp_eff = (1.0 + (store.sum(ModType::Inc, s.impale_effect, &ctx, sink) + while_bleeding) / 100.0).max(0.0)
                * store.more(s.impale_effect, &ctx, sink);
            let returned = 0.10 * imp_eff * impales_on_enemy;
            let stored = phys_hit_pre_mit * scaled_damage_mult * crit_effect;
            let reduction = r.armour_mitigation(enemy_armour, returned * stored)
                + (crushed
                    + store.sum(ModType::Base, s.enemy_own_phys_reduction, &ctx, sink)
                    + store.sum(ModType::Base, s.enemy_impale_phys_reduction, &ctx, sink))
                    / 100.0;
            let mut impale_ctx = ctx.clone();
            impale_ctx.flags = ModFlags::HIT;
            impale_ctx.keyword_flags = redux_mods::KeywordFlags::empty();
            let taken_inc = enemy_taken_inc_all
                - store.sum(ModType::Inc, s.enemy_damage_taken, &ctx, sink)
                - (enemy_proj_inc + enemy_trap_mine_inc + unnerve_inc + intimidate_inc)
                + store.sum(ModType::Inc, s.enemy_damage_taken, &impale_ctx, sink)
                + store.sum(ModType::Inc, s.enemy_phys_taken, &impale_ctx, sink);
            let taken_more =
                store.more(s.enemy_damage_taken, &impale_ctx, sink) * store.more(s.enemy_phys_taken, &impale_ctx, sink);
            stored
                * hit_chance
                * hit_rate_for_dps
                * skill_dps_mult
                * returned
                * (1.0 - if store.flag(s.ignore_impale_reduction, &ctx) { 0.0 } else { reduction.clamp(0.0, ENEMY_PHYS_REDUCTION_CAP) })
                * imp_chance
                * (1.0 + taken_inc / 100.0).max(0.0)
                * taken_more
        } else {
            0.0
        }
    } else {
        0.0
    };
    if pass == HitPass::Ancestor {
        return CalcOutput { average_hit: average_hit * 0.5, ..CalcOutput::default() };
    }
    let copied_damage = if ancestor_hits > 0.0 {
        let copy = calculate_hand(base, skill, is_off_hand, overlay, HitPass::Ancestor, &mut NoopBreakdown);
        copy.average_hit * ancestor_hits
    } else {
        0.0
    };
    let unleash_mult = match base.reservation.unleash.filter(|_| skill.is_unleashable && !skill.is_triggered && !skill.flags.contains(ModFlags::TOTEM)) {
        Some(unleash) => {
            let cast_speed = (1.0 + speed_inc / 100.0) * speed_more;
            let cast_time = 1.0 / (skill.base_speed * cast_speed).max(1e-9);
            let cooldown = unleash.cooldown + cast_time * unleash.cooldown_per_cast_time;
            let shared_inc = sands_of_time_inc + buffed_cast_speed + if has_arcane_surge { arcane_surge_cast_speed } else { 0.0 };
            let own_speed = (1.0 + (unleash.speed_inc + shared_inc) / 100.0).max(0.05) * unleash.speed_more;
            let unleash_time = unleash.cast_time / own_speed;
            1.0 + (unleash.repeats * cast_time - unleash_time) / (cooldown + unleash_time)
        }
        None => 1.0,
    };
    let poe2_seal_mult = seals.filter(|_| base.game == Game::Poe2).map_or(1.0, |(mult, _)| mult);
    let grenade_mult = 1.0 + store.sum(ModType::Base, s.grenade_activate_twice, &ctx, sink).min(100.0) / 100.0;
    let rearm_mult = if skill.triggered_by_trap || store.flag(s.can_create_hazards, &ctx) {
        1.0 + store.sum(ModType::Base, s.hazard_rearm_chance, &ctx, sink) / 100.0
    } else {
        1.0
    };
    let repeat_dps_mult = whole_percent(seal_repeat_mult * barrage_dps_mult * echo_repeat_mult * unleash_mult * poe2_seal_mult * rearm_mult)
        * whole_percent(grenade_mult);
    let dps_mod = (1.0 + store.sum(ModType::Inc, s.dps, &ctx, sink) / 100.0).max(0.0)
        * store.more(s.dps, &ctx, sink);
    let aftershock_mult = if skill.is_slam && !skill.no_aftershocks {
        let chance = store.sum(ModType::Base, s.aftershock_chance, &ctx, sink) / 100.0;
        1.0 + chance
            * store.more(s.aftershock_damage, &ctx, sink)
            * store.more(s.all_aftershock_damage, &ctx, sink)
    } else {
        1.0
    };
    let impale_share = impale_dps * dps_mod * brand_attached_mult;
    let return_mult = match base.combat.options.returning {
        Some((chance, cannot)) if skill.flags.contains(ModFlags::PROJECTILE) && !store.flag(cannot, &ctx) => {
            1.0 + store.sum(ModType::Base, chance, &ctx, sink).min(100.0) / 100.0
        }
        _ => 1.0,
    };
    let hit_rate_for_dps = hit_rate_for_dps * return_mult;
    let hit_dps = (average_hit + copied_damage)
        * hit_rate_for_dps
        * skill_dps_mult
        * dps_mod
        * aftershock_mult
        * brand_attached_mult
        * repeat_dps_mult
        + impale_share;

    let mut ailment_ctx = ctx.clone();
    ailment_ctx.flags = (ailment_ctx.flags & !(ModFlags::HIT | ModFlags::MELEE | ModFlags::MELEE_HIT | ModFlags::ATTACK | ModFlags::SPELL | ModFlags::CAST))
        | ModFlags::AILMENT
        | ModFlags::DOT;
    ailment_ctx.keyword_flags |= redux_mods::KeywordFlags::AILMENT;
    if base.game == Game::Poe2 {
        ailment_ctx.set_condition(conds.crit_cond, true);
    }
    let mut ignite_ctx = ailment_ctx.clone();
    ignite_ctx.keyword_flags |= redux_mods::KeywordFlags::IGNITE;
    let mut bleed_ctx = ailment_ctx.clone();
    bleed_ctx.keyword_flags |= redux_mods::KeywordFlags::BLEED;
    let mut poison_ctx = ailment_ctx.clone();
    poison_ctx.keyword_flags |= redux_mods::KeywordFlags::POISON;
    let calc_ailment_mag = |actx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
        (1.0 + store.sum(ModType::Inc, s.ailment_magnitude, actx, sink) / 100.0).max(0.0)
            * store.more(s.ailment_magnitude, actx, sink)
    };
    let debuff_expiry = match base.game {
        Game::Poe1 => 1.0,
        Game::Poe2 => store.more(s.enemy_buff_expire, &ctx, sink).max(0.25),
    };
    let calc_ailment_dur = |actx: &redux_mods::EvalContext, names: &[redux_mods::StatId], sink: &mut B| -> f64 {
        let inc: f64 = names.iter().map(|&n| store.sum(ModType::Inc, n, actx, sink)).sum();
        let more: f64 = names.iter().map(|&n| store.more(n, actx, sink)).product();
        (1.0 + inc / 100.0).max(0.0) * more / debuff_expiry
    };
    let always_ignite = store.flag(s.always_ignite, &ctx);
    let all_can_ignite = store.flag(s.all_damage_can_ignite, &ctx);
    let fire_dot_enemy_res = if store.flag(s.ramako_fire_dot_res, &ctx) {
        -20.0
    } else {
        capped_resist(base.enemy.fire_resist, resist_or_override(s.enemy_fire_resist, &ailment_ctx, summed_enemy_fire_res, sink))
    };
    let totem_count = if skill.flags.contains(ModFlags::TOTEM) {
        match base.game {
            Game::Poe1 => {
                let configured = base.combat.override_totems_summoned.or_else(|| store.override_val(s.totems_summoned, &ctx, sink));
                configured.unwrap_or_else(|| {
                    let ballistas = store.sum(ModType::Base, s.active_ballista_limit, &ctx, sink);
                    1.0 + store.sum(ModType::Base, s.active_totem_limit, &ctx, sink) + ballistas
                })
            }
            Game::Poe2 => ctx.stat_value(s.totems_summoned),
        }
    } else {
        1.0
    };
    let lists_cooldown = skill.is_triggered
        || skill.lists_cooldown
        || use_interval > 0.0
        || (B::RECORDS && store.sum(ModType::Base, s.cooldown_recovery, &ctx, sink) != 0.0);
    let poe1_ailments = match &poe1_sources {
        Some((sources, spreads)) if !skill.no_hit_damage => {
            let weapon_flags = ctx.flags
                & !(ModFlags::HIT
                    | ModFlags::MELEE
                    | ModFlags::MELEE_HIT
                    | ModFlags::ATTACK
                    | ModFlags::SPELL
                    | ModFlags::CAST
                    | ModFlags::PROJECTILE
                    | ModFlags::AREA);
            let mut hit = ctx.clone();
            hit.flags = weapon_flags | ModFlags::DOT | ModFlags::AILMENT;
            if ctx.flags.contains(ModFlags::MELEE) {
                hit.flags |= ModFlags::MELEE_HIT;
            }
            hit.keyword_flags &= !redux_mods::KeywordFlags::HIT;
            hit.keyword_flags |= redux_mods::KeywordFlags::AILMENT;
            let taken_inc = store.sum(ModType::Inc, s.enemy_damage_taken, &hit, sink)
                + store.sum(ModType::Inc, s.enemy_dot_taken, &hit, sink)
                + consecrated_inc
                + if store.flag(s.chill_all_taken, &ctx) { chill_taken } else { 0.0 }
                + shock_taken
                + malediction_inc;
            let taken_more = store.more(s.enemy_damage_taken, &hit, sink)
                * store.more(s.enemy_dot_taken, &hit, sink)
                * open_weakness_more;
            let expiry = store.more(s.enemy_buff_expire, &ctx, sink);
            let ruthless = store.sum(ModType::Base, s.ruthless_ailment_more, &ctx, sink).max(0.0);
            Poe1Ailments {
                store: &store,
                s,
                ctx: &ctx,
                crit_ctx: &crit_ctx,
                dot_ctx: hit,
                crit_cond: conds.crit_cond,
                crit_dot_multi: r.crit_ailment_dot_multi,
                nightblade_crit_multi,
                non_poisoned_only: conds.non_poisoned_only,
                poison_stacks_configured: conds.poison_stacks_configured,
                sources,
                spreads,
                keep: conversion.keep,
                extra_inc: adr_dmg_inc + minion_dmg_inc + companion_dmg_inc + brand_dmg_inc + ailment_exert_inc + transfig_mind_inc,
                character_more: frenzy_more * affliction_more,
                skill_more: freezing_pulse_more * skill_rule_more * ghorr_more * exert_more / exert_attack_more * repeat_avg_more,
                extra_more: pulse_more,
                extra_ele_inc: nebulis_ele_inc,
                extra_ele_more: eo_ele_more,
                effects: [1.0 + ruthless / 100.0 * ruthless_share, fist_of_war_more, rallying_more],
                has_cooldown: lists_cooldown,
                taken_inc,
                taken_more,
                crit_chance: crit_chance / 100.0,
                hit_chance,
                hit_rate: match skill.combined_speed {
                    _ if skill.used_on_death => 0.0,
                    Some(shared) => hit_rate_for_dps * shared / speed.max(1e-9),
                    None if hit_rate_for_dps <= 0.0 && use_interval > 0.0 => 1.0 / use_interval,
                    None => hit_rate_for_dps,
                },
                dps_mult: own_dps_mult / skill.mirage_count * dps_mod * brand_attached_mult,
                copies: skill.mirage_count,
                totems: totem_count,
                ignite_pace: if skill.own_interval > 0.0 {
                    (1.0 / (skill.own_interval * speed)).min(1.0)
                } else if use_interval > 0.0 && hit_rate_for_dps > speed && !throws_traps && !throws_mines && !skill.fixed_cast_time {
                    speed / hit_rate_for_dps
                } else {
                    1.0
                },
                duration_mult: 1.0 / expiry.max(0.25),
            }
            .evaluate(
                &Poe1AilmentRules {
                    fire_resist: fire_dot_enemy_res,
                    chaos_resist: eff_enemy_chaos_res,
                    wither_inc: wither_hit_inc,
                    all_can_ignite,
                    always_ignite,
                    is_attack: skill.is_attack,
                    poison_is_skill_effect: skill.poison_is_skill_effect,
                    bleed_is_skill_effect: skill.bleed_is_skill_effect,
                    base_poison_duration: skill.base_poison_duration,
                    base_bleed_duration: skill.base_bleed_duration,
                    enemy_moving: ctx.condition(conds.enemy_moving),
                    single_poison: skill.single_poison && skill.trigger_rate.is_none(),
                },
                sink,
            )
        }
        _ => Poe1AilmentDps::default(),
    };
    let inflicts = |ailment: FakeHitAilment| !skill.no_hit_damage || skill.fake_hit_ailment == Some(ailment);
    let flat_ailment_chance = |ailment, chance, cannot, sink: &mut B| {
        if !inflicts(ailment) || store.flag(cannot, &ctx) {
            return (0.0, 0.0);
        }
        let mut crit_ctx = ctx.clone();
        let mut chance_when = |crit: bool| {
            crit_ctx.set_condition(conds.crit_cond, crit);
            let total = store.override_val(chance, &crit_ctx, sink).unwrap_or_else(|| {
                let base = store.sum(ModType::Base, chance, &crit_ctx, sink);
                let inc = store.sum(ModType::Inc, chance, &crit_ctx, sink);
                base * (1.0 + inc / 100.0) * store.more(chance, &crit_ctx, sink)
            });
            total.clamp(0.0, 100.0) / 100.0
        };
        (chance_when(false), chance_when(true))
    };
    let bleed_chance = flat_ailment_chance(FakeHitAilment::Bleed, s.bleed_chance, s.cannot_bleed, sink);
    let poison_chance = flat_ailment_chance(FakeHitAilment::Poison, s.poison_chance, s.cannot_poison, sink);
    let hits_per_second = hit_chance * hit_rate_for_dps * skill_dps_mult * dps_mod * aftershock_mult * repeat_dps_mult;
    let hands_per_use = if base.game == Game::Poe2 && skill.hits_with_both_weapons && base.skill.off_hand.is_some() { 2.0 } else { 1.0 };
    let ailment_hits_per_second =
        hits_per_second * hands_per_use * skill.combined_speed.filter(|_| !skill.no_use_time).map_or(1.0, |shared| shared / speed.max(1e-9));
    let single_cast = hit_chance * skill_dps_mult * dps_mod * hands_per_use;
    let paced_by_cooldown = base.game == Game::Poe2 && hits_per_second <= 0.0 && use_interval > 0.0 && !skill.is_attack;
    let shared_rate = skill.combined_speed.filter(|_| !skill.no_use_time).map_or(1.0, |shared| shared / speed.max(1e-9));
    let stacking = AilmentStacking {
        hit_chance,
        hit_rate: hit_rate_for_dps / return_mult * shared_rate,
        has_cooldown: lists_cooldown,
        never_from_crit: never_crit || store.flag(s.ailments_never_from_crit, &ctx),
        dps_multiplier: skill_dps_mult * dps_mod * aftershock_mult * repeat_dps_mult * return_mult * hands_per_use,
        totems: totem_count,
        crit_chance: crit_chance / 100.0,
        crit_multiplier,
        applications_per_second: if paced_by_cooldown { single_cast / use_interval } else { ailment_hits_per_second } * totem_count,
        single_cast: (base.game == Game::Poe2 && hits_per_second <= 0.0 && !paced_by_cooldown).then_some(single_cast),
    };
    let ailment_rate = |own: redux_mods::StatId, taken: redux_mods::StatId, sink: &mut B| -> f64 {
        let inc = store.sum(ModType::Inc, own, &ctx, sink) + store.sum(ModType::Inc, taken, &ctx, sink);
        ((1.0 + inc / 100.0) * store.more(own, &ctx, sink)).max(0.1)
    };
    let hits_pre_mit = [phys_hit_pre_mit, light_hit_pre_mit, cold_hit_pre_mit, fire_hit_pre_mit, chaos_hit_pre_mit];
    let ailment_sources: [f64; 5] = std::array::from_fn(|i| hits_pre_mit[i] / luck[i]);
    let hits_pre_mit: [f64; 5] = std::array::from_fn(|i| ailment_sources[i] * ailment_luck[i]);
    let ailment_spreads: [f64; 5] = std::array::from_fn(|i| ailment_sources[i] * spread_shares[i]);
    let all_elemental_ailments = store.flag(s.all_damage_elemental_ailments, &ctx);
    let contributing = |hits: [f64; 5], own: usize, can: [redux_mods::StatId; 5], cannot: [redux_mods::StatId; 5]| {
        let counts = |kind: usize| {
            if kind == own || all_elemental_ailments {
                !store.flag(cannot[kind], &ctx)
            } else {
                store.flag(can[kind], &ctx)
            }
        };
        (0..5).filter(|&kind| counts(kind)).map(|kind| hits[kind]).sum::<f64>()
    };
    let can_ignite =
        [s.phys_can_ignite, s.lightning_can_ignite, s.cold_can_ignite, s.all_damage_can_ignite, s.chaos_can_ignite];
    let ignite_sum = |amounts: [f64; 5]| {
        if all_can_ignite {
            amounts.iter().sum::<f64>()
        } else {
            contributing(amounts, 3, can_ignite, s.type_cannot_ignite)
        }
    };
    let ignite_source = ignite_sum(ailment_sources);
    let ignite_spread = ignite_sum(ailment_spreads);
    let extra_sources = |amounts: [f64; 5], every: redux_mods::StatId, can: [Option<redux_mods::StatId>; 5]| {
        let every = store.flag(every, &ctx);
        (0..5)
            .filter(|&kind| can[kind].is_none_or(|flag| every || store.flag(flag, &ctx)))
            .map(|kind| amounts[kind])
            .sum::<f64>()
    };
    let poison_sum = |amounts: [f64; 5]| {
        let can = [None, Some(s.lightning_can_poison), Some(s.cold_can_poison), Some(s.fire_can_poison), None];
        extra_sources(amounts, s.can_poison, can)
    };
    let bleed_sum = |amounts: [f64; 5]| {
        let [lightning, cold, fire, chaos] =
            [s.lightning_can_bleed, s.cold_can_bleed, s.fire_can_bleed, s.chaos_can_bleed].map(Some);
        extra_sources(amounts, s.can_bleed, [None, lightning, cold, fire, chaos])
    };
    let ignite_stacks_max = if store.flag(s.ignite_can_stack, &ctx) {
        store
            .override_val(s.ignite_stacks, &ctx, sink)
            .unwrap_or(1.0 + store.sum(ModType::Base, s.ignite_stacks, &ctx, sink))
            .max(1.0)
    } else {
        1.0
    };
    let mut poison_stacks_max = 1.0;
    let ignite_poe2 = if base.game == Game::Poe2 && inflicts(FakeHitAilment::Ignite) && !store.flag(s.cannot_ignite, &ctx) {
        let source = if skill.ignite_from_mana > 0.0 { (mana * skill.ignite_from_mana / 100.0).ceil() } else { ignite_source };
        let flat = store.sum(ModType::Base, s.ignite_chance, &ctx, sink);
        let scale = (1.0 + store.sum(ModType::Inc, s.ignite_chance, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.ignite_chance, &ctx, sink);
        let threshold = r.ailment_threshold(base.enemy.level)
            * (1.0 + store.sum(ModType::Inc, s.enemy_ailment_threshold, &ctx, sink) / 100.0)
            * store.more(s.enemy_ailment_threshold, &ctx, sink);
        let flammability = |hit: f64| (hit / threshold * 20.0 + flat) * scale / 100.0;
        let faster = ailment_rate(s.ignite_faster, s.enemy_self_ignite_faster, sink);
        let on_hit = flammability(source);
        let on_crit = flammability(source * crit_multiplier);
        let average = on_hit * (1.0 - stacking.crit_chance) + on_crit * stacking.crit_chance;
        let others = average * (ailment_hits_per_second * 8.0 - 1.0).max(0.0);
        let forced = if always_ignite { 1.0 } else { 0.0 };
        let input = AilmentInput {
            average: source,
            spread: ignite_spread,
            chance_on_hit: (on_hit + others).clamp(forced, 1.0),
            chance_on_crit: (on_crit + others).clamp(forced, 1.0),
            duration: 5.0 * calc_ailment_dur(
                &ignite_ctx,
                &[s.ailment_duration, s.ignite_duration, s.ele_ailment_duration],
                sink,
            ) / faster,
            max_stacks: ignite_stacks_max,
            active: Some(base.combat.ignites_on_enemy).filter(|&stacks| stacks > 0.0),
        };
        let (resisted_as, resist, taken_as) = if store.flag(s.ignite_to_chaos, &ctx) {
            (CHAOS, eff_enemy_chaos_res, s.enemy_chaos_taken)
        } else {
            (FIRE, fire_dot_enemy_res, s.enemy_fire_taken)
        };
        let magnitude = calc_ailment_mag(&ignite_ctx, sink);
        let taken = (1.0 - resist / 100.0) * enemy_taken_over_time(taken_as, wither_dot_inc - hit_only_taken, sink);
        let dps = stacking.dps(&input) * 0.20 * faster * magnitude * taken;
        if B::RECORDS && deals[FIRE] > 0.0 {
            let scaling = AilmentScaling {
                base_duration: 5.0,
                expiry: debuff_expiry,
                rate: faster,
                percent_per_second: 0.20,
                magnitude,
                resisted_as,
                resist,
                taken_increased: over_time_increased(taken_as, wither_dot_inc - hit_only_taken, sink),
                taken,
                dps,
            };
            sink.ailment_steps(DamagingAilment::Ignite, stacking.steps(&input, &scaling));
        }
        dps
    } else {
        0.0
    };
    let needs_uptime = base.heavy_stun_uptime.as_ref().is_some_and(|uptime| uptime.chosen.is_none());
    let heavy_stun = if base.game == Game::Poe1
        || skill.no_hit_damage
        || store.flag(s.cannot_heavy_stun, &ctx)
        || !needs_uptime && !store.flag(s.boost_on_heavy_stun, &ctx)
    {
        HeavyStun::default()
    } else {
        let phys_more = 1.5 * store.more(s.physical_stun_buildup, &ctx, sink);
        let melee_more = if ctx.flags.contains(ModFlags::MELEE) { 1.5 } else { 1.0 };
        let source = (phys_hit * phys_more + light_hit + fire_hit + chaos_hit) * scaled_damage_mult * crit_effect;
        let threshold = (r.poise_threshold(base.enemy.level)
            * base.enemy.poise_threshold_more
            * store.more(s.enemy_poise_threshold, &ctx, sink)
            * (1.0 + store.sum(ModType::Inc, s.enemy_stun_threshold, &ctx, sink) / 100.0)
            * store.more(s.enemy_stun_threshold, &ctx, sink))
        .floor();
        let inc = store.sum(ModType::Inc, s.stun_buildup, &ctx, sink)
            + store.sum(ModType::Inc, s.immobilisation_buildup, &ctx, sink);
        let more = store.more(s.stun_buildup, &ctx, sink) * store.more(s.immobilisation_buildup, &ctx, sink);
        let buildup = source / threshold * HEAVY_STUN_DAMAGE_SCALE * (1.0 + inc / 100.0) * more * melee_more;
        let primed = store.flag(s.crushing_blows, &ctx).then_some(if base.enemy.is_boss { 0.7 } else { 0.6 });
        let double = store.sum(ModType::Base, s.double_enemy_stun_duration, &ctx, sink).min(100.0);
        let duration = HEAVY_STUN_SECONDS
            * (1.0 + store.sum(ModType::Inc, s.enemy_stun_duration, &ctx, sink) / 100.0)
            * store.more(s.enemy_stun_duration, &ctx, sink)
            * (1.0 + double / 100.0);
        HeavyStun { buildup, primed, hits_per_second: hits_per_second * hands_per_use, duration }
    };
    let hit_source = if base.game == Game::Poe2 {
        let crit = crit_chance / 100.0;
        let hits_post_mit = [phys_hit, light_hit, cold_hit, fire_hit, chaos_hit];
        let combined = hits_pre_mit.iter().sum::<f64>() * scaled_damage_mult;
        let threshold_mods = (1.0 + store.sum(ModType::Inc, s.enemy_ailment_threshold, &ctx, sink) / 100.0)
            * store.more(s.enemy_ailment_threshold, &ctx, sink);
        let ailment_threshold = r.ailment_threshold(base.enemy.level) * threshold_mods;
        let scaled = |stat, sink: &mut B| {
            (1.0 + store.sum(ModType::Inc, stat, &ctx, sink) / 100.0).max(0.0) * store.more(stat, &ctx, sink)
        };
        let weighted = |on_hit: f64, on_crit: f64| on_hit.min(1.0) * (1.0 - crit) + on_crit.min(1.0) * crit;
        let shock_chance = if store.flag(s.cannot_shock, &ctx) {
            0.0
        } else {
            let flat = store.sum(ModType::Base, s.shock_chance, &ctx, sink);
            let scale = scaled(s.shock_chance, sink) / 100.0;
            let from = |hit: f64| (hit / ailment_threshold * 25.0 + flat) * scale;
            let [hit, crit] = [own_hits, crit_hits]
                .map(|hits| contributing(hits, 1, s.can_shock, s.type_cannot_shock) * scaled_damage_mult);
            let (on_hit, on_crit) = (from(hit), from(crit * crit_multiplier));
            if B::RECORDS {
                let on_crit = if crit_chance > 0.0 { on_crit } else { from(0.0) };
                sink.hit_outputs([("StepShockOnHit", on_hit.min(1.0) * 100.0), ("StepShockOnCrit", on_crit.min(1.0) * 100.0)]);
            }
            weighted(on_hit, on_crit)
        };
        let (ignite_chance, ignite_damage) = {
            let source = ignite_source * scaled_damage_mult;
            let flat = store.sum(ModType::Base, s.ignite_chance, &ctx, sink);
            let scale = scaled(s.ignite_chance, sink) / 100.0;
            let from = |hit: f64| (hit / ailment_threshold * 20.0 + flat) * scale;
            let (on_hit, on_crit) = (from(source), from(source * crit_multiplier));
            let average = on_hit * (1.0 - crit) + on_crit * crit;
            let others = average * (ailment_hits_per_second * 8.0 - 1.0).max(0.0);
            let forced = if store.flag(s.always_ignite, &ctx) { 1.0 } else { 0.0 };
            let (on_hit, on_crit) = ((on_hit + others).clamp(forced, 1.0), (on_crit + others).clamp(forced, 1.0));
            let chance = weighted(on_hit, on_crit);
            let average = source * (on_hit * (1.0 - crit) + on_crit * crit * crit_multiplier) / chance.max(1e-9);
            let duration = 5.0
                * calc_ailment_dur(&ignite_ctx, &[s.ailment_duration, s.ignite_duration, s.ele_ailment_duration], sink);
            if store.flag(s.cannot_ignite, &ctx) {
                (0.0, 0.0)
            } else {
                (chance, average * 0.20 * duration * calc_ailment_mag(&ignite_ctx, sink))
            }
        };
        let freeze_buildup = if store.flag(s.cannot_freeze, &ctx) {
            0.0
        } else {
            contributing(hits_post_mit, 2, s.can_freeze, s.type_cannot_freeze) * scaled_damage_mult * crit_effect
                / (r.poise_threshold(base.enemy.level) * base.enemy.poise_threshold_more * store.more(s.enemy_poise_threshold, &ctx, sink) * threshold_mods).floor()
                * 210.0
                * (1.0
                    + (store.sum(ModType::Inc, s.freeze_buildup, &ctx, sink)
                        + store.sum(ModType::Inc, s.immobilisation_buildup, &ctx, sink))
                        / 100.0)
                    .max(0.0)
                * store.more(s.freeze_buildup, &ctx, sink)
                * store.more(s.immobilisation_buildup, &ctx, sink)
                * (1.0
                    + (store.sum(ModType::Inc, s.enemy_freeze_buildup, &ctx, sink)
                        + store.sum(ModType::Inc, s.enemy_immobilisation_buildup, &ctx, sink))
                        / 100.0)
                * store.more(s.enemy_freeze_buildup, &ctx, sink)
                * store.more(s.enemy_immobilisation_buildup, &ctx, sink)
        };
        let freeze_duration_mult = 1.0
            + [s.freeze_duration, s.ailment_duration, s.ele_ailment_duration]
                .iter()
                .map(|&stat| store.sum(ModType::Inc, stat, &ctx, sink))
                .sum::<f64>()
                / 100.0;
        HitSource {
            uses_per_second: hits_per_second / hit_chance.max(1e-9),
            hit_speed: hit_rate_for_dps,
            unleashed: None,
            combined_damage: if skill.no_hit_damage { 0.0 } else { combined * crit_effect },
            crit_damage: combined * crit_multiplier,
            ailment_threshold,
            shock_chance,
            ignite_chance,
            ignite_damage,
            freeze_buildup,
            freeze_duration_mult,
            energy_more: store.more(s.energy_generated_from_skill, &ctx, sink),
            strongest_share: [1.0; 3],
            cull_multiplier: 1.0,
            own_cull_multiplier: 1.0,
            poison_unmitigated: 0.0,
            single_poison: None,
            every_stack_dps: None,
        }
    } else {
        HitSource { hit_speed: hit_rate_for_dps, unleashed: seals.map(|(mult, _)| mult), ..HitSource::default() }
    };
    let ignite_dps = deals[3] * if base.game == Game::Poe2 { ignite_poe2 } else { poe1_ailments.ignite };
    let bleeds_as = if deals[PHYS] > 0.0 || base.game == Game::Poe1 {
        Some(PHYS)
    } else {
        [(CHAOS, s.chaos_can_bleed), (FIRE, s.fire_can_bleed), (COLD, s.cold_can_bleed), (LIGHT, s.lightning_can_bleed)]
            .into_iter()
            .find(|&(kind, can)| deals[kind] > 0.0 && store.flag(can, &ctx))
            .map(|(kind, _)| kind)
    };
    if bleeds_as == Some(FIRE) {
        bleed_ctx.keyword_flags |= redux_mods::KeywordFlags::FIRE_DOT;
    }
    let bleed_dps = bleeds_as.map_or(0.0, |kind| deals[kind]) * if base.game == Game::Poe1 {
        poe1_ailments.bleed
    } else if bleed_chance.0 + bleed_chance.1 > 0.0 {
        let faster = ailment_rate(s.bleed_faster, s.enemy_self_bleed_faster, sink);
        let base_duration = store.override_val(s.bleed_duration_base, &ctx, sink).unwrap_or(8.0);
        let input = AilmentInput {
            average: bleed_sum(ailment_sources),
            spread: bleed_sum(ailment_spreads),
            chance_on_hit: bleed_chance.0,
            chance_on_crit: bleed_chance.1,
            duration: base_duration
                * calc_ailment_dur(&bleed_ctx, &[s.ailment_duration, s.bleed_duration], sink) / faster,
            max_stacks: 1.0,
            active: Some(base.combat.bleeds_on_enemy).filter(|&stacks| stacks > 0.0),
        };
        let aggravated = skill.aggravates_bleeding
            || ctx.condition(conds.enemy_moving)
            || base.bleed_aggravated.is_some_and(|aggravated| ctx.condition(aggravated));
        let magnitude = calc_ailment_mag(&bleed_ctx, sink) * if aggravated { 2.0 } else { 1.0 };
        let (resisted_as, resist, taken_as) = match bleeds_as {
            _ if store.flag(s.bleed_to_fire, &ctx) => (FIRE, fire_dot_enemy_res, s.enemy_fire_taken),
            Some(FIRE) => (FIRE, fire_dot_enemy_res, s.enemy_fire_taken),
            Some(COLD) => (COLD, eff_enemy_cold_res, s.enemy_cold_taken),
            Some(LIGHT) => (LIGHT, eff_enemy_light_res, s.enemy_lightning_taken),
            Some(CHAOS) => (CHAOS, eff_enemy_chaos_res, s.enemy_chaos_taken),
            _ => (PHYS, 0.0, s.enemy_phys_taken),
        };
        let taken = (1.0 - resist / 100.0) * enemy_taken_over_time(taken_as, wither_dot_inc, sink);
        let dps = stacking.dps(&input) * 0.30 * faster * magnitude * taken;
        if B::RECORDS && bleeds_as.is_some_and(|kind| deals[kind] > 0.0) {
            let scaling = AilmentScaling {
                base_duration,
                expiry: debuff_expiry,
                rate: faster,
                percent_per_second: 0.30,
                magnitude,
                resisted_as,
                resist,
                taken_increased: over_time_increased(taken_as, wither_dot_inc, sink),
                taken,
                dps,
            };
            sink.ailment_steps(DamagingAilment::Bleed, stacking.steps(&input, &scaling));
        }
        dps
    } else {
        0.0
    };
    let poison_unmitigated = deals[4] * if base.game == Game::Poe1 {
        poe1_ailments.poison
    } else if poison_chance.0 + poison_chance.1 > 0.0 {
        let faster = ailment_rate(s.poison_faster, s.enemy_self_poison_faster, sink);
        let duration = skill.base_poison_duration
            * calc_ailment_dur(
                &poison_ctx,
                &[s.ailment_duration, s.poison_duration, s.duration][..if skill.poison_is_skill_effect { 3 } else { 2 }],
                sink,
            )
            / faster;
        poison_stacks_max = match skill.poison_pile {
            PoisonPile::Limited => store.override_val(s.poison_stacks_max, &poison_ctx, sink).unwrap_or_else(|| {
                (1.0 + store.sum(ModType::Base, s.poison_stacks_max, &poison_ctx, sink)).max(1.0)
                    * store.more(s.poison_stacks_max, &poison_ctx, sink)
            }),
            PoisonPile::GasCloud => 1.0,
            PoisonPile::Necrotic => f64::INFINITY,
        };
        let active = match skill.poison_pile {
            PoisonPile::Limited => Some(ctx.stat_value(s.enemy_poison_stacks)).filter(|&stacks| stacks > 0.0),
            PoisonPile::GasCloud => Some(1.0),
            PoisonPile::Necrotic => None,
        };
        let input = AilmentInput {
            average: poison_sum(ailment_sources),
            spread: poison_sum(ailment_spreads),
            chance_on_hit: poison_chance.0,
            chance_on_crit: poison_chance.1,
            duration,
            max_stacks: poison_stacks_max,
            active,
        };
        let magnitude = calc_ailment_mag(&poison_ctx, sink);
        let dps = stacking.dps(&input) * 0.20 * faster * magnitude;
        if B::RECORDS && deals[CHAOS] > 0.0 {
            let taken = (1.0 - eff_enemy_chaos_res / 100.0) * dot_taken_more * enemy_taken(s.enemy_chaos_taken, wither_dot_inc, sink);
            let scaling = AilmentScaling {
                base_duration: skill.base_poison_duration,
                expiry: debuff_expiry,
                rate: faster,
                percent_per_second: 0.20,
                magnitude,
                resisted_as: CHAOS,
                resist: eff_enemy_chaos_res,
                taken_increased: over_time_increased(s.enemy_chaos_taken, wither_dot_inc, sink),
                taken,
                dps: dps * taken,
            };
            sink.ailment_steps(DamagingAilment::Poison, stacking.steps(&input, &scaling));
        }
        dps
    } else {
        0.0
    };
    let poison_dps = if base.game == Game::Poe1 {
        poison_unmitigated
    } else {
        poison_unmitigated
            * (1.0 - eff_enemy_chaos_res / 100.0)
            * dot_taken_more
            * enemy_taken(s.enemy_chaos_taken, wither_dot_inc, sink)
    };

    let mut dot_ctx = ctx.clone();
    dot_ctx.flags = (dot_ctx.flags & !(ModFlags::HIT | ModFlags::SPELL | ModFlags::ATTACK | ModFlags::CAST | ModFlags::AREA | ModFlags::PROJECTILE))
        | ModFlags::DOT;
    if skill.spell_damage_applies_to_dot {
        dot_ctx.flags |= ModFlags::SPELL;
    }
    if skill.dot_is_area {
        dot_ctx.flags |= ModFlags::AREA;
    }
    if skill.dot_is_projectile {
        dot_ctx.flags |= ModFlags::PROJECTILE;
    }
    dot_ctx.keyword_flags &= !redux_mods::KeywordFlags::HIT;
    let total_base_fire_dot = if skill.rf_life_mult > 0.0 || skill.rf_es_mult > 0.0 || skill.rf_mana_mult > 0.0 {
        life * skill.rf_life_mult + energy_shield * skill.rf_es_mult + mana * skill.rf_mana_mult
    } else {
        skill.base_fire_dot
    };
    let dot_types = [
        SkillDot {
            base: skill.base_phys_dot + life * skill.phys_dot_life_share,
            keyword: redux_mods::KeywordFlags::PHYSICAL_DOT,
            damage: s.phys_damage,
            multiplier: s.phys_dot_multiplier,
            elemental: false,
            resist: 0.0,
            taken: s.enemy_phys_taken,
            taken_inc: 0.0,
            dps_mult: 1.0,
        },
        SkillDot {
            base: total_base_fire_dot,
            keyword: redux_mods::KeywordFlags::FIRE_DOT,
            damage: s.fire_damage,
            multiplier: s.fire_dot_multiplier,
            elemental: true,
            resist: fire_dot_enemy_res,
            taken: s.enemy_fire_taken,
            taken_inc: 0.0,
            dps_mult: 1.0,
        },
        SkillDot {
            base: skill.base_cold_dot,
            keyword: redux_mods::KeywordFlags::COLD_DOT,
            damage: s.cold_damage,
            multiplier: s.cold_dot_multiplier,
            elemental: true,
            resist: eff_enemy_cold_res,
            taken: s.enemy_cold_taken,
            taken_inc: chill_cold_inc,
            dps_mult: 1.0,
        },
        SkillDot {
            base: skill.base_lightning_dot,
            keyword: redux_mods::KeywordFlags::LIGHTNING_DOT,
            damage: s.lightning_damage,
            multiplier: s.lightning_dot_multiplier,
            elemental: true,
            resist: eff_enemy_light_res,
            taken: s.enemy_lightning_taken,
            taken_inc: 0.0,
            dps_mult: 1.0,
        },
        SkillDot {
            base: skill.base_chaos_dot,
            keyword: redux_mods::KeywordFlags::CHAOS_DOT,
            damage: s.chaos_damage,
            multiplier: s.chaos_dot_multiplier,
            elemental: false,
            resist: eff_enemy_chaos_res,
            taken: s.enemy_chaos_taken,
            taken_inc: if base.game == Game::Poe1 { wither_hit_inc } else { 0.0 },
            dps_mult: if base.game == Game::Poe1 { 1.0 } else { skill_dps_mult },
        },
        SkillDot {
            base: if skill.no_hit_damage { 0.0 } else { store.largest_base(s.skill_decay, &ctx) },
            keyword: redux_mods::KeywordFlags::CHAOS_DOT,
            damage: s.chaos_damage,
            multiplier: s.chaos_dot_multiplier,
            elemental: false,
            resist: eff_enemy_chaos_res,
            taken: s.enemy_chaos_taken,
            taken_inc: if base.game == Game::Poe1 { wither_hit_inc } else { 0.0 },
            dps_mult: if base.game == Game::Poe1 { skill_more } else { 1.0 },
        },
    ];
    let disabled = skill.unusable || store.flag(s.disable_skill, &ctx) && !store.flag(s.enable_skill, &ctx);
    let deals_dot = !disabled && !store.flag(s.deal_no_dot, &ctx) && !store.flag(s.deal_no_damage, &ctx);
    let skill_duration =
        (skill.base_duration * skill_duration_mod * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
    let dot_stages = match skill.dot_rule {
        DotRule::Sustained { max } => (speed * skill_duration).floor().min(max).max(1.0),
        _ => 1.0,
    };
    let dot_rage_more = if dot_ctx.flags.contains(rage_flag) { 1.0 + rage_effect_stacks / 100.0 } else { 1.0 };
    let dot_arcane_surge_more =
        if base.game == Game::Poe1 && skill.spell_damage_applies_to_dot { arcane_surge_more } else { 1.0 };
    dot_ctx.set_stat_value(s.duration, skill_duration);
    let dot_inc = adr_dmg_inc
        + minion_dmg_inc
        + companion_dmg_inc
        + brand_dmg_inc
        + transfig_mind_inc
        + if dot_ctx.flags.contains(ModFlags::SPELL) { transfig_soul_inc + evasion_to_spell_inc } else { 0.0 };
    let dot_more = |ctx: &EvalContext, sink: &mut B| {
        store.more_with(s.damage, ctx, dot_pact_more, frenzy_more * dot_arcane_surge_more * dot_rage_more, sink)
            * store.skill_more_with(s.damage, ctx, dot_stages)
    };
    if B::RECORDS {
        dot_ctx.keyword_flags &= !ALL_DOT_KEYWORDS;
        let from_strength = if base.game == Game::Poe1 && skill.spell_damage_applies_to_dot { iron_will_inc } else { 0.0 };
        let increased = store.sum(ModType::Inc, s.damage, &dot_ctx, sink) + dot_inc + from_strength;
        let more = dot_more(&dot_ctx, sink);
        sink.outputs([("StepDotIncreased", increased), ("StepDotMore", more)]);
    }
    let mut skill_dot_dps = 0.0;
    let mut decay_dps = 0.0;
    for (kind, dot) in dot_types.iter().enumerate().filter(|(_, d)| deals_dot && d.base > 0.0) {
        let element = [s.phys_damage, s.lightning_damage, s.cold_damage, s.fire_damage, s.chaos_damage].iter().position(|&d| d == dot.damage);
        if element.is_some_and(|i| deals[i] == 0.0) {
            continue;
        }
        dot_ctx.keyword_flags = (dot_ctx.keyword_flags & !ALL_DOT_KEYWORDS) | dot.keyword;
        let is_decay = kind + 1 == dot_types.len();
        if is_decay {
            dot_ctx.flags = ModFlags::DOT;
        }
        let mut inc = store.sum(ModType::Inc, s.damage, &dot_ctx, sink)
            + store.sum(ModType::Inc, dot.damage, &dot_ctx, sink)
            + dot_inc;
        let mut more = dot_more(&dot_ctx, sink) * store.more(dot.damage, &dot_ctx, sink);
        if dot.elemental {
            inc += store.sum(ModType::Inc, s.elemental_damage, &dot_ctx, sink) + nebulis_ele_inc;
            more *= store.more(s.elemental_damage, &dot_ctx, sink);
        }
        if dot.keyword == redux_mods::KeywordFlags::FIRE_DOT {
            inc += store.sum(ModType::Inc, s.burning_damage, &dot_ctx, sink);
            more *= store.more(s.burning_damage, &dot_ctx, sink);
        }
        let multiplier = store.override_val(s.dot_multiplier, &dot_ctx, sink).unwrap_or_else(|| {
            store.sum(ModType::Base, s.dot_multiplier, &dot_ctx, sink)
                + store.sum(ModType::Base, dot.multiplier, &dot_ctx, sink)
        });
        let aura = if skill.dot_scales_with_aura {
            (1.0 + store.sum(ModType::Inc, s.aura_effect, &dot_ctx, sink) / 100.0).max(0.0)
                * store.more(s.aura_effect, &dot_ctx, sink)
        } else {
            1.0
        };
        if base.game == Game::Poe1 && skill.spell_damage_applies_to_dot {
            inc += iron_will_inc;
        }
        let taken_inc =
            dot.taken_inc + wither_dot_inc - hit_only_taken + store.sum(ModType::Inc, s.enemy_dot_taken, &dot_ctx, sink);
        let dps = dot.base
            * (1.0 + inc / 100.0).max(0.0)
            * more
            * (1.0 + multiplier / 100.0)
            * aura
            * (1.0 - dot.resist / 100.0)
            * enemy_taken_over_time(dot.taken, taken_inc, sink)
            * store.more(s.enemy_dot_taken, &dot_ctx, sink)
            * dot.dps_mult;
        skill_dot_dps += dps;
        if B::RECORDS {
            if let Some(name) = element.filter(|_| !is_decay).map(|i| ["StepDotPhysical", "StepDotLightning", "StepDotCold", "StepDotFire", "StepDotChaos"][i]) {
                sink.outputs([(name, dps)]);
            }
        }
        if is_decay {
            if B::RECORDS {
                sink.outputs([("StepDecayIncreased", inc), ("StepDecayMore", more * dot.dps_mult)]);
            }
            decay_dps = dps;
        }
    }

    if base.game == Game::Poe1 {
        skill_dot_dps *= match skill.dot_rule {
            DotRule::RisingBrand { period, max_stages, per_stage, end_duration } if period > 0.0 && skill_duration > 0.0 => {
                let slowed = 1.0 / store.more(s.enemy_buff_expire, &ctx, sink).max(0.25);
                let freq_inc = speed_inc + store.sum(ModType::Inc, s.brand_activation_freq, &ctx, sink);
                let step = period / (1.0 + freq_inc / 100.0).max(0.05) / store.more(s.brand_activation_freq, &ctx, sink).max(0.05);
                let attached = skill.base_duration * skill_duration_mod * slowed;
                let stages = (attached / step).floor().min(max_stages);
                let at_max = (attached - stages * step).max(0.0);
                let average = (stages * (stages - 1.0) / 2.0 * step + stages * at_max) / attached;
                let lingers = (end_duration * skill_duration_mod * slowed * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
                whole_percent(brand_attached_mult * (1.0 + average * per_stage) + (lingers / attached).min(1.0) * (1.0 + stages * per_stage))
            }
            _ => brand_attached_mult,
        };
    }
    let mut skill_ground = [0.0, 0.0];
    let mut mirage_dot_dps = 0.0;
    match skill.dot_rule {
        DotRule::Single | DotRule::Sustained { .. } | DotRule::RisingBrand { .. } | DotRule::CorruptingBlood => {}
        DotRule::PerUse => {
            if B::RECORDS {
                sink.outputs([("StepDotUses", speed * skill_duration * own_dps_mult)]);
            }
            skill_dot_dps *= speed * skill_duration * own_dps_mult;
            mirage_dot_dps = (skill_dot_dps * summoned_copies).min(DOT_DPS_CAP);
        }
        DotRule::BurningGround => skill_ground[0] = std::mem::replace(&mut skill_dot_dps, decay_dps) - decay_dps,
        DotRule::CausticGround => skill_ground[1] = std::mem::replace(&mut skill_dot_dps, decay_dps) - decay_dps,
    }
    skill_dot_dps = skill_dot_dps.min(DOT_DPS_CAP);
    let mirage_skill_dot_dps = mirage_dot_dps;
    let burning_ground_dps = (deals[3] * poe1_ailments.burning_ground).max(skill_ground[0]);
    let caustic_ground_dps = (deals[4] * poe1_ailments.caustic_ground).max(skill_ground[1]);
    let [ignite_dps, bleed_dps, poison_dps, burning_ground_dps, caustic_ground_dps] =
        [ignite_dps, bleed_dps, poison_dps, burning_ground_dps, caustic_ground_dps].map(|dps| if deals_dot { dps } else { 0.0 });
    if base.game == Game::Poe1 {
        mirage_dot_dps += poison_dps * summoned_copies;
    }
    let ground_dps = burning_ground_dps + caustic_ground_dps;
    let total_dot_dps = (ignite_dps + bleed_dps + poison_dps + ground_dps + skill_dot_dps).min(DOT_DPS_CAP);
    let culling_strike = if base.game == Game::Poe1 {
        0.0
    } else if base.enemy.is_boss {
        5.0
    } else if ctx.condition(conds.enemy_rare_or_unique) {
        10.0
    } else {
        35.0
    };
    let cull_threshold = |percent, flag| {
        let strike = if store.flag(flag, &ctx) { culling_strike } else { 0.0 };
        Some(store.highest(percent, &ctx)).filter(|best| *best > 0.0).unwrap_or(strike)
    };
    let regular_cull = cull_threshold(s.cull_percent, s.can_cull);
    let critical_cull = cull_threshold(s.critical_cull_percent, s.crit_can_cull);
    let critical_cull = critical_cull * (1.0 - (1.0 - crit_chance / 100.0).clamp(0.0, 1.0).powf(ailment_hits_per_second / (1.0 + summoned_copies)));
    let cull_pct = if skill.fake_hit_ailment.is_some() || base.game == Game::Poe2 && skill.is_minion {
        0.0
    } else {
        let inc = store.sum(ModType::Inc, s.cull_percent, &ctx, sink);
        (regular_cull.max(critical_cull) * (1.0 + inc / 100.0)).clamp(0.0, 99.0)
    };
    if B::RECORDS {
        sink.outputs([("StepCull", cull_pct)]);
    }
    let life_reserved = store.sum(ModType::Base, s.enemy_life_reserved, &unscoped, sink).clamp(0.0, 99.0);
    let cull_mult = 1.0 / (1.0 - cull_pct / 100.0) / (1.0 - life_reserved / 100.0);
    let eff_hit_dps = if skill.no_hit_damage { 0.0 } else { hit_dps };
    let eff_avg_hit = if skill.no_hit_damage { 0.0 } else { average_hit };
    let raw_combined = if skill.show_average {
        (eff_avg_hit + copied_damage + eff_hit_dps * summoned_copies / (1.0 + summoned_copies)) * cull_mult
    } else {
        (eff_hit_dps + total_dot_dps + mirage_dot_dps) * cull_mult
    };
    let deals_nothing = skill.is_minion || disabled;
    let (combined_dps, out_hit_dps, out_dot_dps, out_avg_hit) = if deals_nothing {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (raw_combined, eff_hit_dps - if skill.no_hit_damage { 0.0 } else { impale_share }, total_dot_dps, eff_avg_hit)
    };
    let mirage_share = summoned_copies / (1.0 + summoned_copies);
    let out_impale_dps = if skill.no_hit_damage { 0.0 } else { impale_share };
    let resists_like_yours = [
        (s.enemy_fire_resist_equals_yours, fire_resist),
        (s.enemy_cold_resist_equals_yours, cold_resist),
        (s.enemy_lightning_resist_equals_yours, lightning_resist),
    ]
    .map(|(flag, own)| store.flag(flag, &ctx).then_some(own));
    let withered = (wither_hit_inc, wither_fire_hit_inc, wither_dot_inc);
    let enemy = crate::minion::SharedEnemy {
        resists: resists_like_yours,
        withered,
        scorch,
        shock: if base.game == Game::Poe1 { shock_taken } else { 0.0 },
        sap,
        chill: (base.game == Game::Poe2).then_some(chill_taken),
        granted_resists: {
            let share = store.sum(ModType::Base, s.resists_to_minions, &ctx, sink) / 100.0;
            [fire_resist, cold_resist, lightning_resist, chaos_resist].map(|resist| (resist * share).floor())
        },
    };
    let minion = base.minion.as_ref().filter(|_| !is_off_hand).map(|minion| match sink.minion_sink() {
        Some(own) => minion.calculate(base, &ctx, &enemy, overlay, own),
        None => minion.calculate(base, &ctx, &enemy, overlay, &mut NoopBreakdown),
    });
    let minion_combined_dps = minion.as_ref().map_or(0.0, |out| out.combined_dps);

    if B::RECORDS {
        let percent_of = |part: f64, whole: f64| if whole > 0.0 { part / whole * 100.0 } else { 0.0 };
        sink.outputs([
            ("PowerCharges", power_charges),
            ("PowerChargesMin", p_min),
            ("PowerChargesMax", p_max),
            ("RemovablePowerCharges", if base.combat.use_power_charges && !store.flag(s.power_to_absorption, &ctx) { ctx.stat_value(s.mult_removable_power) } else { 0.0 }),
            ("FrenzyCharges", frenzy_charges),
            ("AfflictionCharges", affliction_charges),
            ("BrutalCharges", brutal_charges),
            ("FrenzyChargesMin", f_min),
            ("FrenzyChargesMax", f_max),
            ("RemovableFrenzyCharges", if converts_to_affliction || !base.combat.use_frenzy_charges { 0.0 } else { (frenzy_charges - f_min).max(0.0) }),
            ("EnduranceCharges", endurance_charges),
            ("EnduranceChargesMin", e_min),
            ("EnduranceChargesMax", e_max),
            ("RemovableEnduranceCharges", if converts_to_brutal || !base.combat.use_endurance_charges { 0.0 } else { (endurance_charges - e_min).max(0.0) }),
            ("Rage", rage_stacks),
            ("RageEffect", rage_effect_stacks),
            ("MaximumRage", if gains_rage { max_rage } else { 0.0 }),
            ("LifeBeforeChaosInoculation", life_before_ci),
            ("LifeReserved", (life - life_unreserved).min(life)),
            ("LifeReservedPercent", percent_of(life - life_unreserved, life).min(100.0)),
            ("LifeUnreservedPercent", percent_of(life_unreserved, life)),
            ("LifeRecoverable", life_recoverable),
            ("ManaReserved", mana_reserved),
            ("ManaReservedPercent", percent_of(mana_reserved, mana)),
            ("ManaUnreservedPercent", percent_of(mana - mana_reservations, mana)),
            ("StepFireResistMax", fire_cap),
            ("StepColdResistMax", cold_cap),
            ("StepLightningResistMax", light_cap),
            ("FireResistOverCap", fire_resist_overcap),
            ("ColdResistOverCap", cold_resist_overcap),
            ("LightningResistOverCap", lightning_resist_overcap),
            ("ChaosResistOverCap", chaos_resist_overcap),
            ("BlockChance", base_block),
            ("BlockChanceMax", block_cap),
            ("BlockChanceOverCap", block_overcap),
            ("EffectiveBlockChance", block_chance),
            ("SpellBlockChance", base_spell_block),
            ("SpellBlockChanceMax", spell_block_cap),
            ("SpellBlockChanceOverCap", spell_block_overcap),
            ("EffectiveSpellBlockChance", spell_block_chance),
            ("DamageTakenOnBlock", 100.0 - block_mit_pct),
            ("AttackDodgeChance", atk_dodge * 100.0),
            ("SpellDodgeChance", spl_dodge * 100.0),
            ("SpellSuppressionChance", spell_suppression),
            ("SpellSuppressionChanceOverCap", (full_spell_suppression - 100.0).max(0.0)),
            ("EffectiveSpellSuppressionChance", eff_spell_suppression),
            ("DeflectionRating", deflection),
            ("DeflectChance", deflect_chance),
            ("DeflectEffect", deflect_effect),
            ("EvadeChance", settled(evade_frac * 100.0)),
            ("PhysicalDamageReduction", pools.configured_reduction(survival::PHYSICAL) * 100.0),
            ("LightningDamageReduction", pools.configured_reduction(survival::LIGHTNING) * 100.0),
            ("ColdDamageReduction", pools.configured_reduction(survival::COLD) * 100.0),
            ("FireDamageReduction", pools.configured_reduction(survival::FIRE) * 100.0),
            ("ChaosDamageReduction", pools.configured_reduction(survival::CHAOS) * 100.0),
            ("PhysicalTakenHit", configured[survival::PHYSICAL]),
            ("LightningTakenHit", configured[survival::LIGHTNING]),
            ("ColdTakenHit", configured[survival::COLD]),
            ("FireTakenHit", configured[survival::FIRE]),
            ("ChaosTakenHit", configured[survival::CHAOS]),
            ("totalTakenHit", configured.iter().sum()),
            ("PhysicalEnemyDamage", pools.types[survival::PHYSICAL].enemy_damage * enemy_mults[survival::PHYSICAL]),
            ("LightningEnemyDamage", pools.types[survival::LIGHTNING].enemy_damage * enemy_mults[survival::LIGHTNING]),
            ("ColdEnemyDamage", pools.types[survival::COLD].enemy_damage * enemy_mults[survival::COLD]),
            ("FireEnemyDamage", pools.types[survival::FIRE].enemy_damage * enemy_mults[survival::FIRE]),
            ("ChaosEnemyDamage", pools.types[survival::CHAOS].enemy_damage * enemy_mults[survival::CHAOS]),
            ("totalEnemyDamage", (0..5).map(|i| pools.types[i].enemy_damage * enemy_mults[i]).sum()),
            ("EnergyShieldRecoveryCap", recoverable_es),
            ("PhysicalEnergyShieldBypass", bypasses[survival::PHYSICAL] * 100.0),
            ("LightningEnergyShieldBypass", bypasses[survival::LIGHTNING] * 100.0),
            ("ColdEnergyShieldBypass", bypasses[survival::COLD] * 100.0),
            ("FireEnergyShieldBypass", bypasses[survival::FIRE] * 100.0),
            ("ChaosEnergyShieldBypass", bypasses[survival::CHAOS] * 100.0),
            ("EnemyCritChance", enemy_crit_chance),
            ("EnemyCritEffect", enemy_crit_effect),
            ("NumberOfMitigatedDamagingHits", num_mitigated_hits),
            ("ConfiguredNotHitChance", worst_rolls(hit_mix.blend(missed), worst_of)),
            ("TotalNumberOfHits", total_num_hits),
            ("TotalEHP", if hit_mix.over_time { 0.0 } else { total_num_hits * total_enemy_dmg_in }),
            ("sharedGuardAbsorb", guard_limit),
            ("sharedAegis", shared_aegis),
            ("ActionSpeedMod", action_speed_mult),
            ("MovementSpeedMod", movement_speed_mod),
            (
                "EnemyAilmentThreshold",
                r.ailment_threshold(base.enemy.level)
                    * (1.0 + store.sum(ModType::Inc, s.enemy_ailment_threshold, &ctx, &mut NoopBreakdown) / 100.0)
                    * store.more(s.enemy_ailment_threshold, &ctx, &mut NoopBreakdown),
            ),
        ]);
        if !hit_mix.over_time {
            let incoming = pools.configured_raw();
            let mut each_type = |names: [&'static str; 5], values: [f64; 5]| sink.outputs(std::array::from_fn::<_, 5, _>(|i| (names[i], values[i])));
            each_type(StepNames::ENEMY_IN, enemy_damage_in);
            each_type(StepNames::ENEMY_MULT, enemy_mults);
            each_type(StepNames::UNLUCKY, unlucky_mults);
            each_type(StepNames::PENETRATION, penetration);
            each_type(StepNames::RESIST_MULT, [resist_mults[0], resist_mults[1], resist_mults[2], resist_mults[3], resist_mult(chaos_resist, 0.0)]);
            each_type(StepNames::REDUCTION, reductions);
            each_type(StepNames::OVERWHELM, std::array::from_fn(|i| pools.types[i].overwhelm));
            each_type(StepNames::ARMOUR_SHARE, armour_shares);
            each_type(StepNames::ARMOUR_USED, std::array::from_fn(|i| pools.types[i].armour));
            each_type(StepNames::ARMOUR, std::array::from_fn(|i| pools.configured_armour_reduction(i)));
            each_type(StepNames::OTHER_ARMOUR, std::array::from_fn(|i| other_armour[i] - (defended_armour * armour_shares[i]).max(0.0)));
            each_type(StepNames::FLAT, flats);
            each_type(StepNames::TAKEN, taken_mults.map(|taken| taken / (full_suppress_hit_mult * sure_deflect_mult)));
            for (names, shares) in StepNames::TAKEN_AS.into_iter().zip(taken_as) {
                each_type(names, shares);
            }
            each_type(StepNames::TAKEN_HIT, configured);
            let taken_share = |i: usize| if incoming[i] > 0.0 { configured[i] / incoming[i] } else { 0.0 };
            sink.outputs([
                ("PhysicalTakenDamage", incoming[survival::PHYSICAL]),
                ("LightningTakenDamage", incoming[survival::LIGHTNING]),
                ("ColdTakenDamage", incoming[survival::COLD]),
                ("FireTakenDamage", incoming[survival::FIRE]),
                ("ChaosTakenDamage", incoming[survival::CHAOS]),
                ("totalTakenDamage", incoming.iter().sum()),
                ("totalEnemyDamageIn", total_enemy_dmg_in),
                ("enemySkillTime", enemy_skill_time),
                ("StepEnemyAccuracy", enemy_accuracy),
                ("StepBlockBase", base_shield_blk + block_from_mana),
                ("StepEvade", avg_evade_raw / if base.game == Game::Poe1 { hit_mix.attacks() } else { 1.0 - hit_mix.untyped }.max(1e-9)),
                ("StepMeleeEvasion", evasion_against[0]),
                ("StepProjectileEvasion", evasion_against[1]),
                ("StepMeleeEvade", evade_against[0]),
                ("StepProjectileEvade", evade_against[1]),
                ("StepSpellEvade", evade_against[2]),
                ("StepSpellProjectileEvade", evade_against[3]),
                ("StepAvoidProjectiles", avoid_projectile),
                ("StepAvoidAll", avoid_all),
                ("StepBlocked", avg_block_frac),
                ("StepBlockStops", block_mit_pct / 100.0),
                ("StepSuppression", suppression_effect),
                ("StepDeflection", deflect_effect_mult),
                ("StepAvoided", avoided.iter().sum::<f64>() / 5.0),
                ("StepSureSuppression", full_suppress_hit_mult),
                ("StepSureDeflection", sure_deflect_mult),
                ("PhysicalTakenHitMult", taken_share(survival::PHYSICAL)),
                ("LightningTakenHitMult", taken_share(survival::LIGHTNING)),
                ("ColdTakenHitMult", taken_share(survival::COLD)),
                ("FireTakenHitMult", taken_share(survival::FIRE)),
                ("ChaosTakenHitMult", taken_share(survival::CHAOS)),
                ("EHPSurvivalTime", total_num_hits * enemy_skill_time),
                ("NumberOfDamagingHits", pools.damaging_hits_to_die(&configured)),
                (
                    "ConfiguredDamageChance",
                    100.0 * (block_effect * suppression_effect * deflect_effect_mult * (1.0 - avoided.iter().sum::<f64>() / 5.0 / 100.0)),
                ),
            ]);
        }
        sink.hit_outputs([
            ("Accuracy", (accuracy_total + 1e-9).floor()),
            ("AccuracyHitChance", accuracy_hit_chance * 100.0),
            ("PreEffectiveCritChance", crit_before_accuracy),
            ("CritChance", crit_chance),
            ("CritMultiplier", if never_crit { 0.0 } else { crit_multiplier }),
            ("CritEffect", 1.0 - crit_chance / 100.0 + crit_chance / 100.0 * crit_multiplier),
            ("Speed", if skill.no_use_time { 0.0 } else { speed }),
        ]);
        if let Some([base, added, increased, more]) = crit_parts.filter(|_| accuracy_check * raw_crit_chance == crit_chance) {
            sink.hit_outputs([
                ("StepCritBase", base),
                ("StepCritAdded", added),
                ("StepCritIncreased", increased),
                ("StepCritMore", more),
            ]);
        }
        sink.hit_outputs([
            ("StepAccuracyBase", acc_base + store.sum(ModType::Base, s.accuracy, &ctx, &mut NoopBreakdown)),
            ("StepAccuracyIncreased", 1.0 + store.sum(ModType::Inc, s.accuracy, &ctx, &mut NoopBreakdown) / 100.0),
            ("StepAccuracyMore", store.more(s.accuracy, &ctx, &mut NoopBreakdown)),
            ("StepAccuracyVersusEnemy", {
                let near = accuracy_versus_enemy(&store, &s, acc_base, &ctx, &mut NoopBreakdown);
                if base.game == Game::Poe2 && !store.flag(s.no_accuracy_distance_penalty, &ctx) {
                    (near * accuracy_at_range(&store, &s, &ctx, enemy_distance, &mut NoopBreakdown)).floor()
                } else {
                    near
                }
            }),
            ("StepEnemyEvasion", enemy_evasion.max(0.0)),
            ("StepEnemyDistance", enemy_distance / 10.0),
        ]);
        let repeats = if skill.never_repeats { 0.0 } else { store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0) };
        sink.outputs([("StepRepeats", 1.0 + repeats), ("StepAttackTime", sequential_time)]);
        if let Some((base, _, _)) = use_timing.filter(|_| !skill.fixed_attack_speed) {
            sink.hit_outputs([("StepSpeedBase", base), ("StepSpeedIncreased", 1.0 + speed_inc / 100.0), ("StepSpeedMore", speed_more)]);
        }
        let before = [phys_hit_pre_mit, light_hit_pre_mit, cold_hit_pre_mit, fire_hit_pre_mit, chaos_hit_pre_mit];
        let mut taken: [f64; 5] = std::array::from_fn(|i| if before[i] > 0.0 { own_hits[i] / before[i] } else { 0.0 });
        if armour_mult > 0.0 {
            taken[0] *= normal_hit_armour_mult / armour_mult;
        }
        for (i, effect) in [(1, light_effect), (2, cold_effect), (3, fire_effect)] {
            if before[i] > 0.0 {
                taken[i] = effect;
            }
        }
        let [least, most] = [0, 1]
            .map(|end| std::array::from_fn::<f64, 5, _>(|i| rolls[i][end] * deals[i] * scaled_damage_mult * pulse_more * taken[i]));
        let deals_type: [bool; 5] = std::array::from_fn(|i| deals[i] > 0.0 && (!avatar_of_fire || i == FIRE));
        let average = |i: usize, luck: &[f64; 5]| if deals_type[i] { (least[i] + most[i]) * 0.5 * luck[i] } else { 0.0 };
        let normal_hits: [f64; 5] = std::array::from_fn(|i| average(i, &normal_luck));
        let mut leech = LeechSteps {
            crit_chance: crit_chance / 100.0,
            hits_per_second: ailment_hits_per_second / (1.0 + summoned_copies) / skill.mirage_count * brand_attached_mult,
            shows_average: skill.show_average,
            ..LeechSteps::default()
        };
        if !skill.no_hit_damage {
            let of_crits = |i: usize| {
                let armour = if i == PHYS && normal_hit_armour_mult > 0.0 { crit_armour_mult / normal_hit_armour_mult } else { 1.0 };
                let split = if deals_type[i] { crit_hits[i] * scaled_damage_mult * pulse_more } else { 0.0 };
                if splits_crits { split } else { average(i, &crit_luck) * armour }
            };
            let crits: [f64; 5] = std::array::from_fn(|i| of_crits(i) * crit_multiplier);
            let ends = [&least, &most].map(|end| {
                let scaled = |i: usize| end[i] * crits[i] / crit_luck[i] / ((least[i] + most[i]) * 0.5).max(1e-9);
                (0..5).map(scaled).sum::<f64>()
            });
            let of_type = |end: &[f64; 5], i: usize| if deals_type[i] { end[i] } else { 0.0 };
            let on_crit = |end: &[f64; 5], i: usize| of_type(end, i) * crits[i] / crit_luck[i] / ((least[i] + most[i]) * 0.5).max(1e-9);
            leech.average = [normal_hits, crits];
            [leech.least, leech.most] =
                [&least, &most].map(|end| [std::array::from_fn(|i| of_type(end, i)), std::array::from_fn(|i| on_crit(end, i))]);
            if base.game == Game::Poe2 && skill.off_hand.is_none() && base.heavy_stun_uptime.is_none() {
                let from_crits = !never_crit && !store.flag(s.ailments_never_from_crit, &ctx);
                let dealt = |end: &[f64; 5], i: usize| if deals_type[i] { end[i] } else { 0.0 };
                let per_hit = |counted: [f64; 5], poise: f64, scale: f64, crit_more: f64| {
                    let sum = |amount: &dyn Fn(usize) -> f64| (0..5).map(|i| amount(i) * counted[i]).sum::<f64>() * scale / poise;
                    let hit = [sum(&|i| dealt(&least, i)), sum(&|i| dealt(&most, i)), sum(&|i| normal_hits[i])];
                    let crit = [sum(&|i| dealt(&least, i) * crit_multiplier), sum(&|i| dealt(&most, i) * crit_multiplier), sum(&|i| crits[i])].map(|crit| crit * crit_more);
                    let share = if from_crits { crit_chance / 100.0 } else { 0.0 };
                    let average = hit[2] * (1.0 - share) + crit[2] * share;
                    BuildupSteps { poise, hit, crit: if from_crits { crit } else { [0.0; 3] }, average }
                };
                let bare = r.poise_threshold(base.enemy.level) * base.enemy.poise_threshold_more * store.more(s.enemy_poise_threshold, &ctx, &mut NoopBreakdown);
                let mut crit_ctx = ctx.clone();
                crit_ctx.set_condition(conds.crit_cond, true);
                let read_with = |stats: &[StatId], ctx: &EvalContext| {
                    let increased: f64 = stats.iter().map(|&stat| store.sum(ModType::Inc, stat, ctx, &mut NoopBreakdown)).sum();
                    (1.0 + increased / 100.0) * stats.iter().map(|&stat| store.more(stat, ctx, &mut NoopBreakdown)).product::<f64>()
                };
                let read = |stats: &[StatId]| read_with(stats, &ctx);
                let crit_more = |stats: &[StatId]| read_with(stats, &crit_ctx) / read(stats).max(1e-9);
                if !store.flag(s.cannot_freeze, &ctx) {
                    let counted = std::array::from_fn(|i| {
                        contributing(std::array::from_fn(|kind| f64::from(kind == i)), 2, s.can_freeze, s.type_cannot_freeze)
                    });
                    let own = [s.freeze_buildup, s.immobilisation_buildup];
                    let scale = 210.0
                        * read(&own)
                        * read(&[s.enemy_freeze_buildup, s.enemy_immobilisation_buildup]);
                    let steps = per_hit(counted, (bare * read(&[s.enemy_ailment_threshold])).floor(), scale, crit_more(&own));
                    sink.outputs([("FreezeBuildupAvg", steps.average)]);
                    sink.buildup_steps(Buildup::Freeze, steps);
                }
                if !store.flag(s.cannot_heavy_stun, &ctx) {
                    let own = [s.stun_buildup, s.immobilisation_buildup];
                    let physical = 1.5 * store.more(s.physical_stun_buildup, &ctx, &mut NoopBreakdown);
                    let melee = if ctx.flags.contains(ModFlags::MELEE) { 1.5 } else { 1.0 };
                    let scale = HEAVY_STUN_DAMAGE_SCALE
                        * 100.0
                        * melee
                        * read(&own)
                        * read(&[s.enemy_immobilisation_buildup]);
                    let steps = per_hit([physical, 1.0, 0.0, 1.0, 1.0], (bare * read(&[s.enemy_stun_threshold])).floor(), scale, crit_more(&own));
                    sink.outputs([("HeavyStunBuildupAvg", steps.average)]);
                    sink.buildup_steps(Buildup::HeavyStun, steps);
                    let crushes = store.flag(s.crushing_blows, &ctx);
                    if steps.average > 0.0 && hits_per_second > 0.0 && (base.enemy.is_boss || !crushes) {
                        let to_fill = (100.0 / steps.average).ceil();
                        let to_prime = (70.0 / steps.average).ceil();
                        let hits = if crushes { to_fill.min(to_prime + 1.0) } else { to_fill };
                        if crushes {
                            sink.outputs([("StepStunHitsToPrime", to_prime)]);
                        }
                        let increased = 1.0 + store.sum(ModType::Inc, s.enemy_stun_duration, &ctx, &mut NoopBreakdown) / 100.0;
                        let more = store.more(s.enemy_stun_duration, &ctx, &mut NoopBreakdown);
                        let doubled = store.sum(ModType::Base, s.double_enemy_stun_duration, &ctx, &mut NoopBreakdown).min(100.0);
                        let doubled = 1.0 + doubled / 100.0;
                        let duration = HEAVY_STUN_SECONDS * increased * more * doubled;
                        let wait = hits / hits_per_second;
                        sink.outputs([
                            ("StepStunSeconds", HEAVY_STUN_SECONDS),
                            ("StepStunHitsToFill", to_fill),
                            ("StepStunDurationIncreased", increased),
                            ("StepStunDurationMore", more),
                            ("StepStunDurationDoubled", doubled),
                            ("StepStunHitsPerSecond", hits_per_second),
                            ("HitsToHeavyStun", hits),
                            ("HeavyStunDuration", duration),
                            ("TimeToHeavyStun", wait),
                            ("HeavyStunUptime", duration / (duration + wait) * 100.0),
                        ]);
                    }
                }
            }
            sink.hit_outputs([
                ("StepHitAverage", normal_hits.iter().sum()),
                ("StepCritAverage", crits.iter().sum()),
                ("StepCritMin", ends[0]),
                ("StepCritMax", ends[1]),
            ]);
        }
        let is_ally = ModFlags::TOTEM | if base.game == Game::Poe1 { ModFlags::TRAP | ModFlags::MINE } else { ModFlags::empty() };
        let hitter = if skill.fake_hit_ailment.is_some() {
            Hitter::Fake
        } else if skill.flags.intersects(is_ally) {
            Hitter::Ally
        } else {
            Hitter::Player
        };
        let reader = Reader { store: &store, stats: &s, ctx: &ctx, is_crit: conds.crit_cond, game: base.game, life_from_physical: 30.0 * vampiric_uptime };
        sink.leech_steps(reader.read(hitter, leech));
        let weapon_part = [
            [skill.base_phys_min, skill.base_phys_max],
            [skill.base_lightning_min, skill.base_lightning_max],
            [skill.base_cold_min, skill.base_cold_max],
            [skill.base_fire_min, skill.base_fire_max],
            [skill.base_chaos_min, skill.base_chaos_max],
        ];
        let boost_from = |stat: StatId| store.sum(ModType::Base, stat, &ctx, &mut NoopBreakdown) > 0.0;
        let empowered = skill.is_slam && store.flag(s.ancestral_empowerment, &ctx);
        let is_rated = skill.heavy_stun_boost_rate > 0.0 || boost_from(s.ancestral_boost_rate);
        let other_boosts = skill.is_slam && (boost_from(s.fist_of_war_cooldown) || (empowered && is_rated));
        let base_multiplier = if base.game == Game::Poe1 { skill.weapon_multiplier } else { eff };
        let mut named_pool = [0.0; 5];
        named_pool[CHAOS] = pool_damage[CHAOS] - (life_unreserved * skill.sacrificed_life_as_chaos).floor() * eff;
        named_pool[LIGHT] = (mana * skill.mana_as_base_lightning).ceil();
        let from_charges: [[f64; 2]; 5] = std::array::from_fn(|i| {
            [false, true].map(|is_max| {
                let own = skill.charge_damage.iter().filter(|damage| damage.kind == i && damage.is_max == is_max);
                own.map(|damage| damage.per_charge * ctx.stat_value(damage.charges)).sum()
            })
        });
        let at_least = [min_dmg_more, max_dmg_more];
        let own_more = [[min_phys_more, max_phys_more], [min_light_more, max_light_more], [1.0; 2], [1.0; 2], [1.0; 2]];
        let defences = [
            (PHYS, 0.0, 0.0),
            (LIGHT, hit_light_res, light_pen),
            (COLD, hit_cold_res, cold_pen),
            (FIRE, hit_fire_res, fire_pen),
            (CHAOS, hit_chaos_res, chaos_pen),
        ];
        let own_defences = [
            (LIGHT, eff_enemy_light_res),
            (COLD, eff_enemy_cold_res),
            (FIRE, eff_enemy_fire_res),
            (CHAOS, eff_enemy_chaos_res),
        ];
        let equals_yours = [
            false,
            store.flag(s.enemy_lightning_resist_equals_yours, &ctx),
            store.flag(s.enemy_cold_resist_equals_yours, &ctx),
            store.flag(s.enemy_fire_resist_equals_yours, &ctx),
            false,
        ];
        let taken_stats = [
            (s.enemy_phys_taken, if fba_all_hits { 0.0 } else { fba_inc }),
            (s.enemy_lightning_taken, 0.0),
            (s.enemy_cold_taken, chill_cold_inc),
            (s.enemy_fire_taken, wither_fire_hit_inc),
            (s.enemy_chaos_taken, wither_hit_inc),
        ];
        let scales = [(phys_inc, phys_more), (light_inc, light_more), (cold_inc, cold_more), (fire_inc, fire_more), (chaos_inc, chaos_more)];
        let chances = [
            (1.0, 0.0),
            (if ignore_light && !unpenetrable_ele { 0.0 } else { light_kept }, invert_light),
            (if ignore_cold && !unpenetrable_ele { 0.0 } else { cold_kept }, invert_cold),
            (if ignore_fire && !unpenetrable_ele { 0.0 } else { fire_kept }, invert_fire),
            (chaos_kept, invert_chaos),
        ];
        sink.hit_steps(HitSteps {
            from_weapon: skill.is_attack,
            unscalable: skill.unscalable_phys > 0.0,
            base_multiplier,
            added_multiplier: eff,
            general: (gen_inc, gen_more / after_rounding),
            elemental: (ele_inc, ele_more),
            convert: conversion.convert,
            gain: conversion.gain,
            keep: conversion.keep,
            any_more: at_least,
            double_chance: dd_chance,
            triple_chance: td_chance,
            ruthless: ruthless_hit_more,
            fist_of_war: fist_of_war_more,
            ancestral_boost: ancestral_boost_more,
            ancestral_boost_source: match (
                empowered,
                other_boosts,
            ) {
                (true, true) => "ancestral empowerment combined",
                (true, false) => "ancestral empowerment",
                (false, true) => "fist of war",
                (false, false) => "ancestral boost",
            },
            warcry: rallying_more,
            lucky_hits: store.flag(s.lucky_hits, &ctx),
            lucky_crits: store.flag(s.lucky_crits, &ctx),
            extra_rolls: luck_of_last,
            types: std::array::from_fn(|i| {
                let source = [0, 1].map(|end| match (use_energy_blade, i == LIGHT) {
                    (true, true) => own_energy_blade[end],
                    (true, false) => 0.0,
                    _ => weapon_part[i][end] - skill.weapon_added[i][end] - skill.corpse_damage[i] + named_pool[i] + from_charges[i][end],
                });
                let unlisted = skill.corpse_damage[i] + if i == FIRE { pool_damage[FIRE] } else { 0.0 };
                let whole = [raw[i] - spreads[i], raw[i] + spreads[i]];
                let shared = if base.game == Game::Poe1 { [0, 1].map(|end| at_least[end] * own_more[i][end]) } else { [1.0; 2] };
                let tidy = |amount: f64| (amount * 1e6).round() / 1e6;
                let (resisted_as, resist, penetration) = defences[i];
                let (stat, extra) = taken_stats[i];
                TypeSteps {
                    source: source.map(|amount| tidy(amount / base_multiplier)),
                    added: [0, 1].map(|end| tidy((whole[end] / shared[end] - source[end] - unlisted) / eff)),
                    increased: scales[i].0,
                    more: scales[i].1,
                    own_more: own_more[i],
                    unlisted,
                    dealt: deals_type[i],
                    average: normal_hits[i],
                    enemy: EnemySteps {
                        resisted_as: if i == PHYS || own_defences[i - 1].1 == resist {
                            resisted_as
                        } else {
                            own_defences.iter().find(|own| own.0 != i && own.1 == resist).map_or(i, |own| own.0)
                        },
                        equals_yours: equals_yours[i],
                        resist: if i == PHYS { 100.0 * (1.0 - normal_hit_armour_mult) } else { resist },
                        penetration,
                        least_penetrated: if (LIGHT..=FIRE).contains(&i) { pen_floor } else { 0.0 },
                        cannot_penetrate: unpenetrable_ele && (LIGHT..=FIRE).contains(&i),
                        ignores_positive: ignore_positive_ele && (LIGHT..=FIRE).contains(&i),
                        counted: chances[i].0,
                        inverted: chances[i].1,
                        taken_increased: enemy_taken_inc_all + extra + store.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown),
                        taken_more: enemy_taken_more_all * store.more(stat, &ctx, &mut NoopBreakdown),
                    },
                }
            }),
        });
        // PoB keeps the multipliers of a skill whose other hits deal nothing, which these ratios cannot show.
        if before.iter().any(|&damage| damage > 0.0) {
            sink.hit_outputs([
                ("PhysicalEffMult", taken[0]),
                ("LightningEffMult", taken[1]),
                ("ColdEffMult", taken[2]),
                ("FireEffMult", taken[3]),
                ("ChaosEffMult", taken[4]),
            ]);
        }
        let hits_for = |amount: f64| if skill.no_hit_damage { 0.0 } else { amount };
        let ranges_for = |amount: f64| if skill.no_hit_damage && skill.fake_hit_ailment.is_none() { 0.0 } else { amount };
        sink.hit_outputs([
            ("PhysicalMin", ranges_for(least[0])),
            ("PhysicalMax", ranges_for(most[0])),
            ("LightningMin", ranges_for(least[1])),
            ("LightningMax", ranges_for(most[1])),
            ("ColdMin", ranges_for(least[2])),
            ("ColdMax", ranges_for(most[2])),
            ("FireMin", ranges_for(least[3])),
            ("FireMax", ranges_for(most[3])),
            ("ChaosMin", ranges_for(least[4])),
            ("ChaosMax", ranges_for(most[4])),
            ("TotalMin", ranges_for(least.iter().sum())),
            ("TotalMax", ranges_for(most.iter().sum())),
            ("AverageHit", hits_for(base_hit * crit_effect * pulse_more)),
            ("AverageDamage", hits_for(base_hit * crit_effect * hit_chance * pulse_more)),
        ]);
        let as_percent = |multiplier: f64| (multiplier - 1.0) * 100.0;
        let more_of = |stat: redux_mods::StatId| store.more(stat, &ctx, &mut NoopBreakdown);
        let sum_of = |stat: redux_mods::StatId| store.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown);
        let crit_by_resist = if store.flag(s.crit_by_overcapped_lightning, &ctx) { lightning_resist_overcap } else { 0.0 };
        sink.inherent([
            (s.life, ModType::Base, r.life_base + r.life_per_level * lvl, "Base"),
            (s.life, ModType::Base, str_life_bonus, "Strength"),
            (s.mana, ModType::Base, r.mana_base + r.mana_per_level * lvl, "Base"),
            (s.mana, ModType::Base, int_mana_bonus, "Intelligence"),
            (s.evasion, ModType::Base, r.base_evasion, "Base"),
            (s.evasion, ModType::Inc, dex_evasion_inc, "Dexterity"),
            (s.evasion, ModType::Inc, tailwind_eva_inc, "Tailwind"),
            (s.evasion, ModType::Inc, evasion_by_resists, "Resistances"),
            (s.armour, ModType::Inc, armour_by_resists, "Resistances"),
            (s.energy_shield, ModType::Inc, int_es_inc, "Intelligence"),
            (s.energy_shield, ModType::Inc, es_spell_block_inc + es_resist_inc, SHIELD_FROM_DEFENCES),
            (s.crit_chance, ModType::Inc, power_crit_inc, "Base"),
            (s.crit_chance, ModType::Inc, crit_by_resist, "Overcapped Lightning Resistance"),
            (s.phys_damage_reduction, ModType::Base, end_pdr, "Base"),
            (s.phys_damage_reduction, ModType::Base, adr_pdr, "Adrenaline"),
            (s.ele_damage_reduction, ModType::Base, end_edr, "Base"),
            (s.spirit, ModType::Base, r.spirit_base + gear_spirit, "Base"),
        ]);
        let shouts = ctx.keyword_flags.contains(redux_mods::KeywordFlags::WARCRY);
        let when = |applies: bool, value: f64| if applies { value } else { 0.0 };
        let onslaught_speed = when(has_onslaught && (acts || shouts), (20.0 * onslaught_scale).floor());
        let charge_speed = when(base.game == Game::Poe1 && !shouts, frenzy_charges * 4.0);
        let surge_speed = when(has_arcane_surge && !shouts && (skill.is_spell || ctx.flags.contains(ModFlags::CAST)), arcane_surge_cast_speed);
        sink.scoped_inherent([
            (s.speed, ModType::Inc, onslaught_speed, "Onslaught"),
            (s.speed, ModType::Inc, charge_speed, "Base"),
            (s.speed, ModType::Inc, surge_speed, "Arcane Surge"),
            (s.speed, ModType::Inc, speed_inc - sum_of(s.speed) - onslaught_speed - charge_speed - surge_speed, "Buffs"),
            (s.speed, ModType::More, as_percent(speed_more / more_of(s.speed)), "Dual Wielding"),
            (s.damage, ModType::Inc, gen_inc - sum_of(s.damage), "Buffs"),
            (s.damage, ModType::More, as_percent(character_more), "Buffs"),
            (s.phys_damage, ModType::Inc, melee_str_phys_inc, "Strength"),
            (s.elemental_damage, ModType::Inc, nebulis_ele_inc, "Resistances over 75%"),
            (s.elemental_damage, ModType::More, as_percent(eo_ele_more), "Elemental Overload"),
        ]);
        sink.skill_inherent([
            (s.speed, ModType::More, as_percent(eviscerate_speed_more * repeat_speed_more), "Strikes"),
            (s.damage, ModType::More, as_percent(skill_more * eviscerate_dmg_more), "Skill"),
            (s.damage, ModType::More, as_percent(pulse_more), "Average Pulse Damage"),
            (s.phys_damage, ModType::More, 30.0 * vampiric_uptime, "Uptime Scaled Vampiric Boost"),
        ]);
        sink.context(&ctx);
    }

    CalcOutput {
        buffed_cast_speed,
        str_stat: str_val,
        dex_stat: dex_val,
        int_stat: int_val,
        life,
        mana,
        life_unreserved,
        mana_unreserved: mana - mana_reservations,
        energy_shield,
        spirit,
        ward,
        life_regen: recovery.life,
        mana_regen: recovery.mana,
        es_regen: recovery.energy_shield,
        life_regen_rate: regeneration.life,
        mana_regen_rate: regeneration.mana,
        es_regen_rate: regeneration.energy_shield,
        es_recovery_cap: recoverable_es,
        armour,
        evasion,
        deflection,
        physical_damage_reduction: pools.configured_reduction(survival::PHYSICAL) * 100.0,
        evade_chance: evade_frac * 100.0,
        block_chance: base_block,
        spell_block_chance: base_spell_block,
        blocks_per_second,
        spell_suppression,
        fire_resist,
        cold_resist,
        lightning_resist,
        chaos_resist,
        fire_resist_overcap,
        cold_resist_overcap,
        lightning_resist_overcap,
        chaos_resist_overcap,
        physical_max_hit: phys_max_hit,
        fire_max_hit,
        cold_max_hit,
        lightning_max_hit,
        chaos_max_hit,
        total_ehp,
        movement_speed_mod,
        action_speed_mod: action_speed_mult,
        effective_movement_speed_mod: match base.game {
            Game::Poe1 => movement_speed_mod * action_speed_mult,
            Game::Poe2 => (movement_speed_mod * action_speed_mult * 1000.0).round() / 1000.0,
        },
        accuracy,
        hit_chance: if disabled { 0.0 } else { hit_chance * 100.0 },
        crit_chance: if disabled { 0.0 } else { crit_chance },
        crit_multiplier: if never_crit || disabled { 0.0 } else { crit_multiplier },
        speed: if skill.no_use_time || disabled { 0.0 } else { speed },
        average_hit: out_avg_hit,
        hit_by_type,
        off_hand_hit_by_type: [0.0; 5],
        heavy_stun,
        copied_damage,
        impale_dps: out_impale_dps,
        impales: impales && !skill.no_hit_damage,
        mirage_hit_dps: out_hit_dps * mirage_share,
        mirage_impale_dps: out_impale_dps * mirage_share,
        mana_cost,
        unrounded_mana_cost,
        life_cost,
        hit_dps: out_hit_dps,
        ignite_dps,
        bleed_dps,
        poison_dps,
        poison_chance: poe1_ailments.poison_chance,
        burning_ground_dps,
        caustic_ground_dps,
        total_dot_dps: out_dot_dps,
        mirage_dot_dps: if deals_nothing { 0.0 } else { mirage_dot_dps },
        mirage_skill_dot_dps: if deals_nothing { 0.0 } else { mirage_skill_dot_dps },
        skill_dot_dps: if deals_nothing { 0.0 } else { skill_dot_dps },
        decay_dps: if deals_nothing { 0.0 } else { decay_dps },
        combined_dps,
        minion_combined_dps,
        minion: minion.map(Box::new),
        hit_source: HitSource {
            strongest_share: match base.game {
                Game::Poe1 => [poe1_ailments.bleed_share, poe1_ailments.ignite_share, 1.0],
                Game::Poe2 => [1.0, 1.0 / ignite_stacks_max.max(1.0), 1.0 / poison_stacks_max.max(1.0)],
            },
            every_stack_dps: None,
            poison_unmitigated,
            single_poison: (poison_dps > 0.0).then_some(poe1_ailments.single_poison).filter(|_| base.game == Game::Poe1),
            cull_multiplier: cull_mult,
            own_cull_multiplier: 1.0 / (1.0 - cull_pct / 100.0),
            ..hit_source
        },
    }
}

// Solves D * (1 - min(0.90, flat_pdr + armour / (armour + k * D))) = pool for incoming raw hit D.
struct AilmentInput {
    average: f64,
    spread: f64,
    chance_on_hit: f64,
    chance_on_crit: f64,
    duration: f64,
    max_stacks: f64,
    active: Option<f64>,
}

struct DamageScaling {
    gen: (f64, f64),
    ele: (f64, f64),
    types: [(f64, f64); 5],
}

impl DamageScaling {
    fn apply(&self, buckets: &[f64; 32], extra_tags: usize) -> f64 {
        buckets
            .iter()
            .enumerate()
            .filter(|(_, &v)| v > 0.0)
            .map(|(tags, &v)| {
                let tags = tags | extra_tags;
                let (mut inc, mut more) = self.gen;
                if tags & ELEMENTAL_TAGS != 0 {
                    inc += self.ele.0;
                    more *= self.ele.1;
                }
                for (i, (type_inc, type_more)) in self.types.iter().enumerate() {
                    if tags & (1 << i) != 0 {
                        inc += type_inc;
                        more *= type_more;
                    }
                }
                v * (1.0 + inc / 100.0).max(0.0) * more
            })
            .sum()
    }
}

const ENEMY_PHYS_REDUCTION_CAP: f64 = 0.75;
const AFFLICTION_AILMENT_DAMAGE: f64 = 8.0;
const ENEMY_RESIST_FLOOR: f64 = -200.0;

const ALL_DOT_KEYWORDS: redux_mods::KeywordFlags = redux_mods::KeywordFlags::PHYSICAL_DOT
    .union(redux_mods::KeywordFlags::LIGHTNING_DOT)
    .union(redux_mods::KeywordFlags::COLD_DOT)
    .union(redux_mods::KeywordFlags::FIRE_DOT)
    .union(redux_mods::KeywordFlags::CHAOS_DOT);

struct SkillDot {
    base: f64,
    keyword: redux_mods::KeywordFlags,
    damage: redux_mods::StatId,
    multiplier: redux_mods::StatId,
    elemental: bool,
    resist: f64,
    taken: redux_mods::StatId,
    taken_inc: f64,
    dps_mult: f64,
}
const ELEMENTAL_TAGS: usize = 2 | 4 | 8;
const FIRE_TAG: usize = 8;
const CHAOS_TAG: usize = 16;
const HEAVY_STUN_DAMAGE_SCALE: f64 = 0.58;
const HEAVY_STUN_SECONDS: f64 = 2.0;
pub(crate) const DOT_DPS_CAP: f64 = 35_791_394.0;


struct Poe1AilmentRules {
    fire_resist: f64,
    chaos_resist: f64,
    wither_inc: f64,
    all_can_ignite: bool,
    always_ignite: bool,
    is_attack: bool,
    poison_is_skill_effect: bool,
    bleed_is_skill_effect: bool,
    base_poison_duration: f64,
    base_bleed_duration: f64,
    enemy_moving: bool,
    single_poison: bool,
}

#[derive(Default)]
struct Poe1AilmentDps {
    ignite: f64,
    ignite_share: f64,
    bleed: f64,
    bleed_share: f64,
    poison: f64,
    single_poison: [f64; 2],
    poison_chance: f64,
    burning_ground: f64,
    caustic_ground: f64,
}

struct Poe1Ailments<'a> {
    store: &'a redux_mods::LayeredModStore<'a, 'a>,
    s: redux_mods::WellKnownStats,
    ctx: &'a redux_mods::EvalContext,
    crit_ctx: &'a redux_mods::EvalContext,
    dot_ctx: redux_mods::EvalContext,
    crit_cond: redux_mods::CondId,
    crit_dot_multi: f64,
    nightblade_crit_multi: f64,
    non_poisoned_only: redux_mods::CondId,
    poison_stacks_configured: redux_mods::CondId,
    sources: &'a [[f64; 32]; 5],
    spreads: &'a [[f64; 32]; 5],
    keep: [f64; 5],
    extra_inc: f64,
    character_more: f64,
    skill_more: f64,
    extra_more: f64,
    extra_ele_inc: f64,
    extra_ele_more: f64,
    /// Ruthless blows, Fist of War and warcries.
    effects: [f64; 3],
    has_cooldown: bool,
    taken_inc: f64,
    taken_more: f64,
    crit_chance: f64,
    hit_chance: f64,
    hit_rate: f64,
    copies: f64,
    dps_mult: f64,
    totems: f64,
    ignite_pace: f64,
    duration_mult: f64,
}

struct AilmentKind<'a> {
    keywords: redux_mods::KeywordFlags,
    damage: &'a [redux_mods::StatId],
    dot_multi: redux_mods::StatId,
    durations: &'a [redux_mods::StatId],
    faster: redux_mods::StatId,
    extra_tag: usize,
    from: [bool; 5],
    more: f64,
}

struct AilmentProfile {
    ctx: redux_mods::EvalContext,
    on_hit: f64,
    on_crit: f64,
    ranges: [[f64; 2]; 2],
    dot_multi: [f64; 2],
    spread: f64,
    duration: f64,
    rate: f64,
}

impl Poe1Ailments<'_> {
    fn scaling<B: BreakdownSink>(
        &self,
        ctx: &redux_mods::EvalContext,
        extra: &[redux_mods::StatId],
        sink: &mut B,
    ) -> DamageScaling {
        let s = self.s;
        let gen_more = self.store.more_with(s.damage, ctx, self.skill_more, self.character_more, sink);
        let ele_more = self.store.more_with(s.elemental_damage, ctx, 1.0, self.extra_ele_more, sink);
        let mut pair = |stat: redux_mods::StatId| {
            (self.store.sum(ModType::Inc, stat, ctx, sink), self.store.more(stat, ctx, sink))
        };
        let mut gen = (pair(s.damage).0, gen_more);
        gen.0 += self.extra_inc;
        gen.1 *= self.extra_more;
        for &stat in extra {
            let (inc, more) = pair(stat);
            gen.0 += inc;
            gen.1 *= more;
        }
        let ele = (pair(s.elemental_damage).0 + self.extra_ele_inc, ele_more);
        DamageScaling {
            gen,
            ele,
            types: [s.phys_damage, s.lightning_damage, s.cold_damage, s.fire_damage, s.chaos_damage].map(pair),
        }
    }

    fn profile<B: BreakdownSink>(&self, kind: &AilmentKind, non_poisoned: bool, sink: &mut B) -> AilmentProfile {
        let (s, store) = (self.s, self.store);
        let mut ctx = self.dot_ctx.clone();
        ctx.set_condition(self.non_poisoned_only, non_poisoned);
        ctx.keyword_flags |= kind.keywords;
        let mut crit = ctx.clone();
        crit.set_condition(self.crit_cond, true);
        if B::RECORDS {
            let own = self.scaling(&crit, kind.damage, sink);
            let [damage_type, names] = if kind.keywords.contains(redux_mods::KeywordFlags::IGNITE) {
                [3, 0]
            } else if kind.keywords.contains(redux_mods::KeywordFlags::BLEED) {
                [0, 1]
            } else {
                [4, 2]
            };
            let [name_inc, name_more] = [
                ["StepIgniteIncreased", "StepIgniteMore"],
                ["StepBleedIncreased", "StepBleedMore"],
                ["StepPoisonIncreased", "StepPoisonMore"],
            ][names];
            let ele = if damage_type == 3 { own.ele } else { (0.0, 1.0) };
            let (inc, more) = own.types[damage_type];
            sink.outputs([(name_inc, own.gen.0 + ele.0 + inc), (name_more, own.gen.1 * ele.1 * more * kind.more)]);
        }
        let source_range = |ctx: &redux_mods::EvalContext, sink: &mut B| -> (f64, f64) {
            let scaling = self.scaling(ctx, kind.damage, sink);
            let (mut low, mut high) = (0.0, 0.0);
            for element in (0..5).filter(|&element| kind.from[element] && self.keep[element] > 0.0) {
                let keep = self.keep[element];
                let average = scaling.apply(&self.sources[element], kind.extra_tag) * kind.more;
                let half_range = scaling.apply(&self.spreads[element], kind.extra_tag) * kind.more;
                low += ((average - half_range) / keep).round() * keep;
                high += ((average + half_range) / keep).round() * keep;
            }
            ((low + high) / 2.0, (high - low) / 2.0)
        };
        let dot_multi = |ctx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
            1.0 + (store.sum(ModType::Base, s.dot_multiplier, ctx, sink)
                + store.sum(ModType::Base, kind.dot_multi, ctx, sink))
                / 100.0
        };
        let (hit_source, hit_half_range) = source_range(&ctx, sink);
        let spread = if hit_source > 0.0 { hit_half_range / hit_source } else { 0.0 };
        let hit_multi = dot_multi(&ctx, sink);
        let on_hit = hit_source * hit_multi;
        let crit_multi = if store.flag(s.ailments_never_from_crit, self.ctx) {
            dot_multi(&ctx, sink)
        } else if store.flag(s.dot_multi_is_crit_multi, self.ctx) {
            let own = match store.override_val(s.crit_multiplier, self.ctx, sink) {
                Some(fixed) => fixed - 100.0,
                None => 50.0 + store.sum(ModType::Base, s.crit_multiplier, self.ctx, sink) + self.nightblade_crit_multi,
            };
            1.0 + (own
                + store.sum(ModType::Base, s.enemy_crit_multi_taken, self.ctx, sink))
                / 100.0
        } else {
            self.crit_dot_multi + dot_multi(&crit, sink)
        };
        let (crit_source, crit_half_range) = source_range(&crit, sink);
        let on_crit = crit_source * crit_multi;
        let rate = ((1.0 + store.sum(ModType::Inc, kind.faster, self.ctx, sink) / 100.0)
            * store.more(kind.faster, self.ctx, sink))
        .max(0.1);
        let inc: f64 = kind.durations.iter().map(|&d| store.sum(ModType::Inc, d, &ctx, sink)).sum();
        let more: f64 = kind.durations.iter().map(|&d| store.more(d, &ctx, sink)).product();
        AilmentProfile {
            duration: (1.0 + inc / 100.0).max(0.0) * more / rate * self.duration_mult,
            ctx,
            on_hit,
            on_crit,
            ranges: [
                [hit_source - hit_half_range, hit_source + hit_half_range],
                [crit_source - crit_half_range, crit_source + crit_half_range],
            ],
            dot_multi: [hit_multi, crit_multi],
            spread,
            rate,
        }
    }

    fn taken<B: BreakdownSink>(
        &self,
        ctx: &redux_mods::EvalContext,
        stat: redux_mods::StatId,
        extra_inc: f64,
        sink: &mut B,
    ) -> f64 {
        (1.0 + self.taken_increased(ctx, stat, extra_inc, sink) / 100.0).max(0.0)
            * self.taken_more
            * self.store.more(stat, ctx, sink)
    }

    fn taken_increased<B: BreakdownSink>(
        &self,
        ctx: &redux_mods::EvalContext,
        stat: redux_mods::StatId,
        extra_inc: f64,
        sink: &mut B,
    ) -> f64 {
        self.taken_inc + extra_inc + self.store.sum(ModType::Inc, stat, ctx, sink)
    }

    fn magnitude<B: BreakdownSink>(&self, p: &AilmentProfile, sink: &mut B) -> f64 {
        let stat = self.s.ailment_magnitude;
        self.effects.iter().product::<f64>()
            * p.rate
            * (1.0 + self.store.sum(ModType::Inc, stat, &p.ctx, sink) / 100.0).max(0.0)
            * self.store.more(stat, &p.ctx, sink)
    }

    fn crit_rules(&self, on_hit: f64, on_crit: f64) -> (f64, f64) {
        let only_crit = self.store.flag(self.s.ailments_only_from_crit, self.ctx);
        let on_hit = if only_crit { 0.0 } else { on_hit };
        if self.store.flag(self.s.ailments_never_from_crit, self.ctx) {
            (on_hit, on_hit)
        } else {
            (on_hit, on_crit)
        }
    }

    fn strongest(&self, p: &AilmentProfile, chances: (f64, f64), max_stacks: f64, totems: f64, crit_stacks: f64) -> (f64, f64) {
        let chance = chances.0 * (1.0 - self.crit_chance) + chances.1 * self.crit_chance;
        if chance <= 0.0 {
            return (0.0, 0.0);
        }
        let stacks = self.stacks(p, chance * totems);
        let potential = stacks / max_stacks;
        let roll = if potential > 1.0 {
            (stacks - (max_stacks - 1.0) / 2.0) / (stacks + 1.0)
        } else {
            0.5
        };
        let any_crit = 1.0 - (1.0 - self.crit_chance).max(0.0).powf((stacks / crit_stacks).max(1.0));
        let single = self.weighted(p, chances, any_crit) * (1.0 + p.spread * (2.0 * roll - 1.0));
        (single, stacks.min(max_stacks))
    }

    fn stacks(&self, p: &AilmentProfile, chance: f64) -> f64 {
        let applied = self.hit_chance * chance * self.dps_mult;
        if self.hit_rate > 0.0 { applied * p.duration * self.hit_rate } else { applied }
    }

    fn steps(&self, p: &AilmentProfile, chances: (f64, f64), stacks: [f64; 2], scaling: &AilmentScaling) -> AilmentSteps {
        let [ruthless, fist_of_war, warcry] = self.effects;
        AilmentSteps {
            chance: [chances.0, chances.1],
            crit_chance: self.crit_chance,
            ranges: p.ranges,
            dot_multi: p.dot_multi,
            hit_chance: self.hit_chance,
            dps_multiplier: self.dps_mult,
            hit_rate: self.hit_rate,
            has_cooldown: self.has_cooldown,
            totems: 1.0,
            configured: None,
            applied: 1.0,
            stacks: stacks[0],
            max_stacks: stacks[1],
            base_duration: scaling.base_duration,
            duration_multiplier: p.duration / scaling.base_duration * scaling.expiry * p.rate,
            expiry: scaling.expiry,
            rate: p.rate,
            percent_per_second: scaling.percent_per_second,
            magnitude: scaling.magnitude,
            ruthless,
            fist_of_war,
            warcry,
            resisted_as: scaling.resisted_as,
            resist: scaling.resist,
            taken_increased: scaling.taken_increased,
            taken_more: scaling.taken_more(),
            dps: scaling.dps,
        }
    }

    /// The effect of the ailment without the hit's own part and how fast it runs out.
    fn effect<B: BreakdownSink>(&self, p: &AilmentProfile, sink: &mut B) -> f64 {
        self.magnitude(p, sink) / p.rate / self.effects.iter().product::<f64>()
    }

    fn weighted(&self, p: &AilmentProfile, chances: (f64, f64), crit: f64) -> f64 {
        let from_hit = chances.0 * (1.0 - crit);
        let from_crit = chances.1 * crit;
        if from_hit + from_crit <= 0.0 {
            return 0.0;
        }
        (p.on_hit * from_hit + p.on_crit * from_crit) / (from_hit + from_crit)
    }

    fn evaluate<B: BreakdownSink>(&self, rules: &Poe1AilmentRules, sink: &mut B) -> Poe1AilmentDps {
        use redux_mods::KeywordFlags as Kw;
        let (s, store, ctx, crit_ctx) = (self.s, self.store, self.ctx, self.crit_ctx);
        let chance = |stat, enemy, ctx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
            ((store.sum(ModType::Base, stat, ctx, sink) + store.sum(ModType::Base, enemy, ctx, sink)) / 100.0)
                .clamp(0.0, 1.0)
        };

        let ground_share = |stat, sink: &mut B| store.override_val(stat, ctx, sink).unwrap_or(0.0) / 100.0;

        let (ignite, ignite_share, burning_ground) = if store.flag(s.cannot_ignite, ctx) || store.flag(s.enemy_elemental_ailment_immune, ctx) {
            (0.0, 1.0, 0.0)
        } else {
            let on_hit = if rules.always_ignite {
                1.0
            } else {
                chance(s.ignite_chance, s.enemy_self_ignite_chance, ctx, sink)
            };
            let on_crit = if store.flag(s.crits_dont_always_ignite, ctx) { on_hit } else { 1.0 };
            let all = rules.all_can_ignite;
            let p = self.profile(
                &AilmentKind {
                    keywords: Kw::IGNITE | Kw::FIRE_DOT,
                    damage: &[s.burning_damage, s.ignite_damage],
                    dot_multi: s.fire_dot_multiplier,
                    durations: &[s.ailment_duration, s.ignite_duration, s.ele_ailment_duration],
                    faster: s.ignite_faster,
                    extra_tag: FIRE_TAG,
                    from: [
                        all || store.flag(s.phys_can_ignite, ctx),
                        all || store.flag(s.lightning_can_ignite, ctx),
                        all || store.flag(s.cold_can_ignite, ctx),
                        !store.flag(s.type_cannot_ignite[3], ctx),
                        all || store.flag(s.chaos_can_ignite, ctx),
                    ],
                    more: 1.0,
                },
                false,
                sink,
            );
            let enemy_duration = (1.0 + store.sum(ModType::Inc, s.enemy_self_ignite_duration, ctx, sink) / 100.0).max(0.0)
                * store.more(s.enemy_self_ignite_duration, ctx, sink);
            let slower = (1.0 + store.sum(ModType::Inc, s.ignite_burn_slower, ctx, sink) / 100.0)
                * store.more(s.ignite_burn_slower, ctx, sink);
            let seconds = store.override_val(s.ignite_duration_base, ctx, sink).unwrap_or(4.0);
            let p = AilmentProfile {
                duration: p.duration * seconds * enemy_duration * slower,
                rate: p.rate / slower,
                ..p
            };
            let max_stacks = if store.flag(s.ignite_can_stack, ctx) {
                store
                    .override_val(s.ignite_stacks, ctx, sink)
                    .unwrap_or(1.0 + store.sum(ModType::Base, s.ignite_stacks, ctx, sink))
                    .max(1.0)
            } else {
                1.0
            };
            let chances = self.crit_rules(on_hit, on_crit);
            let (source, active) =
                self.strongest(&p, chances, max_stacks, self.ignite_pace, 1.0);
            let (resisted_as, resist, taken_as, extra_inc) = if store.flag(s.ignite_to_chaos, ctx) {
                (CHAOS, rules.chaos_resist, s.enemy_chaos_taken, rules.wither_inc)
            } else {
                (FIRE, rules.fire_resist, s.enemy_fire_taken, 0.0)
            };
            let taken = (1.0 - resist / 100.0) * self.taken(&p.ctx, taken_as, extra_inc, sink);
            let single = source * 0.90 * self.magnitude(&p, sink) * taken;
            if B::RECORDS {
                let chance = chances.0 * (1.0 - self.crit_chance) + chances.1 * self.crit_chance;
                let scaling = AilmentScaling {
                    base_duration: seconds,
                    expiry: 1.0 / self.duration_mult,
                    rate: p.rate,
                    percent_per_second: 0.90,
                    magnitude: self.effect(&p, sink),
                    resisted_as,
                    resist,
                    taken_increased: self.taken_increased(&p.ctx, taken_as, extra_inc, sink),
                    taken,
                    dps: single * active,
                };
                let stacks = [self.stacks(&p, chance * self.ignite_pace), max_stacks];
                sink.ailment_steps(DamagingAilment::Ignite, self.steps(&p, chances, stacks, &scaling));
            }
            let burning = (1.0 - rules.fire_resist / 100.0) * self.taken(&p.ctx, s.enemy_fire_taken, 0.0, sink);
            let on_ground = source * 0.90 * self.magnitude(&p, sink) * burning;
            (single * active, 1.0 / max_stacks, on_ground * ground_share(s.ignite_as_ground, sink))
        };

        let (bleed, bleed_share) = if !rules.is_attack || store.flag(s.cannot_bleed, ctx) {
            (0.0, 1.0)
        } else {
            let chances = self.crit_rules(
                chance(s.bleed_chance, s.enemy_self_bleed_chance, ctx, sink),
                chance(s.bleed_chance, s.enemy_self_bleed_chance, crit_ctx, sink),
            );
            let durations = [s.ailment_duration, s.bleed_duration, s.duration];
            let p = self.profile(
                &AilmentKind {
                    keywords: Kw::BLEED | Kw::PHYSICAL_DOT,
                    damage: &[s.bleed_damage],
                    dot_multi: s.phys_dot_multiplier,
                    durations: &durations[..if rules.bleed_is_skill_effect { 3 } else { 2 }],
                    faster: s.bleed_faster,
                    extra_tag: 0,
                    from: [true, false, false, false, false],
                    more: if rules.enemy_moving { 3.0 } else { 1.0 },
                },
                false,
                sink,
            );
            let expiry = store.more(s.enemy_bleed_expire_rate, &p.ctx, sink);
            let p = AilmentProfile { duration: p.duration * rules.base_bleed_duration / expiry, ..p };
            let mut other_dots = p.ctx.clone();
            other_dots.keyword_flags -= Kw::BLEED;
            let taken_as_bleed = store.more(s.enemy_damage_taken, &p.ctx, sink) / store.more(s.enemy_damage_taken, &other_dots, sink).max(1e-9);
            let max_stacks = store
                .override_val(s.bleed_stacks_max, ctx, sink)
                .unwrap_or(1.0 + store.sum(ModType::Base, s.bleed_stacks_max, ctx, sink))
                .max(1.0);
            let (source, active) = self.strongest(&p, chances, max_stacks, self.totems, max_stacks);
            let taken = self.taken(&p.ctx, s.enemy_phys_taken, 0.0, sink);
            let dps = source * active * 0.70 * taken_as_bleed * self.magnitude(&p, sink) * taken;
            if B::RECORDS {
                let chance = chances.0 * (1.0 - self.crit_chance) + chances.1 * self.crit_chance;
                let scaling = AilmentScaling {
                    base_duration: rules.base_bleed_duration,
                    expiry: 1.0 / self.duration_mult,
                    rate: p.rate,
                    percent_per_second: 0.70,
                    magnitude: self.effect(&p, sink),
                    resisted_as: PHYS,
                    resist: 0.0,
                    taken_increased: self.taken_increased(&p.ctx, s.enemy_phys_taken, 0.0, sink),
                    taken: taken * taken_as_bleed,
                    dps,
                };
                let stacks = [self.stacks(&p, chance * self.totems), max_stacks];
                let steps = AilmentSteps { totems: self.totems, ..self.steps(&p, chances, stacks, &scaling) };
                sink.ailment_steps(DamagingAilment::Bleed, steps);
            }
            (dps, active / max_stacks)
        };

        let (poison, single_poison, caustic_ground, poison_chance) = if store.flag(s.cannot_poison, ctx) {
            (0.0, [0.0; 2], 0.0, 0.0)
        } else {
            let chaos_chance = if self.sources[4].iter().any(|v| *v > 0.0) {
                store.sum(ModType::Base, s.chaos_poison_chance, ctx, sink) / 100.0
            } else {
                0.0
            };
            let chances = self.crit_rules(
                chance(s.poison_chance, s.enemy_self_poison_chance, ctx, sink),
                chance(s.poison_chance, s.enemy_self_poison_chance, crit_ctx, sink),
            );
            let chances = ((chances.0 + chaos_chance).min(1.0), (chances.1 + chaos_chance).min(1.0));
            let durations = [s.ailment_duration, s.poison_duration, s.duration];
            let kind = AilmentKind {
                keywords: Kw::POISON | Kw::CHAOS_DOT,
                damage: &[s.poison_damage],
                dot_multi: s.chaos_dot_multiplier,
                durations: &durations[..if rules.poison_is_skill_effect { 3 } else { 2 }],
                faster: s.poison_faster,
                extra_tag: CHAOS_TAG,
                from: [
                    true,
                    store.flag(s.lightning_can_poison, ctx),
                    store.flag(s.cold_can_poison, ctx),
                    store.flag(s.fire_can_poison, ctx),
                    true,
                ],
                more: 1.0,
            };
            let mut non_poisoned = ctx.condition(self.non_poisoned_only) || store.flag(s.non_poisoned_flag, ctx);
            let mut stack_ctx = ctx.clone();
            stack_ctx.set_condition(self.non_poisoned_only, non_poisoned);
            let applied = if store.flag(s.cannot_multiple_poison, ctx) {
                1.0
            } else {
                1.0 + (store.sum(ModType::Base, s.additional_poison_chance, &stack_ctx, sink) / 100.0).clamp(0.0, 1.0)
                    + store.sum(ModType::Base, s.additional_poison_stacks, &stack_ctx, sink)
            };
            let chance = chances.0 * (1.0 - self.crit_chance) + chances.1 * self.crit_chance;
            let mut stacks = self.hit_chance * chance * applied * self.dps_mult * self.copies;
            if self.hit_rate > 0.0 {
                let duration = self.profile(&kind, non_poisoned, sink).duration * rules.base_poison_duration;
                stacks *= duration * self.hit_rate;
                if let Some(limit) = store.override_val(s.poison_stack_limit, ctx, sink).filter(|l| *l > 0.0) {
                    if stacks > limit {
                        stacks = stacks.min((limit / applied).ceil() * applied);
                    }
                }
            }
            if stacks < applied && !ctx.condition(self.poison_stacks_configured) {
                non_poisoned = true;
            }
            if non_poisoned {
                stacks = stacks.min(applied);
            }
            let p = self.profile(&kind, non_poisoned, sink);
            let taken = (1.0 - rules.chaos_resist / 100.0) * self.taken(&p.ctx, s.enemy_chaos_taken, rules.wither_inc, sink);
            let single = self.weighted(&p, chances, self.crit_chance) * 0.30 * self.magnitude(&p, sink) * taken;
            if B::RECORDS {
                let scaling = AilmentScaling {
                    base_duration: rules.base_poison_duration,
                    expiry: 1.0 / self.duration_mult,
                    rate: p.rate,
                    percent_per_second: 0.30,
                    magnitude: self.effect(&p, sink),
                    resisted_as: CHAOS,
                    resist: rules.chaos_resist,
                    taken_increased: self.taken_increased(&p.ctx, s.enemy_chaos_taken, rules.wither_inc, sink),
                    taken,
                    dps: single,
                };
                let timed = AilmentProfile { duration: p.duration * rules.base_poison_duration, ..p };
                let steps = self.steps(&timed, chances, [stacks, f64::INFINITY], &scaling);
                let steps = AilmentSteps { applied, dps_multiplier: self.dps_mult * self.copies, ..steps };
                sink.ailment_steps(DamagingAilment::Poison, steps);
            }
            let shown_stacks = if rules.single_poison { 1.0 } else { stacks };
            let capped = single.min(DOT_DPS_CAP);
            let whole = capped * p.duration * rules.base_poison_duration;
            (capped * shown_stacks, [capped, whole], single * ground_share(s.poison_as_ground, sink), chance)
        };

        Poe1AilmentDps {
            ignite: ignite.min(DOT_DPS_CAP),
            ignite_share,
            bleed: bleed.min(DOT_DPS_CAP),
            bleed_share,
            poison: poison.min(DOT_DPS_CAP),
            single_poison,
            poison_chance,
            burning_ground: burning_ground.min(DOT_DPS_CAP),
            caustic_ground: caustic_ground.min(DOT_DPS_CAP),
        }
    }
}

struct AilmentStacking {
    hit_chance: f64,
    hit_rate: f64,
    has_cooldown: bool,
    never_from_crit: bool,
    dps_multiplier: f64,
    totems: f64,
    crit_chance: f64,
    crit_multiplier: f64,
    applications_per_second: f64,
    single_cast: Option<f64>,
}

/// What turns the damage of one ailment into its damage per second.
struct AilmentScaling {
    base_duration: f64,
    expiry: f64,
    rate: f64,
    percent_per_second: f64,
    magnitude: f64,
    resisted_as: usize,
    resist: f64,
    taken_increased: f64,
    /// The enemy's resistance and damage taken together.
    taken: f64,
    dps: f64,
}

impl AilmentScaling {
    fn taken_more(&self) -> f64 {
        self.taken / (1.0 - self.resist / 100.0) / (1.0 + self.taken_increased / 100.0)
    }
}

impl AilmentStacking {
    fn steps(&self, a: &AilmentInput, scaling: &AilmentScaling) -> AilmentSteps {
        let normal = [a.average - a.spread, a.average + a.spread];
        let chance = a.chance_on_hit * (1.0 - self.crit_chance) + a.chance_on_crit * self.crit_chance;
        AilmentSteps {
            chance: [a.chance_on_hit, a.chance_on_crit],
            crit_chance: self.crit_chance,
            ranges: [normal, normal.map(|end| if self.never_from_crit { 0.0 } else { end * self.crit_multiplier })],
            dot_multi: [1.0; 2],
            hit_chance: self.hit_chance,
            dps_multiplier: self.dps_multiplier,
            hit_rate: self.hit_rate,
            has_cooldown: self.has_cooldown,
            totems: self.totems,
            configured: a.active,
            applied: 1.0,
            stacks: a.active.unwrap_or(self.single_cast.unwrap_or(self.applications_per_second * a.duration) * chance),
            max_stacks: a.max_stacks,
            base_duration: scaling.base_duration,
            duration_multiplier: a.duration / scaling.base_duration * scaling.expiry * scaling.rate,
            expiry: scaling.expiry,
            rate: scaling.rate,
            percent_per_second: scaling.percent_per_second,
            magnitude: scaling.magnitude,
            ruthless: 1.0,
            fist_of_war: 1.0,
            warcry: 1.0,
            resisted_as: scaling.resisted_as,
            resist: scaling.resist,
            taken_increased: scaling.taken_increased,
            taken_more: scaling.taken_more(),
            dps: scaling.dps,
        }
    }

    fn dps(&self, a: &AilmentInput) -> f64 {
        let chance = a.chance_on_hit * (1.0 - self.crit_chance) + a.chance_on_crit * self.crit_chance;
        if chance <= 0.0 || a.average <= 0.0 {
            return 0.0;
        }
        let stacks = a.active.unwrap_or(self.single_cast.unwrap_or(self.applications_per_second * a.duration) * chance);
        let potential = stacks / a.max_stacks;
        let roll = if potential > 1.0 {
            (stacks - (a.max_stacks - 1.0) / 2.0) / (stacks + 1.0)
        } else {
            0.5
        };
        let hit = a.average * (1.0 + a.spread / a.average * (2.0 * roll - 1.0));
        let any_crit = 1.0 - (1.0 - self.crit_chance).max(0.0).powf(potential.max(1.0));
        let from_hit = a.chance_on_hit * (1.0 - any_crit);
        let from_crit = a.chance_on_crit * any_crit;
        hit * (from_hit + from_crit * self.crit_multiplier) / (from_hit + from_crit)
            * stacks.min(a.max_stacks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SkillInput;
    use redux_core::{parse_build_xml, Game};
    use redux_mods::{ModParser, NoopBreakdown, RecordingBreakdown, StatInterner};

    #[test]
    fn heavy_stun_counts_hits_of_both_weapons() {
        let hand = |buildup| CalcOutput { speed: 1.0, heavy_stun: HeavyStun { buildup, primed: None, hits_per_second: 2.0, duration: 2.0 }, ..Default::default() };
        let both = combine_hands(hand(0.01), hand(0.03), false, false, Game::Poe2);
        assert_eq!(both.heavy_stun.cycle(), Some(27.0));
        assert_eq!(hand(0.0).heavy_stun.cycle(), None);
        assert_eq!(HeavyStun { primed: Some(0.7), ..hand(0.1).heavy_stun }.cycle(), Some(6.0));
    }

    #[test]
    fn calculates_poe1_and_poe2_distinct_attribute_and_defence_rules() {
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        let poe1_xml = r#"<PathOfBuilding>
            <Build level="90" className="Marauder"/>
            <Items activeItemSet="1">
                <Item id="1">
Rarity: RARE
Test Plate
Astral Plate
Armour: 2000
Implicits: 1
+12% to all Elemental Resistances
+100 to maximum Life
+40 to Strength
+45% to Fire Resistance
                </Item>
                <ItemSet id="1" title="Default" weaponSet="1">
                    <Slot name="Body Armour" itemId="1"/>
                </ItemSet>
            </Items>
        </PathOfBuilding>"#;
        let b1 = parse_build_xml(poe1_xml).unwrap();
        let base1 = CalcedBase::compile(&b1, None, &parser, interner.len(), (32, 14, 14), SkillInput::default());
        let mut sink = RecordingBreakdown::default();
        let out1 = calculate(&base1, &[], &mut sink);
        assert_eq!(out1.str_stat, 72.0);
        assert_eq!(out1.life, 1254.0);
        assert_eq!(out1.fire_resist, -3.0);
        assert_eq!(out1.physical_damage_reduction, 15.0);
        assert!(!sink.entries.is_empty());

        let poe2_xml = poe1_xml.replace("PathOfBuilding", "PathOfBuilding2");
        let b2 = parse_build_xml(&poe2_xml).unwrap();
        assert_eq!(b2.game, Game::Poe2);
        let base2 = CalcedBase::compile(&b2, None, &parser, interner.len(), (32, 14, 14), SkillInput::default());
        let out2 = calculate(&base2, &[], &mut NoopBreakdown);
        assert_eq!(out2.life, 1340.0);
        assert_eq!(out2.spirit, 0.0);
        assert!(base2.rules.armour_mitigation(2000.0, 2000.0) < base1.rules.armour_mitigation(2000.0, 2000.0));
    }

    #[test]
    fn chaos_inoculation_and_overlay_node_delta_work() {
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);
        let b = parse_build_xml(r#"<PathOfBuilding2><Build level="80"/></PathOfBuilding2>"#).unwrap();
        let base = CalcedBase::compile(&b, None, &parser, interner.len(), (15, 15, 15), SkillInput::default());
        let base_out = calculate(&base, &[], &mut NoopBreakdown);
        let node_mods = parser.parse_line("10% increased maximum Life", 42).mods;
        let with_node = calculate(&base, &node_mods, &mut NoopBreakdown);
        assert!(with_node.life > base_out.life);

        let ci_mods = parser.parse_line("Chaos Inoculation", 99).mods;
        let with_ci = calculate(&base, &ci_mods, &mut NoopBreakdown);
        assert_eq!(with_ci.life, 1.0);
        assert_eq!(with_ci.chaos_resist, base_out.chaos_resist);
        assert!(with_ci.chaos_max_hit.is_infinite());
    }
}
