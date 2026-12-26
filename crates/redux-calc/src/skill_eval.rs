use redux_core::{Build, Game, Item};
use redux_data::{GrantedEffectDef, ItemBaseDef, SkillDatabase, SkillModMapping, SkillModTag};
use redux_mods::{
    normalize_numbers, EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModTag, ModType,
    Modifier, NoopBreakdown,
};
use smallvec::SmallVec;

use crate::SkillInput;

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalWeaponStats {
    pub phys_min: f64,
    pub phys_max: f64,
    pub fire_min: f64,
    pub fire_max: f64,
    pub cold_min: f64,
    pub cold_max: f64,
    pub lightning_min: f64,
    pub lightning_max: f64,
    pub chaos_min: f64,
    pub chaos_max: f64,
    pub crit_chance: f64,
    pub attack_rate: f64,
    pub mod_flags: ModFlags,
}

pub fn is_weapon_slot(slot: &str, base: Option<&ItemBaseDef>, item: &Item) -> bool {
    if !matches!(
        slot,
        "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap" | "Weapon 1 Set 3" | "Weapon 2 Set 3"
    ) {
        return false;
    }
    if let Some(b) = base {
        return b.phys_min.is_some() || b.attack_rate.is_some();
    }
    item.phys_min.is_some() || item.attack_rate.is_some()
}

pub fn apply_local_weapon_mod(text: &str, acc: &mut LocalWeaponAccum) -> bool {
    let lower = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower.contains("global")
        || lower.contains("spell")
        || lower.contains(" while ")
        || lower.contains(" per ")
        || lower.contains(" if ")
        || lower.contains(" to attacks")
    {
        return false;
    }
    let (norm, nums) = normalize_numbers(&lower);
    let Some(&v0) = nums.first() else {
        return false;
    };
    let sign = if norm.contains(" reduced ") { -1.0 } else { 1.0 };
    let key = if sign < 0.0 {
        norm.replace(" reduced ", " increased ")
    } else {
        norm
    };
    match key.as_str() {
        "#% increased physical damage" => {
            acc.phys_inc += v0 * sign;
            true
        }
        "#% increased attack speed" => {
            acc.as_inc += v0 * sign;
            true
        }
        "#% increased critical strike chance" | "#% increased critical hit chance" => {
            acc.crit_inc += v0 * sign;
            true
        }
        "#% to critical strike chance" | "#% to critical hit chance" => {
            acc.crit_flat += v0;
            true
        }
        "adds # to # physical damage" if nums.len() >= 2 => {
            acc.phys_min += v0;
            acc.phys_max += nums[1];
            true
        }
        "adds # to # fire damage" if nums.len() >= 2 => {
            acc.fire_min += v0;
            acc.fire_max += nums[1];
            true
        }
        "adds # to # cold damage" if nums.len() >= 2 => {
            acc.cold_min += v0;
            acc.cold_max += nums[1];
            true
        }
        "adds # to # lightning damage" if nums.len() >= 2 => {
            acc.lightning_min += v0;
            acc.lightning_max += nums[1];
            true
        }
        "adds # to # chaos damage" if nums.len() >= 2 => {
            acc.chaos_min += v0;
            acc.chaos_max += nums[1];
            true
        }
        _ => false,
    }
}

#[derive(Default)]
pub struct LocalWeaponAccum {
    pub phys_min: f64,
    pub phys_max: f64,
    pub phys_inc: f64,
    pub fire_min: f64,
    pub fire_max: f64,
    pub cold_min: f64,
    pub cold_max: f64,
    pub lightning_min: f64,
    pub lightning_max: f64,
    pub chaos_min: f64,
    pub chaos_max: f64,
    pub as_inc: f64,
    pub crit_flat: f64,
    pub crit_inc: f64,
}

pub fn finalize_weapon(
    game: Game,
    item: &Item,
    base: Option<&ItemBaseDef>,
    acc: &LocalWeaponAccum,
) -> LocalWeaponStats {
    let base_phys_min = base.and_then(|b| b.phys_min).or(item.phys_min).unwrap_or(0.0);
    let base_phys_max = base.and_then(|b| b.phys_max).or(item.phys_max).unwrap_or(0.0);
    let base_crit = base.and_then(|b| b.crit_chance).or(item.crit_chance).unwrap_or(5.0);
    let base_aps = base.and_then(|b| b.attack_rate).or(item.attack_rate).unwrap_or(1.2);

    let qual = item.quality as f64;
    let (phys_min, phys_max) = if base.and_then(|b| b.phys_min).is_some() {
        let lo = base_phys_min + acc.phys_min;
        let hi = base_phys_max + acc.phys_max;
        let mult = match game {
            Game::Poe1 => (1.0 + (acc.phys_inc + qual) / 100.0).max(0.0),
            Game::Poe2 => (1.0 + acc.phys_inc / 100.0).max(0.0) * (1.0 + qual / 100.0),
        };
        ((lo * mult).round(), (hi * mult).round())
    } else {
        (base_phys_min, base_phys_max)
    };

    let crit = if base.and_then(|b| b.crit_chance).is_some() {
        ((base_crit + acc.crit_flat) * (1.0 + acc.crit_inc / 100.0).max(0.0) * 100.0).round() / 100.0
    } else {
        base_crit
    };
    let aps = if base.and_then(|b| b.attack_rate).is_some() {
        (base_aps * (1.0 + acc.as_inc / 100.0).max(0.0) * 100.0).round() / 100.0
    } else {
        base_aps
    };

    let mut wf = ModFlags::WEAPON;
    if let Some(b) = base {
        match b.item_class.as_str() {
            "Bow" => wf |= ModFlags::BOW | ModFlags::TWO_HAND | ModFlags::WEAPON_RANGED,
            "Crossbow" => wf |= ModFlags::CROSSBOW | ModFlags::TWO_HAND | ModFlags::WEAPON_RANGED,
            "Wand" => wf |= ModFlags::WAND | ModFlags::ONE_HAND | ModFlags::WEAPON_RANGED,
            "Staff" | "Warstaff" => wf |= ModFlags::STAFF | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
            "Quarterstaff" => wf |= ModFlags::QUARTERSTAFF | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
            "Claw" => wf |= ModFlags::CLAW | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
            "Dagger" | "Rune Dagger" => wf |= ModFlags::DAGGER | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
            "One Handed Sword" | "One Hand Sword" | "Thrusting One Handed Sword" => {
                wf |= ModFlags::SWORD | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE
            }
            "Two Handed Sword" | "Two Hand Sword" => {
                wf |= ModFlags::SWORD | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE
            }
            "One Handed Axe" | "One Hand Axe" => {
                wf |= ModFlags::AXE | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE
            }
            "Two Handed Axe" | "Two Hand Axe" => {
                wf |= ModFlags::AXE | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE
            }
            "One Handed Mace" | "One Hand Mace" | "Sceptre" => {
                wf |= ModFlags::MACE | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE
            }
            "Two Handed Mace" | "Two Hand Mace" => {
                wf |= ModFlags::MACE | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE
            }
            "Spear" => wf |= ModFlags::SPEAR | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
            "Flail" => wf |= ModFlags::FLAIL | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
            "Talisman" => wf |= ModFlags::TALISMAN | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
            _ => {}
        }
    }

    LocalWeaponStats {
        phys_min,
        phys_max,
        fire_min: acc.fire_min,
        fire_max: acc.fire_max,
        cold_min: acc.cold_min,
        cold_max: acc.cold_max,
        lightning_min: acc.lightning_min,
        lightning_max: acc.lightning_max,
        chaos_min: acc.chaos_min,
        chaos_max: acc.chaos_max,
        crit_chance: crit,
        attack_rate: aps,
        mod_flags: wf,
    }
}

pub fn apply_global_auras_and_buffs(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    enemy_is_boss: bool,
    wind_dancer_stacks: Option<f64>,
    mod_db: &mut ModDb,
) {
    let Some(skill_set) = build.active_skill_set_ref() else {
        return;
    };
    let mut aura_ctx = ctx.clone();
    aura_ctx.keyword_flags |= KeywordFlags::AURA;
    let aura_eff_inc = mod_db.overlay(&[]).sum(
        ModType::Inc,
        parser.stats.aura_effect,
        &aura_ctx,
        &mut NoopBreakdown,
    );
    let aura_scale = (1.0 + aura_eff_inc / 100.0).max(0.0);
    let mut curse_ctx = ctx.clone();
    curse_ctx.keyword_flags |= KeywordFlags::CURSE;
    let curse_eff_inc = mod_db.overlay(&[]).sum(
        ModType::Inc,
        parser.stats.curse_effect,
        &curse_ctx,
        &mut NoopBreakdown,
    );
    let boss_curse_mult = if enemy_is_boss {
        match build.game {
            Game::Poe1 => 0.67,
            Game::Poe2 => 0.50,
        }
    } else {
        1.0
    };
    let curse_scale = (1.0 + curse_eff_inc / 100.0).max(0.0) * boss_curse_mult;
    let mut curse_limit = 1usize;
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let l = line.text.trim().to_ascii_lowercase();
            if l.contains("curse limit is equal to your maximum power charges") {
                curse_limit = curse_limit.max(4);
            } else if l.contains("additional curse") {
                curse_limit += 1;
            }
        }
    }
    let mut curses_applied = 0usize;

    for (g_idx, grp) in skill_set.groups.iter().enumerate() {
        if !grp.enabled {
            continue;
        }
        for (gem_idx, gem) in grp.gems.iter().enumerate() {
            if !gem.enabled {
                continue;
            }
            let Some(eff) = skills.resolve_non_vaal_effect(
                &gem.skill_id,
                &gem.gem_id,
                gem.variant_id.as_deref(),
                &gem.name_spec,
            ) else {
                continue;
            };
            if eff.support || eff.is_minion() {
                continue;
            }
            if eff.is_herald() {
                ctx.set_condition(parser.conds.affected_by_herald, true);
                let id_l = eff.id.to_ascii_lowercase();
                if id_l.contains("heraldofthunder") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_thunder, true);
                } else if id_l.contains("heraldofice") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_ice, true);
                } else if id_l.contains("heraldofash") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_ash, true);
                }
            }
            if eff.is_mark() {
                ctx.set_condition(parser.conds.enemy_marked, true);
            }
            let eff_level = effective_gem_level(gem, eff, parser, ctx, mod_db);
            let (stat_vals, _) =
                skills.eval_skill_stats(build.game, eff, eff_level, gem.quality, build.level);
            let src_id = 300_000 + (g_idx as u32) * 100 + gem_idx as u32;

            if eff.is_curse() || eff.is_mark() {
                let is_mark = eff.is_mark();
                if !is_mark && curses_applied >= curse_limit {
                    continue;
                }
                let mut applied_any = false;
                let scale = if is_mark { 1.0 } else { curse_scale };
                for (stat_name, val) in &stat_vals {
                    let Some(mappings) = skills.stat_mappings(eff, stat_name) else {
                        continue;
                    };
                    for m in mappings {
                        if let SkillModMapping::Mod {
                            name,
                            ty,
                            value,
                            flags,
                            keyword_flags,
                            div,
                            mult,
                            tags,
                            ..
                        } = m
                        {
                            let base_v = value.unwrap_or(*val) * (*mult) / (*div).max(1e-9);
                            let scaled = (base_v * scale).trunc();
                            let s = parser.stats;
                            let target = match name.as_str() {
                                "FireResist" => Some((s.enemy_fire_resist, ModType::Base)),
                                "ColdResist" => Some((s.enemy_cold_resist, ModType::Base)),
                                "LightningResist" => Some((s.enemy_lightning_resist, ModType::Base)),
                                "ChaosResist" => Some((s.enemy_chaos_resist, ModType::Base)),
                                "ElementalResist" => {
                                    for st in [s.enemy_fire_resist, s.enemy_cold_resist, s.enemy_lightning_resist] {
                                        mod_db.add(Modifier::new(st, ModType::Base, scaled).with_source(src_id));
                                    }
                                    applied_any = true;
                                    None
                                }
                                "DamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_damage_taken, mty))
                                }
                                "ProjectileDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_proj_taken, mty))
                                }
                                "PhysicalDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_phys_taken, mty))
                                }
                                "ChaosDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_chaos_taken, mty))
                                }
                                "SelfExtraCritChance" => Some((s.enemy_crit_chance_taken, ModType::Base)),
                                "SelfCritMultiplier" => Some((s.enemy_crit_multi_taken, ModType::Base)),
                                _ => {
                                    if is_mark && name.starts_with("DamageGainAs") {
                                        push_skill_mod(
                                            parser,
                                            mod_db,
                                            name,
                                            ty,
                                            scaled,
                                            *flags,
                                            *keyword_flags,
                                            tags,
                                            src_id,
                                        );
                                        applied_any = true;
                                    }
                                    None
                                }
                            };
                            if let Some((st, mty)) = target {
                                mod_db.add(Modifier::new(st, mty, scaled).with_source(src_id));
                                applied_any = true;
                            }
                        }
                    }
                }
                if applied_any && !is_mark {
                    curses_applied += 1;
                }
                continue;
            }

            if let Some(&archmage_pct) = stat_vals.get("all_damage_%_to_gain_as_lightning_per_100_max_mana") {
                mod_db.add(
                    Modifier::new(
                        parser.stats.archmage_extra_lightning_per_100_mana,
                        ModType::Base,
                        archmage_pct,
                    )
                    .with_source(src_id),
                );
            }
            if eff.id == "WindDancerPlayer" {
                if let Some(&more_eva) = stat_vals
                    .get("wind_dancer_evasion_rating_+%_final_per_stage")
                    .or_else(|| stat_vals.get("evasion_rating_+%_final_from_wind_dancer"))
                {
                    let max_stages = stat_vals
                        .get("wind_dancer_maximum_number_of_stages")
                        .copied()
                        .unwrap_or(3.0);
                    let stages = wind_dancer_stacks.unwrap_or(max_stages).clamp(0.0, max_stages);
                    if stages > 0.0 {
                        mod_db.add(
                            Modifier::new(parser.stats.evasion, ModType::More, more_eva * stages)
                                .with_source(src_id),
                        );
                    }
                }
            }
            if eff.id == "SorceryWardPlayer" {
                let pct = stat_vals
                    .get("aegis_unique_shield_max_value_from_%_armour_evasion")
                    .copied()
                    .unwrap_or(30.0);
                mod_db.add(
                    Modifier::new(parser.stats.sorcery_ward_pct, ModType::Base, pct)
                        .with_source(src_id),
                );
            }
            if eff.id == "ArcaneCloak" {
                let consume_pct = stat_vals
                    .get("arcane_cloak_consume_%_of_mana")
                    .copied()
                    .unwrap_or(64.0);
                let gain_pct = stat_vals
                    .get("arcane_cloak_gain_%_of_consumed_mana_as_lightning_damage")
                    .copied()
                    .unwrap_or(14.0);
                let absorb_rate = stat_vals
                    .get("arcane_cloak_damage_absorbed_%")
                    .copied()
                    .unwrap_or(75.0);
                let buff_eff = 1.0
                    + stat_vals.get("skill_buff_effect_+%").copied().unwrap_or(0.0) / 100.0;
                let dmg_pct = (consume_pct / 100.0) * gain_pct * buff_eff;
                if dmg_pct > 0.0 {
                    for st in [parser.stats.lightning_min, parser.stats.lightning_max] {
                        mod_db.add(
                            Modifier::new(st, ModType::Base, 1.0)
                                .with_tag(ModTag::PercentStat {
                                    stat: parser.stats.mana,
                                    percent: dmg_pct,
                                })
                                .with_source(src_id),
                        );
                    }
                }
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, 1.0)
                        .with_tag(ModTag::PercentStat {
                            stat: parser.stats.mana,
                            percent: consume_pct,
                        })
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, absorb_rate)
                        .with_source(src_id),
                );
            }
            if eff.id == "MoltenShell" {
                if let Some(&arm) = stat_vals.get("base_physical_damage_reduction_rating") {
                    mod_db.add(
                        Modifier::new(parser.stats.armour, ModType::Base, arm).with_source(src_id),
                    );
                }
                let pct = stat_vals
                    .get("molten_shell_damage_absorb_limit_%_of_armour")
                    .copied()
                    .unwrap_or(10.0);
                let rate = stat_vals
                    .get("molten_shell_damage_absorbed_%")
                    .copied()
                    .unwrap_or(75.0);
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, 1.0)
                        .with_tag(ModTag::PercentStat {
                            stat: parser.stats.armour,
                            percent: pct,
                        })
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, rate)
                        .with_source(src_id),
                );
            }
            if eff.id == "Steelskin" {
                let lim = stat_vals
                    .get("steelskin_damage_absorb_limit")
                    .copied()
                    .unwrap_or(2209.0);
                let rate = stat_vals
                    .get("steelskin_damage_absorbed_%")
                    .copied()
                    .unwrap_or(70.0);
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, lim)
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, rate)
                        .with_source(src_id),
                );
            }

            for (stat_name, val) in stat_vals {
                let Some(mappings) = skills.stat_mappings(eff, &stat_name) else {
                    continue;
                };
                for m in mappings {
                    match m {
                        SkillModMapping::Mod {
                            name,
                            ty,
                            value,
                            flags,
                            keyword_flags,
                            global_effect: Some(ge_type),
                            div,
                            mult,
                            tags,
                        } if ge_type == "Aura" || ge_type == "Buff" || ge_type == "AuraDebuff" || ge_type == "Debuff" => {
                            let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                            if ge_type == "AuraDebuff" || ge_type == "Debuff" {
                                let scaled = if ge_type == "AuraDebuff" {
                                    (base_v * aura_scale).trunc()
                                } else {
                                    base_v
                                };
                                let s = parser.stats;
                                let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                match name.as_str() {
                                    "PhysicalDamageTaken" => mod_db.add(Modifier::new(s.enemy_phys_taken, mty, scaled).with_source(src_id)),
                                    "DamageTaken" => mod_db.add(Modifier::new(s.enemy_damage_taken, mty, scaled).with_source(src_id)),
                                    "ProjectileDamageTaken" => mod_db.add(Modifier::new(s.enemy_proj_taken, mty, scaled).with_source(src_id)),
                                    "FireResist" => mod_db.add(Modifier::new(s.enemy_fire_resist, ModType::Base, scaled).with_source(src_id)),
                                    "ColdResist" => mod_db.add(Modifier::new(s.enemy_cold_resist, ModType::Base, scaled).with_source(src_id)),
                                    "LightningResist" => mod_db.add(Modifier::new(s.enemy_lightning_resist, ModType::Base, scaled).with_source(src_id)),
                                    "ChaosResist" => mod_db.add(Modifier::new(s.enemy_chaos_resist, ModType::Base, scaled).with_source(src_id)),
                                    _ if name.starts_with("DamageGainAs") => {
                                        push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, tags, src_id);
                                    }
                                    _ => {}
                                }
                            } else {
                                let scaled = if ge_type == "Aura" {
                                    (base_v * aura_scale).trunc()
                                } else {
                                    base_v
                                };
                                push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, tags, src_id);
                            }
                        }
                        SkillModMapping::Flag {
                            name,
                            global_effect: Some(ge_type),
                        } if ge_type == "Aura" || ge_type == "Buff" => {
                            push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, &[], src_id);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

pub fn resolve_main_active_skill(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    weapon: Option<LocalWeaponStats>,
    ctx: &mut EvalContext,
    combat: &mut crate::env::CombatConfig,
    mod_db: &mut ModDb,
) -> Option<SkillInput> {
    let skill_set = build.active_skill_set_ref()?;
    let grp_idx = build.main_socket_group.saturating_sub(1) as usize;
    let grp = skill_set
        .groups
        .get(grp_idx)
        .or_else(|| skill_set.groups.iter().find(|g| g.enabled))?;

    let mut active_gems: Vec<(&redux_core::Gem, &GrantedEffectDef)> = Vec::new();
    let mut support_gems: Vec<(&redux_core::Gem, &GrantedEffectDef)> = Vec::new();

    for gem in &grp.gems {
        if !gem.enabled {
            continue;
        }
        let Some(eff) = skills.resolve_non_vaal_effect(
            &gem.skill_id,
            &gem.gem_id,
            gem.variant_id.as_deref(),
            &gem.name_spec,
        ) else {
            continue;
        };
        if eff.support {
            support_gems.push((gem, eff));
        } else {
            active_gems.push((gem, eff));
        }
    }

    let active_idx = grp.main_active_skill.saturating_sub(1) as usize;
    let &(main_gem, main_eff) = active_gems.get(active_idx).or_else(|| active_gems.first())?;

    let mut implicit_supports: Vec<(u32, &GrantedEffectDef)> =
        socketed_item_supported_by_gems(build, grp.slot.as_deref(), skills);
    for (_, sup_eff) in &implicit_supports {
        if sup_eff.id == "SupportArcaneSurge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
    }

    let mut empower_bonus = 0u32;
    for &(sup_gem, sup_eff) in &support_gems {
        if sup_eff.id == "SupportEmpower" || sup_gem.name_spec == "Empower" {
            empower_bonus = empower_bonus.max(sup_gem.level.saturating_sub(1));
        }
        if sup_eff.id == "SupportArcaneSurge" || sup_gem.name_spec == "Arcane Surge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
        if sup_eff.id == "SupportTrinity" && combat.resonance_count <= 0.0 {
            combat.resonance_count = 50.0;
        }
        for fname in &sup_eff.base_mod_flags {
            push_skill_mod(parser, mod_db, fname, "FLAG", 1.0, 0, 0, &[], 410_000);
        }
    }

    let slot_gem_bonus = socketed_item_gem_level_bonus(build, grp.slot.as_deref(), main_eff);
    let eff_level = (effective_gem_level(main_gem, main_eff, parser, ctx, mod_db)
        + empower_bonus
        + slot_gem_bonus)
        .min(40);
    let (stat_vals, lvl_row) = skills.eval_skill_stats(
        build.game,
        main_eff,
        eff_level,
        main_gem.quality,
        build.level,
    );

    let is_attack = main_eff.is_attack();
    let is_spell = main_eff.is_spell() && !is_attack;
    let mut flags = ModFlags::HIT;
    let mut kw = KeywordFlags::HIT;
    if is_attack {
        flags |= ModFlags::ATTACK;
        kw |= KeywordFlags::ATTACK;
        if let Some(w) = weapon {
            flags |= w.mod_flags;
        }
    } else if is_spell {
        flags |= ModFlags::SPELL | ModFlags::CAST;
        kw |= KeywordFlags::SPELL;
    }
    if main_eff.has_skill_type("Melee") || main_eff.has_base_flag("melee") {
        flags |= ModFlags::MELEE | ModFlags::MELEE_HIT;
        ctx.set_condition(parser.conds.at_close_range, true);
    }
    if main_eff.has_skill_type("Projectile") || main_eff.has_base_flag("projectile") {
        flags |= ModFlags::PROJECTILE;
    }
    if (main_eff.has_skill_type("Area") || main_eff.has_base_flag("area"))
        && main_eff.first_part_area != Some(false)
    {
        flags |= ModFlags::AREA;
    }
    if main_eff.has_skill_type("Fire") {
        kw |= KeywordFlags::FIRE;
    }
    if main_eff.has_skill_type("Cold") {
        kw |= KeywordFlags::COLD;
    }
    if main_eff.has_skill_type("Lightning") {
        kw |= KeywordFlags::LIGHTNING;
    }
    if main_eff.has_skill_type("Chaos") {
        kw |= KeywordFlags::CHAOS;
    }
    if main_eff.has_skill_type("Physical") {
        kw |= KeywordFlags::PHYSICAL;
    }
    if main_eff.has_skill_type("Bow") {
        kw |= KeywordFlags::BOW;
    }
    if main_eff.has_skill_type("Totem") || main_eff.has_base_flag("totem") {
        kw |= KeywordFlags::TOTEM;
        flags |= ModFlags::TOTEM;
    }
    if main_eff.has_skill_type("Trap") || main_eff.has_base_flag("trap") {
        kw |= KeywordFlags::TRAP;
        flags |= ModFlags::TRAP;
    }
    if main_eff.has_skill_type("Mine") || main_eff.has_base_flag("mine") {
        kw |= KeywordFlags::MINE;
        flags |= ModFlags::MINE;
    }

    let mut sk = SkillInput {
        is_attack,
        is_spell,
        flags,
        keyword_flags: kw,
        base_phys_min: 0.0,
        base_phys_max: 0.0,
        base_fire_min: 0.0,
        base_fire_max: 0.0,
        base_cold_min: 0.0,
        base_cold_max: 0.0,
        base_lightning_min: 0.0,
        base_lightning_max: 0.0,
        base_chaos_min: 0.0,
        base_chaos_max: 0.0,
        base_phys_dot: 0.0,
        base_fire_dot: 0.0,
        base_cold_dot: 0.0,
        base_lightning_dot: 0.0,
        base_chaos_dot: 0.0,
        spell_damage_applies_to_dot: stat_vals.contains_key("spell_damage_modifiers_apply_to_skill_dot")
            || main_eff.has_skill_type("DegenOnlySpellDamage"),
        damage_effectiveness: lvl_row.as_ref().and_then(|l| l.damage_effectiveness).unwrap_or(1.0),
        base_crit_chance: lvl_row.as_ref().and_then(|l| l.crit_chance).unwrap_or(5.0),
        base_speed: 1.0 / main_eff.cast_time.max(0.05),
        dps_multiplier: main_eff.first_part_dps_mult,
        hits_with_both_weapons: stat_vals.contains_key("display_skill_hits_with_both_weapons_when_dual_wielding"),
        rf_life_mult: 0.0,
        rf_es_mult: 0.0,
    };

    let is_shield_attack = main_eff.has_base_flag("shieldAttack");
    if is_shield_attack {
        ctx.set_condition(parser.conds.off_hand_attack, true);
    }

    if is_attack {
        let base_mult = lvl_row.as_ref().and_then(|l| l.base_multiplier).unwrap_or(1.0);
        let as_mult = lvl_row
            .as_ref()
            .and_then(|l| l.attack_speed_multiplier)
            .map(|m| 1.0 + m / 100.0)
            .unwrap_or(1.0);
        if is_shield_attack {
            let off_min = stat_vals
                .get("off_hand_weapon_minimum_physical_damage")
                .copied()
                .unwrap_or(0.0);
            let off_max = stat_vals
                .get("off_hand_weapon_maximum_physical_damage")
                .copied()
                .unwrap_or(0.0);
            sk.base_phys_min = off_min * base_mult;
            sk.base_phys_max = off_max * base_mult;
            sk.damage_effectiveness = base_mult;
            sk.base_crit_chance = lvl_row.as_ref().and_then(|l| l.crit_chance).unwrap_or(5.0);
            sk.base_speed = lvl_row
                .as_ref()
                .and_then(|l| l.attack_time)
                .filter(|&t| t > 0.0)
                .map(|t| 1000.0 / t)
                .unwrap_or(1.0)
                * as_mult;
        } else {
            let w = weapon.unwrap_or(LocalWeaponStats {
                phys_min: 20.0,
                phys_max: 40.0,
                crit_chance: 5.0,
                attack_rate: 1.2,
                ..Default::default()
            });
            sk.base_phys_min = w.phys_min * base_mult;
            sk.base_phys_max = w.phys_max * base_mult;
            sk.base_fire_min = w.fire_min * base_mult;
            sk.base_fire_max = w.fire_max * base_mult;
            sk.base_cold_min = w.cold_min * base_mult;
            sk.base_cold_max = w.cold_max * base_mult;
            sk.base_lightning_min = w.lightning_min * base_mult;
            sk.base_lightning_max = w.lightning_max * base_mult;
            sk.base_chaos_min = w.chaos_min * base_mult;
            sk.base_chaos_max = w.chaos_max * base_mult;
            sk.damage_effectiveness = base_mult;
            sk.base_crit_chance = w.crit_chance;
            sk.base_speed = (w.attack_rate * as_mult).max(0.05);
        }
    }

    for (stat_name, val) in stat_vals {
        let Some(mappings) = skills.stat_mappings(main_eff, &stat_name) else {
            continue;
        };
        for m in mappings {
            match m {
                SkillModMapping::SkillData { key, value, div } => {
                    let v = value.unwrap_or(val) / (*div).max(1e-9);
                    match key.as_str() {
                        "PhysicalMin" => sk.base_phys_min += v,
                        "PhysicalMax" => sk.base_phys_max += v,
                        "FireMin" => sk.base_fire_min += v,
                        "FireMax" => sk.base_fire_max += v,
                        "ColdMin" => sk.base_cold_min += v,
                        "ColdMax" => sk.base_cold_max += v,
                        "LightningMin" => sk.base_lightning_min += v,
                        "LightningMax" => sk.base_lightning_max += v,
                        "ChaosMin" => sk.base_chaos_min += v,
                        "ChaosMax" => sk.base_chaos_max += v,
                        "PhysicalDot" => sk.base_phys_dot += v,
                        "FireDot" => sk.base_fire_dot += v,
                        "ColdDot" => sk.base_cold_dot += v,
                        "LightningDot" => sk.base_lightning_dot += v,
                        "ChaosDot" => sk.base_chaos_dot += v,
                        "CritChance" => sk.base_crit_chance = v,
                        "damageEffectiveness" => sk.damage_effectiveness = v,
                        "RFLifeMultiplier" => sk.rf_life_mult = v / 6000.0,
                        "RFESMultiplier" => sk.rf_es_mult = v / 6000.0,
                        _ => {}
                    }
                }
                SkillModMapping::Mod {
                    name,
                    ty,
                    value,
                    flags,
                    keyword_flags,
                    global_effect: None,
                    div,
                    mult,
                    tags,
                } => {
                    let v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                    push_skill_mod(parser, mod_db, name, ty, v, *flags, *keyword_flags, tags, 400_000);
                }
                SkillModMapping::Flag {
                    name,
                    global_effect: None,
                } => {
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, &[], 400_000);
                }
                _ => {}
            }
        }
    }

    for (s_idx, (sup_gem, sup_eff)) in support_gems.into_iter().enumerate() {
        let (s_stats, _) = skills.eval_skill_stats(
            build.game,
            sup_eff,
            sup_gem.level,
            sup_gem.quality,
            build.level,
        );
        let src_id = 410_000 + s_idx as u32;
        apply_support_stat_vals(skills, parser, sup_eff, s_stats, src_id, mod_db);
    }
    for (s_idx, (sup_lvl, sup_eff)) in implicit_supports.drain(..).enumerate() {
        let (s_stats, _) = skills.eval_skill_stats(build.game, sup_eff, sup_lvl, 0, build.level);
        let src_id = 420_000 + s_idx as u32;
        apply_support_stat_vals(skills, parser, sup_eff, s_stats, src_id, mod_db);
    }

    Some(sk)
}

fn apply_support_stat_vals(
    skills: &SkillDatabase,
    parser: &ModParser,
    sup_eff: &GrantedEffectDef,
    s_stats: rustc_hash::FxHashMap<String, f64>,
    src_id: u32,
    mod_db: &mut ModDb,
) {
    for (stat_name, val) in s_stats {
        let Some(mappings) = skills.stat_mappings(sup_eff, &stat_name) else {
            continue;
        };
        for m in mappings {
            match m {
                SkillModMapping::Mod {
                    name,
                    ty,
                    value,
                    flags,
                    keyword_flags,
                    global_effect: None,
                    div,
                    mult,
                    tags,
                } => {
                    let v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                    push_skill_mod(parser, mod_db, name, ty, v, *flags, *keyword_flags, tags, src_id);
                }
                SkillModMapping::Flag {
                    name,
                    global_effect: None,
                } => {
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, &[], src_id);
                }
                _ => {}
            }
        }
    }
}

fn socketed_item_supported_by_gems<'a>(
    build: &Build,
    slot: Option<&str>,
    skills: &'a SkillDatabase,
) -> Vec<(u32, &'a GrantedEffectDef)> {
    let mut out = Vec::new();
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return out;
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return out;
    };
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("socketed gems are supported by level ") else {
            continue;
        };
        let mut parts = rest.splitn(2, ' ');
        let Some(lvl_str) = parts.next() else {
            continue;
        };
        let Some(name_str) = parts.next() else {
            continue;
        };
        let Ok(lvl) = lvl_str.parse::<u32>() else {
            continue;
        };
        let clean_name = name_str.trim();
        let eff = skills
            .resolve_effect("", "", None, clean_name)
            .or_else(|| {
                let compact = clean_name
                    .split_whitespace()
                    .map(|w| {
                        let mut c = w.chars();
                        match c.next() {
                            Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                            None => String::new(),
                        }
                    })
                    .collect::<String>();
                skills.effects.get(&format!("Support{compact}"))
            });
        if let Some(eff) = eff.filter(|e| e.support) {
            out.push((lvl, eff));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn push_skill_mod(
    parser: &ModParser,
    mod_db: &mut ModDb,
    name: &str,
    ty: &str,
    val: f64,
    flags: u64,
    keyword_flags: u64,
    skill_tags: &[SkillModTag],
    src_id: u32,
) {
    let (mty, mut val) = match ty {
        "BASE" => (ModType::Base, val),
        "CHANCE" => (ModType::Base, val * 100.0),
        "INC" => (ModType::Inc, val),
        "MORE" => (ModType::More, val),
        "FLAG" => (ModType::Flag, val),
        "OVERRIDE" | "MAX" => (ModType::Override, val),
        _ => return,
    };
    let mut mod_tags: SmallVec<[ModTag; 2]> = SmallVec::new();
    for t in skill_tags {
        match t {
            SkillModTag::Condition { var, neg } => {
                if let Some(cid) = parser.conds.by_pob_var(var) {
                    mod_tags.push(ModTag::Condition { id: cid, neg: *neg });
                } else {
                    return;
                }
            }
            SkillModTag::Multiplier { var, div, limit } => {
                if let Some(stat) = crate::cache_bridge::resolve_multiplier_stat(parser, var) {
                    mod_tags.push(ModTag::Multiplier {
                        stat,
                        div: *div,
                        limit: *limit,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::PerStat { stat, div } => {
                if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                    mod_tags.push(ModTag::Multiplier {
                        stat: sid,
                        div: *div,
                        limit: None,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::PercentStat { stat, percent } => {
                if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                    mod_tags.push(ModTag::PercentStat {
                        stat: sid,
                        percent: *percent,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::MultiplierThreshold {
                var,
                threshold,
                upper,
            } => {
                if let Some(stat) = crate::cache_bridge::resolve_multiplier_stat(parser, var) {
                    mod_tags.push(ModTag::StatThreshold {
                        stat,
                        threshold: *threshold,
                        upper: *upper,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::StatThreshold {
                stat,
                threshold,
                upper,
            } => {
                if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                    mod_tags.push(ModTag::StatThreshold {
                        stat: sid,
                        threshold: *threshold,
                        upper: *upper,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::DistanceRamp { scale } => {
                val *= *scale;
            }
        }
    }
    let stats = parser.resolve_pob_stat(name, None);
    let mf = ModFlags::from_bits_truncate(flags);
    let kw = KeywordFlags::from_bits_truncate(keyword_flags);
    for st in stats {
        let mut m = Modifier::new(st, mty, val)
            .with_flags(mf, kw)
            .with_source(src_id);
        for &mt in &mod_tags {
            m = m.with_tag(mt);
        }
        mod_db.add(m);
    }
}

fn effective_gem_level(
    gem: &redux_core::Gem,
    eff: &GrantedEffectDef,
    parser: &ModParser,
    ctx: &EvalContext,
    mod_db: &ModDb,
) -> u32 {
    let st = mod_db.overlay(&[]);
    let s = parser.stats;
    let mut bonus = st.sum(ModType::Base, s.gem_level_all, ctx, &mut NoopBreakdown);
    if eff.is_spell() {
        bonus += st.sum(ModType::Base, s.gem_level_spell, ctx, &mut NoopBreakdown);
    }
    if eff.is_attack() {
        bonus += st.sum(ModType::Base, s.gem_level_attack, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Melee") || eff.has_base_flag("melee") {
        bonus += st.sum(ModType::Base, s.gem_level_melee, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Projectile") || eff.has_base_flag("projectile") {
        bonus += st.sum(ModType::Base, s.gem_level_projectile, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Fire") {
        bonus += st.sum(ModType::Base, s.gem_level_fire, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Cold") {
        bonus += st.sum(ModType::Base, s.gem_level_cold, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Lightning") {
        bonus += st.sum(ModType::Base, s.gem_level_lightning, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Chaos") {
        bonus += st.sum(ModType::Base, s.gem_level_chaos, ctx, &mut NoopBreakdown);
    }
    if eff.has_skill_type("Physical") {
        bonus += st.sum(ModType::Base, s.gem_level_phys, ctx, &mut NoopBreakdown);
    }
    if eff.is_minion() {
        bonus += st.sum(ModType::Base, s.gem_level_minion, ctx, &mut NoopBreakdown);
    }
    let total = (gem.level + gem.corrupt_level) as f64 + bonus;
    total.clamp(1.0, 40.0).round() as u32
}

fn socketed_item_gem_level_bonus(
    build: &Build,
    slot: Option<&str>,
    eff: &GrantedEffectDef,
) -> u32 {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return 0;
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return 0;
    };
    let mut bonus = 0i32;
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if !lower.contains("level of socketed") {
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower);
        let Some(&v) = nums.first() else {
            continue;
        };
        let n = v.round() as i32;
        let matches = match norm.as_str() {
            "# to level of socketed gems"
            | "# to level of socketed active skill gems"
            | "# to level of socketed skill gems" => true,
            "# to level of socketed spell gems" => eff.is_spell(),
            "# to level of socketed attack gems" => eff.is_attack(),
            "# to level of socketed melee gems" => {
                eff.has_skill_type("Melee") || eff.has_base_flag("melee")
            }
            "# to level of socketed bow gems" => eff.has_skill_type("Bow"),
            "# to level of socketed projectile gems" => {
                eff.has_skill_type("Projectile") || eff.has_base_flag("projectile")
            }
            "# to level of socketed aoe gems" => {
                eff.has_skill_type("Area") || eff.has_base_flag("area")
            }
            "# to level of socketed duration gems" => eff.has_skill_type("Duration"),
            "# to level of socketed trap or mine gems" => {
                eff.has_skill_type("Trap") || eff.has_skill_type("Mine")
            }
            "# to level of socketed aura gems" => eff.is_aura(),
            "# to level of socketed curse gems" => eff.is_curse(),
            "# to level of socketed fire gems" => eff.has_skill_type("Fire"),
            "# to level of socketed cold gems" => eff.has_skill_type("Cold"),
            "# to level of socketed lightning gems" => eff.has_skill_type("Lightning"),
            "# to level of socketed chaos gems" => eff.has_skill_type("Chaos"),
            "# to level of socketed physical gems" => eff.has_skill_type("Physical"),
            "# to level of socketed elemental gems" => {
                eff.has_skill_type("Fire")
                    || eff.has_skill_type("Cold")
                    || eff.has_skill_type("Lightning")
            }
            _ => false,
        };
        if matches {
            bonus += n;
        }
    }
    bonus.max(0) as u32
}
