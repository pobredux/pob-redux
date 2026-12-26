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
    let f_max = (3.0 + store.sum(ModType::Base, s.frenzy_charges_max, &ctx, sink)).max(0.0);
    let e_max = (3.0 + store.sum(ModType::Base, s.endurance_charges_max, &ctx, sink)).max(0.0);
    let p_min = store.sum(ModType::Base, s.power_charges_min, &ctx, sink).clamp(0.0, p_max);
    let f_min = store.sum(ModType::Base, s.frenzy_charges_min, &ctx, sink).clamp(0.0, f_max);
    let e_min = store.sum(ModType::Base, s.endurance_charges_min, &ctx, sink).clamp(0.0, e_max);
    let power_charges = if base.combat.use_power_charges {
        base.combat.override_power_charges.unwrap_or(p_max).clamp(p_min, p_max)
    } else {
        p_min
    };
    let frenzy_charges = if base.combat.use_frenzy_charges {
        base.combat.override_frenzy_charges.unwrap_or(f_max).clamp(f_min, f_max)
    } else {
        f_min
    };
    let endurance_charges = if base.combat.use_endurance_charges {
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
    let fortification = if ctx.condition(conds.fortified) { 20.0 } else { 0.0 };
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
    let has_arcane_surge = ctx.condition(conds.arcane_surge);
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

    let spirit = store
        .calc_value(s.spirit, r.spirit_base + base.gear_spirit, &ctx, sink)
        .round();
    let ward = store.calc_value(s.ward, base.gear_ward, &ctx, sink).round();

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
    let eva_more = store.more(s.evasion, &ctx, sink);
    let arm_inc_global = store.sum(ModType::Inc, s.armour, &ctx, sink);
    let arm_more = store.more(s.armour, &ctx, sink);
    let eva_flat_global =
        r.base_evasion + base.other_def.evasion + store.sum(ModType::Base, s.evasion, &ctx, sink);
    let arm_flat_global = base.other_def.armour + store.sum(ModType::Base, s.armour, &ctx, sink);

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
        (total_arm, total_eva)
    };

    ctx.set_stat_value(s.armour, armour);
    ctx.set_stat_value(s.evasion, evasion);
    let acc_base = (dex_val * r.acc_per_dex) + ((lvl - 1.0) * r.acc_per_level);
    let accuracy = store.calc_value(s.accuracy, acc_base, &ctx, sink).round();
    ctx.set_stat_value(s.accuracy, accuracy);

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
    let eff_gear_block = (base.gear_block * (1.0 + shield_blk_inc / 100.0).max(0.0)).floor();
    let raw_block = store.calc_value(s.block_chance, eff_gear_block, &ctx, sink);
    let block_chance = (if glancing_blows { raw_block * 2.0 } else { raw_block }).clamp(0.0, 75.0);
    let raw_spell_block = store.calc_value(s.spell_block_chance, 0.0, &ctx, sink);
    let spell_block_chance =
        (if glancing_blows { raw_spell_block * 2.0 } else { raw_spell_block }).clamp(0.0, 75.0);
    let spell_suppression = store
        .calc_value(s.spell_suppression, 0.0, &ctx, sink)
        .clamp(0.0, 100.0);
    let suppression_effect = (r.default_suppression_effect
        + store.sum(ModType::Base, s.spell_suppression_effect, &ctx, sink))
    .clamp(0.0, 100.0);

    let calc_res = |res_stat, max_stat, penalty: f64, extra: f64, sink: &mut B| -> (f64, f64) {
        let cap = (r.default_resist_cap + store.sum(ModType::Base, max_stat, &ctx, sink))
            .min(r.hard_resist_cap);
        let total = penalty + extra + store.sum(ModType::Base, res_stat, &ctx, sink);
        let eff = total.min(cap);
        let overcap = (total - cap).max(0.0);
        (eff, overcap)
    };
    let (fire_resist, fire_resist_overcap) =
        calc_res(s.fire_resist, s.fire_resist_max, base.resist_penalty, omni_res_bonus, sink);
    let (cold_resist, cold_resist_overcap) =
        calc_res(s.cold_resist, s.cold_resist_max, base.resist_penalty, omni_res_bonus, sink);
    let (lightning_resist, lightning_resist_overcap) = calc_res(
        s.lightning_resist,
        s.lightning_resist_max,
        base.resist_penalty,
        omni_res_bonus,
        sink,
    );
    let (chaos_resist, chaos_resist_overcap) = if ci {
        (100.0, 0.0)
    } else {
        calc_res(
            s.chaos_resist,
            s.chaos_resist_max,
            base.chaos_resist_penalty,
            0.0,
            sink,
        )
    };

    let fortify_mult = if fortification > 0.0 {
        (1.0 - fortification / 100.0).max(0.0)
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
    let phys_taken_mult = taken_mult(s.phys_damage_taken, sink);
    let fire_taken_mult = taken_mult(s.fire_damage_taken, sink) * (1.0 - ele_dr);
    let cold_taken_mult = taken_mult(s.cold_damage_taken, sink) * (1.0 - ele_dr);
    let light_taken_mult = taken_mult(s.lightning_damage_taken, sink) * (1.0 - ele_dr);
    let chaos_taken_mult = taken_mult(s.chaos_damage_taken, sink);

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
        mana + energy_shield
    } else {
        mana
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
    let sw_pct = store.sum(ModType::Base, s.sorcery_ward_pct, &ctx, sink);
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

    let pool_phys_base = (life + es_for_life + ward).max(1.0) + mom_mana_add(life, 0.0) + shared_aegis;
    let pool_phys = pool_phys_base + guard_add(pool_phys_base);
    let pool_fire_base =
        (life + es_for_life + ward).max(1.0) + mom_mana_add(life, fire_mom_extra) + shared_aegis.max(ele_aegis);
    let pool_fire = pool_fire_base + guard_add(pool_fire_base);
    let pool_cold_base =
        (life + es_for_life + ward).max(1.0) + mom_mana_add(life, cold_mom_extra) + shared_aegis.max(ele_aegis);
    let pool_cold = pool_cold_base + guard_add(pool_cold_base);
    let pool_light_base =
        (life + es_for_life + ward).max(1.0) + mom_mana_add(life, light_mom_extra) + shared_aegis.max(ele_aegis);
    let pool_light = pool_light_base + guard_add(pool_light_base);
    let pool_non_chaos = pool_phys;
    let pool_chaos = if ci {
        f64::INFINITY
    } else {
        let base_c = match base.game {
            Game::Poe1 => (life + ward).max(1.0) + mom_mana_add(life, 0.0) + shared_aegis,
            Game::Poe2 => {
                (life + energy_shield * 0.5 + ward).max(1.0) + mom_mana_add(life, 0.0) + shared_aegis
            }
        };
        base_c + guard_add(base_c)
    };

    let armour_ele_pct = store.sum(ModType::Base, s.armour_applies_to_ele_pct, &ctx, sink) / 100.0;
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

    let phys_max_hit = solve_shifted_phys_max_hit(
        pool_phys,
        armour,
        r.armour_hit_factor,
        flat_pdr,
        shift_phys,
        phys_taken_mult,
        shift_fire * fire_res_mult
            + shift_cold * cold_res_mult
            + shift_light * light_res_mult
            + shift_chaos * chaos_res_mult,
    );

    let ele_max_hit = |pool_e: f64, mult: f64| -> f64 {
        if armour_ele_pct > 0.0 {
            solve_armour_max_hit(pool_e / mult, armour * armour_ele_pct, r.armour_hit_factor, 0.0)
        } else {
            (pool_e / mult).round()
        }
    };
    let fire_max_hit = ele_max_hit(pool_fire, fire_res_mult);
    let cold_max_hit = ele_max_hit(pool_cold, cold_res_mult);
    let lightning_max_hit = ele_max_hit(pool_light, light_res_mult);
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
    let pdr_frac = (r.armour_mitigation(armour, shifted_phys_raw.max(1.0)) + flat_pdr).clamp(0.0, 0.90);
    let phys_taken_hit = shifted_phys_raw * (1.0 - pdr_frac) * phys_taken_mult;

    let ele_arm_mit = |raw_dmg: f64| -> f64 {
        if armour_ele_pct > 0.0 {
            r.armour_mitigation(armour * armour_ele_pct, raw_dmg.max(1.0))
        } else {
            0.0
        }
    };
    let fire_raw = e_fire + e_phys * shift_fire;
    let cold_raw = e_cold + e_phys * shift_cold;
    let light_raw = e_light + e_phys * shift_light;
    let chaos_raw = e_chaos + e_phys * shift_chaos;

    let fire_taken_hit = fire_raw * (1.0 - ele_arm_mit(fire_raw)) * fire_res_mult;
    let cold_taken_hit = cold_raw * (1.0 - ele_arm_mit(cold_raw)) * cold_res_mult;
    let light_taken_hit = light_raw * (1.0 - ele_arm_mit(light_raw)) * light_res_mult;
    let chaos_taken_hit = chaos_raw * chaos_res_mult;

    let block_mit_pct = if glancing_blows { 35.0 } else { 100.0 };
    let avg_block_frac = match base.game {
        Game::Poe1 => (block_chance + spell_block_chance) * 0.5 / 100.0,
        Game::Poe2 => block_chance / 100.0,
    };
    let block_effect = 1.0 - avg_block_frac * (block_mit_pct / 100.0);
    let suppress_frac = (spell_suppression / 100.0) * 0.5;
    let suppression_effect = 1.0 - suppress_frac * (suppression_effect / 100.0);
    let deflect_effect_mult = if base.game == Game::Poe2 && deflect_chance > 0.0 {
        1.0 - (deflect_chance * deflect_effect) / 10_000.0
    } else {
        1.0
    };
    let hit_scale = (block_effect * suppression_effect * deflect_effect_mult).max(0.01);

    let dmg_non_chaos_per_hit = (phys_taken_hit + fire_taken_hit + cold_taken_hit + light_taken_hit) * hit_scale;
    let dmg_chaos_per_hit = chaos_taken_hit * hit_scale;
    let num_mitigated_hits = match base.game {
        Game::Poe1 => {
            if ci || dmg_chaos_per_hit <= 0.0 {
                (pool_non_chaos + ele_aegis) / dmg_non_chaos_per_hit.max(1e-6)
            } else {
                let hits_es_depleted = if energy_shield > 0.0 && dmg_non_chaos_per_hit > 0.0 {
                    energy_shield / dmg_non_chaos_per_hit
                } else {
                    0.0
                };
                let life_pool = (life + ward).max(1.0) + mom_mana_add(life, 0.0) + shared_aegis;
                let hits_life_chaos_only = life_pool / dmg_chaos_per_hit;
                if hits_life_chaos_only <= hits_es_depleted {
                    hits_life_chaos_only
                } else {
                    let rem_life = (life_pool - hits_es_depleted * dmg_chaos_per_hit).max(0.0);
                    hits_es_depleted + rem_life / (dmg_non_chaos_per_hit + dmg_chaos_per_hit).max(1e-6)
                }
            }
        }
        Game::Poe2 => {
            let es_drain = dmg_non_chaos_per_hit + dmg_chaos_per_hit * 2.0;
            let life_drain = dmg_non_chaos_per_hit + dmg_chaos_per_hit;
            let hits_es = if energy_shield > 0.0 && es_drain > 0.0 {
                energy_shield / es_drain
            } else {
                0.0
            };
            let rem_pool = (life + ward).max(1.0)
                + mom_mana_add(life, 0.0)
                + shared_aegis
                + ele_aegis * 0.75;
            hits_es + rem_pool / life_drain.max(1e-6)
        }
    };

    let atk_dodge = store.sum(ModType::Base, s.attack_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let spl_dodge = store.sum(ModType::Base, s.spell_dodge, &ctx, sink).clamp(0.0, 75.0) / 100.0;
    let avoid_all = store.sum(ModType::Base, s.avoid_all_damage, &ctx, sink).clamp(0.0, 90.0) / 100.0;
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
    let (raw_phys, raw_fire, raw_cold, raw_light, raw_chaos) = if use_energy_blade {
        (
            add_avg(s.phys_min, s.phys_max, 0.0, 0.0, sink),
            add_avg(s.fire_min, s.fire_max, 0.0, 0.0, sink),
            add_avg(s.cold_min, s.cold_max, 0.0, 0.0, sink),
            add_avg(s.lightning_min, s.lightning_max, eb_min * eb_mult, eb_max * eb_mult, sink),
            add_avg(s.chaos_min, s.chaos_max, 0.0, 0.0, sink),
        )
    } else {
        (
            add_avg(s.phys_min, s.phys_max, base.skill.base_phys_min, base.skill.base_phys_max, sink),
            add_avg(s.fire_min, s.fire_max, base.skill.base_fire_min, base.skill.base_fire_max, sink),
            add_avg(s.cold_min, s.cold_max, base.skill.base_cold_min, base.skill.base_cold_max, sink),
            add_avg(s.lightning_min, s.lightning_max, base.skill.base_lightning_min, base.skill.base_lightning_max, sink),
            add_avg(s.chaos_min, s.chaos_max, base.skill.base_chaos_min, base.skill.base_chaos_max, sink),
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
    let phys_rem = raw_phys * (1.0 - c_sum.min(1.0));
    let extra_fire = raw_phys * store.sum(ModType::Base, s.phys_as_extra_fire, &ctx, sink).max(0.0) / 100.0;
    let extra_cold = raw_phys * store.sum(ModType::Base, s.phys_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let extra_light = raw_phys * store.sum(ModType::Base, s.phys_as_extra_lightning, &ctx, sink).max(0.0) / 100.0;
    let extra_chaos = raw_phys * store.sum(ModType::Base, s.phys_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;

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

    let all_as_fire = store.sum(ModType::Base, s.all_as_extra_fire, &ctx, sink).max(0.0) / 100.0;
    let all_as_cold = store.sum(ModType::Base, s.all_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let all_as_light =
        store.sum(ModType::Base, s.all_as_extra_lightning, &ctx, sink).max(0.0) / 100.0
            + archmage_extra_light;
    let all_as_chaos =
        store.sum(ModType::Base, s.all_as_extra_chaos, &ctx, sink).max(0.0) / 100.0 + unholy_poe2_chaos;
    let ele_as_fire = store.sum(ModType::Base, s.ele_as_extra_fire, &ctx, sink).max(0.0) / 100.0;
    let ele_as_cold = store.sum(ModType::Base, s.ele_as_extra_cold, &ctx, sink).max(0.0) / 100.0;
    let ele_as_light = store.sum(ModType::Base, s.ele_as_extra_lightning, &ctx, sink).max(0.0) / 100.0;
    let ele_as_chaos = store.sum(ModType::Base, s.ele_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;

    let l_to_c = store.sum(ModType::Base, s.lightning_to_cold, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let l_to_f = if avatar_of_fire { (0.50_f64).min(1.0 - l_to_c) } else { 0.0 };
    let c_to_f = (store.sum(ModType::Base, s.cold_to_fire, &ctx, sink) / 100.0
        + if avatar_of_fire { 0.50 } else { 0.0 })
    .clamp(0.0, 1.0);
    let f_to_ch = store.sum(ModType::Base, s.fire_to_chaos, &ctx, sink).clamp(0.0, 100.0) / 100.0;

    let pre_light = raw_light + raw_phys * c_light + extra_light;
    let light_rem = pre_light * (1.0 - l_to_c - l_to_f).max(0.0);
    let pre_cold = raw_cold + raw_phys * c_cold + extra_cold + pre_light * l_to_c;
    let cold_rem = pre_cold * (1.0 - c_to_f);
    let pre_fire = raw_fire + raw_phys * c_fire + extra_fire + pre_cold * c_to_f + pre_light * l_to_f;
    let fire_rem = pre_fire * (1.0 - f_to_ch);
    let pre_ele = light_rem + cold_rem + fire_rem;
    let pre_all =
        phys_rem + pre_ele + raw_chaos + raw_phys * c_chaos + extra_chaos + pre_fire * f_to_ch;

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

    let gen_inc = store.sum(ModType::Inc, s.damage, &ctx, sink)
        + spell_to_atk_inc
        + proj_speed_to_bow_inc
        + transfig_inc
        + adr_dmg_inc;
    let point_blank_more = if base.skill.is_attack
        && base.skill.flags.contains(ModFlags::PROJECTILE)
        && store.flag(s.point_blank, &ctx)
    {
        1.30
    } else {
        1.0
    };
    let gen_more = store.more(s.damage, &ctx, sink)
        * frenzy_more
        * rage_more
        * arcane_surge_more
        * repeat_avg_more
        * point_blank_more;
    let eo_ele_more = if elemental_overload && ctx.condition(conds.crit_recently) {
        1.40
    } else {
        1.0
    };
    let ele_inc = store.sum(ModType::Inc, s.elemental_damage, &ctx, sink);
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
    let exposure_val = store
        .override_val(s.exposure_min, &ctx, sink)
        .map_or(base_exposure, |m| base_exposure.min(m));
    let eff_enemy_fire_res = base.enemy.fire_resist
        + store.sum(ModType::Base, s.enemy_fire_resist, &ctx, sink)
        + if base.combat.fire_exposure { exposure_val } else { 0.0 };
    let eff_enemy_cold_res = base.enemy.cold_resist
        + store.sum(ModType::Base, s.enemy_cold_resist, &ctx, sink)
        + if base.combat.cold_exposure { exposure_val } else { 0.0 };
    let eff_enemy_light_res = base.enemy.lightning_resist
        + store.sum(ModType::Base, s.enemy_lightning_resist, &ctx, sink)
        + if base.combat.lightning_exposure { exposure_val } else { 0.0 };
    let eff_enemy_chaos_res =
        base.enemy.chaos_resist + store.sum(ModType::Base, s.enemy_chaos_resist, &ctx, sink);

    let enemy_proj_inc = if base.skill.flags.contains(ModFlags::PROJECTILE) {
        store.sum(ModType::Inc, s.enemy_proj_taken, &ctx, sink)
    } else {
        0.0
    };
    let enemy_taken_inc_all =
        store.sum(ModType::Inc, s.enemy_damage_taken, &ctx, sink) + enemy_proj_inc + shock_inc;
    let enemy_taken_more_all = store.more(s.enemy_damage_taken, &ctx, sink);
    let wither_chaos_inc = if withered_stacks > 0.0 {
        let per = match base.game {
            Game::Poe1 => 6.0,
            Game::Poe2 => 5.0,
        };
        withered_stacks * per
    } else {
        0.0
    };
    let enemy_taken = |st: redux_mods::StatId, extra_inc: f64, sink: &mut B| -> f64 {
        let inc = enemy_taken_inc_all + extra_inc + store.sum(ModType::Inc, st, &ctx, sink);
        let more = enemy_taken_more_all * store.more(st, &ctx, sink);
        (1.0 + inc / 100.0).max(0.0) * more
    };

    let phys_hit_pre_mit = phys_rem
        * (1.0
            + (gen_inc + melee_str_phys_inc + store.sum(ModType::Inc, s.phys_damage, &ctx, sink))
                / 100.0)
            .max(0.0)
        * gen_more
        * store.more(s.phys_damage, &ctx, sink);
    let phys_hit = phys_hit_pre_mit
        * (1.0 - r.armour_mitigation(base.enemy.armour, phys_hit_pre_mit.max(1.0)))
        * enemy_taken(s.enemy_phys_taken, 0.0, sink);

    let invert_ele_chance =
        (store.sum(ModType::Base, s.invert_ele_res_chance, &ctx, sink) / 100.0).clamp(0.0, 1.0);
    let ignore_ele_all = store.flag(s.ignore_ele_res, &ctx);
    let ignore_fire = ignore_ele_all || store.flag(s.ignore_fire_res, &ctx);
    let ignore_cold = ignore_ele_all || store.flag(s.ignore_cold_res, &ctx);
    let ignore_light = ignore_ele_all || store.flag(s.ignore_lightning_res, &ctx);
    let ele_res_hit_mult = |res: f64, pen: f64, ignored: bool| -> f64 {
        if ignored {
            return 1.0;
        }
        let normal = 1.0 - (res - pen) / 100.0;
        if invert_ele_chance > 0.0 {
            let inverted = 1.0 - (-res - pen) / 100.0;
            normal * (1.0 - invert_ele_chance) + inverted * invert_ele_chance
        } else {
            normal
        }
    };

    let fire_base = fire_rem + pre_all * all_as_fire + pre_ele * ele_as_fire;
    let fire_pen = ele_pen + store.sum(ModType::Base, s.fire_penetration, &ctx, sink);
    let fire_hit = fire_base
        * (1.0 + (gen_inc + ele_inc + store.sum(ModType::Inc, s.fire_damage, &ctx, sink)) / 100.0)
            .max(0.0)
        * gen_more
        * ele_more
        * store.more(s.fire_damage, &ctx, sink)
        * ele_res_hit_mult(eff_enemy_fire_res, fire_pen, ignore_fire)
        * enemy_taken(s.enemy_fire_taken, 0.0, sink);

    let cold_base = cold_rem + pre_all * all_as_cold + pre_ele * ele_as_cold;
    let cold_pen = ele_pen + store.sum(ModType::Base, s.cold_penetration, &ctx, sink);
    let cold_hit = cold_base
        * (1.0 + (gen_inc + ele_inc + store.sum(ModType::Inc, s.cold_damage, &ctx, sink)) / 100.0)
            .max(0.0)
        * gen_more
        * ele_more
        * store.more(s.cold_damage, &ctx, sink)
        * ele_res_hit_mult(eff_enemy_cold_res, cold_pen, ignore_cold)
        * enemy_taken(s.enemy_cold_taken, 0.0, sink);

    let light_base = light_rem + pre_all * all_as_light + pre_ele * ele_as_light;
    let light_pen = ele_pen + store.sum(ModType::Base, s.lightning_penetration, &ctx, sink);
    let light_hit = light_base
        * (1.0
            + (gen_inc + ele_inc + store.sum(ModType::Inc, s.lightning_damage, &ctx, sink)) / 100.0)
            .max(0.0)
        * gen_more
        * ele_more
        * store.more(s.lightning_damage, &ctx, sink)
        * ele_res_hit_mult(eff_enemy_light_res, light_pen, ignore_light)
        * enemy_taken(s.enemy_lightning_taken, 0.0, sink);

    let non_chaos_as_chaos =
        store.sum(ModType::Base, s.non_chaos_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let fire_as_chaos =
        store.sum(ModType::Base, s.fire_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let cold_as_chaos =
        store.sum(ModType::Base, s.cold_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let light_as_chaos =
        store.sum(ModType::Base, s.lightning_as_extra_chaos, &ctx, sink).max(0.0) / 100.0;
    let chaos_base = raw_chaos
        + raw_phys * c_chaos
        + extra_chaos
        + pre_fire * f_to_ch
        + pre_all * all_as_chaos
        + pre_ele * ele_as_chaos
        + (phys_rem + pre_ele) * non_chaos_as_chaos
        + fire_rem * fire_as_chaos
        + cold_rem * cold_as_chaos
        + light_rem * light_as_chaos;
    let chaos_pen = store.sum(ModType::Base, s.chaos_penetration, &ctx, sink);
    let chaos_hit = chaos_base
        * (1.0 + (gen_inc + store.sum(ModType::Inc, s.chaos_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * store.more(s.chaos_damage, &ctx, sink)
        * (1.0 - (eff_enemy_chaos_res - chaos_pen) / 100.0)
        * enemy_taken(s.enemy_chaos_taken, wither_chaos_inc, sink);

    let base_hit_pre_dd = if avatar_of_fire {
        fire_hit.max(0.0)
    } else {
        (phys_hit + fire_hit + cold_hit + light_hit + chaos_hit).max(0.0)
    };
    let dd_chance = store
        .sum(ModType::Base, s.double_damage_chance, &ctx, sink)
        .clamp(0.0, 100.0);
    let base_hit = base_hit_pre_dd * (1.0 + dd_chance / 100.0);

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
    let enemy_extra_crit = store.sum(ModType::Base, s.enemy_crit_chance_taken, &ctx, sink);
    let raw_crit_chance = if resolute_technique {
        0.0
    } else {
        let sk_crit = if use_energy_blade { 7.0 } else { base.skill.base_crit_chance };
        let base_c = sk_crit + store.sum(ModType::Base, s.crit_chance, &ctx, sink);
        let inc_c = store.sum(ModType::Inc, s.crit_chance, &ctx, sink) + power_crit_inc;
        let more_c = store.more(s.crit_chance, &ctx, sink);
        (base_c * (1.0 + inc_c / 100.0).max(0.0) * more_c + enemy_extra_crit).clamp(0.0, 100.0)
    };
    let lucky_crit = store.flag(s.crit_is_lucky, &ctx)
        || (base.skill.is_spell && store.flag(s.spell_crit_is_lucky, &ctx));
    let crit_chance = if lucky_crit {
        let p = raw_crit_chance / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else {
        raw_crit_chance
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
                let pct = r.base_crit_multiplier_pct
                    + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink)
                    + enemy_extra_multi
                    + nightblade_crit_multi;
                (pct / 100.0).max(1.0)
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

    let mut speed_inc = store.sum(ModType::Inc, s.speed, &ctx, sink)
        + if has_onslaught {
            (20.0 * base.onslaught_scale).floor()
        } else {
            0.0
        }
        + if has_adrenaline { 25.0 } else { 0.0 }
        + tailwind_stacks * 3.0;
    let mut speed_more = store.more(s.speed, &ctx, sink) * action_speed_mult;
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
        speed_more *= 1.10;
    }
    let speed = if base.skill.flags.contains(ModFlags::TRAP) {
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
        (sk_speed * (1.0 + speed_inc / 100.0).max(0.0) * speed_more).max(0.05)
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
    let average_hit = base_hit * crit_effect * hit_chance * dual_hit_mult;
    let hit_dps = average_hit * speed * base.skill.dps_multiplier * totem_mult;

    let dot_base_mult = store.sum(ModType::Base, s.dot_multiplier, &ctx, sink);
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
    let ignite_dps = if ignite_chance > 0.0 {
        let fm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.fire_dot_multiplier, &ctx, sink)) / 100.0;
        let ignite_src = if all_can_ignite {
            base_hit_pre_dd
        } else {
            fire_hit
        };
        ignite_src * 0.90 * fm * ignite_chance
    } else {
        0.0
    };
    let bleed_dps = if bleed_chance > 0.0 {
        let pm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.phys_dot_multiplier, &ctx, sink)) / 100.0;
        phys_hit * 0.70 * pm * bleed_chance
    } else {
        0.0
    };
    let poison_dps = if poison_chance > 0.0 {
        let cm = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.chaos_dot_multiplier, &ctx, sink)) / 100.0;
        match base.game {
            Game::Poe1 => (phys_hit + chaos_hit) * 0.30 * cm * poison_chance * speed * 2.0,
            Game::Poe2 => (phys_hit + chaos_hit) * 0.20 * cm * poison_chance,
        }
    } else {
        0.0
    };

    let mut dot_ctx = ctx.clone();
    dot_ctx.flags = (dot_ctx.flags & !ModFlags::HIT) | ModFlags::DOT;
    if base.skill.spell_damage_applies_to_dot {
        dot_ctx.flags |= ModFlags::SPELL;
    }
    let dot_gen_inc = store.sum(ModType::Inc, s.damage, &dot_ctx, sink) + adr_dmg_inc;
    let dot_gen_more = store.more(s.damage, &dot_ctx, sink) * frenzy_more;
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
    let rf_fire_dot = if base.skill.rf_life_mult > 0.0 || base.skill.rf_es_mult > 0.0 {
        life * base.skill.rf_life_mult + energy_shield * base.skill.rf_es_mult
    } else {
        0.0
    };
    let total_base_fire_dot = base.skill.base_fire_dot + rf_fire_dot;
    if total_base_fire_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.fire_dot_multiplier, &dot_ctx, sink)) / 100.0;
        skill_dot_dps += total_base_fire_dot
            * (1.0
                + (dot_gen_inc + ele_inc + store.sum(ModType::Inc, s.fire_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * ele_more
            * store.more(s.fire_damage, &dot_ctx, sink)
            * m
            * (1.0 - eff_enemy_fire_res / 100.0)
            * enemy_taken(s.enemy_fire_taken, 0.0, sink);
    }
    if base.skill.base_cold_dot > 0.0 {
        let m = 1.0 + (dot_base_mult + store.sum(ModType::Base, s.cold_dot_multiplier, &dot_ctx, sink)) / 100.0;
        skill_dot_dps += base.skill.base_cold_dot
            * (1.0
                + (dot_gen_inc + ele_inc + store.sum(ModType::Inc, s.cold_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * ele_more
            * store.more(s.cold_damage, &dot_ctx, sink)
            * m
            * (1.0 - eff_enemy_cold_res / 100.0)
            * enemy_taken(s.enemy_cold_taken, 0.0, sink);
    }
    if base.skill.base_lightning_dot > 0.0 {
        skill_dot_dps += base.skill.base_lightning_dot
            * (1.0
                + (dot_gen_inc
                    + ele_inc
                    + store.sum(ModType::Inc, s.lightning_damage, &dot_ctx, sink))
                    / 100.0)
                .max(0.0)
            * dot_gen_more
            * ele_more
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
            * enemy_taken(s.enemy_chaos_taken, wither_chaos_inc, sink);
    }

    let total_dot_dps = ignite_dps + bleed_dps + poison_dps + skill_dot_dps;
    let combined_dps = hit_dps + total_dot_dps;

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
        average_hit,
        hit_dps,
        ignite_dps,
        bleed_dps,
        poison_dps,
        total_dot_dps,
        combined_dps,
    }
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
