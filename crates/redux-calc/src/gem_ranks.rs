use redux_core::{Build, Gem, PassiveTree, SocketGroup};
use redux_data::{GemQuality, GrantedEffectDef, SkillDatabase};
use redux_mods::ModParser;

use crate::gem_level::{level_in_range, GemParts, GemRanker};
use crate::env::remote_support_lines;
use crate::skill_eval::active_candidates;
use crate::CalcedBase;

/// The level and the quality of a gem in its group, and where they come from.
#[derive(Clone, Copy, Debug)]
pub struct GemStanding {
    pub level: u32,
    pub quality: GemQuality,
    pub level_parts: GemParts,
    pub quality_parts: GemParts,
}

pub struct GemStandings<'a> {
    pub build: &'a Build,
    pub tree: Option<&'a PassiveTree>,
    pub skills: &'a SkillDatabase,
    pub parser: &'a ModParser,
    pub base: &'a CalcedBase,
}

impl GemStandings<'_> {
    pub fn of(&self, group: &SocketGroup, gem: &Gem, effect: &GrantedEffectDef) -> GemStanding {
        let Self { build, tree, skills, parser, base } = *self;
        let remote_supports = remote_support_lines(build, tree);
        let ranker = GemRanker { build, skills, parser, group, home: None, remote_supports: &remote_supports };
        let (skills_of_group, _) = active_candidates(build, skills, group);
        // A skill that a support brings has the level of the skill it supports.
        let source = skills_of_group.iter().rev().find(|own| own.eff.id == effect.id).and_then(|own| Some((own.gem, own.inherits_level_of?)));
        if let Some((from, source)) = source.filter(|_| !effect.support) {
            let rank = ranker.supported_rank(from, source, &base.ctx, &base.mod_db);
            let level = level_in_range(effect, rank.level.saturating_sub(from.corrupt_level.max(0) as u32).max(1));
            return GemStanding { level, quality: gem.quality.into(), level_parts: rank.level_parts, quality_parts: GemParts::default() };
        }
        let rank = if effect.support { ranker.rank(gem, effect, &base.ctx, &base.mod_db) } else { ranker.supported_rank(gem, effect, &base.ctx, &base.mod_db) };
        GemStanding { level: rank.level, quality: rank.quality, level_parts: rank.level_parts, quality_parts: rank.quality_parts }
    }
}
