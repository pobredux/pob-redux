use redux_core::Game;
use redux_mods::{BreakdownSink, ModFlags, ModType, Modifier, WellKnownConds};

use crate::{CalcOutput, CalcedBase};

pub fn calculate<B: BreakdownSink>(
    base: &CalcedBase,
    overlay: &[Modifier],
    sink: &mut B,
) -> CalcOutput {
    let s = base.stats;
    let r = base.rules;
    let conds = WellKnownConds::new();
    let store = base.mod_db.overlay(overlay);

    let mut ctx = base.ctx.clone();
    let lvl = base.level as f64;
    ctx.set_stat_value(s.mult_level, lvl);
    ctx.set_stat_value(s.armour_on_body, base.body_def.armour);
    ctx.set_stat_value(s.evasion_on_body, base.body_def.evasion);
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
    ctx.set_stat_value(
        s.armour_plus_evasion_on_shield,
        base.shield_def.armour + base.shield_def.evasion,
    );

    let p_max = (3.0 + store.sum(ModType::Base, s.power_charges_max, &ctx, sink)).max(0.0);
    let f_max = if store.flag(s.max_frenzy_eq_power, &ctx) {
        p_max
    } else {
        (3.0 + store.sum(ModType::Base, s.frenzy_charges_max, &ctx, sink)).max(0.0)
    };
    let e_max = if store.flag(s.max_end_eq_frenzy, &ctx) {
        f_max
    } else {
        (3.0 + store.sum(ModType::Base, s.endurance_charges_max, &ctx, sink)).max(0.0)
    };
    let p_min = store.sum(ModType::Base, s.power_charges_min, &ctx, sink).clamp(0.0, p_max);
    let f_min = store.sum(ModType::Base, s.frenzy_charges_min, &ctx, sink).clamp(0.0, f_max);
    let e_min = store.sum(ModType::Base, s.endurance_charges_min, &ctx, sink).clamp(0.0, e_max);
    let power_charges = if store.flag(s.count_max_power_charges, &ctx) {
        p_max
    } else if base.combat.use_power_charges {
        base.combat.override_power_charges.unwrap_or(p_max).clamp(p_min, p_max)
    } else {
        p_min
    };
    let frenzy_charges = if store.flag(s.count_max_frenzy_charges, &ctx) {
        f_max
    } else if base.combat.use_frenzy_charges {
        base.combat.override_frenzy_charges.unwrap_or(f_max).clamp(f_min, f_max)
    } else {
        f_min
    };
    let endurance_charges = if store.flag(s.count_max_endurance_charges, &ctx) {
        e_max
    } else if base.combat.use_endurance_charges {
        base.combat.override_endurance_charges.unwrap_or(e_max).clamp(e_min, e_max)
    } else {
        e_min
    };
    let max_rage = (30.0 + store.sum(ModType::Base, s.rage_max, &ctx, sink)).max(0.0);
    let rage_stacks = if base.combat.rage_stacks > 0.0 {
        base.combat.rage_stacks.min(max_rage)
    } else if base.combat.use_rage {
        max_rage
    } else {
        0.0
    };
    let rage_effect_mult = (1.0 + store.sum(ModType::Inc, s.rage_effect, &ctx, sink) / 100.0).max(0.0);
    let rage_effect_stacks = (rage_stacks * rage_effect_mult).floor();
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
        || (base.skill.flags.contains(ModFlags::MELEE) && store.flag(s.fortify_on_melee_hit, &ctx))
    {
        max_fortification
    } else {
        0.0
    };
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
    ctx.set_stat_value(s.mult_frenzy_charge, frenzy_charges);
    ctx.set_stat_value(s.mult_endurance_charge, endurance_charges);
    ctx.set_stat_value(s.mult_total_charges, power_charges + frenzy_charges + endurance_charges);
    ctx.set_stat_value(s.mult_rage, rage_stacks);
    ctx.set_stat_value(s.mult_rage_effect, rage_effect_stacks);
    ctx.set_stat_value(s.mult_fortification, fortification);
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

    let ci = store.flag(s.chaos_inoculation, &ctx);
    let blood_magic = store.flag(s.blood_magic, &ctx);
    let eldritch_battery = store.flag(s.eldritch_battery, &ctx);
    let iron_reflexes = store.flag(s.iron_reflexes, &ctx);
    let resolute_technique = store.flag(s.resolute_technique, &ctx);
    let elemental_overload = store.flag(s.elemental_overload, &ctx);
    let glancing_blows = store.flag(s.glancing_blows, &ctx);
    let no_attr_bonuses = store.flag(s.no_attribute_bonuses, &ctx);
    let no_str_life = no_attr_bonuses || store.flag(s.no_str_bonus_to_life, &ctx);
    let no_int_mana = no_attr_bonuses || store.flag(s.no_int_bonus_to_mana, &ctx);
    let has_onslaught = ctx.condition(conds.onslaught) || store.flag(s.onslaught_flag, &ctx);
    let has_arcane_surge = ctx.condition(conds.arcane_surge) || store.flag(s.arcane_surge_flag, &ctx);
    let has_adrenaline = ctx.condition(conds.adrenaline);
    let has_unholy_might = ctx.condition(conds.unholy_might);
    let has_poe1_tailwind = base.game == Game::Poe1 && ctx.condition(conds.tailwind);

    let str_life_bonus = if no_str_life {
        0.0
    } else {
        (str_val * r.life_per_str).floor()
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
    let es_slot_total = |val: f64, slot_stat: Option<redux_mods::StatId>, sink: &mut B| -> f64 {
        if val <= 0.0 {
            return 0.0;
        }
        let slot_inc = slot_stat.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
        val * (1.0 + (es_inc_global + slot_inc) / 100.0).max(0.0) * es_more
    };
    let es_flat_global =
        base.other_def.energy_shield + store.sum(ModType::Base, s.energy_shield, &ctx, sink);
    let gear_es_raw = base.body_def.energy_shield
        + base.helmet_def.energy_shield
        + base.gloves_def.energy_shield
        + base.boots_def.energy_shield
        + base.shield_def.energy_shield
        + es_flat_global;

    let int_mana_bonus = if no_int_mana {
        0.0
    } else {
        (int_val * r.mana_per_int).floor()
    };
    let eb_mana_base = if eldritch_battery && base.game == Game::Poe2 {
        gear_es_raw
    } else {
        0.0
    };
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
        (mana_base_raw * (1.0 + mana_inc / 100.0).max(0.0) * mana_more).round()
    };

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

    let raw_energy_shield = (es_slot_total(base.body_def.energy_shield, Some(s.es_from_body), sink)
        + es_slot_total(base.helmet_def.energy_shield, Some(s.es_from_helmet), sink)
        + es_slot_total(base.gloves_def.energy_shield, Some(s.es_from_gloves), sink)
        + es_slot_total(base.boots_def.energy_shield, Some(s.es_from_boots), sink)
        + es_slot_total(base.shield_def.energy_shield, Some(s.es_from_shield), sink)
        + es_slot_total(es_flat_global, None, sink)
        + es_from_mana
        + es_from_life)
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
    ctx.set_condition(conds.have_energy_shield, energy_shield > 0.0);

    let extra_life_res_pct = store.sum(ModType::Base, s.extra_life_reserved, &ctx, sink).max(0.0);
    let extra_mana_res_pct = store.sum(ModType::Base, s.extra_mana_reserved, &ctx, sink).max(0.0);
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
    let mana_reserved = if blood_magic || mana <= 0.0 {
        0.0
    } else {
        let total_pct = base.reservation.mana_reserved_pct + extra_mana_res_pct;
        (base.reservation.mana_reserved_flat + (mana * total_pct / 100.0).ceil()).clamp(0.0, mana)
    };
    let mana_unreserved = (mana - mana_reserved).max(0.0);
    ctx.set_stat_value(s.life_unreserved, life_unreserved);
    ctx.set_stat_value(s.mana_unreserved, mana_unreserved);
    ctx.set_stat_value(s.mana_cost, if blood_magic { 0.0 } else { 20.0 });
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
    if !ci && life > 0.0 {
        if life_reserved > 0.0 {
            ctx.set_condition(conds.full_life, false);
        }
        if life_unreserved / life <= 0.50 {
            ctx.set_condition(conds.low_life, true);
        }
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
        let cap = if ctx.condition(conds.low_life) {
            (life * 0.50).min(life_unreserved)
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
    let life_hit_pool = calc_life_hit_pool(
        life_recoverable,
        life,
        life_loss_prevented,
        life_loss_below_half,
    );

    let spirit = store
        .calc_value(s.spirit, r.spirit_base + base.gear_spirit, &ctx, sink)
        .round();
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

    let mana_regen_flat = store.sum(ModType::Base, s.mana_regen, &ctx, sink);
    let mana_regen_pct = 1.75 + store.sum(ModType::Base, s.mana_regen_pct, &ctx, sink);
    let mut mana_regen_inc = store.sum(ModType::Inc, s.mana_regen, &ctx, sink);
    let mut mana_regen_more = 1.0;
    if has_arcane_surge {
        match base.game {
            Game::Poe1 => mana_regen_inc += 30.0,
            Game::Poe2 => mana_regen_more *= 1.20,
        }
    }
    let mana_regen = (mana_regen_flat + mana * mana_regen_pct / 100.0)
        * (1.0 + mana_regen_inc / 100.0).max(0.0)
        * mana_regen_more;

    let es_regen_pct = store.sum(ModType::Base, s.es_regen_pct, &ctx, sink);
    let es_regen = energy_shield * es_regen_pct / 100.0;

    let tailwind_eva_inc = tailwind_stacks * 15.0;
    let eva_inc_global = store.sum(ModType::Inc, s.evasion, &ctx, sink)
        + tailwind_eva_inc
        + if no_attr_bonuses {
            0.0
        } else {
            (dex_val * r.evasion_inc_per_dex).floor()
        };
    let fort_arm_eva_more =
        1.0 + (fort_above_20 * store.sum(ModType::Base, s.armour_eva_more_per_fort_above_20, &ctx, sink)) / 100.0;
    let eva_more = store.more(s.evasion, &ctx, sink) * fort_arm_eva_more;
    let arm_inc_global = store.sum(ModType::Inc, s.armour, &ctx, sink);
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
        let ir_slot = |arm_v: f64,
                       eva_v: f64,
                       arm_st: Option<redux_mods::StatId>,
                       eva_st: Option<redux_mods::StatId>,
                       sink: &mut B|
         -> f64 {
            let s_arm_inc = arm_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let s_eva_inc = eva_st.map_or(0.0, |st| store.sum(ModType::Inc, st, &ctx, sink));
            let from_arm = if arm_v > 0.0 {
                arm_v * (1.0 + (arm_inc_global + s_arm_inc) / 100.0).max(0.0) * arm_more
            } else {
                0.0
            };
            let from_eva = if eva_v > 0.0 {
                eva_v
                    * (1.0 + (arm_inc_global + eva_inc_global + s_arm_inc + s_eva_inc) / 100.0)
                        .max(0.0)
                    * arm_more
                    * eva_more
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
            v * (1.0 + (arm_inc_global + s_inc) / 100.0).max(0.0) * arm_more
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
    let acc_base = (dex_val * r.acc_per_dex) + ((lvl - 1.0) * r.acc_per_level);
    let accuracy = store.calc_value(s.accuracy, acc_base, &ctx, sink).round();
    ctx.set_stat_value(s.accuracy, accuracy);
    if base.enemy.is_boss && store.flag(s.reveals_weaknesses, &ctx) {
        ctx.set_condition(conds.enemy_has_open_weakness, true);
        ctx.set_condition(conds.open_weakness_enemy_presence, true);
    }
    if base.skill.is_attack && store.flag(s.hit_chance_can_exceed_100, &ctx) {
        let uncapped = r.hit_chance_uncapped(accuracy, base.enemy.evasion);
        let excess = (uncapped - 100.0).max(0.0);
        if excess > 0.0 {
            ctx.set_stat_value(s.mult_excess_hit_chance, excess);
        }
    }

    let defl_from_eva =
        evasion * store.sum(ModType::Base, s.deflection_from_evasion_pct, &ctx, sink) / 100.0;
    let deflection = store.calc_value(s.deflection, defl_from_eva, &ctx, sink);
    let deflect_chance = r.deflect_chance(deflection, base.enemy.accuracy);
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

    let evade_frac = r.evade_chance(evasion, base.enemy.accuracy);
    let shield_blk_inc = store.sum(ModType::Inc, s.block_from_shield, &ctx, sink);
    let base_shield_blk = if base.gear_block > 0.0 {
        store
            .override_val(s.shield_base_block_override, &ctx, sink)
            .unwrap_or(base.gear_block)
    } else {
        base.gear_block
    };
    let eff_gear_block = (base_shield_blk * (1.0 + shield_blk_inc / 100.0).max(0.0)).floor();
    let block_cap = (75.0 + store.sum(ModType::Base, s.block_chance_max, &ctx, sink)).clamp(0.0, 90.0);
    let spell_block_cap = (75.0 + store.sum(ModType::Base, s.spell_block_chance_max, &ctx, sink)).clamp(0.0, 90.0);
    let lucky_block = store.flag(s.block_is_lucky, &ctx);
    let block_per_5_shield = store.sum(ModType::Base, s.block_per_5_shield_block, &ctx, sink);
    let block_mastery_bonus = if eff_gear_block > 0.0 && block_per_5_shield > 0.0 {
        (eff_gear_block / 5.0).floor() * block_per_5_shield
    } else {
        0.0
    };
    let dual_wield_doubled = base.game == Game::Poe1
        && base.combat.dual_wielding
        && store.flag(s.dual_wield_doubled, &ctx);
    let raw_block = store.calc_value(
        s.block_chance,
        eff_gear_block + block_mastery_bonus + if dual_wield_doubled { 20.0 } else { 0.0 },
        &ctx,
        sink,
    );
    let uncapped_block = if glancing_blows { raw_block * 2.0 } else { raw_block };
    let base_block = uncapped_block.clamp(0.0, block_cap);
    let block_overcap = (uncapped_block - block_cap).max(0.0);
    let block_chance = if lucky_block {
        let p = base_block / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        base_block
    };
    let vc_mult = store.sum(ModType::Base, s.versatile_combatant, &ctx, sink);
    let sblk_per_5 = store.sum(ModType::Base, s.spell_block_per_5_block, &ctx, sink);
    let sblk_from_atk = block_overcap * vc_mult
        + if base_block > 0.0 && sblk_per_5 > 0.0 {
            (base_block / 5.0).floor() * sblk_per_5
        } else {
            0.0
        };
    let raw_spell_block = store.calc_value(s.spell_block_chance, sblk_from_atk, &ctx, sink);
    let base_spell_block =
        (if glancing_blows { raw_spell_block * 2.0 } else { raw_spell_block }).clamp(0.0, spell_block_cap);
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

    let eff_fortification = fortification;
    let fortify_mult = if eff_fortification > 0.0 {
        (1.0 - eff_fortification / 100.0).max(0.0)
    } else {
        1.0
    };
    let taken_inc_all = store.sum(ModType::Inc, s.damage_taken, &ctx, sink);
    let taken_more_all = store.more(s.damage_taken, &ctx, sink) * fortify_mult;
    let taken_mult = |type_stat: redux_mods::StatId, sink: &mut B| -> f64 {
        let inc = taken_inc_all + store.sum(ModType::Inc, type_stat, &ctx, sink);
        let more = taken_more_all * store.more(type_stat, &ctx, sink);
        ((1.0 + inc / 100.0).max(0.0) * more).max(0.01)
    };
    let full_suppress_hit_mult = if base.game == Game::Poe1 && spell_suppression >= 100.0 {
        1.0 - (suppression_effect / 100.0) * 0.5
    } else {
        1.0
    };
    let phys_taken_mult = taken_mult(s.phys_damage_taken, sink) * full_suppress_hit_mult;
    let fire_taken_mult = taken_mult(s.fire_damage_taken, sink) * (1.0 - ele_dr) * full_suppress_hit_mult;
    let cold_taken_mult = taken_mult(s.cold_damage_taken, sink) * (1.0 - ele_dr) * full_suppress_hit_mult;
    let light_taken_mult = taken_mult(s.lightning_damage_taken, sink) * (1.0 - ele_dr) * full_suppress_hit_mult;
    let chaos_taken_mult = taken_mult(s.chaos_damage_taken, sink) * full_suppress_hit_mult;

    let mut shift_fire = store.sum(ModType::Base, s.phys_taken_as_fire, &ctx, sink).max(0.0) / 100.0;
    let mut shift_cold = store.sum(ModType::Base, s.phys_taken_as_cold, &ctx, sink).max(0.0) / 100.0;
    let mut shift_light = store.sum(ModType::Base, s.phys_taken_as_lightning, &ctx, sink).max(0.0) / 100.0;
    let mut shift_chaos = store.sum(ModType::Base, s.phys_taken_as_chaos, &ctx, sink).max(0.0) / 100.0;
    let shift_sum = shift_fire + shift_cold + shift_light + shift_chaos;
    if shift_sum > 1.0 {
        shift_fire /= shift_sum;
        shift_cold /= shift_sum;
        shift_light /= shift_sum;
        shift_chaos /= shift_sum;
    }
    let shift_phys = (1.0 - shift_sum).max(0.0);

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
    let es_for_life = if eldritch_battery && base.game == Game::Poe1 {
        0.0
    } else {
        energy_shield
    };
    let mom_pool_cap = if eldritch_battery && base.game == Game::Poe1 {
        mana_unreserved + energy_shield
    } else {
        mana_unreserved
    };
    let mom_mana_add = |hp: f64, extra_pct: f64| -> f64 {
        let frac = ((mom_pct + extra_pct).clamp(0.0, 100.0)) / 100.0;
        if frac <= 0.0 || mom_pool_cap <= 0.0 {
            return 0.0;
        }
        if frac >= 0.999 {
            mom_pool_cap
        } else {
            (hp * frac / (1.0 - frac)).min(mom_pool_cap)
        }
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
            .unwrap_or_else(|| es_bypass * 100.0 + store.sum(ModType::Base, s.chaos_es_bypass, &ctx, sink))
            .clamp(0.0, 100.0)
            / 100.0,
    };
    let chaos_es_mult = if base.game == Game::Poe2 && !store.flag(s.chaos_not_double_es, &ctx) {
        2.0
    } else {
        1.0
    };
    let combine_life_and_es = |base_life_pool: f64, es_avail: f64, bypass: f64, es_dmg_mult: f64| -> f64 {
        if es_avail <= 0.0 || bypass >= 1.0 {
            return base_life_pool;
        }
        if eternal_life {
            base_life_pool + es_avail / (1.0 - bypass).max(1e-6) / es_dmg_mult
        } else if bypass > 0.0 {
            let protected = es_avail / (1.0 - bypass) * bypass / es_dmg_mult;
            (base_life_pool - protected).max(0.0) + base_life_pool.min(protected) / bypass
        } else {
            base_life_pool + es_avail / es_dmg_mult
        }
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
        .max(if ceremonial { sorcery_ward } else { 0.0 });
    let ele_aegis = store
        .sum(ModType::Base, s.ele_aegis_value, &ctx, sink)
        .max(if !ceremonial { sorcery_ward } else { 0.0 });
    let guard_limit = store.sum(ModType::Base, s.guard_absorb_limit, &ctx, sink).max(0.0);
    let guard_rate = store
        .override_val(s.guard_absorb_rate, &ctx, sink)
        .unwrap_or(0.0)
        .clamp(0.0, 95.0)
        / 100.0;
    let guard_add = |base_pool: f64| -> f64 {
        if guard_limit <= 0.0 || guard_rate <= 0.0 {
            return 0.0;
        }
        guard_limit.min(base_pool * guard_rate / (1.0 - guard_rate))
    };
    let fire_mom_extra = store.sum(ModType::Base, s.fire_taken_from_mana, &ctx, sink);
    let cold_mom_extra = store.sum(ModType::Base, s.cold_taken_from_mana, &ctx, sink);
    let light_mom_extra = store.sum(ModType::Base, s.lightning_taken_from_mana, &ctx, sink);
    let chaos_mom_extra = store.sum(ModType::Base, s.chaos_taken_from_mana, &ctx, sink);

    let life_mom_phys = life_hit_pool + mom_mana_add(life_hit_pool, 0.0);
    let life_mom_fire = life_hit_pool + mom_mana_add(life_hit_pool, fire_mom_extra);
    let life_mom_cold = life_hit_pool + mom_mana_add(life_hit_pool, cold_mom_extra);
    let life_mom_light = life_hit_pool + mom_mana_add(life_hit_pool, light_mom_extra);
    let life_mom_chaos = life_hit_pool + mom_mana_add(life_hit_pool, chaos_mom_extra);

    let pool_phys_base =
        (combine_life_and_es(life_mom_phys, es_for_life, es_bypass, 1.0) + ward).max(1.0) + shared_aegis;
    let pool_phys = pool_phys_base + guard_add(pool_phys_base);
    let pool_fire_base = (combine_life_and_es(life_mom_fire, es_for_life, es_bypass, 1.0) + ward)
        .max(1.0)
        + shared_aegis.max(ele_aegis);
    let pool_fire = pool_fire_base + guard_add(pool_fire_base);
    let pool_cold_base = (combine_life_and_es(life_mom_cold, es_for_life, es_bypass, 1.0) + ward)
        .max(1.0)
        + shared_aegis.max(ele_aegis);
    let pool_cold = pool_cold_base + guard_add(pool_cold_base);
    let pool_light_base = (combine_life_and_es(life_mom_light, es_for_life, es_bypass, 1.0) + ward)
        .max(1.0)
        + shared_aegis.max(ele_aegis);
    let pool_light = pool_light_base + guard_add(pool_light_base);
    let pool_non_chaos = pool_phys;
    let pool_chaos = if ci {
        f64::INFINITY
    } else {
        let base_c = (combine_life_and_es(life_mom_chaos, es_for_life, chaos_es_bypass, chaos_es_mult)
            + ward)
            .max(1.0)
            + shared_aegis;
        base_c + guard_add(base_c)
    };

    let transcendence = store.flag(s.armour_applies_to_ele_instead, &ctx);
    let armour_for_phys = if transcendence { 0.0 } else { armour };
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
    let fire_res_mult =
        (1.0 - (fire_resist - base.enemy.fire_pen) / 100.0).max(0.01) * fire_taken_mult;
    let cold_res_mult =
        (1.0 - (cold_resist - base.enemy.cold_pen) / 100.0).max(0.01) * cold_taken_mult;
    let light_res_mult =
        (1.0 - (lightning_resist - base.enemy.lightning_pen) / 100.0).max(0.01) * light_taken_mult;
    let chaos_res_mult = if ci {
        0.0
    } else {
        (1.0 - chaos_resist / 100.0).max(0.01) * chaos_taken_mult
    };

    let ele_to_chaos = (store.sum(ModType::Base, s.ele_taken_as_chaos, &ctx, sink) / 100.0).clamp(0.0, 1.0);
    let cold_to_fire = (store.sum(ModType::Base, s.cold_taken_as_fire, &ctx, sink) / 100.0)
        .clamp(0.0, (1.0 - ele_to_chaos).max(0.0));
    let light_to_fire = (store.sum(ModType::Base, s.light_taken_as_fire, &ctx, sink) / 100.0)
        .clamp(0.0, (1.0 - ele_to_chaos).max(0.0));

    let eff_fire_mult = fire_res_mult * (1.0 - ele_to_chaos) + chaos_res_mult * ele_to_chaos;
    let eff_cold_mult = cold_res_mult * (1.0 - ele_to_chaos - cold_to_fire).max(0.0)
        + fire_res_mult * cold_to_fire
        + chaos_res_mult * ele_to_chaos;
    let eff_light_mult = light_res_mult * (1.0 - ele_to_chaos - light_to_fire).max(0.0)
        + fire_res_mult * light_to_fire
        + chaos_res_mult * ele_to_chaos;

    let phys_max_hit = solve_shifted_phys_max_hit(
        pool_phys,
        armour_for_phys,
        r.armour_hit_factor,
        flat_pdr,
        shift_phys,
        phys_taken_mult,
        shift_fire * fire_res_mult
            + shift_cold * cold_res_mult
            + shift_light * light_res_mult
            + shift_chaos * chaos_res_mult,
    );

    let ele_max_hit = |pool_e: f64, mult: f64, arm_pct: f64| -> f64 {
        if arm_pct > 0.0 {
            solve_armour_max_hit(pool_e / mult, armour * arm_pct, r.armour_hit_factor, 0.0)
        } else {
            (pool_e / mult).round()
        }
    };
    let fire_max_hit = ele_max_hit(pool_fire, eff_fire_mult.max(0.001), armour_fire_pct);
    let cold_max_hit = ele_max_hit(pool_cold, eff_cold_mult.max(0.001), armour_cold_pct);
    let lightning_max_hit = ele_max_hit(pool_light, eff_light_mult.max(0.001), armour_light_pct);
    let chaos_max_hit = if ci {
        f64::INFINITY
    } else {
        (pool_chaos / chaos_res_mult).round()
    };

    let enemy_crit_chance = (base.enemy.crit_chance * (1.0 - evade_frac * 0.5)).clamp(0.0, 100.0);
    let enemy_crit_effect = 1.0 + (enemy_crit_chance / 100.0) * (base.enemy.crit_damage / 100.0);

    let e_phys_in = base.enemy.phys_damage;
    let e_fire_in = base.enemy.fire_damage;
    let e_cold_in = base.enemy.cold_damage;
    let e_light_in = base.enemy.lightning_damage;
    let e_chaos_in = base.enemy.chaos_damage;
    let total_enemy_dmg_in = (e_phys_in + e_fire_in + e_cold_in + e_light_in + e_chaos_in).max(1.0);

    let e_phys = e_phys_in * enemy_crit_effect;
    let e_fire = e_fire_in * enemy_crit_effect;
    let e_cold = e_cold_in * enemy_crit_effect;
    let e_light = e_light_in * enemy_crit_effect;
    let e_chaos = e_chaos_in * enemy_crit_effect;

    let shifted_phys_raw = e_phys * shift_phys;
    let pdr_frac = (r.armour_mitigation(armour_for_phys, shifted_phys_raw.max(1.0)) + flat_pdr).clamp(0.0, 0.90);
    let phys_taken_hit = shifted_phys_raw * (1.0 - pdr_frac) * phys_taken_mult;

    let ele_arm_mit = |raw_dmg: f64, arm_pct: f64| -> f64 {
        if arm_pct > 0.0 {
            r.armour_mitigation(armour * arm_pct, raw_dmg.max(1.0))
        } else {
            0.0
        }
    };
    let fire_raw = e_fire * (1.0 - ele_to_chaos)
        + e_cold * cold_to_fire
        + e_light * light_to_fire
        + e_phys * shift_fire;
    let cold_raw = e_cold * (1.0 - ele_to_chaos - cold_to_fire).max(0.0) + e_phys * shift_cold;
    let light_raw = e_light * (1.0 - ele_to_chaos - light_to_fire).max(0.0) + e_phys * shift_light;
    let chaos_raw = e_chaos + (e_fire + e_cold + e_light) * ele_to_chaos + e_phys * shift_chaos;

    let fire_taken_hit = fire_raw * (1.0 - ele_arm_mit(fire_raw, armour_fire_pct)) * fire_res_mult;
    let cold_taken_hit = cold_raw * (1.0 - ele_arm_mit(cold_raw, armour_cold_pct)) * cold_res_mult;
    let light_taken_hit = light_raw * (1.0 - ele_arm_mit(light_raw, armour_light_pct)) * light_res_mult;
    let chaos_taken_hit = chaos_raw * chaos_res_mult;

    let block_taken_base = store.sum(ModType::Base, s.block_effect_taken, &ctx, sink);
    let block_mit_pct = if block_taken_base > 0.0 {
        (100.0 - block_taken_base).clamp(0.0, 100.0)
    } else if glancing_blows {
        35.0
    } else {
        100.0
    };
    let avg_block_frac = match base.game {
        Game::Poe1 => (block_chance + spell_block_chance) * 0.5 / 100.0,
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
    let hit_scale = (block_effect * suppression_effect * deflect_effect_mult).max(0.01);

    let dmg_non_chaos_per_hit = (phys_taken_hit + fire_taken_hit + cold_taken_hit + light_taken_hit) * hit_scale;
    let dmg_chaos_per_hit = chaos_taken_hit * hit_scale;
    let life_pool_ehp = (life_mom_phys + ward).max(1.0) + shared_aegis + guard_add(life_mom_phys + ward + shared_aegis);
    let num_mitigated_hits = if eternal_life && es_for_life > 0.0 {
        let es_drain = dmg_non_chaos_per_hit * (1.0 - es_bypass)
            + dmg_chaos_per_hit * (1.0 - chaos_es_bypass) * chaos_es_mult;
        let hits_es = if es_drain > 0.0 { es_for_life / es_drain } else { 0.0 };
        let rem_pool = life_pool_ehp + ele_aegis * 0.75;
        hits_es + rem_pool / (dmg_non_chaos_per_hit + dmg_chaos_per_hit).max(1e-6)
    } else {
        match base.game {
            Game::Poe1 => {
                let (life_gain_hit, es_gain_hit) = if !base.combat.disable_ehp_gain_on_block && avg_block_frac > 0.0 {
                    let unmit_total = (phys_taken_hit + fire_taken_hit + cold_taken_hit + light_taken_hit + chaos_taken_hit).max(1e-6);
                    if (pool_non_chaos + ele_aegis) / unmit_total > 1.0 {
                        let lg = (store.sum(ModType::Base, s.life_on_block, &ctx, sink)
                            + life * store.sum(ModType::Base, s.life_on_block_pct, &ctx, sink) / 100.0)
                            * avg_block_frac;
                        let eg = (store.sum(ModType::Base, s.es_on_block, &ctx, sink)
                            + energy_shield * store.sum(ModType::Base, s.es_on_block_pct, &ctx, sink) / 100.0
                            + armour * store.sum(ModType::Base, s.es_on_block_armour_pct, &ctx, sink) / 100.0)
                            * avg_block_frac;
                        (lg.max(0.0), eg.max(0.0))
                    } else {
                        (0.0, 0.0)
                    }
                } else {
                    (0.0, 0.0)
                };
                let missing_life_before_pct = if !base.combat.disable_ehp_gain_on_block {
                    let unmit_total = (phys_taken_hit + fire_taken_hit + cold_taken_hit + light_taken_hit + chaos_taken_hit).max(1e-6);
                    if (pool_non_chaos + ele_aegis) / unmit_total > 1.0 {
                        store.sum(ModType::Base, s.missing_life_before_hit, &ctx, sink).clamp(0.0, 90.0) / 100.0
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let es_drain = dmg_non_chaos_per_hit * (1.0 - es_bypass)
                    + if ci { 0.0 } else { dmg_chaos_per_hit * (1.0 - chaos_es_bypass) };
                let life_bypass_drain = dmg_non_chaos_per_hit * es_bypass
                    + if ci { 0.0 } else { dmg_chaos_per_hit * chaos_es_bypass };
                let net_es_drain = (es_drain - es_gain_hit).max(es_drain * 0.04);
                let hits_es_depleted = if es_for_life > 0.0 && es_drain > 0.0 {
                    es_for_life / net_es_drain
                } else {
                    0.0
                };
                let total_hit_dmg = dmg_non_chaos_per_hit + if ci { 0.0 } else { dmg_chaos_per_hit };
                let defiance_heal = if missing_life_before_pct > 0.0 {
                    (life_unreserved * 0.5 * missing_life_before_pct).min(total_hit_dmg * 0.90)
                } else {
                    0.0
                };
                let net_life_bypass = (life_bypass_drain - life_gain_hit - defiance_heal).max(life_bypass_drain * 0.04);
                let net_life_full = (total_hit_dmg - life_gain_hit - es_gain_hit - defiance_heal).max(total_hit_dmg * 0.04);
                let rem_pool_base = life_pool_ehp + ele_aegis;
                let bypass_pool = if chaos_mom_extra > 0.0 {
                    (life_mom_chaos + ward).max(1.0) + shared_aegis + guard_add(life_mom_chaos + ward + shared_aegis) + ele_aegis
                } else {
                    rem_pool_base
                };
                if life_bypass_drain > 0.0 && bypass_pool / net_life_bypass <= hits_es_depleted {
                    bypass_pool / net_life_bypass
                } else {
                    let rem_life = (bypass_pool - hits_es_depleted * net_life_bypass).max(0.0);
                    hits_es_depleted + rem_life / net_life_full.max(1e-6)
                }
            }
            Game::Poe2 => {
                let es_drain = dmg_non_chaos_per_hit * (1.0 - es_bypass)
                    + dmg_chaos_per_hit * (1.0 - chaos_es_bypass) * chaos_es_mult;
                let life_bypass_drain = dmg_non_chaos_per_hit * es_bypass
                    + dmg_chaos_per_hit * chaos_es_bypass;
                let hits_es = if es_for_life > 0.0 && es_drain > 0.0 {
                    es_for_life / es_drain
                } else {
                    0.0
                };
                let rem_pool = life_pool_ehp + ele_aegis * 0.75;
                if life_bypass_drain > 0.0 && rem_pool / life_bypass_drain <= hits_es {
                    rem_pool / life_bypass_drain
                } else {
                    let rem_life = (rem_pool - hits_es * life_bypass_drain).max(0.0);
                    hits_es + rem_life / (dmg_non_chaos_per_hit + dmg_chaos_per_hit).max(1e-6)
                }
            }
        }
    };

    let atk_dodge = store.sum(ModType::Base, s.attack_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let spl_dodge = store.sum(ModType::Base, s.spell_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let elusive_avoid = if base.game == Game::Poe1 && ctx.condition(conds.elusive) {
        let e_eff = (1.0 + store.sum(ModType::Inc, s.elusive_effect, &ctx, sink) / 100.0).max(0.0);
        (15.0 * e_eff).floor()
    } else {
        0.0
    };
    let avoid_all = (store.sum(ModType::Base, s.avoid_all_damage, &ctx, sink) + elusive_avoid)
        .clamp(0.0, 90.0)
        / 100.0;
    let avg_evade_not_hit = match base.game {
        Game::Poe1 => evade_frac * 0.5,
        Game::Poe2 => evade_frac,
    };
    let avg_dodge = (atk_dodge + spl_dodge) * 0.5;
    let hit_through_prob = ((1.0 - avg_evade_not_hit) * (1.0 - avg_dodge) * (1.0 - avoid_all)).max(0.05);
    let total_num_hits = num_mitigated_hits / hit_through_prob;
    let total_ehp = (total_num_hits * total_enemy_dmg_in).round();

    let action_speed_inc = store.sum(ModType::Inc, s.action_speed, &ctx, sink)
        + if has_poe1_tailwind { 8.0 } else { 0.0 };
    let action_speed_mult = (1.0 + action_speed_inc / 100.0).max(0.25);

    let onslaught_ms = if has_onslaught {
        let base_ms = match base.game {
            Game::Poe1 => 20.0,
            Game::Poe2 => 10.0,
        };
        (base_ms * base.onslaught_scale).floor()
    } else {
        0.0
    };
    let adr_ms = if has_adrenaline { 25.0 } else { 0.0 };
    let tailwind_ms = tailwind_stacks * 1.0;
    let ms_inc = store.sum(ModType::Inc, s.movement_speed, &ctx, sink) + onslaught_ms + adr_ms + tailwind_ms;
    let ms_more = store.more(s.movement_speed, &ctx, sink);
    let movement_speed_mod = match base.game {
        Game::Poe1 => {
            (1.0 + (ms_inc - base.movement_penalty) / 100.0).max(0.0) * ms_more * action_speed_mult
        }
        Game::Poe2 => {
            let v = (1.0 - base.movement_penalty / 100.0)
                * (1.0 + ms_inc / 100.0).max(0.0)
                * ms_more
                * action_speed_mult;
            (v * 1000.0).round() / 1000.0
        }
    };

    let eff = base.skill.damage_effectiveness;
    let eb_min = store.sum(ModType::Base, s.energy_blade_min, &ctx, sink);
    let eb_max = store.sum(ModType::Base, s.energy_blade_max, &ctx, sink);
    let use_energy_blade = base.skill.is_attack && eb_max > 0.0;
    let eb_mult = if use_energy_blade {
        store.more(s.energy_blade_damage, &ctx, sink) * eff
    } else {
        0.0
    };
    let min_dmg_more = store.more(s.min_damage, &ctx, sink);
    let max_dmg_more = store.more(s.max_damage, &ctx, sink);
    let add_avg = |min_stat, max_stat, base_min: f64, base_max: f64, sink: &mut B| -> f64 {
        let lo = (base_min + store.sum(ModType::Base, min_stat, &ctx, sink) * eff) * min_dmg_more;
        let hi = (base_max + store.sum(ModType::Base, max_stat, &ctx, sink) * eff) * max_dmg_more;
        ((lo + hi) * 0.5).max(0.0)
    };
    let weapon_acc_phys = if base.skill.is_attack && base.skill.weapon_accuracy_flat > 0.0 {
        let pct = store.sum(ModType::Base, s.weapon_acc_as_phys_pct, &ctx, sink);
        if pct > 0.0 {
            (base.skill.weapon_accuracy_flat * pct / 100.0).floor() * eff
        } else {
            0.0
        }
    } else {
        0.0
    };
    let pride_impale_extra = if base.reservation.has_pride {
        store.sum(ModType::Base, s.pride_impale_stacks, &ctx, sink)
    } else {
        0.0
    };
    let impale_stacks_for_mom = (5.0
        + store.sum(ModType::Base, s.impale_stacks_max, &ctx, sink)
        + pride_impale_extra)
        .max(0.0);
    let (mom_phys_min, mom_phys_max) = if base.game == Game::Poe1
        && base.skill.is_attack
        && store.sum(ModType::Base, s.impale_chance, &ctx, sink) > 0.0
    {
        (
            store.sum(ModType::Base, s.phys_min_per_impale, &ctx, sink) * impale_stacks_for_mom * eff,
            store.sum(ModType::Base, s.phys_max_per_impale, &ctx, sink) * impale_stacks_for_mom * eff,
        )
    } else {
        (0.0, 0.0)
    };
    let (mana_chaos_min, mana_chaos_max) = if base.skill.is_attack {
        let m100 = (mana / 100.0).floor();
        (
            store.sum(ModType::Base, s.atk_chaos_min_per_100_mana, &ctx, sink) * m100 * eff,
            store.sum(ModType::Base, s.atk_chaos_max_per_100_mana, &ctx, sink) * m100 * eff,
        )
    } else {
        (0.0, 0.0)
    };
    let ephem_light_max = if base.skill.is_attack {
        let pct = store.sum(ModType::Base, s.weapon_max_light_pct_of_es, &ctx, sink);
        if pct > 0.0 {
            let mh_mult = if base.skill.skill_id == "DualStrikeAltX" { 1.5 } else { 1.0 };
            (energy_shield * pct / 100.0).floor() * eff * mh_mult
        } else {
            0.0
        }
    } else {
        0.0
    };
    let (raw_phys, raw_fire, raw_cold, raw_light, raw_chaos) = if use_energy_blade {
        (
            add_avg(s.phys_min, s.phys_max, mom_phys_min, mom_phys_max, sink),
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
                base.skill.base_phys_min + weapon_acc_phys + mom_phys_min,
                base.skill.base_phys_max + weapon_acc_phys + mom_phys_max,
                sink,
            ),
            add_avg(s.fire_min, s.fire_max, base.skill.base_fire_min, base.skill.base_fire_max, sink),
            add_avg(s.cold_min, s.cold_max, base.skill.base_cold_min, base.skill.base_cold_max, sink),
            add_avg(
                s.lightning_min,
                s.lightning_max,
                base.skill.base_lightning_min,
                base.skill.base_lightning_max + ephem_light_max,
                sink,
            ),
            add_avg(
                s.chaos_min,
                s.chaos_max,
                base.skill.base_chaos_min + mana_chaos_min,
                base.skill.base_chaos_max + mana_chaos_max,
                sink,
            ),
        )
    };

    let sk_c_fire = store.sum(ModType::Base, s.skill_phys_to_fire, &ctx, sink).max(0.0) / 100.0;
    let sk_c_cold = store.sum(ModType::Base, s.skill_phys_to_cold, &ctx, sink).max(0.0) / 100.0;
    let sk_c_light = store.sum(ModType::Base, s.skill_phys_to_lightning, &ctx, sink).max(0.0) / 100.0;
    let sk_c_chaos = store.sum(ModType::Base, s.skill_phys_to_chaos, &ctx, sink).max(0.0) / 100.0;
    let sk_sum = sk_c_fire + sk_c_cold + sk_c_light + sk_c_chaos;
    let avatar_of_fire = store.flag(s.avatar_of_fire, &ctx);
    let mut g_fire = store.sum(ModType::Base, s.phys_to_fire, &ctx, sink).max(0.0) / 100.0;
    if avatar_of_fire {
        g_fire += 0.50;
    }
    let (mut c_fire, mut c_cold, mut c_light, mut c_chaos) = if sk_sum > 1.0 {
        (sk_c_fire / sk_sum, sk_c_cold / sk_sum, sk_c_light / sk_sum, sk_c_chaos / sk_sum)
    } else {
        let mut g_cold = store.sum(ModType::Base, s.phys_to_cold, &ctx, sink).max(0.0) / 100.0;
        let mut g_light = store.sum(ModType::Base, s.phys_to_lightning, &ctx, sink).max(0.0) / 100.0;
        let mut g_chaos = store.sum(ModType::Base, s.phys_to_chaos, &ctx, sink).max(0.0) / 100.0;
        if has_unholy_might && base.game == Game::Poe1 {
            g_chaos += 1.0;
        }
        let rem_cap = (1.0 - sk_sum).max(0.0);
        let g_sum = g_fire + g_cold + g_light + g_chaos;
        if g_sum > rem_cap && g_sum > 0.0 {
            let scale = rem_cap / g_sum;
            g_fire *= scale;
            g_cold *= scale;
            g_light *= scale;
            g_chaos *= scale;
        }
        (sk_c_fire + g_fire, sk_c_cold + g_cold, sk_c_light + g_light, sk_c_chaos + g_chaos)
    };
    let c_sum = (c_fire + c_cold + c_light + c_chaos).min(1.0);
    if c_sum > 1.0 {
        c_fire /= c_sum;
        c_cold /= c_sum;
        c_light /= c_sum;
        c_chaos /= c_sum;
    }
    let all_as_phys = store.sum(ModType::Base, s.all_as_extra_phys, &ctx, sink).max(0.0) / 100.0;
    let phys_rem = raw_phys * (1.0 - c_sum.min(1.0) + all_as_phys);

    let archmage_pct_per_100 =
        store.sum(ModType::Base, s.archmage_extra_lightning_per_100_mana, &ctx, sink);
    let archmage_extra_light = if archmage_pct_per_100 > 0.0 && base.skill.is_spell {
        (mana / 100.0).floor() * archmage_pct_per_100 / 100.0
    } else {
        0.0
    };
    let unholy_poe2_chaos = if has_unholy_might && base.game == Game::Poe2 {
        0.30
    } else {
        0.0
    };

    let block_extra_fire =
        block_chance * store.sum(ModType::Base, s.all_as_extra_fire_per_block, &ctx, sink) / 100.0;
    let mut all_as_fire =
        store.sum(ModType::Base, s.all_as_extra_fire, &ctx, sink).max(0.0) / 100.0 + block_extra_fire;
    let mut all_as_cold = store.sum(ModType::Base, s.all_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let mut all_as_light =
        store.sum(ModType::Base, s.all_as_extra_lightning, &ctx, sink).max(0.0) / 100.0
            + archmage_extra_light;
    let mut all_as_chaos =
        store.sum(ModType::Base, s.all_as_extra_chaos, &ctx, sink).max(0.0) / 100.0 + unholy_poe2_chaos;
    let mut ele_as_fire = store.sum(ModType::Base, s.ele_as_extra_fire, &ctx, sink).max(0.0) / 100.0;
    let mut ele_as_cold = store.sum(ModType::Base, s.ele_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let mut ele_as_light = store.sum(ModType::Base, s.ele_as_extra_lightning, &ctx, sink).max(0.0) / 100.0;
    let mut ele_as_chaos = store.sum(ModType::Base, s.ele_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let mut p_extra_fire = store.sum(ModType::Base, s.phys_as_extra_fire, &ctx, sink).max(0.0) / 100.0;
    let mut p_extra_cold = store.sum(ModType::Base, s.phys_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let mut p_extra_light = store.sum(ModType::Base, s.phys_as_extra_lightning, &ctx, sink).max(0.0) / 100.0;
    let mut p_extra_chaos = store.sum(ModType::Base, s.phys_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    if store.flag(s.damage_gain_is_only_cold, &ctx) {
        all_as_cold += all_as_fire + all_as_light + all_as_chaos;
        all_as_fire = 0.0;
        all_as_light = 0.0;
        all_as_chaos = 0.0;
        ele_as_cold += ele_as_fire + ele_as_light + ele_as_chaos;
        ele_as_fire = 0.0;
        ele_as_light = 0.0;
        ele_as_chaos = 0.0;
        p_extra_cold += p_extra_fire + p_extra_light + p_extra_chaos;
        p_extra_fire = 0.0;
        p_extra_light = 0.0;
        p_extra_chaos = 0.0;
    }
    let extra_fire = raw_phys * p_extra_fire;
    let extra_cold = raw_phys * p_extra_cold;
    let extra_light = raw_phys * p_extra_light;
    let extra_chaos = raw_phys * p_extra_chaos;

    let l_to_c = store.sum(ModType::Base, s.lightning_to_cold, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let l_to_f = if avatar_of_fire { (0.50_f64).min(1.0 - l_to_c) } else { 0.0 };
    let l_to_ch = (store.sum(ModType::Base, s.lightning_to_chaos, &ctx, sink) / 100.0)
        .clamp(0.0, (1.0 - l_to_c - l_to_f).max(0.0));
    let c_to_f = (store.sum(ModType::Base, s.cold_to_fire, &ctx, sink) / 100.0
        + if avatar_of_fire { 0.50 } else { 0.0 })
    .clamp(0.0, 1.0);
    let f_to_ch = store.sum(ModType::Base, s.fire_to_chaos, &ctx, sink).clamp(0.0, 100.0) / 100.0;

    let pre_light = raw_light + raw_phys * c_light + extra_light;
    let light_rem = pre_light * (1.0 - l_to_c - l_to_f - l_to_ch).max(0.0);
    let pre_cold = raw_cold + raw_phys * c_cold + extra_cold + pre_light * l_to_c;
    let cold_rem = pre_cold * (1.0 - c_to_f);
    let pre_fire = raw_fire + raw_phys * c_fire + extra_fire + pre_cold * c_to_f + pre_light * l_to_f;
    let fire_rem = pre_fire * (1.0 - f_to_ch);
    let pre_ele = light_rem + cold_rem + fire_rem;
    let pre_all = phys_rem
        + pre_ele
        + raw_chaos
        + raw_phys * c_chaos
        + extra_chaos
        + pre_light * l_to_ch
        + pre_fire * f_to_ch;

    let frenzy_more = if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        1.0 + 0.04 * frenzy_charges
    } else {
        1.0
    };
    let rage_more = if rage_effect_stacks > 0.0 && base.skill.is_attack {
        1.0 + rage_effect_stacks / 100.0
    } else {
        1.0
    };
    let arcane_surge_effect_mult =
        (1.0 + store.sum(ModType::Inc, s.arcane_surge_effect, &ctx, sink) / 100.0).max(0.0);
    let arcane_surge_more = if has_arcane_surge && base.skill.is_spell && base.game == Game::Poe1 {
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
        match n {
            1 => (1.0 + r1) / 2.0,
            2 => (1.0 + r1 + r2) / 3.0,
            _ => (1.0 + r1 + r2 + r3) / 4.0,
        }
    } else {
        1.0
    };
    let adr_dmg_inc = if has_adrenaline { 100.0 } else { 0.0 };

    let spell_to_atk_inc = if base.skill.is_attack
        && store.flag(s.spell_damage_applies_to_attacks, &ctx)
    {
        let mult_pct = store
            .override_val(s.improved_spell_damage_applies_to_attacks, &ctx, sink)
            .unwrap_or(100.0);
        let mut spell_only_ctx = ctx.clone();
        spell_only_ctx.flags = (spell_only_ctx.flags & !ModFlags::ATTACK) | ModFlags::SPELL;
        let with_spell = store.sum(ModType::Inc, s.damage, &spell_only_ctx, sink);
        let mut generic_ctx = ctx.clone();
        generic_ctx.flags &= !(ModFlags::ATTACK | ModFlags::SPELL);
        let without_spell = store.sum(ModType::Inc, s.damage, &generic_ctx, sink);
        (with_spell - without_spell).max(0.0) * (mult_pct / 100.0)
    } else {
        0.0
    };

    let proj_speed_to_bow_inc = if base.skill.flags.contains(ModFlags::BOW)
        && store.flag(s.proj_speed_applies_to_bow_dmg, &ctx)
    {
        store.sum(ModType::Inc, s.projectile_speed, &ctx, sink)
    } else {
        0.0
    };
    let melee_str_phys_inc = if base.skill.flags.contains(ModFlags::MELEE) {
        (str_val * r.melee_phys_inc_per_str).floor()
    } else {
        0.0
    };

    let transfig_inc = (if base.skill.is_attack && store.flag(s.transfig_body, &ctx) {
        (life_inc * 0.30).floor()
    } else {
        0.0
    }) + (if store.flag(s.transfig_mind, &ctx) {
        (mana_inc * 0.30).floor()
    } else {
        0.0
    }) + (if base.skill.is_spell && store.flag(s.transfig_soul, &ctx) {
        (es_inc_global * 0.30).floor()
    } else {
        0.0
    });

    let can_exert = base.game == Game::Poe1
        && base.skill.is_attack
        && base.skill.flags.contains(ModFlags::MELEE)
        && !base.skill.is_channeled
        && base.reservation.exerting_warcry_count > 0;
    let (exert_inc, exert_more) = if can_exert {
        let wc = base.reservation.exerting_warcry_count as f64;
        let inc = store.sum(ModType::Inc, s.exert_increase, &ctx, sink);
        let m_base = store.more(s.exert_increase, &ctx, sink)
            * store.more(s.exert_attack_increase, &ctx, sink);
        let oe_per = (store.more(s.overexertion_more, &ctx, sink) - 1.0) * 100.0;
        let ec_per = (store.more(s.echoes_exert_more, &ctx, sink) - 1.0) * 100.0;
        let m_oe = if oe_per > 0.0 { 1.0 + (oe_per * wc) / 100.0 } else { 1.0 };
        let m_ec = if ec_per > 0.0 { 1.0 + (ec_per * wc) / 100.0 } else { 1.0 };
        (inc, m_base * m_oe * m_ec)
    } else {
        (0.0, 1.0)
    };
    let fist_of_war_pct = store.sum(ModType::Base, s.fist_of_war_more, &ctx, sink);
    let fist_of_war_more = if base.game == Game::Poe1
        && base.skill.is_attack
        && base.skill.flags.contains(ModFlags::MELEE)
        && fist_of_war_pct > 0.0
    {
        1.0 + (fist_of_war_pct / 100.0) * 0.35
    } else {
        1.0
    };

    let minion_dmg_inc = if base.skill.is_minion
        || store.flag(s.minion_dmg_applies_to_player, &ctx)
    {
        store.sum(ModType::Inc, s.minion_damage, &ctx, sink)
    } else {
        0.0
    };
    let minion_dmg_more = if base.skill.is_minion {
        store.more(s.minion_damage, &ctx, sink) * (1.0 - base.skill.minion_damage_fixup).max(0.1)
    } else {
        1.0
    };
    let brand_dmg_inc = if base.skill.is_brand {
        store.sum(ModType::Inc, s.brand_damage, &ctx, sink)
    } else {
        0.0
    };
    let shield_skill_inc = if base.skill.is_shield_skill {
        store.sum(ModType::Inc, s.shield_skill_damage, &ctx, sink)
            + (block_chance / 2.0).floor()
                * store.sum(ModType::Base, s.shield_skill_dmg_per_2_block, &ctx, sink)
    } else {
        0.0
    };
    let grenade_dmg_inc = if base.skill.is_grenade {
        store.sum(ModType::Inc, s.grenade_damage, &ctx, sink)
    } else {
        0.0
    };
    let iron_will_inc = if base.game == Game::Poe1
        && base.skill.is_spell
        && store.flag(s.iron_will, &ctx)
    {
        (str_val / 5.0).floor()
    } else {
        0.0
    };
    let trap_mine_inc = if base.skill.flags.contains(ModFlags::MINE) {
        store.sum(ModType::Inc, s.mine_damage, &ctx, sink)
    } else if base.skill.flags.contains(ModFlags::TRAP) {
        store.sum(ModType::Inc, s.trap_damage, &ctx, sink)
    } else {
        0.0
    };
    let gen_inc = store.sum(ModType::Inc, s.damage, &ctx, sink)
        + spell_to_atk_inc
        + proj_speed_to_bow_inc
        + transfig_inc
        + adr_dmg_inc
        + exert_inc
        + minion_dmg_inc
        + brand_dmg_inc
        + shield_skill_inc
        + grenade_dmg_inc
        + iron_will_inc
        + trap_mine_inc;
    let point_blank_more = if base.skill.is_attack
        && base.skill.flags.contains(ModFlags::PROJECTILE)
        && store.flag(s.point_blank, &ctx)
    {
        1.30
    } else {
        1.0
    };
    let far_shot_more = if base.skill.is_attack
        && base.skill.flags.contains(ModFlags::PROJECTILE)
        && store.flag(s.far_shot, &ctx)
    {
        1.20
    } else {
        1.0
    };
    let ruthless_hit_pct = store.sum(ModType::Base, s.ruthless_hit_more, &ctx, sink);
    let ruthless_hit_more = if ruthless_hit_pct > 0.0 {
        1.0 + (ruthless_hit_pct / 100.0) / 3.0
    } else {
        1.0
    };
    let eviscerate_strikes = if base.skill.eviscerate_strikes_per_charge > 0.0 {
        base.skill.eviscerate_strikes_per_charge * frenzy_charges.max(1.0)
    } else {
        0.0
    };
    let eviscerate_dmg_more = if eviscerate_strikes > 1.0 {
        1.0 + (eviscerate_strikes - 1.0) * 0.025
    } else {
        1.0
    };
    let eviscerate_speed_more = if eviscerate_strikes > 0.0 {
        eviscerate_strikes / (1.0 + eviscerate_strikes / 5.8)
    } else {
        1.0
    };
    let storm_plant_more = if base.skill.is_storm_or_plant {
        store.more(s.storm_plant_more, &ctx, sink)
    } else {
        1.0
    };
    let totem_dmg_more = if base.skill.flags.contains(ModFlags::TOTEM) {
        let per_t = store.sum(ModType::Base, s.dmg_more_per_totem, &ctx, sink);
        if per_t > 0.0 {
            let t_cnt = (1.0 + store.sum(ModType::Base, s.active_totem_limit, &ctx, sink)).max(1.0);
            1.0 + (per_t * t_cnt) / 100.0
        } else {
            1.0
        }
    } else {
        1.0
    };
    let gen_more = store.more(s.damage, &ctx, sink)
        * frenzy_more
        * rage_more
        * arcane_surge_more
        * repeat_avg_more
        * point_blank_more
        * far_shot_more
        * ruthless_hit_more
        * exert_more
        * fist_of_war_more
        * eviscerate_dmg_more
        * minion_dmg_more
        * storm_plant_more
        * totem_dmg_more;
    let eo_ele_more = if elemental_overload && ctx.condition(conds.crit_recently) {
        1.40
    } else {
        1.0
    };
    let res_above_75 =
        (fire_resist - 75.0).max(0.0) + (cold_resist - 75.0).max(0.0) + (lightning_resist - 75.0).max(0.0);
    let nebulis_ele_inc = res_above_75 * store.sum(ModType::Base, s.ele_dmg_per_res_above_75, &ctx, sink);
    let ele_inc = store.sum(ModType::Inc, s.elemental_damage, &ctx, sink) + nebulis_ele_inc;
    let ele_more = store.more(s.elemental_damage, &ctx, sink) * eo_ele_more;
    let ele_pen = store.sum(ModType::Base, s.elemental_penetration, &ctx, sink);

    let shock_inc = if ctx.condition(conds.enemy_shocked) {
        base.combat.shock_val.unwrap_or(match base.game {
            Game::Poe1 => 15.0,
            Game::Poe2 => 20.0,
        })
    } else {
        0.0
    };
    let base_exposure: f64 = match base.game {
        Game::Poe1 => -10.0,
        Game::Poe2 => -20.0,
    };
    let exposure_eff =
        (1.0 + store.sum(ModType::Inc, s.exposure_effect, &ctx, sink) / 100.0).max(0.0);
    let exposure_val = (store
        .override_val(s.exposure_min, &ctx, sink)
        .map_or(base_exposure, |m| base_exposure.min(m))
        * exposure_eff)
        .trunc();
    let has_fire_exp = base.combat.fire_exposure || base.reservation.frost_bomb_ele_exposure;
    let has_cold_exp = base.combat.cold_exposure
        || base.reservation.frost_bomb_ele_exposure
        || base.reservation.frost_bomb_cold_exposure;
    let has_light_exp = base.combat.lightning_exposure || base.reservation.frost_bomb_ele_exposure;
    let eff_enemy_fire_res = base.enemy.fire_resist
        + store.sum(ModType::Base, s.enemy_fire_resist, &ctx, sink)
        + if has_fire_exp { exposure_val } else { 0.0 };
    let eff_enemy_cold_res = base.enemy.cold_resist
        + store.sum(ModType::Base, s.enemy_cold_resist, &ctx, sink)
        + if has_cold_exp { exposure_val } else { 0.0 };
    let eff_enemy_light_res = base.enemy.lightning_resist
        + store.sum(ModType::Base, s.enemy_lightning_resist, &ctx, sink)
        + if has_light_exp { exposure_val } else { 0.0 };
    let eff_enemy_chaos_res =
        base.enemy.chaos_resist + store.sum(ModType::Base, s.enemy_chaos_resist, &ctx, sink);

    let enemy_proj_inc = if base.skill.flags.contains(ModFlags::PROJECTILE) {
        store.sum(ModType::Inc, s.enemy_proj_taken, &ctx, sink)
    } else {
        0.0
    };
    let unnerve_inc = if base.skill.is_spell && ctx.condition(conds.enemy_unnerved) {
        10.0
    } else {
        0.0
    };
    let intimidate_inc = if base.skill.is_attack && ctx.condition(conds.enemy_intimidated) {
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
    let chill_cold_inc = if ctx.condition(conds.enemy_chilled) && store.flag(s.chill_cold_taken, &ctx) {
        base.combat.enemy_chill_effect.max(15.0)
    } else {
        0.0
    };
    let enemy_taken_inc_all = store.sum(ModType::Inc, s.enemy_damage_taken, &ctx, sink)
        + enemy_proj_inc
        + shock_inc
        + unnerve_inc
        + intimidate_inc
        + if fba_all_hits { fba_inc } else { 0.0 };
    let open_weakness_more = if ctx.condition(conds.enemy_has_open_weakness) {
        1.20
    } else {
        1.0
    };
    let enemy_taken_more_all = store.more(s.enemy_damage_taken, &ctx, sink) * open_weakness_more;
    let wither_chaos_inc = if withered_stacks > 0.0 {
        let per = match base.game {
            Game::Poe1 => 6.0,
            Game::Poe2 => 5.0,
        };
        let eff_mult = (1.0 + store.sum(ModType::Inc, s.wither_effect, &ctx, sink) / 100.0).max(0.0);
        (withered_stacks * per * eff_mult).floor()
    } else {
        0.0
    };
    let enemy_taken = |st: redux_mods::StatId, extra_inc: f64, sink: &mut B| -> f64 {
        let inc = enemy_taken_inc_all + extra_inc + store.sum(ModType::Inc, st, &ctx, sink);
        let more = enemy_taken_more_all * store.more(st, &ctx, sink);
        (1.0 + inc / 100.0).max(0.0) * more
    };

    let hit_chance = if !base.skill.is_attack || resolute_technique {
        1.0
    } else {
        r.hit_chance(accuracy, base.enemy.evasion)
    };
    let power_crit_inc = if base.game == Game::Poe1 {
        power_charges * 40.0
    } else {
        0.0
    };
    let brittle_base_crit = if ctx.condition(conds.enemy_brittle) {
        6.0
    } else if store.flag(s.brittle_ground, &ctx) {
        2.0
    } else {
        0.0
    };
    let enemy_extra_crit = store.sum(ModType::Base, s.enemy_crit_chance_taken, &ctx, sink);
    let never_crit = resolute_technique || store.flag(s.never_crit, &ctx);
    let raw_crit_chance = if never_crit {
        0.0
    } else {
        let sk_crit = if use_energy_blade {
            7.0
        } else if base.skill.is_spell {
            if store.flag(s.spell_crit_eq_weapon, &ctx) && base.main_weapon_crit > 0.0 {
                base.main_weapon_crit
            } else {
                store
                    .override_val(s.spell_base_crit_override, &ctx, sink)
                    .unwrap_or(base.skill.base_crit_chance)
            }
        } else {
            base.skill.base_crit_chance
        };
        let base_c = sk_crit + store.sum(ModType::Base, s.crit_chance, &ctx, sink) + brittle_base_crit;
        let inc_c = store.sum(ModType::Inc, s.crit_chance, &ctx, sink)
            + power_crit_inc
            + if base.skill.is_minion {
                store.sum(ModType::Inc, s.minion_crit_chance, &ctx, sink)
            } else {
                0.0
            };
        let more_c = store.more(s.crit_chance, &ctx, sink);
        (base_c * (1.0 + inc_c / 100.0).max(0.0) * more_c + enemy_extra_crit).clamp(0.0, 100.0)
    };
    let lucky_crit = store.flag(s.crit_is_lucky, &ctx)
        || (base.skill.is_spell && store.flag(s.spell_crit_is_lucky, &ctx));
    let pre_bif_crit = if lucky_crit {
        let p = raw_crit_chance / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        raw_crit_chance
    };
    let bifurcate_crit = base.game == Game::Poe1
        && !never_crit
        && store.flag(s.bifurcate_crit, &ctx);
    let crit_chance = if bifurcate_crit {
        let p = pre_bif_crit / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        pre_bif_crit
    };
    let bifurcate_mult = if bifurcate_crit && crit_chance > 0.0 {
        let p = pre_bif_crit / 100.0;
        1.0 + (p * p) / (crit_chance / 100.0)
    } else {
        1.0
    };
    let no_crit_extra = elemental_overload || store.flag(s.no_crit_extra_damage, &ctx);
    let enemy_extra_multi = store.sum(ModType::Base, s.enemy_crit_multi_taken, &ctx, sink);
    let nightblade_crit_multi = if store.flag(s.supported_by_nightblade, &ctx) {
        let nb_base = store.sum(ModType::Base, s.nightblade_elusive_crit_mult, &ctx, sink);
        let elusive_eff = (1.0 + store.sum(ModType::Inc, s.elusive_effect, &ctx, sink) / 100.0).max(0.0);
        (nb_base * elusive_eff).floor()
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
                let more_cm = store.more(s.crit_multiplier, &ctx, sink) * bifurcate_mult;
                (1.0 + (bonus_pct * more_cm) / 100.0).max(1.0)
            }
            Game::Poe2 => {
                let bonus_base = (r.base_crit_multiplier_pct - 100.0)
                    + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink)
                    + enemy_extra_multi;
                let bonus_inc = store.sum(ModType::Inc, s.crit_multiplier, &ctx, sink);
                let bonus_more = store.more(s.crit_multiplier, &ctx, sink);
                (1.0 + (bonus_base * (1.0 + bonus_inc / 100.0).max(0.0) * bonus_more) / 100.0)
                    .max(1.0)
            }
        }
    };
    let crit_effect = 1.0 + (crit_chance / 100.0) * (crit_multiplier - 1.0);

    let invert_ele_chance =
        (store.sum(ModType::Base, s.invert_ele_res_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
    let ignore_ele_all = store.flag(s.ignore_ele_res, &ctx);
    let mut crit_ctx = ctx.clone();
    crit_ctx.set_condition(conds.crit_cond, true);
    let ignore_ele_on_crit = !ignore_ele_all && store.flag(s.ignore_ele_res, &crit_ctx);
    let ignore_fire = ignore_ele_all || store.flag(s.ignore_fire_res, &ctx);
    let ignore_cold = ignore_ele_all || store.flag(s.ignore_cold_res, &ctx);
    let ignore_light = ignore_ele_all || store.flag(s.ignore_lightning_res, &ctx);
    let ele_res_hit_mult = |res: f64, pen: f64, ignored: bool| -> f64 {
        if ignored {
            return 1.0;
        }
        let normal = 1.0 - (res - pen) / 100.0;
        let base_mult = if invert_ele_chance > 0.0 {
            let inverted = 1.0 - (-res - pen) / 100.0;
            normal * (1.0 - invert_ele_chance) + inverted * invert_ele_chance
        } else {
            normal
        };
        if ignore_ele_on_crit && crit_chance > 0.0 {
            let cf = crit_chance / 100.0;
            ((1.0 - cf) * base_mult + cf * crit_multiplier * 1.0) / crit_effect.max(1.0)
        } else {
            base_mult
        }
    };

    let pride_phys_extra_inc = if base.reservation.has_pride {
        store.sum(ModType::Inc, s.pride_phys_inc, &ctx, sink)
    } else {
        0.0
    };
    let phys_inc =
        melee_str_phys_inc + pride_phys_extra_inc + store.sum(ModType::Inc, s.phys_damage, &ctx, sink);
    let phys_more = store.more(s.phys_damage, &ctx, sink);
    let fire_inc = store.sum(ModType::Inc, s.fire_damage, &ctx, sink);
    let fire_more = store.more(s.fire_damage, &ctx, sink);
    let cold_inc = store.sum(ModType::Inc, s.cold_damage, &ctx, sink);
    let cold_more = store.more(s.cold_damage, &ctx, sink);
    let light_inc = store.sum(ModType::Inc, s.lightning_damage, &ctx, sink);
    let light_more = store.more(s.lightning_damage, &ctx, sink);
    let chaos_inc = store.sum(ModType::Inc, s.chaos_damage, &ctx, sink);
    let chaos_more = store.more(s.chaos_damage, &ctx, sink);

    let non_chaos_as_chaos =
        store.sum(ModType::Base, s.non_chaos_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let fire_as_chaos =
        store.sum(ModType::Base, s.fire_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let cold_as_chaos =
        store.sum(ModType::Base, s.cold_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let light_as_chaos =
        store.sum(ModType::Base, s.lightning_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;

    let (phys_hit_pre_mit, fire_hit_pre_mit, cold_hit_pre_mit, light_hit_pre_mit, chaos_hit_pre_mit) =
        if base.game == Game::Poe1 {
            // PoE1 retains every damage type tag a bucket passed through along P->L->C->F->Ch.
            let mut pb = [0.0f64; 32];
            let mut lb = [0.0f64; 32];
            let mut cb = [0.0f64; 32];
            let mut fb = [0.0f64; 32];
            let mut chb = [0.0f64; 32];
            pb[1] = phys_rem;
            lb[2] = raw_light;
            cb[4] = raw_cold;
            fb[8] = raw_fire;
            chb[16] = raw_chaos;
            if raw_phys > 0.0 {
                lb[1 | 2] += raw_phys * (c_light + p_extra_light + all_as_light);
                cb[1 | 4] += raw_phys * (c_cold + p_extra_cold + all_as_cold);
                fb[1 | 8] += raw_phys * (c_fire + p_extra_fire + all_as_fire);
                chb[1 | 16] += raw_phys * (c_chaos + p_extra_chaos + all_as_chaos + non_chaos_as_chaos);
            }
            for m in 1..32usize {
                let v = lb[m];
                if v <= 0.0 {
                    continue;
                }
                cb[m | 4] += v * (l_to_c + all_as_cold + ele_as_cold);
                fb[m | 8] += v * (l_to_f + all_as_fire + ele_as_fire);
                chb[m | 16] += v * (l_to_ch + light_as_chaos + all_as_chaos + ele_as_chaos + non_chaos_as_chaos);
                lb[m] = v * (1.0 - l_to_c - l_to_f - l_to_ch).max(0.0) + v * (all_as_light + ele_as_light);
            }
            let chill_eff = if ctx.condition(conds.enemy_chilled) {
                base.combat.enemy_chill_effect.max(15.0)
            } else {
                0.0
            };
            let cold_extra_fire = (chill_eff
                * store.sum(ModType::Base, s.cold_as_extra_fire_per_chill, &ctx, sink)
                + if ctx.condition(conds.enemy_frozen) {
                    store.sum(ModType::Base, s.cold_as_extra_fire_vs_frozen, &ctx, sink)
                } else {
                    0.0
                })
            .max(0.0)
                / 100.0;
            for m in 1..32usize {
                let v = cb[m];
                if v <= 0.0 {
                    continue;
                }
                fb[m | 8] += v * (c_to_f + cold_extra_fire + all_as_fire + ele_as_fire);
                chb[m | 16] += v * (cold_as_chaos + all_as_chaos + ele_as_chaos + non_chaos_as_chaos);
                cb[m] = v * (1.0 - c_to_f).max(0.0) + v * (all_as_cold + ele_as_cold);
            }
            for m in 1..32usize {
                let v = fb[m];
                if v <= 0.0 {
                    continue;
                }
                chb[m | 16] += v * (f_to_ch + all_as_chaos + ele_as_chaos + non_chaos_as_chaos);
                fb[m] = v * (1.0 - f_to_ch).max(0.0) + v * (all_as_fire + ele_as_fire);
            }
            let sum_scaled = |arr: &[f64; 32]| -> f64 {
                let mut acc = 0.0;
                for (m, &v) in arr.iter().enumerate() {
                    if v <= 0.0 {
                        continue;
                    }
                    let is_ele = (m & (2 | 4 | 8)) != 0;
                    let inc = gen_inc
                        + if is_ele { ele_inc } else { 0.0 }
                        + if m & 1 != 0 { phys_inc } else { 0.0 }
                        + if m & 2 != 0 { light_inc } else { 0.0 }
                        + if m & 4 != 0 { cold_inc } else { 0.0 }
                        + if m & 8 != 0 { fire_inc } else { 0.0 }
                        + if m & 16 != 0 { chaos_inc } else { 0.0 };
                    let more = gen_more
                        * if is_ele { ele_more } else { 1.0 }
                        * if m & 1 != 0 { phys_more } else { 1.0 }
                        * if m & 2 != 0 { light_more } else { 1.0 }
                        * if m & 4 != 0 { cold_more } else { 1.0 }
                        * if m & 8 != 0 { fire_more } else { 1.0 }
                        * if m & 16 != 0 { chaos_more } else { 1.0 };
                    acc += v * (1.0 + inc / 100.0).max(0.0) * more;
                }
                acc
            };
            (
                sum_scaled(&pb),
                sum_scaled(&fb),
                sum_scaled(&cb),
                sum_scaled(&lb),
                sum_scaled(&chb),
            )
        } else {
            let fire_base = fire_rem + pre_all * all_as_fire + pre_ele * ele_as_fire;
            let cold_base = cold_rem + pre_all * all_as_cold + pre_ele * ele_as_cold;
            let light_base = light_rem + pre_all * all_as_light + pre_ele * ele_as_light;
            let chaos_base = raw_chaos
                + raw_phys * c_chaos
                + extra_chaos
                + pre_light * l_to_ch
                + pre_fire * f_to_ch
                + pre_all * all_as_chaos
                + pre_ele * ele_as_chaos
                + (phys_rem + pre_ele) * non_chaos_as_chaos
                + fire_rem * fire_as_chaos
                + cold_rem * cold_as_chaos
                + light_rem * light_as_chaos;
            (
                phys_rem * (1.0 + (gen_inc + phys_inc) / 100.0).max(0.0) * gen_more * phys_more,
                fire_base
                    * (1.0 + (gen_inc + ele_inc + fire_inc) / 100.0).max(0.0)
                    * gen_more
                    * ele_more
                    * fire_more,
                cold_base
                    * (1.0 + (gen_inc + ele_inc + cold_inc) / 100.0).max(0.0)
                    * gen_more
                    * ele_more
                    * cold_more,
                light_base
                    * (1.0 + (gen_inc + ele_inc + light_inc) / 100.0).max(0.0)
                    * gen_more
                    * ele_more
                    * light_more,
                chaos_base * (1.0 + (gen_inc + chaos_inc) / 100.0).max(0.0) * gen_more * chaos_more,
            )
        };

    let phys_hit = phys_hit_pre_mit
        * (1.0 - r.armour_mitigation(base.enemy.armour, phys_hit_pre_mit.max(1.0)))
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
    let fire_hit = fire_hit_pre_mit
        * ele_res_hit_mult(eff_enemy_fire_res, fire_pen, ignore_fire)
        * enemy_taken(s.enemy_fire_taken, 0.0, sink);
    let cold_pen = ele_pen + store.sum(ModType::Base, s.cold_penetration, &ctx, sink);
    let cold_hit = cold_hit_pre_mit
        * ele_res_hit_mult(eff_enemy_cold_res, cold_pen, ignore_cold)
        * enemy_taken(s.enemy_cold_taken, chill_cold_inc, sink);
    let light_pen = ele_pen + store.sum(ModType::Base, s.lightning_penetration, &ctx, sink);
    let light_hit = light_hit_pre_mit
        * ele_res_hit_mult(eff_enemy_light_res, light_pen, ignore_light)
        * enemy_taken(s.enemy_lightning_taken, 0.0, sink);
    let chaos_pen = store.sum(ModType::Base, s.chaos_penetration, &ctx, sink);
    let chaos_hit = chaos_hit_pre_mit
        * (1.0 - (eff_enemy_chaos_res - chaos_pen) / 100.0)
        * enemy_taken(s.enemy_chaos_taken, wither_chaos_inc, sink);

    let base_hit_pre_dd = if avatar_of_fire {
        fire_hit.max(0.0)
    } else {
        (phys_hit + fire_hit + cold_hit + light_hit + chaos_hit).max(0.0)
    };
    let intimidating_dd = if can_exert && base.reservation.has_intimidating_cry {
        100.0
    } else {
        0.0
    };
    let dd_chance = (store.sum(ModType::Base, s.double_damage_chance, &ctx, sink) + intimidating_dd)
        .clamp(0.0, 100.0);
    let td_chance = store.sum(ModType::Base, s.triple_damage_chance, &ctx, sink).clamp(0.0, 100.0);
    let base_hit = base_hit_pre_dd * (1.0 + dd_chance / 100.0 + 2.0 * td_chance / 100.0);

    let fort_atk_spd_inc = if base.skill.is_attack {
        fort_above_20 * store.sum(ModType::Base, s.atk_speed_per_fort_above_20, &ctx, sink)
    } else {
        0.0
    };
    let minion_spd_inc = if base.skill.is_minion
        || (base.skill.is_attack && store.flag(s.minion_speed_applies_to_player, &ctx))
    {
        store.sum(ModType::Inc, s.minion_speed, &ctx, sink)
    } else {
        0.0
    };
    let minion_spd_more = if base.skill.is_minion {
        store.more(s.minion_speed, &ctx, sink) * (1.0 + base.skill.minion_damage_fixup)
    } else {
        1.0
    };
    let mut speed_inc = store.sum(ModType::Inc, s.speed, &ctx, sink)
        + store.sum(ModType::Inc, s.hit_rate, &ctx, sink)
        + fort_atk_spd_inc
        + minion_spd_inc
        + if has_onslaught {
            (20.0 * base.onslaught_scale).floor()
        } else {
            0.0
        }
        + if has_adrenaline { 25.0 } else { 0.0 }
        + tailwind_stacks * 3.0;
    let mut speed_more = store.more(s.speed, &ctx, sink)
        * store.more(s.hit_rate, &ctx, sink)
        * action_speed_mult
        * minion_spd_more;
    if base.game == Game::Poe1 && frenzy_charges > 0.0 {
        speed_inc += frenzy_charges * 4.0;
    }
    if has_arcane_surge && base.skill.is_spell {
        match base.game {
            Game::Poe1 => speed_inc += (20.0 * arcane_surge_effect_mult).floor(),
            Game::Poe2 => speed_inc += 15.0,
        }
    }
    if base.game == Game::Poe1 && base.combat.dual_wielding && base.skill.is_attack {
        speed_more *= if dual_wield_doubled { 1.20 } else { 1.10 };
    }
    let raw_speed = if let Some(tr) = base.skill.trigger_rate {
        tr
    } else if base.skill.flags.contains(ModFlags::TRAP) {
        let t_inc = store.sum(ModType::Inc, s.trap_throwing_speed, &ctx, sink);
        let t_more = store.more(s.trap_throwing_speed, &ctx, sink) * action_speed_mult;
        (base.skill.base_speed * (1.0 + t_inc / 100.0).max(0.0) * t_more).max(0.05)
    } else if base.skill.flags.contains(ModFlags::MINE) {
        let m_inc = store.sum(ModType::Inc, s.mine_laying_speed, &ctx, sink);
        let m_more = store.more(s.mine_laying_speed, &ctx, sink) * action_speed_mult;
        (base.skill.base_speed * (1.0 + m_inc / 100.0).max(0.0) * m_more).max(0.05)
    } else {
        let sk_speed = if use_energy_blade {
            1.6
        } else {
            base.skill.base_speed
        };
        (sk_speed * (1.0 + speed_inc / 100.0).max(0.0) * speed_more * eviscerate_speed_more).max(0.05)
    };
    let base_eff_speed = if base.skill.cooldown > 0.0
        && base.skill.trigger_rate.is_none()
        && !base.skill.show_average
    {
        let cdr_inc = store.sum(ModType::Inc, s.cooldown_recovery, &ctx, sink)
            + if base.skill.is_grenade {
                store.sum(ModType::Inc, s.grenade_cdr, &ctx, sink)
            } else {
                0.0
            };
        let eff_cd = base.skill.cooldown / (1.0 + cdr_inc / 100.0).max(0.05);
        raw_speed.min(1.0 / eff_cd.max(0.033))
    } else {
        raw_speed
    };
    let speed = if base.skill.crossbow_reload_time > 0.0 {
        let bolt_count = (base.skill.crossbow_bolt_count
            + store.sum(ModType::Base, s.crossbow_bolt_count, &ctx, sink))
        .max(1.0)
        .floor();
        let rel_inc = store.sum(ModType::Inc, s.reload_speed, &ctx, sink) + speed_inc;
        let rel_more = store.more(s.reload_speed, &ctx, sink) * speed_more;
        let eff_reload = base.skill.crossbow_reload_time
            / ((1.0 + rel_inc / 100.0).max(0.05) * rel_more);
        bolt_count / (bolt_count / base_eff_speed.max(0.05) + eff_reload)
    } else {
        base_eff_speed
    };
    let hit_rate_for_dps = if base.skill.is_brand && base.skill.brand_base_freq > 0.0 {
        let b_inc = speed_inc + store.sum(ModType::Inc, s.brand_activation_freq, &ctx, sink);
        let b_more = store.more(s.brand_activation_freq, &ctx, sink);
        ((1.0 / base.skill.brand_base_freq) * (1.0 + b_inc / 100.0).max(0.05) * b_more).max(0.05)
    } else if base.skill.min_channel_time > 0.0 && base.skill.is_channeled {
        1.0 / base.skill.min_channel_time.max(1.0 / speed.max(0.05))
    } else {
        speed
    };
    let barrage_dps_mult = if base.game == Game::Poe2
        && base.skill.is_barrageable
        && base.reservation.barrage_repeats > 0.0
        && hit_rate_for_dps > 0.0
    {
        let repeats = base.reservation.barrage_repeats + frenzy_charges;
        let atk_time = 1.0 / hit_rate_for_dps.max(0.05);
        let eff_cd = (base.reservation.barrage_cooldown
            + atk_time * base.reservation.barrage_cd_pct_of_atk / 100.0)
            .min(30.0)
            / base.reservation.barrage_cdr_mult.max(0.1);
        let uptime = (atk_time / eff_cd.max(0.1)).min(1.0);
        1.0 + repeats * base.reservation.barrage_repeat_dmg_mult * uptime
    } else {
        1.0
    };
    let brand_attached_mult = if base.skill.is_brand {
        (1.0 + store.sum(ModType::Base, s.brands_attached_max, &ctx, sink)).max(1.0)
    } else {
        1.0
    };
    let dual_hit_mult = if base.skill.hits_with_both_weapons && base.combat.dual_wielding {
        2.0
    } else {
        1.0
    };
    let totem_mult = if base.skill.flags.contains(ModFlags::TOTEM) {
        (1.0 + store.sum(ModType::Base, s.active_totem_limit, &ctx, sink)).max(1.0)
    } else {
        1.0
    };
    let echo_repeat_mult =
        if base.game == Game::Poe2 && !base.skill.is_channeled && !base.skill.is_triggered {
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
        let imp_chance = store.sum(ModType::Base, s.impale_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
        if imp_chance > 0.0 {
            let imp_eff = (1.0 + store.sum(ModType::Inc, s.impale_effect, &ctx, sink) / 100.0).max(0.0);
            let imp_stacks = (5.0
                + store.sum(ModType::Base, s.impale_stacks_max, &ctx, sink)
                + pride_impale_extra)
                .max(0.0);
            phys_hit_pre_mit
                * crit_effect
                * hit_chance
                * dual_hit_mult
                * speed
                * base.skill.dps_multiplier
                * 0.10
                * imp_stacks
                * imp_chance
                * imp_eff
                * enemy_taken(s.enemy_phys_taken, 0.0, sink)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let average_hit = base_hit * crit_effect * hit_chance * dual_hit_mult;
    let minion_mult = if base.skill.is_minion {
        base.skill.minion_count.max(1.0)
    } else {
        1.0
    };
    let hit_dps = average_hit
        * hit_rate_for_dps
        * base.skill.dps_multiplier
        * totem_mult
        * brand_attached_mult
        * echo_repeat_mult
        * barrage_dps_mult
        * minion_mult
        + impale_dps;

    let mut ailment_ctx = ctx.clone();
    ailment_ctx.flags = (ailment_ctx.flags & !(ModFlags::HIT | ModFlags::MELEE | ModFlags::MELEE_HIT | ModFlags::ATTACK | ModFlags::SPELL | ModFlags::CAST))
        | ModFlags::AILMENT
        | ModFlags::DOT;
    ailment_ctx.keyword_flags |= redux_mods::KeywordFlags::AILMENT;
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
    let calc_ailment_dur = |actx: &redux_mods::EvalContext, sink: &mut B| -> f64 {
        (1.0 + (store.sum(ModType::Inc, s.duration, actx, sink)
            + store.sum(ModType::Inc, s.ailment_duration, actx, sink))
            / 100.0)
            .max(0.1)
            * store.more(s.duration, actx, sink)
    };
    let dot_base_mult = store.sum(ModType::Base, s.dot_multiplier, &ailment_ctx, sink);
    let dot_mult = 1.0 + dot_base_mult / 100.0;
    let always_ignite = store.flag(s.always_ignite, &ctx);
    let all_can_ignite = store.flag(s.all_damage_can_ignite, &ctx);
    let ignite_chance = if always_ignite {
        1.0
    } else {
        store.sum(ModType::Base, s.ignite_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0
    };
    let bleed_chance = store.sum(ModType::Base, s.bleed_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let poison_chance = store.sum(ModType::Base, s.poison_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let ail_gen_inc = store.sum(ModType::Inc, s.damage, &ailment_ctx, sink) + adr_dmg_inc;
    let ail_gen_more = store.more(s.damage, &ailment_ctx, sink) * frenzy_more;
    let hit_to_ail_ratio = |extra_inc: f64, extra_more: f64| -> f64 {
        let h_inc = (1.0 + gen_inc / 100.0).max(0.1);
        let a_inc = (1.0 + (ail_gen_inc + extra_inc) / 100.0).max(0.0);
        (a_inc / h_inc) * ((ail_gen_more * extra_more) / gen_more.max(0.01))
    };
    let fire_dot_enemy_res = if store.flag(s.ramako_fire_dot_res, &ctx) {
        -20.0
    } else {
        eff_enemy_fire_res
    };
    let ignite_dps = if ignite_chance > 0.0 {
        let fm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.fire_dot_multiplier, &ignite_ctx, sink)) / 100.0;
        let ignite_src = if all_can_ignite {
            phys_hit_pre_mit + fire_hit_pre_mit + cold_hit_pre_mit + light_hit_pre_mit + chaos_hit_pre_mit
        } else {
            fire_hit_pre_mit
        };
        let fire_ail_eff = (1.0 - fire_dot_enemy_res / 100.0) * enemy_taken(s.enemy_fire_taken, 0.0, sink);
        match base.game {
            Game::Poe1 => {
                let burn_inc = store.sum(ModType::Inc, s.burning_damage, &ignite_ctx, sink)
                    + store.sum(ModType::Inc, s.ignite_damage, &ignite_ctx, sink);
                let burn_more = store.more(s.burning_damage, &ignite_ctx, sink)
                    * store.more(s.ignite_damage, &ignite_ctx, sink);
                ignite_src * hit_to_ail_ratio(burn_inc, burn_more) * 0.90 * fm * fire_ail_eff * ignite_chance
            }
            Game::Poe2 => {
                let ignite_mag = calc_ailment_mag(&ignite_ctx, sink);
                ignite_src * crit_effect * 0.20 * ignite_mag * fire_ail_eff * ignite_chance
            }
        }
    } else {
        0.0
    };
    let bleed_dps = if bleed_chance > 0.0 {
        let pm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.phys_dot_multiplier, &bleed_ctx, sink)) / 100.0;
        let phys_ail_eff = enemy_taken(s.enemy_phys_taken, 0.0, sink);
        match base.game {
            Game::Poe1 => {
                let bl_gen_inc = store.sum(ModType::Inc, s.damage, &bleed_ctx, sink) + adr_dmg_inc;
                let bl_gen_more = store.more(s.damage, &bleed_ctx, sink) * frenzy_more;
                let bl_phys_inc = store.sum(ModType::Inc, s.phys_damage, &bleed_ctx, sink);
                let bl_phys_more = store.more(s.phys_damage, &bleed_ctx, sink);
                let bl_inc = store.sum(ModType::Inc, s.bleed_damage, &bleed_ctx, sink);
                let ruthless_ail_more =
                    1.0 + store.sum(ModType::Base, s.ruthless_ailment_more, &ctx, sink).max(0.0) / 100.0;
                let bl_more = store.more(s.bleed_damage, &bleed_ctx, sink) * ruthless_ail_more;
                let bl_faster =
                    (1.0 + store.sum(ModType::Inc, s.bleed_faster, &bleed_ctx, sink) / 100.0).max(0.1);
                let move_mult = if ctx.condition(conds.enemy_moving)
                    || store.flag(s.aggravated_bleed, &ctx)
                {
                    3.0
                } else {
                    1.0
                };
                let bleed_base = phys_rem
                    * (1.0 + (bl_gen_inc + bl_phys_inc + bl_inc) / 100.0).max(0.0)
                    * bl_gen_more
                    * bl_phys_more
                    * bl_more;
                bleed_base
                    * 0.70
                    * move_mult
                    * bl_faster
                    * pm
                    * phys_ail_eff
                    * bleed_chance
            }
            Game::Poe2 => {
                let bleed_mag = calc_ailment_mag(&bleed_ctx, sink);
                phys_hit_pre_mit * crit_effect * 0.15 * bleed_mag * phys_ail_eff * bleed_chance
            }
        }
    } else {
        0.0
    };
    let poison_dps = if poison_chance > 0.0 {
        let cm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.chaos_dot_multiplier, &poison_ctx, sink)) / 100.0;
        let chaos_ail_eff =
            (1.0 - eff_enemy_chaos_res / 100.0) * enemy_taken(s.enemy_chaos_taken, wither_chaos_inc, sink);
        let temp_chains_dur_mult = if base.game == Game::Poe1
            && store.flag(s.temporal_chains_on_hit, &ctx)
        {
            1.0 / 0.60
        } else {
            1.0
        };
        let poison_faster =
            (1.0 + store.sum(ModType::Inc, s.poison_faster, &poison_ctx, sink) / 100.0).max(0.1);
        let add_poison_mult = 1.0
            + store
                .sum(ModType::Base, s.additional_poison_chance, &ctx, sink)
                .clamp(0.0, 200.0)
                / 100.0;
        let poison_dur_mult = calc_ailment_dur(&poison_ctx, sink);
        let poison_dur = base.skill.base_poison_duration * poison_dur_mult * temp_chains_dur_mult / poison_faster;
        let poison_src = phys_hit_pre_mit + chaos_hit_pre_mit;
        match base.game {
            Game::Poe1 => {
                let pois_inc = store.sum(ModType::Inc, s.poison_damage, &poison_ctx, sink);
                let pois_more = store.more(s.poison_damage, &poison_ctx, sink)
                    * store.more(s.chaos_damage, &poison_ctx, sink);
                poison_src
                    * hit_to_ail_ratio(pois_inc, pois_more)
                    * 0.30
                    * poison_faster
                    * cm
                    * chaos_ail_eff
                    * add_poison_mult
                    * (speed * poison_dur * poison_chance * hit_chance * dual_hit_mult * base.skill.dps_multiplier)
            }
            Game::Poe2 => {
                let poison_mag = calc_ailment_mag(&poison_ctx, sink);
                let max_stacks = (1.0 + store.sum(ModType::Base, s.poison_stacks_max, &poison_ctx, sink)).max(1.0);
                let active_stacks = (speed * poison_dur * poison_chance * hit_chance * add_poison_mult).min(max_stacks);
                poison_src * crit_effect * 0.20 * poison_faster * poison_mag * chaos_ail_eff * active_stacks
            }
        }
    } else {
        0.0
    };

    let mut dot_ctx = ctx.clone();
    dot_ctx.flags = (dot_ctx.flags & !(ModFlags::HIT | ModFlags::SPELL | ModFlags::ATTACK | ModFlags::CAST))
        | ModFlags::DOT;
    if base.skill.spell_damage_applies_to_dot {
        dot_ctx.flags |= ModFlags::SPELL;
    }
    let dot_gen_inc = store.sum(ModType::Inc, s.damage, &dot_ctx, sink) + adr_dmg_inc;
    let dot_gen_more = store.more(s.damage, &dot_ctx, sink) * frenzy_more;
    let dot_ele_inc = store.sum(ModType::Inc, s.elemental_damage, &dot_ctx, sink) + nebulis_ele_inc;
    let dot_ele_more = store.more(s.elemental_damage, &dot_ctx, sink);
    let mut skill_dot_dps = 0.0;
    if base.skill.base_phys_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.phys_dot_multiplier, &dot_ctx, sink)) / 100.0;
        skill_dot_dps += base.skill.base_phys_dot
            * (1.0 + (dot_gen_inc + store.sum(ModType::Inc, s.phys_damage, &dot_ctx, sink)) / 100.0)
                .max(0.0)
            * dot_gen_more
            * store.more(s.phys_damage, &dot_ctx, sink)
            * m
            * enemy_taken(s.enemy_phys_taken, 0.0, sink);
    }
    let total_base_fire_dot = if base.skill.rf_life_mult > 0.0 || base.skill.rf_es_mult > 0.0 {
        life * base.skill.rf_life_mult + energy_shield * base.skill.rf_es_mult
    } else {
        base.skill.base_fire_dot
    };
    if total_base_fire_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.fire_dot_multiplier, &dot_ctx, sink)) / 100.0;
        let burn_inc = store.sum(ModType::Inc, s.burning_damage, &dot_ctx, sink);
        let burn_more = store.more(s.burning_damage, &dot_ctx, sink);
        skill_dot_dps += total_base_fire_dot
            * (1.0
                + (dot_gen_inc + dot_ele_inc + burn_inc + store.sum(ModType::Inc, s.fire_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * dot_ele_more
            * burn_more
            * store.more(s.fire_damage, &dot_ctx, sink)
            * m
            * (1.0 - fire_dot_enemy_res / 100.0)
            * enemy_taken(s.enemy_fire_taken, 0.0, sink);
    }
    if base.skill.base_cold_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.cold_dot_multiplier, &dot_ctx, sink)) / 100.0;
        skill_dot_dps += base.skill.base_cold_dot
            * (1.0
                + (dot_gen_inc + dot_ele_inc + store.sum(ModType::Inc, s.cold_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * dot_ele_more
            * store.more(s.cold_damage, &dot_ctx, sink)
            * m
            * (1.0 - eff_enemy_cold_res / 100.0)
            * enemy_taken(s.enemy_cold_taken, 0.0, sink);
    }
    if base.skill.base_lightning_dot > 0.0 {
        skill_dot_dps += base.skill.base_lightning_dot
            * (1.0
                + (dot_gen_inc
                    + dot_ele_inc
                    + store.sum(ModType::Inc, s.lightning_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * dot_ele_more
            * store.more(s.lightning_damage, &dot_ctx, sink)
            * dot_mult
            * (1.0 - eff_enemy_light_res / 100.0)
            * enemy_taken(s.enemy_lightning_taken, 0.0, sink);
    }
    if base.skill.base_chaos_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.chaos_dot_multiplier, &dot_ctx, sink)) / 100.0;
        skill_dot_dps += base.skill.base_chaos_dot
            * (1.0 + (dot_gen_inc + store.sum(ModType::Inc, s.chaos_damage, &dot_ctx, sink)) / 100.0)
                .max(0.0)
            * dot_gen_more
            * store.more(s.chaos_damage, &dot_ctx, sink)
            * m
            * (1.0 - eff_enemy_chaos_res / 100.0)
            * enemy_taken(s.enemy_chaos_taken, wither_chaos_inc, sink)
            * base.skill.dps_multiplier;
    }

    let total_dot_dps = ignite_dps + bleed_dps + poison_dps + skill_dot_dps;
    let cull_pct = store
        .override_val(s.cull_percent, &ctx, sink)
        .unwrap_or_else(|| store.sum(ModType::Base, s.cull_percent, &ctx, sink))
        .clamp(0.0, 50.0);
    let cull_mult = 1.0 / (1.0 - cull_pct / 100.0);
    let eff_hit_dps = if base.skill.no_hit_damage { 0.0 } else { hit_dps };
    let eff_avg_hit = if base.skill.no_hit_damage { 0.0 } else { average_hit };
    let raw_combined = if base.skill.show_average && eff_hit_dps > 0.0 {
        eff_avg_hit * cull_mult
    } else {
        (eff_hit_dps + total_dot_dps) * cull_mult
    };
    let (combined_dps, minion_combined_dps, out_hit_dps, out_dot_dps, out_avg_hit) =
        if base.skill.is_minion {
            (0.0, raw_combined, 0.0, 0.0, 0.0)
        } else {
            (raw_combined, 0.0, eff_hit_dps, total_dot_dps, eff_avg_hit)
        };

    CalcOutput {
        str_stat: str_val,
        dex_stat: dex_val,
        int_stat: int_val,
        life,
        mana,
        energy_shield,
        spirit,
        ward,
        life_regen,
        mana_regen,
        es_regen,
        armour,
        evasion,
        deflection,
        physical_damage_reduction: pdr_frac * 100.0,
        evade_chance: evade_frac * 100.0,
        block_chance,
        spell_block_chance,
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
        hit_dps: out_hit_dps,
        ignite_dps,
        bleed_dps,
        poison_dps,
        total_dot_dps: out_dot_dps,
        combined_dps,
        minion_combined_dps,
    }
}

// Matches PoB CalcDefence calcLifeHitPoolWithLossPrevention (Progenesis + Petrified Blood).
fn calc_life_hit_pool(
    life_recoverable: f64,
    max_life: f64,
    prevent_all_pct: f64,
    prevent_below_half_pct: f64,
) -> f64 {
    let half = max_life * 0.5;
    let above = (life_recoverable - half).max(0.0);
    let below = life_recoverable.min(half);
    let all_scale = 1.0 / (1.0 - prevent_all_pct / 100.0).max(0.01);
    let below_scale = 1.0 / (1.0 - prevent_below_half_pct / 100.0).max(0.01);
    above * all_scale + below * below_scale * all_scale
}

// Solves D * (1 - min(0.90, flat_pdr + armour / (armour + k * D))) = pool for incoming raw hit D.
fn solve_armour_max_hit(pool: f64, armour: f64, k: f64, flat_pdr: f64) -> f64 {
    let flat = flat_pdr.clamp(0.0, 0.90);
    if armour <= 0.0 || flat >= 0.90 {
        return (pool / (1.0 - flat).max(0.10)).round();
    }
    let u = 1.0 - flat;
    let a = u * k;
    let b = armour * (u - 1.0) - k * pool;
    let c = -armour * pool;
    let disc = (b * b - 4.0 * a * c).max(0.0);
    let d = (-b + disc.sqrt()) / (2.0 * a);
    let mit = (flat + armour / (armour + k * d)).min(0.90);
    if mit >= 0.90 - 1e-9 {
        (pool / 0.10).round()
    } else {
        d.round()
    }
}

fn solve_shifted_phys_max_hit(
    pool: f64,
    armour: f64,
    k: f64,
    flat_pdr: f64,
    shift_phys: f64,
    phys_taken_mult: f64,
    shifted_other_mult: f64,
) -> f64 {
    if shift_phys <= 1e-9 {
        return (pool / shifted_other_mult.max(0.01)).round();
    }
    if shifted_other_mult <= 1e-9 {
        return solve_armour_max_hit(pool / phys_taken_mult, armour, k, flat_pdr);
    }
    let eval = |d: f64| -> f64 {
        let p_raw = d * shift_phys;
        let mit = (flat_pdr + if armour > 0.0 { armour / (armour + k * p_raw) } else { 0.0 })
            .clamp(0.0, 0.90);
        p_raw * (1.0 - mit) * phys_taken_mult + d * shifted_other_mult
    };
    let mut lo = 0.0;
    let mut hi = (pool / (shift_phys * 0.10 * phys_taken_mult + shifted_other_mult).max(1e-4)).max(pool);
    while eval(hi) < pool && hi < 1e12 {
        hi *= 2.0;
    }
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if eval(mid) < pool {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (0.5 * (lo + hi)).round()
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
