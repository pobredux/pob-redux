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
    pub reload_time: f64,
    pub accuracy_flat: f64,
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
        "# to accuracy rating" => {
            acc.accuracy_flat += v0;
            false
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
    pub accuracy_flat: f64,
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
        let _ = game;
        let mult = (1.0 + acc.phys_inc / 100.0).max(0.0) * (1.0 + qual / 100.0);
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
        reload_time: base.and_then(|b| b.reload_time).unwrap_or(0.0),
        accuracy_flat: acc.accuracy_flat,
        mod_flags: wf,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReservationSummary {
    pub life_reserved_pct: f64,
    pub life_reserved_flat: f64,
    pub mana_reserved_pct: f64,
    pub mana_reserved_flat: f64,
    pub has_petrified_blood: bool,
    pub has_pride: bool,
    pub exerting_warcry_count: u32,
    pub has_intimidating_cry: bool,
    pub aura_herald_count: u32,
    pub herald_count: u32,
    pub frost_bomb_ele_exposure: bool,
    pub frost_bomb_cold_exposure: bool,
    pub barrage_repeats: f64,
    pub barrage_repeat_dmg_mult: f64,
    pub barrage_cooldown: f64,
    pub barrage_cd_pct_of_atk: f64,
    pub barrage_cdr_mult: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn apply_global_auras_and_buffs(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    enemy_is_boss: bool,
    wind_dancer_stacks: Option<f64>,
    pride_max_effect: bool,
    mod_db: &mut ModDb,
) -> ReservationSummary {
    let mut res = ReservationSummary::default();
    let Some(skill_set) = build.active_skill_set_ref() else {
        return res;
    };
    let s = parser.stats;
    let mut aura_ctx = ctx.clone();
    aura_ctx.keyword_flags |= KeywordFlags::AURA;
    let store0 = mod_db.overlay(&[]);
    let aura_eff_inc = store0.sum(ModType::Inc, s.aura_effect, &aura_ctx, &mut NoopBreakdown);
    let herald_eff_inc = store0.sum(ModType::Inc, s.herald_buff_effect, ctx, &mut NoopBreakdown);
    let herald_scale = (1.0 + herald_eff_inc / 100.0).max(0.0);
    let aura_eff_enemy_inc =
        store0.sum(ModType::Inc, s.aura_effect_on_enemies, &aura_ctx, &mut NoopBreakdown);
    let pride_eff_inc = store0.sum(ModType::Inc, s.pride_aura_effect, &aura_ctx, &mut NoopBreakdown);
    let aura_scale = (1.0 + aura_eff_inc / 100.0).max(0.0);
    let aura_debuff_scale = (1.0 + (aura_eff_inc + aura_eff_enemy_inc) / 100.0).max(0.0);
    let global_bm = store0.flag(s.blood_magic, ctx);
    let global_mana_res_eff = store0.sum(ModType::Inc, s.reservation_efficiency, ctx, &mut NoopBreakdown)
        + store0.sum(ModType::Inc, s.generic_reservation_efficiency, ctx, &mut NoopBreakdown);
    let global_life_res_eff = store0.sum(ModType::Inc, s.life_reservation_efficiency, ctx, &mut NoopBreakdown)
        + store0.sum(ModType::Inc, s.generic_reservation_efficiency, ctx, &mut NoopBreakdown);
    let mut curse_ctx = ctx.clone();
    curse_ctx.keyword_flags |= KeywordFlags::CURSE;
    let curse_eff_inc = store0.sum(ModType::Inc, s.curse_effect, &curse_ctx, &mut NoopBreakdown);
    let boss_curse_mult = if enemy_is_boss {
        match build.game {
            Game::Poe1 => 0.67,
            Game::Poe2 => 0.50,
        }
    } else {
        1.0
    };
    let curse_scale = (1.0 + curse_eff_inc / 100.0).max(0.0) * boss_curse_mult;
    let mut curse_limit =
        (1.0 + store0.sum(ModType::Base, s.curse_limit, ctx, &mut NoopBreakdown)).max(1.0) as usize;
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let l = line.text.trim().to_ascii_lowercase();
            if l.contains("curse limit is equal to your maximum power charges") {
                curse_limit = curse_limit.max(4);
            } else if l.contains("additional curse") && !l.contains("you can apply") {
                curse_limit += 1;
            }
        }
    }
    let mut curses_applied = 0usize;

    let active_ws = build.active_weapon_set();
    for (g_idx, grp) in skill_set.groups.iter().enumerate() {
        if !grp.enabled {
            continue;
        }
        let inactive_swap = grp.slot.as_deref().is_some_and(|slot| match active_ws {
            2 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
            3 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap"),
            _ => matches!(slot, "Weapon 1 Swap" | "Weapon 2 Swap" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
        });
        if inactive_swap {
            if build.game == Game::Poe2 {
                let has_swap_buff = grp.gems.iter().any(|g| {
                    g.enabled
                        && matches!(
                            g.skill_id.as_str(),
                            "SigilOfPowerPlayer"
                                | "ManaTempestPlayer"
                                | "FrostBombPlayer"
                                | "ElementalWeaknessPlayer"
                                | "ConductivityPlayer"
                                | "FlammabilityPlayer"
                                | "HypothermiaPlayer"
                                | "DespairPlayer"
                        )
                });
                if !has_swap_buff {
                    continue;
                }
            } else {
                continue;
            }
        }
        let mut group_bm = global_bm;
        let mut group_blessing = false;
        let mut group_res_mult = 1.0f64;
        let mut slot_res_eff = 0.0f64;
        if build.game == Game::Poe1 {
            let (item_bm, item_eff, item_mult) = socketed_item_reservation_mods(build, grp.slot.as_deref());
            group_bm |= item_bm;
            slot_res_eff += item_eff;
            group_res_mult *= item_mult;
            let implicit_sups = socketed_item_supported_by_gems(build, grp.slot.as_deref(), skills);
            for (slvl, seff) in implicit_sups {
                apply_support_reservation_effect(
                    skills,
                    build.game,
                    seff,
                    slvl,
                    0,
                    build.level,
                    &mut group_bm,
                    &mut group_blessing,
                    &mut group_res_mult,
                );
            }
            for gem in &grp.gems {
                if !gem.enabled {
                    continue;
                }
                let Some(seff) = skills.resolve_non_vaal_effect(
                    &gem.skill_id,
                    &gem.gem_id,
                    gem.variant_id.as_deref(),
                    &gem.name_spec,
                ) else {
                    continue;
                };
                if seff.support {
                    apply_support_reservation_effect(
                        skills,
                        build.game,
                        seff,
                        gem.level + gem.corrupt_level,
                        gem.quality,
                        build.level,
                        &mut group_bm,
                        &mut group_blessing,
                        &mut group_res_mult,
                    );
                }
            }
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
            if eff.support {
                continue;
            }
            let is_permanent_reserver = eff.is_aura()
                || eff.is_herald()
                || eff.has_skill_type("Buff")
                || eff.has_skill_type("Stance")
                || matches!(
                    eff.id.as_str(),
                    "SummonSkitterbots"
                        | "ArcticArmour"
                        | "TempestShield"
                        | "PetrifiedBlood"
                        | "BloodAndSand"
                        | "FleshAndStone"
                        | "Autoexertion"
                        | "Spellslinger"
                );
            if eff.is_minion() && !is_permanent_reserver {
                continue;
            }
            if eff.id == "PetrifiedBlood" {
                res.has_petrified_blood = true;
            }
            if eff.id == "Pride" {
                res.has_pride = true;
                ctx.set_condition(parser.conds.affected_by_pride, true);
            }
            match eff.id.as_str() {
                "Purity" | "PurityOfElements" => ctx.set_condition(parser.conds.affected_by_purity_of_elements, true),
                "FireResistAura" | "PurityOfFire" => ctx.set_condition(parser.conds.affected_by_purity_of_fire, true),
                "ColdResistAura" | "PurityOfIce" => ctx.set_condition(parser.conds.affected_by_purity_of_ice, true),
                "LightningResistAura" | "PurityOfLightning" => ctx.set_condition(parser.conds.affected_by_purity_of_lightning, true),
                "Determination" => ctx.set_condition(parser.conds.affected_by_determination, true),
                "Grace" => ctx.set_condition(parser.conds.affected_by_grace, true),
                "Discipline" => ctx.set_condition(parser.conds.affected_by_discipline, true),
                "Hatred" => ctx.set_condition(parser.conds.affected_by_hatred, true),
                "Wrath" => ctx.set_condition(parser.conds.affected_by_wrath, true),
                "Anger" => ctx.set_condition(parser.conds.affected_by_anger, true),
                "SpellDamageAura" | "Zealotry" => ctx.set_condition(parser.conds.affected_by_zealotry, true),
                "DamageOverTimeAura" | "Malevolence" => ctx.set_condition(parser.conds.affected_by_malevolence, true),
                "AccuracyAndCritsAura" | "Precision" => ctx.set_condition(parser.conds.affected_by_precision, true),
                "Vitality" => ctx.set_condition(parser.conds.affected_by_vitality, true),
                "Clarity" => ctx.set_condition(parser.conds.affected_by_clarity, true),
                "BarragePlayer" => {
                    let grp_cdr: f64 = grp
                        .gems
                        .iter()
                        .filter(|g| g.enabled)
                        .map(|g| match g.skill_id.as_str() {
                            "SupportCooldownRecoveryPlayer" | "SupportCooldownRecoveryPlayerOne" => 25.0,
                            "SupportCooldownRecoveryPlayerTwo" => 35.0,
                            _ => 0.0,
                        })
                        .sum();
                    let b_lvl = effective_gem_level(gem, eff, parser, ctx, mod_db).max(1);
                    let cd_pct = if b_lvl <= 30 {
                        (600.0 - 10.0 * (b_lvl - 1) as f64).max(310.0)
                    } else {
                        (310.0 - 5.0 * (b_lvl - 30) as f64).max(200.0)
                    };
                    res.barrage_repeats = 2.0;
                    res.barrage_repeat_dmg_mult = (0.50 + 0.0025 * gem.quality as f64).clamp(0.1, 1.0);
                    res.barrage_cooldown = 2.0;
                    res.barrage_cd_pct_of_atk = cd_pct;
                    res.barrage_cdr_mult = (1.0 + grp_cdr / 100.0).max(0.1);
                }
                _ => {}
            }
            if eff.id == "FrostBombPlayer" {
                res.frost_bomb_ele_exposure = true;
                if grp.gems.iter().any(|g| g.enabled && g.skill_id == "SupportPotentExposurePlayer") {
                    mod_db.add(
                        Modifier::new(parser.stats.exposure_effect, ModType::Inc, 30.0)
                            .with_source(300_000 + (g_idx as u32) * 100),
                    );
                }
            } else if eff.id == "FrostBomb" {
                res.frost_bomb_cold_exposure = true;
            }
            if matches!(eff.id.as_str(), "BloodAndSand" | "FleshAndStone")
                && !ctx.condition(parser.conds.sand_stance)
            {
                ctx.set_condition(parser.conds.blood_stance, true);
            }
            if build.game == Game::Poe1
                && matches!(
                    eff.id.as_str(),
                    "IntimidatingCry"
                        | "SeismicCry"
                        | "RallyingCry"
                        | "AncestralCry"
                        | "InfernalCry"
                        | "BattlemagesCry"
                        | "VengefulCry"
                )
            {
                res.exerting_warcry_count += 1;
                if eff.id == "IntimidatingCry" {
                    res.has_intimidating_cry = true;
                }
            }
            if eff.is_aura() || eff.is_herald() {
                res.aura_herald_count += 1;
            }
            if eff.is_herald() {
                res.herald_count += 1;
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
            let (stat_vals, lvl_row) =
                skills.eval_skill_stats(build.game, eff, eff_level, gem.quality, build.level);
            if build.game == Game::Poe1
                && is_permanent_reserver
                && eff.has_skill_type("HasReservation")
                && !eff.has_skill_type("ReservationBecomesCost")
                && !group_blessing
            {
                if let Some(row) = lvl_row.as_ref() {
                    let mut m_pct = row.mana_reservation_percent.unwrap_or(0.0);
                    let mut m_flat = row.mana_reservation_flat.unwrap_or(0.0);
                    let mut l_pct = row.life_reservation_percent.unwrap_or(0.0);
                    let mut l_flat = row.life_reservation_flat.unwrap_or(0.0);
                    if group_bm {
                        l_pct += m_pct;
                        l_flat += m_flat;
                        m_pct = 0.0;
                        m_flat = 0.0;
                    }
                    let m_eff = (global_mana_res_eff + slot_res_eff).max(-99.0);
                    let l_eff = (global_life_res_eff + slot_res_eff).max(-99.0);
                    if m_pct > 0.0 {
                        let base_bp = (m_pct * 100.0 * group_res_mult).trunc();
                        res.mana_reserved_pct +=
                            (base_bp / (1.0 + m_eff / 100.0)).round().max(0.0) / 100.0;
                    }
                    if m_flat > 0.0 {
                        let base_f = (m_flat * group_res_mult).trunc();
                        res.mana_reserved_flat +=
                            (base_f / (1.0 + m_eff / 100.0)).round().max(0.0);
                    }
                    if l_pct > 0.0 {
                        let base_bp = (l_pct * 100.0 * group_res_mult).trunc();
                        res.life_reserved_pct +=
                            (base_bp / (1.0 + l_eff / 100.0)).round().max(0.0) / 100.0;
                    }
                    if l_flat > 0.0 {
                        let base_f = (l_flat * group_res_mult).trunc();
                        res.life_reserved_flat +=
                            (base_f / (1.0 + l_eff / 100.0)).round().max(0.0);
                    }
                }
            }
            if eff.id == "SummonSkitterbots" {
                ctx.set_condition(parser.conds.enemy_shocked, true);
                ctx.set_condition(parser.conds.enemy_chilled, true);
            }
            if eff.is_minion() && eff.id != "SummonSkitterbots" {
                continue;
            }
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
            } else if eff.id == "ArchmagePlayer" && eff.local_stat_map.is_empty() {
                if let Some(&archmage_pct) = stat_vals.get(
                    "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
                ) {
                    mod_db.add(
                        Modifier::new(
                            parser.stats.archmage_extra_lightning_per_100_mana,
                            ModType::Base,
                            archmage_pct,
                        )
                        .with_source(src_id),
                    );
                }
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
                    Modifier::new(parser.stats.sorcery_ward_pct, ModType::Override, pct)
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
                                    stat: parser.stats.mana_unreserved,
                                    percent: dmg_pct,
                                })
                                .with_source(src_id),
                        );
                    }
                }
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, 1.0)
                        .with_tag(ModTag::PercentStat {
                            stat: parser.stats.mana_unreserved,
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

            if eff.id == "ArchonOfChayulaPlayer" {
                let more_v = 20.0 + (0.25 * gem.quality as f64).trunc();
                mod_db.add(Modifier::new(parser.stats.phys_damage, ModType::More, more_v).with_source(src_id));
                mod_db.add(Modifier::new(parser.stats.chaos_damage, ModType::More, more_v).with_source(src_id));
                continue;
            }
            if eff.id == "IntoTheBreachPlayer" {
                let gem_rem = stat_vals.get("remnant_effect_+%").copied().unwrap_or(0.0);
                let db_rem = mod_db.overlay(&[]).sum(
                    ModType::Inc,
                    parser.stats.remnant_effect,
                    ctx,
                    &mut NoopBreakdown,
                );
                let base_gain = stat_vals.get("breach_flame_chaos_addition_%").copied().unwrap_or(7.0);
                let purple_only = mod_db.overlay(&[]).flag(parser.stats.purple_flames_only, ctx);
                let stacks = if purple_only { 10.0 } else { 5.0 };
                let rem_mult = (1.0 + (gem_rem + db_rem) / 100.0).max(0.0);
                let total_gain = (base_gain * rem_mult * stacks).floor();
                if total_gain > 0.0 {
                    mod_db.add(
                        Modifier::new(parser.stats.all_as_extra_chaos, ModType::Base, total_gain)
                            .with_source(src_id),
                    );
                }
                continue;
            }
            if eff.id == "Pride" {
                let key = if pride_max_effect {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%_max"
                } else {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%"
                };
                if let Some(&v) = stat_vals.get(key) {
                    let p_scale = (1.0 + (aura_eff_inc + aura_eff_enemy_inc + pride_eff_inc) / 100.0).max(0.0);
                    mod_db.add(
                        Modifier::new(parser.stats.enemy_phys_taken, ModType::More, (v * p_scale).trunc())
                            .with_source(src_id),
                    );
                }
                continue;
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
                                    (base_v * aura_debuff_scale).trunc()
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
                                } else if eff.is_herald() {
                                    (base_v * herald_scale).trunc()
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
            let paired_add_id = skills
                .gems_by_id
                .get(&gem.gem_id)
                .and_then(|g| g.additional_granted_effect_id.as_deref())
                .or(match eff.id.as_str() {
                    "WarBannerReservationPlayer" => Some("WarBannerPlayer"),
                    "DreadBannerReservationPlayer" => Some("DreadBannerPlayer"),
                    "DefianceBannerReservationPlayer" => Some("DefianceBannerPlayer"),
                    _ => None,
                });
            if let Some(add_id) = paired_add_id {
                if let Some(add_eff) = skills.effects.get(add_id) {
                    if !add_eff.support
                        && (add_eff.is_aura()
                            || add_eff.has_skill_type("Buff")
                            || add_eff.id.contains("Banner"))
                    {
                        let (add_stats, _) = skills.eval_skill_stats(
                            build.game,
                            add_eff,
                            eff_level,
                            gem.quality,
                            build.level,
                        );
                        for (stat_name, val) in add_stats {
                            let Some(mappings) = skills.stat_mappings(add_eff, &stat_name) else {
                                continue;
                            };
                            for m in mappings {
                                if let SkillModMapping::Mod {
                                    name,
                                    ty,
                                    value,
                                    flags,
                                    keyword_flags,
                                    global_effect: Some(ge_type),
                                    div,
                                    mult,
                                    tags,
                                } = m
                                {
                                    if ge_type == "Aura" || ge_type == "Buff" {
                                        let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                                        let scaled = if ge_type == "Aura" {
                                            (base_v * aura_scale).trunc()
                                        } else {
                                            base_v
                                        };
                                        push_skill_mod(
                                            parser,
                                            mod_db,
                                            name,
                                            ty,
                                            scaled,
                                            *flags,
                                            *keyword_flags,
                                            tags,
                                            src_id + 50,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    res
}

#[allow(clippy::too_many_arguments)]
fn apply_support_reservation_effect(
    skills: &SkillDatabase,
    game: Game,
    seff: &GrantedEffectDef,
    level: u32,
    quality: u32,
    char_level: u32,
    group_bm: &mut bool,
    group_blessing: &mut bool,
    group_res_mult: &mut f64,
) {
    match seff.id.as_str() {
        "SupportArrogance" | "SupportBloodMagic" => {
            *group_bm = true;
        }
        "SupportDivineBlessing"
        | "SupportEternalBlessing"
        | "SupportGuardianBlessing"
        | "SupportGuardiansBlessing" => {
            *group_blessing = true;
            return;
        }
        _ => {}
    }
    if matches!(
        seff.id.as_str(),
        "SupportEnlighten"
            | "SupportAwakenedEnlighten"
            | "SupportArrogance"
            | "SupportBloodMagic"
            | "SupportEmpower"
            | "SupportAwakenedEmpower"
            | "SupportEnhance"
            | "SupportAwakenedEnhance"
            | "SupportGenerosity"
            | "SupportAwakenedGenerosity"
            | "SupportLifetap"
            | "SupportMoreDuration"
            | "SupportIncreasedAreaOfEffect"
            | "SupportInspiration"
            | "SupportSwiftAffliction"
            | "SupportEfficacy"
            | "SupportBlasphemy"
            | "SupportAwakenedBlasphemy"
    ) {
        let (_, srow) = skills.eval_skill_stats(game, seff, level, quality, char_level);
        if let Some(mm) = srow.and_then(|r| r.mana_multiplier) {
            *group_res_mult *= (1.0 + mm / 100.0).max(0.0);
        }
    }
}

fn socketed_item_reservation_mods(build: &Build, slot: Option<&str>) -> (bool, f64, f64) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return (false, 0.0, 1.0);
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return (false, 0.0, 1.0);
    };
    let mut bm = false;
    let mut res_eff = 0.0f64;
    let mut res_mult = 1.0f64;
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if lower == "socketed gems have blood magic" {
            bm = true;
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower);
        let Some(&v) = nums.first() else {
            continue;
        };
        match norm.as_str() {
            "socketed gems have #% increased reservation efficiency"
            | "socketed gems have #% increased mana reservation efficiency"
            | "socketed skill gems have #% increased reservation efficiency" => {
                res_eff += v;
            }
            "socketed skill gems get a #% cost & reservation multiplier"
            | "socketed gems have a #% cost & reservation multiplier" => {
                res_mult *= (v / 100.0).max(0.0);
            }
            _ => {}
        }
    }
    (bm, res_eff, res_mult)
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_main_active_skill(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    rules: crate::GameRules,
    weapon: Option<LocalWeaponStats>,
    offhand_weapon: Option<LocalWeaponStats>,
    life_flask_recovery: f64,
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

    struct ActiveCandidate<'a> {
        gem: &'a redux_core::Gem,
        eff: &'a GrantedEffectDef,
        trigger_rate: Option<f64>,
        is_triggered: bool,
    }
    let mut active_gems: Vec<ActiveCandidate<'_>> = Vec::new();
    let mut support_gems: Vec<(&redux_core::Gem, &GrantedEffectDef)> = Vec::new();
    let mut first_active_gem: Option<&redux_core::Gem> = None;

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
            if first_active_gem.is_none() {
                first_active_gem = Some(gem);
            }
            active_gems.push(ActiveCandidate {
                gem,
                eff,
                trigger_rate: None,
                is_triggered: false,
            });
            if let Some(ginfo) = skills.gems_by_id.get(&gem.gem_id) {
                if let Some(add_id) = ginfo.additional_granted_effect_id.as_deref() {
                    if let Some(add_eff) = skills.effects.get(add_id) {
                        if !add_eff.support {
                            active_gems.push(ActiveCandidate {
                                gem,
                                eff: add_eff,
                                trigger_rate: None,
                                is_triggered: add_eff.has_skill_type("Triggered"),
                            });
                        }
                    }
                }
            }
        }
    }
    for &(sup_gem, sup_eff) in &support_gems {
        let granted: Option<(&str, Option<f64>)> = match sup_eff.id.as_str() {
            "SupportDoedresUndoingPlayer" => Some(("ChaosFrogExplosionPlayer", Some(8.0))),
            "SupportImpendingDoomPlayer" => Some(("DoomBlastPlayer", None)),
            "SupportImpendingDoomTwoPlayer" => Some(("DoomBlastPlayerTwo", None)),
            "SupportShockwave" => Some(("Shockwave", None)),
            "SupportVoidShockwave" => Some(("TriggeredSupportVoidShockwave", None)),
            _ => None,
        };
        if let Some((gid, tr)) = granted {
            if let Some(geff) = skills.effects.get(gid) {
                active_gems.push(ActiveCandidate {
                    gem: first_active_gem.unwrap_or(sup_gem),
                    eff: geff,
                    trigger_rate: tr,
                    is_triggered: true,
                });
            }
        }
    }

    let active_idx = grp.main_active_skill.saturating_sub(1) as usize;
    let has_meta_trigger = active_gems.iter().any(|c| c.eff.has_skill_type("Meta"))
        || support_gems.iter().any(|(_, se)| {
            se.id.starts_with("SupportMeta") || se.id == "SupportSpellslingerPlayer"
        });
    let chosen = active_gems.get(active_idx).or_else(|| active_gems.first())?;
    let (main_gem, mut main_eff) = (chosen.gem, chosen.eff);
    let mut crossbow_bolt_count = 1.0f64;
    let mut crossbow_reload_time = 0.0f64;
    if main_eff.has_skill_type("CrossbowAmmoSkill") {
        let ammo_lvl = effective_gem_level(main_gem, main_eff, parser, ctx, mod_db);
        let (ammo_stats, _) =
            skills.eval_skill_stats(build.game, main_eff, ammo_lvl, main_gem.quality, build.level);
        if let Some(&bolts) = ammo_stats.get("base_number_of_crossbow_bolts") {
            crossbow_bolt_count = bolts.max(1.0);
        }
        if let Some(&rel_more) = ammo_stats.get("active_skill_reload_speed_+%_final") {
            mod_db.add(Modifier::new(parser.stats.reload_speed, ModType::More, rel_more).with_source(400_000));
        }
        let paired = skills
            .gems_by_id
            .get(&main_gem.gem_id)
            .and_then(|g| g.additional_granted_effect_id.as_deref())
            .and_then(|id| skills.effects.get(id))
            .or_else(|| {
                main_eff
                    .id
                    .strip_suffix("AmmoPlayer")
                    .and_then(|p| skills.effects.get(&format!("{p}Player")))
            });
        if let Some(firing) = paired {
            main_eff = firing;
        }
        crossbow_reload_time = weapon.map_or(0.0, |w| w.reload_time);
    } else if main_eff.has_skill_type("CrossbowSkill") {
        crossbow_reload_time = weapon.map_or(0.0, |w| w.reload_time);
        if let Some(ammo_eff) = active_gems
            .iter()
            .find(|c| c.gem.gem_id == main_gem.gem_id && c.eff.has_skill_type("CrossbowAmmoSkill"))
            .map(|c| c.eff)
        {
            let ammo_lvl = effective_gem_level(main_gem, ammo_eff, parser, ctx, mod_db);
            let (ammo_stats, _) =
                skills.eval_skill_stats(build.game, ammo_eff, ammo_lvl, main_gem.quality, build.level);
            if let Some(&bolts) = ammo_stats.get("base_number_of_crossbow_bolts") {
                crossbow_bolt_count = bolts.max(1.0);
            }
            if let Some(&rel_more) = ammo_stats.get("active_skill_reload_speed_+%_final") {
                mod_db.add(Modifier::new(parser.stats.reload_speed, ModType::More, rel_more).with_source(400_000));
            }
        }
    }
    let is_meta_triggered = has_meta_trigger && !main_eff.has_skill_type("Meta");
    let is_triggered = chosen.is_triggered || is_meta_triggered;
    let mut trigger_rate = chosen.trigger_rate;
    if is_meta_triggered && trigger_rate.is_none() {
        let store_m = mod_db.overlay(&[]);
        let energy_inc = store_m.sum(ModType::Inc, parser.stats.meta_energy_gain, ctx, &mut NoopBreakdown)
            + support_gems
                .iter()
                .map(|(_, se)| match se.id.as_str() {
                    "SupportBoundlessEnergyPlayer" | "SupportBoundlessEnergyPlayerOne" => 25.0,
                    "SupportBoundlessEnergyPlayerTwo" => 45.0,
                    "SupportEnergyRetentionPlayer" => 35.0,
                    _ => 0.0,
                })
                .sum::<f64>();
        let base_rate = 0.65 / main_eff.cast_time.max(0.35);
        trigger_rate = Some((base_rate * (1.0 + energy_inc / 100.0).max(0.1)).clamp(0.1, 6.0));
    }

    let mut implicit_supports: Vec<(u32, &GrantedEffectDef)> =
        socketed_item_supported_by_gems(build, grp.slot.as_deref(), skills);
    apply_socketed_item_local_skill_mods(build, grp.slot.as_deref(), parser, mod_db);
    for (_, sup_eff) in &implicit_supports {
        if sup_eff.id == "SupportArcaneSurge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        } else if sup_eff.id == "SupportLifetap" {
            ctx.set_condition(parser.conds.lifetap, true);
        } else if sup_eff.id == "SupportCruelty" {
            ctx.set_stat_value(parser.stats.mult_cruelty, 40.0);
        }
    }

    let mut empower_bonus = 0u32;
    let mut multi_throw_mult = 1.0f64;
    let mut support_dps_mult = 1.0f64;
    let mut sup_adds_mine = false;
    let mut sup_adds_trap = false;
    let mut sup_adds_totem = false;
    for &(sup_gem, sup_eff) in &support_gems {
        if sup_eff.id == "SupportEmpower" || sup_gem.name_spec == "Empower" {
            empower_bonus = empower_bonus.max(sup_gem.level.saturating_sub(1));
        }
        if sup_eff.id == "SupportArcaneSurge" || sup_gem.name_spec == "Arcane Surge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
        if sup_eff.id == "SupportLifetap" || sup_gem.name_spec == "Lifetap" {
            ctx.set_condition(parser.conds.lifetap, true);
        }
        if sup_eff.id == "SupportCruelty" || sup_gem.name_spec == "Cruelty" {
            ctx.set_stat_value(parser.stats.mult_cruelty, 40.0);
        }
        if sup_eff.id == "SupportInfusedChannelling" {
            ctx.set_condition(parser.conds.infusion_active, true);
        }
        if sup_eff.id == "SupportTrinity" && combat.resonance_count <= 0.0 {
            combat.resonance_count = 50.0;
        }
        if matches!(sup_eff.id.as_str(), "SupportIntensify" | "SupportPinpoint")
            && combat.intensity_stacks.is_none()
        {
            combat.intensity_stacks = Some(3.0);
        }
        if sup_eff.id == "SupportOverloadedIntensity" && combat.overloaded_intensity.is_none() {
            combat.overloaded_intensity = Some(4.0);
        }
        if sup_eff.id == "SupportInspiration" && combat.inspiration_charges.is_none() {
            combat.inspiration_charges = Some(5.0);
        }
        if sup_eff.add_flags.iter().any(|f| f == "mine") {
            sup_adds_mine = true;
        }
        if sup_eff.add_flags.iter().any(|f| f == "trap") {
            sup_adds_trap = true;
        }
        if sup_eff.add_flags.iter().any(|f| f == "totem") {
            sup_adds_totem = true;
        }
        match sup_eff.id.as_str() {
            "SupportMinefield" => multi_throw_mult *= 5.0,
            "SupportClusterTraps" => multi_throw_mult *= 4.0,
            "SupportMultipleTraps" => multi_throw_mult *= 3.0,
            "SupportSwiftAssembly" => multi_throw_mult *= 1.6,
            "SupportSacredWisps" => support_dps_mult *= 1.5,
            "SupportReturningProjectiles" => support_dps_mult *= 1.39,
            "SupportHighImpactMine" => {
                mod_db.add(
                    Modifier::new(parser.stats.double_damage_chance, ModType::Base, 30.0)
                        .with_source(410_000),
                );
            }
            "SupportBlastchainMine" => {
                mod_db.add(
                    Modifier::new(parser.stats.damage, ModType::More, 40.0)
                        .with_source(410_000),
                );
            }
            _ => {}
        }
        if matches!(sup_eff.id.as_str(), "SupportFistOfWar" | "SupportFistofWar") {
            let (f_stats, _) =
                skills.eval_skill_stats(build.game, sup_eff, sup_gem.level, sup_gem.quality, build.level);
            let more_pct = f_stats
                .get("support_ancestral_slam_damage_+%_final")
                .copied()
                .unwrap_or(98.0);
            mod_db.add(
                Modifier::new(parser.stats.fist_of_war_more, ModType::Base, more_pct)
                    .with_source(410_000),
            );
        }
        for fname in &sup_eff.base_mod_flags {
            push_skill_mod(parser, mod_db, fname, "FLAG", 1.0, 0, 0, &[], 410_000);
        }
    }

    let slot_gem_bonus = socketed_item_gem_level_bonus(build, grp.slot.as_deref(), main_eff);
    let named_skill_bonus = named_skill_level_bonus(build, main_eff);
    let global_quality_bonus = global_gem_quality_bonus(build);
    let eff_level = (effective_gem_level(main_gem, main_eff, parser, ctx, mod_db)
        + empower_bonus
        + slot_gem_bonus
        + named_skill_bonus)
        .min(40);
    let eff_quality = main_gem.quality.saturating_add(global_quality_bonus);
    let mut chosen_ss = main_gem.stat_set_index.unwrap_or(1);
    let (mut stat_vals, mut lvl_row) = skills.eval_stat_set_stats(
        build.game,
        main_eff,
        chosen_ss,
        eff_level,
        eff_quality,
        build.level,
    );
    if main_gem.stat_set_index.is_none()
        && !main_eff.extra_stat_sets.is_empty()
        && !main_eff.is_attack()
        && !stat_vals_have_damage(&stat_vals)
    {
        for alt_idx in 2..=(main_eff.extra_stat_sets.len() as u32 + 1) {
            let (alt_stats, alt_row) = skills.eval_stat_set_stats(
                build.game,
                main_eff,
                alt_idx,
                eff_level,
                eff_quality,
                build.level,
            );
            if stat_vals_have_damage(&alt_stats) {
                chosen_ss = alt_idx;
                stat_vals = alt_stats;
                lvl_row = alt_row;
                break;
            }
        }
    }
    if main_eff.id == "ShieldWallPlayer" && combat.shield_wall_destroyed != Some(false) {
        ctx.set_condition(parser.conds.shield_wall_destroyed_by_you, true);
    }
    let bypasses_cooldown = main_eff.has_skill_type("ConsumesCharges")
        || matches!(
            main_eff.id.as_str(),
            "FlickerStrike"
                | "FlickerStrikeAltX"
                | "ColdSnap"
                | "ColdSnapAltX"
                | "VigilantStrike"
                | "ConsecratedPath"
                | "Discharge"
        );
    let active_ss_map = if chosen_ss >= 2 {
        main_eff
            .extra_stat_sets
            .get((chosen_ss - 2) as usize)
            .map(|ss| &ss.local_stat_map)
    } else {
        None
    };
    let show_average_mapped = stat_vals.contains_key("base_skill_show_average_damage_instead_of_dps")
        && active_ss_map
            .and_then(|m| m.get("base_skill_show_average_damage_instead_of_dps").map(Vec::as_slice))
            .or_else(|| skills.stat_mappings(main_eff, "base_skill_show_average_damage_instead_of_dps"))
            .is_some_and(|ms| !ms.is_empty());
    let show_average = show_average_mapped
        && !bypasses_cooldown
        && !sup_adds_mine
        && !sup_adds_trap
        && (build.game == Game::Poe2 || !sup_adds_totem)
        && !is_triggered
        && !main_eff.has_skill_type("Mine")
        && !main_eff.has_skill_type("Trap")
        && (build.game == Game::Poe2 || !main_eff.has_skill_type("Totem"))
        && !main_eff.has_skill_type("CrossbowSkill")
        && !main_eff.has_base_flag("mine")
        && !main_eff.has_base_flag("trap")
        && main_eff.id != "CometPlayer";
    let default_stages = if main_eff.id == "PenanceBrandAltX" {
        20.0
    } else if !show_average {
        stat_vals
            .get("cyclone_max_number_of_stages")
            .or_else(|| stat_vals.get("frost_fury_max_stages"))
            .or_else(|| stat_vals.get("skill_maximum_stages"))
            .or_else(|| stat_vals.get("static_strike_maximum_gathering_lightning_stacks"))
            .copied()
            .unwrap_or(1.0)
    } else {
        1.0
    };
    let stages = main_gem
        .skill_stage_count
        .map(|v| v as f64)
        .or(combat.skill_stage_count)
        .unwrap_or(default_stages)
        .max(1.0);
    ctx.set_stat_value(parser.stats.mult_skill_stages, stages);
    ctx.set_stat_value(
        parser.stats.mult_skill_stages_after_first,
        (stages - 1.0).max(0.0),
    );
    if let Some(i) = combat.intensity_stacks {
        ctx.set_stat_value(parser.stats.mult_intensity, i);
    }
    if let Some(oi) = combat.overloaded_intensity {
        ctx.set_stat_value(parser.stats.mult_overloaded_intensity, oi);
    }
    if let Some(insp) = combat.inspiration_charges {
        ctx.set_stat_value(parser.stats.mult_inspiration, insp);
    }
    if let Some(tr) = combat.trauma_stacks {
        ctx.set_stat_value(parser.stats.mult_trauma, tr);
    } else if main_eff.id == "BoneshatterAltX" {
        let max_tr = stat_vals
            .get("lose_all_trauma_at_X_trauma")
            .copied()
            .unwrap_or(10.0);
        ctx.set_stat_value(parser.stats.mult_trauma, (max_tr - 1.0).max(1.0));
    }
    if let Some(bl) = combat.blade_stacks {
        ctx.set_stat_value(parser.stats.mult_blade, bl);
    }

    let part_idx = main_gem.skill_part.unwrap_or(1).max(1) as usize;
    let part_area = main_eff
        .parts_area
        .get(part_idx - 1)
        .copied()
        .flatten()
        .or(main_eff.first_part_area);
    let mut part_dps_mult = main_eff
        .parts_dps_mult
        .get(part_idx - 1)
        .copied()
        .unwrap_or(main_eff.first_part_dps_mult)
        * support_dps_mult
        * multi_throw_mult;
    if matches!(main_eff.id.as_str(), "Blight" | "BlightAltX") && part_idx == 2 {
        part_dps_mult *= 20.0;
    } else if matches!(main_eff.id.as_str(), "BladeBlast" | "BladeBlastAltX") && stages > 1.0 {
        part_dps_mult *= stages;
    } else if matches!(main_eff.id.as_str(), "StormBurst" | "StormBurstAltX") && part_idx == 2 {
        part_dps_mult *= 3.5;
    } else if main_eff.id == "ThrashingVinesPlayer" {
        part_dps_mult *= 2.0;
    }
    if stat_vals.contains_key("display_skill_poisons_without_hit")
        || main_eff.id == "PoisonBurstArrowPlayer"
    {
        mod_db.add(
            Modifier::new(parser.stats.poison_chance, ModType::Base, 100.0).with_source(405_000),
        );
    }
    let base_poison_duration = if stat_vals.contains_key("poison_duration_is_skill_duration")
        || main_eff.id == "PoisonBurstArrowPlayer"
    {
        (stat_vals
            .get("base_skill_effect_duration")
            .copied()
            .unwrap_or(4000.0)
            / 1000.0)
            .max(2.0)
    } else {
        2.0
    };
    let no_hit_damage = stat_vals.contains_key("display_statset_no_hit_damage")
        || main_eff.id == "PoisonBurstArrowPlayer";

    let is_shield_attack = main_eff.has_base_flag("shieldAttack");
    if is_shield_attack {
        ctx.set_condition(parser.conds.off_hand_attack, true);
    }

    let is_attack = main_eff.is_attack();
    let is_spell = main_eff.is_spell() && !is_attack;
    let mut flags = ModFlags::HIT;
    let mut kw = KeywordFlags::HIT;
    if is_attack {
        flags |= ModFlags::ATTACK;
        kw |= KeywordFlags::ATTACK;
        if !is_shield_attack {
            if let Some(w) = weapon {
                flags |= w.mod_flags;
            }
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
        && part_area != Some(false)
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
    if main_eff.has_skill_type("Totem") || main_eff.has_base_flag("totem") || sup_adds_totem {
        kw |= KeywordFlags::TOTEM;
        flags |= ModFlags::TOTEM;
    }
    if main_eff.has_skill_type("Trap") || main_eff.has_base_flag("trap") || sup_adds_trap {
        kw |= KeywordFlags::TRAP;
        flags |= ModFlags::TRAP;
    }
    if main_eff.has_skill_type("Mine") || main_eff.has_base_flag("mine") || sup_adds_mine {
        kw |= KeywordFlags::MINE;
        flags |= ModFlags::MINE;
    }

    let is_channeled = main_eff.has_skill_type("Channel");
    ctx.set_condition(parser.conds.is_channeled, is_channeled);
    let has_hourglass = support_gems
        .iter()
        .any(|(_, se)| se.id == "SupportHourglassPlayer");
    let mut cooldown = if bypasses_cooldown {
        0.0
    } else {
        lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0)
    };
    if has_hourglass {
        cooldown += 10.0;
    }
    if is_triggered || main_eff.has_skill_type("Triggered") {
        kw |= KeywordFlags::TRIGGERED;
    }
    let is_minion = main_eff.is_minion();
    if is_minion {
        kw |= KeywordFlags::MINION;
        flags |= ModFlags::MINION;
    }
    let eviscerate_strikes_per_charge = if main_eff.id == "EvisceratePlayer" {
        stat_vals
            .get("eviscerate_number_of_flickers_per_frenzy_charges_consumed")
            .copied()
            .unwrap_or(3.0)
    } else {
        0.0
    };

    let min_channel_time = if main_eff.has_base_flag("channelRelease") {
        stat_vals
            .get("base_minimum_channel_time_ms")
            .copied()
            .unwrap_or(0.0)
            / 1000.0
    } else {
        0.0
    };
    let is_barrageable = main_eff.has_skill_type("Barrageable");
    let is_brand = main_eff.has_base_flag("brand") || main_eff.has_skill_type("Brand");
    let brand_base_freq = if is_brand {
        stat_vals
            .get("base_brand_activation_frequency")
            .or_else(|| stat_vals.get("skill_repeat_frequency_ms"))
            .copied()
            .map(|v| if v > 10.0 { v / 1000.0 } else { v })
            .unwrap_or(if main_eff.id == "PenanceBrandAltX" { 0.75 } else { 0.50 })
    } else {
        0.0
    };
    if main_eff.id == "PoisonousConcoctionAltX" {
        let mut chains = stat_vals.get("base_number_of_chains").copied().unwrap_or(2.0);
        for &(_, se) in &support_gems {
            match se.id.as_str() {
                "SupportGreaterMultipleProjectiles" | "SupportAwakenedGreaterMultipleProjectiles" => chains += 4.0,
                "SupportGreaterVolley" => chains += 4.0,
                "SupportLesserMultipleProjectiles" | "SupportVolley" => chains += 2.0,
                _ => {}
            }
        }
        part_dps_mult *= 1.0 + chains;
    }

    let mut sk = SkillInput {
        skill_id: main_eff.id.clone(),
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
        base_speed: if flags.contains(ModFlags::MINE) {
            1.0 / 0.30
        } else if flags.contains(ModFlags::TRAP) {
            1.0 / 0.60
        } else {
            1.0 / main_eff.cast_time.max(0.05)
        },
        dps_multiplier: part_dps_mult,
        hits_with_both_weapons: stat_vals.contains_key("display_skill_hits_with_both_weapons_when_dual_wielding"),
        weapon_accuracy_flat: weapon.map_or(0.0, |w| w.accuracy_flat),
        is_channeled,
        show_average,
        cooldown,
        trigger_rate,
        is_triggered: is_triggered || main_eff.has_skill_type("Triggered"),
        is_minion,
        minion_count: 1.0,
        minion_damage_fixup: 0.0,
        eviscerate_strikes_per_charge,
        rf_life_mult: 0.0,
        rf_es_mult: 0.0,
        crossbow_reload_time,
        crossbow_bolt_count,
        min_channel_time,
        is_barrageable,
        is_brand,
        brand_base_freq,
        is_shield_skill: main_eff.has_skill_type("ShieldSkill")
            || main_eff.has_base_flag("shieldAttack"),
        is_grenade: main_eff.has_skill_type("Grenade"),
        is_storm_or_plant: main_eff.has_skill_type("Plant") || main_eff.has_skill_type("Storm"),
        base_poison_duration,
        no_hit_damage,
    };

    if is_minion {
        let minion_key = main_gem
            .skill_minion
            .as_deref()
            .filter(|k| skills.minions.contains_key(*k))
            .or_else(|| main_eff.minion_list.first().map(String::as_str));
        if let Some(mdef) = minion_key.and_then(|k| skills.minions.get(k)) {
            let mlvl = lvl_row
                .as_ref()
                .and_then(|l| l.actor_level.map(|a| a.round() as u32))
                .or_else(|| lvl_row.as_ref().map(|l| l.level_requirement).filter(|&r| r > 0))
                .unwrap_or(build.level)
                .clamp(1, 85);
            let base_dmg = rules.monster_damage(mlvl) * mdef.damage;
            sk.base_phys_min = (base_dmg * (1.0 - mdef.damage_spread)).round();
            sk.base_phys_max = (base_dmg * (1.0 + mdef.damage_spread)).round();
            sk.base_speed = 1.0 / mdef.attack_time.max(0.25);
            sk.base_crit_chance = mdef.crit_chance.max(5.0);
            sk.minion_damage_fixup = mdef.damage_fixup;
            sk.minion_count = if main_gem.count > 1 {
                main_gem.count as f64
            } else {
                match mdef.limit.as_deref() {
                    Some("ActiveRagingSpiritLimit") => 20.0,
                    Some("ActiveSkeletonLimit") => 8.0,
                    Some("ActiveZombieLimit") => 6.0,
                    Some("ActiveSpectreLimit") => 3.0,
                    _ => 1.0,
                }
            };
        }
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
                .or_else(|| stat_vals.get("off_hand_local_minimum_added_physical_damage"))
                .copied()
                .unwrap_or(0.0);
            let off_max = stat_vals
                .get("off_hand_weapon_maximum_physical_damage")
                .or_else(|| stat_vals.get("off_hand_local_maximum_added_physical_damage"))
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
            let use_offhand_speed = stat_vals.contains_key("dual_strike_off_hand_weapon_determines_attack_time");
            let add_atk_time = lvl_row.as_ref().and_then(|l| l.additional_attack_time).unwrap_or(0.0);
            if use_offhand_speed {
                let oh = offhand_weapon.unwrap_or(w);
                let mh_final = 1.0
                    + stat_vals
                        .get("active_skill_main_hand_weapon_damage_+%_final")
                        .copied()
                        .unwrap_or(0.0)
                        / 100.0;
                sk.base_phys_min = (w.phys_min * mh_final + oh.phys_min) * base_mult;
                sk.base_phys_max = (w.phys_max * mh_final + oh.phys_max) * base_mult;
                sk.base_fire_min = (w.fire_min * mh_final + oh.fire_min) * base_mult;
                sk.base_fire_max = (w.fire_max * mh_final + oh.fire_max) * base_mult;
                sk.base_cold_min = (w.cold_min * mh_final + oh.cold_min) * base_mult;
                sk.base_cold_max = (w.cold_max * mh_final + oh.cold_max) * base_mult;
                sk.base_lightning_min = (w.lightning_min * mh_final + oh.lightning_min) * base_mult;
                sk.base_lightning_max = (w.lightning_max * mh_final + oh.lightning_max) * base_mult;
                sk.base_chaos_min = (w.chaos_min * mh_final + oh.chaos_min) * base_mult;
                sk.base_chaos_max = (w.chaos_max * mh_final + oh.chaos_max) * base_mult;
                sk.damage_effectiveness = base_mult;
                sk.base_crit_chance = (w.crit_chance + oh.crit_chance) * 0.5;
                sk.base_speed = (oh.attack_rate * as_mult).max(0.05);
                sk.hits_with_both_weapons = false;
            } else {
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
                sk.base_speed = if add_atk_time > 0.0 {
                    let base_time = 1.0 / w.attack_rate.max(0.05) + add_atk_time / as_mult.max(0.1);
                    (1.0 / base_time.max(0.05)).max(0.05)
                } else {
                    (w.attack_rate * as_mult).max(0.05)
                };
            }
        }
    } else if is_spell {
        let store_sp = mod_db.overlay(&[]);
        let sb_pct = store_sp
            .override_val(parser.stats.spellblade_pct, ctx, &mut NoopBreakdown)
            .unwrap_or(0.0);
        if sb_pct > 0.0 {
            let scale = (sb_pct / 100.0) * sk.damage_effectiveness;
            for w in [weapon, offhand_weapon]
                .into_iter()
                .flatten()
                .filter(|w| w.mod_flags.contains(ModFlags::ONE_HAND))
            {
                sk.base_phys_min += w.phys_min * scale;
                sk.base_phys_max += w.phys_max * scale;
                sk.base_fire_min += w.fire_min * scale;
                sk.base_fire_max += w.fire_max * scale;
                sk.base_cold_min += w.cold_min * scale;
                sk.base_cold_max += w.cold_max * scale;
                sk.base_lightning_min += w.lightning_min * scale;
                sk.base_lightning_max += w.lightning_max * scale;
                sk.base_chaos_min += w.chaos_min * scale;
                sk.base_chaos_max += w.chaos_max * scale;
            }
        }
        if store_sp.flag(parser.stats.battlemage, ctx) {
            if let Some(w) = weapon {
                let scale = sk.damage_effectiveness;
                sk.base_phys_min += w.phys_min * scale;
                sk.base_phys_max += w.phys_max * scale;
                sk.base_fire_min += w.fire_min * scale;
                sk.base_fire_max += w.fire_max * scale;
                sk.base_cold_min += w.cold_min * scale;
                sk.base_cold_max += w.cold_max * scale;
                sk.base_lightning_min += w.lightning_min * scale;
                sk.base_lightning_max += w.lightning_max * scale;
                sk.base_chaos_min += w.chaos_min * scale;
                sk.base_chaos_max += w.chaos_max * scale;
            }
        }
    }

    let extra_ss_map = if chosen_ss >= 2 {
        main_eff
            .extra_stat_sets
            .get((chosen_ss - 2) as usize)
            .map(|ss| &ss.local_stat_map)
    } else {
        None
    };
    let mut chaos_dot_if_decay = 0.0f64;
    for (stat_name, &val) in &stat_vals {
        let Some(mappings) = extra_ss_map
            .and_then(|m| m.get(stat_name).map(Vec::as_slice))
            .or_else(|| skills.stat_mappings(main_eff, stat_name))
        else {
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
                        "ChaosDotIfDecay" => chaos_dot_if_decay += v,
                        "CritChance" => sk.base_crit_chance = v,
                        "damageEffectiveness" => sk.damage_effectiveness = v,
                        "RFLifeMultiplier" => sk.rf_life_mult = v,
                        "RFESMultiplier" => sk.rf_es_mult = v,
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

    if matches!(main_eff.id.as_str(), "PoisonousConcoction" | "PoisonousConcoctionAltX") {
        if let Some(&add_crit_bp) = stat_vals.get("additional_base_critical_strike_chance") {
            sk.base_crit_chance = (add_crit_bp / 100.0).max(sk.base_crit_chance);
        }
        if life_flask_recovery > 0.0 {
            let pct = stat_vals
                .get("flask_throw_added_chaos_damage_%_of_flask_life_to_recover")
                .copied()
                .unwrap_or(14.0);
            let added = life_flask_recovery * (pct / 100.0);
            sk.base_chaos_min += added;
            sk.base_chaos_max += added;
        }
    }
    if main_eff.id == "EssenceDrainPlayer" && chosen_ss == 2 {
        sk.base_chaos_min = 0.0;
        sk.base_chaos_max = 0.0;
    }

    if chaos_dot_if_decay > 0.0 && ctx.condition(parser.conds.enemy_decayed) {
        sk.base_chaos_dot = chaos_dot_if_decay;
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

fn stat_vals_have_damage(stats: &rustc_hash::FxHashMap<String, f64>) -> bool {
    stats.keys().any(|k| {
        k.contains("minimum_base_")
            || k.contains("damage_to_deal_per_minute")
            || k.contains("damage_to_deal_per_second")
    })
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
        let raw_name = name_str.trim();
        let clean_name = raw_name.strip_suffix(" support").unwrap_or(raw_name).trim();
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

fn named_skill_level_bonus(build: &Build, main_eff: &GrantedEffectDef) -> u32 {
    let target = main_eff.name.to_ascii_lowercase();
    if target.is_empty() {
        return 0;
    }
    let needle = format!(" to level of all {target} skills");
    let mut bonus = 0u32;
    let mut check_item = |item: &redux_core::Item| {
        for line in item.all_mod_lines() {
            let lower = line.text.trim().to_ascii_lowercase();
            if let Some(prefix) = lower.strip_suffix(&needle) {
                if let Ok(v) = prefix.trim().trim_start_matches('+').parse::<u32>() {
                    bonus = bonus.saturating_add(v);
                }
            }
        }
    };
    for (_, item) in build.equipped_items() {
        check_item(item);
    }
    if let Some(spec) = build.active_spec_ref() {
        for &item_id in spec.jewel_sockets.values() {
            if let Some(item) = build.items.get(&item_id) {
                check_item(item);
            }
        }
    }
    bonus
}

fn global_gem_quality_bonus(build: &Build) -> u32 {
    let mut bonus = 0u32;
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let lower = line.text.trim().to_ascii_lowercase();
            let (norm, nums) = normalize_numbers(&lower);
            if matches!(
                norm.as_str(),
                "#% to quality of all skill gems" | "#% to quality of all gems"
            ) {
                if let Some(&v) = nums.first() {
                    if v > 0.0 {
                        bonus = bonus.saturating_add(v.round() as u32);
                    }
                }
            }
        }
    }
    bonus
}

fn apply_socketed_item_local_skill_mods(
    build: &Build,
    slot: Option<&str>,
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return;
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return;
    };
    let s = parser.stats;
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        let (norm, nums) = normalize_numbers(&lower);
        let Some(&v) = nums.first() else {
            continue;
        };
        if !lower.starts_with("socketed gems ") {
            match norm.as_str() {
                "# to level of socketed gems" => {
                    mod_db.add(Modifier::new(s.gem_level_all, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed spell gems" => {
                    mod_db.add(Modifier::new(s.gem_level_spell, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed fire gems" => {
                    mod_db.add(Modifier::new(s.gem_level_fire, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed cold gems" => {
                    mod_db.add(Modifier::new(s.gem_level_cold, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed lightning gems" => {
                    mod_db.add(Modifier::new(s.gem_level_lightning, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed chaos gems" => {
                    mod_db.add(Modifier::new(s.gem_level_chaos, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed physical gems" => {
                    mod_db.add(Modifier::new(s.gem_level_phys, ModType::Base, v).with_source(425_000));
                }
                "# to level of socketed minion gems" => {
                    mod_db.add(Modifier::new(s.gem_level_minion, ModType::Base, v).with_source(425_000));
                }
                _ => {}
            }
            continue;
        }
        match norm.as_str() {
            "socketed gems deal #% more elemental damage" => {
                mod_db.add(Modifier::new(s.elemental_damage, ModType::More, v).with_source(425_000));
            }
            "socketed gems deal #% more damage over time" => {
                mod_db.add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::DOT, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more spell damage" => {
                mod_db.add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::SPELL, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more attack damage" => {
                mod_db.add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::ATTACK, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more physical damage" => {
                mod_db.add(Modifier::new(s.phys_damage, ModType::More, v).with_source(425_000));
            }
            "socketed gems have #% more attack and cast speed"
            | "socketed gems deal #% more attack and cast speed" => {
                mod_db.add(Modifier::new(s.speed, ModType::More, v).with_source(425_000));
            }
            "socketed gems have #% to critical strike chance" => {
                mod_db.add(Modifier::new(s.crit_chance, ModType::Base, v).with_source(425_000));
            }
            "socketed gems have #% to critical strike multiplier" => {
                mod_db.add(Modifier::new(s.crit_multiplier, ModType::Base, v).with_source(425_000));
            }
            _ => {}
        }
    }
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
