use crate::env::{DotRule, PoisonPile};
use crate::gem_level::{highest_level_at, is_default_attack, NATURAL_MAX_LEVEL};
use crate::output::CalcOutput;
use crate::pipeline::{calculate, DOT_DPS_CAP};
use crate::skill_eval::{active_candidates, config_checked};
use crate::CalcedBase;
use redux_core::{Build, Game, Gem, SocketGroup};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::NoopBreakdown;
use serde::{Deserialize, Serialize};

const COUNTED_ONCE: [(&str, &str); 3] = [
    ("Absolution", "absolutionSkillDamageCountedOnce"),
    ("Dominating Blow", "dominatingBlowSkillDamageCountedOnce"),
    ("Holy Strike", "holyStrikeSkillDamageCountedOnce"),
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FullDpsLine {
    pub name: String,
    pub dps: f64,
    pub count: f64,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FullDps {
    pub total: f64,
    pub dot: f64,
    pub lines: Vec<FullDpsLine>,
}

#[derive(Default)]
struct Strongest {
    dps: f64,
    source: String,
}

impl Strongest {
    fn offer(&mut self, dps: f64, source: &str) {
        if dps > self.dps {
            *self = Strongest { dps, source: source.to_string() };
        }
    }
}

#[derive(Default)]
struct Tally {
    lines: Vec<FullDpsLine>,
    bleed: Strongest,
    ignite: Strongest,
    burning_ground: Strongest,
    caustic_ground: Strongest,
    corrupting_blood: Strongest,
    poison: f64,
    best_poison: Strongest,
    gas_cloud: Strongest,
    necrotic_poison: f64,
    impale: f64,
    skill_dot: f64,
    decay: f64,
    cull: f64,
}

impl Tally {
    fn add_hits(&mut self, name: &str, dps: f64, count: f64) {
        if dps > 0.0 {
            self.lines.push(FullDpsLine { name: name.to_string(), dps, count, source: None });
        }
    }

    fn add(&mut self, name: &str, out: &CalcOutput, count: f64, dot_count: f64) {
        self.add_hits(name, out.hit_dps, count);
        self.bleed.offer(out.bleed_dps, name);
        self.ignite.offer(out.ignite_dps, name);
        self.skill_dot += (out.skill_dot_dps - out.decay_dps) * dot_count;
        self.decay += out.decay_dps;
        self.cull = self.cull.max(out.hit_source.own_cull_multiplier);
    }

    fn add_poison(&mut self, game: Game, pile: PoisonPile, name: &str, dps: f64, count: f64) {
        match (game, pile) {
            (Game::Poe1, _) => self.poison += dps * count,
            (_, PoisonPile::GasCloud) => self.gas_cloud.offer(dps, name),
            (_, PoisonPile::Necrotic) => self.necrotic_poison += dps * count,
            (_, PoisonPile::Limited) => self.best_poison.offer(dps, name),
        }
    }

    fn finish(self) -> FullDps {
        let mut lines = self.lines;
        let poison = self.poison.min(DOT_DPS_CAP);
        let dots = [
            ("Best Bleed DPS", self.bleed.dps, Some(self.bleed.source)),
            ("Corrupting Blood DPS", self.corrupting_blood.dps, Some(self.corrupting_blood.source)),
            ("Best Ignite DPS", self.ignite.dps, Some(self.ignite.source)),
            ("Best Burning Ground DPS", self.burning_ground.dps, Some(self.burning_ground.source)),
            ("Full Poison DPS", poison, None),
            ("Best Poison DPS", self.best_poison.dps, Some(self.best_poison.source)),
            ("Best Gas Cloud DPS", self.gas_cloud.dps, Some(self.gas_cloud.source)),
            ("Necrotic Poison DPS", self.necrotic_poison, None),
            ("Best Caustic Ground DPS", self.caustic_ground.dps, Some(self.caustic_ground.source)),
            ("Full Decay DPS", self.decay, None),
            ("Full DoT DPS", self.skill_dot, None),
        ];
        let dot = dots.iter().map(|(_, dps, _)| dps).sum::<f64>().min(DOT_DPS_CAP);
        let hits: f64 = lines.iter().map(|line| line.dps * line.count).sum();
        let uncut = hits + self.impale + dot;
        let culling = uncut * (self.cull.max(1.0) - 1.0);
        let extra = dots.into_iter().chain([("Full Impale DPS", self.impale, None), ("Full Culling DPS", culling, None)]);
        lines.extend(extra.filter(|(_, dps, _)| *dps > 0.0).map(|(name, dps, source)| FullDpsLine {
            name: name.to_string(),
            dps,
            count: 1.0,
            source,
        }));
        FullDps { total: uncut + culling, dot, lines }
    }
}

fn use_count(skills: &SkillDatabase, group: &SocketGroup, eff: &GrantedEffectDef) -> Option<f64> {
    if let Some(count) = group.group_count {
        return Some(f64::from(count));
    }
    for gem in &group.gems {
        let Some(own) = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec) else {
            continue;
        };
        if own.support && own.id == eff.id {
            continue;
        }
        let place = skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).position(|granted| granted.id == eff.id);
        let Some(place) = place.or((own.id == eff.id).then_some(0)) else { continue };
        let vaal = own.has_skill_type("Vaal");
        return (!vaal || gem.enable_global.get(place).copied().unwrap_or(false)).then_some(f64::from(gem.count));
    }
    Some(1.0)
}

// Ammo is counted through the shots it loads, and an enemy's death gives no rate to count.
fn never_counts(skills: &SkillDatabase, eff: &GrantedEffectDef) -> bool {
    let on_death = |stat: &String| stat == "plague_burst_triggered_by_bursting_plague_death";
    let triggers_bolts = eff.id.contains("LivingLightning") && !eff.has_skill_type("UsedByProxy");
    let pays_ammo = eff.has_skill_type("CrossbowAmmoSkill")
        && eff.id.strip_suffix("AmmoPlayer").is_some_and(|shot| skills.effects.contains_key(&format!("{shot}Player")));
    pays_ammo || triggers_bolts || eff.stats.iter().any(on_death) || eff.constant_stats.iter().any(|(stat, _)| on_death(stat))
}

// Imported builds list a granted skill twice: once as the grant and once as a gem the player added.
fn repeats_own_gem(build: &Build, skills: &SkillDatabase, groups: &[SocketGroup], index: usize) -> bool {
    let Some((granted, first)) = groups.get(index).and_then(|group| group.source.as_ref().and(group.gems.first()).map(|gem| (group, gem))) else {
        return false;
    };
    let Some(eff) = skills.effects.get(&first.skill_id).filter(|_| build.game == Game::Poe2) else {
        return false;
    };
    let source = granted.source.as_deref().unwrap_or_default();
    let weapon_attack = is_default_attack(eff);
    let merges = weapon_attack || source.starts_with("Item:") && eff.from_item || source.starts_with("Tree:") && eff.from_tree;
    if !merges {
        return false;
    }
    let level = if source.starts_with("Tree:") { highest_level_at(eff, build.level).min(NATURAL_MAX_LEVEL) } else { first.level };
    let same_skill = |group: &SocketGroup| {
        group.gems.first().is_some_and(|gem| gem.skill_id == first.skill_id && (weapon_attack || group.source.is_some() || gem.level == level))
    };
    let supports = |group: &SocketGroup| -> Vec<String> {
        let effects = group.gems.iter().filter_map(|gem| {
            skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
        });
        effects.filter(|eff| eff.support).map(|eff| eff.id.clone()).collect()
    };
    let granted_supports = supports(granted);
    let supported_apart = |group: &SocketGroup| {
        let own = supports(group);
        weapon_attack && !own.is_empty() && granted_supports.iter().any(|support| !own.contains(support))
    };
    let earlier = groups[..index].iter().filter(|group| group.source.is_some() && group.slot == granted.slot && same_skill(group)).count();
    groups.iter().filter(|group| group.source.is_none() && same_skill(group) && !supported_apart(group)).count() > earlier
}

fn shown_name(skills: &SkillDatabase, gem: &Gem, eff: &GrantedEffectDef) -> String {
    let monster = gem.skill_minion.as_ref().and_then(|kind| skills.minions.get(kind));
    match (eff.name.split_once(": {0}"), monster) {
        (Some((kind, _)), Some(monster)) => format!("{kind}: {}", monster.name),
        _ => eff.name.replace("(<<support_context_attack>>)", "(Attack)").replace("(<<support_context_spell>>)", "(Spell)"),
    }
}

pub(crate) fn slot_in_use(build: &Build, group: &SocketGroup) -> bool {
    let swapped = match group.slot.as_deref() {
        Some("Weapon 1 Swap" | "Weapon 2 Swap") => true,
        Some("Weapon 1" | "Weapon 2") => false,
        _ => return true,
    };
    build.game == Game::Poe2 || (build.active_weapon_set() == 2) == swapped
}

pub fn full_dps(build: &Build, skills: &SkillDatabase, compile: impl Fn(&Build) -> CalcedBase) -> Option<FullDps> {
    let build = &*build.without_mercenary_skills();
    let set = build.active_skill_set_ref()?;
    let main = build.main_group_index();
    let evaluate = |group: usize, active: usize| {
        let mut chosen = build.clone();
        chosen.main_socket_group = group as u32 + 1;
        if let Some(own) = chosen.skill_sets.iter_mut().find(|own| own.id == set.id).and_then(|own| own.groups.get_mut(group)) {
            own.main_active_skill = active as u32 + 1;
        }
        let base = compile(&chosen);
        let out = calculate(&base, &[], &mut NoopBreakdown);
        (base, out)
    };
    let mut tally = Tally::default();
    let mut any = false;
    for (index, group) in set.groups.iter().enumerate() {
        let in_use = index == main || group.enabled && slot_in_use(build, group);
        if !group.include_in_full_dps || !in_use || repeats_own_gem(build, skills, &set.groups, index) {
            continue;
        }
        any = true;
        let (candidates, supports) = active_candidates(build, skills, group);
        for (active, candidate) in candidates.iter().enumerate() {
            if build.game == Game::Poe2 && never_counts(skills, candidate.eff) {
                continue;
            }
            let Some(count) = use_count(skills, group, candidate.eff) else { continue };
            let is_bolt = |eff: &GrantedEffectDef| eff.id.contains("LivingLightning") && !eff.id.starts_with("Brinerot");
            if is_bolt(candidate.eff) {
                let summons = |source: &GrantedEffectDef| {
                    let matches = if source.is_spell() { "Spell" } else { "Attack" };
                    let summoner = supports.iter().find(|(_, sup)| is_bolt(sup));
                    !is_bolt(source)
                        && candidate.eff.has_skill_type(matches)
                        && summoner.is_some_and(|(_, sup)| sup.can_support(build.game, source))
                };
                let deals_lightning = |source: usize| {
                    let (base, out) = evaluate(index, source);
                    !base.skill.unusable && out.hit_by_type[1].max(out.off_hand_hit_by_type[1]) > 0.0 && base.skill.trigger_rate != Some(0.0)
                };
                if !candidates.iter().enumerate().any(|(source, other)| summons(other.eff) && deals_lightning(source)) {
                    continue;
                }
            }
            let (base, out) = evaluate(index, active);
            if base.skill.unusable {
                continue;
            }
            let name = &shown_name(skills, candidate.gem, candidate.eff);
            let mut own_count = count;
            let fights_you = base.minion.as_ref().is_some_and(|minion| minion.hostile || minion.mercenary);
            if let Some(minion) = out.minion.as_ref().filter(|_| !fights_you) {
                tally.add(name, minion, count, 1.0);
                if build.game == Game::Poe2 {
                    tally.burning_ground.offer(minion.burning_ground_dps, name);
                    tally.caustic_ground.offer(minion.caustic_ground_dps, name);
                }
                let pile = base.minion.as_ref().map_or(PoisonPile::Limited, |minion| minion.base.skill.poison_pile);
                tally.add_poison(build.game, pile, name, minion.poison_dps, count);
                if build.game == Game::Poe1 {
                    tally.impale += minion.impale_dps * count;
                }
                if COUNTED_ONCE.iter().any(|(skill, option)| name.contains(skill) && config_checked(build, option)) {
                    own_count = 1.0;
                }
            }
            let stacks = matches!(base.skill.dot_rule, DotRule::PerUse);
            let is_corrupting_blood = matches!(base.skill.dot_rule, DotRule::CorruptingBlood);
            let dot_count = match (is_corrupting_blood, stacks) {
                (true, _) => 0.0,
                (false, true) => own_count,
                (false, false) => 1.0,
            };
            tally.add(name, &out, own_count, dot_count);
            if is_corrupting_blood {
                tally.corrupting_blood.offer(out.skill_dot_dps, name);
            }
            tally.add_poison(build.game, base.skill.poison_pile, name, out.poison_dps, own_count);
            if build.game == Game::Poe1 {
                tally.impale += out.impale_dps * own_count;
            }
            tally.burning_ground.offer(out.burning_ground_dps, name);
            tally.caustic_ground.offer(out.caustic_ground_dps, name);
            tally.add_hits(&format!("{name} (Mirage)"), out.mirage_hit_dps, own_count);
            tally.impale += out.mirage_impale_dps * own_count;
            tally.skill_dot += out.mirage_skill_dot_dps * own_count;
            tally.poison += (out.mirage_dot_dps - out.mirage_skill_dot_dps) * own_count;
        }
    }
    let hired = build.mercenary_groups.iter().flat_map(|hired| hired.groups.iter().enumerate());
    for (index, group) in hired.filter(|(_, group)| group.mercenary && group.enabled && group.include_in_full_dps) {
        any = true;
        let (candidates, _) = active_candidates(build, skills, group);
        for (candidate, place) in candidates.iter().zip(1..) {
            let Some(count) = use_count(skills, group, candidate.eff) else { continue };
            let base = compile(&build.led_by_mercenary(index, Some(place)));
            let out = calculate(&base, &[], &mut NoopBreakdown);
            let Some(own) = &out.minion else { continue };
            let name = format!("Mercenary: {}", candidate.eff.name);
            tally.add(&name, own, count, 1.0);
            tally.add_poison(build.game, PoisonPile::Limited, &name, own.poison_dps, count);
            tally.impale += own.impale_dps * count;
        }
    }
    any.then(|| tally.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(dps: f64, ignite: f64, poison: f64) -> CalcOutput {
        CalcOutput { hit_dps: dps, ignite_dps: ignite, poison_dps: poison, ..Default::default() }
    }

    fn tally(game: Game) -> FullDps {
        let mut tally = Tally::default();
        for (name, out, count) in [("Arc", hit(100.0, 30.0, 10.0), 3.0), ("Spark", hit(50.0, 40.0, 20.0), 1.0)] {
            tally.add(name, &out, count, 1.0);
            tally.add_poison(game, PoisonPile::Limited, name, out.poison_dps, count);
        }
        tally.cull = 1.1;
        tally.finish()
    }

    #[test]
    fn hits_add_up_and_only_the_best_ignite_counts() {
        let full = tally(Game::Poe1);
        assert!((full.dot - 90.0).abs() < 1e-9);
        assert!((full.total - 440.0 * 1.1).abs() < 1e-9);
        let ignite = full.lines.iter().find(|line| line.name == "Best Ignite DPS").unwrap();
        assert_eq!(ignite.source.as_deref(), Some("Spark"));
    }

    #[test]
    fn poe2_counts_only_the_best_poison() {
        assert!((tally(Game::Poe2).dot - 60.0).abs() < 1e-9);
    }
}
