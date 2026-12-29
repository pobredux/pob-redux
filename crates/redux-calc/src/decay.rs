use redux_core::Game;
use redux_data::SkillModMapping;
use redux_mods::{EvalContext, ModDb, ModType, NoopBreakdown};

use crate::gem_level::{GemRank, GemRanker};
use crate::skill_eval::{active_candidates, config_checked, config_number};
use crate::skill_scope::SkillScope;

pub(crate) fn decay_uptime(ranker: &GemRanker<'_>, ctx: &EvalContext, mod_db: &ModDb) -> f64 {
    let GemRanker { build, skills, parser, .. } = *ranker;
    if build.game == Game::Poe1 {
        return 0.0;
    }
    if config_checked(build, "conditionEnemyAlwaysDecayed") {
        return 1.0;
    }
    let mut totals: Vec<(&str, [f64; 2])> = Vec::new();
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    for group in groups.iter().filter(|group| group.enabled) {
        let (candidates, _) = active_candidates(build, skills, group);
        let ranker = GemRanker { group, ..*ranker };
        for candidate in &candidates {
            let eff = candidate.eff;
            let mut rank = ranker.supported_rank(candidate.gem, candidate.inherits_level_of.unwrap_or(eff), ctx, mod_db);
            if candidate.inherits_level_of.is_some() {
                rank.level = rank.level.saturating_sub(candidate.gem.corrupt_level as u32).max(1);
            }
            let found = (1..=eff.extra_stat_sets.len() as u32 + 1).find_map(|set| {
                let (stats, _) = skills.eval_stat_set_stats(build.game, eff, set, rank.level, rank.quality, build.level);
                let mut amounts = [0.0; 2];
                for (stat, value) in &stats {
                    for mapping in skills.stat_mappings(eff, stat).unwrap_or(&[]) {
                        let SkillModMapping::SkillData { key, div, .. } = mapping else { continue };
                        match key.as_str() {
                            "decayPerSecond" => amounts[0] += value / div,
                            "decayRemovedPerSecond" => amounts[1] += value / div,
                            _ => {}
                        }
                    }
                }
                (amounts != [0.0; 2]).then_some(amounts)
            });
            let Some([mut inflicted, removed]) = found else { continue };
            if inflicted > 0.0 {
                let GemRank { level, quality } = rank;
                let scope = SkillScope::new(&ranker, candidate.gem, eff, GemRank { level, quality }, ctx, mod_db);
                inflicted *= scope.effect(mod_db, &[parser.stats.decay_inflicted]);
            }
            match totals.iter_mut().find(|(id, _)| *id == eff.id) {
                Some((_, best)) => *best = [best[0].max(inflicted), best[1].max(removed)],
                None => totals.push((&eff.id, [inflicted, removed])),
            }
        }
    }
    let other = config_number(build, "decayInflictedPerSecond").unwrap_or(0.0)
        + mod_db.overlay(&[]).sum(ModType::Base, parser.stats.decay_inflicted_per_second, ctx, &mut NoopBreakdown);
    let inflicted = other + totals.iter().map(|(_, [inflicted, _])| inflicted).sum::<f64>();
    let removed: f64 = totals.iter().map(|(_, [_, removed])| removed).sum();
    match (inflicted > 0.0, removed > 0.0) {
        (false, _) => 0.0,
        (true, true) => (inflicted / removed).min(1.0),
        (true, false) => 1.0,
    }
}
