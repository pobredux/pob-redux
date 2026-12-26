use redux_mods::{BreakdownSink, ModFlags, ModType, Modifier};

use crate::{CalcOutput, CalcedBase};

pub fn calculate<B: BreakdownSink>(
    base: &CalcedBase,
    overlay: &[Modifier],
    sink: &mut B,
) -> CalcOutput {
    let s = base.stats;
    let r = base.rules;
    let store = base.mod_db.overlay(overlay);

    let mut ctx = base.ctx.clone();
    let str_val = store.calc_value(s.str_stat, base.base_str, &ctx, sink).floor();
    let dex_val = store.calc_value(s.dex_stat, base.base_dex, &ctx, sink).floor();
    let int_val = store.calc_value(s.int_stat, base.base_int, &ctx, sink).floor();
    ctx.set_stat_value(s.str_stat, str_val);
    ctx.set_stat_value(s.dex_stat, dex_val);
    ctx.set_stat_value(s.int_stat, int_val);

    let ci = store.flag(s.chaos_inoculation, &ctx);
    let iron_reflexes = store.flag(s.iron_reflexes, &ctx);
    let resolute_technique = store.flag(s.resolute_technique, &ctx);

    let lvl = base.level as f64;
    let life = if ci {
        1.0
    } else {
        let base_life = r.life_base + r.life_per_level * lvl + (str_val * r.life_per_str).floor();
        store.calc_value(s.life, base_life, &ctx, sink).round()
    };

    let base_mana = r.mana_base + r.mana_per_level * lvl + (int_val * r.mana_per_int).floor();
    let mana = store.calc_value(s.mana, base_mana, &ctx, sink).round();

    let es_base = base.gear_es + store.sum(ModType::Base, s.energy_shield, &ctx, sink);
    let es_inc = store.sum(ModType::Inc, s.energy_shield, &ctx, sink) + int_val * r.es_inc_per_int;
    let es_more = store.more(s.energy_shield, &ctx, sink);
    let energy_shield = (es_base * (1.0 + es_inc / 100.0).max(0.0) * es_more).round();

    let spirit = store
        .calc_value(s.spirit, r.spirit_base + base.gear_spirit, &ctx, sink)
        .round();
    let ward = store.calc_value(s.ward, 0.0, &ctx, sink).round();

    let life_regen_flat = store.sum(ModType::Base, s.life_regen, &ctx, sink);
    let life_regen_pct = store.sum(ModType::Base, s.life_regen_pct, &ctx, sink);
    let life_regen_inc = store.sum(ModType::Inc, s.life_regen, &ctx, sink);
    let life_regen = (life_regen_flat + life * life_regen_pct / 100.0) * (1.0 + life_regen_inc / 100.0).max(0.0);

    let mana_regen_flat = store.sum(ModType::Base, s.mana_regen, &ctx, sink);
    let mana_regen_pct = 1.75 + store.sum(ModType::Base, s.mana_regen_pct, &ctx, sink);
    let mana_regen_inc = store.sum(ModType::Inc, s.mana_regen, &ctx, sink);
    let mana_regen = (mana_regen_flat + mana * mana_regen_pct / 100.0) * (1.0 + mana_regen_inc / 100.0).max(0.0);

    let es_regen_pct = store.sum(ModType::Base, s.es_regen_pct, &ctx, sink);
    let es_regen = energy_shield * es_regen_pct / 100.0;

    let raw_eva_base = base.gear_evasion + store.sum(ModType::Base, s.evasion, &ctx, sink);
    let raw_eva_inc = store.sum(ModType::Inc, s.evasion, &ctx, sink) + dex_val * r.evasion_inc_per_dex;
    let raw_eva_more = store.more(s.evasion, &ctx, sink);

    let (armour, evasion) = if iron_reflexes {
        let arm_base = base.gear_armour + raw_eva_base + store.sum(ModType::Base, s.armour, &ctx, sink);
        let arm_inc = store.sum(ModType::Inc, s.armour, &ctx, sink) + raw_eva_inc;
        let arm_more = store.more(s.armour, &ctx, sink);
        ((arm_base * (1.0 + arm_inc / 100.0).max(0.0) * arm_more).round(), 0.0)
    } else {
        let eva = (raw_eva_base * (1.0 + raw_eva_inc / 100.0).max(0.0) * raw_eva_more).round();
        let arm = store.calc_value(s.armour, base.gear_armour, &ctx, sink).round();
        (arm, eva)
    };

    let defl_from_eva = evasion * store.sum(ModType::Base, s.deflection_from_evasion_pct, &ctx, sink) / 100.0;
    let deflection = store.calc_value(s.deflection, defl_from_eva, &ctx, sink);

    let flat_pdr = store.sum(ModType::Base, s.phys_damage_reduction, &ctx, sink) / 100.0;
    let pdr_frac = (r.armour_mitigation(armour, base.enemy.phys_damage) + flat_pdr).clamp(0.0, 0.90);
    let evade_frac = r.evade_chance(evasion, base.enemy.accuracy);
    let block_chance = store.calc_value(s.block_chance, 0.0, &ctx, sink).clamp(0.0, 75.0);
    let spell_block_chance = store.calc_value(s.spell_block_chance, 0.0, &ctx, sink).clamp(0.0, 75.0);
    let spell_suppression = store.calc_value(s.spell_suppression, 0.0, &ctx, sink).clamp(0.0, 100.0);

    let calc_res = |res_stat, max_stat, sink: &mut B| -> (f64, f64) {
        let cap = (r.default_resist_cap + store.sum(ModType::Base, max_stat, &ctx, sink))
            .min(r.hard_resist_cap);
        let total = r.default_resist_penalty + store.sum(ModType::Base, res_stat, &ctx, sink);
        let eff = total.min(cap);
        let overcap = (total - cap).max(0.0);
        (eff, overcap)
    };
    let (fire_resist, fire_resist_overcap) = calc_res(s.fire_resist, s.fire_resist_max, sink);
    let (cold_resist, cold_resist_overcap) = calc_res(s.cold_resist, s.cold_resist_max, sink);
    let (lightning_resist, lightning_resist_overcap) = calc_res(s.lightning_resist, s.lightning_resist_max, sink);
    let (chaos_resist, chaos_resist_overcap) = if ci {
        (100.0, 0.0)
    } else {
        calc_res(s.chaos_resist, s.chaos_resist_max, sink)
    };

    let pool = (life + energy_shield).max(1.0);
    let armour_ele_pct = store.sum(ModType::Base, s.armour_applies_to_ele_pct, &ctx, sink) / 100.0;
    let ele_armour_mit = if armour_ele_pct > 0.0 {
        r.armour_mitigation(armour * armour_ele_pct, base.enemy.ele_damage)
    } else {
        0.0
    };

    let phys_max_hit = pool / (1.0 - pdr_frac).max(0.01);
    let ele_max_hit = |res: f64| -> f64 {
        let taken = (1.0 - res / 100.0) * (1.0 - ele_armour_mit);
        pool / taken.max(0.01)
    };
    let fire_max_hit = ele_max_hit(fire_resist);
    let cold_max_hit = ele_max_hit(cold_resist);
    let lightning_max_hit = ele_max_hit(lightning_resist);
    let chaos_max_hit = if ci {
        f64::INFINITY
    } else {
        pool / (1.0 - chaos_resist / 100.0).max(0.01)
    };

    let avg_taken = ((1.0 - pdr_frac)
        + (1.0 - fire_resist / 100.0) * (1.0 - ele_armour_mit)
        + (1.0 - cold_resist / 100.0) * (1.0 - ele_armour_mit)
        + (1.0 - lightning_resist / 100.0) * (1.0 - ele_armour_mit)
        + if ci { 0.0 } else { 1.0 - chaos_resist / 100.0 })
        / 5.0;
    let avoid_mult = 1.0 / ((1.0 - evade_frac * 0.5) * (1.0 - block_chance / 200.0)).max(0.05);
    let total_ehp = (pool / avg_taken.max(0.01)) * avoid_mult;

    let ms_inc = store.sum(ModType::Inc, s.movement_speed, &ctx, sink);
    let movement_speed_mod = (1.0 + ms_inc / 100.0).max(0.0);

    let eff = base.skill.damage_effectiveness;
    let add_avg = |min_stat, max_stat, base_min: f64, base_max: f64, sink: &mut B| -> f64 {
        let lo = base_min + store.sum(ModType::Base, min_stat, &ctx, sink) * eff;
        let hi = base_max + store.sum(ModType::Base, max_stat, &ctx, sink) * eff;
        ((lo + hi) * 0.5).max(0.0)
    };
    let raw_phys = add_avg(s.phys_min, s.phys_max, base.skill.base_phys_min, base.skill.base_phys_max, sink);
    let raw_fire = add_avg(s.fire_min, s.fire_max, base.skill.base_fire_min, base.skill.base_fire_max, sink);
    let raw_cold = add_avg(s.cold_min, s.cold_max, base.skill.base_cold_min, base.skill.base_cold_max, sink);
    let raw_light = add_avg(s.lightning_min, s.lightning_max, base.skill.base_lightning_min, base.skill.base_lightning_max, sink);
    let raw_chaos = add_avg(s.chaos_min, s.chaos_max, base.skill.base_chaos_min, base.skill.base_chaos_max, sink);

    let mut c_fire = store.sum(ModType::Base, s.phys_to_fire, &ctx, sink).max(0.0) / 100.0;
    let mut c_cold = store.sum(ModType::Base, s.phys_to_cold, &ctx, sink).max(0.0) / 100.0;
    let mut c_light = store.sum(ModType::Base, s.phys_to_lightning, &ctx, sink).max(0.0) / 100.0;
    let mut c_chaos = store.sum(ModType::Base, s.phys_to_chaos, &ctx, sink).max(0.0) / 100.0;
    let c_sum = c_fire + c_cold + c_light + c_chaos;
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

    let gen_inc = store.sum(ModType::Inc, s.damage, &ctx, sink)
        + if base.skill.flags.contains(ModFlags::MELEE) {
            str_val * r.melee_phys_inc_per_str
        } else {
            0.0
        };
    let gen_more = store.more(s.damage, &ctx, sink);
    let ele_inc = store.sum(ModType::Inc, s.elemental_damage, &ctx, sink);
    let ele_more = store.more(s.elemental_damage, &ctx, sink);
    let ele_pen = store.sum(ModType::Base, s.elemental_penetration, &ctx, sink);

    let phys_hit = phys_rem
        * (1.0 + (gen_inc + store.sum(ModType::Inc, s.phys_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * store.more(s.phys_damage, &ctx, sink)
        * (1.0 - r.armour_mitigation(base.enemy.armour, phys_rem.max(1.0)));

    let fire_base = raw_fire + raw_phys * c_fire + extra_fire;
    let fire_pen = ele_pen + store.sum(ModType::Base, s.fire_penetration, &ctx, sink);
    let fire_hit = fire_base
        * (1.0 + (gen_inc + ele_inc + store.sum(ModType::Inc, s.fire_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * ele_more
        * store.more(s.fire_damage, &ctx, sink)
        * (1.0 - (base.enemy.fire_resist - fire_pen) / 100.0);

    let cold_base = raw_cold + raw_phys * c_cold + extra_cold;
    let cold_pen = ele_pen + store.sum(ModType::Base, s.cold_penetration, &ctx, sink);
    let cold_hit = cold_base
        * (1.0 + (gen_inc + ele_inc + store.sum(ModType::Inc, s.cold_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * ele_more
        * store.more(s.cold_damage, &ctx, sink)
        * (1.0 - (base.enemy.cold_resist - cold_pen) / 100.0);

    let light_base = raw_light + raw_phys * c_light + extra_light;
    let light_pen = ele_pen + store.sum(ModType::Base, s.lightning_penetration, &ctx, sink);
    let light_hit = light_base
        * (1.0 + (gen_inc + ele_inc + store.sum(ModType::Inc, s.lightning_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * ele_more
        * store.more(s.lightning_damage, &ctx, sink)
        * (1.0 - (base.enemy.lightning_resist - light_pen) / 100.0);

    let chaos_base = raw_chaos + raw_phys * c_chaos + extra_chaos;
    let chaos_pen = store.sum(ModType::Base, s.chaos_penetration, &ctx, sink);
    let chaos_hit = chaos_base
        * (1.0 + (gen_inc + store.sum(ModType::Inc, s.chaos_damage, &ctx, sink)) / 100.0).max(0.0)
        * gen_more
        * store.more(s.chaos_damage, &ctx, sink)
        * (1.0 - (base.enemy.chaos_resist - chaos_pen) / 100.0);

    let base_hit = (phys_hit + fire_hit + cold_hit + light_hit + chaos_hit).max(0.0);

    let acc_base = (dex_val * r.acc_per_dex) + (lvl * 2.0);
    let accuracy = store.calc_value(s.accuracy, acc_base, &ctx, sink).round();
    let hit_chance = if !base.skill.is_attack || resolute_technique {
        1.0
    } else {
        r.hit_chance(accuracy, base.enemy.evasion)
    };

    let crit_chance = if resolute_technique {
        0.0
    } else {
        store
            .calc_value(s.crit_chance, base.skill.base_crit_chance, &ctx, sink)
            .clamp(0.0, 100.0)
    };
    let crit_mult_pct =
        r.base_crit_multiplier_pct + store.sum(ModType::Base, s.crit_multiplier, &ctx, sink);
    let crit_multiplier = (crit_mult_pct / 100.0).max(1.0);
    let crit_effect = 1.0 + (crit_chance / 100.0) * (crit_multiplier - 1.0);

    let speed = store.calc_value(s.speed, base.skill.base_speed, &ctx, sink).max(0.05);
    let average_hit = base_hit * crit_effect * hit_chance;
    let hit_dps = average_hit * speed;

    let dot_mult = 1.0 + store.sum(ModType::Base, s.dot_multiplier, &ctx, sink) / 100.0;
    let ignite_chance = store.sum(ModType::Base, s.ignite_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let bleed_chance = store.sum(ModType::Base, s.bleed_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let poison_chance = store.sum(ModType::Base, s.poison_chance, &ctx, sink).clamp(0.0, 100.0) / 100.0;
    let ignite_dps = if ignite_chance > 0.0 { fire_hit * 0.90 * dot_mult * ignite_chance } else { 0.0 };
    let bleed_dps = if bleed_chance > 0.0 { phys_hit * 0.70 * dot_mult * bleed_chance } else { 0.0 };
    let poison_dps = if poison_chance > 0.0 { (phys_hit + chaos_hit) * 0.30 * dot_mult * poison_chance * speed * 2.0 } else { 0.0 };
    let total_dot_dps = ignite_dps + bleed_dps + poison_dps;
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
        assert_eq!(out2.life, 1352.0);
        assert_eq!(out2.spirit, 100.0);
        assert!(out2.physical_damage_reduction < out1.physical_damage_reduction);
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
