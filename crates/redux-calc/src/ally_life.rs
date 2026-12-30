use redux_core::{Build, Game, PassiveTree};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::{ALLIES, Ally, ModParser, ModType, NoopBreakdown};

use crate::env::CalcedBase;
use crate::meta_trigger::with_main_skill;
use crate::pipeline::calculate;
use crate::skill_eval::{active_candidates, config_choice, config_number, is_totem_support, socketed_item_supported_by_gems};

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
        tree: Option<&PassiveTree>,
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
            let from_item = socketed_item_supported_by_gems(build, group.slot.as_deref(), skills);
            for (active, candidate) in actives.iter().enumerate() {
                let supported = |wanted: &dyn Fn(&GrantedEffectDef) -> bool| {
                    supports
                        .iter()
                        .map(|(_, sup)| *sup)
                        .chain(from_item.iter().map(|(_, sup)| *sup))
                        .any(|sup| wanted(sup) && sup.can_support(build.game, candidate.eff))
                };
                let totem = candidate.eff.has_base_flag("totem") || supported(&is_totem_support);
                let companionship = supported(&|sup| sup.id == "SupportCompanionship");
                let ally = if totem && candidate.eff.id == "VaalRejuvenationTotem" {
                    Some(Ally::VaalRejuvenationTotem)
                } else if totem {
                    Some(Ally::Totems)
                } else { ally_of(build.game, candidate.eff, companionship) };
                let Some(ally) = ally else {
                    continue;
                };
                let slot = ally as usize;
                if totem {
                    let wanted = redirects[Ally::Totems as usize] || redirects[Ally::VaalRejuvenationTotem as usize];
                    if build.game == Game::Poe1 && wanted {
                        let chosen = with_main_skill(build, index, active, group.weapon_set(weapon_set));
                        let life = compile(&chosen).map_or(0.0, |own| totem_life(&own, candidate.eff, skills, parser));
                        lives.life[slot] = lives.life[slot].max(life);
                    }
                    continue;
                }
                let only_one = build.game == Game::Poe1 && ally != Ally::Companion && lives.life[slot] > 0.0;
                if !redirects[slot] || configured[slot].is_some() || only_one {
                    continue;
                }
                let chosen = with_main_skill(build, index, active, group.weapon_set(weapon_set));
                let Some(summoner) = compile(&chosen) else {
                    continue;
                };
                let count = ally.limit().filter(|_| build.game == Game::Poe1).map_or(1.0, |limit| {
                    parser.named_multiplier(limit).and_then(|stat| summoner.ctx.stat_value_opt(stat)).unwrap_or(0.0)
                });
                let life = calculate(&summoner, &[], &mut NoopBreakdown).minion.map_or(0.0, |minion| minion.life) * count;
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
        let [nearest, rejuvenation] = [Ally::Totems, Ally::VaalRejuvenationTotem].map(|ally| ally as usize);
        lives.life[nearest] = lives.life[nearest].max(lives.life[rejuvenation]);
        lives.life[Ally::Mercenary as usize] = mercenary_life(build, tree, skills);
        for (life, chosen) in lives.life.iter_mut().zip(configured) {
            *life = chosen.unwrap_or(*life);
        }
        lives
    }
}

fn mercenary_life(build: &Build, tree: Option<&PassiveTree>, skills: &SkillDatabase) -> f64 {
    const MAX_LEVEL: u32 = 84;
    let per_level = skills.minions.get("Mercenary").and_then(|def| def.life_per_level).unwrap_or(0.0);
    let own_level = config_number(build, "mercenaryLevel").map_or(MAX_LEVEL, |level| level as u32).clamp(1, 100);
    let hidden = |stat: &str| {
        let stats = skills.mercenary_builds.get(config_choice(build, "mercenaryBuild")?)?;
        let [early, middle, late] = *stats.get(stat)?;
        let level = f64::from(own_level.max(config_number(build, "enemyLevel").map_or(68, |level| level as u32).min(68)).clamp(24, MAX_LEVEL));
        Some(if level > 68.0 { late.mul_add(level - 68.0, middle * (84.0 - level)) / 16.0 } else { middle.mul_add(level - 24.0, early * (68.0 - level)) / 44.0 }.floor())
    };
    let strength = hidden("base_strength").unwrap_or(0.0);
    let base = (per_level * f64::from(own_level)).floor() + (strength / 2.0).floor();
    let increased: f64 = tree
        .zip(build.active_spec_ref())
        .into_iter()
        .flat_map(|(tree, spec)| spec.allocated.iter().filter_map(|id| tree.node_by_id(*id)))
        .flat_map(|node| &node.stats)
        .filter_map(|line| line.strip_prefix("Your Mercenary and their Minions have ")?.strip_suffix("% increased maximum Life")?.parse::<f64>().ok())
        .sum::<f64>()
        + hidden("maximum_life_+%").unwrap_or(0.0);
    (base * (1.0 + increased / 100.0)).round()
}

fn totem_life(own: &CalcedBase, eff: &GrantedEffectDef, skills: &SkillDatabase, parser: &ModParser) -> f64 {
    let level = eff.levels.get(&own.skill.gem_level).map_or(1, |row| row.level_requirement.max(1));
    let base = skills.ally_life.get(level as usize - 1).copied().unwrap_or(0.0);
    let store = own.mod_db.overlay(&[]);
    let stat = parser.stats.totem_life;
    let scale = (1.0 + store.sum(ModType::Inc, stat, &own.ctx, &mut NoopBreakdown) / 100.0)
        * store.more(stat, &own.ctx, &mut NoopBreakdown);
    ((base * totem_life_factor(eff.totem_id)).floor() * scale).round()
}

fn totem_life_factor(totem_id: u32) -> f64 {
    match totem_id {
        16 => 7.44,
        23 => 2.4,
        4 | 6 | 7 | 8 | 13 | 15 | 17 | 20 | 21 => 1.2,
        _ => 1.0,
    }
}

fn ally_of(game: Game, eff: &GrantedEffectDef, companionship: bool) -> Option<Ally> {
    if eff.has_skill_type("MinionsAreUndamagable") {
        return None;
    }
    if game == Game::Poe2 {
        let spectre = eff.has_base_flag("spectre").then_some(Ally::Spectres);
        return eff.has_skill_type("Companion").then_some(Ally::Companion).or(spectre);
    }
    match eff.name.as_str() {
        "Summon Sentinel of Radiance" => Some(Ally::RadianceSentinel),
        "Summon Void Spawn" => Some(Ally::VoidSpawn),
        "Summon Stone Golem of Safeguarding" => Some(Ally::StoneGolem),
        _ if eff.id.starts_with("RaiseSpectre") => Some(Ally::Spectres),
        _ => companionship.then_some(Ally::Minion),
    }
}
