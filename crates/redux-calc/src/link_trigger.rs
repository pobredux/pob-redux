use redux_core::{Build, Game, Gem, SocketGroup};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::{EvalContext, ModDb, ModFlags, ModType, NoopBreakdown};

use crate::env::CalcedBase;
use crate::gem_level::GemRanker;
use crate::meta_trigger::with_main_skill;
use crate::pipeline::{calculate, SERVER_TICK_RATE};
use crate::skill_eval::{active_candidates, config_choice, config_number, is_swapped_out, ActiveCandidate};
use crate::skill_scope::{SkillScope, SupportGem};

const SERVER_TICK: f64 = 0.033;
const SIMULATED_USES: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum LinkKind {
    Channelling { interval: f64 },
    AttackCrit { chance: f64 },
    AttackHit,
    LinkedMelee,
    WandAttack,
    BowAttackMana { cost_multiple: f64 },
    Movement,
    AnySkill,
    AnyHit,
    Hex { overlaps: Option<f64> },
    Brand,
    Snipe,
    CooldownOnly,
}

const SNIPE_SUPPORT: &str = "ChannelledSnipeSupport";

pub(crate) struct SnipeUse {
    pub stages: f64,
    pub hit_more: f64,
    pub ailment_more: f64,
    pub is_snipe: bool,
    pub only_triggers: bool,
}

impl SnipeUse {
    pub(crate) fn resolve<'a>(
        ranker: &GemRanker<'a>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, group, .. } = *ranker;
        if build.game != Game::Poe1 {
            return None;
        }
        let snipe_support = |ranker: &GemRanker<'a>, gem: &Gem, eff: &GrantedEffectDef| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
            scope.supports.iter().find(|sup| sup.eff.id == SNIPE_SUPPORT).map(|sup| {
                skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level).0
            })
        };
        let is_snipe = eff.name == "Snipe";
        let stats = match is_snipe {
            true => {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level).0
            }
            false => snipe_support(ranker, gem, eff)?,
        };
        let groups = &build.active_skill_set_ref()?.groups;
        let (mut most, mut triggered) = (0.0f64, Vec::new());
        for group_near in groups.iter().filter(|other| other.enabled) {
            let near = GemRanker { group: group_near, ..*ranker };
            for candidate in &active_candidates(build, skills, group_near).0 {
                if candidate.eff.name == "Snipe" {
                    let rank = near.supported_rank(candidate.gem, candidate.eff, ctx, mod_db);
                    let (stats, _) = skills.eval_skill_stats(build.game, candidate.eff, rank.level, rank.quality, build.level);
                    most = most.max(stats.get("snipe_max_stacks").copied().unwrap_or(0.0));
                } else if group_near.slot == group.slot && snipe_support(&near, candidate.gem, candidate.eff).is_some() {
                    triggered.push(candidate.eff.id.as_str());
                }
            }
        }
        let stages = config_number(build, "configSnipeStages").unwrap_or(0.0).min(most);
        let position = triggered.iter().position(|id| *id == eff.id);
        if !is_snipe && position.is_none_or(|at| at as f64 >= stages) {
            return None;
        }
        let only_triggers = is_snipe && !triggered.is_empty();
        let more = |name: &str| if only_triggers { 0.0 } else { stats.get(name).copied().unwrap_or(0.0) * stages };
        Some(Self {
            stages,
            hit_more: more("snipe_triggered_skill_hit_damage_+%_final_per_stage"),
            ailment_more: more("snipe_triggered_skill_ailment_damage_+%_final_per_stage"),
            is_snipe,
            only_triggers,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkTrigger {
    kind: LinkKind,
    support: Option<String>,
    slot: Option<String>,
    group: usize,
    trigger_cooldown: f64,
    own_cooldown: f64,
    recovery: f64,
    fixed_cooldown: Option<f64>,
    ignores_ticks: bool,
    rotation: Vec<f64>,
    position: usize,
    rate_mult: f64,
    curse_cooldown: Option<f64>,
}

fn by_link(eff: &GrantedEffectDef, id: &str) -> bool {
    eff.id.replacen("Awakened", "", 1) == id
}

fn trigger_support<'s, 'a>(scope: &'s SkillScope<'a>) -> Option<&'s SupportGem<'a>> {
    scope.supports.iter().find(|sup| sup.eff.add_skill_types.iter().any(|ty| ty == "Triggered"))
}

fn up_to_tick(time: f64) -> f64 {
    (time * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE
}

// Follows PoB's loop step by step, float drift included, so the counts agree.
fn rotation_rate(cooldowns: &[f64], position: usize, source_rate: f64, chance: f64) -> f64 {
    let step = 1.0 / source_rate;
    let end = step * SIMULATED_USES;
    let mut ready_at = vec![0.0; cooldowns.len()];
    let mut used = vec![0.0; cooldowns.len()];
    let (mut turn, mut now) = (0, 0.0);
    while now < end {
        for offset in 0..cooldowns.len() {
            let skill = (turn + offset) % cooldowns.len();
            if ready_at[skill] <= now {
                used[skill] += 1.0;
                let ready = SERVER_TICK * (now / SERVER_TICK).floor() + cooldowns[skill];
                ready_at[skill] = SERVER_TICK * (ready / SERVER_TICK).ceil();
                break;
            }
        }
        turn = (turn + 1) % cooldowns.len();
        now += step;
    }
    let waited = step / chance.max(1e-9) * 100.0 - step;
    match used.get(position) {
        Some(&count) if count > 0.0 => 1.0 / (end / count + waited),
        _ => 0.0,
    }
}

impl LinkTrigger {
    pub(crate) fn by_attack_hits(group: usize, cooldown: f64, recovery: f64) -> Self {
        Self {
            kind: LinkKind::AttackHit,
            support: None,
            slot: None,
            group,
            trigger_cooldown: 0.0,
            own_cooldown: cooldown,
            recovery,
            fixed_cooldown: None,
            ignores_ticks: false,
            rotation: vec![cooldown / recovery],
            position: 0,
            rate_mult: 1.0,
            curse_cooldown: None,
        }
    }

    pub(crate) fn resolve<'a>(
        ranker: &GemRanker<'a>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, parser, group, .. } = *ranker;
        if build.game != Game::Poe1 {
            return None;
        }
        let s = parser.stats;
        let scope_of = |ranker: &GemRanker<'a>, gem: &Gem, eff: &GrantedEffectDef| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
            (rank, scope)
        };
        let (rank, scope) = scope_of(ranker, gem, eff);
        let (_, row) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
        let sup = trigger_support(&scope);
        let is = |id: &str| sup.is_some_and(|sup| by_link(sup.eff, id));
        let sup_row = sup.map(|sup| skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level));
        let sup_stat = |name: &str| sup_row.as_ref().and_then(|(stats, _)| stats.get(name)).copied();
        let groups = &build.active_skill_set_ref()?.groups;
        let same_slot = |other: &SocketGroup| other.enabled && other.slot == group.slot;
        let kind = match eff.id.as_str() {
            "DoomBlast" => LinkKind::Hex {
                overlaps: parser
                    .named_multiplier("CurseOverlaps")
                    .map(|stat| ctx.stat_value(stat))
                    .filter(|overlaps| *overlaps > 0.0),
            },
            "TempestShield" => LinkKind::CooldownOnly,
            "SupportBluntWeaponShockwave" | "TriggeredSupportVoidShockwave" => LinkKind::LinkedMelee,
            "RaiseSpiders" => LinkKind::AnyHit,
            _ if is("SupportCastWhileChannellingTriggered") => {
                let interval = groups.iter().filter(|g| same_slot(g)).find_map(|group| {
                    let ranker = GemRanker { group, ..*ranker };
                    let (actives, _) = active_candidates(build, skills, group);
                    actives.iter().filter(|c| c.eff.has_skill_type("Channel")).find_map(|c| {
                        let (_, scope) = scope_of(&ranker, c.gem, c.eff);
                        if trigger_support(&scope).is_some() {
                            return None;
                        }
                        scope.supports.iter().find_map(|sup| {
                            let (stats, _) =
                                skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level);
                            stats.get("cast_while_channelling_time_ms").map(|ms| ms / 1000.0)
                        })
                    })
                })?;
                LinkKind::Channelling { interval }
            }
            _ if is("SupportCastOnCritTriggered") => {
                let linked = groups.iter().filter(|g| same_slot(g)).flat_map(|group| &group.gems);
                let chance = linked.filter(|gem| gem.enabled).find_map(|gem| {
                    let own = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
                    skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).chain([own]).find_map(|eff| {
                        let rank = ranker.rank(gem, eff, ctx, mod_db);
                        let (stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                        stats.get("cast_linked_spells_on_attack_crit_%").copied()
                    })
                });
                LinkKind::AttackCrit { chance: chance.unwrap_or(100.0) }
            }
            _ if is("SupportMarkOnHit") => LinkKind::AttackHit,
            _ if is("SupportSpellslinger") => LinkKind::WandAttack,
            _ if is("SupportUniqueSuspendInTimeCanUse") => LinkKind::Movement,
            _ if is("SupportTriggerSpellOnSkillUse") => LinkKind::AnySkill,
            _ if is("SupportManaforgedArrows") => LinkKind::BowAttackMana {
                cost_multiple: sup_stat("support_manaforged_arrows_mana_cost_%_threshold").unwrap_or(0.0) / 100.0,
            },
            _ if ["SupportCastWhenStunned", "SupportCastOnDamageTaken", "SupportCastWhenDamageTaken", "SupportCastOnWardBreak"]
                .iter()
                .any(|id| is(id)) =>
            {
                LinkKind::CooldownOnly
            }
            _ if is("SupportBrandSupport") => LinkKind::Brand,
            _ if is(SNIPE_SUPPORT) && SnipeUse::resolve(ranker, gem, eff, ctx, mod_db).is_some() => LinkKind::Snipe,
            _ => return None,
        };
        let added_cast_time = |scope: &SkillScope<'_>, eff: &GrantedEffectDef| {
            if !scope.flag(mod_db, s.cast_time_adds_cooldown) {
                return 0.0;
            }
            eff.cast_time / ((scope.effect(mod_db, &[s.speed]) * 100.0 + 0.5).floor() / 100.0).max(0.01)
        };
        let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
        let row_cooldown = row.as_ref().and_then(|row| row.cooldown).unwrap_or(0.0);
        let fixed = |scope: &SkillScope<'_>| scope.fixed(mod_db, s.cooldown_recovery);
        let trigger_base = sup_row.as_ref().and_then(|(_, row)| row.as_ref()?.cooldown);
        let trigger_cooldown = trigger_base.unwrap_or(0.0) + added_cast_time(&scope, eff);
        let shared = match kind {
            LinkKind::Channelling { .. } | LinkKind::Brand => 0.0,
            _ => trigger_base.unwrap_or(row_cooldown),
        };
        let cycle = |scope: &SkillScope<'_>, own: f64, eff: &GrantedEffectDef| {
            let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
            let added = scope.sum(mod_db, ModType::Base, s.cooldown_recovery);
            let trigger = (shared + added_cast_time(scope, eff)) / recovery;
            fixed(scope).unwrap_or((own + added) / recovery).max(trigger)
        };
        let rotates = matches!(
            kind,
            LinkKind::Channelling { .. } | LinkKind::AttackCrit { .. } | LinkKind::Movement | LinkKind::Brand
        );
        let support = sup.filter(|_| rotates).map(|sup| sup.eff.id.clone());
        let (mut rotation, mut position) = (Vec::new(), 0);
        if let Some(id) = &support {
            for other in groups.iter().filter(|g| same_slot(g)) {
                let ranker = GemRanker { group: other, ..*ranker };
                let is_own = std::ptr::eq(other, group) || (other.gems.len(), &other.slot) == (group.gems.len(), &group.slot);
                let (actives, _) = active_candidates(build, skills, other);
                for c in &actives {
                    let (rank, scope) = scope_of(&ranker, c.gem, c.eff);
                    if trigger_support(&scope).is_none_or(|own| own.eff.id != *id) {
                        continue;
                    }
                    if is_own && c.eff.id == eff.id {
                        position = rotation.len();
                    }
                    let (_, row) = skills.eval_skill_stats(build.game, c.eff, rank.level, rank.quality, build.level);
                    rotation.push(cycle(&scope, row.and_then(|row| row.cooldown).unwrap_or(0.0), c.eff));
                }
            }
        }
        if rotation.is_empty() {
            rotation.push(cycle(&scope, row_cooldown, eff));
        }
        let stored = sup_row
            .as_ref()
            .and_then(|(_, row)| row.as_ref()?.stored_uses)
            .or(row.as_ref().and_then(|row| row.stored_uses))
            .unwrap_or(0.0);
        let bots = eff.is_spell() && mod_db.overlay(&[]).flag(s.have_trigger_bots, ctx);
        Some(Self {
            kind,
            support,
            slot: group.slot.clone(),
            group: build.main_group_index(),
            trigger_cooldown,
            own_cooldown: row_cooldown + scope.sum(mod_db, ModType::Base, s.cooldown_recovery),
            recovery,
            fixed_cooldown: fixed(&scope),
            ignores_ticks: matches!(kind, LinkKind::Hex { .. }) || stored > 1.0,
            rotation,
            position,
            rate_mult: if bots { 2.0 } else { 1.0 },
            curse_cooldown: (eff.id == "DoomBlast" && config_choice(build, "doomBlastSource").is_none_or(|by| by == "vixen"))
                .then(|| skills.effects.get("SupportUniqueCastCurseOnCurse")?.levels.get(&1)?.cooldown)
                .flatten()
                .map(|cooldown| cooldown / recovery / recovery),
        })
    }

    // None means PoB finds nothing that sets the trigger off and treats the skill as cast by hand.
    pub(crate) fn rate(
        &self,
        base: &CalcedBase,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
    ) -> Option<f64> {
        let settle = |time: f64, exact: bool| if exact { time } else { up_to_tick(time) };
        let cooldown = self.fixed_cooldown.map_or_else(
            || {
                let own = settle(self.own_cooldown / self.recovery, self.ignores_ticks);
                let trigger = settle(self.trigger_cooldown / self.recovery, self.kind == LinkKind::Brand);
                own.max(trigger)
            },
            up_to_tick,
        );
        let cap = if cooldown > 0.0 { 1.0 / cooldown } else { f64::INFINITY };
        let simulate = |rate: f64, chance: f64| rotation_rate(&self.rotation, self.position, rate, chance) * self.rate_mult;
        match self.kind {
            LinkKind::CooldownOnly => return cap.is_finite().then_some(cap),
            LinkKind::Channelling { interval } => return Some(simulate(1.0 / interval, 100.0)),
            _ => {}
        }
        let source = self.best_source(build, skills, compile)?;
        let mut rate = source.rate;
        let mut chance = 100.0;
        if let LinkKind::BowAttackMana { cost_multiple } = self.kind {
            let cost = calculate(base, &[], &mut NoopBreakdown).mana_cost;
            if cost > 0.0 {
                if source.mana_cost <= 0.0 {
                    return Some(0.0);
                }
                rate /= (cost * cost_multiple / source.mana_cost).ceil();
            }
        }
        if source.is_attack && self.counts_hits() {
            chance *= source.hit_chance / 100.0;
            if let LinkKind::AttackCrit { chance: on_crit } = self.kind {
                chance *= source.crit_chance / 100.0 * on_crit / 100.0;
            }
        }
        if rate <= 0.0 {
            return Some(0.0);
        }
        if self.ignores_ticks && self.support.is_none() {
            if let Some(cooldown) = self.curse_cooldown {
                rate = rotation_rate(&[cooldown], 0, rate, 100.0);
            }
            let overlaps = if let LinkKind::Hex { overlaps } = self.kind { overlaps.unwrap_or(1.0) } else { 1.0 };
            return Some((rate * overlaps).min(cap));
        }
        Some(simulate(rate, chance))
    }

    fn best_source(
        &self,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
    ) -> Option<TriggerSource> {
        let weapon_set = build.active_weapon_set();
        let groups = &build.active_skill_set_ref()?.groups;
        let mut best: Option<TriggerSource> = None;
        for (index, group) in groups.iter().enumerate().filter(|(_, group)| group.enabled) {
            let linked = matches!(self.kind, LinkKind::AttackCrit { .. } | LinkKind::LinkedMelee | LinkKind::Hex { .. } | LinkKind::Brand | LinkKind::Snipe
            );
            let swapped_out = group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, weapon_set));
            if swapped_out || (linked && group.slot != self.slot) {
                continue;
            }
            let (actives, _) = active_candidates(build, skills, group);
            for (active, candidate) in actives.iter().enumerate() {
                if index == self.group && active + 1 == group.main_active_skill as usize {
                    continue;
                }
                if candidate.is_triggered || !self.accepts(candidate) || (self.kind == LinkKind::AnySkill && group.source.is_some()) {
                    continue;
                }
                let Some(compiled) = compile(&with_main_skill(build, index, active, weapon_set)) else {
                    continue;
                };
                let skill = &compiled.skill;
                if skill.is_triggered || skill.link_trigger.is_some() {
                    continue;
                }
                let weapon = match self.kind {
                    LinkKind::WandAttack => ModFlags::WAND,
                    LinkKind::BowAttackMana { .. } => ModFlags::BOW,
                    _ => ModFlags::empty(),
                };
                if !skill.flags.contains(weapon) {
                    continue;
                }
                let out = calculate(&compiled, &[], &mut NoopBreakdown);
                let halved = self.kind == LinkKind::AnySkill
                    && skill.is_attack
                    && skill.off_hand.is_some()
                    && !skill.hits_with_both_weapons;
                let speed = out.hit_source.hit_speed;
                let placed = self.kind == LinkKind::AnySkill
                    && ["totem", "golem", "banner", "ballista"].iter().any(|flag| candidate.eff.has_base_flag(flag));
                if best.as_ref().is_none_or(|top| speed > top.speed) {
                    best = Some(TriggerSource {
                        speed,
                        rate: speed / if halved { 2.0 } else { 1.0 },
                        halved,
                        is_attack: skill.is_attack,
                        mana_cost: out.mana_cost,
                        hit_chance: out.hit_chance,
                        crit_chance: out.crit_chance,
                    });
                }
                if let Some(top) = best.as_mut().filter(|_| placed) {
                    let speed = 1.0 / (candidate.eff.cast_time + skill.cooldown).max(0.05);
                    top.speed = speed;
                    top.rate = speed / if top.halved { 2.0 } else { 1.0 };
                }
            }
        }
        best
    }

    fn counts_hits(&self) -> bool {
        matches!(
            self.kind,
            LinkKind::AttackCrit { .. } | LinkKind::AttackHit | LinkKind::LinkedMelee | LinkKind::AnyHit
        )
    }

    fn accepts(&self, candidate: &ActiveCandidate<'_>) -> bool {
        let eff = candidate.eff;
        if ["Triggered", "InbuiltTrigger", "OtherThingUsesSkill"].iter().any(|ty| eff.has_skill_type(ty)) {
            return false;
        }
        let is = |ty: &str| eff.has_skill_type(ty);
        match self.kind {
            LinkKind::AttackCrit { .. } | LinkKind::AttackHit | LinkKind::BowAttackMana { .. } => is("Attack"),
            LinkKind::LinkedMelee => is("Melee"),
            LinkKind::WandAttack => is("Attack") && is("Projectile"),
            LinkKind::Movement => is("Movement") && is("Attack"),
            LinkKind::AnySkill => (is("Damage") || is("Attack") || is("Spell")) && !eff.has_base_flag("aura"),
            LinkKind::AnyHit => is("Damage") || is("Attack"),
            LinkKind::Hex { .. } => is("Hex"),
            LinkKind::Brand => eff.name == "Arcanist Brand",
            LinkKind::Snipe => eff.name == "Snipe",
            LinkKind::Channelling { .. } | LinkKind::CooldownOnly => false,
        }
    }
}

struct TriggerSource {
    speed: f64,
    rate: f64,
    halved: bool,
    is_attack: bool,
    mana_cost: f64,
    hit_chance: f64,
    crit_chance: f64,
}
