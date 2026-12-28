use redux_core::Game;
use redux_mods::{
    Ally, ALLIES,
    BreakdownSink, EvalContext, ModFlags, LayeredModStore, ModType, Modifier, NoopBreakdown, StatId, WellKnownConds,
};

use crate::conversion::{ConversionExtras, DamageConversion, CHAOS, COLD, FIRE, LIGHT, PHYS};
use crate::env::{DotRule, FakeHitAilment, HitCadence, PoisonPile, ProjectileRule, SkillInput, SkillTicks};
use crate::output::HitSource;
use crate::{survival, CalcOutput, CalcedBase};

type TaggedBuckets = [[f64; 32]; 5];

pub(crate) const SERVER_TICK_RATE: f64 = 1.0 / 0.033;

fn thrown_per_use(store: &LayeredModStore, stat: StatId, cooldown: f64, ctx: &EvalContext) -> f64 {
    if cooldown > 0.0 {
        1.0
    } else {
        store.calc_value(stat, 1.0, ctx, &mut NoopBreakdown).max(1.0)
    }
}

fn skill_cost(base: &CalcedBase, store: &LayeredModStore, ctx: &EvalContext) -> (f64, f64) {
    let s = &base.stats;
    let skill = &base.skill;
    if !skill.has_cost {
        return (0.0, 0.0);
    }
    let sum = |ty, stat| store.sum(ty, stat, ctx, &mut NoopBreakdown);
    let more = |stat| store.more(stat, ctx, &mut NoopBreakdown);
    let multiplier = (skill.cost_multiplier * 10_000.0).floor() / 10_000.0;
    let from_life = (sum(ModType::Base, s.hybrid_life_cost) / 100.0).min(1.0);
    let extra_life = sum(ModType::Base, s.mana_cost_as_extra_life) / 100.0;
    let base_mana = skill.base_mana_cost + sum(ModType::Base, s.mana_cost_base);
    let mana = (base_mana * multiplier).floor();
    let own_life = skill.base_life_cost * multiplier;
    let life = if from_life > 0.0 || extra_life > 0.0 {
        (own_life + (mana * from_life).round() + mana * extra_life).round()
    } else {
        own_life.floor()
    };
    let toward_zero_change = |cost: f64, factor: f64| {
        let scaled = cost * factor;
        (if factor < 1.0 { scaled.ceil() } else { scaled.floor() }).max(0.0)
    };
    let finish = |cost: f64, stat, efficiency| {
        let increased = 1.0 + (sum(ModType::Inc, stat) + sum(ModType::Inc, s.cost)) / 100.0;
        let efficiency = (1.0 + (sum(ModType::Inc, efficiency) + sum(ModType::Inc, s.cost_efficiency)) / 100.0)
            * more(efficiency)
            * more(s.cost_efficiency);
        let cost = [increased, more(stat), more(s.cost)].into_iter().fold(cost, toward_zero_change);
        (cost / efficiency).max(0.0).round()
    };
    let flat_mana = sum(ModType::Base, s.mana_cost) + sum(ModType::Base, s.cost);
    let flat_life = sum(ModType::Base, s.life_cost) + sum(ModType::Base, s.cost);
    let mana = (finish(mana, s.mana_cost, s.mana_cost_efficiency) + flat_mana).max(0.0);
    let converted = (flat_mana.max(0.0) * from_life).round();
    let life = (finish(life, s.life_cost, s.life_cost_efficiency) + flat_life + converted).max(0.0);
    ((mana * (1.0 - from_life)).floor(), life)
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
    let p_max = (3.0 + store.sum(ModType::Base, s.power_charges_max, ctx, sink)).max(0.0);
    let f_max = if store.flag(s.max_frenzy_eq_power, ctx) {
        p_max
    } else {
        (3.0 + store.sum(ModType::Base, s.frenzy_charges_max, ctx, sink)).max(0.0)
    };
    let e_max = if store.flag(s.max_end_eq_frenzy, ctx) {
        f_max
    } else {
        (3.0 + store.sum(ModType::Base, s.endurance_charges_max, ctx, sink)).max(0.0)
    };
    let p_min = store.sum(ModType::Base, s.power_charges_min, ctx, sink).clamp(0.0, p_max);
    let f_min = store.sum(ModType::Base, s.frenzy_charges_min, ctx, sink).clamp(0.0, f_max);
    let e_min = store.sum(ModType::Base, s.endurance_charges_min, ctx, sink).clamp(0.0, e_max);
    let power_charges = if store.flag(s.count_max_power_charges, ctx) {
        p_max
    } else if combat.use_power_charges {
        combat.override_power_charges.unwrap_or(p_max).clamp(p_min, p_max)
    } else {
        p_min
    };
    let frenzy_charges = if store.flag(s.count_max_frenzy_charges, ctx) {
        f_max
    } else if combat.use_frenzy_charges {
        combat.override_frenzy_charges.unwrap_or(f_max).clamp(f_min, f_max)
    } else {
        f_min
    };
    let endurance_charges = if store.flag(s.count_max_endurance_charges, ctx) {
        e_max
    } else if combat.use_endurance_charges {
        combat.override_endurance_charges.unwrap_or(e_max).clamp(e_min, e_max)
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
    let boosted = heavy_stun_boost(base, overlay);
    let base = boosted.as_ref().unwrap_or(base);
    let sustained = sustained_trauma(base, &base.skill, false, overlay);
    let main = calculate_hand(base, sustained.as_ref().unwrap_or(&base.skill), false, overlay, HitPass::Average, sink);
    let Some(hand) = &base.skill.off_hand else {
        return main;
    };
    let off_skill = base.skill.for_off_hand(hand);
    let sustained = sustained_trauma(base, &off_skill, true, overlay);
    let off = calculate_hand(base, sustained.as_ref().unwrap_or(&off_skill), true, overlay, HitPass::Average, &mut NoopBreakdown);
    combine_hands(main, off, base.skill.hits_with_both_weapons, hand.sets_attack_time, base.game)
}

fn heavy_stun_boost(base: &CalcedBase, overlay: &[Modifier]) -> Option<CalcedBase> {
    let skill = &base.skill;
    if base.game == Game::Poe1
        || skill.is_minion
        || skill.trigger_rate.is_some()
        || skill.flags.contains(ModFlags::TOTEM)
        || !base.mod_db.overlay(overlay).flag(base.stats.boost_on_heavy_stun, &base.ctx)
    {
        return None;
    }
    let cycle = calculate_hand(base, skill, false, overlay, HitPass::Average, &mut NoopBreakdown).heavy_stun_cycle;
    (cycle > 0.0).then(|| {
        let mut boosted = base.clone();
        boosted.skill.heavy_stun_boost_rate = 1.0 / cycle;
        boosted
    })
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

fn combine_hands(main: CalcOutput, off: CalcOutput, both_hit: bool, off_sets_speed: bool, game: Game) -> CalcOutput {
    let share = if both_hit { 1.0 } else { 0.5 };
    let average_share = if game == Game::Poe2 { 0.5 } else { share };
    let speed = if off_sets_speed {
        off.speed
    } else {
        2.0 / (1.0 / main.speed.max(1e-9) + 1.0 / off.speed.max(1e-9))
    };
    let per_hit = |f: fn(&CalcOutput) -> f64| {
        (f(&main) / main.speed.max(1e-9) + f(&off) / off.speed.max(1e-9)) * share * speed
    };
    let hit_dps = per_hit(|o| o.hit_dps);
    let poison_dps = per_hit(|o| o.poison_dps);
    let bleed_dps = main.bleed_dps.max(off.bleed_dps);
    let ignite_dps = main.ignite_dps.max(off.ignite_dps);
    let average_hit = (main.average_hit + off.average_hit) * average_share;
    let ground_dps = |o: &CalcOutput| o.burning_ground_dps + o.caustic_ground_dps;
    let burning_ground_dps =
        if off.burning_ground_dps > 0.0 { off.burning_ground_dps } else { main.burning_ground_dps };
    let poison_weights = [&main, &off].map(|o| o.poison_chance * o.hit_chance / 100.0);
    let weight_total = if both_hit { 1.0 } else { poison_weights[0] + poison_weights[1] };
    let caustic_ground_dps = (main.caustic_ground_dps * poison_weights[0]
        + off.caustic_ground_dps * poison_weights[1])
        / weight_total.max(1e-9);
    let skill_dot = main.total_dot_dps - main.bleed_dps - main.ignite_dps - main.poison_dps - ground_dps(&main);
    let total_dot_dps =
        skill_dot + bleed_dps + ignite_dps + poison_dps + burning_ground_dps + caustic_ground_dps;
    let shown = main.hit_dps + main.total_dot_dps;
    let combined_dps = if shown > 0.0 && (main.combined_dps - main.average_hit - main.copied_damage).abs() < main.average_hit * 1e-9 {
        average_hit + (main.copied_damage + off.copied_damage) * average_share
    } else if shown > 0.0 {
        (hit_dps + total_dot_dps) * main.combined_dps / shown
    } else {
        main.combined_dps
    };
    CalcOutput {
        speed,
        average_hit,
        hit_dps,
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
            uses_per_second: main.hit_source.uses_per_second * speed / main.speed.max(1e-9),
            ..main.hit_source
        },
        ..main
    }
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

fn whole_percent(mult: f64) -> f64 {
    (mult * 100.0).round() / 100.0
}

#[derive(Clone, Copy, PartialEq)]
enum HitPass {
    Average,
    CritOnly,
    Ancestor,
    AncestorCrit,
}

impl HitPass {
    fn only_crits(self) -> bool {
        matches!(self, HitPass::CritOnly | HitPass::AncestorCrit)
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
    ctx.set_stat_value(s.light_radius_inc, store.sum(ModType::Inc, s.light_radius, &ctx, sink).max(0.0));
    ctx.set_stat_value(s.armour_on_body, base.body_def.armour);
    ctx.set_stat_value(s.evasion_on_body, base.body_def.evasion);
    ctx.set_stat_value(s.armour_and_evasion_on_body, base.body_def.armour + base.body_def.evasion);
    ctx.set_stat_value(s.es_on_body, base.body_def.energy_shield);
    ctx.set_stat_value(s.armour_on_helmet, base.helmet_def.armour);
    ctx.set_stat_value(s.evasion_on_helmet, base.helmet_def.evasion);
    ctx.set_stat_value(s.es_on_helmet, base.helmet_def.energy_shield);
    ctx.set_stat_value(s.armour_on_gloves, base.gloves_def.armour);
    ctx.set_stat_value(s.evasion_on_gloves, base.gloves_def.evasion);
    ctx.set_stat_value(s.es_on_gloves, base.gloves_def.energy_shield);
    ctx.set_stat_value(s.armour_on_boots, base.boots_def.armour);
    ctx.set_stat_value(s.evasion_on_boots, base.boots_def.evasion);
    ctx.set_stat_value(s.es_on_boots, base.boots_def.energy_shield);
    ctx.set_stat_value(s.armour_on_shield, base.shield_def.armour);
    ctx.set_stat_value(s.evasion_on_shield, base.shield_def.evasion);
    ctx.set_stat_value(s.es_on_shield, base.shield_def.energy_shield);
    let armour_items = [
        base.body_def,
        base.helmet_def,
        base.gloves_def,
        base.boots_def,
        base.shield_def,
    ];
    ctx.set_stat_value(s.armour_on_all, armour_items.iter().map(|d| d.armour).sum());
    ctx.set_stat_value(s.evasion_on_all, armour_items.iter().map(|d| d.evasion).sum());
    ctx.set_stat_value(s.es_on_all, armour_items.iter().map(|d| d.energy_shield).sum());
    ctx.set_stat_value(
        s.armour_plus_evasion_on_shield,
        base.shield_def.armour + base.shield_def.evasion,
    );

    let charges = count_charges(&store, &s, &base.combat, &ctx, sink);
    charges.compare_stats(&s, &mut ctx);
    let ChargeCounts {
        power: [power_charges, p_min, p_max],
        frenzy: [frenzy_charges, f_min, f_max],
        endurance: [endurance_charges, e_min, _],
    } = charges;
    let (affliction_charges, frenzy_charges) = if store.flag(s.frenzy_to_affliction, &ctx) {
        let kept = if store.flag(s.count_max_frenzy_charges, &ctx) { f_max } else { 0.0 };
        (if base.combat.use_frenzy_charges { frenzy_charges } else { 0.0 }, kept)
    } else {
        (0.0, frenzy_charges)
    };
    let affliction_more = 1.0 + AFFLICTION_AILMENT_DAMAGE * affliction_charges / 100.0;
    let converts_to_brutal = store.flag(s.endurance_to_brutal, &ctx);
    let uses_brutal = converts_to_brutal && base.combat.use_endurance_charges;
    let brutal_charges = if uses_brutal { endurance_charges } else { 0.0 };
    let endurance_charges = if converts_to_brutal && !uses_brutal && !store.flag(s.count_max_endurance_charges, &ctx) {
        0.0
    } else {
        endurance_charges
    };
    let max_rage = (30.0 + store.sum(ModType::Base, s.rage_max, &ctx, sink)).max(0.0);
    if let Some(cond) = base.mana_burn_possible {
        ctx.set_condition(cond, true);
    }
    let gains_rage = store.flag(s.can_gain_rage, &ctx) || store.sum(ModType::Base, s.rage_regen, &ctx, sink) > 0.0;
    let rage_stacks = if !gains_rage {
        0.0
    } else if base.combat.rage_stacks > 0.0 {
        base.combat.rage_stacks.min(max_rage)
    } else if base.combat.use_rage {
        max_rage
    } else {
        0.0
    };
    let rage_effect_mult = (1.0 + store.sum(ModType::Inc, s.rage_effect, &ctx, sink) / 100.0).max(0.0);
    let rage_effect_stacks =
        store.override_val(s.rage_effect, &ctx, sink).unwrap_or_else(|| (rage_stacks * rage_effect_mult).floor());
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
    let fortification = if let Some(ov) = base.combat.override_fortification {
        ov.clamp(0.0, max_fortification)
    } else if store.flag(s.always_max_fortification, &ctx)
        || ctx.condition(conds.fortified)
        || (skill.flags.contains(ModFlags::MELEE) && store.flag(s.fortify_on_melee_hit, &ctx))
    {
        max_fortification
    } else {
        store.sum(ModType::Base, s.min_fortification, &ctx, sink).clamp(0.0, max_fortification)
    };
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
    if base.game == Game::Poe2 {
        ctx.set_stat_value(s.mult_removable_power, (power_charges - p_min).max(0.0));
        ctx.set_stat_value(s.mult_removable_frenzy, (frenzy_charges - f_min).max(0.0));
        ctx.set_stat_value(s.mult_removable_endurance, (endurance_charges - e_min).max(0.0));
        ctx.set_stat_value(
            s.mult_removable_total,
            power_charges + frenzy_charges + endurance_charges - p_min - f_min - e_min,
        );
    }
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
    if skill.flags.contains(ModFlags::TOTEM) || base.reservation.has_totem {
        let limit = store.sum(ModType::Base, s.active_totem_limit, &ctx, sink)
            + store.sum(ModType::Base, s.active_ballista_limit, &ctx, sink);
        let limit = match base.game {
            Game::Poe1 => limit + 1.0,
            Game::Poe2 => store
                .override_val(s.active_totem_limit, &ctx, sink)
                .unwrap_or_else(|| limit.max(1.0) * store.more(s.active_totem_limit, &ctx, sink)),
        };
        let configured = base.combat.override_totems_summoned.filter(|_| base.game == Game::Poe1);
        ctx.set_stat_value(
            s.totems_summoned,
            configured.or_else(|| store.override_val(s.totems_summoned, &ctx, sink)).unwrap_or(limit),
        );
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
    if let Some(slowed) = base.enemy_slowed.filter(|_| ctx.condition(conds.enemy_chilled) || ctx.condition(conds.enemy_maimed)) {
        ctx.set_condition(slowed, true);
    }
    ctx.set_stat_value(s.mult_ele_ailments_on_enemy, ele_ailments);
    ctx.set_stat_value(s.mult_ailments_on_enemy, all_ailments);
    if all_ailments > 0.0 {
        ctx.set_condition(conds.enemy_has_ailment, true);
    }

    let omni_enabled = store.flag(s.omni_enabled, &ctx);
    let (str_val, dex_val, int_val, omni_res_bonus) = if omni_enabled {
        let str_b = store.sum(ModType::Base, s.str_stat, &ctx, sink);
        let dex_b = store.sum(ModType::Base, s.dex_stat, &ctx, sink);
        let int_b = store.sum(ModType::Base, s.int_stat, &ctx, sink);
        let attr_inc = store
            .sum(ModType::Inc, s.str_stat, &ctx, sink)
            .max(store.sum(ModType::Inc, s.dex_stat, &ctx, sink))
            .max(store.sum(ModType::Inc, s.int_stat, &ctx, sink));
        let omni = ((str_b + dex_b + int_b) * (1.0 + attr_inc / 100.0).max(0.0)).floor();
        (base.base_str, base.base_dex, base.base_int, (omni / 15.0).floor())
    } else {
        let sv = store.calc_value(s.str_stat, base.base_str, &ctx, sink).floor();
        let dv = store.calc_value(s.dex_stat, base.base_dex, &ctx, sink).floor();
        let iv = store.calc_value(s.int_stat, base.base_int, &ctx, sink).floor();
        (sv, dv, iv, 0.0)
    };
    ctx.set_stat_value(s.str_stat, str_val);
    ctx.set_stat_value(s.dex_stat, dex_val);
    ctx.set_stat_value(s.int_stat, int_val);
    ctx.set_stat_value(s.lowest_attr, str_val.min(dex_val).min(int_val));
    for &(order, cond) in &base.attribute_conds {
        ctx.set_condition(cond, order.holds([str_val, dex_val, int_val]));
    }

    let ci = store.flag(s.chaos_inoculation, &ctx);
    if ci {
        ctx.set_condition(conds.full_life, true);
    }
    let blood_magic = store.flag(s.blood_magic, &ctx);
    let eldritch_battery = store.flag(s.eldritch_battery, &ctx);
    let iron_reflexes = store.flag(s.iron_reflexes, &ctx);
    let resolute_technique = store.flag(s.resolute_technique, &ctx);
    let elemental_overload = store.flag(s.elemental_overload, &ctx);
    let glancing_blows = store.flag(s.glancing_blows, &ctx);
    let no_attr_bonuses = store.flag(s.no_attribute_bonuses, &ctx);
    let no_str_life = no_attr_bonuses || store.flag(s.no_str_bonus_to_life, &ctx);
    let no_int_mana = no_attr_bonuses || store.flag(s.no_int_bonus_to_mana, &ctx);
    let unscoped = EvalContext { flags: ModFlags::empty(), keyword_flags: redux_mods::KeywordFlags::empty(), ..ctx.clone() };
    let has_onslaught = ctx.condition(conds.onslaught) || store.flag(s.onslaught_flag, &unscoped);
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
    let life_conv_es_pct = store
        .sum(ModType::Base, s.life_convert_to_es, &ctx, sink)
        .clamp(0.0, 100.0);
    let life_base_raw = r.life_base
        + r.life_per_level * lvl
        + str_life_bonus
        + store.sum(ModType::Base, s.life, &ctx, sink);
    let life_inc = store.sum(ModType::Inc, s.life, &ctx, sink);
    let life_more = store.more(s.life, &ctx, sink);
    let life = if ci {
        1.0
    } else {
        (life_base_raw * (1.0 - life_conv_es_pct / 100.0) * (1.0 + life_inc / 100.0).max(0.0) * life_more)
            .round()
    };

    let extra_life_res_pct = store.sum(ModType::Base, s.extra_life_reserved, &ctx, sink).max(0.0);
    let life_reserved = if ci {
        0.0
    } else {
        let total_pct = base.reservation.life_reserved_pct + extra_life_res_pct;
        (base.reservation.life_reserved_flat + (life * total_pct / 100.0).ceil()).clamp(0.0, life)
    };
    let life_unreserved = if ci {
        1.0
    } else {
        (life - life_reserved).max(0.0)
    };
    ctx.set_stat_value(s.life_reserved, life_reserved);

    let raw_spell_block_early = store.calc_value(s.spell_block_chance, 0.0, &ctx, sink);
    let spell_block_early =
        (if glancing_blows { raw_spell_block_early * 2.0 } else { raw_spell_block_early })
            .clamp(0.0, 75.0);
    let es_spell_block_inc = if store.flag(s.es_inc_by_spell_block, &ctx) {
        spell_block_early
    } else {
        0.0
    };
    let es_inc_global = store.sum(ModType::Inc, s.energy_shield, &ctx, sink)
        + es_spell_block_inc
        + if no_attr_bonuses {
            0.0
        } else {
            (int_val * r.es_inc_per_int).floor()
        };
    let es_more = store.more(s.energy_shield, &ctx, sink);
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
    let mana = if blood_magic {
        0.0
    } else if let Some(ov) = store.override_val(s.mana, &ctx, sink) {
        ov.round()
    } else {
        let converted = if eldritch_battery && base.game == Game::Poe2 {
            store.sum(ModType::Base, s.energy_shield_total, &ctx, sink)
        } else {
            0.0
        };
        (mana_base_raw * (1.0 + mana_inc / 100.0).max(0.0) * mana_more + converted).round()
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
        ctx.set_condition(cond, burns || store.flag(s.weeping_wounds_tinctures, &ctx));
    }
    ctx.set_stat_value(s.mana_reserved, mana_reserved);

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

    let es_flat_global =
        base.other_def.energy_shield + store.sum(ModType::Base, s.energy_shield, &ctx, sink);
    let es_slot_total = |val: f64, slot_stat: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
        if val <= 0.0 {
            return 0.0;
        }
        let slot_inc = slot_stat.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
        val * (1.0 + (es_inc_global + slot_inc) / 100.0).max(0.0) * es_more
    };
    let raw_energy_shield = (es_slot_total(base.body_def.energy_shield, Some(s.es_from_body), sink)
        + es_slot_total(base.helmet_def.energy_shield, Some(s.es_from_helmet), sink)
        + es_slot_total(base.gloves_def.energy_shield, Some(s.es_from_gloves), sink)
        + es_slot_total(base.boots_def.energy_shield, Some(s.es_from_boots), sink)
        + es_slot_total(base.shield_def.energy_shield, Some(s.es_from_shield), sink)
        + es_slot_total(es_flat_global, None, sink)
        + es_from_mana
        + es_from_life
        + store.sum(ModType::Base, s.energy_shield_total, &ctx, sink))
    .round();

    let es_equal_life_pct = store.sum(ModType::Base, s.es_equal_to_life_pct, &ctx, sink);
    let energy_shield = if eldritch_battery && base.game == Game::Poe2 {
        0.0
    } else if es_equal_life_pct > 0.0 {
        (life * es_equal_life_pct / 100.0).round()
    } else {
        raw_energy_shield
    };

    ctx.set_stat_value(s.life, life);
    ctx.set_stat_value(s.mana, mana);
    ctx.set_stat_value(s.energy_shield, energy_shield);

    let mana_unreserved = (mana - mana_reserved).max(0.0);
    ctx.set_stat_value(s.life_unreserved, life_unreserved);
    if life > 0.0 {
        ctx.set_stat_value(s.life_reserved_pct, life_reserved / life * 100.0);
    }
    if mana > 0.0 {
        ctx.set_stat_value(s.mana_reserved_pct, mana_reserved / mana * 100.0);
    }
    ctx.set_stat_value(s.mana_unreserved, mana_unreserved);
    ctx.set_stat_value(s.mana_current, mana_unreserved.max(0.0));
    if let Some((stat, percent)) = base.reservation.cloak_mana_spent {
        ctx.set_stat_value(stat, ctx.stat_value(stat) + (mana_unreserved * percent / 100.0).floor());
    }
    let (mana_cost, life_cost) = match base.game {
        Game::Poe2 => skill_cost(base, &store, &ctx),
        Game::Poe1 => {
            let hybrid = store.sum(ModType::Base, s.hybrid_life_cost, &ctx, sink)
                + store.sum(ModType::Base, s.mana_cost_as_extra_life, &ctx, sink);
            let life_instead = blood_magic || store.flag(s.cost_life_instead_of_mana, &ctx);
            let costs_life = life_instead || hybrid > 0.0 || skill.base_life_cost > 0.0;
            let cost = if skill.has_cost { 20.0 } else { 0.0 };
            (if life_instead { 0.0 } else { cost }, if costs_life { cost } else { 0.0 })
        }
    };
    ctx.set_stat_value(s.mana_cost, mana_cost);
    ctx.set_stat_value(s.life_cost, life_cost);
    let drains_life = skill.costs_mana_per_second
        && store.sum(ModType::Base, s.hybrid_life_cost, &ctx, sink)
            + store.sum(ModType::Base, s.mana_cost_as_extra_life, &ctx, sink)
            > 0.0;
    ctx.set_stat_value(s.any_life_cost, if drains_life { life_cost.max(1.0) } else { life_cost });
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
    let configured_low = store.sum(ModType::Base, s.low_life_percentage, &ctx, sink);
    let low_life_threshold = match base.game {
        _ if configured_low > 0.0 => configured_low,
        Game::Poe1 => 0.50,
        Game::Poe2 => 0.35,
    };
    if !ci && life > 0.0 && life_unreserved / life <= low_life_threshold {
        ctx.set_condition(conds.low_life, true);
    }
    if store.flag(s.count_as_low_life, &ctx) {
        ctx.set_condition(conds.low_life, true);
        ctx.set_condition(conds.full_life, false);
    }
    let life_recoverable = if ci {
        1.0
    } else if store.flag(s.damage_reserves_life, &ctx) {
        life.max(1.0)
    } else {
        let cap = if base.combat.configured_low_life {
            (life * low_life_threshold).min(life_unreserved)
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

    let spirit = store
        .calc_value(s.spirit, r.spirit_base + base.gear_spirit, &ctx, sink)
        .round();
    ctx.set_stat_value(s.spirit, spirit);
    let ward_from_life = if ci {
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
    let ward = (store.calc_value(s.ward, base.gear_ward, &ctx, sink) + ward_from_life).round();

    let life_regen_flat = store.sum(ModType::Base, s.life_regen, &ctx, sink);
    let life_regen_pct = store.sum(ModType::Base, s.life_regen_pct, &ctx, sink);
    let life_regen_inc = store.sum(ModType::Inc, s.life_regen, &ctx, sink);
    let life_regen = (life_regen_flat + life * life_regen_pct / 100.0)
        * (1.0 + life_regen_inc / 100.0).max(0.0);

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
    let mana_regen_flat = store.sum(ModType::Base, s.mana_regen, &ctx, sink);
    let mana_regen_pct = 1.75 + store.sum(ModType::Base, s.mana_regen_pct, &ctx, sink);
    let mut mana_regen_inc = store.sum(ModType::Inc, s.mana_regen, &ctx, sink);
    let mut mana_regen_more = 1.0;
    if has_arcane_surge {
        match base.game {
            Game::Poe1 => mana_regen_inc += arcane_surge_regen,
            Game::Poe2 => mana_regen_more *= whole_percent(1.0 + arcane_surge_regen / 100.0),
        }
    }
    let mana_regen = (mana_regen_flat + mana * mana_regen_pct / 100.0)
        * (1.0 + mana_regen_inc / 100.0).max(0.0)
        * mana_regen_more;

    let es_regen_pct = store.sum(ModType::Base, s.es_regen_pct, &ctx, sink);
    let es_regen = energy_shield * es_regen_pct / 100.0;

    let forged_in_flame = store.flag(s.forged_in_flame, &ctx);
    let coal_stoker = store.flag(s.coal_stoker, &ctx);
    let melding = store.flag(s.melding_of_the_flesh, &ctx);

    let fire_max_mod = store.sum(ModType::Base, s.fire_resist_max, &ctx, sink);
    let cold_max_mod = if forged_in_flame {
        fire_max_mod
    } else {
        store.sum(ModType::Base, s.cold_resist_max, &ctx, sink)
    };
    let light_max_mod = if forged_in_flame {
        fire_max_mod
    } else {
        store.sum(ModType::Base, s.lightning_resist_max, &ctx, sink)
    };
    let mut fire_cap = (r.default_resist_cap + fire_max_mod).min(r.hard_resist_cap);
    let mut cold_cap = (r.default_resist_cap + cold_max_mod).min(r.hard_resist_cap);
    let mut light_cap = (r.default_resist_cap + light_max_mod).min(r.hard_resist_cap);
    if melding {
        let hi = fire_cap.max(cold_cap).max(light_cap);
        fire_cap = hi;
        cold_cap = hi;
        light_cap = hi;
    }

    let fire_mod = store.sum(ModType::Base, s.fire_resist, &ctx, sink);
    let coal_extra = if coal_stoker { (fire_mod * 0.5).floor() } else { 0.0 };
    let fire_total = (base.resist_penalty + omni_res_bonus + fire_mod)
        * store.more(s.fire_resist, &ctx, sink);
    let cold_total = (base.resist_penalty
        + omni_res_bonus
        + coal_extra
        + store.sum(ModType::Base, s.cold_resist, &ctx, sink))
        * store.more(s.cold_resist, &ctx, sink);
    let light_total = (base.resist_penalty
        + omni_res_bonus
        + coal_extra
        + store.sum(ModType::Base, s.lightning_resist, &ctx, sink))
        * store.more(s.lightning_resist, &ctx, sink);
    let fire_resist = fire_total.min(fire_cap).trunc();
    let fire_resist_overcap = (fire_total - fire_cap).max(0.0).trunc();
    let cold_resist = cold_total.min(cold_cap).trunc();
    let cold_resist_overcap = (cold_total - cold_cap).max(0.0).trunc();
    let lightning_resist = light_total.min(light_cap).trunc();
    let lightning_resist_overcap = (light_total - light_cap).max(0.0).trunc();
    for (stat, value) in [
        (s.fire_resist_total, fire_total),
        (s.cold_resist_total, cold_total),
        (s.lightning_resist_total, light_total),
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
    let (chaos_resist, chaos_resist_overcap) = if ci {
        (100.0, 0.0)
    } else {
        let c_cap = (r.default_resist_cap + store.sum(ModType::Base, s.chaos_resist_max, &ctx, sink))
            .min(r.hard_resist_cap);
        let raw_c = base.chaos_resist_penalty + store.sum(ModType::Base, s.chaos_resist, &ctx, sink);
        let c_tot = if store.flag(s.chaos_res_doubled, &ctx) {
            raw_c * 2.0
        } else {
            raw_c
        };
        (c_tot.min(c_cap), (c_tot - c_cap).max(0.0))
    };

    let tailwind_eva_inc = tailwind_stacks * 15.0;
    let dex_evasion_inc = if no_attr_bonuses || store.flag(s.no_dex_evasion, &ctx) {
        0.0
    } else {
        (dex_val * r.evasion_inc_per_dex).floor()
    };
    let eva_inc_global = store.sum(ModType::Inc, s.evasion, &ctx, sink)
        + tailwind_eva_inc
        + if store.flag(s.evasion_by_overcapped_cold, &ctx) { cold_resist_overcap } else { 0.0 }
        + dex_evasion_inc;
    let fort_arm_eva_more =
        1.0 + (fort_above_20 * store.sum(ModType::Base, s.armour_eva_more_per_fort_above_20, &ctx, sink)) / 100.0;
    let eva_more = store.more(s.evasion, &ctx, sink) * fort_arm_eva_more;
    let arm_inc_global = store.sum(ModType::Inc, s.armour, &ctx, sink)
        + if store.flag(s.armour_by_overcapped_fire, &ctx) { fire_resist_overcap } else { 0.0 };
    let arm_more = store.more(s.armour, &ctx, sink) * fort_arm_eva_more;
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

    let mana_gain_arm_pct = store.sum(ModType::Base, s.mana_gain_as_armour, &ctx, sink).max(0.0);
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

    let (armour, evasion) = if iron_reflexes {
        let shared_inc: f64 = store.shared_values(ModType::Inc, s.armour, s.evasion, &ctx).iter().sum();
        let shared_more = store
            .shared_values(ModType::More, s.armour, s.evasion, &ctx)
            .iter()
            .fold(fort_arm_eva_more, |more, v| more * (1.0 + v / 100.0));
        let ir_slot = |arm_v: f64,
                       eva_v: f64,
                       arm_st: Option<redux_mods::StatId>,
                       eva_st: Option<redux_mods::StatId>,
                       sink: &mut B|
         -> f64 {
            let s_arm_inc = arm_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let s_eva_inc = eva_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let s_arm_more = arm_st.map_or(1.0, |st| store.more(st, &ctx, sink));
            let from_arm = if arm_v > 0.0 {
                arm_v * (1.0 + (arm_inc_global + s_arm_inc) / 100.0).max(0.0) * arm_more * s_arm_more
            } else {
                0.0
            };
            let from_eva = if eva_v > 0.0 {
                eva_v
                    * (1.0 + (arm_inc_global + eva_inc_global - shared_inc + s_arm_inc + s_eva_inc) / 100.0)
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
            v * (1.0 + (arm_inc_global + s_inc) / 100.0).max(0.0) * arm_more * s_more
        };
        let eva_slot = |v: f64, st: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
            if v <= 0.0 {
                return 0.0;
            }
            let s_inc = st.map_or(0.0, |id| store.sum(ModType::Inc, id, &ctx, sink));
            v * (1.0 + (eva_inc_global + s_inc) / 100.0).max(0.0) * eva_more
        };
        let total_arm = (arm_slot(base.body_def.armour, Some(s.armour_from_body), sink)
            + arm_slot(base.helmet_def.armour, Some(s.armour_from_helmet), sink)
            + arm_slot(base.gloves_def.armour, Some(s.armour_from_gloves), sink)
            + arm_slot(base.boots_def.armour, Some(s.armour_from_boots), sink)
            + arm_slot(base.shield_def.armour, Some(s.armour_from_shield), sink)
            + arm_slot(arm_flat_global, None, sink)
            + arm_from_mana
            + arm_from_life)
            .round();
        let total_eva = (eva_slot(base.body_def.evasion, Some(s.evasion_from_body), sink)
            + eva_slot(base.helmet_def.evasion, Some(s.evasion_from_helmet), sink)
            + eva_slot(base.gloves_def.evasion, Some(s.evasion_from_gloves), sink)
            + eva_slot(base.boots_def.evasion, Some(s.evasion_from_boots), sink)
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
    let dex_accuracy = if no_attr_bonuses { 0.0 } else { dex_val * accuracy_per_dex * attribute_bonus_mult };
    let acc_base = dex_accuracy + ((lvl - 1.0) * r.acc_per_level);
    let accuracy = store.calc_value(s.accuracy, acc_base, &ctx, sink).round();
    ctx.set_stat_value(s.accuracy, accuracy);
    if let Some(cond) = base.accuracy_over_life[usize::from(is_off_hand)] {
        ctx.set_condition(cond, accuracy > life);
    }
    if base.enemy.is_boss && store.flag(s.reveals_weaknesses, &ctx) {
        ctx.set_condition(conds.enemy_has_open_weakness, true);
        ctx.set_condition(conds.open_weakness_enemy_presence, true);
    }
    let blind_mult = if ctx.condition(conds.enemy_blinded) {
        let effect = 1.0 + store.sum(ModType::Inc, s.enemy_blind_effect, &ctx, sink) / 100.0;
        1.0 + (-20.0 * effect).floor() / 100.0
    } else {
        1.0
    };
    let mut enemy_rating = |rating: f64, stat: redux_mods::StatId| {
        let inc = store.sum(ModType::Inc, stat, &ctx, sink);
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

    let defl_from_eva =
        evasion * store.sum(ModType::Base, s.deflection_from_evasion_pct, &ctx, sink) / 100.0;
    let deflection = store.calc_value(s.deflection, defl_from_eva, &ctx, sink);
    let deflect_chance = r.deflect_chance(deflection, enemy_accuracy);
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
    let flat_pdr = (store.sum(ModType::Base, s.phys_damage_reduction, &ctx, sink) + end_pdr + adr_pdr) / 100.0;
    let ele_dr = (store.sum(ModType::Base, s.ele_damage_reduction, &ctx, sink) + end_edr)
        .clamp(0.0, 90.0)
        / 100.0;

    let evade_frac = if store.flag(s.cannot_evade, &ctx) {
        0.0
    } else {
        let chance = r.evade_chance(evasion, enemy_accuracy) + store.sum(ModType::Base, s.evade_chance, &ctx, sink) / 100.0;
        let scale = (1.0 + store.sum(ModType::Inc, s.evade_chance, &ctx, sink) / 100.0) * store.more(s.evade_chance, &ctx, sink);
        (chance * scale).clamp(0.0, 0.95)
    };
    let shield_blk_inc = store.sum(ModType::Inc, s.block_from_shield, &ctx, sink);
    let base_shield_blk = if base.gear_block > 0.0 {
        store
            .override_val(s.shield_base_block_override, &ctx, sink)
            .unwrap_or(base.gear_block)
    } else {
        base.gear_block
    };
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
    } else {
        (75.0 + store.sum(ModType::Base, s.spell_block_chance_max, &ctx, sink)).clamp(0.0, 90.0)
    };
    let lucky_block = store.flag(s.block_is_lucky, &ctx);
    let block_per_5_shield = store.sum(ModType::Base, s.block_per_5_shield_block, &ctx, sink);
    let block_mastery_bonus = if eff_gear_block > 0.0 && block_per_5_shield > 0.0 {
        (eff_gear_block / 5.0).floor() * block_per_5_shield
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
    let raw_block = if base.game == Game::Poe2 { raw_block.round() } else { raw_block };
    let uncapped_block = if store.flag(s.max_block_if_not_blocked, &ctx) {
        block_cap
    } else if glancing_blows {
        raw_block * 2.0
    } else {
        raw_block
    };
    let base_block = if store.flag(s.cannot_block_attacks, &ctx) {
        0.0
    } else {
        uncapped_block.clamp(0.0, block_cap)
    };
    let block_overcap = (uncapped_block - block_cap).max(0.0);
    let rolled_block = |chance: f64| {
        if lucky_block {
            let p = chance / 100.0;
            (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
        } else {
            chance
        }
    };
    let block_chance = rolled_block(base_block);
    let extra_projectile_block = store.sum(ModType::Base, s.projectile_block, &ctx, sink);
    let projectile_block_chance = rolled_block((base_block + extra_projectile_block).clamp(0.0, block_cap.max(base_block)));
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
    let raw_spell_block = store.calc_value(s.spell_block_chance, sblk_from_atk, &ctx, sink);
    let base_spell_block = if store.flag(s.cannot_block_spells, &ctx) {
        0.0
    } else if store.flag(s.spell_block_is_block, &ctx) {
        base_block
    } else {
        (if glancing_blows { raw_spell_block * 2.0 } else { raw_spell_block }).clamp(0.0, spell_block_cap)
    };
    ctx.set_stat_value(s.spell_block_chance, base_spell_block);
    let spell_block_chance = if lucky_block {
        let p = base_spell_block / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        base_spell_block
    };
    let spell_suppression = store
        .calc_value(s.spell_suppression, 0.0, &ctx, sink)
        .clamp(0.0, 100.0);
    let eff_spell_suppression = if store.flag(s.spell_suppression_lucky, &ctx) {
        let p = spell_suppression / 100.0;
        ((1.0 - (1.0 - p) * (1.0 - p)) * 100.0).clamp(0.0, 100.0)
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
    let taken_inc_all = store.sum(ModType::Inc, s.damage_taken, &ctx, sink);
    let taken_more_all = store.more(s.damage_taken, &ctx, sink) * fortify_mult;
    let allies = ALLIES.map(|ally| {
        let mut redirected = store.sum(ModType::Base, s.ally_redirects[ally as usize], &ctx, sink);
        if ally == Ally::Companion {
            redirected += store.sum(ModType::Base, s.companion_taken_deflected, &ctx, sink) * deflect_chance / 100.0;
        }
        let life = base.ally_lives.life(ally, redirected);
        survival::AllyPool { life, share: (redirected * ally.hit_share() / 100.0).clamp(0.0, 1.0) }
    });
    let attack_taken = (
        store.sum(ModType::Inc, s.attack_damage_taken, &ctx, sink),
        store.more(s.attack_damage_taken, &ctx, sink),
    );
    let spell_taken = (
        store.sum(ModType::Inc, s.spell_damage_taken, &ctx, sink),
        store.more(s.spell_damage_taken, &ctx, sink),
    );
    let full_suppress_hit_mult = if base.game == Game::Poe1 && spell_suppression >= 100.0 {
        1.0 - (suppression_effect / 100.0) * 0.5
    } else {
        1.0
    };
    let mut taken_mult = |type_stat: redux_mods::StatId| -> f64 {
        let inc = taken_inc_all + store.sum(ModType::Inc, type_stat, &ctx, sink);
        let more = taken_more_all * store.more(type_stat, &ctx, sink);
        let from = |(source_inc, source_more): (f64, f64)| ((1.0 + (inc + source_inc) / 100.0) * more * source_more).max(0.0);
        (from(attack_taken) + from(spell_taken)) / 2.0 * full_suppress_hit_mult
    };
    let taken_mults = [
        taken_mult(s.phys_damage_taken),
        taken_mult(s.lightning_damage_taken),
        taken_mult(s.cold_damage_taken),
        taken_mult(s.fire_damage_taken),
        if ci { 0.0 } else { taken_mult(s.chaos_damage_taken) },
    ];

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
    let es_bypass = store
        .override_val(s.es_bypass, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.es_bypass, &ctx, sink))
        .clamp(0.0, 100.0)
        / 100.0;
    let chaos_es_bypass = match base.game {
        Game::Poe1 => store
            .override_val(s.chaos_es_bypass, &ctx, sink)
            .unwrap_or_else(|| (100.0 + store.sum(ModType::Base, s.chaos_es_bypass, &ctx, sink)).max(es_bypass * 100.0))
            .clamp(0.0, 100.0)
            / 100.0,
        Game::Poe2 => store
            .override_val(s.chaos_es_bypass, &ctx, sink)
            .unwrap_or_else(|| store.sum(ModType::Base, s.chaos_es_bypass, &ctx, sink))
            .clamp(0.0, 100.0)
            / 100.0,
    };
    let sw_pct = store
        .override_val(s.sorcery_ward_pct, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.sorcery_ward_pct, &ctx, sink));
    let ceremonial = store.flag(s.ceremonial_ablution, &ctx);
    let sorcery_ward = if sw_pct > 0.0 {
        ((armour + evasion) * sw_pct / 100.0).floor()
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
    let guard_limit = match base.game {
        Game::Poe1 => store.sum(ModType::Base, s.guard_absorb_limit, &ctx, sink).max(0.0),
        Game::Poe2 => {
            let cap = 2.0 * if store.flag(s.guard_max_from_es, &ctx) { energy_shield } else { life };
            store.highest(s.guard_absorb_limit, &ctx).min(cap)
        }
    };
    let guard_rate = store
        .override_val(s.guard_absorb_rate, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.guard_absorb_rate, &ctx, sink))
        .clamp(0.0, 100.0)
        / 100.0;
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
    let malediction_less = if store.flag(s.enemy_malediction, &ctx) { 10.0 } else { 0.0 };
    let maddening_less = if store.flag(s.enemy_maddening_presence, &ctx) { 10.0 } else { 0.0 };
    let configured_sap = if ctx.condition(conds.enemy_sapped) { base.combat.enemy_sap_effect } else { 0.0 };
    let ground_sap = store.sum(ModType::Base, s.sap_base, &ctx, sink)
        * (1.0 + store.sum(ModType::Inc, s.enemy_sap_effect, &ctx, sink) / 100.0);
    let sap = configured_sap.max(ground_sap).min(20.0).floor();
    let mut ailment_damage_mult = (1.0 - sap / 100.0) * if base.combat.enemy_debilitated { 0.9 } else { 1.0 };
    if ctx.condition(conds.enemy_chilled) && store.flag(s.chill_less_damage_dealt, &ctx) {
        let chill = match base.game {
            Game::Poe2 if base.combat.enemy_chill_effect <= 0.0 => 15.0,
            _ => base.combat.enemy_chill_effect.floor(),
        };
        ailment_damage_mult *= 1.0 - chill / 200.0;
    }
    let intimidated_less = if base.game == Game::Poe2 && ctx.condition(conds.enemy_intimidated) { 10.0 } else { 0.0 };
    let mut enemy_damage_mult = |stats: &[redux_mods::StatId]| -> f64 {
        let mut inc = -malediction_less - maddening_less - intimidated_less;
        let mut more = ailment_damage_mult;
        for &stat in stats {
            inc += store.sum(ModType::Inc, stat, &ctx, sink);
            more *= store.more(stat, &ctx, sink);
        }
        ((1.0 + inc / 100.0) * more).max(0.0)
    };
    let enemy_phys_mult = enemy_damage_mult(&[s.enemy_damage, s.enemy_phys_damage]);
    let enemy_ele_mult = enemy_damage_mult(&[s.enemy_damage, s.enemy_ele_damage]);
    let enemy_chaos_mult = enemy_damage_mult(&[s.enemy_damage]);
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

    let avg_evade_not_hit = match base.game {
        Game::Poe1 => evade_frac * 0.5,
        Game::Poe2 => evade_frac,
    };
    let enemy_crit_inc = store.sum(ModType::Inc, s.enemy_crit_inc, &ctx, sink);
    let enemy_crit_chance =
        (base.enemy.crit_chance * (1.0 + enemy_crit_inc / 100.0) * (1.0 - avg_evade_not_hit)).clamp(0.0, 100.0);
    let crit_reduction = store.sum(ModType::Base, s.reduce_crit_damage, &ctx, sink).min(100.0);
    let enemy_crit_effect =
        1.0 + (enemy_crit_chance / 100.0) * (base.enemy.crit_damage / 100.0) * (1.0 - crit_reduction / 100.0);
    let crit_share = 1.0 - (1.0 - enemy_crit_chance / 100.0) / enemy_crit_effect;

    let mut armour_defence = store.highest(s.armour_defence, &ctx);
    let crit_defence = store.highest(s.armour_defence_crits, &ctx);
    if crit_defence > armour_defence {
        armour_defence += (crit_defence - armour_defence) * crit_share;
    }
    let defended_armour = armour * (1.0 + armour_defence / 100.0);
    let armour_chaos_pct = store.sum(ModType::Base, s.armour_applies_to_chaos_pct, &ctx, sink) / 100.0;
    let armour_shares = [
        if transcendence { 0.0 } else { 1.0 },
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

    let reduction_max = store
        .override_val(s.damage_reduction_max, &ctx, sink)
        .unwrap_or(90.0)
        / 100.0;
    let hit_pdr = flat_pdr + store.sum(ModType::Base, s.phys_reduction_when_hit, &ctx, sink) / 100.0;
    let reductions = [hit_pdr, ele_dr, ele_dr, ele_dr, 0.0].map(|r| r.clamp(0.0, reduction_max));

    let resist_mult = |resist: f64, pen: f64| {
        let after = match base.game {
            Game::Poe2 if resist > 0.0 => (resist - pen).max(0.0),
            Game::Poe2 => resist,
            Game::Poe1 => resist - pen,
        };
        1.0 - after / 100.0
    };
    let resist_mults = [
        1.0,
        resist_mult(lightning_resist, base.enemy.lightning_pen),
        resist_mult(cold_resist, base.enemy.cold_pen),
        resist_mult(fire_resist, base.enemy.fire_pen),
        if ci { 0.0 } else { resist_mult(chaos_resist, 0.0) },
    ];

    let flat_all = store.sum(ModType::Base, s.damage_taken, &ctx, sink)
        + store.sum(ModType::Base, s.flat_taken_spells, &ctx, sink) / 2.0;
    let mut flats = [
        s.phys_damage_taken,
        s.lightning_damage_taken,
        s.cold_damage_taken,
        s.fire_damage_taken,
        s.chaos_damage_taken,
    ]
    .map(|stat| flat_all + store.sum(ModType::Base, stat, &ctx, sink));
    flats[survival::PHYSICAL] += store.sum(ModType::Base, s.flat_taken_attacks, &ctx, sink) / 2.0
        + store.sum(ModType::Base, s.flat_taken_projectiles, &ctx, sink) / 4.0;

    let enemy = &base.enemy;
    let enemy_damage_in = [
        enemy.phys_damage,
        enemy.lightning_damage,
        enemy.cold_damage,
        enemy.fire_damage,
        enemy.chaos_damage,
    ];
    let total_enemy_dmg_in = enemy_damage_in.iter().sum::<f64>().max(1.0);
    let unlucky = store.sum(ModType::Base, s.enemy_unlucky_damage, &ctx, sink).min(100.0);
    let hit_weight = enemy_crit_effect * (1.0 - unlucky / 100.0 * 0.2 / 3.0);
    let enemy_mults = [enemy_phys_mult, enemy_ele_mult, enemy_ele_mult, enemy_ele_mult, enemy_chaos_mult];
    let mana_shares = [0.0, light_mom_extra, cold_mom_extra, fire_mom_extra, chaos_mom_extra]
        .map(|extra: f64| (mom_pct + extra).clamp(0.0, 100.0) / 100.0);
    let bypasses = [es_bypass, es_bypass, es_bypass, es_bypass, chaos_es_bypass];
    let incoming = |weight: f64| {
        std::array::from_fn(|i| survival::IncomingType {
            enemy_damage: enemy_damage_in[i] * weight,
            enemy_mult: enemy_mults[i],
            taken_as: taken_as[i],
            resist_mult: resist_mults[i],
            reduction: reductions[i],
            reduction_max,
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
        types: incoming(hit_weight),
        life,
        life_unreserved,
        life_recoverable,
        loss_prevented: life_loss_prevented / 100.0,
        loss_prevented_below_half: life_loss_below_half / 100.0,
        mana: mana_unreserved,
        energy_shield,
        ward,
        ward_bypass: store.sum(ModType::Base, s.ward_bypass, &ctx, sink) / 100.0,
        ward_keep_chance: (store.sum(ModType::Base, s.ward_keep, &ctx, sink) / 100.0).min(1.0),
        es_protects_mana: eldritch_battery && base.game == Game::Poe1,
        eternal_life,
        mana_before_life: store.flag(s.mana_before_life, &ctx),
        chaos_doubles_es: base.game == Game::Poe2 && !store.flag(s.chaos_not_double_es, &ctx),
        shared_aegis,
        elemental_aegis: ele_aegis,
        guard: guard_limit,
        guard_rate: if guard_limit > 0.0 { guard_rate } else { 0.0 },
        recoups: store.sum(ModType::Base, s.any_recoup, &ctx, sink) + store.sum(ModType::Base, s.life_recoup, &ctx, sink) > 0.0,
        allies,
    };
    let phys_max_hit = pools.max_hit(survival::PHYSICAL);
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
    let avg_block_frac = match base.game {
        Game::Poe1 => (block_chance + projectile_block_chance + spell_block_chance * 2.0) / 400.0,
        Game::Poe2 => block_chance / 100.0,
    };
    let block_effect = 1.0 - avg_block_frac * (block_mit_pct / 100.0);
    let suppress_frac = if base.game == Game::Poe1 && spell_suppression >= 100.0 {
        0.0
    } else {
        (eff_spell_suppression / 100.0) * 0.5
    };
    let suppression_effect = 1.0 - suppress_frac * (suppression_effect / 100.0);
    let deflect_effect_mult = if base.game == Game::Poe2 && deflect_chance > 0.0 {
        1.0 - (deflect_chance * deflect_effect) / 10_000.0
    } else {
        1.0
    };
    let avoid_projectiles = store.sum(ModType::Base, s.avoid_projectiles, &ctx, sink).clamp(0.0, 75.0);
    let avoid_types = [s.avoid_phys, s.avoid_lightning, s.avoid_cold, s.avoid_fire, s.avoid_chaos]
        .map(|stat| store.sum(ModType::Base, stat, &ctx, sink).clamp(0.0, 75.0));
    let typed_avoidance = avoid_types.iter().any(|&chance| chance > 0.0);
    let configured = pools.configured_hit();
    let mitigated: [f64; survival::DAMAGE_TYPES] = std::array::from_fn(|i| {
        let avoided = if typed_avoidance { (avoid_types[i] + avoid_projectiles / 2.0).min(75.0) } else { 0.0 };
        configured[i] * block_effect * suppression_effect * deflect_effect_mult * (1.0 - avoided / 100.0)
    });
    let gain = if base.combat.disable_ehp_gain_on_block {
        None
    } else {
        let half_suppress = eff_spell_suppression / 200.0;
        let life_gains = !store.flag(s.no_life_outside_leech, &ctx);
        let life_on_block = store.sum(ModType::Base, s.life_on_block, &ctx, sink)
            + life * store.sum(ModType::Base, s.life_on_block_pct, &ctx, sink) / 100.0;
        let life_on_suppress = store.sum(ModType::Base, s.life_on_suppress, &ctx, sink);
        let es_on_block = store.sum(ModType::Base, s.es_on_block, &ctx, sink)
            + store.sum(ModType::Base, s.es_on_spell_block, &ctx, sink) / 2.0
            + energy_shield * store.sum(ModType::Base, s.es_on_block_pct, &ctx, sink) / 100.0
            + armour * store.sum(ModType::Base, s.es_on_block_armour_pct, &ctx, sink) / 100.0;
        let gain = survival::GainWhenHit {
            life: if life_gains { life_on_block * avg_block_frac + life_on_suppress * half_suppress } else { 0.0 },
            mana: store.sum(ModType::Base, s.mana_on_block, &ctx, sink) * avg_block_frac,
            energy_shield: es_on_block * avg_block_frac
                + store.sum(ModType::Base, s.es_on_suppress, &ctx, sink) * half_suppress,
            missing_life: store.sum(ModType::Base, s.missing_life_before_hit, &ctx, sink) / 100.0,
            missing_mana: store.sum(ModType::Base, s.missing_mana_before_hit, &ctx, sink) / 100.0,
        };
        let survives_one = base.game == Game::Poe2 || pools.hits_to_die(&configured, None) > 1.0;
        survives_one.then_some(gain)
    };
    let num_mitigated_hits = pools.hits_to_die(&mitigated, gain);

    let atk_dodge = store.sum(ModType::Base, s.attack_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let spl_dodge = store.sum(ModType::Base, s.spell_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let elusive_effect = {
        let mut inc = store.sum(ModType::Inc, s.elusive_effect, &ctx, sink)
            + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink)
            + store.highest(s.elusive_effect, &ctx);
        if store.flag(s.supported_by_nightblade, &ctx) {
            inc += store.sum(ModType::Inc, s.nightblade_elusive_effect, &ctx, sink);
        }
        let start = (1.0 + inc / 100.0).max(0.0)
            * store.more(s.elusive_effect, &ctx, sink)
            * store.more(s.buff_effect_on_self, &ctx, sink);
        let lowest = store.override_val(s.elusive_effect_min, &ctx, sink).unwrap_or(0.0) / 100.0;
        let rise_time = store.sum(ModType::Base, s.elusive_rise_time, &ctx, sink);
        if rise_time > 0.0 {
            let rate = 0.2 / (1.0 + store.sum(ModType::Inc, s.elusive_loss_slower, &ctx, sink) / 100.0);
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
    let spell_evade = if base.game == Game::Poe2 { evade_frac } else { 0.0 };
    let attack_through = (1.0 - evade_frac) * (1.0 - atk_dodge);
    let spell_through = (1.0 - spell_evade) * (1.0 - spl_dodge);
    let hit_through_prob =
        ((attack_through + spell_through) / 2.0 * (1.0 - avoid_projectile / 2.0) * (1.0 - avoid_all)).max(1e-6);
    let total_num_hits = num_mitigated_hits / hit_through_prob;
    let total_ehp = (total_num_hits * total_enemy_dmg_in).round();

    let avoid_chill = store.sum(ModType::Base, s.avoid_chill, &ctx, sink)
        + store.sum(ModType::Base, s.avoid_elemental_ailments, &ctx, sink)
        + if store.flag(s.suppression_avoids_ailments, &ctx) { spell_suppression / 2.0 } else { 0.0 };
    let chill_avoided = base.game == Game::Poe1 && (avoid_chill >= 100.0 || store.flag(s.chill_immune, &ctx));
    let chill_action_speed = base.combat.self_chill.filter(|_| !chill_avoided).map_or(0.0, |chill| {
        let effect = (1.0 + store.sum(ModType::Inc, s.self_chill_effect, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.self_chill_effect, &ctx, sink);
        let max = store.override_val(s.chill_max, &ctx, sink).unwrap_or(30.0);
        let slow = (chill * effect).floor().min(max);
        if store.flag(s.self_chill_reversed, &ctx) { slow } else { -slow }
    });
    let action_speed_inc = store.sum(ModType::Inc, s.action_speed, &ctx, sink)
        + chill_action_speed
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
    let ms_inc =
        store.sum(ModType::Inc, s.movement_speed, &ctx, sink) + onslaught_ms + adr_ms + tailwind_ms + elusive_ms + surge_ms;
    let ms_more = store.more(s.movement_speed, &ctx, sink);
    let movement_penalty =
        if base.ignores_movement_penalty.is_some_and(|c| ctx.condition(c)) { 0.0 } else { base.movement_penalty };
    let movement_speed_mod = match base.game {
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
    let use_energy_blade = skill.is_attack && eb_max > 0.0;
    let eb_mult = if use_energy_blade {
        store.more(s.energy_blade_damage, &ctx, sink) * eff
    } else {
        0.0
    };
    let spell_blade_mult = if eb_max > 0.0 && skill.energy_blade_share > 0.0 {
        store.more(s.energy_blade_damage, &ctx, sink) * skill.energy_blade_share
    } else {
        0.0
    };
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
        let lo = (base_min + store.sum(ModType::Base, min_stat, &ctx, sink) * eff) * min_dmg_more;
        let hi = (base_max + store.sum(ModType::Base, max_stat, &ctx, sink) * eff) * max_dmg_more;
        let types = [s.phys_min, s.lightning_min, s.cold_min, s.fire_min, s.chaos_min];
        if let Some(i) = types.iter().position(|t| *t == min_stat) {
            spreads[i] = (hi - lo).max(0.0) * 0.5;
        }
        ((lo + hi) * 0.5).max(0.0)
    };
    let weapon_acc_phys = if skill.is_attack && skill.weapon_accuracy_flat > 0.0 {
        let pct = store.sum(ModType::Base, s.weapon_acc_as_phys_pct, &ctx, sink);
        if pct > 0.0 {
            (skill.weapon_accuracy_flat * pct / 100.0).floor() * eff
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
            (energy_shield * pct / 100.0).floor() * eff
        } else {
            0.0
        }
    } else {
        0.0
    };
    let (raw_phys, raw_fire, raw_cold, raw_light, raw_chaos) = if use_energy_blade {
        (
            add_avg(s.phys_min, s.phys_max, 0.0, 0.0, sink),
            add_avg(s.fire_min, s.fire_max, 0.0, 0.0, sink),
            add_avg(s.cold_min, s.cold_max, 0.0, 0.0, sink),
            add_avg(s.lightning_min, s.lightning_max, eb_min * eb_mult, eb_max * eb_mult, sink),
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
            add_avg(s.fire_min, s.fire_max, skill.base_fire_min, skill.base_fire_max, sink),
            add_avg(s.cold_min, s.cold_max, skill.base_cold_min, skill.base_cold_max, sink),
            add_avg(
                s.lightning_min,
                s.lightning_max,
                skill.base_lightning_min + eb_min * spell_blade_mult,
                skill.base_lightning_max + ephem_light_max + eb_max * spell_blade_mult,
                sink,
            ),
            add_avg(
                s.chaos_min,
                s.chaos_max,
                skill.base_chaos_min + mana_chaos_min,
                skill.base_chaos_max + mana_chaos_max,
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
    let repeat_speed_more = skill.repeat_strikes.map_or(1.0, |repeat| {
        let consumed = ctx.stat_value(s.mult_removable_power) * ctx.stat_value(s.consumed_power_charge_effect) / 100.0;
        let strikes = repeat.base + repeat.per_power_charge * consumed;
        if strikes > 1.0 { strikes / (1.0 + (strikes - 1.0) / (1.0 + repeat.more_speed / 100.0)) } else { 1.0 }
    });
    let fort_atk_spd_inc = if skill.is_attack {
        fort_above_20 * store.sum(ModType::Base, s.atk_speed_per_fort_above_20, &ctx, sink)
    } else {
        0.0
    };
    let minion_spd_inc = if skill.is_attack && store.flag(s.minion_speed_applies_to_player, &ctx) {
        store.sum(ModType::Inc, s.minion_speed, &ctx, sink)
    } else {
        0.0
    };
    let sands_of_time_inc = if store.flag(s.sands_of_time, &ctx) {
        let effect = 1.0 + store.sum(ModType::Inc, s.buff_effect_on_self, &ctx, sink) / 100.0;
        (base.combat.sands_of_time_speed * effect).floor()
    } else {
        0.0
    };
    let mut speed_inc = store.sum(ModType::Inc, s.speed, &ctx, sink)
        + fort_atk_spd_inc
        + sands_of_time_inc
        + minion_spd_inc
        + if has_onslaught {
            (20.0 * onslaught_scale).floor()
        } else {
            0.0
        }
        + if has_adrenaline { 25.0 } else { 0.0 }
        + tailwind_stacks * 3.0;
    let buffed_cast_speed = if has_onslaught { (20.0 * onslaught_scale).floor() } else { 0.0 }
        + if has_adrenaline { 25.0 } else { 0.0 }
        + match base.game {
            Game::Poe1 => frenzy_charges * 4.0 + if has_arcane_surge { arcane_surge_cast_speed } else { 0.0 },
            Game::Poe2 => 0.0,
        };
    let follows_own_action_speed = !skill.flags.contains(ModFlags::TOTEM);
    let own_action_speed = if follows_own_action_speed { action_speed_mult } else { 1.0 };
    let mut speed_more = store.more(s.speed, &ctx, sink);
    if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        speed_inc += frenzy_charges * 4.0;
    }
    if has_arcane_surge && skill.is_spell {
        match base.game {
            Game::Poe1 => speed_inc += arcane_surge_cast_speed,
            Game::Poe2 => speed_inc += arcane_surge_cast_speed,
        }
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
    if base.game == Game::Poe1 && base.combat.dual_wielding && skill.is_attack {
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
    let raw_speed = if let Some(tr) = skill.trigger_rate {
        tr
    } else if skill.flags.contains(ModFlags::TRAP) {
        let t_inc = store.sum(ModType::Inc, s.trap_throwing_speed, &ctx, sink);
        let t_more = store.more(s.trap_throwing_speed, &ctx, sink) * action_speed_mult;
        let speed = (skill.base_speed * (1.0 + t_inc / 100.0).max(0.0) * t_more).clamp(0.05, SERVER_TICK_RATE);
        speed * thrown_per_use(&store, s.trap_throw_count, skill.cooldown, &ctx)
    } else if skill.flags.contains(ModFlags::MINE) {
        let m_inc = store.sum(ModType::Inc, s.mine_laying_speed, &ctx, sink);
        let m_more = store.more(s.mine_laying_speed, &ctx, sink) * action_speed_mult;
        let count = thrown_per_use(&store, s.mine_throw_count, skill.cooldown, &ctx);
        let speed = skill.base_speed * (1.0 + m_inc / 100.0).max(0.0) * m_more / (1.0 + (count - 1.0).max(0.0) * 0.1);
        speed.clamp(0.05, SERVER_TICK_RATE) * count
    } else {
        let sk_speed = if use_energy_blade {
            skill.energy_blade_speed
        } else {
            skill.base_speed
        };
        let speed_mult = (1.0 + speed_inc / 100.0).max(0.0) * speed_more * whole_percent(eviscerate_speed_more * repeat_speed_more);
        let added_time = store.sum(ModType::Base, s.total_attack_time, &ctx, sink)
            + store.sum(ModType::Base, s.total_cast_time, &ctx, sink);
        let use_time = 1.0 / (sk_speed * whole_percent(speed_mult)).max(1e-9) + added_time;
        (own_action_speed / use_time.max(1e-9) / sequential_time).max(0.05)
    };
    let base_eff_speed = if skill.cooldown > 0.0
        && !skill.show_average
    {
        let cdr_inc = store.sum(ModType::Inc, s.cooldown_recovery, &ctx, sink)
            + if skill.is_grenade {
                store.sum(ModType::Inc, s.grenade_cdr, &ctx, sink)
            } else {
                0.0
            };
        let recovery = (1.0 + cdr_inc / 100.0) * store.more(s.cooldown_recovery, &ctx, sink);
        let mut cooldown = skill.cooldown / recovery.max(0.05);
        if skill.stored_uses + store.sum(ModType::Base, s.additional_cooldown_uses, &ctx, sink) <= 1.0 {
            cooldown = (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
        }
        let repeats = 1.0 + store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0);
        raw_speed.min(repeats / cooldown.max(0.033))
    } else {
        raw_speed
    };
    let speed = if skill.crossbow_reload_time > 0.0 {
        let bolt_count = (skill.crossbow_bolt_count
            + store.sum(ModType::Base, s.crossbow_bolt_count, &ctx, sink))
        .max(1.0)
        .floor();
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
        for (stat, seconds) in [(s.bolts_past_four_seconds, 4.0), (s.bolts_past_eight_seconds, 8.0)] {
            if ctx.stat_value_opt(stat).is_none() {
                ctx.set_stat_value(stat, bolts_per_second * seconds);
            }
        }
        1.0 / (1.0 / base_eff_speed.max(0.05) + reload_per_bolt)
    } else {
        base_eff_speed
    };
    ctx.set_condition(conds.long_attack_time, base.game == Game::Poe1 && skill.is_attack && speed < 1.0);
    let hit_interval = skill.hit_interval.max(skill.min_hit_interval);
    let hit_chance = if !skill.is_attack || skill.no_hit_damage || resolute_technique || store.flag(s.cannot_be_evaded, &ctx) {
        1.0
    } else {
        let scale = (1.0 + store.sum(ModType::Inc, s.hit_chance_mod, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.hit_chance_mod, &ctx, sink);
        let versus_enemy = accuracy_versus_enemy(&store, &s, acc_base, &ctx, sink);
        (r.hit_chance(versus_enemy, enemy_evasion) * scale).min(1.0)
    };
    let fuse_explosion_time = skill.fuse_limit.map(|limit| {
        let duration = skill.base_duration
            * (1.0 + store.sum(ModType::Inc, s.duration, &ctx, sink) / 100.0).max(0.0)
            * store.more(s.duration, &ctx, sink);
        let totems = if skill.flags.contains(ModFlags::TOTEM) { ctx.stat_value(s.totems_summoned) } else { 1.0 };
        let rate = hit_chance * speed * totems;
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
        if store.flag(s.use_max_unleash, &ctx) {
            (1.0 + count * damage, Some((interval * count).max(casts)))
        } else {
            (1.0 + damage / interval / casts.max(1e-9), None)
        }
    });
    let hit_rate_for_dps = if let Some((_, Some(time))) = seals {
        1.0 / time
    } else if let Some(time) = fuse_explosion_time {
        1.0 / time.max(1e-9)
    } else if let Some(cadence) = skill.cadence {
        match cadence {
            HitCadence::Fixed(time) => 1.0 / time,
            HitCadence::HitRate(time) => {
                let inc = speed_inc + store.sum(ModType::Inc, s.hit_rate, &ctx, sink);
                (1.0 + inc / 100.0).max(0.0) * store.more(s.hit_rate, &ctx, sink) / time
            }
            HitCadence::Scaled(time) => {
                (1.0 + store.sum(ModType::Inc, s.skill_cadence, &ctx, sink) / 100.0).max(0.0) / time
            }
            HitCadence::Casts(casts) => speed / casts,
        }
    } else if hit_interval > 0.0 {
        1.0 / hit_interval
    } else if skill.is_brand && skill.brand_base_freq > 0.0 {
        let b_inc = speed_inc + store.sum(ModType::Inc, s.brand_activation_freq, &ctx, sink);
        let b_more = store.more(s.brand_activation_freq, &ctx, sink);
        ((1.0 / skill.brand_base_freq) * (1.0 + b_inc / 100.0).max(0.05) * b_more).max(0.05)
    } else if skill.min_channel_time > 0.0 && skill.is_channeled {
        1.0 / skill.min_channel_time.max(1.0 / speed.max(0.05))
    } else {
        speed
    };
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
    {
        let beam_chains = if skill.flags.contains(ModFlags::PROJECTILE) {
            0.0
        } else {
            store.sum(ModType::Base, s.beam_chain_count_max, &ctx, sink)
        };
        let from_projectiles = if base.game == Game::Poe1 { extra_projectiles } else { 0.0 };
        let chains = store.sum(ModType::Base, s.chain_count_max, &ctx, sink) + beam_chains + from_projectiles;
        let chains = (chains * store.more(s.chain_count_max, &ctx, sink)).max(0.0);
        let chained = ctx.stat_value(s.chained_count).min(chains);
        ctx.set_stat_value(s.chained_count, chained);
        ctx.set_stat_value(s.chain_remaining, chains - chained);
    }
    let chain_hits = if skill.dps_per_chain {
        let chains = store.sum(ModType::Base, s.chain_count_max, &ctx, sink) + extra_projectiles;
        1.0 + chains * store.more(s.chain_count_max, &ctx, sink)
    } else {
        1.0
    };
    let (projectile_hits, projectile_more) = match skill.projectile_rule {
        ProjectileRule::None => (1.0, 1.0),
        ProjectileRule::AllHit => (projectiles, 1.0),
        ProjectileRule::AllHitPlusOne => (projectiles + 1.0, 1.0),
        ProjectileRule::Overlapping(overlap) => (projectiles.min(overlap), 1.0),
        ProjectileRule::Fusillade { more_per_previous, delay, hover } => {
            const SERVER_TICK: f64 = 0.033;
            let cycle = (hover + delay * (projectiles - 1.0)) * skill_duration_mod;
            let max_rate = 1.0 / ((cycle / SERVER_TICK).ceil() * SERVER_TICK).max(SERVER_TICK);
            (
                projectiles * (max_rate / speed.max(0.05)).min(1.0),
                1.0 + more_per_previous * (projectiles - 1.0) / 200.0,
            )
        }
    };
    let projectile_hits = sequential_shots.unwrap_or(projectile_hits);
    let whole_ticks = |t: SkillTicks| (t.duration * skill_duration_mod / t.period + 0.001).floor();
    let summoned_copies = {
        let base_sum = |stat, sink: &mut B| store.sum(ModType::Base, stat, &ctx, sink);
        let follows_attack_speed =
            fuse_explosion_time.is_none() && !matches!(skill.cadence, Some(HitCadence::Fixed(_) | HitCadence::Scaled(_)));
        let archer_rate =
            if follows_attack_speed { 1.0 + base_sum(s.mirage_archer_less_speed, sink) / 100.0 } else { 1.0 };
        let archers = base_sum(s.mirage_archer_count, sink) * archer_rate;
        let archer_damage = base_sum(s.mirage_archer_less_damage, sink);
        let wisp_damage = base_sum(s.sacred_wisps_less_damage, sink);
        let wisp_attack_chance = if base.enemy.is_boss { 0.5 } else { 0.25 };
        let wisps = (2.0 + base_sum(s.sacred_wisps_count, sink)) * wisp_attack_chance;
        [(archer_damage, archers), (wisp_damage, wisps)]
            .into_iter()
            .filter(|(less, _)| *less != 0.0)
            .map(|(less, copies)| copies * (1.0 + less / 100.0).max(0.0))
            .sum::<f64>()
    };
    let mirage_rate = skill.mirage_cooldown.map_or(1.0, |cooldown| 1.0 / cooldown.max(1.0 / speed.max(0.05)));
    let skill_dps_mult =
        (1.0 + summoned_copies) * seals.filter(|_| base.game == Game::Poe1).map_or(skill.dps_multiplier, |(mult, _)| mult) * mirage_rate * skill.mirage_count * chain_hits * projectile_hits * skill.ticks.map_or(1.0, |t| 1.0 + whole_ticks(t));
    let ember_more = skill.embers.map_or(1.0, |(count, per_previous)| {
        1.0 + per_previous * ((count + projectiles - 1.0).floor().max(1.0) - 1.0) / 200.0
    });
    let casts = speed / (1.0 + store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0));
    let pact_more = base.reservation.pacts.iter().find(|p| skill.pact == Some(p.kind)).map_or(1.0, |p| {
        let cast_rate = p.base_cast_rate
            * (1.0 + (p.cast_speed_inc + buffed_cast_speed) / 100.0).max(0.0)
            * p.cast_speed_more
            * action_speed_mult;
        let cycle = p.cooldown + 1.0 / cast_rate.clamp(0.05, SERVER_TICK_RATE);
        let uptime = (p.empowers / casts.max(0.05) / cycle).min(1.0) * p.stored_uses;
        1.0 + p.damage_more * uptime.min(1.0) / 100.0
    });
    let skill_rule_more = projectile_more
        * ember_more
        * pact_more
        * skill
            .ramping_jumps
            .map_or(1.0, |(t, pct)| (pct * whole_ticks(t) / 100.0).max(1.0));
    let warcry_uptime = |warcry: &crate::skill_eval::EmpoweringWarcry, required: ModFlags| {
        if warcry.gain <= 0.0 || skill.is_triggered || !skill.flags.contains(required) {
            return 0.0;
        }
        let cycle = (warcry.cooldown + warcry.cast_time / action_speed_mult).max(0.01);
        if skill.warcry_max {
            return 1.0;
        }
        ((warcry.empowers / speed.max(0.05) / cycle).min(1.0) * warcry.stored_uses).min(1.0)
    };
    let infernal = &base.reservation.infernal_cry;
    let whispers = &base.reservation.whispers_of_the_damned;
    let infernal_uptime = warcry_uptime(infernal, ModFlags::MELEE);
    let whispers_uptime = warcry_uptime(whispers, ModFlags::ATTACK);
    let empowered_uptime = infernal_uptime.max(whispers_uptime);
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

    let block_extra_fire =
        block_chance * store.sum(ModType::Base, s.all_as_extra_fire_per_block, &ctx, sink) / 100.0;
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
        DamageConversion::new(base.game, &store, &s, &ctx, &extras, sink)
    };
    let raw = [raw_phys, raw_light, raw_cold, raw_fire, raw_chaos];

    let frenzy_more = if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        1.0 + 0.04 * frenzy_charges
    } else {
        1.0
    };
    let rage_affects_skill = if store.flag(s.rage_spell_damage, &ctx) { skill.is_spell } else { skill.is_attack };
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
    let repeat_count = store.sum(ModType::Base, s.repeat_count, &ctx, sink).max(0.0);
    let repeat_avg_more = if repeat_count >= 1.0 {
        let r1 = store.more(s.repeat_one_dmg, &ctx, sink);
        let r2 = store.more(s.repeat_two_dmg, &ctx, sink);
        let r3 = store.more(s.repeat_three_dmg, &ctx, sink);
        let n = repeat_count.round() as u32;
        let listed = match n {
            1 => (1.0 + r1) / 2.0,
            2 => (1.0 + r1 + r2) / 3.0,
            _ => (1.0 + r1 + r2 + r3) / 4.0,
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
        listed * growing * (1.0 + (last - 1.0) / total)
    } else {
        1.0
    };
    let adr_dmg_inc = if has_adrenaline { 100.0 } else { 0.0 };

    let spell_to_atk = (skill.is_attack && store.flag(s.spell_damage_applies_to_attacks, &ctx)).then(|| {
        let improved = store.highest(s.improved_spell_damage_applies_to_attacks, &ctx);
        if improved > 0.0 { improved / 100.0 } else { 1.0 }
    });
    let spell_to_atk_inc = if let Some(share) = spell_to_atk {
        let mut spell_only_ctx = ctx.clone();
        spell_only_ctx.flags = (spell_only_ctx.flags & !ModFlags::ATTACK) | ModFlags::SPELL;
        let with_spell = store.sum(ModType::Inc, s.damage, &spell_only_ctx, sink);
        let mut generic_ctx = ctx.clone();
        generic_ctx.flags &= !(ModFlags::ATTACK | ModFlags::SPELL);
        let without_spell = store.sum(ModType::Inc, s.damage, &generic_ctx, sink);
        (with_spell - without_spell).max(0.0) * share
    } else {
        0.0
    };

    let proj_speed_adds_damage = [
        (ModFlags::BOW, s.proj_speed_applies_to_bow_dmg),
        (ModFlags::PROJECTILE, s.proj_speed_applies_to_proj_dmg),
    ]
    .into_iter()
    .any(|(flag, stat)| skill.flags.contains(flag) && store.flag(stat, &ctx));
    let evasion_to_spell_inc = if skill.is_spell && store.flag(s.evasion_applies_to_spell_damage, &ctx) {
        let unflagged = redux_mods::EvalContext {
            flags: ModFlags::empty(),
            keyword_flags: redux_mods::KeywordFlags::empty(),
            ..ctx.clone()
        };
        store.sum(ModType::Inc, s.evasion, &unflagged, sink) + dex_evasion_inc
    } else {
        0.0
    };
    let proj_speed_to_bow_inc = if proj_speed_adds_damage {
        let unflagged = redux_mods::EvalContext {
            flags: ModFlags::empty(),
            keyword_flags: redux_mods::KeywordFlags::empty(),
            ..ctx.clone()
        };
        store.sum(ModType::Inc, s.projectile_speed, &unflagged, sink)
    } else {
        0.0
    };
    let bonus_ratio = store.sum(ModType::Base, s.str_bonus_ratio, &ctx, sink);
    let bonus_ratio = if bonus_ratio > 0.0 { bonus_ratio } else { r.melee_phys_inc_per_str };
    let str_bonus = ((str_val + store.sum(ModType::Base, s.dex_int_to_melee, &ctx, sink)) * bonus_ratio).floor();
    let has_iron_will = base.game == Game::Poe1 && store.flag(s.iron_will, &ctx);
    let strength_boosts_attacks = has_iron_will && spell_to_atk.is_some();
    let melee_str_phys_inc = if strength_boosts_attacks {
        0.0
    } else if skill.flags.contains(ModFlags::MELEE)
        || skill.is_attack && skill.flags.contains(ModFlags::PROJECTILE) && store.flag(s.iron_grip, &ctx)
    {
        str_bonus
    } else {
        0.0
    };

    let transfig_inc = (if skill.is_attack && store.flag(s.transfig_body, &ctx) {
        (life_inc * 0.30).floor()
    } else {
        0.0
    }) + (if store.flag(s.transfig_mind, &ctx) {
        (mana_inc * 0.30).floor()
    } else {
        0.0
    }) + (if (skill.is_spell || spell_to_atk.is_some()) && store.flag(s.transfig_soul, &ctx) {
        let own_es_inc = es_inc_global - store.sum(ModType::Inc, s.global_defences, &ctx, sink);
        (own_es_inc * 0.30).floor() * spell_to_atk.unwrap_or(1.0)
    } else {
        0.0
    });

    let can_exert = base.game == Game::Poe1
        && skill.is_attack
        && skill.flags.contains(ModFlags::MELEE)
        && !skill.is_channeled
        && !skill.is_triggered
        && !skill.flags.contains(ModFlags::TOTEM);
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
        .filter(|w| w.intimidating)
        .map(&exert_uptime)
        .fold(0.0, f64::max);
    let exerted_uptime = if skill.mirage_cooldown.is_some() { 1.0 } else { exerted_uptime };
    let (exert_inc, exert_more) = if exerted_uptime > 0.0 {
        let wc: f64 = warcries.iter().map(&exert_uptime).sum();
        let inc = store.sum(ModType::Inc, s.exert_increase, &ctx, sink);
        let scaled = |more: f64| 1.0 + (more - 1.0) * exerted_uptime;
        let m_base = scaled(store.more(s.exert_increase, &ctx, sink))
            * scaled(store.more(s.exert_attack_increase, &ctx, sink));
        let oe_per = (store.more(s.overexertion_more, &ctx, sink) - 1.0) * 100.0;
        let ec_per = (store.more(s.echoes_exert_more, &ctx, sink) - 1.0) * 100.0;
        let m_oe = if oe_per > 0.0 { 1.0 + (oe_per * wc) / 100.0 } else { 1.0 };
        let m_ec = if ec_per > 0.0 { 1.0 + (ec_per * wc) / 100.0 } else { 1.0 };
        (inc * exerted_uptime, m_base * m_oe * m_ec)
    } else {
        (0.0, 1.0)
    };
    let rallying_more: f64 = warcries
        .iter()
        .find(|w| w.rallying_pct_per_ally > 0.0)
        .map_or(1.0, |w| 1.0 + base.combat.nearby_allies.min(5.0) * w.rallying_pct_per_ally / 100.0 * exert_uptime(w));
    let fist_of_war_pct = store.sum(ModType::Base, s.fist_of_war_more, &ctx, sink);
    let fist_of_war_cooldown = store.sum(ModType::Base, s.fist_of_war_cooldown, &ctx, sink);
    let fist_of_war_more = if base.game == Game::Poe1 && skill.is_slam && fist_of_war_cooldown > 0.0 {
        let uptime = if skill.warcry_max { 1.0 } else { (1.0 / speed.max(0.05) / fist_of_war_cooldown).min(1.0) };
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
            || (skill.ancestors_copy && store.flag(s.every_second_strike_boosted, &ctx));
        let paced = (rate / speed.max(0.05)).min(1.0);
        (paced + if every_second { 0.5 } else { 0.0 }).min(1.0)
    } else {
        0.0
    };
    let boost_effect = 1.0 + store.sum(ModType::Base, s.ancestral_boost_effect, &ctx, sink);
    let ancestral_boost_more = if skill.is_strike { 1.0 } else { 1.0 + 0.30 * boost_effect * boost_uptime };
    let ancestor_hits = if skill.ancestors_copy { 2.0 * boost_uptime } else { 0.0 };
    let empowered_uptime = empowered_uptime.max(boost_uptime);
    let (boost_uptime, empowered_uptime) =
        if pass.is_ancestor() { (1.0, 1.0) } else { (boost_uptime, empowered_uptime) };
    let boosted_inc = if boost_uptime > 0.0 {
        let attack_inc = store.sum(ModType::Inc, s.ancestral_boost_damage, &ctx, sink);
        let boosted_only = match base.boosted {
            Some(cond) if !ctx.condition(cond) => {
                let mut boosted_ctx = ctx.clone();
                boosted_ctx.set_condition(cond, true);
                store.sum(ModType::Inc, s.damage, &boosted_ctx, sink) - store.sum(ModType::Inc, s.damage, &ctx, sink)
            }
            _ => 0.0,
        };
        (attack_inc + boosted_only) * boost_uptime
    } else {
        0.0
    };
    if let Some(cond) = base.empowered.filter(|_| skill.is_attack && boost_uptime > 0.0) {
        ctx.set_condition(cond, true);
    }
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
        1.30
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
    let ruthless_hit_pct = store.sum(ModType::Base, s.ruthless_hit_more, &ctx, sink);
    let ruthless_hit_more = if ruthless_hit_pct > 0.0 {
        1.0 + (ruthless_hit_pct / 100.0) / 3.0
    } else {
        1.0
    };
    let eviscerate_dmg_more = if eviscerate_strikes > 1.0 {
        1.0 + (eviscerate_strikes - 1.0) * 0.025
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
    let gen_more = store.more_with(s.damage, &ctx, skill_more, character_more, sink)
        * ruthless_hit_more
        * rallying_more
        * fist_of_war_more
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

    let guaranteed_shock = if base.game == Game::Poe1 {
        let effect = 1.0 + store.sum(ModType::Inc, s.enemy_shock_effect, &ailment_ctx, sink) / 100.0;
        let from_hits = store.largest_base(s.shock_base, &ctx) * effect;
        from_hits.max(store.largest_base(s.shock_override, &ctx))
    } else {
        0.0
    };
    let minimum_shock = if ctx.condition(conds.enemy_shocked) {
        let effect = 1.0 + store.sum(ModType::Inc, s.enemy_shock_effect, &ailment_ctx, sink) / 100.0;
        store.sum(ModType::Base, s.shock_minimum, &ctx, sink) * effect
    } else {
        0.0
    };
    let guaranteed_shock = guaranteed_shock.max(minimum_shock);
    let shock_inc = if guaranteed_shock > 0.0 {
        let max = store.override_val(s.shock_max, &ctx, sink).unwrap_or(50.0);
        let max = max + store.sum(ModType::Base, s.shock_max, &ctx, sink);
        guaranteed_shock.max(base.combat.shock_val.unwrap_or(0.0)).min(max).floor()
    } else if ctx.condition(conds.enemy_shocked) {
        base.combat.shock_val.unwrap_or(match base.game {
            Game::Poe1 => 15.0,
            Game::Poe2 => 20.0,
        })
    } else {
        0.0
    };
    let scorch = if base.game == Game::Poe1 {
        let effect = 1.0 + store.sum(ModType::Inc, s.enemy_scorch_effect, &ailment_ctx, sink) / 100.0;
        let from_hits = store.largest_base(s.scorch_base, &ctx) * effect;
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
        let inflicted = (store.largest_base(inflicted, &ctx), 0.0);
        let global_inc = generic_exposure_inc
            + match base.game {
                Game::Poe1 => store.sum(ModType::Inc, stat, &ctx, sink),
                Game::Poe2 => base
                    .mod_db
                    .slice(stat)
                    .iter()
                    .filter(|m| m.ty == ModType::Inc && !redux_mods::store::SKILL_SOURCES.contains(&m.source_id) && m.applies(&ctx))
                    .map(|m| m.value)
                    .sum(),
            };
        let can_inflict = base.game == Game::Poe2 || store.sum(ModType::Base, s.exposure_chances[i], &ctx, sink) > 0.0;
        let configured = (configured && can_inflict).then_some((config_exposure, base.reservation.config_exposure_effect[i]));
        let best = base
            .reservation
            .exposures
            .iter()
            .map(|e| (e.magnitude[i], e.effect_inc[i]))
            .chain(configured)
            .chain(std::iter::once(inflicted))
            .filter(|(magnitude, _)| *magnitude > 0.0)
            .map(|(magnitude, inc)| {
                let applied = (magnitude + extra_exposure) * (1.0 + (global_inc + inc) / 100.0) * exposure_on_self;
                if base.game == Game::Poe2 { applied.floor() } else { applied }
            })
            .fold(0.0, f64::max);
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

    let resist_or_override = |stat: redux_mods::StatId, rctx: &redux_mods::EvalContext, summed: f64, sink: &mut B| {
        let scale = (1.0 + store.sum(ModType::Inc, stat, rctx, sink) / 100.0) * store.more(stat, rctx, sink);
        store.override_val(stat, rctx, sink).unwrap_or(summed * scale.max(0.0)).max(ENEMY_RESIST_FLOOR)
    };
    let summed_enemy_fire_res = eff_enemy_fire_res;
    let own_or = |flag: redux_mods::StatId, own: f64, enemy: f64| if store.flag(flag, &ctx) { own } else { enemy };
    let eff_enemy_fire_res = resist_or_override(s.enemy_fire_resist, &ctx, eff_enemy_fire_res, sink);
    let eff_enemy_fire_res = own_or(s.enemy_fire_resist_equals_yours, fire_resist, eff_enemy_fire_res);
    let eff_enemy_fire_res = base.combat.enemy_resists[0].unwrap_or(eff_enemy_fire_res);
    let eff_enemy_cold_res = resist_or_override(s.enemy_cold_resist, &ctx, eff_enemy_cold_res, sink);
    let eff_enemy_cold_res = own_or(s.enemy_cold_resist_equals_yours, cold_resist, eff_enemy_cold_res);
    let eff_enemy_cold_res = base.combat.enemy_resists[1].unwrap_or(eff_enemy_cold_res);
    let eff_enemy_light_res = resist_or_override(s.enemy_lightning_resist, &ctx, eff_enemy_light_res, sink);
    let eff_enemy_light_res = own_or(s.enemy_lightning_resist_equals_yours, lightning_resist, eff_enemy_light_res);
    let eff_enemy_light_res = base.combat.enemy_resists[2].unwrap_or(eff_enemy_light_res);
    let eff_enemy_chaos_res = resist_or_override(s.enemy_chaos_resist, &ctx, eff_enemy_chaos_res, sink);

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
        10.0
    } else {
        0.0
    };
    let fba_inc = if base.game == Game::Poe2 && ctx.condition(conds.enemy_armour_broken) {
        let eff = (1.0 + store.sum(ModType::Inc, s.fully_broken_armour_effect, &ctx, sink) / 100.0).max(0.0);
        (20.0 * eff).floor()
    } else {
        0.0
    };
    let fba_all_hits = fba_inc > 0.0 && store.flag(s.fully_broken_armour_all_hits, &ctx);
    let chill_taken = if !ctx.condition(conds.enemy_chilled) {
        0.0
    } else if base.game == Game::Poe2 {
        let magnitude = (1.0 + store.sum(ModType::Inc, s.enemy_chill_effect, &ailment_ctx, sink) / 100.0)
            * store.more(s.enemy_chill_effect, &ailment_ctx, sink);
        (30.0 * magnitude).max(base.combat.enemy_chill_effect).clamp(0.0, 50.0).floor()
    } else {
        base.combat.enemy_chill_effect
    };
    let chill_cold_inc = if store.flag(s.chill_cold_taken, &ctx) { chill_taken } else { 0.0 };
    let consecrated_inc = (store.sum(ModType::Inc, s.enemy_consecrated_taken, &ctx, sink)
        * (1.0 + store.sum(ModType::Inc, s.consecrated_effect, &ctx, sink) / 100.0))
        .floor();
    let enemy_taken_inc_all = store.sum(ModType::Inc, s.enemy_damage_taken, &ctx, sink)
        + consecrated_inc
        + if store.flag(s.chill_all_taken, &ctx) { chill_taken } else { 0.0 }
        + enemy_proj_inc
        + enemy_trap_mine_inc
        + shock_inc
        + malediction_inc
        + unnerve_inc
        + intimidate_inc
        + if fba_all_hits { fba_inc } else { 0.0 };
    let open_weakness_more = if ctx.condition(conds.enemy_has_open_weakness) {
        1.20
    } else {
        1.0
    };
    let enemy_taken_more_all = store.more(s.enemy_damage_taken, &ctx, sink) * open_weakness_more;
    let can_wither = has_unholy_might || store.flag(s.can_wither, &ctx);
    let withered_inc = if withered_stacks > 0.0 && can_wither {
        let per = match base.game {
            Game::Poe1 => 6.0,
            Game::Poe2 => 5.0,
        };
        let eff_mult = (1.0 + store.sum(ModType::Inc, s.wither_effect, &ctx, sink) / 100.0).max(0.0);
        withered_stacks * (per * eff_mult).floor()
    } else {
        0.0
    };
    let (wither_hit_inc, wither_fire_hit_inc, wither_dot_inc) = match base.game {
        Game::Poe1 => (withered_inc, 0.0, 0.0),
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

    let power_crit_inc = if base.game == Game::Poe1 {
        power_charges * 50.0
    } else {
        0.0
    };
    let brittle_base_crit = if ctx.condition(conds.enemy_brittle) {
        6.0
    } else {
        store.largest_base(s.brittle_base, &ctx)
    };
    let enemy_extra_crit = store.sum(ModType::Base, s.enemy_crit_chance_taken, &ctx, sink);
    let never_crit = resolute_technique || store.flag(s.never_crit, &ctx);
    let accuracy_check = if base.game == Game::Poe2 { hit_chance } else { 1.0 };
    let fixed_crit = store.override_val(s.crit_chance, &ctx, sink).filter(|_| !never_crit);
    let raw_crit_chance = if never_crit {
        0.0
    } else if let Some(chance) = fixed_crit {
        chance.clamp(0.0, 100.0)
    } else {
        let sk_crit = if use_energy_blade {
            7.0
        } else if skill.is_spell {
            if store.flag(s.spell_crit_eq_weapon, &ctx) && base.main_weapon_crit > 0.0 {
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
            + store.sum(ModType::Inc, s.enemy_crit_chance_taken, &ctx, sink);
        let more_c = store.more(s.crit_chance, &ctx, sink);
        let (added, taken) = match base.game {
            Game::Poe1 => (enemy_extra_crit, 0.0),
            Game::Poe2 => (0.0, enemy_extra_crit),
        };
        let chance = (base_c + added) * (1.0 + inc_c / 100.0).max(0.0) * more_c + taken;
        let cap = store.override_val(s.crit_chance_cap, &ctx, sink).unwrap_or(100.0);
        ((chance * 100.0).round() / 100.0).clamp(0.0, cap) * accuracy_check
    };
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
        rolled_crit * hit_chance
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
                let bonus_pct = (r.base_crit_multiplier_pct - 100.0)
                    + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink)
                    + enemy_extra_multi
                    + nightblade_crit_multi;
                let more_cm = store.more(s.crit_multiplier, &ctx, sink) * crit_roll_mult;
                (1.0 + (bonus_pct * more_cm) / 100.0).max(1.0)
            }
            Game::Poe2 => {
                let bonus_base = (r.base_crit_multiplier_pct - 100.0)
                    + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink);
                let bonus_inc = store.sum(ModType::Inc, s.crit_multiplier, &ctx, sink);
                let bonus_more = store.more(s.crit_multiplier, &ctx, sink) * crit_roll_mult;
                let bonus = match store.override_val(s.crit_multiplier, &ctx, sink) {
                    Some(fixed) if inevitable_crit => fixed,
                    Some(fixed) => fixed * crit_roll_mult,
                    None => bonus_base * (1.0 + bonus_inc / 100.0).max(0.0) * bonus_more,
                };
                (1.0 + (bonus + enemy_extra_multi).round() / 100.0).max(1.0)
            }
        }
    };
    let crit_effect = 1.0 + (crit_chance / 100.0) * (crit_multiplier - 1.0);
    let splits_crits = !pass.only_crits() && crit_chance > 0.0 && store.depends_on(conds.crit_cond);
    let crits_in_pass = match pass {
        HitPass::CritOnly | HitPass::AncestorCrit => 1.0,
        _ if splits_crits => 0.0,
        _ => crit_chance / 100.0,
    };
    let pass_crit_effect = 1.0 + crits_in_pass * (crit_multiplier - 1.0);
    let pulse_more = skill.crit_pulse.map_or(1.0, |(interval, more)| {
        let normal = (interval - 1.0) * (1.0 + base_crit_share * (crit_multiplier - 1.0));
        (normal + (1.0 + more / 100.0) * crit_multiplier) / (interval * crit_effect)
    });

    let invert_ele_chance =
        (store.sum(ModType::Base, s.invert_ele_res_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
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
    let ele_res_hit_mult = |res: f64, pen: f64, ignored: bool, kept: f64| -> f64 {
        if ignored && !unpenetrable_ele {
            return 1.0;
        }
        let effective = |res: f64| match (unpenetrable_ele, ignore_positive_ele && res >= 0.0) {
            (true, _) => res,
            (false, true) => 0.0,
            (false, false) => penetrated(res, pen, pen_floor),
        };
        let normal = 1.0 - effective(res) * kept / 100.0;
        if invert_ele_chance > 0.0 {
            let inverted = 1.0 - effective(-res) * kept / 100.0;
            normal * (1.0 - invert_ele_chance) + inverted * invert_ele_chance
        } else {
            normal
        }
    };

    let phys_inc =
        melee_str_phys_inc + store.sum(ModType::Inc, s.phys_damage, &ctx, sink);
    let phys_more = store.more(s.phys_damage, &ctx, sink);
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
    let mut poe1_sources: Option<(TaggedBuckets, TaggedBuckets)> = None;
    let (phys_hit_pre_mit, fire_hit_pre_mit, cold_hit_pre_mit, light_hit_pre_mit, chaos_hit_pre_mit) =
        if base.game == Game::Poe1 {
            let [pb, lb, cb, fb, chb] = conversion.tagged_buckets(raw);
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
            let hits = (
                scaling.apply(&pb, 0),
                scaling.apply(&fb, 0),
                scaling.apply(&cb, 0),
                scaling.apply(&lb, 0),
                scaling.apply(&chb, 0),
            );
            poe1_sources = Some(([pb, lb, cb, fb, chb], conversion.tagged_buckets(spreads)));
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
                let scale = (1.0 + inc / 100.0).max(0.0) * gen_more * more;
                let low = (lows[i] * scale * min_more * min_dmg_more).round();
                let high = (highs[i] * scale * max_more * max_dmg_more).round();
                let average = (low + high) * 0.5;
                spread_shares[i] = if average > 0.0 { (high - low) * 0.5 / average } else { 0.0 };
                average
            });
            (hits[0], hits[3], hits[2], hits[1], hits[4])
        };
    let deals = [s.deal_no_phys, s.deal_no_light, s.deal_no_cold, s.deal_no_fire, s.deal_no_chaos]
        .map(|disabled| if store.flag(disabled, &ctx) { 0.0 } else { 1.0 });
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

    let luck = {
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
        let crit_share = crits_in_pass * crit_multiplier / pass_crit_effect;
        std::array::from_fn::<f64, 5, _>(|i| {
            let (always, chance) = by_type[i];
            let lucky = |forced: bool| {
                let chance = if forced || any || always { 1.0 } else { ((chance + general) / 100.0).min(1.0) };
                (chance - unlucky) * gain * spread_shares[i]
            };
            1.0 + crit_share * lucky(crits) + (1.0 - crit_share) * lucky(non_crit_lightning && i == 1)
        })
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
    let scaled_damage_mult = 1.0 + dd_chance / 100.0 + 2.0 * td_chance / 100.0;
    let crushed = if store.flag(s.enemy_crushed, &ctx) { -15.0 } else { 0.0 };
    let armour_mult = {
        let size = if pass.is_ancestor() { 0.5 } else { 1.0 };
        let hit = phys_hit_pre_mit.max(1.0) * scaled_damage_mult * size;
        let ignored = store.sum(ModType::Base, s.ignore_phys_reduction_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
        let flat = (store.sum(ModType::Base, s.enemy_phys_reduction, &ctx, sink)
            + store.sum(ModType::Base, s.enemy_own_phys_reduction, &ctx, sink)
            + crushed)
            / 100.0;
        let partly = store.sum(ModType::Base, s.partial_ignore_phys_reduction, &ctx, sink) / 100.0;
        let counted =
            1.0 - (store.sum(ModType::Base, s.ignore_armour_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
        let armour = (base.enemy.armour - store.sum(ModType::Base, s.enemy_ignored_armour, &ctx, sink)).max(0.0);
        let least = if base.game == Game::Poe2 { -1.0 } else { 0.0 };
        let taken = |h: f64| {
            let reduction = (r.armour_mitigation(armour, h) * counted + flat).clamp(least, ENEMY_PHYS_REDUCTION_CAP);
            1.0 - if reduction > 0.0 { reduction * (1.0 - ignored - partly).max(0.0) } else { reduction }
        };
        ((1.0 - crits_in_pass) * taken(hit) + crits_in_pass * crit_multiplier * taken(hit * crit_multiplier))
            / pass_crit_effect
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
    if store.flag(s.ele_uses_lowest_res, &ctx) {
        let lowest = ele_defence.into_iter().fold(ele_defence[0], |a, b| if b.0 < a.0 { b } else { a });
        ele_defence = ele_defence.map(|own| if lowest.0 < own.0 { lowest } else { own });
    }
    let [(hit_fire_res, fire_pen), (hit_cold_res, cold_pen), (hit_light_res, light_pen)] = ele_defence;
    let fire_hit = fire_hit_pre_mit
        * ele_res_hit_mult(hit_fire_res, fire_pen, ignore_fire, fire_kept)
        * enemy_taken(s.enemy_fire_taken, wither_fire_hit_inc, sink);
    let cold_hit = cold_hit_pre_mit
        * ele_res_hit_mult(hit_cold_res, cold_pen, ignore_cold, cold_kept)
        * enemy_taken(s.enemy_cold_taken, chill_cold_inc, sink);
    let light_hit = light_hit_pre_mit
        * ele_res_hit_mult(hit_light_res, light_pen, ignore_light, light_kept)
        * enemy_taken(s.enemy_lightning_taken, 0.0, sink);
    let chaos_pen = store.sum(ModType::Base, s.chaos_penetration, &ctx, sink);
    let chaos_hit = chaos_hit_pre_mit
        * (1.0 - penetrated(eff_enemy_chaos_res, chaos_pen, 0.0) * chaos_kept / 100.0)
        * enemy_taken(s.enemy_chaos_taken, wither_hit_inc, sink);

    let own_hits = [phys_hit, light_hit, cold_hit, fire_hit, chaos_hit];
    let hit_by_type = own_hits.map(|hit| hit * scaled_damage_mult);
    if pass.only_crits() {
        return CalcOutput { hit_by_type: own_hits, ..CalcOutput::default() };
    }
    let [phys_hit, light_hit, cold_hit, fire_hit, chaos_hit] = if splits_crits {
        let crit_pass = if pass.is_ancestor() { HitPass::AncestorCrit } else { HitPass::CritOnly };
        let crits = calculate_hand(base, skill, is_off_hand, overlay, crit_pass, &mut NoopBreakdown).hit_by_type;
        let share = crit_chance / 100.0;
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

    let barrage_dps_mult = match base.reservation.barrage.filter(|_| skill.is_barrageable && speed > 0.0) {
        Some(barrage) => {
            let spent = (frenzy_charges - store.sum(ModType::Base, s.frenzy_charges_min, &ctx, sink)).max(0.0);
            let repeats = barrage.repeats + barrage.repeats_per_charge * spent;
            let use_time = 1.0 / speed;
            let cooldown = (barrage.cooldown + use_time * barrage.cooldown_per_attack_time)
                .min(barrage.max_cooldown)
                / barrage.recovery;
            1.0 + repeats * barrage.repeat_damage * (use_time / cooldown).min(1.0)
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
    let impale_dps = if base.game == Game::Poe1 && phys_hit_pre_mit > 0.0 {
        let mut chance =
            |ctx: &EvalContext| store.sum(ModType::Base, s.impale_chance, ctx, sink).clamp(0.0, 100.0) / 100.0;
        let crit = crit_chance / 100.0;
        let imp_chance = chance(&ctx) * (1.0 - crit) + chance(&crit_ctx) * crit;
        if imp_chance > 0.0 {
            let imp_eff = (1.0 + store.sum(ModType::Inc, s.impale_effect, &ctx, sink) / 100.0).max(0.0)
                * store.more(s.impale_effect, &ctx, sink);
            let returned = 0.10 * imp_eff * impales_on_enemy;
            let stored = phys_hit_pre_mit * scaled_damage_mult * crit_effect;
            let reduction = r.armour_mitigation(base.enemy.armour, returned * stored)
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
                * (1.0 - reduction.clamp(0.0, ENEMY_PHYS_REDUCTION_CAP))
                * imp_chance
                * (1.0 + taken_inc / 100.0).max(0.0)
                * taken_more
        } else {
            0.0
        }
    } else {
        0.0
    };
    let average_hit = base_hit * crit_effect * hit_chance * pulse_more;
    if pass == HitPass::Ancestor {
        return CalcOutput { average_hit: average_hit * 0.5, ..CalcOutput::default() };
    }
    let copied_damage = if ancestor_hits > 0.0 {
        let copy = calculate_hand(base, skill, is_off_hand, overlay, HitPass::Ancestor, &mut NoopBreakdown);
        copy.average_hit * ancestor_hits
    } else {
        0.0
    };
    let unleash_mult = match base.reservation.unleash.filter(|_| skill.is_unleashable && !skill.flags.contains(ModFlags::TOTEM)) {
        Some(unleash) => {
            let cast_speed = (1.0 + speed_inc / 100.0) * speed_more;
            let cast_time = 1.0 / (skill.base_speed * cast_speed).max(1e-9);
            let cooldown = unleash.cooldown + cast_time * unleash.cooldown_per_cast_time;
            1.0 + (unleash.repeats * cast_time - unleash.cast_time) / (cooldown + unleash.cast_time)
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
    let repeat_dps_mult = whole_percent(barrage_dps_mult * echo_repeat_mult * unleash_mult * poe2_seal_mult * rearm_mult)
        * whole_percent(grenade_mult);
    let dps_mod = (1.0 + store.sum(ModType::Inc, s.dps, &ctx, sink) / 100.0).max(0.0)
        * store.more(s.dps, &ctx, sink);
    let aftershock_mult = if skill.is_slam {
        let chance = store.sum(ModType::Base, s.aftershock_chance, &ctx, sink) / 100.0;
        1.0 + chance
            * store.more(s.aftershock_damage, &ctx, sink)
            * store.more(s.all_aftershock_damage, &ctx, sink)
    } else {
        1.0
    };
    let hit_dps = (average_hit + copied_damage)
        * hit_rate_for_dps
        * skill_dps_mult
        * dps_mod
        * aftershock_mult
        * brand_attached_mult
        * repeat_dps_mult
        + impale_dps * dps_mod * brand_attached_mult;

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
        resist_or_override(s.enemy_fire_resist, &ailment_ctx, summed_enemy_fire_res, sink)
    };
    let totem_count = if skill.flags.contains(ModFlags::TOTEM) {
        match base.game {
            Game::Poe1 => (1.0 + store.sum(ModType::Base, s.active_totem_limit, &ctx, sink)).max(1.0),
            Game::Poe2 => ctx.stat_value(s.totems_summoned),
        }
    } else {
        1.0
    };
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
                + shock_inc
                + malediction_inc;
            let taken_more = store.more(s.enemy_damage_taken, &hit, sink)
                * store.more(s.enemy_dot_taken, &hit, sink)
                * open_weakness_more;
            let expiry = store.more(s.enemy_buff_expire, &ctx, sink);
            let expiry = if expiry >= 1.0 && store.flag(s.temporal_chains_on_hit, &ctx) {
                0.60
            } else {
                expiry
            };
            let ruthless = store.sum(ModType::Base, s.ruthless_ailment_more, &ctx, sink).max(0.0);
            Poe1Ailments {
                store: &store,
                s,
                ctx: &ctx,
                crit_ctx: &crit_ctx,
                dot_ctx: hit,
                crit_cond: conds.crit_cond,
                crit_dot_multi: r.crit_ailment_dot_multi,
                non_poisoned_only: conds.non_poisoned_only,
                poison_stacks_configured: conds.poison_stacks_configured,
                sources,
                spreads,
                extra_inc: adr_dmg_inc + minion_dmg_inc + brand_dmg_inc + exert_inc,
                character_more: frenzy_more,
                skill_more: skill_rule_more * exert_more * repeat_avg_more,
                extra_more: pulse_more,
                extra_ele_inc: nebulis_ele_inc,
                extra_ele_more: eo_ele_more,
                effect: (1.0 + ruthless / 300.0) * fist_of_war_more * affliction_more,
                taken_inc,
                taken_more,
                crit_chance: crit_chance / 100.0,
                hit_chance,
                hit_rate: hit_rate_for_dps,
                dps_mult: skill_dps_mult / skill.mirage_count * dps_mod * brand_attached_mult,
                totems: totem_count,
                duration_mult: 1.0 / expiry.max(0.25),
            }
            .evaluate(
                &Poe1AilmentRules {
                    fire_resist: fire_dot_enemy_res,
                    chaos_resist: eff_enemy_chaos_res,
                    wither_inc: withered_inc,
                    all_can_ignite,
                    always_ignite,
                    is_attack: skill.is_attack,
                    poison_is_skill_effect: skill.poison_is_skill_effect,
                    bleed_is_skill_effect: skill.bleed_is_skill_effect,
                    base_poison_duration: skill.base_poison_duration,
                    enemy_moving: ctx.condition(conds.enemy_moving),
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
            let base = store.sum(ModType::Base, chance, &crit_ctx, sink);
            let inc = store.sum(ModType::Inc, chance, &crit_ctx, sink);
            let total = base * (1.0 + inc / 100.0) * store.more(chance, &crit_ctx, sink);
            total.clamp(0.0, 100.0) / 100.0
        };
        (chance_when(false), chance_when(true))
    };
    let bleed_chance = flat_ailment_chance(FakeHitAilment::Bleed, s.bleed_chance, s.cannot_bleed, sink);
    let poison_chance = flat_ailment_chance(FakeHitAilment::Poison, s.poison_chance, s.cannot_poison, sink);
    let hits_per_second = hit_chance * hit_rate_for_dps * skill_dps_mult * dps_mod * aftershock_mult * repeat_dps_mult;
    let stacking = AilmentStacking {
        crit_chance: crit_chance / 100.0,
        crit_multiplier,
        applications_per_second: hits_per_second * totem_count,
    };
    let ailment_rate = |own: redux_mods::StatId, taken: redux_mods::StatId, sink: &mut B| -> f64 {
        let inc = store.sum(ModType::Inc, own, &ctx, sink) + store.sum(ModType::Inc, taken, &ctx, sink);
        ((1.0 + inc / 100.0) * store.more(own, &ctx, sink)).max(0.1)
    };
    let hits_pre_mit = [phys_hit_pre_mit, light_hit_pre_mit, cold_hit_pre_mit, fire_hit_pre_mit, chaos_hit_pre_mit];
    let spreads_pre_mit: [f64; 5] = std::array::from_fn(|i| hits_pre_mit[i] * spread_shares[i]);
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
    let ignite_source = ignite_sum(hits_pre_mit);
    let ignite_spread = ignite_sum(spreads_pre_mit);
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
    let ignite_poe2 = if base.game == Game::Poe2 && inflicts(FakeHitAilment::Ignite) && !store.flag(s.cannot_ignite, &ctx) {
        let source = ignite_source;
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
        let others = average * (hits_per_second * 8.0 - 1.0).max(0.0);
        let forced = if always_ignite { 1.0 } else { 0.0 };
        stacking.dps(&AilmentInput {
            average: source,
            spread: ignite_spread,
            chance_on_hit: (on_hit + others).clamp(forced, 1.0),
            chance_on_crit: (on_crit + others).clamp(forced, 1.0),
            duration: 5.0 * calc_ailment_dur(
                &ignite_ctx,
                &[s.ailment_duration, s.ignite_duration, s.ele_ailment_duration],
                sink,
            ) / faster,
            max_stacks: 1.0,
            active: None,
        }) * 0.20
            * faster
            * calc_ailment_mag(&ignite_ctx, sink)
            * if store.flag(s.ignite_to_chaos, &ctx) {
                (1.0 - eff_enemy_chaos_res / 100.0) * enemy_taken(s.enemy_chaos_taken, wither_dot_inc, sink)
            } else {
                (1.0 - fire_dot_enemy_res / 100.0) * enemy_taken(s.enemy_fire_taken, wither_dot_inc, sink)
            }
    } else {
        0.0
    };
    let heavy_stun_cycle = if base.game == Game::Poe1
        || skill.no_hit_damage
        || store.flag(s.cannot_heavy_stun, &ctx)
        || !store.flag(s.boost_on_heavy_stun, &ctx)
    {
        0.0
    } else {
        let phys_more = 1.5 * store.more(s.physical_stun_buildup, &ctx, sink);
        let melee_more = if ctx.flags.contains(ModFlags::MELEE) { 1.5 } else { 1.0 };
        let source = (phys_hit * phys_more + light_hit + fire_hit + chaos_hit) * scaled_damage_mult * crit_effect;
        let threshold = (r.poise_threshold(base.enemy.level)
            * base.enemy.poise_threshold_more
            * (1.0 + store.sum(ModType::Inc, s.enemy_stun_threshold, &ctx, sink) / 100.0)
            * store.more(s.enemy_stun_threshold, &ctx, sink))
        .floor();
        let inc = store.sum(ModType::Inc, s.stun_buildup, &ctx, sink)
            + store.sum(ModType::Inc, s.immobilisation_buildup, &ctx, sink);
        let more = store.more(s.stun_buildup, &ctx, sink) * store.more(s.immobilisation_buildup, &ctx, sink);
        let buildup = source / threshold * HEAVY_STUN_DAMAGE_SCALE * (1.0 + inc / 100.0) * more * melee_more;
        if buildup > 0.0 && hits_per_second > 0.0 {
            let mut hits = (1.0 / buildup).ceil();
            if store.flag(s.crushing_blows, &ctx) {
                let primed = if base.enemy.is_boss { 0.7 } else { 0.6 };
                hits = hits.min((primed / buildup).ceil() + 1.0);
            }
            let double = store.sum(ModType::Base, s.double_enemy_stun_duration, &ctx, sink).min(100.0);
            let duration = HEAVY_STUN_SECONDS
                * (1.0 + store.sum(ModType::Inc, s.enemy_stun_duration, &ctx, sink) / 100.0)
                * store.more(s.enemy_stun_duration, &ctx, sink)
                * (1.0 + double / 100.0);
            hits / hits_per_second + duration
        } else {
            0.0
        }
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
            let source = contributing(hits_post_mit, 1, s.can_shock, s.type_cannot_shock) * scaled_damage_mult;
            weighted(from(source), from(source * crit_multiplier))
        };
        let (ignite_chance, ignite_damage) = {
            let source = ignite_source * scaled_damage_mult;
            let flat = store.sum(ModType::Base, s.ignite_chance, &ctx, sink);
            let scale = scaled(s.ignite_chance, sink) / 100.0;
            let from = |hit: f64| (hit / ailment_threshold * 20.0 + flat) * scale;
            let (on_hit, on_crit) = (from(source), from(source * crit_multiplier));
            let average = on_hit * (1.0 - crit) + on_crit * crit;
            let others = average * (hits_per_second * 8.0 - 1.0).max(0.0);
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
                / (r.poise_threshold(base.enemy.level) * base.enemy.poise_threshold_more * threshold_mods).floor()
                * 210.0
                * (1.0
                    + (store.sum(ModType::Inc, s.freeze_buildup, &ctx, sink)
                        + store.sum(ModType::Inc, s.immobilisation_buildup, &ctx, sink))
                        / 100.0)
                    .max(0.0)
                * store.more(s.freeze_buildup, &ctx, sink)
                * store.more(s.immobilisation_buildup, &ctx, sink)
        };
        let freeze_duration_mult = 1.0
            + [s.freeze_duration, s.ailment_duration, s.ele_ailment_duration]
                .iter()
                .map(|&stat| store.sum(ModType::Inc, stat, &ctx, sink))
                .sum::<f64>()
                / 100.0;
        HitSource {
            uses_per_second: hits_per_second / hit_chance.max(1e-9),
            combined_damage: if skill.no_hit_damage { 0.0 } else { combined * crit_effect },
            crit_damage: combined * crit_multiplier,
            ailment_threshold,
            shock_chance,
            ignite_chance,
            ignite_damage,
            freeze_buildup,
            freeze_duration_mult,
            energy_more: store.more(s.energy_generated_from_skill, &ctx, sink),
        }
    } else {
        HitSource::default()
    };
    let ignite_dps = if base.game == Game::Poe2 { ignite_poe2 } else { poe1_ailments.ignite };
    let bleed_dps = if base.game == Game::Poe1 {
        poe1_ailments.bleed
    } else if bleed_chance.0 + bleed_chance.1 > 0.0 {
        let faster = ailment_rate(s.bleed_faster, s.enemy_self_bleed_faster, sink);
        stacking.dps(&AilmentInput {
            average: bleed_sum(hits_pre_mit),
            spread: bleed_sum(spreads_pre_mit),
            chance_on_hit: bleed_chance.0,
            chance_on_crit: bleed_chance.1,
            duration: store.override_val(s.bleed_duration_base, &ctx, sink).unwrap_or(8.0)
                * calc_ailment_dur(&bleed_ctx, &[s.ailment_duration, s.bleed_duration], sink) / faster,
            max_stacks: 1.0,
            active: None,
        }) * 0.30
            * faster
            * calc_ailment_mag(&bleed_ctx, sink)
            * if skill.aggravates_bleeding
                || ctx.condition(conds.enemy_moving)
                || base.bleed_aggravated.is_some_and(|aggravated| ctx.condition(aggravated))
            {
                2.0
            } else {
                1.0
            }
            * if store.flag(s.bleed_to_fire, &ctx) {
                (1.0 - fire_dot_enemy_res / 100.0) * enemy_taken(s.enemy_fire_taken, wither_dot_inc, sink)
            } else {
                enemy_taken(s.enemy_phys_taken, wither_dot_inc, sink)
            }
    } else {
        0.0
    };
    let poison_dps = if base.game == Game::Poe1 {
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
        let max_stacks = match skill.poison_pile {
            PoisonPile::Limited => {
                (1.0 + store.sum(ModType::Base, s.poison_stacks_max, &poison_ctx, sink)).max(1.0)
                    * store.more(s.poison_stacks_max, &poison_ctx, sink)
            }
            PoisonPile::GasCloud => 1.0,
            PoisonPile::Necrotic => f64::INFINITY,
        };
        let active = match skill.poison_pile {
            PoisonPile::Limited => Some(ctx.stat_value(s.enemy_poison_stacks)).filter(|&stacks| stacks > 0.0),
            PoisonPile::GasCloud => Some(1.0),
            PoisonPile::Necrotic => None,
        };
        stacking.dps(&AilmentInput {
            average: poison_sum(hits_pre_mit),
            spread: poison_sum(spreads_pre_mit),
            chance_on_hit: poison_chance.0,
            chance_on_crit: poison_chance.1,
            duration,
            max_stacks,
            active,
        }) * 0.20
            * faster
            * calc_ailment_mag(&poison_ctx, sink)
            * (1.0 - eff_enemy_chaos_res / 100.0)
            * enemy_taken(s.enemy_chaos_taken, wither_dot_inc, sink)
    } else {
        0.0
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
    let total_base_fire_dot = if skill.rf_life_mult > 0.0 || skill.rf_es_mult > 0.0 {
        life * skill.rf_life_mult + energy_shield * skill.rf_es_mult
    } else {
        skill.base_fire_dot
    };
    let dot_types = [
        SkillDot {
            base: skill.base_phys_dot,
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
            taken_inc: if base.game == Game::Poe1 { withered_inc } else { 0.0 },
            dps_mult: if base.game == Game::Poe1 { 1.0 } else { skill_dps_mult },
        },
    ];
    let mut skill_dot_dps = 0.0;
    for dot in dot_types.iter().filter(|d| d.base > 0.0) {
        dot_ctx.keyword_flags = (dot_ctx.keyword_flags & !ALL_DOT_KEYWORDS) | dot.keyword;
        let mut inc = store.sum(ModType::Inc, s.damage, &dot_ctx, sink)
            + store.sum(ModType::Inc, dot.damage, &dot_ctx, sink)
            + adr_dmg_inc
            + minion_dmg_inc
            + brand_dmg_inc;
        let mut more = store.more_with(s.damage, &dot_ctx, 1.0, frenzy_more, sink)
            * store.more(dot.damage, &dot_ctx, sink);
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
            more *= arcane_surge_more;
        }
        let taken_inc = dot.taken_inc + wither_dot_inc + store.sum(ModType::Inc, s.enemy_dot_taken, &dot_ctx, sink);
        skill_dot_dps += dot.base
            * (1.0 + inc / 100.0).max(0.0)
            * more
            * (1.0 + multiplier / 100.0)
            * aura
            * (1.0 - dot.resist / 100.0)
            * enemy_taken(dot.taken, taken_inc, sink)
            * store.more(s.enemy_dot_taken, &dot_ctx, sink)
            * dot.dps_mult;
    }

    let skill_duration =
        (skill.base_duration * skill_duration_mod * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
    let mut skill_ground = [0.0, 0.0];
    match skill.dot_rule {
        DotRule::Single => {}
        DotRule::PerUse => skill_dot_dps *= speed * skill_duration * skill_dps_mult,
        DotRule::Sustained { max } => skill_dot_dps *= (speed * skill_duration).floor().min(max).max(1.0),
        DotRule::BurningGround => skill_ground[0] = std::mem::take(&mut skill_dot_dps),
        DotRule::CausticGround => skill_ground[1] = std::mem::take(&mut skill_dot_dps),
    }
    let burning_ground_dps = poe1_ailments.burning_ground.max(skill_ground[0]);
    let caustic_ground_dps = poe1_ailments.caustic_ground.max(skill_ground[1]);
    let ground_dps = burning_ground_dps + caustic_ground_dps;
    let total_dot_dps = ignite_dps + bleed_dps + poison_dps + ground_dps + skill_dot_dps;
    let culling_strike = if base.game == Game::Poe1 {
        0.0
    } else if base.enemy.is_boss {
        5.0
    } else if ctx.condition(conds.enemy_rare_or_unique) {
        10.0
    } else {
        35.0
    };
    let cull_threshold = |percent, flag, sink: &mut B| {
        let strike = if store.flag(flag, &ctx) { culling_strike } else { 0.0 };
        store.override_val(percent, &ctx, sink).unwrap_or(strike)
    };
    let regular_cull = cull_threshold(s.cull_percent, s.can_cull, sink);
    let critical_cull = cull_threshold(s.critical_cull_percent, s.crit_can_cull, sink);
    let critical_cull = critical_cull * (1.0 - (1.0 - crit_chance / 100.0).clamp(0.0, 1.0).powf(hits_per_second));
    let cull_pct = if skill.no_hit_damage && base.game == Game::Poe2 {
        0.0
    } else {
        let inc = store.sum(ModType::Inc, s.cull_percent, &ctx, sink);
        (regular_cull.max(critical_cull) * (1.0 + inc / 100.0)).clamp(0.0, 99.0)
    };
    let life_reserved = store.sum(ModType::Base, s.enemy_life_reserved, &unscoped, sink).clamp(0.0, 99.0);
    let cull_mult = 1.0 / (1.0 - cull_pct / 100.0) / (1.0 - life_reserved / 100.0);
    let eff_hit_dps = if skill.no_hit_damage { 0.0 } else { hit_dps };
    let eff_avg_hit = if skill.no_hit_damage { 0.0 } else { average_hit };
    let raw_combined = if skill.show_average && eff_hit_dps > 0.0 {
        (eff_avg_hit + copied_damage + eff_hit_dps * summoned_copies / (1.0 + summoned_copies)) * cull_mult
    } else {
        (eff_hit_dps + total_dot_dps) * cull_mult
    };
    let (combined_dps, out_hit_dps, out_dot_dps, out_avg_hit) = if skill.is_minion {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (raw_combined, eff_hit_dps, total_dot_dps, eff_avg_hit)
    };
    let resists_like_yours = [
        (s.enemy_fire_resist_equals_yours, fire_resist),
        (s.enemy_cold_resist_equals_yours, cold_resist),
        (s.enemy_lightning_resist_equals_yours, lightning_resist),
    ]
    .map(|(flag, own)| store.flag(flag, &ctx).then_some(own));
    let minion = base.minion.as_ref().filter(|_| !is_off_hand).map(|minion| match sink.minion_sink() {
        Some(own) => minion.calculate(base, &ctx, resists_like_yours, overlay, own),
        None => minion.calculate(base, &ctx, resists_like_yours, overlay, &mut NoopBreakdown),
    });
    let (minion_combined_dps, minion_life) = minion.map_or((0.0, 0.0), |out| (out.combined_dps, out.life));

    CalcOutput {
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
        life_regen,
        mana_regen,
        es_regen,
        armour,
        evasion,
        deflection,
        physical_damage_reduction: pools.configured_reduction(survival::PHYSICAL) * 100.0,
        evade_chance: evade_frac * 100.0,
        block_chance: base_block,
        spell_block_chance: base_spell_block,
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
        accuracy,
        hit_chance: hit_chance * 100.0,
        crit_chance,
        crit_multiplier,
        speed,
        average_hit: out_avg_hit,
        hit_by_type,
        heavy_stun_cycle,
        copied_damage,
        mana_cost,
        life_cost,
        hit_dps: out_hit_dps,
        ignite_dps,
        bleed_dps,
        poison_dps,
        poison_chance: poe1_ailments.poison_chance,
        burning_ground_dps,
        caustic_ground_dps,
        total_dot_dps: out_dot_dps,
        combined_dps,
        minion_combined_dps,
        minion_life,
        hit_source,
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
const DOT_DPS_CAP: f64 = 35_791_394.0;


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
    enemy_moving: bool,
}

#[derive(Default)]
struct Poe1AilmentDps {
    ignite: f64,
    bleed: f64,
    poison: f64,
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
    non_poisoned_only: redux_mods::CondId,
    poison_stacks_configured: redux_mods::CondId,
    sources: &'a [[f64; 32]; 5],
    spreads: &'a [[f64; 32]; 5],
    extra_inc: f64,
    character_more: f64,
    skill_more: f64,
    extra_more: f64,
    extra_ele_inc: f64,
    extra_ele_more: f64,
    effect: f64,
    taken_inc: f64,
    taken_more: f64,
    crit_chance: f64,
    hit_chance: f64,
    hit_rate: f64,
    dps_mult: f64,
    totems: f64,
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
}

struct AilmentProfile {
    ctx: redux_mods::EvalContext,
    on_hit: f64,
    on_crit: f64,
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
        let total = |amounts: &[[f64; 32]; 5], ctx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
            let scaling = self.scaling(ctx, kind.damage, sink);
            amounts
                .iter()
                .zip(kind.from)
                .filter(|(_, included)| *included)
                .map(|(buckets, _)| scaling.apply(buckets, kind.extra_tag))
                .sum()
        };
        let dot_multi = |ctx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
            1.0 + (store.sum(ModType::Base, s.dot_multiplier, ctx, sink)
                + store.sum(ModType::Base, kind.dot_multi, ctx, sink))
                / 100.0
        };
        let hit_source = total(self.sources, &ctx, sink);
        let spread = if hit_source > 0.0 { total(self.spreads, &ctx, sink) / hit_source } else { 0.0 };
        let on_hit = hit_source * dot_multi(&ctx, sink);
        let crit_multi = if store.flag(s.ailments_never_from_crit, self.ctx) {
            dot_multi(&ctx, sink)
        } else if store.flag(s.dot_multi_is_crit_multi, self.ctx) {
            1.5 + (store.sum(ModType::Base, s.crit_multiplier, self.ctx, sink)
                + store.sum(ModType::Base, s.enemy_crit_multi_taken, self.ctx, sink))
                / 100.0
        } else {
            self.crit_dot_multi + dot_multi(&crit, sink)
        };
        let on_crit = total(self.sources, &crit, sink) * crit_multi;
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
        (1.0 + (self.taken_inc + extra_inc + self.store.sum(ModType::Inc, stat, ctx, sink)) / 100.0).max(0.0)
            * self.taken_more
            * self.store.more(stat, ctx, sink)
    }

    fn magnitude<B: BreakdownSink>(&self, p: &AilmentProfile, sink: &mut B) -> f64 {
        let stat = self.s.ailment_magnitude;
        self.effect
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

    fn strongest(&self, p: &AilmentProfile, chances: (f64, f64), max_stacks: f64, totems: f64) -> (f64, f64) {
        let chance = chances.0 * (1.0 - self.crit_chance) + chances.1 * self.crit_chance;
        if chance <= 0.0 {
            return (0.0, 0.0);
        }
        let mut stacks = self.hit_chance * chance * self.dps_mult * totems;
        if self.hit_rate > 0.0 {
            stacks *= p.duration * self.hit_rate;
        }
        let potential = stacks / max_stacks;
        let roll = if potential > 1.0 {
            (stacks - (max_stacks - 1.0) / 2.0) / (stacks + 1.0)
        } else {
            0.5
        };
        let any_crit = 1.0 - (1.0 - self.crit_chance).max(0.0).powf(potential.max(1.0));
        let single = self.weighted(p, chances, any_crit) * (1.0 + p.spread * (2.0 * roll - 1.0));
        (single, stacks.min(max_stacks))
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

        let (ignite, burning_ground) = if store.flag(s.cannot_ignite, ctx) {
            (0.0, 0.0)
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
                        true,
                        all || store.flag(s.chaos_can_ignite, ctx),
                    ],
                },
                false,
                sink,
            );
            let enemy_duration = (1.0 + store.sum(ModType::Inc, s.enemy_self_ignite_duration, ctx, sink) / 100.0).max(0.0)
                * store.more(s.enemy_self_ignite_duration, ctx, sink);
            let p = AilmentProfile { duration: p.duration * 4.0 * enemy_duration, ..p };
            let max_stacks = if store.flag(s.ignite_can_stack, ctx) {
                store
                    .override_val(s.ignite_stacks, ctx, sink)
                    .unwrap_or(1.0 + store.sum(ModType::Base, s.ignite_stacks, ctx, sink))
                    .max(1.0)
            } else {
                1.0
            };
            let (source, active) =
                self.strongest(&p, self.crit_rules(on_hit, on_crit), max_stacks, 1.0);
            let single = source
                * 0.90
                * self.magnitude(&p, sink)
                * (1.0 - rules.fire_resist / 100.0)
                * self.taken(&p.ctx, s.enemy_fire_taken, 0.0, sink);
            (single * active, single * ground_share(s.ignite_as_ground, sink))
        };

        let bleed = if !rules.is_attack || store.flag(s.cannot_bleed, ctx) {
            0.0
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
                },
                false,
                sink,
            );
            let p = AilmentProfile { duration: p.duration * 5.0, ..p };
            let max_stacks = store
                .override_val(s.bleed_stacks_max, ctx, sink)
                .unwrap_or(1.0 + store.sum(ModType::Base, s.bleed_stacks_max, ctx, sink))
                .max(1.0);
            let base = if rules.enemy_moving { 2.10 } else { 0.70 };
            let (source, active) = self.strongest(&p, chances, max_stacks, self.totems);
            source
                * active
                * base
                * self.magnitude(&p, sink)
                * self.taken(&p.ctx, s.enemy_phys_taken, 0.0, sink)
        };

        let (poison, caustic_ground, poison_chance) = if store.flag(s.cannot_poison, ctx) {
            (0.0, 0.0, 0.0)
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
            let mut stacks = self.hit_chance * chance * applied * self.dps_mult;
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
            let single = self.weighted(&p, chances, self.crit_chance)
                * 0.30
                * self.magnitude(&p, sink)
                * (1.0 - rules.chaos_resist / 100.0)
                * self.taken(&p.ctx, s.enemy_chaos_taken, rules.wither_inc, sink);
            (single.min(DOT_DPS_CAP) * stacks, single * ground_share(s.poison_as_ground, sink), chance)
        };

        Poe1AilmentDps {
            ignite: ignite.min(DOT_DPS_CAP),
            bleed: bleed.min(DOT_DPS_CAP),
            poison: poison.min(DOT_DPS_CAP),
            poison_chance,
            burning_ground: burning_ground.min(DOT_DPS_CAP),
            caustic_ground: caustic_ground.min(DOT_DPS_CAP),
        }
    }
}

struct AilmentStacking {
    crit_chance: f64,
    crit_multiplier: f64,
    applications_per_second: f64,
}

impl AilmentStacking {
    fn dps(&self, a: &AilmentInput) -> f64 {
        let chance = a.chance_on_hit * (1.0 - self.crit_chance) + a.chance_on_crit * self.crit_chance;
        if chance <= 0.0 || a.average <= 0.0 {
            return 0.0;
        }
        let stacks = a.active.unwrap_or(self.applications_per_second * chance * a.duration);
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
        assert!(out1.physical_damage_reduction > 15.0);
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
        assert_eq!(with_ci.chaos_resist, 100.0);
        assert!(with_ci.chaos_max_hit.is_infinite());
    }
}
