use redux_core::{Build, Game};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::{ALLIES, Ally, ModParser, ModType, NoopBreakdown};

use crate::env::CalcedBase;
use crate::meta_trigger::with_main_skill;
use crate::pipeline::calculate;
use crate::skill_eval::{active_candidates, config_number, is_totem_support};

const LOYALTY_STAT: &str = "support_loyalty_parent_damage_takes_%_from_companion_life";

#[derive(Clone, Copy, Debug, Default)]
pub struct AllyLives {
    life: [f64; ALLIES.len()],
    loyal_life: f64,
    loyal_share: f64,
}

impl AllyLives {
    pub fn life(&self, ally: Ally, redirected: f64) -> f64 {
        let life = self.life[ally as usize];
        if ally != Ally::Companion || self.loyal_share <= 0.0 || redirected <= 0.0 {
            return life;
        }
        self.loyal_life + (life - self.loyal_life) * (1.0 - self.loyal_share / redirected).max(0.0)
    }

    pub(crate) fn resolve(
        base: &CalcedBase,
        build: &Build,
        skills: &SkillDatabase,
        parser: &ModParser,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
    ) -> Self {
        let mut lives = Self::default();
        let s = parser.stats;
        let store = base.mod_db.overlay(&[]);
        let redirects = ALLIES.map(|ally| {
            let mut share = store.sum(ModType::Base, s.ally_redirects[ally as usize], &base.ctx, &mut NoopBreakdown);
            if ally == Ally::Companion {
                share += store.sum(ModType::Base, s.companion_taken_deflected, &base.ctx, &mut NoopBreakdown);
            }
            share > 0.0
        });
        if !redirects.contains(&true) {
            return lives;
        }
        let configured = ALLIES.map(|ally| config_number(build, ally.life_option()));
        let weapon_set = build.active_weapon_set();
        let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        for (index, group) in groups.iter().enumerate().filter(|(_, group)| group.enabled) {
            let (actives, supports) = active_candidates(build, skills, group);
            for (active, candidate) in actives.iter().enumerate() {
                let supported = |wanted: &dyn Fn(&GrantedEffectDef) -> bool| {
                    supports.iter().any(|(_, sup)| wanted(sup) && sup.can_support(build.game, candidate.eff))
                };
                let totem = candidate.eff.has_base_flag("totem") || supported(&is_totem_support);
                let companionship = supported(&|sup| sup.id == "SupportCompanionship");
                let ally = if totem { Some(Ally::Totems) } else { ally_of(build.game, candidate.eff, companionship) };
                let Some(ally) = ally else {
                    continue;
                };
                let slot = ally as usize;
                if ally == Ally::Totems {
                    // Totem life is not modelled, so the share applies without running out.
                    lives.life[slot] = if build.game == Game::Poe1 { f64::INFINITY } else { 0.0 };
                    continue;
                }
                let only_one = ally != Ally::Companion && lives.life[slot] > 0.0;
                if !redirects[slot] || configured[slot].is_some() || only_one {
                    continue;
                }
                let chosen = with_main_skill(build, index, active, group.weapon_set(weapon_set));
                let Some(summoner) = compile(&chosen) else {
                    continue;
                };
                let count = ally.limit().map_or(1.0, |limit| {
                    parser.named_multiplier(limit).and_then(|stat| summoner.ctx.stat_value_opt(stat)).unwrap_or(0.0)
                });
                let life = calculate(&summoner, &[], &mut NoopBreakdown).minion_life * count;
                lives.life[slot] += life;
                let loyalty = supports.iter().filter(|(_, sup)| sup.can_support(build.game, candidate.eff)).find_map(|(_, sup)| {
                    sup.constant_stats.iter().find(|(name, _)| name == LOYALTY_STAT).map(|(_, share)| *share)
                });
                if let Some(share) = loyalty.filter(|_| ally == Ally::Companion) {
                    lives.loyal_life += life;
                    lives.loyal_share = share;
                }
            }
        }
        lives.life[Ally::Mercenary as usize] = f64::INFINITY;
        for (life, chosen) in lives.life.iter_mut().zip(configured) {
            *life = chosen.unwrap_or(*life);
        }
        lives
    }
}

fn ally_of(game: Game, eff: &GrantedEffectDef, companionship: bool) -> Option<Ally> {
    if eff.has_skill_type("MinionsAreUndamagable") {
        return None;
    }
    if game == Game::Poe2 {
        return eff.has_skill_type("Companion").then_some(Ally::Companion);
    }
    match eff.name.as_str() {
        "Summon Sentinel of Radiance" => Some(Ally::RadianceSentinel),
        "Summon Void Spawn" => Some(Ally::VoidSpawn),
        "Summon Stone Golem of Safeguarding" => Some(Ally::StoneGolem),
        _ if eff.id.starts_with("RaiseSpectre") => Some(Ally::Spectres),
        _ => companionship.then_some(Ally::Minion),
    }
}
