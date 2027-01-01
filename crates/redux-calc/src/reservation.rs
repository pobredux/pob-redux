use redux_core::{Build, Game, Gem, PassiveTree, SocketGroup};
use redux_data::{GrantedEffectDef, ItemBaseIndex, SkillDatabase, SkillModMapping};
use redux_mods::store::SKILL_SOURCES;
use redux_mods::{EvalContext, ModFlags, ModParser, ModType, StatId};
use rustc_hash::FxHashMap;

use crate::env::remote_support_lines;
use crate::gear_state::Hands;
use crate::gem_level::GemRanker;
use crate::minion::raised_spectre;
use crate::skill_eval::active_candidates;
use crate::skill_scope::SkillScope;
use crate::CalcedBase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Life,
    Mana,
    Spirit,
}

/// What one skill reserves of a pool, either flat or as a percentage.
#[derive(Clone, Debug)]
pub struct SkillReservation {
    pub skill: String,
    pub pool: Pool,
    pub is_percent: bool,
    pub base: f64,
    pub multiplier: f64,
    pub increased: f64,
    pub more: f64,
    pub efficiency: f64,
    pub efficiency_more: f64,
    pub count: Option<f64>,
    pub reserved: f64,
}

struct PoolStats {
    reserved: StatId,
    efficiency: StatId,
}

struct Names {
    life: PoolStats,
    spirit: PoolStats,
    extra_spirit: StatId,
    free_minions: StatId,
    no_base: StatId,
}

fn names(parser: &ModParser) -> Option<Names> {
    let one = |name: &str| match parser.resolve_pob_stat(name, None).as_slice() {
        [stat] => Some(*stat),
        _ => None,
    };
    let pool = |name: &str| {
        Some(PoolStats { reserved: one(&format!("{name}Reserved"))?, efficiency: one(&format!("{name}ReservationEfficiency"))? })
    };
    Some(Names {
        life: pool("Life")?,
        spirit: pool("Spirit")?,
        extra_spirit: one("ExtraSpirit")?,
        free_minions: one("MinionFreeSpiritCount")?,
        no_base: one("NoBaseReservation")?,
    })
}

pub(crate) fn has_skill_data(skills: &SkillDatabase, eff: &GrantedEffectDef, stats: &FxHashMap<String, f64>, wanted: &str) -> bool {
    let names_it = |mapping: &SkillModMapping| matches!(mapping, SkillModMapping::SkillData { key, .. } if key == wanted);
    eff.base_mods.iter().any(names_it)
        || stats.keys().filter_map(|stat| skills.stat_mappings(eff, stat)).flatten().any(names_it)
}

pub(crate) fn without_main_skill(parser: &ModParser, settled: &EvalContext) -> EvalContext {
    let mut ctx = settled.clone();
    for &kind in parser.skill_type_conds.values() {
        ctx.set_condition(kind, false);
    }
    ctx.flags = ModFlags::empty();
    ctx
}

fn round_to(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale + 0.5).floor() / scale
}

fn nodes_without_reservation(build: &Build, tree: &PassiveTree) -> Vec<u32> {
    let Some(spec) = build.active_spec_ref() else { return Vec::new() };
    let nodes = spec.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name);
    nodes.into_iter().filter(|(_, line)| line.ends_with("and no base Reservation")).map(|(node, _)| node).collect()
}

/// What each skill reserves of life and spirit in PoE2; `None` when a skill reserves in a way that is not known here.
pub fn skill_reservations(
    build: &Build,
    tree: Option<&PassiveTree>,
    skills: &SkillDatabase,
    bases: &ItemBaseIndex,
    parser: &ModParser,
    base: &CalcedBase,
    settled: &EvalContext,
) -> Option<Vec<SkillReservation>> {
    if build.game != Game::Poe2 {
        return None;
    }
    let names = names(parser)?;
    let s = parser.stats;
    let mut mod_db = redux_mods::ModDb::default();
    mod_db.extend(base.mod_db.clone().into_modifiers().into_iter().filter(|m| !SKILL_SOURCES.contains(&m.source_id)));
    let ctx = without_main_skill(parser, settled);
    let remote_supports = remote_support_lines(build, tree);
    let active_set = build.active_weapon_set();
    let unreserved = crate::skill_eval::unreserved_skills(build);
    let main = build.main_group_index();
    let hands = Hands::of_set(build, tree, Some(bases), active_set);
    let chosen_skill_nodes = nodes_without_reservation(build, tree?);
    let mut found = Vec::new();
    for (index, group) in build.active_skill_set_ref()?.groups.iter().enumerate() {
        if !group.enabled && index != main {
            continue;
        }
        let elsewhere = build.group_weapon_set(Some(group)) != active_set;
        let ranker = GemRanker { build, skills, parser, group, home: None, remote_supports: &remote_supports };
        let (candidates, _) = active_candidates(build, skills, group);
        let follows_legacy = candidates.iter().any(|c| c.eff.name == "Enduring Legacy");
        let supported = |wanted: &dyn Fn(&GrantedEffectDef) -> bool| {
            let effect = |gem: &Gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
            group.gems.iter().filter(|gem| gem.enabled).filter_map(effect).filter(|eff| wanted(eff)).count() as f64
        };
        let source = group.source.as_deref().and_then(|source| source.strip_prefix("Item:")?.split(':').next()?.parse::<u32>().ok());
        let granted_free = build
            .items
            .get(&source.unwrap_or(0))
            .and_then(|item| bases.get(&item.base_name))
            .is_some_and(|base| base.grants_without_reservation)
            || group.source.as_deref().and_then(|source| source.strip_prefix("Tree:")?.parse().ok()).is_some_and(|node| chosen_skill_nodes.contains(&node));
        for candidate in &candidates {
            let (gem, eff) = (candidate.gem, candidate.eff);
            let rank = ranker.supported_rank(gem, eff, &ctx, &mod_db);
            let (stats, level) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
            if elsewhere && !has_skill_data(skills, eff, &stats, "reservesInAllWeaponSets") {
                continue;
            }
            let without_supports;
            let mut scope = SkillScope::new(&ranker, gem, eff, rank, &ctx, &mod_db);
            if !hands.can_use(build.game, eff, scope.supports.iter().map(|sup| sup.eff)) {
                without_supports = SocketGroup { gems: vec![gem.clone()], ..group.clone() };
                scope = SkillScope::new(&GemRanker { group: &without_supports, ..ranker }, gem, eff, rank, &ctx, &mod_db);
            }
            if scope.supports.iter().any(|sup| sup.eff.id.contains("Autoexertion")) {
                return None;
            }
            let reserving_totem = scope.has_skill_type(eff, "SummonsTotem") && scope.sum(&mod_db, ModType::Base, names.extra_spirit) > 0.0;
            if !reserving_totem && (!scope.has_skill_type(eff, "HasReservation") || scope.has_skill_type(eff, "ReservationBecomesCost")) {
                continue;
            }
            let own_level = level.as_ref()?;
            if own_level.mana_reservation_flat.or(own_level.mana_reservation_percent).is_some() {
                return None;
            }
            let support_levels: Vec<_> =
                scope.supports.iter().filter_map(|sup| sup.eff.levels.get(&sup.rank.level).or_else(|| sup.eff.levels.get(&1))).collect();
            let multiplier: f64 = support_levels
                .iter()
                .copied()
                .chain([own_level])
                .filter_map(|level| level.reservation_multiplier)
                .map(|more| 1.0 + more / 100.0)
                .product();
            let multiplier = (multiplier * 10_000.0).floor() / 10_000.0;

            let summoned = raised_spectre(build, skills, gem, eff)
                .or_else(|| gem.skill_minion.as_deref().and_then(|id| skills.minions.get(id)));
            let (companion, spectre) = (eff.name.starts_with("Companion:"), eff.name.starts_with("Spectre:"));
            let free = granted_free
                || scope.flag(&mod_db, names.no_base)
                || follows_legacy && eff.has_skill_type("Banner")
                || unreserved.iter().any(|(name, as_aura)| eff.name.eq_ignore_ascii_case(name) && (!as_aura || eff.has_skill_type("Aura")));
            let own_flat = own_level.spirit_reservation_flat.unwrap_or(0.0);
            let (mut flat, mut percent) = match (free, companion, spectre) {
                (true, ..) => (0.0, 0.0),
                (_, true, _) if summoned.is_some() => (0.0, summoned.and_then(|own| own.companion_reservation).unwrap_or(0.0)),
                (_, _, true) => (summoned.map_or(own_flat, |own| own.spectre_reservation.unwrap_or(own_flat)), 0.0),
                _ => (own_flat, 0.0),
            };
            flat += scope.sum(&mod_db, ModType::Base, names.extra_spirit);
            flat += support_levels.iter().filter_map(|level| level.spirit_reservation_flat).sum::<f64>();
            let per_curse = stats.get("blasphemy_base_spirit_reservation_per_socketed_curse").copied().unwrap_or(0.0);
            flat += per_curse * supported(&|eff| eff.is_curse() && !eff.is_mark());
            let per_banner = stats.get("enduring_legacy_base_spirit_reservation_per_socketed_banner").copied().unwrap_or(0.0);
            flat += per_banner * supported(&|eff| eff.has_skill_type("Banner"));

            let per_spirit = scope.sum(&mod_db, ModType::Base, s.life_reserve_per_spirit);
            let mut life_percent = own_level.life_reservation_percent.unwrap_or(0.0);
            let life_flat = own_level.life_reservation_flat.unwrap_or(0.0);
            if per_spirit > 0.0 {
                life_percent += (flat + percent) * per_spirit;
                (flat, percent) = (0.0, 0.0);
            }

            let count = (reserving_totem || eff.has_skill_type("MultipleReservation"))
                .then(|| f64::from(group.group_count.unwrap_or(if candidate.granted_by.is_some() { 1 } else { gem.count })));
            let skill = match (companion || spectre, summoned) {
                (true, Some(minion)) => format!("{}: {}", if companion { "Companion" } else { "Spectre" }, minion.name),
                _ => eff.name.clone(),
            };
            for (pool, stats, flat, percent) in
                [(Pool::Life, &names.life, life_flat, life_percent), (Pool::Spirit, &names.spirit, flat, percent)]
            {
                let increased: f64 = [stats.reserved, s.reserved].iter().map(|&stat| scope.sum(&mod_db, ModType::Inc, stat)).sum();
                let more: f64 = [stats.reserved, s.reserved].iter().map(|&stat| scope.more(&mod_db, stat)).product();
                let of_efficiency = [stats.efficiency, s.generic_reservation_efficiency];
                let efficiency: f64 = of_efficiency.iter().map(|&stat| scope.sum(&mod_db, ModType::Inc, stat)).sum();
                let efficiency_more: f64 = of_efficiency.iter().map(|&stat| scope.more(&mod_db, stat)).product();
                let efficiency = efficiency.max(-100.0);
                for (base, is_percent) in [(flat, false), (percent, true)] {
                    if base * multiplier == 0.0 || more <= 0.0 || increased <= -100.0 {
                        continue;
                    }
                    let exact =
                        base * multiplier * (100.0 + increased) / 100.0 * more / (1.0 + efficiency / 100.0) / efficiency_more;
                    let mut reserved = round_to(exact, if is_percent { 2 } else { 0 }).max(0.0);
                    if let Some(count) = count.filter(|_| !is_percent) {
                        reserved *= (count - scope.sum(&mod_db, ModType::Base, names.free_minions)).max(0.0);
                    }
                    if reserved == 0.0 {
                        continue;
                    }
                    found.push(SkillReservation {
                        skill: skill.clone(),
                        pool,
                        is_percent,
                        base,
                        multiplier,
                        increased,
                        more,
                        efficiency,
                        efficiency_more,
                        count: count.filter(|_| !is_percent),
                        reserved,
                    });
                }
            }
        }
    }
    Some(found)
}
