use redux_core::{contains_ignoring_case, Build, Game, Gem, Item, SocketGroup};
use redux_data::{GemInfo, GemPropertyGate, GemQuality, GrantedEffectDef, SkillDatabase, SkillModMapping};
use redux_mods::{normalize_numbers, GemProperty, EvalContext, ModDb, ModParser, ModType, NoopBreakdown};

use crate::gear_state::granted_level;
use crate::skill_scope::{accepted_supports, SupportGem, best_of_each, compatible_supports};

const MATCHING_SOCKET_QUALITY: f64 = 10.0;

/// Where the levels or the quality of a gem come from.
#[derive(Clone, Copy, Debug, Default)]
pub struct GemParts {
    pub own: f64,
    pub item: f64,
    pub global: f64,
    pub support: f64,
    pub corruption: f64,
    pub socket: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GemRank {
    pub level: u32,
    pub quality: GemQuality,
    pub level_parts: GemParts,
    pub quality_parts: GemParts,
}

impl GemRank {
    fn new(level: u32, quality: impl Into<GemQuality>) -> Self {
        let quality = quality.into();
        let own = |own: u32| GemParts { own: own.into(), ..GemParts::default() };
        Self { level, quality, level_parts: own(level), quality_parts: own(quality.percent) }
    }
}

pub(crate) struct WeaponSetContext {
    pub weapon_set: u32,
    pub mod_db: ModDb,
    pub ctx: EvalContext,
}

pub(crate) struct GemRanker<'a> {
    pub build: &'a Build,
    pub skills: &'a SkillDatabase,
    pub parser: &'a ModParser,
    pub group: &'a SocketGroup,
    pub home: Option<&'a WeaponSetContext>,
    pub remote_supports: &'a [String],
}

pub(crate) fn highest_level_at(eff: &GrantedEffectDef, actor_level: u32) -> u32 {
    eff.levels
        .iter()
        .filter(|(_, row)| row.level_requirement <= actor_level)
        .map(|(&level, _)| level)
        .max()
        .unwrap_or(1)
}

pub(crate) const NATURAL_MAX_LEVEL: u32 = 20;
const EQUIPMENT_DEFAULT_SKILLS: [&str; 2] = ["ShieldBlockPlayer", "SpearThrowPlayer"];

pub(crate) fn is_default_attack(eff: &GrantedEffectDef) -> bool {
    let id = eff.id.as_str();
    id.starts_with("Melee") || id.starts_with("Parry") || EQUIPMENT_DEFAULT_SKILLS.contains(&id)
}

pub(crate) fn level_in_range(eff: &GrantedEffectDef, level: u32) -> u32 {
    let known = |level: u32| eff.levels.contains_key(&level);
    if eff.levels.is_empty() || known(level) {
        return level;
    }
    match (1..=level).take_while(|&l| known(l)).last() {
        Some(highest) => highest,
        None if known(NATURAL_MAX_LEVEL) => NATURAL_MAX_LEVEL,
        None => eff.levels.keys().copied().min().unwrap_or(level),
    }
}

impl<'a> GemRanker<'a> {
    fn granted_rank(&self, gem: &Gem, eff: &GrantedEffectDef, ctx: &EvalContext) -> Option<(u32, u32)> {
        if self.build.game == Game::Poe1 || !self.group.gems.first().is_some_and(|first| std::ptr::eq(first, gem)) {
            return None;
        }
        let given_by_weapon = gem.gem_id.contains("SkillGemPlayerDefault");
        let from_equipment = is_default_attack(eff) && !eff.id.starts_with("Melee");
        if given_by_weapon || from_equipment && !self.group.keeps_own_level {
            // Every skill of a gem has the level that its first skill allows.
            let first = self.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec).unwrap_or(eff);
            return Some((highest_level_at(first, self.build.level).min(NATURAL_MAX_LEVEL), 0));
        }
        let source = self.group.source.as_deref()?;
        let id = source.strip_prefix("Item:")?.split(':').next()?.parse::<u32>().ok()?;
        let given = granted_level(self.build, self.group, &eff.name).unwrap_or(gem.level);
        let level = self.usable_level(gem, eff, given, ctx).unwrap_or(gem.level);
        Some((level, self.build.items.get(&id)?.quality))
    }

    fn usable_level(&self, gem: &Gem, eff: &GrantedEffectDef, given: u32, ctx: &EvalContext) -> Option<u32> {
        let info = self.gem_info(gem, eff)?;
        let s = &self.parser.stats;
        let held = [s.granted_req_str, s.granted_req_dex, s.granted_req_int].map(|stat| ctx.stat_value_opt(stat));
        let usable = |level: &u32| {
            eff.levels.get(level).is_some_and(|row| {
                row.level_requirement <= self.build.level
                    && (0..3).all(|i| held[i].is_none_or(|h| info.attribute_requirement(i, row.level_requirement) <= h))
            })
        };
        (1..=given).rev().find(usable).or_else(|| eff.levels.keys().copied().min())
    }

    fn item(&self, gem: &Gem) -> Option<&'a Item> {
        let home = gem.borrowed_from.as_ref().map(|from| from.slot.as_str());
        let slot = home.or(self.group.slot.as_deref()).filter(|s| !s.is_empty())?;
        let find = |slot: &str| self.build.equipped_in(slot);
        find(slot).or_else(|| find(slot.strip_suffix(" Swap").filter(|_| self.build.game == Game::Poe1)?))
    }

    fn gem_info(&self, gem: &Gem, eff: &GrantedEffectDef) -> Option<&'a GemInfo> {
        let granted_by_item = self.build.game == Game::Poe1 && self.group.source.as_deref().is_some_and(|s| !s.is_empty());
        if granted_by_item && gem.borrowed_from.is_none() {
            return None;
        }
        self.skills
            .gem_for_variant(gem.variant_id.as_deref(), &eff.id)
            .or_else(|| {
                let alternate = gem.variant_id.as_deref()?.strip_prefix("Vaal")? == eff.id;
                self.skills.gems_by_id.get(&gem.gem_id).filter(|_| alternate)
            })
            .or_else(|| self.skills.gem_for_effect(&gem.gem_id, &eff.id))
    }

    fn matches(&self, info: Option<&GemInfo>, eff: &GrantedEffectDef, keyword: &str) -> bool {
        match info {
            Some(info) => info.is_type(keyword),
            None => self.build.game == Game::Poe2 && self.group.source.is_some() && effect_is_type(eff, keyword),
        }
    }

    fn socket_colour_bonus(&self, gem: &Gem, item: &Item) -> (f64, f64) {
        let own_place = || self.group.gems.iter().filter(|g| !g.imbued).position(|g| std::ptr::eq(g, gem));
        let index = gem.borrowed_from.as_ref().map(|from| from.place_in_group).or_else(own_place);
        let Some(colour) = index.and_then(|i| item.sockets.chars().filter(char::is_ascii_alphabetic).nth(i)) else {
            return (0.0, 0.0);
        };
        let total = |prefix: &str, suffix: &str| -> f64 {
            item.all_mod_lines()
                .filter_map(|l| l.text.trim().strip_prefix(prefix)?.strip_suffix(suffix)?.parse::<f64>().ok())
                .sum()
        };
        match colour {
            'R' => (total("Gems Socketed in Red Sockets have +", " to Level"), 0.0),
            'G' => (0.0, total("Gems Socketed in Green Sockets have +", "% to Quality")),
            _ => (0.0, 0.0),
        }
    }

    fn socket_quality(&self, gem: &Gem, eff: &GrantedEffectDef, item: &Item) -> f64 {
        if item
            .all_mod_lines()
            .any(|l| l.text.eq_ignore_ascii_case("Gems Socketed always have the Quality bonus from Socket Colour"))
        {
            return MATCHING_SOCKET_QUALITY;
        }
        let colour = match eff.color {
            1 => 'R',
            2 => 'G',
            3 => 'B',
            _ => return 0.0,
        };
        let Some(set) = self.build.active_skill_set_ref() else {
            return 0.0;
        };
        let socketed: Vec<&Gem> = set
            .groups
            .iter()
            .filter(|g| g.slot == self.group.slot)
            .flat_map(|g| &g.gems)
            .filter(|g| !g.imbued)
            .collect();
        let own_place = || {
            socketed.iter().position(|g| std::ptr::eq(*g, gem)).or_else(|| {
                socketed.iter().position(|g| {
                    (&g.skill_id, &g.name_spec, g.level, g.quality)
                        == (&gem.skill_id, &gem.name_spec, gem.level, gem.quality)
                })
            })
        };
        let index = gem.borrowed_from.as_ref().map(|from| from.place_in_slot).or_else(own_place);
        let socket = index.and_then(|i| item.sockets.chars().filter(char::is_ascii_alphabetic).nth(i));
        if socket == Some(colour) {
            MATCHING_SOCKET_QUALITY
        } else {
            0.0
        }
    }

    pub fn rank(&self, gem: &Gem, eff: &GrantedEffectDef, ctx: &EvalContext, mod_db: &ModDb) -> GemRank {
        let (ctx, mod_db) = self.home.map_or((ctx, mod_db), |home| (&home.ctx, &home.mod_db));
        let info = self.gem_info(gem, eff);
        let store = mod_db.overlay(&[]);
        if eff.mercenary {
            return GemRank::new(gem.level, 0);
        }
        if gem.imbued {
            let extra_effect = store.flag(self.parser.stats.extra_quality_effect, ctx);
            return GemRank::new(gem.level, GemQuality { percent: 0, extra_effect });
        }
        let (level, quality) = self.granted_rank(gem, eff, ctx).unwrap_or((gem.level, gem.quality));
        let mut parts = GemRank::new(level, quality);
        parts.level_parts.corruption = f64::from(gem.corrupt_level);
        let mut level = f64::from(level) + f64::from(gem.corrupt_level);
        let mut quality = f64::from(quality);
        let granted = |property: &&GemProperty| !mod_db.slice(property.stat).is_empty();
        for property in self.parser.gem_properties.iter().filter(granted) {
            let v = store.sum(ModType::Base, property.stat, ctx, &mut NoopBreakdown);
            if v == 0.0 || !property.keywords.iter().all(|k| (k == "corrupted" && gem.corrupted) || self.matches(info, eff, k)) {
                continue;
            }
            match property.key.as_str() {
                "level" => level += v,
                "quality" => quality += v,
                _ => {}
            }
        }
        parts.level_parts.global = level - parts.level_parts.own - parts.level_parts.corruption;
        parts.quality_parts.global = quality - parts.quality_parts.own;
        let before_item = [level, quality];
        if let Some(item) = self.item(gem) {
            for line in item.all_mod_lines() {
                if !contains_ignoring_case(&line.text, " of socketed ") {
                    continue;
                }
                let lower = line.text.trim().to_ascii_lowercase();
                let (norm, nums) = normalize_numbers(&lower);
                let Some(&v) = nums.first() else {
                    continue;
                };
                let (is_level, kind) = match norm.split_once(" of socketed ") {
                    Some(("# to level", kind)) => (true, kind),
                    Some(("#% to quality", kind)) => (false, kind),
                    _ => continue,
                };
                let (kind, times) = match kind.strip_suffix(" per # player levels") {
                    Some(kind) => (kind, (f64::from(self.build.level) / nums.get(1).copied().unwrap_or(1.0)).floor()),
                    None => (kind, 1.0),
                };
                let v = v * times;
                let keyword = match kind {
                    "gems" => "all",
                    _ => match kind.strip_suffix(" gems") {
                        Some(k) => k,
                        None => continue,
                    },
                };
                if self.matches(info, eff, keyword) {
                    if is_level {
                        level += v;
                    } else {
                        quality += v;
                    }
                }
            }
            if self.build.game == Game::Poe1 {
                let (levels, qualities) = self.socket_colour_bonus(gem, item);
                level += levels;
                parts.quality_parts.socket = self.socket_quality(gem, eff, item);
                quality += qualities + parts.quality_parts.socket;
            }
        }
        parts.level_parts.item = level - before_item[0];
        parts.quality_parts.item = quality - before_item[1] - parts.quality_parts.socket;
        GemRank {
            level: level_in_range(eff, level.clamp(1.0, 40.0).round() as u32),
            quality: GemQuality {
                percent: quality.max(0.0) as u32,
                extra_effect: store.flag(self.parser.stats.extra_quality_effect, ctx),
            },
            ..parts
        }
    }

    pub(crate) fn add_granted_supports(&self, eff: &GrantedEffectDef, supports: &mut Vec<SupportGem<'a>>) {
        let slot = self.group.slot.as_deref();
        let mut granted = crate::skill_eval::socketed_item_supported_by_gems(self.build, slot, self.skills);
        let source = self.group.source.as_deref();
        granted.extend(crate::skill_eval::supports_granted_elsewhere(self.remote_supports, slot, source, self.skills));
        let linked: Vec<&GrantedEffectDef> = supports.iter().map(|own| own.eff).chain(granted.iter().map(|(_, sup)| *sup)).collect();
        let accepted = accepted_supports(self.build.game, eff, &linked).split_off(supports.len());
        for ((level, sup), accepted) in granted.into_iter().zip(accepted) {
            if accepted && !supports.iter().any(|own| own.eff.id == sup.id) {
                supports.push(SupportGem { eff: sup, rank: GemRank::new(level, 0) });
            }
        }
    }

    fn supports_of_gem(&self, gem: &Gem, eff: &GrantedEffectDef) -> Vec<(&'a Gem, &'a GrantedEffectDef)> {
        let own = compatible_supports(self.build.game, self.skills, self.group, gem, eff);
        let mut found: Vec<(&Gem, &GrantedEffectDef)> = own.collect();
        if self.build.game == Game::Poe1 {
            return found;
        }
        let others = self.skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id);
        for other in others.filter(|other| !other.support && other.id != eff.id) {
            for (host, sup) in compatible_supports(self.build.game, self.skills, self.group, gem, other) {
                if !found.iter().any(|(g, e)| std::ptr::eq(*g, host) && e.id == sup.id) {
                    found.push((host, sup));
                }
            }
        }
        found
    }

    pub fn supported_rank(
        &self,
        gem: &Gem,
        eff: &GrantedEffectDef,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> GemRank {
        let mut rank = self.rank(gem, eff, ctx, mod_db);
        let info = self.gem_info(gem, eff);
        if !self.matches(info, eff, "grants_active_skill") {
            return rank;
        }
        let mut supports = best_of_each(
            self.supports_of_gem(gem, eff)
                .into_iter()
                .map(|(sup_gem, eff)| SupportGem { eff, rank: self.rank(sup_gem, eff, ctx, mod_db) }),
        );
        self.add_granted_supports(eff, &mut supports);
        let visible = supports.iter().filter(|sup| !sup.eff.hidden).count();
        let (mut level, mut quality) = (0.0, 0.0);
        for &SupportGem { eff: sup_eff, rank: sup } in &supports {
            let (stats, _) =
                self.skills
                    .eval_skill_stats(self.build.game, sup_eff, sup.level, sup.quality, self.build.level);
            for (stat, value) in &stats {
                if !stat.starts_with("supported_") {
                    continue;
                }
                for m in self.skills.stat_mappings(sup_eff, stat).unwrap_or(&[]) {
                    let SkillModMapping::GemProperty { quality: is_quality, gate } = m else {
                        continue;
                    };
                    let open = match gate {
                        GemPropertyGate::Always => true,
                        GemPropertyGate::AnyGemTag(tags) => {
                            tags.iter().any(|t| info.is_some_and(|i| i.tags.contains(t)))
                        }
                        GemPropertyGate::AnySkillType(types) => types.iter().any(|t| eff.has_skill_type(t)),
                        GemPropertyGate::SupportCount { count, exact } => {
                            visible == *count || (!exact && visible > *count)
                        }
                    };
                    if open && *is_quality {
                        quality += value;
                    } else if open {
                        level += value;
                    }
                }
            }
        }
        rank.level_parts.support = level;
        rank.quality_parts.support = quality;
        rank.level = level_in_range(eff, (rank.level as f64 + level).clamp(1.0, 40.0).round() as u32);
        rank.quality.percent = (f64::from(rank.quality.percent) + quality).max(0.0) as u32;
        rank
    }
}

fn effect_is_type(eff: &GrantedEffectDef, keyword: &str) -> bool {
    match keyword {
        "all" | "grants_active_skill" => true,
        "elemental" => ["Fire", "Cold", "Lightning"].iter().any(|t| eff.has_skill_type(t)),
        _ => eff.skill_types.iter().any(|t| t.eq_ignore_ascii_case(keyword)),
    }
}
