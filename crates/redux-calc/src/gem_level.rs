use redux_core::{Build, Game, Gem, Item, SocketGroup};
use redux_data::{GemInfo, GemPropertyGate, GemQuality, GrantedEffectDef, SkillDatabase, SkillModMapping};
use redux_mods::{normalize_numbers, EvalContext, ModDb, ModParser, ModType, NoopBreakdown};

const MATCHING_SOCKET_QUALITY: f64 = 10.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct GemRank {
    pub level: u32,
    pub quality: GemQuality,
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
}

pub(crate) fn highest_level_at(eff: &GrantedEffectDef, actor_level: u32) -> u32 {
    eff.levels
        .iter()
        .filter(|(_, row)| row.level_requirement <= actor_level)
        .map(|(&level, _)| level)
        .max()
        .unwrap_or(1)
}

impl<'a> GemRanker<'a> {
    fn item(&self) -> Option<&'a Item> {
        let slot = self.group.slot.as_deref().filter(|s| !s.is_empty())?;
        self.build
            .equipped_items()
            .into_iter()
            .find(|(s, _)| s.eq_ignore_ascii_case(slot))
            .map(|(_, item)| item)
    }

    fn gem_info(&self, gem: &Gem, eff: &GrantedEffectDef) -> Option<&'a GemInfo> {
        let granted_by_item = self.build.game == Game::Poe1 && self.group.source.as_deref().is_some_and(|s| !s.is_empty());
        if granted_by_item { None } else { self.skills.gem_for_effect(&gem.gem_id, &eff.id) }
    }

    fn matches(&self, info: Option<&GemInfo>, eff: &GrantedEffectDef, keyword: &str) -> bool {
        match info {
            Some(info) => info.is_type(keyword),
            None => self.build.game == Game::Poe2 && effect_is_type(eff, keyword),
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
        let earlier: usize = set
            .groups
            .iter()
            .take_while(|g| !std::ptr::eq(*g, self.group))
            .filter(|g| g.slot == self.group.slot)
            .map(|g| g.gems.iter().filter(|g| !g.imbued).count())
            .sum();
        let index = self.group.gems.iter().filter(|g| !g.imbued).position(|g| std::ptr::eq(g, gem));
        let socket = index.and_then(|i| {
            item.sockets
                .chars()
                .filter(char::is_ascii_alphabetic)
                .nth(earlier + i)
        });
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
        let mut level = (gem.level + gem.corrupt_level) as f64;
        let mut quality = gem.quality as f64;
        for property in &self.parser.gem_properties {
            if !property.keywords.iter().all(|k| self.matches(info, eff, k)) {
                continue;
            }
            let v = store.sum(ModType::Base, property.stat, ctx, &mut NoopBreakdown);
            match property.key.as_str() {
                "level" => level += v,
                "quality" => quality += v,
                _ => {}
            }
        }
        if let Some(item) = self.item() {
            for line in item.all_mod_lines() {
                let lower = line.text.trim().to_ascii_lowercase();
                if !lower.contains(" of socketed ") {
                    continue;
                }
                let (norm, nums) = normalize_numbers(&lower);
                let Some(&v) = nums.first() else {
                    continue;
                };
                let (is_level, kind) = match norm.split_once(" of socketed ") {
                    Some(("# to level", kind)) => (true, kind),
                    Some(("#% to quality", kind)) => (false, kind),
                    _ => continue,
                };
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
                quality += self.socket_quality(gem, eff, item);
            }
        }
        GemRank {
            level: level.clamp(1.0, 40.0).round() as u32,
            quality: GemQuality {
                percent: quality.max(0.0) as u32,
                extra_effect: store.flag(self.parser.stats.extra_quality_effect, ctx),
            },
        }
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
        let supports: Vec<(&Gem, &GrantedEffectDef)> = self
            .group
            .gems
            .iter()
            .filter(|g| g.enabled)
            .filter_map(|g| {
                self.skills
                    .resolve_effect(&g.skill_id, &g.gem_id, g.variant_id.as_deref(), &g.name_spec)
                    .filter(|e| e.support)
                    .map(|e| (g, e))
            })
            .collect();
        let (mut level, mut quality) = (0.0, 0.0);
        for &(sup_gem, sup_eff) in &supports {
            let sup = self.rank(sup_gem, sup_eff, ctx, mod_db);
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
                            supports.len() == *count || (!exact && supports.len() > *count)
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
        rank.level = (rank.level as f64 + level).clamp(1.0, 40.0).round() as u32;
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
