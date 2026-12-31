use redux_core::{Build, Game, Gem};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::{EvalContext, ModDb, ModFlags, ModType, NoopBreakdown};

use crate::env::CalcedBase;
use crate::gem_level::GemRanker;
use crate::meta_trigger::{is_triggered_group, picked_sources, with_main_skill};
use crate::output::CalcOutput;
use crate::pipeline::{calculate, SERVER_TICK_RATE};
use crate::skill_eval::{active_candidates, config_choice};
use crate::skill_scope::SkillScope;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum BestBy {
    #[default]
    Speed,
    Crits,
    ElementalCrits,
    Poison,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum SourceKind {
    #[default]
    Any,
    Spell,
    Attack,
    MeleeAttack,
    ProjectileAttack,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rule {
    best_by: BestBy,
    source: SourceKind,
    on_use: bool,
    from_support: bool,
    by_triggered: bool,
    chance_from_mods: bool,
    on_curse_end: bool,
    has_own_rate: bool,
}

const PLAGUE_BEARER: &str = "PlagueBearerNovaPlayer";
const ELEMENTAL_EXPRESSION: &str = "ElementalExpressionTriggeredPlayer";
const ELEMENTAL_STORM: &str = "ElementalStormPlayer";

fn rule_for(id: &str) -> Option<Rule> {
    let any = Rule { by_triggered: true, ..Rule::default() };
    let crits = Rule { best_by: BestBy::Crits, ..any };
    let supported = Rule { from_support: true, ..any };
    let supported_use = Rule { on_use: true, ..supported };
    let supported_chance = Rule { chance_from_mods: true, ..supported };
    Some(match id {
        ELEMENTAL_EXPRESSION => Rule { source: SourceKind::MeleeAttack, ..crits },
        ELEMENTAL_STORM => Rule { best_by: BestBy::ElementalCrits, source: SourceKind::Spell, ..any },
        PLAGUE_BEARER => Rule { best_by: BestBy::Poison, by_triggered: false, ..any },
        "HollowResonancePlayer" | "UniqueBreachLightningBoltPlayer" => crits,
        "RainOfBladesTriggeredPlayer" => Rule { source: SourceKind::ProjectileAttack, ..any },
        "UniqueDuskVigilTriggeredBlazingClusterPlayer" => Rule { source: SourceKind::Spell, on_use: true, ..any },
        "UniqueEarthboundTriggeredSparkPlayer" => Rule { chance_from_mods: true, ..any },
        "TriggeredManaFlarePlayer" => {
            Rule { best_by: BestBy::Crits, source: SourceKind::Spell, by_triggered: false, ..supported }
        }
        "TriggeredManaFlareAttackPlayer" => {
            Rule { best_by: BestBy::Crits, source: SourceKind::Attack, by_triggered: false, ..supported }
        }
        "TriggeredBloodNovaPlayer" => Rule { source: SourceKind::Attack, ..supported },
        "ChaosFrogExplosionPlayer" => Rule { by_triggered: false, has_own_rate: true, ..supported_use },
        "DoomBlastPlayer" => Rule { by_triggered: false, ..supported_use },
        "DoomBlastPlayerTwo" => Rule { by_triggered: false, on_curse_end: true, ..supported_use },
        "TriggeredDecayingHexPlayer"
        | "TriggeredCorruptingCryPlayer"
        | "TriggeredCorruptingCryTwoPlayer"
        | "TriggeredCorruptingCryThreePlayer"
        | "TriggeredBrambleslamPlayer"
        | "TriggeredCraterPlayer" => supported_use,
        "TriggeredFieryDeathPlayer"
        | "TriggeredLightningDetonateDeadPlayer"
        | "TriggeredSupportFrozenSpiteIceFragmentPlayer"
        | "TriggeredBoneShrapnelPlayer" => supported_chance,
        "TriggeredVolcanicEruptionPlayer" => Rule { by_triggered: false, ..supported_chance },
        "TriggeredFanTheFlamesPlayer" | "TriggeredFanTheFlamesPlayerTwo" => {
            Rule { source: SourceKind::Attack, ..supported_chance }
        }
        "TriggeredFanTheFlamesSpellPlayer" | "TriggeredFanTheFlamesSpellPlayerTwo" => {
            Rule { source: SourceKind::Spell, ..supported_chance }
        }
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventTrigger {
    rule: Rule,
    granting_support: Option<(String, String)>,
    ground_curse: bool,
    cooldown: f64,
    ignores_ticks: bool,
    chance: Option<f64>,
    needs_crit: bool,
    attribute: Option<usize>,
    curse_end: Option<String>,
    curse_overlaps: f64,
}

fn ignited_trigger_chance(support: &GrantedEffectDef) -> f64 {
    if support.stats.iter().any(|stat| stat == "support_fan_the_flames_trigger_explosion_on_hit_vs_ignited_enemies") {
        return 100.0;
    }
    let fiery_death = support.constant_stats.iter().find(|(stat, _)| stat == "chance_to_trigger_fiery_death_on_ignited_enemy_death_%");
    fiery_death.map_or(0.0, |(_, chance)| *chance)
}

struct Source {
    score: f64,
    out: CalcOutput,
    chance: f64,
    curse_duration: f64,
}

impl EventTrigger {
    pub(crate) fn resolve(
        ranker: &GemRanker<'_>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, parser, group, .. } = *ranker;
        let rule = rule_for(&eff.id).filter(|_| build.game == Game::Poe2)?;
        let s = parser.stats;
        let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
        let (_, row) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
        let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
        let exact = scope.cooldown(mod_db, row.as_ref().and_then(|row| row.cooldown).unwrap_or(0.0), s.cooldown_recovery);
        let ignores_ticks = row.and_then(|row| row.stored_uses).unwrap_or(0.0) > 1.0
            || scope.sum(mod_db, ModType::Base, s.additional_cooldown_uses) > 0.0;
        let grants = |support: &GrantedEffectDef, gem: &Gem| {
            matches!(
                (support.id.as_str(), eff.id.as_str()),
                ("SupportImpendingDoomPlayer", "DoomBlastPlayer") | ("SupportImpendingDoomTwoPlayer", "DoomBlastPlayerTwo")
            ) || skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &support.id).any(|own| own.id == eff.id)
        };
        let (_, supports) = active_candidates(build, skills, group);
        let ignited = ctx.condition(parser.conds.enemy_ignited);
        let granted_chance = supports
            .iter()
            .filter(|(gem, support)| ignited && rule.from_support && grants(support, gem))
            .map(|(_, support)| ignited_trigger_chance(support))
            .sum::<f64>();
        let ground_curse = supports
            .iter()
            .any(|(_, support)| support.stats.iter().any(|stat| stat == "curse_apply_as_curse_zone"));
        let granting_support = supports
            .into_iter()
            .find(|(gem, support)| rule.from_support && grants(support, gem))
            .map(|(gem, support)| (gem.gem_id.clone(), support.id.clone()));
        Some(Self {
            rule,
            granting_support,
            ground_curse,
            cooldown: if ignores_ticks { exact } else { (exact * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE },
            ignores_ticks,
            chance: rule.chance_from_mods.then(|| scope.sum(mod_db, ModType::Base, s.trigger_chance) + granted_chance),
            needs_crit: match eff.id.as_str() {
                ELEMENTAL_EXPRESSION | ELEMENTAL_STORM => scope.flag(mod_db, parser.extra_stat(&format!("TriggerOnCrit:{}", eff.id))),
                _ => rule.best_by != BestBy::Speed,
            },
            attribute: (eff.id == ELEMENTAL_EXPRESSION)
                .then(|| gem.stat_sets.iter().find(|(set_of, _)| *set_of == eff.id).map_or(eff.default_stat_set() as usize, |(_, index)| *index as usize)),
            curse_end: rule.on_curse_end.then(|| config_choice(build, "doomBlastSource").unwrap_or("expiration").to_string()),
            curse_overlaps: parser.named_multiplier("CurseOverlaps").map_or(1.0, |stat| ctx.stat_value(stat)).max(1.0),
        })
    }

    // None means PoB finds no source and treats the skill as cast by hand.
    pub(crate) fn rate(
        &self,
        base: &CalcedBase,
        build: &Build,
        skills: &SkillDatabase,
        waiting: &[(usize, usize)],
        compile: impl Fn(&Build) -> Option<CalcedBase>,
        sources: &mut Vec<String>,
    ) -> Option<f64> {
        let source = self.best_source(build, skills, waiting, compile, sources);
        if self.releases_stored_poison() {
            let store = base.mod_db.overlay(&[]);
            let kept = store.sum(ModType::Base, base.stats.plague_bearer_storage_rate, &base.ctx, &mut NoopBreakdown) / 100.0;
            let stored = source.map_or(0.0, |source| source.score * kept);
            let uses = calculate(base, &[], &mut NoopBreakdown).speed;
            return Some(uses.min(stored / self.poison_capacity(base).max(1.0)));
        }
        let source = source.filter(|_| !self.rule.has_own_rate)?;
        let events = if self.rule.on_use { source.out.speed } else { source.out.hit_source.hit_speed };
        let events = if self.ground_curse { events } else { self.curse_ends(events, source.curse_duration) };
        let chance = source.chance * self.chance.unwrap_or(100.0) / 100.0;
        if events <= 0.0 || chance <= 0.0 {
            return Some(0.0);
        }
        let rate = if self.ignores_ticks {
            let cap = if self.cooldown > 0.0 { 1.0 / self.cooldown } else { f64::INFINITY };
            cap.min(events * chance / 100.0)
        } else {
            let interval = 1.0 / events;
            let events_per_cooldown = (self.cooldown / interval - 1e-9).ceil().max(1.0);
            1.0 / ((events_per_cooldown - 1.0) * interval + interval / chance * 100.0)
        };
        Some(rate * self.attribute.map_or(1.0, |part| attribute_share(base, part)))
    }

    pub(crate) fn releases_stored_poison(&self) -> bool {
        self.rule.best_by == BestBy::Poison
    }

    pub(crate) fn poison_capacity(&self, base: &CalcedBase) -> f64 {
        base.mod_db.overlay(&[]).sum(ModType::Base, base.stats.plague_bearer_capacity, &base.ctx, &mut NoopBreakdown)
    }

    fn curse_ends(&self, casts: f64, duration: f64) -> f64 {
        match self.curse_end.as_deref() {
            Some("expiration") if duration > 0.0 && 1.0 / duration < casts => 1.0 / duration,
            Some("expiration" | "replacement") => casts * self.curse_overlaps,
            _ => casts,
        }
    }

    fn best_source(
        &self,
        build: &Build,
        skills: &SkillDatabase,
        waiting: &[(usize, usize)],
        compile: impl Fn(&Build) -> Option<CalcedBase>,
        sources: &mut Vec<String>,
    ) -> Option<Source> {
        let weapon_set = build.active_weapon_set();
        let groups = &build.active_skill_set_ref()?.groups;
        let mut found: Vec<(&str, Option<Source>)> = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            if !group.enabled
                || !self.rule.by_triggered && is_triggered_group(group)
                || build.group_weapon_set(Some(group)) != weapon_set
                || (self.rule.from_support && index != build.main_group_index())
            {
                continue;
            }
            let (actives, _) = active_candidates(build, skills, group);
            for (active, candidate) in actives.iter().enumerate() {
                if waiting.contains(&(index, active))
                    || (candidate.is_triggered && !self.rule.by_triggered)
                    || !self.accepts(candidate.eff)
                    || !self.supports(build.game, skills, candidate.gem, candidate.eff)
                {
                    continue;
                }
                let Some(compiled) = compile(&with_main_skill(build, index, active, build.group_weapon_set(None))) else {
                    continue;
                };
                if self.can_be_triggered_by(&compiled) {
                    found.push((&candidate.eff.id, self.measure(&compiled, candidate.eff)));
                }
            }
        }
        let mut best: Option<Source> = None;
        for own in picked_sources(build, found, sources) {
            if best.as_ref().is_none_or(|top| own.score > top.score) {
                best = Some(own);
            }
        }
        best
    }

    fn supports(&self, game: Game, skills: &SkillDatabase, gem: &Gem, eff: &GrantedEffectDef) -> bool {
        if !self.rule.from_support {
            return true;
        }
        self.granting_support.as_ref().is_some_and(|(gem_id, support)| {
            gem.gem_id != *gem_id && skills.effects.get(support).is_some_and(|support| support.can_support(game, eff))
        })
    }

    fn accepts(&self, eff: &GrantedEffectDef) -> bool {
        let is = |ty: &str| eff.has_skill_type(ty);
        if is("OtherThingUsesSkill") || is("UsedByProxy") {
            return false;
        }
        if !self.rule.by_triggered && (is("Triggered") || is("InbuiltTrigger")) {
            return false;
        }
        match self.rule.source {
            SourceKind::Any => true,
            SourceKind::Spell => is("Spell"),
            SourceKind::Attack => is("Attack"),
            SourceKind::MeleeAttack => is("Melee") && is("Attack"),
            SourceKind::ProjectileAttack => is("Projectile") && is("Attack"),
        }
    }

    fn can_be_triggered_by(&self, source: &CalcedBase) -> bool {
        let skill = &source.skill;
        let by_hand = !skill.flags.intersects(ModFlags::TOTEM | ModFlags::TRAP | ModFlags::MINE);
        if !by_hand || skill.is_minion || skill.unusable || (skill.is_triggered && !self.rule.by_triggered) {
            return false;
        }
        let poisons_without_hit = self.releases_stored_poison() && !skill.deals_no_damage;
        self.rule.on_use || !skill.no_hit_damage || skill.hits_for_nothing || poisons_without_hit
    }

    fn measure(&self, source: &CalcedBase, eff: &GrantedEffectDef) -> Option<Source> {
        let skill = &source.skill;
        let mut out = calculate(source, &[], &mut NoopBreakdown);
        if eff.cast_time == 0.0 && skill.trigger_rate.is_none() {
            out.speed = 0.0;
            out.hit_source.hit_speed = if skill.hit_interval > 0.0 { out.hit_source.hit_speed } else { 0.0 };
        }
        let hit_speed = out.hit_source.hit_speed;
        let elemental: f64 = out.hit_by_type[1..4].iter().sum();
        let score = match self.rule.best_by {
            BestBy::Speed => hit_speed,
            BestBy::ElementalCrits if elemental <= 0.0 => return None,
            BestBy::Poison => out.hit_source.poison_unmitigated,
            BestBy::Crits | BestBy::ElementalCrits => hit_speed * out.crit_chance,
        };
        let chance = if self.rule.on_use || !(self.needs_crit || skill.is_attack) {
            100.0
        } else {
            let one = if self.needs_crit { out.crit_chance } else { out.hit_chance };
            let both = skill.hits_with_both_weapons && skill.off_hand.is_some();
            if both { 100.0 - (100.0 - one).powi(2) / 100.0 } else { one }
        };
        let store = source.mod_db.overlay(&[]);
        let curse_duration = skill.base_duration
            * (1.0 + store.sum(ModType::Inc, source.stats.duration, &source.ctx, &mut NoopBreakdown) / 100.0).max(0.0)
            * store.more(source.stats.duration, &source.ctx, &mut NoopBreakdown);
        Some(Source { score, out, chance, curse_duration })
    }
}

fn attribute_share(base: &CalcedBase, part: usize) -> f64 {
    let out = calculate(base, &[], &mut NoopBreakdown);
    let own = match part {
        2 => out.str_stat,
        3 => out.int_stat,
        4 => out.dex_stat,
        _ => return 1.0,
    };
    let total = out.str_stat + out.dex_stat + out.int_stat;
    if total > 0.0 { own / total } else { 1.0 / 3.0 }
}
