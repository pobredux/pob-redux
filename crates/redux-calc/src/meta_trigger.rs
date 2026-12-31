use std::collections::VecDeque;

use redux_core::Build;
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::{CondId, EvalContext, ModDb, ModType, NoopBreakdown, StatId};

use crate::env::CalcedBase;
use crate::gem_level::GemRanker;
use crate::output::HitSource;
use crate::pipeline::{calculate, SERVER_TICK_RATE};
use crate::skill_eval::active_candidates;
use crate::skill_scope::SkillScope;

const UNIQUE_MONSTER_POWER: f64 = 20.0;
const FREEZE_SECONDS: f64 = 4.0;
const FREEZE_PENALTY: f64 = 5.0;
const FREEZE_PENALTY_SECONDS: f64 = 14.0;
const DODGE_ROLL_METRES: f64 = 4.6;
const DODGE_ROLL_SECONDS: f64 = 1.0;
const ENERGY_COST_STAT: &str = "generic_ongoing_trigger_1_maximum_energy_per_Xms_total_cast_time";

#[derive(Clone, Copy, Debug, PartialEq)]
enum EnergyEvent {
    Crit(f64),
    MeleeHit(f64),
    Ailment { shock: f64, ignite: f64, freeze: f64 },
    Block(f64),
    Cast { per_second: f64 },
    DodgeRoll { per_metre: f64, rolled_recently: Option<CondId>, cannot_roll: Option<StatId> },
    CharmCharge { energy: f64, used_per_second: Option<StatId> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Invocation {
    capacity: f64,
    cooldown: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetaTrigger {
    event: EnergyEvent,
    energy_mult: f64,
    max_energy: f64,
    skill_costs: Vec<f64>,
    refund_chance: f64,
    half_cost_chance: f64,
    invocation: Option<Invocation>,
}

impl MetaTrigger {
    pub(crate) fn resolve(
        ranker: &GemRanker<'_>,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, parser, group, .. } = *ranker;
        let s = parser.stats;
        let (actives, _) = active_candidates(build, skills, group);
        let scope_of = |gem, eff: &GrantedEffectDef| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            (SkillScope::new(ranker, gem, eff, rank, ctx, mod_db), rank)
        };
        let meta = actives.iter().find(|c| c.eff.has_skill_type("Meta") && !c.eff.has_base_flag("totem"))?;
        let (scope, rank) = scope_of(meta.gem, meta.eff);
        let (stats, row) = skills.eval_skill_stats(build.game, meta.eff, rank.level, rank.quality, build.level);
        let centi = |name: &str| stats.get(name).map(|v| v / 100.0);
        let per_ailment = |ailment: &str| {
            [format!("cast_on_{ailment}"), "elemental_invocation".to_string()]
                .iter()
                .find_map(|meta| centi(&format!("{meta}_gain_X_centienergy_per_monster_power_on_{ailment}")))
        };
        let event = if let Some(energy) = centi("cast_on_crit_gain_X_centienergy_per_monster_power_on_crit") {
            EnergyEvent::Crit(energy)
        } else if let Some(energy) = centi("cast_fire_spell_on_hit_gain_X_centienergy_per_monster_power_on_hit")
            .or_else(|| centi("cast_lightning_spell_on_hit_gain_X_centienergy_per_monster_power_on_hit"))
        {
            EnergyEvent::MeleeHit(energy)
        } else if let Some(energy) = centi("cast_on_block_gain_X_centienergy_on_block") {
            EnergyEvent::Block(energy)
        } else if let Some(&energy) = stats.get("spellslinger_invocation_gain_X_centienergy_per_10ms_base_cast_time") {
            EnergyEvent::Cast { per_second: energy }
        } else if let Some(per_metre) =
            centi("cast_on_dodge_roll_gain_X_centienergy_per_unit_travelled_while_dodge_rolling")
        {
            EnergyEvent::DodgeRoll {
                per_metre,
                rolled_recently: parser.cond_id("DodgeRolledRecently"),
                cannot_roll: parser.condition_flag("Condition:CannotDodgeRoll"),
            }
        } else if let Some(energy) =
            centi("cast_on_using_charm_gain_X_centienergy_per_charm_charge_used_on_using_charm")
        {
            EnergyEvent::CharmCharge {
                energy,
                used_per_second: parser.named_multiplier("CharmChargesUsedPerSecond"),
            }
        } else {
            EnergyEvent::Ailment {
                shock: per_ailment("shock")?,
                ignite: per_ailment("ignite")?,
                freeze: per_ailment("freeze")?,
            }
        };
        let skill_costs: Vec<f64> = actives
            .iter()
            .filter(|c| !c.eff.has_skill_type("Meta"))
            .filter_map(|c| {
                let (scope, _) = scope_of(c.gem, c.eff);
                let ms_per_energy = scope.supports.iter().find_map(|sup| {
                    sup.eff.constant_stats.iter().find(|(name, _)| name == ENERGY_COST_STAT).map(|(_, v)| *v)
                })?;
                let added = scope.sum(mod_db, ModType::Base, s.total_cast_time);
                Some((c.eff.cast_time + added * 2.0) * 1000.0 / ms_per_energy)
            })
            .collect();
        let max_energy: f64 = skill_costs.iter().sum();
        let invocation = meta.eff.has_skill_type("Invocation").then(|| Invocation {
            capacity: (stats.get("generic_ongoing_trigger_maximum_energy").copied().unwrap_or(0.0)
                * scope.effect(mod_db, &[s.maximum_energy]))
            .round(),
            cooldown: {
                let base = row.as_ref().and_then(|r| r.cooldown).unwrap_or(0.0);
                let recovered = if base > 0.0 { scope.cooldown(mod_db, base, s.cooldown_recovery) } else { 0.0 };
                (recovered * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE
            },
        });
        if max_energy <= 0.0 || invocation.is_some_and(|i| max_energy > i.capacity) {
            return None;
        }
        let chance = |stat| scope.sum(mod_db, ModType::Base, stat).min(100.0) / 100.0;
        Some(Self {
            event,
            energy_mult: scope.effect(mod_db, &[s.energy_generated]),
            max_energy,
            skill_costs,
            refund_chance: chance(s.energy_refund_chance),
            half_cost_chance: chance(s.energy_consume_half_chance),
            invocation,
        })
    }

    // None means PoB finds nothing that generates Energy and treats the skill as cast by hand.
    pub(crate) fn rate(
        &self,
        base: &CalcedBase,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
        sources: &mut Vec<String>,
    ) -> Option<f64> {
        let (energy, events_per_second) = match self.event {
            EnergyEvent::Block(energy) => {
                let out = calculate(base, &[], &mut NoopBreakdown);
                (self.gained(energy, 1.0), out.blocks_per_second)
            }
            EnergyEvent::DodgeRoll { per_metre, rolled_recently, cannot_roll } => {
                (self.gained(per_metre, 1.0), metres_rolled_per_second(base, rolled_recently, cannot_roll))
            }
            EnergyEvent::CharmCharge { energy, used_per_second } => {
                (self.gained(energy, 1.0), used_per_second.map_or(0.0, |stat| base.ctx.stat_value(stat)))
            }
            _ => self.best_source(build, skills, compile, sources)?,
        };
        if energy * events_per_second <= 0.0 {
            let from_skills = !matches!(
                self.event,
                EnergyEvent::Block(_) | EnergyEvent::DodgeRoll { .. } | EnergyEvent::CharmCharge { .. }
            );
            return from_skills.then_some(0.0);
        }
        let keeps_excess = self.invocation.is_some();
        let (mut events, mut average_cost) = (0.0, 0.0);
        for (saved, chance) in self.savings() {
            let needed = (self.max_energy - saved) / energy;
            events += chance * if keeps_excess { needed } else { (needed - 1e-9).ceil() };
            average_cost += chance * (self.max_energy - saved);
        }
        let rate = events_per_second / events;
        Some(match self.invocation {
            Some(i) if i.cooldown > 0.0 => rate.min((i.capacity / average_cost + 1e-9).floor() / i.cooldown),
            _ => rate,
        })
    }

    fn gained(&self, energy: f64, source_more: f64) -> f64 {
        (energy * self.energy_mult * source_more * 100.0 + 1e-9).floor() / 100.0
    }

    fn savings(&self) -> Vec<(f64, f64)> {
        let (half, refund) = (self.half_cost_chance, self.refund_chance);
        self.skill_costs.iter().fold(vec![(0.0, 1.0)], |outcomes, cost| {
            let options = [
                (0.0, (1.0 - half) * (1.0 - refund)),
                (cost / 2.0, half * (1.0 - refund) + (1.0 - half) * refund),
                (cost * 0.75, half * refund),
            ];
            outcomes
                .iter()
                .flat_map(|&(saved, chance)| options.map(|(more, odds)| (saved + more, chance * odds)))
                .filter(|&(_, chance)| chance > 0.0)
                .collect()
        })
    }

    fn accepts(&self, eff: &GrantedEffectDef) -> bool {
        let used_by_player = !["Triggered", "InbuiltTrigger", "Meta", "OtherThingUsesSkill", "UsedByProxy"]
            .iter()
            .any(|ty| eff.has_skill_type(ty));
        used_by_player
            && match self.event {
                EnergyEvent::Cast { .. } => {
                    eff.has_skill_type("Spell")
                        && (!eff.has_skill_type("Persistent") || eff.has_skill_type("PersistentShowsCastTime"))
                }
                EnergyEvent::MeleeHit(_) => eff.has_skill_type("Melee") && eff.has_skill_type("Attack"),
                _ => true,
            }
    }

    fn best_source(
        &self,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
        sources: &mut Vec<String>,
    ) -> Option<(f64, f64)> {
        let weapon_set = build.active_weapon_set();
        let groups = &build.active_skill_set_ref()?.groups;
        let mut found: Vec<(&str, Option<ScoredEnergy>)> = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            if !group.enabled || is_triggered_group(group) || build.group_weapon_set(Some(group)) != weapon_set {
                continue;
            }
            let (actives, _) = active_candidates(build, skills, group);
            for (active, candidate) in actives.iter().enumerate() {
                if candidate.is_triggered || !self.accepts(candidate.eff) {
                    continue;
                }
                let Some(source) = compile(&with_main_skill(build, index, active, build.group_weapon_set(None))) else {
                    continue;
                };
                if !self.can_be_triggered_by(&source) {
                    continue;
                }
                let scored = self.source_energy(&source).filter(|_| candidate.eff.cast_time > 0.0).map(|(energy, rate)| {
                    let score = match self.event {
                        EnergyEvent::Cast { .. } => energy * rate,
                        _ if energy > 0.0 => rate / (self.max_energy / energy - 1e-9).ceil(),
                        _ => 0.0,
                    };
                    (score, (energy, rate))
                });
                found.push((&candidate.eff.id, scored));
            }
        }
        let scored = picked_sources(build, found, sources);
        let mut best: Option<ScoredEnergy> = None;
        for (score, own) in scored {
            if best.is_none_or(|(top, _)| score > top) {
                best = Some((score, own));
            }
        }
        best.map(|(_, own)| own)
    }

    fn can_be_triggered_by(&self, source: &CalcedBase) -> bool {
        let skill = &source.skill;
        let placed = redux_mods::ModFlags::TOTEM | redux_mods::ModFlags::TRAP | redux_mods::ModFlags::MINE;
        let hits = !skill.no_hit_damage || skill.hits_for_nothing;
        !skill.is_triggered && !skill.is_minion && !skill.flags.intersects(placed) && (hits || matches!(self.event, EnergyEvent::Cast { .. }))
    }

    fn source_energy(&self, source: &CalcedBase) -> Option<(f64, f64)> {
        let skill = &source.skill;
        let out = calculate(source, &[], &mut NoopBreakdown);
        let hit = &out.hit_source;
        if let EnergyEvent::Cast { per_second } = self.event {
            return Some((self.gained(per_second / skill.base_speed.max(1e-9), 1.0), out.speed));
        }
        if hit.combined_damage <= 0.0 {
            return None;
        }
        let power = UNIQUE_MONSTER_POWER;
        let award_cap = self.invocation.map_or(f64::INFINITY, |i| {
            let mult = self.energy_mult * hit.energy_more;
            if mult > 0.0 { i.capacity / mult } else { f64::INFINITY }
        });
        let from_damage = |per_power: f64, damage: f64| {
            (per_power * power * damage / hit.ailment_threshold).min(power).min(award_cap)
        };
        let (energy, rate) = match self.event {
            EnergyEvent::Crit(per_power) => {
                (from_damage(per_power, hit.crit_damage), hit.uses_per_second * out.crit_chance / 100.0)
            }
            EnergyEvent::MeleeHit(per_power) => {
                (from_damage(per_power, hit.combined_damage), hit.uses_per_second * out.hit_chance / 100.0)
            }
            EnergyEvent::Ailment { shock, ignite, freeze } => {
                let hits = hit.uses_per_second * out.hit_chance / 100.0;
                let gains = [
                    (hits * hit.shock_chance, (shock * power).min(award_cap)),
                    (hits * hit.ignite_chance, from_damage(ignite, hit.ignite_damage)),
                    (freezes_per_second(hits, hit), (freeze * power).min(award_cap)),
                ];
                let rate: f64 = gains.iter().map(|(rate, _)| rate).sum();
                if rate <= 0.0 {
                    return None;
                }
                (gains.iter().map(|(rate, energy)| rate * energy).sum::<f64>() / rate, rate)
            }
            EnergyEvent::Block(_)
            | EnergyEvent::Cast { .. }
            | EnergyEvent::DodgeRoll { .. }
            | EnergyEvent::CharmCharge { .. } => return None,
        };
        Some((self.gained(energy, hit.energy_more), rate))
    }
}

/// How good a source is, with the energy of one use and the uses per second.
type ScoredEnergy = (f64, (f64, f64));

/// The groups PoB makes for explosions and Thorns, whose skills the player never uses.
pub(crate) fn is_triggered_group(group: &redux_core::SocketGroup) -> bool {
    matches!(group.source.as_deref(), Some("Explode" | "Thorns"))
}

/// Names every skill that can trigger the main one, and keeps the one its group asks for when that is among them.
pub(crate) fn picked_sources<T>(build: &Build, found: Vec<(&str, Option<T>)>, names: &mut Vec<String>) -> Vec<T> {
    for (id, _) in &found {
        if !names.iter().any(|name| name == id) {
            names.push(id.to_string());
        }
    }
    let group = build.active_skill_set_ref().and_then(|set| set.groups.get(build.main_group_index()));
    let picked = group.and_then(|group| group.unread.attrs.iter().find(|(name, _)| name == "triggerSource")).map(|(_, id)| id.as_str());
    let picked = picked.filter(|picked| found.iter().any(|(id, _)| id == picked));
    found.into_iter().filter(|(id, _)| picked.is_none_or(|picked| picked == *id)).filter_map(|(_, own)| own).collect()
}

fn metres_rolled_per_second(base: &CalcedBase, rolled_recently: Option<CondId>, cannot_roll: Option<StatId>) -> f64 {
    let out = calculate(base, &[], &mut NoopBreakdown);
    let s = &base.stats;
    let store = base.mod_db.overlay(&[]);
    let mut ctx = base.ctx.clone();
    if let Some(cond) = rolled_recently {
        ctx.set_condition(cond, true);
    }
    let scale = |stat| (1.0 + store.sum(ModType::Inc, stat, &ctx, &mut NoopBreakdown) / 100.0) * store.more(stat, &ctx, &mut NoopBreakdown);
    let value = |stat, own: f64| (own + store.sum(ModType::Base, stat, &ctx, &mut NoopBreakdown)) * scale(stat);
    let roll_speed = scale(s.dodge_roll_speed) * out.movement_speed_mod;
    if roll_speed <= 0.0 || cannot_roll.is_some_and(|flag| store.flag(flag, &ctx)) {
        return 0.0;
    }
    let distance = value(s.dodge_roll_distance, DODGE_ROLL_METRES) * out.movement_speed_mod.sqrt();
    let whole_metres = ((distance * 10.0 + 1e-9).floor() / 10.0 + 1e-9).floor();
    whole_metres * out.action_speed_mod * roll_speed.sqrt() / value(s.dodge_roll_time, DODGE_ROLL_SECONDS)
}

pub(crate) fn with_main_skill(build: &Build, group: usize, active: usize, weapon_set: u32) -> Build {
    let mut out = build.clone();
    out.weapon_sets_settled = true;
    out.main_socket_group = group as u32 + 1;
    let (skill_set, item_set) = (build.active_skill_set, build.active_item_set);
    let skills = out.skill_sets.iter().position(|s| s.id == skill_set).unwrap_or(0);
    if let Some(chosen) = out.skill_sets.get_mut(skills).and_then(|s| s.groups.get_mut(group)) {
        chosen.main_active_skill = active as u32 + 1;
    }
    let items = out.item_sets.iter().position(|s| s.id == item_set).unwrap_or(0);
    if let Some(set) = out.item_sets.get_mut(items) {
        set.weapon_set = weapon_set;
    }
    out
}

fn freezes_per_second(hits_per_second: f64, hit: &HitSource) -> f64 {
    const SKIPPED: usize = 32;
    const MEASURED: usize = 32;
    if hits_per_second <= 0.0 || hit.freeze_buildup <= 0.0 {
        return 0.0;
    }
    let frozen_hits = (FREEZE_SECONDS * hit.freeze_duration_mult * hits_per_second - 1e-9).ceil().max(1.0);
    let mut expiries: VecDeque<f64> = VecDeque::new();
    let (mut at, mut measured_from) = (0.0f64, 0.0);
    for freeze in 0..SKIPPED + MEASURED {
        if freeze == SKIPPED {
            measured_from = at;
        }
        expiries.push_back(at / hits_per_second + FREEZE_PENALTY_SECONDS);
        at += frozen_hits;
        let mut total = 0.0;
        loop {
            while expiries.front().is_some_and(|e| e * hits_per_second <= at + 1e-9) {
                expiries.pop_front();
            }
            let per_hit = hit.freeze_buildup / (1.0 + FREEZE_PENALTY * expiries.len() as f64);
            let needed = ((100.0 - total) / per_hit - 1e-9).ceil();
            let available =
                expiries.front().map_or(f64::INFINITY, |e| (e * hits_per_second - at - 1e-9).ceil());
            if needed <= available {
                at += needed - 1.0;
                break;
            }
            total += available * per_hit;
            at += available;
        }
    }
    MEASURED as f64 * hits_per_second / (at - measured_from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn savings_cover_every_outcome_once() {
        let trigger = MetaTrigger {
            event: EnergyEvent::Block(1.0),
            energy_mult: 1.0,
            max_energy: 160.0,
            skill_costs: vec![100.0, 60.0],
            refund_chance: 0.35,
            half_cost_chance: 0.2,
            invocation: None,
        };
        let total: f64 = trigger.savings().iter().map(|(_, chance)| chance).sum();
        assert!((total - 1.0).abs() < 1e-12);
    }

    #[test]
    fn every_hit_freezes_when_buildup_beats_all_penalties() {
        let hit = HitSource { freeze_buildup: 1e6, freeze_duration_mult: 1.0, ..HitSource::default() };
        assert!((freezes_per_second(1.0, &hit) - 0.25).abs() < 1e-9);
    }
}
