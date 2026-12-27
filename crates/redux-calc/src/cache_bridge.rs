use redux_core::Game;
use redux_data::{CachedTag, ModCacheIndex};
use redux_mods::{
    normalize_numbers, KeywordFlags, ModFlags, ModParser, ModTag, ModTemplate, ModType, Modifier,
    ValueRef,
};
use smallvec::SmallVec;

fn remap_pob_mod_flags(game: Game, raw: u64) -> ModFlags {
    if game == Game::Poe1 {
        let mut out = ModFlags::from_bits_truncate(raw & 0x03FF_FFFF);
        if raw & 0x0400_0000 != 0 {
            out |= ModFlags::WEAPON_MELEE;
        }
        if raw & 0x0800_0000 != 0 {
            out |= ModFlags::WEAPON_RANGED;
        }
        if raw & 0x1000_0000 != 0 {
            out |= ModFlags::ONE_HAND;
        }
        if raw & 0x2000_0000 != 0 {
            out |= ModFlags::TWO_HAND;
        }
        out
    } else {
        ModFlags::from_bits_truncate(raw)
    }
}

pub fn ingest_mod_cache(parser: &mut ModParser, game: Game, cache: &ModCacheIndex) -> usize {
    let mut added = 0usize;
    for entry in &cache.entries {
        let lower = entry.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower);
        let mut exact_mods: SmallVec<[Modifier; 3]> = SmallVec::new();
        let mut tmpls: SmallVec<[ModTemplate; 3]> = SmallVec::new();
        let mut can_generalize = true;

        for cm in &entry.mods {
            let mut slot_name: Option<&str> = None;
            let mut tags: SmallVec<[ModTag; 2]> = SmallVec::new();
            let mut extra_flags = ModFlags::empty();
            let mut extra_kw = KeywordFlags::empty();
            let mut skip_mod = false;

            for tag in &cm.tags {
                match tag {
                    CachedTag::SlotName { slot } => {
                        slot_name = Some(slot.as_str());
                    }
                    CachedTag::Condition { var, neg } => {
                        if let Some(cid) = parser.conds.by_pob_var(var) {
                            tags.push(ModTag::Condition { id: cid, neg: *neg });
                        } else if !neg {
                            tags.push(ModTag::Condition {
                                id: parser.conds.unknown_false,
                                neg: false,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::PerStat { stat, div } => {
                        if (*div - 1.0).abs() > 1e-6 {
                            can_generalize = false;
                        }
                        let resolved = parser.resolve_pob_stat(stat, None);
                        if let Some(&sid) = resolved.first() {
                            tags.push(ModTag::Multiplier {
                                stat: sid,
                                div: *div,
                                limit: None,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::Multiplier { var, div, limit } => {
                        if (*div - 1.0).abs() > 1e-6 || limit.is_some() {
                            can_generalize = false;
                        }
                        if let Some(stat) = resolve_multiplier_stat(parser, var) {
                            tags.push(ModTag::Multiplier {
                                stat,
                                div: *div,
                                limit: *limit,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::MultiplierThreshold {
                        var,
                        threshold,
                        upper,
                    } => {
                        can_generalize = false;
                        if let Some(stat) = resolve_multiplier_stat(parser, var) {
                            tags.push(ModTag::StatThreshold {
                                stat,
                                threshold: *threshold,
                                upper: *upper,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::StatThreshold {
                        stat,
                        threshold,
                        upper,
                    } => {
                        can_generalize = false;
                        if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                            tags.push(ModTag::StatThreshold {
                                stat: sid,
                                threshold: *threshold,
                                upper: *upper,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::SkillType { skill_type, neg } => {
                        let is_channel_st = matches!(
                            (game, *skill_type),
                            (Game::Poe2, 48) | (Game::Poe1, 47)
                        );
                        if is_channel_st {
                            tags.push(ModTag::Condition {
                                id: parser.conds.is_channeled,
                                neg: *neg,
                            });
                        } else if *neg {
                            skip_mod = true;
                            break;
                        } else if let Some((sf, skw)) = map_skill_type(game, *skill_type) {
                            extra_flags |= sf;
                            extra_kw |= skw;
                        } else if !matches!(
                            cm.name.as_str(),
                            "AuraEffect"
                                | "AuraEffectOnSelf"
                                | "CurseEffect"
                                | "RepeatCount"
                                | "SpellEchoChance"
                                | "RepeatChance"
                                | "GuaranteedRepeats"
                                | "ExertIncrease"
                                | "ExertAttackIncrease"
                                | "OverexertionExertAverageIncrease"
                                | "EchoesExertAverageIncrease"
                                | "TinctureEffect"
                                | "CullPercent"
                                | "ImpaleEffect"
                                | "AilmentMagnitude"
                                | "AilmentDuration"
                                | "EnemyAilmentDuration"
                                | "EnemyPoisonDuration"
                                | "EnemyBleedDuration"
                                | "EnemyIgniteDuration"
                                | "PoisonStacks"
                                | "PoisonStacksMax"
                                | "WitherEffect"
                                | "PoisonChance"
                                | "IgniteChance"
                                | "BleedChance"
                        ) {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::Unsupported => {
                        skip_mod = true;
                        break;
                    }
                }
            }

            if skip_mod {
                continue;
            }

            let stats = parser.resolve_pob_stat(&cm.name, slot_name);
            if stats.is_empty() {
                continue;
            }
            let (ty, val_scaled) = match cm.ty.as_str() {
                "BASE" => (ModType::Base, cm.value),
                "CHANCE" => (ModType::Base, cm.value * 100.0),
                "INC" => (ModType::Inc, cm.value),
                "MORE" => (ModType::More, cm.value),
                "FLAG" => (ModType::Flag, cm.value),
                "OVERRIDE" | "MAX" => (ModType::Override, cm.value),
                _ => continue,
            };
            let flags = remap_pob_mod_flags(game, cm.flags) | extra_flags;
            let kw = KeywordFlags::from_bits_truncate(cm.keyword_flags) | extra_kw;

            let vref = if ty == ModType::Flag {
                ValueRef::Const(val_scaled)
            } else if let Some(idx) = nums.iter().position(|&n| (n - val_scaled).abs() < 1e-6) {
                ValueRef::Arg(idx)
            } else if let Some(idx) = nums.iter().position(|&n| (n + val_scaled).abs() < 1e-6) {
                ValueRef::NegArg(idx)
            } else if nums.is_empty() {
                ValueRef::Const(val_scaled)
            } else {
                can_generalize = false;
                ValueRef::Const(val_scaled)
            };

            for stat in stats {
                let mut m = Modifier::new(stat, ty, val_scaled).with_flags(flags, kw);
                for &t in &tags {
                    m = m.with_tag(t);
                }
                exact_mods.push(m);

                tmpls.push(ModTemplate {
                    stat,
                    ty,
                    value: vref,
                    flags,
                    keyword_flags: kw,
                    tags: tags.clone(),
                });
            }
        }

        if !exact_mods.is_empty() {
            parser.register_exact(&lower, exact_mods);
            if can_generalize && !tmpls.is_empty() {
                parser.register_template_if_absent(&norm, tmpls);
            }
            added += 1;
        }
    }
    added
}

pub(crate) fn resolve_multiplier_stat(parser: &ModParser, var: &str) -> Option<redux_mods::StatId> {
    let s = parser.stats;
    match var {
        "PowerCharge" => Some(s.mult_power_charge),
        "FrenzyCharge" => Some(s.mult_frenzy_charge),
        "EnduranceCharge" => Some(s.mult_endurance_charge),
        "Rage" => Some(s.mult_rage),
        "RageEffect" => Some(s.mult_rage_effect),
        "Level" | "CharacterLevel" => Some(s.mult_level),
        "Fortification" => Some(s.mult_fortification),
        "WitheredStack" => Some(s.mult_withered),
        "Tailwind" => Some(s.mult_tailwind),
        "ShockedEnemyKilledRecently" => Some(s.mult_shocked_killed_recently),
        "ResonanceCount" => Some(s.mult_resonance),
        "GaleForce" => Some(s.mult_gale_force),
        "AilmentsOnEnemy" | "EnemyAilments" => Some(s.mult_ailments_on_enemy),
        "ElementalAilmentsOnEnemy" | "FreezeShockIgniteOnEnemy" => {
            Some(s.mult_ele_ailments_on_enemy)
        }
        "ExcessHitChance" => Some(s.mult_excess_hit_chance),
        "Trauma" | "TraumaStack" | "TraumaStacks" => Some(s.mult_trauma),
        "Blade" | "BladeVortexBlade" => Some(s.mult_blade),
        "Intensity" => Some(s.mult_intensity),
        "OverloadedIntensity" => Some(s.mult_overloaded_intensity),
        "InspirationCharge" => Some(s.mult_inspiration),
        "SigilOfPowerStage" => Some(s.mult_sigil_of_power_stage),
        "ElementalHitAilmentOnEnemy" => Some(s.mult_ele_hit_ailments),
        "Cruelty" => Some(s.mult_cruelty),
        "WarcriesRecently" => Some(s.mult_warcries_recently),
        other if other.ends_with("StageAfterFirst") => Some(s.mult_skill_stages_after_first),
        other if other.ends_with("Stage") => Some(s.mult_skill_stages),
        other => s
            .affinity_stat(other)
            .or_else(|| parser.resolve_pob_stat(other, None).first().copied()),
    }
}

fn map_skill_type(game: Game, skill_type: u32) -> Option<(ModFlags, KeywordFlags)> {
    match (game, skill_type) {
        (_, 1) => Some((ModFlags::ATTACK, KeywordFlags::empty())),
        (_, 2) => Some((ModFlags::SPELL, KeywordFlags::empty())),
        (_, 3) => Some((ModFlags::PROJECTILE, KeywordFlags::empty())),
        (_, 8) => Some((ModFlags::AREA, KeywordFlags::empty())),
        (_, 20) => Some((ModFlags::MELEE, KeywordFlags::empty())),
        (_, 22) => Some((ModFlags::SPELL, KeywordFlags::empty())),
        (Game::Poe1, 24) => Some((ModFlags::ATTACK | ModFlags::MELEE, KeywordFlags::empty())),
        (Game::Poe2, 56) => Some((ModFlags::SPELL, KeywordFlags::empty())),
        (Game::Poe2, 27) | (Game::Poe1, 28) => Some((ModFlags::empty(), KeywordFlags::PHYSICAL)),
        (Game::Poe2, 28) | (Game::Poe1, 29) => Some((ModFlags::empty(), KeywordFlags::FIRE)),
        (Game::Poe2, 29) | (Game::Poe1, 30) => Some((ModFlags::empty(), KeywordFlags::COLD)),
        (Game::Poe2, 30) | (Game::Poe1, 31) => Some((ModFlags::empty(), KeywordFlags::LIGHTNING)),
        (Game::Poe2, 31) | (Game::Poe1, 32) => Some((ModFlags::empty(), KeywordFlags::CHAOS)),
        (Game::Poe1, 39) => Some((ModFlags::empty(), KeywordFlags::AURA)),
        _ => None,
    }
}
