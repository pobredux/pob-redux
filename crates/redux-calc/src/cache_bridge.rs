use redux_core::Game;
use redux_data::{
    CachedTag, ConfigEffect, ConfigOptionIndex, ConfigValueExpr, ModCacheIndex, SkillDatabase, SkillModTag,
};
use redux_mods::{
    normalize_numbers, CondId, ConfigTarget, ItemTestKind, KeywordFlags, ModFlags, ModParser, ModTag, ModTemplate,
    ModType, Modifier, StatInterner, ValueRef,
};
use rustc_hash::{FxHashMap, FxHashSet};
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

const RENAMED_PHRASES: [(&str, &str); 4] = [
    ("in the past 8 seconds", "recently"),
    ("enemies within 6 metres", "nearby enemies"),
    ("allies within 6 metres", "nearby allies"),
    ("corpse within 6 metres", "nearby corpse"),
];

fn register_named_multipliers(
    parser: &mut ModParser,
    interner: &mut StatInterner,
    cache: &ModCacheIndex,
) {
    for tag in cache
        .entries
        .iter()
        .flat_map(|e| &e.mods)
        .flat_map(|m| &m.tags)
    {
        if let CachedTag::Multiplier { var, .. } | CachedTag::MultiplierThreshold { var, .. } = tag {
            if resolve_multiplier_stat(parser, var).is_none() {
                parser.ensure_multiplier(var, interner);
            }
        }
        if let CachedTag::LimitVar(var) = tag {
            parser.ensure_multiplier_cap(var, interner);
        }
        if let CachedTag::PerStat { stat, .. } = tag {
            if redux_mods::parser::is_minion_limit(stat) {
                parser.ensure_multiplier(stat, interner);
            }
        }
    }
    for slot in ["Helmet", "Gloves", "Boots"] {
        parser.ensure_multiplier(&format!("StrRequirementsOn{slot}"), interner);
    }
    for var in ["SummonedMinion", "SummonedUndeadMinion", "NonVaalSummonedMinion", "PermanentMinion", "SecondsSinceInevitableCrit", "MergedFragments", "LifeFlaskRecovery", "KhatalsRejuvenation", "DarknessExpended"] {
        parser.ensure_multiplier(var, interner);
    }
    for m in cache.entries.iter().flat_map(|e| &e.mods).filter(|m| redux_mods::parser::is_minion_limit(&m.name)) {
        parser.ensure_multiplier(&m.name, interner);
    }
    for kind in ["Life", "Mana"] {
        for slot in 1..=2 {
            parser.ensure_multiplier(&format!("{kind}Flask{slot}MaxCharges"), interner);
        }
        parser.ensure_multiplier(&format!("{kind}FlaskChargeConsumed"), interner);
    }
    for limit in ["ActiveMinionLimit", "ActivePhantasmLimit", "ActiveSentinelOfPurityLimit"] {
        parser.ensure_multiplier(limit, interner);
    }
    for m in cache.entries.iter().flat_map(|e| &e.mods).filter(|m| m.ty == "FLAG") {
        parser.ensure_condition_flag(&m.name, interner);
        if m.name.starts_with(redux_data::mod_cache::KEYSTONE) {
            parser.ensure_keystone_flag(&m.name, interner);
        }
    }
}

pub fn register_multiplier_caps(parser: &mut ModParser, interner: &mut StatInterner, skills: &SkillDatabase) {
    for tag in skills.mod_tags() {
        if let SkillModTag::LimitVar { var, .. } = tag {
            parser.ensure_multiplier_cap(var, interner);
        }
    }
}

pub fn register_skill_vars(parser: &mut ModParser, interner: &mut StatInterner, skills: &SkillDatabase) {
    parser.ensure_cond("MainHandAttack");
    parser.ensure_cond("AtMaximumStages");
    parser.ensure_cond("EnemyUnique");
    for ailment in ["Ignite", "Freeze", "Shock"] {
        parser.ensure_cond(&format!("{ailment}Consumed"));
    }
    parser.ensure_condition_flag("Condition:SandDisk", interner);
    parser.ensure_condition_flag("Condition:FinalStrike", interner);
    parser.ensure_condition_flag("Condition:Blinded", interner);
    parser.ensure_condition_flag("Condition:Chilled", interner);
    for class in crate::env::POE1_CLASSES {
        parser.ensure_cond(&format!("ConnectedTo{class}Start"));
    }
    for colour in ["Ruby", "Emerald", "Sapphire"] {
        parser.ensure_cond(&format!("{colour}SocketedInTree"));
    }
    parser.ensure_condition_flag("Condition:CannotBeBlinded", interner);
    parser.ensure_cond("OnlyMinion");
    for element in ["Fire", "Cold", "Lightning"] {
        parser.ensure_cond(&format!("WaveOfConviction{element}ExposureActive"));
    }
    parser.ensure_condition_flag("Condition:CommandableSkill", interner);
    parser.ensure_condition_flag("Condition:BallistaSkill", interner);
    parser.ensure_condition_flag("Condition:InvocationSkill", interner);
    parser.ensure_condition_flag("Condition:Shapeshifted", interner);
    parser.ensure_condition_flag("Condition:CanGainFanaticism", interner);
    parser.ensure_condition_flag("Condition:MalignantMadness", interner);
    parser.ensure_cond("AffectedByApproachingFlames");
    for buff in ["Haste", "HeraldofAgony", "HeraldofPurity", "HeraldofPlague", "HeraldofBlood"] {
        parser.ensure_cond(&format!("AffectedBy{buff}"));
    }
    parser.ensure_cond("ManaBurnPossible");
    parser.ensure_cond("Cursed");
    parser.ensure_cond("AffectedByVulnerability");
    parser.ensure_multiplier("CurseOnSelf", interner);
    let overload = parser.ensure_cond("HaveElementalOverload");
    parser.register_template_if_absent(
        "you have resolute technique while you do not have elemental overload",
        smallvec::smallvec![ModTemplate {
            stat: parser.stats.resolute_technique,
            ty: ModType::Flag,
            value: ValueRef::Const(1.0),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            tags: smallvec::smallvec![ModTag::Condition { id: overload, neg: true }],
        }],
    );
    parser.ensure_condition_flag("Condition:Adrenaline", interner);
    for cond in ["LeechingEnergyShield", "LeechingLife", "LeechingMana"] {
        parser.ensure_cond(cond);
    }
    parser.ensure_cond("EnemySlowed");
    parser.ensure_cond("HaveMaximumRage");
    parser.ensure_cond("EnemyPinnacleBoss");
    for form in ["BearSkill", "WolfSkill", "WyvernSkill"] {
        parser.ensure_cond(form);
    }
    parser.ensure_cond("Empowered");
    parser.ensure_cond("GemCorrupted");
    parser.ensure_condition_flag("Condition:CanGainDarkWhispers", interner);
    for var in ["AllocatedConnectedNotable", "AllocatedNotable", "CrabBarrier", "SunscaldStack"] {
        parser.ensure_multiplier(var, interner);
    }
    for element in ["Fire", "Cold", "Lightning", "Chaos"] {
        parser.ensure_multiplier(&format!("{element}ResistModItem"), interner);
    }
    for limit in skills.minions.values().filter_map(|m| m.limit.as_deref()) {
        parser.ensure_multiplier(limit, interner);
    }
    for attribute in ["Strength", "Dexterity", "Intelligence"] {
        parser.ensure_multiplier(&format!("{attribute}MoteSkillCount"), interner);
    }
    for (name, id) in &skills.skill_type_ids {
        let cond = parser.ensure_cond(&skill_type_cond(*id));
        parser.skill_type_conds.insert(name.clone(), cond);
    }
    let gem_names = skills.gems_by_id.values().map(|gem| gem.name.to_ascii_lowercase());
    for name in gem_names.chain(["companion".to_string()]) {
        parser.ensure_cond(&skill_name_cond(&name));
        for (pattern, key) in [
            (format!("# to level of all {name} skills"), "level"),
            (format!("# to level of all {name} gems"), "level"),
            (format!("# to level of {name} skills"), "level"),
            (format!("#% to quality of all {name} skills"), "quality"),
            (format!("#% to quality of all {name} gems"), "quality"),
        ] {
            let Some(stat) = parser.ensure_gem_property(&format!("GemProperty:{key}:{name}"), interner) else {
                continue;
            };
            parser.register_template_if_absent(
                &pattern,
                smallvec::smallvec![ModTemplate {
                    stat,
                    ty: ModType::Base,
                    value: ValueRef::Arg(0),
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::new(),
                }],
            );
        }
    }
    for tag in skills.mod_tags() {
        match tag {
            SkillModTag::Condition { var, .. } => {
                parser.ensure_cond(var);
            }
            SkillModTag::Multiplier { var, .. }
            | SkillModTag::InverseMultiplier { var }
            | SkillModTag::MultiplierThreshold { var, .. }
                if resolve_multiplier_stat(parser, var).is_none() =>
            {
                parser.ensure_multiplier(var, interner);
            }
            _ => {}
        }
    }
}

fn config_target(parser: &mut ModParser, effect: &ConfigEffect) -> Option<ConfigTarget> {
    Some(match effect {
        ConfigEffect::Condition { var, range } => ConfigTarget::Condition(parser.ensure_cond(var), *range),
        ConfigEffect::Multiplier { var, value } => {
            let stat = parser.named_multiplier(var)?;
            match *value {
                ConfigValueExpr::Fixed(v) => ConfigTarget::Fixed(stat, v),
                ConfigValueExpr::Offset { min, max, sign, offset } => ConfigTarget::Offset { stat, min, max, sign, offset },
                ConfigValueExpr::Input { max } => ConfigTarget::Input(stat, max.unwrap_or(f64::INFINITY)),
            }
        }
    })
}

pub fn ingest_config_options(parser: &mut ModParser, options: &ConfigOptionIndex) {
    for (option, effects) in &options.effects {
        let targets = effects.iter().filter_map(|effect| config_target(parser, effect)).collect();
        parser.config_targets.insert(option.clone(), targets);
    }
    for (option, choices) in &options.choices {
        let targets = choices.iter().filter_map(|(value, effect)| Some((value.clone(), config_target(parser, effect)?))).collect();
        parser.config_choices.insert(option.clone(), targets);
    }
    parser.config_default_on = options.default_on.clone();
    parser.config_default_values = options.default_values.clone();
    parser.config_default_choices = options.default_choices.clone();
}

fn first_true_tags(ids: &[CondId], neg: bool) -> Vec<SmallVec<[ModTag; 2]>> {
    if neg {
        return vec![ids
            .iter()
            .map(|&id| ModTag::Condition { id, neg: true })
            .collect()];
    }
    (0..ids.len())
        .map(|i| {
            ids[..i]
                .iter()
                .map(|&id| ModTag::Condition { id, neg: true })
                .chain(std::iter::once(ModTag::Condition { id: ids[i], neg: false }))
                .collect()
        })
        .collect()
}

/// Keeps the modifiers of these PoB names for display. What calculations read of a line stays the same.
pub fn keep_for_display(parser: &mut ModParser, interner: &mut StatInterner, game: Game, cache: &ModCacheIndex, names: impl IntoIterator<Item = &'static str>) {
    let added = parser.keep_stats(interner, names);
    let of_line = |entry: &redux_data::CachedModEntry| {
        let mods: Vec<_> = entry.mods.iter().filter(|own| added.contains(own.name.as_str())).cloned().collect();
        (!mods.is_empty()).then(|| redux_data::CachedModEntry { text: entry.text.clone(), mods })
    };
    let noted = ModCacheIndex { entries: cache.entries.iter().filter_map(of_line).collect(), inert_lines: Vec::new() };
    parser.take_notes(&added, |parser| {
        ingest_mod_cache(parser, interner, game, &noted);
    });
}

pub fn ingest_mod_cache(
    parser: &mut ModParser,
    interner: &mut StatInterner,
    game: Game,
    cache: &ModCacheIndex,
) -> usize {
    register_named_multipliers(parser, interner, cache);
    let mut added = 0usize;
    let mut taught = FxHashSet::default();
    let fixed_values = lines_with_fixed_value(cache);
    for entry in &cache.entries {
        let lower = entry.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower);
        let value_is_fixed = fixed_values.contains(&norm);
        let mut exact_mods: SmallVec<[Modifier; 3]> = SmallVec::new();
        let mut tmpls: SmallVec<[ModTemplate; 3]> = SmallVec::new();
        let mut can_generalize = true;
        let mut percent_of: Option<f64> = None;
        let mut converted = 0;
        let mut has_fixed_tag = false;
        let mut bound_numbers: SmallVec<[usize; 3]> = SmallVec::new();

        for cm in &entry.mods {
            let mut slot_names: &[String] = &[];
            let mut tags: SmallVec<[ModTag; 2]> = SmallVec::new();
            let mut extra_flags = ModFlags::empty();
            let mut extra_kw = KeywordFlags::empty();
            let mut skip_mod = false;
            let mut alternatives: Vec<SmallVec<[ModTag; 2]>> = vec![SmallVec::new()];
            let mut alternatives_at = 0;

            for tag in &cm.tags {
                match tag {
                    CachedTag::SlotName { slots } => {
                        slot_names = slots;
                    }
                    CachedTag::Condition { var, neg } => {
                        let id = parser.ensure_cond(var);
                        tags.push(ModTag::Condition { id, neg: *neg });
                    }
                    CachedTag::AnyCondition { vars, neg } => {
                        let mut ids: Vec<CondId> = Vec::new();
                        for var in vars {
                            let id = parser.ensure_cond(var);
                            if !ids.contains(&id) {
                                ids.push(id);
                            }
                        }
                        if ids.is_empty() || alternatives.len() > 1 {
                            skip_mod = true;
                            break;
                        }
                        alternatives = first_true_tags(&ids, *neg);
                        alternatives_at = tags.len();
                    }
                    CachedTag::Item(test) => {
                        let kind = match (&test.search, &test.rarity, &test.name) {
                            (Some(s), None, None) => ItemTestKind::Text(s.clone()),
                            (None, Some(r), None) => ItemTestKind::Rarity(r.clone()),
                            (None, None, Some(n)) => ItemTestKind::Name(n.clone()),
                            _ => {
                                skip_mod = true;
                                break;
                            }
                        };
                        tags.push(ModTag::Condition {
                            id: parser.ensure_item_test(&test.slot, test.both_slots, test.neg, kind),
                            neg: false,
                        });
                    }
                    &CachedTag::SharedLimit { limit, key } => {
                        can_generalize = false;
                        tags.push(ModTag::SharedLimit { limit, key });
                    }
                    CachedTag::LimitVar(var) => {
                        can_generalize = false;
                        tags.extend(parser.named_multiplier(var).map(ModTag::CountLimit));
                    }
                    CachedTag::TotalLimit(limit) => {
                        can_generalize = false;
                        tags.push(ModTag::TotalLimit(*limit));
                    }
                    CachedTag::PerStat { stat, div, limit } => {
                        if (*div - 1.0).abs() > 1e-6 || limit.is_some() {
                            can_generalize = false;
                        }
                        let resolved = parser.resolve_pob_stat(stat, None);
                        if let Some(&sid) = resolved.first() {
                            tags.push(ModTag::Multiplier {
                                stat: sid,
                                div: *div,
                                limit: *limit,
                            });
                        } else {
                            skip_mod = true;
                            break;
                        }
                    }
                    CachedTag::PercentStat { stat, percent } => {
                        let found = parser.resolve_pob_stat(stat, None).first().copied().or_else(|| parser.named_multiplier(stat));
                        match found {
                            Some(stat) if matches!(cm.ty.as_str(), "BASE" | "OVERRIDE") && !parser.has_template(&norm) => {
                                percent_of = Some(*percent);
                                tags.push(ModTag::PercentStat { stat, percent: *percent });
                            }
                            _ => {
                                skip_mod = true;
                                break;
                            }
                        }
                    }
                    CachedTag::Multiplier { var, div, limit } => {
                        if (*div - 1.0).abs() > 1e-6 || limit.is_some() {
                            has_fixed_tag = true;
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
                        has_fixed_tag = true;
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
                        has_fixed_tag = true;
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
                    CachedTag::StatCompare { stat, other, upper } => {
                        has_fixed_tag = true;
                        match (compared_stat(parser, stat), compared_stat(parser, other)) {
                            (Some(stat), Some(other)) => tags.push(ModTag::StatCompare { stat, other, upper: *upper }),
                            _ => {
                                skip_mod = true;
                                break;
                            }
                        }
                    }
                    CachedTag::SkillType { skill_type, neg } => {
                        if *neg
                            || matches!(*skill_type, 1..=3 | 8)
                            || (cm.keyword_flags != 0 && map_skill_type(game, *skill_type).is_some_and(|(_, kw)| !kw.is_empty()))
                        {
                            tags.push(ModTag::Condition {
                                id: parser.ensure_cond(&skill_type_cond(*skill_type)),
                                neg: *neg,
                            });
                        } else if let Some((sf, skw)) = map_skill_type(game, *skill_type) {
                            extra_flags |= sf;
                            extra_kw |= skw;
                        } else {
                            tags.push(ModTag::Condition {
                                id: parser.ensure_cond(&skill_type_cond(*skill_type)),
                                neg: false,
                            });
                        }
                    }
                    CachedTag::SkillName { names, neg } => {
                        let ids: Vec<CondId> =
                            names.iter().map(|n| parser.ensure_cond(&skill_name_cond(n))).collect();
                        if alternatives.len() > 1 {
                            skip_mod = true;
                            break;
                        }
                        alternatives = first_true_tags(&ids, *neg);
                        alternatives_at = tags.len();
                    }
                    CachedTag::Ramp { from, to } => tags.push(ModTag::Ramp {
                        stat: parser.stats.enemy_distance,
                        from: *from,
                        to: *to,
                    }),
                    CachedTag::MinionSide => tags.push(ModTag::MinionSide),
                    CachedTag::AllySide => tags.push(ModTag::AllySide),
                    CachedTag::Unsupported => {
                        skip_mod = true;
                        break;
                    }
                }
            }

            if skip_mod {
                continue;
            }

            if let Some(var) = cm.name.strip_prefix("Minion:Condition:") {
                parser.ensure_cond(var);
            }
            let stats = match parser.ensure_gem_property(&cm.name, interner) {
                Some(stat) => smallvec::smallvec![stat],
                None if slot_names.is_empty() => parser.resolve_pob_stat(&cm.name, None),
                None => {
                    let mut stats = smallvec::SmallVec::new();
                    for slot in slot_names {
                        for stat in parser.resolve_pob_stat(&cm.name, Some(slot)) {
                            if !stats.contains(&stat) {
                                stats.push(stat);
                            }
                        }
                    }
                    stats
                }
            };
            if stats.is_empty() {
                continue;
            }
            let (ty, val_scaled) = match cm.ty.as_str() {
                "BASE" => (ModType::Base, cm.value),
                "CHANCE" => (ModType::Base, cm.value * 100.0),
                "INC" => (ModType::Inc, cm.value),
                "MORE" => (ModType::More, cm.value),
                "FLAG" => (ModType::Flag, cm.value),
                "OVERRIDE" | "MAX" | "MIN" => (ModType::Override, cm.value),
                _ => continue,
            };
            converted += 1;
            let flags = remap_pob_mod_flags(game, cm.flags) | extra_flags;
            let kw = KeywordFlags::from_bits_truncate(cm.keyword_flags) | extra_kw;

            let is_plain_flag = ty == ModType::Flag && val_scaled == 1.0;
            let amount_in_words = cm.name.starts_with("Explode") && !cm.name.ends_with("Chance") && lower.contains("dealing a ");
            let vref = if is_plain_flag || value_is_fixed || amount_in_words {
                ValueRef::Const(val_scaled)
            } else if lower.contains(" instead of ") && matches!(nums[..], [now, before] if now - before == val_scaled) {
                bound_numbers.extend([0, 1]);
                ValueRef::Difference(0, 1)
            } else if let Some(idx) = matching_number(&nums, val_scaled, &bound_numbers) {
                bound_numbers.push(idx);
                // PoB writes "0% reduced" as -0.
                if val_scaled == 0.0 && val_scaled.is_sign_negative() { ValueRef::NegArg(idx) } else { ValueRef::Arg(idx) }
            } else if let Some(idx) = matching_number(&nums, -val_scaled, &bound_numbers) {
                bound_numbers.push(idx);
                ValueRef::NegArg(idx)
            } else if nums.is_empty() {
                ValueRef::Const(val_scaled)
            } else if let Some(i) = (1..nums.len()).find(|&i| (nums[0] * nums[i] / 100.0 - val_scaled).abs() < 1e-6) {
                bound_numbers.extend([0, i]);
                ValueRef::PercentOf(0, i)
            } else {
                can_generalize = false;
                ValueRef::Const(val_scaled)
            };

            for (stat, alt) in stats
                .iter()
                .flat_map(|&stat| alternatives.iter().map(move |alt| (stat, alt)))
            {
                let (before, after) = tags.split_at(alternatives_at);
                let tags: SmallVec<[ModTag; 2]> = before.iter().chain(alt).chain(after).copied().collect();
                let mut m = Modifier::new(stat, ty, val_scaled).with_flags(flags, kw);
                m.tags = tags.clone();
                exact_mods.push(m);

                tmpls.push(ModTemplate {
                    stat,
                    ty,
                    value: vref,
                    flags,
                    keyword_flags: kw,
                    tags,
                });
            }
        }

        if !exact_mods.is_empty() {
            let mut reworded = lower.clone();
            for (new, old) in RENAMED_PHRASES {
                if reworded.contains(new) {
                    reworded = reworded.replace(new, old);
                    parser.register_exact(&reworded, exact_mods.clone());
                }
            }
            for (text, mods) in other_percentages(&lower, &nums, &exact_mods) {
                parser.register_exact(&text, mods);
            }
            parser.register_exact(&lower, exact_mods);
            let written = percent_of.and_then(|percent| {
                let mut places = (0..nums.len()).filter(|&at| nums[at] == percent);
                places.next().filter(|_| places.next().is_none())
            });
            if let Some(written) = written {
                let varies = |t: &ModTemplate| {
                    matches!(t.value, ValueRef::Const(v) if v == 1.0)
                        && matches!(t.tags.as_slice(), [ModTag::PercentStat { .. }] | [ModTag::MinionSide | ModTag::AllySide, ModTag::PercentStat { .. }])
                };
                if tmpls.iter().all(varies) {
                    let per_point = tmpls.iter().cloned().map(|mut t| {
                        t.value = ValueRef::Arg(written);
                        if let Some(ModTag::PercentStat { percent, .. }) = t.tags.last_mut() {
                            *percent = 1.0;
                        }
                        t
                    });
                    parser.register_template_if_absent(&norm, per_point.collect());
                }
            }
            let all_bound = (0..nums.len()).all(|idx| bound_numbers.contains(&idx));
            // At 100% the minimum mode equals the written chance; at lower chances it is zero.
            let certain_defence = lower.starts_with("100% chance to defend with");
            if percent_of.is_none() && can_generalize && !certain_defence && (!has_fixed_tag || all_bound) && !tmpls.is_empty() {
                if converted == entry.mods.len() && taught.insert(norm.clone()) {
                    parser.register_template(&norm, tmpls);
                } else {
                    parser.register_template_if_absent(&norm, tmpls);
                }
            } else if percent_of.is_none() && !certain_defence {
                let leading = bound_numbers.iter().max().map_or(0, |last| last + 1);
                if leading < nums.len()
                    && (0..leading).all(|idx| bound_numbers.contains(&idx))
                    && !tmpls.is_empty()
                    && tmpls.iter().all(|t| !matches!(t.value, ValueRef::Const(_)))
                {
                    parser.register_leading(&lower, leading, tmpls);
                }
            }
            added += 1;
        }
    }
    for line in cache
        .inert_lines
        .iter()
        .chain(cache.entries.iter().map(|e| &e.text))
    {
        parser.register_inert(line);
    }
    added
}

const MAX_RANGE_PERCENT: u32 = 20;

fn other_percentages(text: &str, nums: &[f64], mods: &SmallVec<[Modifier; 3]>) -> Vec<(String, SmallVec<[Modifier; 3]>)> {
    if let [chance, _] = *nums {
        let written = format!("{chance}% chance to defend with ");
        if chance < 100.0 && text.starts_with(&written) {
            return (1..100)
                .map(|percent| {
                    let mut defending = mods.clone();
                    for m in defending.iter_mut().filter(|m| m.value == chance) {
                        m.value = f64::from(percent);
                    }
                    (text.replacen(&format!("{chance}%"), &format!("{percent}%"), 1), defending)
                })
                .collect();
        }
    }
    if let [low, high] = *nums {
        return other_percent_ranges(text, low, high, mods);
    }
    let [written] = nums else { return Vec::new() };
    const RETURN_AFTER_PIERCING: &str = "attack projectiles return if they pierced at least ";
    if text.starts_with(RETURN_AFTER_PIERCING) {
        return (1..=10)
            .map(|pierced| {
                let mut returning = mods.clone();
                for tag in returning.iter_mut().flat_map(|m| m.tags.iter_mut()) {
                    if let ModTag::StatThreshold { threshold, .. } = tag {
                        *threshold = f64::from(pierced);
                    }
                }
                (format!("{RETURN_AFTER_PIERCING}{pierced} times"), returning)
            })
            .collect();
    }
    let is_share = |div: f64| div != 1.0 && (div * written - 100.0).abs() < 1e-6;
    let whole_percent = |m: &Modifier| {
        m.value == 1.0
            && match m.tags.as_slice() {
                [ModTag::Multiplier { div, limit: None, .. }, rest @ ..] => {
                    is_share(*div) && rest.iter().all(|tag| matches!(tag, ModTag::Condition { .. }))
                }
                _ => false,
            }
    };
    if !mods.iter().all(whole_percent) {
        return Vec::new();
    }
    (1..=100)
        .map(|percent| {
            let mut scaled = mods.clone();
            for tag in scaled.iter_mut().flat_map(|m| m.tags.iter_mut()) {
                if let ModTag::Multiplier { div, .. } = tag {
                    *div = 100.0 / f64::from(percent);
                }
            }
            (text.replacen(&format!("{written}%"), &format!("{percent}%"), 1), scaled)
        })
        .collect()
}

fn other_percent_ranges(
    text: &str,
    low: f64,
    high: f64,
    mods: &SmallVec<[Modifier; 3]>,
) -> Vec<(String, SmallVec<[Modifier; 3]>)> {
    let written = format!("{low}% to {high}%");
    let is_share = |m: &Modifier, share: f64| {
        m.value == 1.0 && m.tags.iter().any(|tag| matches!(tag, ModTag::PercentStat { percent, .. } if *percent == share))
    };
    let [min, max] = mods.as_slice() else { return Vec::new() };
    if !is_share(min, low) || !is_share(max, high) || !text.contains(&written) {
        return Vec::new();
    }
    let with_share = |m: &Modifier, share: u32| {
        let mut m = m.clone();
        for tag in m.tags.iter_mut() {
            if let ModTag::PercentStat { percent, .. } = tag {
                *percent = f64::from(share);
            }
        }
        m
    };
    (1..=MAX_RANGE_PERCENT)
        .flat_map(|low| (low..=MAX_RANGE_PERCENT).map(move |high| (low, high)))
        .map(|(low, high)| {
            let line = text.replacen(&written, &format!("{low}% to {high}%"), 1);
            (line, smallvec::smallvec![with_share(min, low), with_share(max, high)])
        })
        .collect()
}

fn lines_with_fixed_value(cache: &ModCacheIndex) -> FxHashSet<String> {
    let mut seen: FxHashMap<String, (f64, bool, bool, bool)> = FxHashMap::default();
    for entry in &cache.entries {
        let (norm, nums) = normalize_numbers(&entry.text.trim().trim_end_matches('.').to_ascii_lowercase());
        let [own] = entry.mods.as_slice() else { continue };
        let written = nums.iter().any(|n| (n - own.value.abs()).abs() < 1e-6);
        let known = seen.entry(norm).or_insert((own.value, true, false, false));
        known.1 &= own.value == known.0;
        known.2 |= written;
        known.3 |= !written;
    }
    seen.into_iter().filter(|(_, (_, same, written, unwritten))| *same && *written && *unwritten).map(|(norm, _)| norm).collect()
}

fn matching_number(nums: &[f64], value: f64, bound: &[usize]) -> Option<usize> {
    let mut matches = (0..nums.len()).filter(|&i| (nums[i] - value).abs() < 1e-6);
    let first = matches.next()?;
    if !bound.contains(&first) {
        return Some(first);
    }
    matches.find(|i| !bound.contains(i)).or(Some(first))
}

pub fn skill_name_cond(name: &str) -> String {
    format!("SkillName:{name}")
}

pub fn skill_type_cond(skill_type: u32) -> String {
    format!("SkillType:{skill_type}")
}

fn compared_stat(parser: &ModParser, name: &str) -> Option<redux_mods::StatId> {
    let s = parser.stats;
    Some(match name {
        "FireResistTotal" => s.fire_resist_total,
        "LifeUnreserved" => s.life_unreserved,
        "LifeCost" => s.life_cost,
        "ColdResistTotal" => s.cold_resist_total,
        "LightningResistTotal" => s.lightning_resist_total,
        "PowerCharges" => s.mult_power_charge,
        "PowerChargesMax" => s.power_charges_max,
        "PowerChargesMin" => s.power_charges_min,
        "FrenzyCharges" => s.mult_frenzy_charge,
        "FrenzyChargesMax" => s.frenzy_charges_max,
        "FrenzyChargesMin" => s.frenzy_charges_min,
        "EnduranceCharges" => s.mult_endurance_charge,
        "EnduranceChargesMax" => s.endurance_charges_max,
        "EnduranceChargesMin" => s.endurance_charges_min,
        _ => return None,
    })
}

pub(crate) fn resolve_multiplier_stat(parser: &ModParser, var: &str) -> Option<redux_mods::StatId> {
    let s = parser.stats;
    match var {
        "PowerCharge" => Some(s.mult_power_charge),
        "RemovablePowerCharge" => Some(s.mult_removable_power),
        "BoltsReloadedPastFourSeconds" => Some(s.bolts_past_four_seconds),
        "BoltsReloadedPastEightSeconds" => Some(s.bolts_past_eight_seconds),
        "PowerChargeMax" => Some(s.mult_power_charge_max),
        "RemovableFrenzyCharge" => Some(s.mult_removable_frenzy),
        "RemovableEnduranceCharge" => Some(s.mult_removable_endurance),
        "RemovableTotalCharges" => Some(s.mult_removable_total),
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
        "Intensity" => Some(s.mult_gained_intensity),
        "CappedIntensity" => Some(s.mult_intensity),
        "OverloadedIntensity" => Some(s.mult_overloaded_intensity),
        "TotemsSummoned" => Some(s.totems_near_enemy),
        "InspirationCharge" => Some(s.mult_inspiration),
        "SigilOfPowerStage" => Some(s.mult_sigil_of_power_stage),
        "ElementalHitAilmentOnEnemy" => Some(s.mult_ele_hit_ailments),
        "Cruelty" => Some(s.mult_cruelty),
        "WarcriesRecently" => Some(s.mult_warcries_recently),
        "ArcticArmourStage" | "FrostShieldStage" | "RiteOfRestorationStage" => parser.named_multiplier(var),
        other if other.ends_with("StageAfterFirst") => Some(s.mult_skill_stages_after_first),
        other if other.ends_with("Stage") => Some(s.mult_skill_stages),
        other => s
            .affinity_stat(other)
            .or_else(|| parser.resolve_pob_stat(other, None).first().copied())
            .or_else(|| parser.named_multiplier(other)),
    }
}

fn map_skill_type(game: Game, skill_type: u32) -> Option<(ModFlags, KeywordFlags)> {
    match (game, skill_type) {
        (_, 1) => Some((ModFlags::ATTACK, KeywordFlags::empty())),
        (_, 2) => Some((ModFlags::SPELL, KeywordFlags::empty())),
        (_, 3) => Some((ModFlags::PROJECTILE, KeywordFlags::empty())),
        (_, 8) => Some((ModFlags::AREA, KeywordFlags::empty())),
        (_, 20) => Some((ModFlags::MELEE, KeywordFlags::empty())),
        (Game::Poe2, 27) | (Game::Poe1, 28) => Some((ModFlags::empty(), KeywordFlags::PHYSICAL)),
        (Game::Poe2, 28) | (Game::Poe1, 29) => Some((ModFlags::empty(), KeywordFlags::FIRE)),
        (Game::Poe2, 29) | (Game::Poe1, 30) => Some((ModFlags::empty(), KeywordFlags::COLD)),
        (Game::Poe2, 30) | (Game::Poe1, 31) => Some((ModFlags::empty(), KeywordFlags::LIGHTNING)),
        (Game::Poe2, 31) | (Game::Poe1, 32) => Some((ModFlags::empty(), KeywordFlags::CHAOS)),
        (Game::Poe1, 39) => Some((ModFlags::empty(), KeywordFlags::AURA)),
        _ => None,
    }
}
