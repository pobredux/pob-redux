use crate::gem_level::{highest_level_at, GemParts, GemRank, GemRanker, WeaponSetContext};
use rustc_hash::FxHashMap;
use redux_core::{Build, Game, Item};
use redux_data::{
    mapped_value, mod_cache::SOCKETED_GEM, HIDDEN_MINION, ActorLevel, GemInfo, GrantedEffectDef, ItemBaseDef, SkillDatabase, SkillLevelDef, SkillModMapping, SkillModTag,
};
use redux_mods::store::BUFF_SOURCES;
use redux_mods::{
    normalize_numbers, CondId, EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModTag, ModType,
    Modifier, NoopBreakdown, StatId,
};
use smallvec::SmallVec;

use crate::skill_scope::{compatible_supports, replaced_by_later, accepted_supports, fine_name, scale_buff_value, scale_mod_value, set_skill_identity, SkillScope};
use crate::env::{ChargeDamage, DotRule, FakeHitAilment, HitCadence, OffHandWeapon, PoisonPile, ProjectileRule, RepeatStrikes, SkillTicks};
use crate::reservation::{Pool, SkillReservation};
use crate::SkillInput;

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalWeaponStats {
    pub phys_min: f64,
    pub phys_max: f64,
    pub fire_min: f64,
    pub fire_max: f64,
    pub cold_min: f64,
    pub cold_max: f64,
    pub lightning_min: f64,
    pub lightning_max: f64,
    pub chaos_min: f64,
    pub chaos_max: f64,
    pub crit_chance: f64,
    pub attack_rate: f64,
    pub reload_time: f64,
    pub accuracy_flat: f64,
    pub mod_flags: ModFlags,
}

const AGGRAVATES_BLEEDING: &str = "base_aggravate_bleeding_on_attack_hit_chance_%";

fn grants_flag(build: &Build, skills: &SkillDatabase, hands: &crate::gear_state::Hands, group: &redux_core::SocketGroup, flag: &str) -> bool {
    let own_skills = own_skill_gems(skills, group);
    let granted: Vec<_> = group
        .gems
        .iter()
        .enumerate()
        .filter(|(_, gem)| gem.enabled)
        .flat_map(|(index, gem)| buff_effects(build.game, skills, gem).map(move |eff| (index, gem, eff)))
        .collect();
    let supports: Vec<&GrantedEffectDef> = granted.iter().map(|&(_, _, eff)| eff).filter(|eff| eff.support).collect();
    let usable = |gem, eff| {
        let supports = crate::skill_scope::compatible_supports(build.game, skills, group, gem, eff).map(|(_, sup)| sup);
        build.game == Game::Poe1 || hands.can_use(build.game, eff, supports)
    };
    let (candidates, _) = active_candidates(build, skills, group);
    let from_supports = candidates
        .iter()
        .filter(|own| build.game == Game::Poe2 && (own.granted_by.is_some() || own.inherits_level_of.is_some()))
        .map(|own| own.eff);
    let linked: Vec<&str> = granted
        .iter()
        .filter(|(index, _, eff)| *index < own_skills && !eff.support)
        .filter(|(_, gem, eff)| usable(gem, eff))
        .flat_map(|(_, gem, eff)| std::iter::once(*eff).chain(skills.granted_effects(&gem.gem_id, None, &eff.id)))
        .chain(from_supports)
        .flat_map(|eff| {
            let accepted = accepted_supports(build.game, eff, &supports);
            supports.iter().zip(accepted).filter(|(_, works)| *works).map(|(sup, _)| sup.id.as_str())
        })
        .collect();
    granted.iter().any(|&(index, gem, eff)| {
        let works = if eff.support { linked.contains(&eff.id.as_str()) } else { index < own_skills && usable(gem, eff) };
        works && {
            let (stats, _) = skills.eval_skill_stats(build.game, eff, gem.level, gem.quality, build.level);
            let mut mapped = stats.keys().filter_map(|stat| skills.stat_mappings(eff, stat)).flatten();
            eff.base_mod_flags.iter().any(|name| name == flag)
                || mapped.any(|mapping| matches!(mapping, SkillModMapping::Flag { name, .. } if name == flag))
        }
    })
}

fn own_skill_gems(skills: &SkillDatabase, group: &redux_core::SocketGroup) -> usize {
    let minion_uses_the_rest = group
        .gems
        .first()
        .and_then(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
        .is_some_and(|eff| eff.minion_skill_support.is_some());
    if minion_uses_the_rest { 1 } else { group.gems.len() }
}

pub(crate) fn gem_grants_elusive(build: &Build, skills: &SkillDatabase, hands: &crate::gear_state::Hands) -> bool {
    let effect = |gem: &redux_core::Gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    build.active_skill_set_ref().is_some_and(|set| {
        set.groups.iter().filter(|group| group.enabled).any(|group| {
            let effects = || group.gems.iter().filter(|gem| gem.enabled).filter_map(effect);
            effects().any(|grant| match grant.id.as_str() {
                "WitheringStep" => true,
                "SupportNightblade" => effects().any(|eff| !eff.support && hands.can_use(build.game, eff, std::iter::once(grant))),
                _ => false,
            })
        })
    })
}

pub fn energy_blade_active(build: &Build, skills: &SkillDatabase) -> bool {
    let weapon_set = build.active_weapon_set();
    build.active_skill_set_ref().is_some_and(|set| {
        set.groups
            .iter()
            .filter(|group| group.enabled && !group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, weapon_set)))
            .flat_map(|group| &group.gems)
            .filter(|gem| gem.enabled)
            .any(|gem| {
                skills
                    .resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
                    .is_some_and(|effect| effect.id == "EnergyBlade")
            })
    })
}

fn buff_effects<'a>(
    game: Game,
    skills: &'a SkillDatabase,
    gem: &redux_core::Gem,
) -> impl Iterator<Item = &'a GrantedEffectDef> + use<'a> {
    let resolved = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    let base = skills.resolve_non_vaal_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
    let vaal = resolved.filter(|e| game == Game::Poe1 && e.has_skill_type("Vaal") && base.is_some_and(|b| b.id != e.id));
    let base_enabled = gem.enable_global[usize::from(vaal.is_some())];
    let base = base.filter(|e| base_enabled || !(e.has_global_effect() || GUARD_SKILLS.contains(&e.id.as_str())));
    let marks = skills
        .granted_effects(&gem.gem_id, None, base.map_or("", |b| b.id.as_str()))
        .filter(move |e| game == Game::Poe2 && e.is_mark() && base.is_some_and(|b| b.id != e.id));
    vaal.filter(|_| gem.enable_global[0]).into_iter().chain(base).chain(marks)
}

pub fn is_weapon_slot(slot: &str, base: Option<&ItemBaseDef>, item: &Item) -> bool {
    if !matches!(
        slot,
        "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap" | "Weapon 1 Set 3" | "Weapon 2 Set 3"
    ) {
        return false;
    }
    if let Some(b) = base {
        return b.phys_min.is_some() || b.attack_rate.is_some();
    }
    item.phys_min.is_some() || item.attack_rate.is_some()
}

pub fn apply_local_weapon_mod(text: &str, acc: &mut LocalWeaponAccum) -> bool {
    let lower = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower.contains("global")
        || lower.contains("spell")
        || lower.contains(" while ")
        || lower.contains(" per ")
        || lower.contains(" if ")
        || lower.contains(" to attacks")
    {
        return false;
    }
    if lower == "no physical damage" {
        acc.no_phys = true;
        return true;
    }
    if lower == "quality does not increase physical damage" {
        acc.no_quality_phys = true;
        return true;
    }
    let (norm, nums) = normalize_numbers(&lower);
    let Some(&v0) = nums.first() else {
        return false;
    };
    let sign = if norm.contains(" reduced ") { -1.0 } else { 1.0 };
    let key = if sign < 0.0 {
        norm.replace(" reduced ", " increased ")
    } else {
        norm
    };
    match key.as_str() {
        "#% increased physical damage" => {
            acc.phys_inc += v0 * sign;
            true
        }
        "has #% increased elemental damage" => {
            acc.elemental_inc += v0 * sign;
            true
        }
        "#% increased attack speed" => {
            acc.as_inc += v0 * sign;
            true
        }
        "#% increased reload speed" => {
            acc.reload_inc += v0 * sign;
            true
        }
        "#% increased critical strike chance" | "#% increased critical hit chance" => {
            acc.crit_inc += v0 * sign;
            true
        }
        "#% to critical strike chance" | "#% to critical hit chance" => {
            acc.crit_flat += v0;
            true
        }
        "adds # to # physical damage" if nums.len() >= 2 => {
            acc.phys_min += v0;
            acc.phys_max += nums[1];
            true
        }
        "adds # to # fire damage" if nums.len() >= 2 => {
            acc.fire_min += v0;
            acc.fire_max += nums[1];
            true
        }
        "adds # to # cold damage" if nums.len() >= 2 => {
            acc.cold_min += v0;
            acc.cold_max += nums[1];
            true
        }
        "adds # to # lightning damage" if nums.len() >= 2 => {
            acc.lightning_min += v0;
            acc.lightning_max += nums[1];
            true
        }
        "adds # to # chaos damage" if nums.len() >= 2 => {
            acc.chaos_min += v0;
            acc.chaos_max += nums[1];
            true
        }
        "# to accuracy rating" => {
            acc.accuracy_flat += v0;
            false
        }
        _ => false,
    }
}

#[derive(Default)]
pub struct LocalWeaponAccum {
    pub no_phys: bool,
    pub no_quality_phys: bool,
    pub phys_min: f64,
    pub phys_max: f64,
    pub phys_inc: f64,
    pub elemental_inc: f64,
    pub fire_min: f64,
    pub fire_max: f64,
    pub cold_min: f64,
    pub cold_max: f64,
    pub lightning_min: f64,
    pub lightning_max: f64,
    pub chaos_min: f64,
    pub chaos_max: f64,
    pub as_inc: f64,
    pub reload_inc: f64,
    pub crit_flat: f64,
    pub crit_inc: f64,
    pub accuracy_flat: f64,
}

pub(crate) fn weapon_class_flags(class: &str) -> ModFlags {
    match class {
        "Bow" => ModFlags::BOW | ModFlags::TWO_HAND | ModFlags::WEAPON_RANGED,
        "Crossbow" => ModFlags::CROSSBOW | ModFlags::TWO_HAND | ModFlags::WEAPON_RANGED,
        "Trap" => ModFlags::TWO_HAND | ModFlags::WEAPON_RANGED,
        "Wand" => ModFlags::WAND | ModFlags::ONE_HAND | ModFlags::WEAPON_RANGED,
        "Staff" | "Warstaff" => ModFlags::STAFF | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        "Quarterstaff" => ModFlags::QUARTERSTAFF | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        "Claw" => ModFlags::CLAW | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Dagger" | "Rune Dagger" => ModFlags::DAGGER | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "One Handed Sword" | "One Hand Sword" | "Thrusting One Handed Sword" => ModFlags::SWORD | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Two Handed Sword" | "Two Hand Sword" => ModFlags::SWORD | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        "One Handed Axe" | "One Hand Axe" => ModFlags::AXE | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Two Handed Axe" | "Two Hand Axe" => ModFlags::AXE | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        "One Handed Mace" | "One Hand Mace" | "Sceptre" => ModFlags::MACE | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Two Handed Mace" | "Two Hand Mace" => ModFlags::MACE | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        "Spear" => ModFlags::SPEAR | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Flail" => ModFlags::FLAIL | ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE,
        "Talisman" => ModFlags::TALISMAN | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE,
        _ => ModFlags::empty(),
    }
}

pub fn finalize_weapon(
    game: Game,
    item: &Item,
    base: Option<&ItemBaseDef>,
    acc: &LocalWeaponAccum,
) -> LocalWeaponStats {
    let base_phys_min = base.and_then(|b| b.phys_min).or(item.phys_min).unwrap_or(0.0);
    let base_phys_max = base.and_then(|b| b.phys_max).or(item.phys_max).unwrap_or(0.0);
    let base_crit = base.and_then(|b| b.crit_chance).or(item.crit_chance).unwrap_or(5.0);
    let base_aps = base.and_then(|b| b.attack_rate).or(item.attack_rate).unwrap_or(1.2);

    let qual = item.quality as f64;
    let (phys_min, phys_max) = if acc.no_phys {
        (0.0, 0.0)
    } else if base.and_then(|b| b.attack_rate).is_some() {
        let lo = base_phys_min + acc.phys_min;
        let hi = base_phys_max + acc.phys_max;
        let _ = game;
        let phys_qual = if acc.no_quality_phys { 0.0 } else { qual };
        let scaled = |damage: f64| (damage * (1.0 + acc.phys_inc / 100.0).max(0.0) * (1.0 + phys_qual / 100.0)).round();
        (scaled(lo), scaled(hi))
    } else {
        (base_phys_min, base_phys_max)
    };

    let crit = if base.and_then(|b| b.crit_chance).is_some() {
        ((base_crit + acc.crit_flat) * (1.0 + acc.crit_inc / 100.0).max(0.0) * 100.0).round() / 100.0
    } else {
        base_crit
    };
    let aps = if base.and_then(|b| b.attack_rate).is_some() {
        (base_aps * (1.0 + acc.as_inc / 100.0).max(0.0) * 100.0).round() / 100.0
    } else {
        base_aps
    };

    let [fire, cold, lightning, chaos] = base.map_or([[0.0; 2]; 4], |b| b.innate_damage);
    let elemental = |added: f64, innate: f64| ((added + innate) * (1.0 + acc.elemental_inc / 100.0)).round();
    let mut wf = ModFlags::WEAPON;
    if let Some(b) = base {
        wf |= weapon_class_flags(&b.item_class);
    }

    LocalWeaponStats {
        phys_min,
        phys_max,
        fire_min: elemental(acc.fire_min, fire[0]),
        fire_max: elemental(acc.fire_max, fire[1]),
        cold_min: elemental(acc.cold_min, cold[0]),
        cold_max: elemental(acc.cold_max, cold[1]),
        lightning_min: elemental(acc.lightning_min, lightning[0]),
        lightning_max: elemental(acc.lightning_max, lightning[1]),
        chaos_min: acc.chaos_min + chaos[0],
        chaos_max: acc.chaos_max + chaos[1],
        crit_chance: crit,
        attack_rate: aps,
        reload_time: base.and_then(|b| b.reload_time).map_or(0.0, |time| {
            (time / (1.0 + (acc.reload_inc + acc.as_inc) / 100.0) * 100.0).round() / 100.0
        }),
        accuracy_flat: acc.accuracy_flat,
        mod_flags: wf,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EmpoweringWarcry {
    pub gain: f64,
    pub gain_max: f64,
    pub empowers: f64,
    pub cooldown: f64,
    /// `None` when a fixed recovery rate ignores every bonus.
    pub recovery_inc: Option<f64>,
    pub recovery_from_buffs: f64,
    pub whole_ticks: bool,
    pub cast_time: f64,
    pub speed_inc: f64,
    pub speed_more: f64,
    pub in_other_weapon_set: bool,
    pub stored_uses: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ExertingWarcry {
    pub gate: Option<redux_mods::CondId>,
    pub exerts: f64,
    pub cooldown: f64,
    pub cast_time: f64,
    pub stored_uses: f64,
    pub intimidating: bool,
    pub rallying_pct_per_ally: f64,
    pub area_more: f64,
    pub duration: f64,
    pub triggers: Option<CryTrigger>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryTrigger {
    Combust,
    SupportedSpell,
}

pub(crate) const FANATICISM_SOURCE: u32 = 390_007;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PactKind {
    Beidat,
    Ghorr,
    Ktash,
    Lycia,
}

impl PactKind {
    fn of(eff: &GrantedEffectDef) -> Option<Self> {
        match eff.name.as_str() {
            "Pact of Beidat" => Some(Self::Beidat),
            "Pact of Ghorr" => Some(Self::Ghorr),
            "Pact of K'Tash" => Some(Self::Ktash),
            "Pact of Lycia" => Some(Self::Lycia),
            _ => None,
        }
    }

    fn empowers(self, eff: &GrantedEffectDef) -> bool {
        let is = |ty: &str| eff.has_skill_type(ty);
        if !is("Spell") || is("Brand") {
            return false;
        }
        match self {
            Self::Beidat => !is("Vaal") && !is("Channel") && (is("Projectile") || is("Cascadable") || is("Chains")),
            Self::Ghorr => !is("Vaal") && is("DamageOverTime"),
            Self::Ktash => is("Vaal") && (is("Damage") || is("DamageOverTime")),
            Self::Lycia => !is("Vaal") && is("Channel"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Unleash {
    pub repeats: f64,
    pub cast_time: f64,
    pub speed_inc: f64,
    pub speed_more: f64,
    pub cooldown: f64,
    pub cooldown_per_cast_time: f64,
}

#[derive(Clone, Debug)]
pub struct Pact {
    pub kind: PactKind,
    pub damage_more: f64,
    pub beam_chains: f64,
    pub empowers: f64,
    pub cooldown: f64,
    pub base_cast_rate: f64,
    pub cast_speed_inc: f64,
    pub cast_speed_more: f64,
    pub conditional_cast_speed: Vec<Modifier>,
    pub stored_uses: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ExposureSource {
    pub magnitude: [f64; 3],
    pub effect_inc: [f64; 3],
    pub per_armour: Option<ArmourScaling>,
}

#[derive(Clone, Copy, Debug)]
pub struct ArmourScaling {
    pub each: f64,
    pub div: f64,
    pub limit: f64,
}

impl ArmourScaling {
    pub fn of(&self, armour: f64) -> f64 {
        (self.each * (armour / self.div).floor()).min(self.limit)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RalliedMinions {
    pub weapon_damage_pct: f64,
    pub effect: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ReservationSummary {
    pub guard_skill_used: bool,
    pub needs_mana: bool,
    pub has_totem: bool,
    pub totem_limit: f64,
    pub cloak_mana_spent: Option<(StatId, f64)>,
    pub main_skill_life: Option<(f64, f64)>,
    pub life_reserved_pct: f64,
    pub life_reserved_flat: f64,
    pub mana_reserved_pct: f64,
    pub mana_reserved_flat: f64,
    pub by_skill: Vec<SkillReservation>,
    pub has_petrified_blood: bool,
    pub has_pride: bool,
    pub exerting_warcry_count: u32,
    pub exerting_warcries: Vec<ExertingWarcry>,
    pub rallied_minions: Option<RalliedMinions>,
    pub infernal_cry: EmpoweringWarcry,
    pub whispers_of_the_damned: EmpoweringWarcry,
    pub arctic_howl: EmpoweringWarcry,
    pub pacts: Vec<Pact>,
    pub aura_herald_count: u32,
    pub herald_count: u32,
    pub exposures: Vec<ExposureSource>,
    pub mercenary_curses: Vec<String>,
    pub config_exposure_effect: [f64; 3],
    pub can_expose: [bool; 3],
    pub self_chill: Option<f64>,
    pub self_shock: f64,
    pub self_bonechill: bool,
    pub self_scorch: f64,
    pub enemy_chill: f64,
    pub barrage: Option<Barrage>,
    pub unleash: Option<Unleash>,
}

pub(crate) fn without_disabled_skills(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    remote_supports: &[String],
    mod_db: &ModDb,
    ctx: &EvalContext,
) -> Option<Build> {
    let (disable, enable) = (parser.stats.disable_skill, parser.stats.enable_skill);
    if build.game != Game::Poe1 || mod_db.slice(disable).is_empty() {
        return None;
    }
    let set = build.active_skill_set_ref()?;
    let mut disabled = Vec::new();
    for (g_idx, group) in set.groups.iter().enumerate().filter(|(_, group)| group.enabled) {
        let ranker = GemRanker { build, skills, parser, group, home: None, remote_supports };
        for (gem_idx, gem) in group.gems.iter().enumerate().filter(|(_, gem)| gem.enabled) {
            let off = buff_effects(build.game, skills, gem).filter(|eff| !eff.support).any(|eff| {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                let scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
                scope.flag(mod_db, disable) && !scope.flag(mod_db, enable)
            });
            if off {
                disabled.push((g_idx, gem_idx));
            }
        }
    }
    let mut usable = build.clone();
    let at = usable.skill_sets.iter().position(|set| set.id == usable.active_skill_set).unwrap_or(0);
    let groups = &mut usable.skill_sets[at].groups;
    for (g_idx, gem_idx) in disabled {
        groups[g_idx].gems[gem_idx].enabled = false;
    }
    Some(usable)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_global_auras_and_buffs(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    enemy_is_boss: bool,
    pride_max_effect: bool,
    other_sets: &[WeaponSetContext],
    hands: &[crate::gear_state::Hands; 3],
    remote_support_lines: &[String],
    known_mana: Option<f64>,
    mod_db: &mut ModDb,
) -> ReservationSummary {
    let mut res = ReservationSummary::default();
    let Some(skill_set) = build.active_skill_set_ref() else {
        return res;
    };
    let s = parser.stats;
    let store0 = mod_db.overlay(&[]);
    let global_bm = store0.flag(s.blood_magic, ctx) || store0.flag(s.blood_magic_reserved, ctx);
    let mut combustion_applied = false;
    let boss_curse_mult = if enemy_is_boss {
        match build.game {
            Game::Poe1 => 1.0,
            Game::Poe2 => 0.50,
        }
    } else {
        1.0
    };
    let mut aura_ctx = ctx.clone();
    for grp in skill_set.groups.iter().filter(|grp| grp.enabled) {
        for gem in grp.gems.iter().filter(|gem| gem.enabled) {
            for eff in buff_effects(build.game, skills, gem).filter(|eff| eff.is_aura()) {
                let only_for_allies = crate::skill_scope::compatible_supports(build.game, skills, grp, gem, eff)
                    .any(|(_, sup)| matches!(sup.id.as_str(), "SupportGenerosity" | "SupportAwakenedGenerosity"));
                if let Some(cond) = parser.cond_id(&format!("AffectedBy{}", eff.name.replace(' ', ""))).filter(|_| !only_for_allies) {
                    aura_ctx.set_condition(cond, true);
                }
            }
        }
    }
    let mut curse_limit =
        (1.0 + store0.sum(ModType::Base, s.curse_limit, &aura_ctx, &mut NoopBreakdown)).max(1.0) as usize;
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let l = line.text.trim().to_ascii_lowercase();
            if l.contains("curse limit is equal to your maximum power charges") {
                let max_charges = 3.0 + store0.sum(ModType::Base, s.power_charges_max, ctx, &mut NoopBreakdown);
                curse_limit = match build.game {
                    Game::Poe1 => max_charges.max(0.0) as usize,
                    Game::Poe2 => curse_limit.max(4),
                };
            } else if l.contains("additional curse") && !l.contains("you can apply") && !l.contains("applied to you") {
                curse_limit += 1;
            }
        }
    }
    let mut curses_applied = 0usize;
    let mut pact_casts: Vec<(EvalContext, Vec<Modifier>)> = Vec::new();
    let mut chilling_skills: Vec<(EvalContext, f64, f64)> = Vec::new();
    let mut minion_counts: FxHashMap<String, MinionCount> = FxHashMap::default();
    let mut applied_skills: rustc_hash::FxHashSet<&str> = rustc_hash::FxHashSet::default();
    let mut totem_supports: rustc_hash::FxHashSet<&str> = rustc_hash::FxHashSet::default();
    let mut named_buffs: rustc_hash::FxHashMap<(&str, String), f64> = rustc_hash::FxHashMap::default();
    let warcry_power = config_number(build, "multiplierWarcryPower").unwrap_or_else(|| {
        let boss = if enemy_is_boss { 20.0 } else { 0.0 };
        let base = boss + store0.sum(ModType::Base, s.warcry_power, ctx, &mut NoopBreakdown);
        let inc = store0.sum(ModType::Inc, s.warcry_power, ctx, &mut NoopBreakdown);
        base * (1.0 + inc / 100.0)
    });
    let warcry_power = if store0.flag(s.warcry_infinite_power, ctx) { 999_999.0 } else { warcry_power };
    let unreserved = unreserved_skills(build);
    let warcry_always = config_choice(build, "warcryMode") == Some("MAX");
    let infecting = config_choice(build, "plagueBearerState") == Some("INF");

    if let Some(stat) = crate::cache_bridge::resolve_multiplier_stat(parser, "WarcryPower").filter(|_| build.game == Game::Poe1) {
        ctx.set_stat_value(stat, warcry_power);
    }

    let mut counted_buffs = rustc_hash::FxHashSet::default();
    let mut counted_auras = rustc_hash::FxHashSet::default();
    let active_ws = build.active_weapon_set();
    let vaal_smite = skill_set
        .groups
        .iter()
        .filter(|g| g.enabled)
        .flat_map(|g| &g.gems)
        .filter(|gem| gem.enabled)
        .flat_map(|gem| buff_effects(build.game, skills, gem))
        .any(|eff| eff.rule_id() == "VaalSmite");
    let linked_groups: Vec<_> = skill_set
        .groups
        .iter()
        .map(|grp| with_slot_supports(build, skills, &skill_set.groups, grp).filter(|_| build.game == Game::Poe1))
        .collect();
    ctx.set_stat_value(s.curse_limit, curse_limit as f64);
    let item_curses = curses_from_flasks(build, skills, parser, ctx);
    let curse_slots = curses_within_limit(build, skills, &skill_set.groups, &linked_groups, &item_curses, curse_limit);
    res.mercenary_curses = curse_slots.iter().filter(|(_, socket)| **socket == MERCENARY_CURSE).map(|(id, _)| (*id).to_string()).collect();
    let mark_slot = strongest_mark(build, skills, &skill_set.groups);
    let mut loyalty_share = 0.0f64;
    let mut loyalty_recoup = 0.0f64;
    let linked: Vec<(usize, &redux_core::SocketGroup)> = skill_set
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.enabled)
        .filter(|(_, group)| build.game == Game::Poe2 || !group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, active_ws)))
        .map(|(idx, group)| (idx, linked_groups[idx].as_ref().unwrap_or(group)))
        .collect();
    let [aura_slots, ally_auras] = strongest_auras(build, skills, parser, &linked, other_sets, remote_support_lines, mod_db, ctx);
    let golem_buffs = strongest_golem_buffs(build, skills, parser, &linked, remote_support_lines, mod_db, ctx);
    let rejuvenation = config_number(build, "khatalsRejuvenationStacks").unwrap_or(0.0).min(8.0);
    let khatal = |gem: &redux_core::Gem| gem.enabled && gem.skill_id == "SupportKhatalsRejuvenationPlayer";
    if rejuvenation > 0.0 && skill_set.groups.iter().any(|group| group.enabled && group.gems.iter().any(khatal)) {
        let scale = mod_db_effect(mod_db, ctx, &[s.buff_effect_on_self, s.buff_effect]);
        mod_db.add(Modifier::new(s.cooldown_recovery, ModType::Inc, (5.0 * rejuvenation * scale).trunc()).with_source(390_015));
    }
    let main_name = skill_set.groups.get(build.main_group_index()).filter(|_| build.game == Game::Poe1).and_then(|group| {
        let (actives, _) = active_candidates(build, skills, group);
        Some(actives.get(group.main_active_skill.saturating_sub(1) as usize)?.eff.name.as_str())
    });
    // A warcry lasts longer with buffs of other skills, so those come first.
    let holds_warcry = |group: &redux_core::SocketGroup| {
        let mut effects = group.gems.iter().filter(|gem| gem.enabled).flat_map(|gem| buff_effects(build.game, skills, gem));
        effects.any(|eff| eff.has_skill_type("Warcry"))
    };
    let mut in_order: Vec<_> = skill_set.groups.iter().enumerate().collect();
    in_order.sort_by_key(|(_, group)| holds_warcry(group));
    for (g_idx, grp) in in_order {
        let is_main = build.game == Game::Poe1 && g_idx == build.main_group_index();
        if !grp.enabled && !is_main {
            continue;
        }
        let grp = linked_groups[g_idx].as_ref().unwrap_or(grp);
        let ranker = GemRanker {
            build,
            skills,
            parser,
            group: grp,
            home: other_sets.iter().find(|other| other.weapon_set == build.group_weapon_set(Some(grp))),
            remote_supports: remote_support_lines,
        };
        let inactive_swap = grp.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, active_ws));
        if inactive_swap && build.game == Game::Poe1 && !is_main {
            continue;
        }
        let held = &hands[(build.group_weapon_set(Some(grp)).clamp(1, 3) - 1) as usize];
        if grants_flag(build, skills, held, grp, "Condition:CanGainRage") {
            mod_db.add(Modifier::new(parser.stats.can_gain_rage, ModType::Flag, 1.0).with_source(350_000));
        }
        if let Some(flag) = crate::env::gains_darkness(parser).filter(|_| grants_flag(build, skills, held, grp, "Condition:CanGainDarkness")) {
            mod_db.add(Modifier::new(flag, ModType::Flag, 1.0).with_source(350_000));
        }
        if grants_flag(build, skills, held, grp, "Condition:CanWither") {
            mod_db.add(Modifier::new(s.can_wither, ModType::Flag, 1.0).with_source(BUFF_SOURCES.start + (g_idx as u32) * 100));
        }
        let mut group_bm = global_bm;
        let mut group_res_mult = 1.0f64;
        let mut slot_res_eff = 0.0f64;
        if build.game == Game::Poe1 {
            let (item_bm, item_eff, item_mult) = socketed_item_reservation_mods(build, grp.slot.as_deref());
            group_bm |= item_bm;
            slot_res_eff += item_eff;
            group_res_mult *= item_mult;
        }
        let own_skills = own_skill_gems(skills, grp);
        let mut applied_effects: Vec<_> = grp
            .gems
            .iter()
            .enumerate()
            .filter(|(_, gem)| gem.enabled)
            .flat_map(|(gem_idx, gem)| buff_effects(build.game, skills, gem).map(move |eff| (gem_idx, gem, eff)))
            .collect();
        applied_effects.sort_by_key(|(_, _, eff)| eff.has_skill_type("Warcry"));
        for (gem_idx, gem, eff) in applied_effects {
            if gem_idx >= own_skills && !eff.is_curse() && !eff.is_mark() {
                if !eff.support && build.game == Game::Poe2 {
                    let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                    let (stat_vals, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                    let scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
                    collect_exposure(&mut res, skills, &scope, mod_db, eff, &stat_vals, parser, gem);
                }
                continue;
            }
            if build.game == Game::Poe2 && !eff.is_mark() {
                let summons = skills
                    .granted_effects(&gem.gem_id, None, &eff.id)
                    .filter(|granted| granted.id != eff.id && !granted.support && !granted.minion_list.is_empty());
                for granted in summons {
                    let rank = ranker.supported_rank(gem, granted, ctx, mod_db);
                    let scope = SkillScope::new(&ranker, gem, granted, rank, ctx, mod_db);
                    count_minions(build, skills, &scope, mod_db, parser, granted, &mut minion_counts);
                }
                publish_minion_counts(build, parser, ctx, &minion_counts);
            }
            if eff.support {
                continue;
            }
            let hands = &hands[(build.group_weapon_set(Some(grp)).clamp(1, 3) - 1) as usize];
            let supports = crate::skill_scope::compatible_supports(build.game, skills, grp, gem, eff).map(|(_, sup)| sup);
            if !hands.can_use(build.game, eff, supports) {
                continue;
            }
            let only_for_allies = crate::skill_scope::compatible_supports(build.game, skills, grp, gem, eff)
                .any(|(_, sup)| matches!(sup.id.as_str(), "SupportGenerosity" | "SupportAwakenedGenerosity"));
            for m in &eff.base_mods {
                let SkillModMapping::Flag { name, .. } = m else { continue };
                let summoned = name.strip_prefix("Condition:").filter(|var| var.starts_with("Have"));
                if let Some(id) = summoned.and_then(|var| parser.cond_id(var)) {
                    ctx.set_condition(id, true);
                }
            }
            if eff.rule_id() == "PetrifiedBlood" {
                res.has_petrified_blood = true;
            }
            if let Some(id) = parser.cond_id("AffectedByApproachingFlames").filter(|_| eff.rule_id() == "ApproachingFlames") {
                ctx.set_condition(id, true);
            }
            if eff.rule_id() == "Pride" {
                res.has_pride = true;
                ctx.set_condition(parser.conds.affected_by_pride, true);
            }
            if let Some(id) = parser
                .cond_id(&format!("AffectedBy{}", eff.name.replace(' ', "")))
                .filter(|_| eff.is_herald() || eff.name == "Haste" && !only_for_allies)
            {
                ctx.set_condition(id, true);
            }
            match eff.rule_id() {
                _ if only_for_allies => {}
                "Purity" | "PurityOfElements" => ctx.set_condition(parser.conds.affected_by_purity_of_elements, true),
                "FireResistAura" | "PurityOfFire" => ctx.set_condition(parser.conds.affected_by_purity_of_fire, true),
                "ColdResistAura" | "PurityOfIce" => ctx.set_condition(parser.conds.affected_by_purity_of_ice, true),
                "LightningResistAura" | "PurityOfLightning" => ctx.set_condition(parser.conds.affected_by_purity_of_lightning, true),
                "Determination" => ctx.set_condition(parser.conds.affected_by_determination, true),
                "Grace" => ctx.set_condition(parser.conds.affected_by_grace, true),
                "Discipline" => ctx.set_condition(parser.conds.affected_by_discipline, true),
                "Hatred" => ctx.set_condition(parser.conds.affected_by_hatred, true),
                "Wrath" => ctx.set_condition(parser.conds.affected_by_wrath, true),
                "Anger" => ctx.set_condition(parser.conds.affected_by_anger, true),
                "SpellDamageAura" | "Zealotry" => ctx.set_condition(parser.conds.affected_by_zealotry, true),
                "DamageOverTimeAura" | "Malevolence" => ctx.set_condition(parser.conds.affected_by_malevolence, true),
                "AccuracyAndCritsAura" | "Precision" => ctx.set_condition(parser.conds.affected_by_precision, true),
                "Vitality" => ctx.set_condition(parser.conds.affected_by_vitality, true),
                "Clarity" => ctx.set_condition(parser.conds.affected_by_clarity, true),
                _ => {}
            }
            if build.game == Game::Poe1
                && matches!(
                    eff.id.as_str(),
                    "IntimidatingCry"
                        | "SeismicCry"
                        | "RallyingCry"
                        | "AncestralCry"
                        | "InfernalCry"
                        | "BattlemagesCry"
                        | "VengefulCry"
                )
            {
                res.exerting_warcry_count += 1;
            }
            if eff.is_herald() {
                res.herald_count += u32::from(counted_buffs.insert(eff.name.clone()));
                ctx.set_condition(parser.conds.affected_by_herald, true);
                let id_l = eff.id.to_ascii_lowercase();
                if id_l.contains("heraldofthunder") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_thunder, true);
                } else if id_l.contains("heraldofice") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_ice, true);
                } else if id_l.contains("heraldofash") {
                    ctx.set_condition(parser.conds.affected_by_herald_of_ash, true);
                }
            }
            if eff.is_mark() && (build.game == Game::Poe2 || curse_slots.contains_key(eff.id.as_str())) {
                ctx.set_condition(parser.conds.enemy_marked, true);
            }
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let eff_level = rank.level;
            let (mut stat_vals, lvl_row) =
                skills.eval_skill_stats(build.game, eff, eff_level, rank.quality, build.level);
            if build.game == Game::Poe2 {
                skills.add_global_stats(build.game, eff, eff_level, build.level.into(), &mut stat_vals);
            }
            let mut scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
            let reserves_life = group_bm
                || scope.flag(mod_db, s.blood_magic_reserved)
                || scope
                    .supports
                    .iter()
                    .any(|sup| matches!(sup.eff.id.as_str(), "SupportArrogance" | "SupportBloodMagic"));
            let reserves_life = reserves_life && !has_skill_data(eff, "requiresManaReservation");
            let reservation = ReservationCost::new(&scope, mod_db, &s, slot_res_eff, group_res_mult);
            let reserves = scope.has_skill_type(eff, "HasReservation")
                && !unreserved.iter().any(|(name, as_aura)| {
                    eff.name.eq_ignore_ascii_case(name) && (!as_aura || scope.has_skill_type(eff, "Aura"))
                })
                && !scope.has_skill_type(eff, "ReservationBecomesCost")
                && !scope.supports.iter().any(|sup| {
                    matches!(sup.eff.id.as_str(), "SupportEternalBlessing" | "SupportGuardiansBlessing") && scope.has_skill_type(eff, "Aura")
                });
            if build.game == Game::Poe1 && reserves && (eff.is_herald() || scope.has_skill_type(eff, "Aura")) {
                let effect = if eff.is_herald() { s.buff_effect } else { s.aura_effect };
                let base = scope.support_mana_reservation.or(lvl_row.as_ref().and_then(|l| l.mana_reservation_percent)).unwrap_or(0.0);
                let forced = scope.sum(mod_db, ModType::Base, s.mana_reservation_forced);
                let reserved = match forced > 0.0 {
                    _ if reserves_life => 0.0,
                    true => forced,
                    false => reservation.mana(base * 100.0) / 100.0,
                };
                let flat = lvl_row.as_ref().and_then(|l| l.mana_reservation_flat).filter(|_| !reserves_life && forced == 0.0);
                let flat = flat.map_or(0.0, |flat| reservation.mana(flat));
                let mana = known_mana.unwrap_or(0.0);
                let shown = if mana > 0.0 { ((mana * reserved / 100.0).ceil() + flat) / mana * 100.0 } else { reserved };
                scope.ctx.set_stat_value(s.mana_reserved_pct, if flat > 0.0 { 100.0 } else { reserved.floor() + 1.0 });
                let rounded_up = scope.more(mod_db, effect);
                scope.ctx.set_stat_value(s.mana_reserved_pct, shown.floor().min(100.0));
                res.needs_mana |= known_mana.is_none()
                    && (reserved.fract() > 0.0 || flat > 0.0)
                    && rounded_up != scope.more(mod_db, effect);
            }
            if build.game == Game::Poe1 && eff.has_skill_type("Warcry") {
                res.exerting_warcries
                    .extend(exerting_warcry(skills, &scope, mod_db, parser, eff, &stat_vals, lvl_row.as_ref()));
                let per_power = stat_vals.get("rallying_cry_weapon_damage_%_for_allies_per_5_monster_power");
                if let Some(pct) = per_power.filter(|_| scope.shares_warcry_buffs()) {
                    let inc = scope.sum(mod_db, ModType::Inc, s.buff_effect) / 100.0
                        + minion_on_self(build, mod_db, &scope.ctx, &[s.buff_effect_on_self]);
                    let on_minions = stat_vals.get("rallying_cry_buff_effect_on_minions_+%_final").copied().unwrap_or(0.0);
                    let uptime = warcry_scale(&scope, mod_db, parser, &[], (warcry_power, warcry_always), &stat_vals, lvl_row.as_ref());
                    res.rallied_minions = Some(RalliedMinions {
                        weapon_damage_pct: (pct * (warcry_power.min(30.0) / 5.0).floor()).floor(),
                        effect: (1.0 + inc) * (1.0 + on_minions / 100.0) * uptime,
                    });
                }
            }
            let aura_on_self = !scope
                .supports
                .iter()
                .any(|sup| matches!(sup.eff.id.as_str(), "SupportGenerosity" | "SupportAwakenedGenerosity"));
            let affects_player = aura_on_self && !scope.has_skill_type(eff, "AuraAffectsEnemies");
            let counts = eff.is_herald() || (scope.has_skill_type(eff, "Aura") && affects_player);
            if counts && counted_auras.insert(eff.name.trim_start_matches("Vaal ").to_string()) {
                res.aura_herald_count += 1;
            }
            let shares_warcry_buffs = scope.shares_warcry_buffs()
                && !mod_db.overlay(&[]).flag(s.cannot_gain_warcry_buffs, ctx);
            let spectre = crate::minion::raised_spectre(build, skills, gem, eff);
            for own in spectre.iter().flat_map(|def| &def.skills).filter_map(|id| skills.effects.get(id)) {
                let (own_stats, _) = skills.eval_skill_stats(build.game, own, 1, 0, build.level);
                collect_exposure(&mut res, skills, &scope, mod_db, own, &own_stats, parser, gem);
            }
            if build.game == Game::Poe1 {
                count_minions(build, skills, &scope, mod_db, parser, eff, &mut minion_counts);
                if let Some(def) = spectre {
                    for buff in def.player_buffs.iter().chain(&def.minion_buffs) {
                        if let SkillModMapping::Mod { name, ty, value: Some(v), flags, keyword_flags, tags, .. } = buff {
                            push_skill_mod(parser, mod_db, name, ty, *v, *flags, *keyword_flags, tags, 390_006);
                        }
                    }
                }
                let counted = |count: fn(&MinionCount) -> f64| minion_counts.values().map(count).sum::<f64>();
                let kinds = [
                    ("SummonedMinion", counted(|c| c.total)),
                    ("NonVaalSummonedMinion", counted(|c| c.non_vaal)),
                    ("PermanentMinion", counted(|c| c.permanent)),
                ];
                for (var, counted) in kinds {
                    if let Some(stat) = parser.named_multiplier(var) {
                        let summoned = config_number(build, &format!("multiplier{var}"));
                        let total = summoned.filter(|n| *n != 0.0).unwrap_or(counted);
                        ctx.set_stat_value(stat, total);
                        if let Some(only) = parser.cond_id("OnlyMinion").filter(|_| var == "SummonedMinion") {
                            ctx.set_condition(only, total == 1.0);
                        }
                    }
                }
                for (limit, MinionCount { total: count, .. }) in &minion_counts {
                    if limit == "ActiveGolemLimit" {
                        ctx.set_stat_value(s.active_golem_limit, *count);
                    }
                    if let Some(stat) = parser.named_multiplier(limit) {
                        ctx.set_stat_value(stat, *count);
                    }
                }
            }
            if build.game == Game::Poe2 {
                let limited = |kind: &String| skills.minions.get(kind).is_some_and(|m| m.limit.is_some());
                if eff.minion_list.iter().any(limited) || eff.rule_id().starts_with("RaiseSpectre") {
                    let total = |counts: &FxHashMap<String, MinionCount>| -> f64 {
                        counts.iter().filter(|(key, _)| !key.contains(':')).map(|(_, c)| c.total).sum()
                    };
                    let before = total(&minion_counts);
                    count_minions(build, skills, &scope, mod_db, parser, eff, &mut minion_counts);
                    if let Some(stat) =
                        parser.named_multiplier("SummonedUndeadMinion").filter(|_| eff.has_skill_type("CreatesUndeadMinion"))
                    {
                        ctx.set_stat_value(stat, ctx.stat_value(stat) + total(&minion_counts) - before);
                    }
                    if mod_db.overlay(&[]).flag(s.umbral_well, ctx) {
                        apply_umbral_well(parser, skills, mod_db, &scope, gem, eff);
                    }
                }
                publish_minion_counts(build, parser, ctx, &minion_counts);
            }
            let never_on_enemy = |tag: &SkillModTag| matches!(tag, SkillModTag::Condition { neg: true, .. });
            let auras_affect_enemies = scope.flag(mod_db, s.auras_affect_enemies)
                && ![s.self_auras_only_you, s.self_auras_not_allies, s.self_auras_linked_only]
                    .into_iter()
                    .any(|stat| scope.flag(mod_db, stat));
            let magnitude = scope.magnitude(mod_db, parser);
            let aura_scale = magnitude
                * scope.effect(
                    mod_db,
                    &[s.aura_effect, s.aura_effect_on_self, s.own_aura_effect_on_self, s.buff_effect, s.buff_effect_on_self],
                );
            let auras_reach_enemies = f64::from(!mod_db.overlay(&[]).flag(s.self_auras_only_you, ctx));
            let aura_debuff_scale = auras_reach_enemies
                * magnitude
                * scope.effect(
                    mod_db,
                    &[s.aura_effect, s.buff_effect, s.debuff_effect],
                );
            let debuff_scale = magnitude * scope.effect(mod_db, &[s.debuff_effect]);
            let buff_scale = magnitude
                * if eff.is_herald() {
                    scope.effect(
                        mod_db,
                        &[s.buff_effect, s.buff_effect_on_self, s.herald_buff_effect],
                    )
                } else {
                    scope.effect(mod_db, &[s.buff_effect, s.buff_effect_on_self])
                };
            let cast_by_totem = eff.has_skill_type("Totem")
                || eff.has_base_flag("totem")
                || scope.supports.iter().any(|sup| is_totem_support(sup.eff));
            res.has_totem |= cast_by_totem;
            if cast_by_totem && build.game == Game::Poe2 {
                let allowed = scope.sum(mod_db, ModType::Base, s.active_totem_limit)
                    + scope.sum(mod_db, ModType::Base, s.active_ballista_limit);
                let allowed = scope
                    .fixed(mod_db, s.active_totem_limit)
                    .unwrap_or_else(|| allowed * scope.more(mod_db, s.active_totem_limit));
                res.totem_limit = res.totem_limit.max(allowed);
            }
            if build.game == Game::Poe2 {
                collect_exposure(&mut res, skills, &scope, mod_db, eff, &stat_vals, parser, gem);
                collect_support_exposure(&mut res, build, skills, &scope, parser, aura_debuff_scale);
                note_exposure_source(&mut res, skills, &scope, eff, parser);
                for other in skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id) {
                    if other.id != eff.id && !other.support {
                        let rank = ranker.supported_rank(gem, other, ctx, mod_db);
                        let other_scope = SkillScope::new(&ranker, gem, other, rank, ctx, mod_db);
                        note_exposure_source(&mut res, skills, &other_scope, other, parser);
                    }
                }
                for (sup_gem, sup) in crate::skill_scope::compatible_supports(build.game, skills, grp, gem, eff) {
                    for granted in skills.granted_effects(&sup_gem.gem_id, sup_gem.variant_id.as_deref(), &sup.id) {
                        if !granted.support {
                            let rank = ranker.supported_rank(sup_gem, granted, ctx, mod_db);
                            let granted_scope = SkillScope::new(&ranker, sup_gem, granted, rank, ctx, mod_db);
                            note_exposure_source(&mut res, skills, &granted_scope, granted, parser);
                        }
                    }
                }
                res.life_reserved_pct += life_reserved_for_spirit(&scope, mod_db, parser, eff, lvl_row.as_ref(), || {
                    let curses = grp.gems.iter().filter(|gem| gem.enabled).filter_map(|gem| {
                        skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
                    });
                    let per_curse = stat_vals.get("blasphemy_base_spirit_reservation_per_socketed_curse").copied();
                    per_curse.unwrap_or(0.0) * curses.filter(|curse| curse.is_curse() && !curse.is_mark()).count() as f64
                });
            } else {
                collect_exposure(&mut res, skills, &scope, mod_db, eff, &stat_vals, parser, gem);
            }
            if let Some(kind) = PactKind::of(eff).filter(|k| res.pacts.iter().all(|p| p.kind != *k)) {
                let find = |part: &str| stat_vals.iter().find(|(k, _)| k.starts_with(part)).map_or(0.0, |(_, v)| *v);
                let level = lvl_row.as_ref();
                let cooldown = level.and_then(|l| l.cooldown).unwrap_or(4.0)
                    / scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
                let cooldown = (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
                pact_casts.push((scope.ctx.clone(), scope.local.clone()));
                res.pacts.push(Pact {
                    kind,
                    damage_more: find("pact_skill_damage_+%_final")
                        + find("pact_skill_grant_damage_+%_final")
                        + find("pact_skill_grant_damage_over_time_+%_final"),
                    beam_chains: find("pact_skill_additional_beam_only_chains"),
                    empowers: if config_choice(build, "pactMode") == Some("MAX") {
                        f64::INFINITY
                    } else {
                        find("skill_empowers_next_x_spells_cast")
                    },
                    cooldown,
                    base_cast_rate: 1.0 / eff.cast_time.max(0.05),
                    cast_speed_inc: 0.0,
                    cast_speed_more: 1.0,
                    conditional_cast_speed: Vec::new(),
                    stored_uses: level.and_then(|l| l.stored_uses).unwrap_or(1.0)
                        + scope.sum(mod_db, ModType::Base, s.additional_cooldown_uses),
                });
            }
            if eff.rule_id() == "UnleashPlayer" && res.unleash.is_none() && config_checked(build, "useStaffUnleash") {
                let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
                let cooldown = lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0) / recovery;
                res.unleash = Some(Unleash {
                    repeats: scope.sum(mod_db, ModType::Base, s.unleash_repeats),
                    cast_time: eff.cast_time,
                    speed_inc: scope.sum(mod_db, ModType::Inc, s.speed),
                    speed_more: scope.more(mod_db, s.speed),
                    cooldown: (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE,
                    cooldown_per_cast_time: scope.sum(mod_db, ModType::Base, s.unleash_cast_time_cooldown)
                        / 100.0
                        / recovery,
                });
            }
            if eff.rule_id() == "BarragePlayer" && res.barrage.is_none() {
                let stat = |name: &str| stat_vals.get(name).copied().unwrap_or(0.0);
                res.barrage = Some(Barrage {
                    repeats: stat("empower_barrage_base_number_of_barrage_repeats"),
                    repeats_per_charge: stat("empower_barrage_number_of_barrage_repeats_per_frenzy_charge")
                        * scope.ctx.stat_value(s.consumed_frenzy_charge_effect)
                        / 100.0,
                    repeat_damage: 1.0 - stat("empower_barrage_damage_-%_final_with_repeated_projectiles") / 100.0,
                    cooldown: lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0),
                    cooldown_per_attack_time: stat("empower_barrage_cooldown_%_of_attack_time") / 100.0,
                    max_cooldown: stat("empowered_barrage_maximum_cooldown_ms") / 1000.0,
                    recovery: scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05),
                });
            }
            let empowering = match eff.rule_id() {
                "InfernalCryPlayer" => {
                    Some((&mut res.infernal_cry, "infernal_cry_exerted_attack_all_damage_%_to_gain_as_fire_%"))
                }
                "WhispersOfTheDamnedPlayer" => {
                    Some((&mut res.whispers_of_the_damned, "dark_whispers_cry_gain_all_damage_%_as_chaos"))
                }
                "WolfArcticHowlPlayer" if config_checked(build, "arcticHowlFrozenEnemy") => {
                    Some((&mut res.arctic_howl, "wolf_warcry_empowered_attack_cold_damage_min_per_5_power_up_to_cap"))
                }
                _ => None,
            };
            if let Some((warcry, gain_stat)) = empowering.filter(|(warcry, _)| warcry.gain <= 0.0) {
                let power = config_number(build, "multiplierWarcryPower").unwrap_or_else(|| {
                    let base = if enemy_is_boss { 20.0 } else { 0.0 };
                    let counted: f64 = base * (1.0 + scope.sum(mod_db, ModType::Inc, s.warcry_power) / 100.0);
                    counted.max(scope.sum(mod_db, ModType::Base, s.minimum_warcry_power))
                });
                *warcry = empowering_warcry(&scope, mod_db, &s, &stat_vals, lvl_row.as_ref(), gain_stat, power);
            }
            let is_main_name = main_name == Some(eff.name.as_str());
            if is_main_name && scope.has_skill_type(eff, "HasReservation") {
                res.main_skill_life = Some((0.0, 0.0));
            }
            if build.game == Game::Poe1 && reserves {
                if let Some(row) = lvl_row.as_ref() {
                    let forced_pct = stat_vals
                        .get("active_skill_always_reserves_unmodifiable_X%_of_mana")
                        .copied()
                        .unwrap_or_else(|| scope.sum(mod_db, ModType::Base, s.mana_reservation_forced));
                    let mut m_pct = if forced_pct > 0.0 {
                        0.0
                    } else {
                        scope.support_mana_reservation.or(row.mana_reservation_percent).unwrap_or(0.0)
                    };
                    let mined_by_support = scope.has_skill_type(eff, "RemoteMined") && !eff.has_skill_type("RemoteMined");
                    let mut m_flat = if mined_by_support {
                        row.mana_cost.unwrap_or(0.0)
                    } else {
                        row.mana_reservation_flat.unwrap_or(0.0)
                    };
                    if reserves_life {
                        res.life_reserved_pct += forced_pct;
                    } else {
                        res.mana_reserved_pct += forced_pct;
                    }
                    let written_pct = scope.support_mana_reservation.or(row.mana_reservation_percent).unwrap_or(0.0);
                    let mut l_pct = row.life_reservation_percent.unwrap_or(0.0);
                    let mut l_flat = if mined_by_support {
                        row.life_cost.unwrap_or(0.0)
                    } else {
                        row.life_reservation_flat.unwrap_or(0.0)
                    };
                    if reserves_life {
                        l_pct += m_pct;
                        l_flat += m_flat;
                        m_pct = 0.0;
                        m_flat = 0.0;
                    }
                    let mines = gem.skill_mine_count.filter(|_| scope.has_skill_type(eff, "RemoteMined")).map_or(1.0, f64::from);
                    res.mana_reserved_pct += mines * reservation.mana(m_pct * 100.0) / 100.0;
                    res.mana_reserved_flat += mines * reservation.mana(m_flat);
                    res.life_reserved_pct += mines * reservation.life(l_pct * 100.0) / 100.0;
                    res.life_reserved_flat += mines * reservation.life(l_flat);
                    let shares = [
                        (Pool::Life, false, l_flat, mines * reservation.life(l_flat)),
                        (Pool::Life, true, l_pct, mines * reservation.life(l_pct * 100.0) / 100.0),
                        (Pool::Mana, false, m_flat, mines * reservation.mana(m_flat)),
                        (Pool::Mana, true, m_pct, mines * reservation.mana(m_pct * 100.0) / 100.0),
                        (Pool::Mana, true, written_pct, forced_pct),
                    ];
                    for (pool, is_percent, base, reserved) in shares.into_iter().filter(|(.., reserved)| *reserved != 0.0) {
                        let (efficiency, efficiency_more) = if pool == Pool::Life { reservation.life } else { reservation.mana };
                        let scale = if pool == Pool::Life { reservation.life_scale } else { reservation.mana_scale };
                        res.by_skill.push(SkillReservation {
                            skill: eff.name.clone(),
                            pool,
                            is_percent,
                            base,
                            multiplier: reservation.multiplier,
                            increased: scale[0],
                            more: scale[1] * scale[2],
                            efficiency,
                            efficiency_more,
                            count: None,
                            reserved,
                        });
                    }
                    if is_main_name {
                        res.main_skill_life =
                            Some((mines * reservation.life(l_pct * 100.0) / 100.0, mines * reservation.life(l_flat)));
                    }
                }
            }
            if build.game == Game::Poe1 {
                if scope.supports.iter().any(|sup| sup.eff.rule_id() == "SupportArcaneSurge") {
                    ctx.set_condition(parser.conds.arcane_surge, true);
                }
                let bots = eff.rule_id() == "SummonSkitterbots";
                let guaranteed_chill = bots || eff.has_skill_type("ChillingArea") || eff.has_skill_type("NonHitChill");
                if guaranteed_chill {
                    let own = scope.sum(&ModDb::default(), ModType::Inc, s.enemy_chill_effect);
                    if bots {
                        let inc = own + scope.sum(mod_db, ModType::Inc, s.skitterbot_ailment_effect);
                        res.enemy_chill = res.enemy_chill.max(10.0 * (1.0 + inc / 100.0));
                    } else {
                        let own_more = scope.more(&ModDb::default(), s.enemy_chill_effect);
                        chilling_skills.push((scope.ctx.clone(), own, own_more));
                    }
                    ctx.set_condition(parser.conds.enemy_chilled, true);
                }
                if scope.supports.iter().any(|sup| sup.eff.rule_id() == "SupportCombustion")
                    && ctx.condition(parser.conds.enemy_ignited)
                    && deals_damage(build, skills, gem, eff)
                    && !std::mem::replace(&mut combustion_applied, true)
                {
                    mod_db.add(Modifier::new(s.enemy_fire_resist, ModType::Base, -10.0).with_source(390_004));
                }
                let configured = config_number(build, "conditionEnemyChilledEffect").unwrap_or(0.0) > 0.0;
                if (guaranteed_chill || configured) && scope.supports.iter().any(|sup| sup.eff.rule_id() == "SupportBonechill") {
                    mod_db.add(Modifier::new(s.chill_cold_taken, ModType::Flag, 1.0).with_source(390_003));
                }
            }
            if matches!(eff.rule_id(), "VaalLightningTrap" | "TriggeredShockedGround") && config_checked(build, "conditionEnemyOnShockedGround") {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                let scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
                let effect = 1.0 + scope.sum(mod_db, ModType::Inc, s.enemy_shock_effect) / 100.0;
                let (own_stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                let ground = own_stats.get("shocked_ground_base_magnitude_override").copied().unwrap_or(15.0);
                mod_db.add(Modifier::new(s.shock_override, ModType::Base, ground * effect).with_source(390_001));
            }
            let fleshrend = config_number(build, "fleshrendStacks").unwrap_or(0.0).min(3.0);
            if eff.rule_id() == "PactOfGhorr" && fleshrend > 0.0 {
                let taken = skills.effects.get("TriggeredBloodrend").map_or(0.0, |own| {
                    let (own_stats, _) = skills.eval_skill_stats(build.game, own, 1, 0, build.level);
                    own_stats.get("bloodrend_debuff_damage_over_time_taken_+%_per_stack").copied().unwrap_or(0.0)
                });
                push_skill_mod(parser, mod_db, "Enemy:DamageTakenOverTime", "INC", taken * fleshrend, 0, 0, &[], 390_012);
            }
            if eff.rule_id() == "MantraOfDestructionPlayer" && config_checked(build, "mantraOfDestructionEmpowered") {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                let (own_stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                let gain = own_stats.get("mantra_of_destruction_grant_all_damage_%_to_gain_as_chaos_with_attacks").copied().unwrap_or(0.0);
                let mut chaos = Modifier::new(s.all_as_extra_chaos, ModType::Base, gain)
                    .with_flags(ModFlags::ATTACK | ModFlags::QUARTERSTAFF, KeywordFlags::empty())
                    .with_source(390_013);
                let locus = parser.cond_id(&crate::cache_bridge::skill_name_cond("frozen locus"));
                chaos.tags.extend(locus.map(|id| ModTag::Condition { id, neg: true }));
                mod_db.add(chaos);
            }
            if eff.minion_list.iter().any(|kind| kind == "WaterDjinn") && config_checked(build, "navirasEmbraceActive") {
                let bubble = skills.effects.get("WaterBubbleWaterDjinn").filter(|_| mod_db.slice(s.frost_shield_life).is_empty());
                if let Some(bubble) = bubble {
                    let (own_stats, _) = skills.eval_skill_stats(build.game, bubble, 1, 0, build.level);
                    let stat = |name: &str| own_stats.get(name).copied().unwrap_or(0.0);
                    let absorbed = stat("water_djinn_water_bubble_absorb_damage_%_enemy_outside_bubble");
                    let health = stat("water_djinn_water_bubble_health_per_100_mana_on_target");
                    let per_mana = [SkillModTag::PerStat { stat: "Mana".to_string(), div: 100.0, div_var: None }];
                    push_skill_mod(parser, mod_db, "FrostGlobeDamageMitigation", "BASE", absorbed, 0, 0, &[], 390_014);
                    push_skill_mod(parser, mod_db, "FrostGlobeHealth", "BASE", health, 0, 0, &per_mana, 390_014);
                }
            }
            if eff.rule_id() == "VaalArc" && config_checked(build, "buffVaalArcLuckyHits") {
                if let Some(id) = parser.cond_id(&crate::cache_bridge::skill_name_cond("arc")) {
                    let lucky = Modifier::new(s.lucky_hits, ModType::Flag, 1.0).with_source(900_000);
                    mod_db.add(lucky.with_tag(ModTag::Condition { id, neg: false }));
                }
            }
            if eff.rule_id() == "SummonSkitterbots" {
                ctx.set_condition(parser.conds.enemy_shocked, true);
                ctx.set_condition(parser.conds.enemy_chilled, true);
                if build.game == Game::Poe1 {
                    let scope = SkillScope::new(&ranker, gem, eff, ranker.supported_rank(gem, eff, ctx, mod_db), ctx, mod_db);
                    let bot_effect = scope.sum(mod_db, ModType::Inc, s.skitterbot_ailment_effect);
                    let inc = bot_effect + scope.sum(&ModDb::default(), ModType::Inc, s.enemy_shock_effect);
                    if mod_db.overlay(&[]).flag(s.skitterbots_affect_player, ctx)
                        && !mod_db.overlay(&[]).flag(s.skitterbots_cannot_chill, ctx)
                    {
                        let inc = bot_effect + scope.sum(&ModDb::default(), ModType::Inc, s.enemy_chill_effect);
                        res.self_chill = Some(10.0 * (1.0 + inc / 100.0));
                        res.self_bonechill = scope.supports.iter().any(|sup| sup.eff.rule_id() == "SupportBonechill");
                    }
                    let bots_hit_player = mod_db.overlay(&[]).flag(s.skitterbots_affect_player, ctx);
                    if bots_hit_player {
                        res.self_shock = 15.0 * (1.0 + inc / 100.0);
                    }
                    if mod_db.overlay(&[]).flag(s.scorching_skitterbot, ctx) {
                        let inc = bot_effect + scope.sum(&ModDb::default(), ModType::Inc, s.enemy_scorch_effect);
                        mod_db.add(
                            Modifier::new(s.scorch_override, ModType::Base, 10.0 * (1.0 + inc / 100.0)).with_source(390_002),
                        );
                        ctx.set_condition(parser.conds.enemy_scorched, true);
                        if bots_hit_player {
                            res.self_scorch = 10.0 * (1.0 + inc / 100.0);
                        }
                    }
                    mod_db.add(
                        Modifier::new(s.shock_override, ModType::Base, 15.0 * (1.0 + inc / 100.0)).with_source(390_001),
                    );
                }
            }
            let src_id = BUFF_SOURCES.start + (g_idx as u32) * 100 + gem_idx as u32;
            let granted_by_supports: Vec<[&GrantedEffectDef; 2]> = active_candidates(build, skills, grp)
                .0
                .into_iter()
                .filter(|c| build.game == Game::Poe2 && std::ptr::eq(c.gem, gem))
                .filter_map(|c| Some([c.inherits_level_of?, c.eff]))
                .collect();
            for &[parent, granted] in &granted_by_supports {
                if applied_skills.insert(granted.id.as_str()) {
                    apply_own_buffs(&ranker, gem, [parent, granted], ctx, mod_db, src_id);
                }
            }
            let extra_scopes: Vec<SkillScope> = skills
                .granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id)
                .filter(|extra| extra.id != eff.id && !extra.support && !eff.has_skill_type("Vaal"))
                .filter(|extra| gem.enable_global[0] || !(extra.has_skill_type("Vaal") && extra.has_global_effect()))
                .chain(granted_by_supports.into_iter().map(|[_, granted]| granted))
                .map(|extra| {
                    SkillScope::new(&ranker, gem, extra, ranker.supported_rank(gem, extra, ctx, mod_db), ctx, mod_db)
                })
                .collect();
            let supports = std::iter::once(&scope).chain(&extra_scopes).flat_map(|scope| &scope.supports);
            for (idx, sup) in supports.enumerate() {
                let sup_id = sup.eff.id.as_str();
                let buff_held_by_totem =
                    cast_by_totem && build.game == Game::Poe1 && sup_id != "SupportSummonPhantasm";
                let is_new = if buff_held_by_totem {
                    !applied_skills.contains(sup_id) && totem_supports.insert(sup_id)
                } else {
                    applied_skills.insert(sup_id)
                };
                if !is_new {
                    continue;
                }
                let debuffs_done = !buff_held_by_totem && totem_supports.contains(sup_id);
                let (sup_stats, _) = skills.eval_skill_stats(
                    build.game,
                    sup.eff,
                    sup.rank.level,
                    sup.rank.quality,
                    build.level,
                );
                let has_minion = build.game == Game::Poe1 || crate::minion::summons_minion(build, eff);
                let first_loyal = loyalty_share <= 0.0;
                for (stat_name, val) in sup_stats {
                    if stat_name == "support_loyalty_parent_damage_takes_%_from_companion_life" && has_minion {
                        loyalty_share = loyalty_share.max(val);
                    }
                    if stat_name == "loyalty_%_of_redirected_damage_recouped_as_life_for_owner" && has_minion && first_loyal {
                        loyalty_recoup = val;
                    }
                    for m in skills.stat_mappings(sup.eff, &stat_name).unwrap_or(&[]) {
                        if matches!(m, SkillModMapping::Flag { name, .. } if name == "Condition:Crushed") {
                            mod_db.add(Modifier::new(s.enemy_crushed, ModType::Flag, 1.0).with_source(350_000));
                        }
                        if let SkillModMapping::Flag { name, global_effect: Some(ge_type), tags } = m {
                            if ge_type == "Buff" && !buff_held_by_totem {
                                push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, tags, 350_000);
                            }
                        }
                        let SkillModMapping::Mod {
                            name,
                            ty,
                            value,
                            flags,
                            keyword_flags,
                            global_effect: Some(ge_type),
                            buff_name,
                            div,
                            mult,
                            tags,
                            ..
                        } = m
                        else {
                            continue;
                        };
                        if debuffs_done && ge_type != "Buff" {
                            continue;
                        }
                        if ge_type == "Debuff" {
                            let mut stacks = 1.0;
                            let mut most = f64::INFINITY;
                            let enemy_ready = tags.iter().all(|tag| match tag {
                                SkillModTag::Multiplier { var, limit, .. } => {
                                    let held = match var.as_str() {
                                        "RuptureStack" => config_number(build, "multiplierRuptureStacks").unwrap_or(0.0),
                                        _ => parser.named_multiplier(var).map_or(0.0, |stat| ctx.stat_value(stat)),
                                    };
                                    stacks = held.min(limit.unwrap_or(f64::INFINITY));
                                    stacks > 0.0
                                }
                                SkillModTag::TotalLimit(limit) => {
                                    most = *limit;
                                    true
                                }
                                SkillModTag::Condition { var, neg } => parser
                                    .cond_id(&format!("Enemy{var}"))
                                    .is_some_and(|cond| ctx.condition(cond) != *neg),
                                _ => false,
                            });
                            if enemy_ready {
                                let value = (value.unwrap_or(val) * (*mult) / (*div).max(1e-9) * stacks).min(most);
                                let target = format!("Enemy:{name}");
                                push_skill_mod(parser, mod_db, &target, ty, value, *flags, *keyword_flags, &[], 350_000);
                            }
                            continue;
                        }
                        if ge_type == "AuraDebuff" && build.game == Game::Poe2 {
                            let scale = scope.effect(mod_db, &[s.aura_effect, s.buff_effect, s.debuff_effect]);
                            let value = scale_buff_value(fine_name(name, ty), value.unwrap_or(val) * (*mult) / (*div).max(1e-9), scale);
                            let target = format!("Enemy:{name}");
                            push_skill_mod(parser, mod_db, &target, ty, value, *flags, *keyword_flags, tags, 350_000);
                            continue;
                        }
                        if ge_type != "Buff" || buff_held_by_totem {
                            continue;
                        }
                        let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                        let scale = mod_db_effect(mod_db, ctx, &[s.buff_effect_on_self, s.buff_effect]);
                        let scaled = scale_buff_value(fine_name(name, ty), base_v, scale);
                        let mut added = scaled;
                        let shared_name = buff_name.as_deref().filter(|_| scaled > 0.0);
                        if let (Some(buff), "BASE" | "INC") = (shared_name, ty.as_str()) {
                            let best = named_buffs.entry((buff, format!("{name} {ty} {flags} {keyword_flags} {tags:?}"))).or_insert(0.0);
                            added = (scaled - *best).max(0.0);
                            *best = best.max(scaled);
                        }
                        push_skill_mod(
                            parser,
                            mod_db,
                            name,
                            ty,
                            added,
                            *flags,
                            *keyword_flags,
                            tags,
                            350_000 + (g_idx as u32) * 100 + idx as u32,
                        );
                    }
                }
            }
            let curse_slot = curse_slots.get(eff.id.as_str());
            if curse_slot.is_some_and(|&socket| socket != (g_idx, gem_idx)) {
                continue;
            }
            let ally_aura = ally_auras.get(eff.id.as_str());
            let outshone = ally_aura.is_some_and(|&socket| socket != (g_idx, gem_idx));
            if ally_aura.is_none() || outshone {
                if aura_slots.get(eff.id.as_str()).is_some_and(|&socket| socket != (g_idx, gem_idx)) {
                    continue;
                }
                let repeated_golem = build.game == Game::Poe1 && eff.has_skill_type("Golem");
                if !applied_skills.insert(eff.id.as_str()) && !repeated_golem {
                    continue;
                }
            }

            if eff.is_curse() || eff.is_mark() {
                let is_mark = eff.is_mark();
                if let Some(cond) = parser.cond_id(&format!("SelfCast{}", eff.name.replace(' ', ""))) {
                    let passive = ["Triggered", "Aura"]
                        .iter()
                        .any(|t| eff.has_skill_type(t) || scope.supports.iter().any(|sup| sup.eff.add_skill_types.iter().any(|a| a == t)));
                    ctx.set_condition(cond, !passive && gem_idx < own_skills);
                }
                let self_only = format!("balanceOfTerrorSelfCast{}", eff.name.replace(' ', ""));
                if build.game == Game::Poe1 && !is_mark && config_checked(build, &self_only) {
                    continue;
                }
                if curse_slot.is_none() && (build.game == Game::Poe1 || !is_mark) {
                    continue;
                }
                let as_aura = build.game == Game::Poe1
                    && scope.has_skill_type(eff, "Aura")
                    && !scope.has_skill_type(eff, "RemoteMined");
                let only_on_self = as_aura
                    && (mod_db.overlay(&[]).flag(s.self_auras_only_you, ctx) || scope.flag(mod_db, s.self_auras_linked_only));
                let stops_crits = scope.supports.iter().any(|sup| {
                    sup.eff.stats.iter().filter_map(|stat| skills.stat_mappings(sup.eff, stat)).flatten().any(|m| {
                        matches!(m, SkillModMapping::Flag { name, global_effect: Some(kind), .. } if name == "NeverCrit" && kind == "Curse")
                    })
                });
                if stops_crits && !only_on_self {
                    mod_db.add(Modifier::new(s.enemy_never_crit, ModType::Flag, 1.0).with_source(src_id));
                }
                let buff_only = build.game == Game::Poe2 && is_mark && mark_slot != Some((g_idx, gem_idx));
                let mut applied_any = false;
                let aura_inc = if as_aura { scope.sum(mod_db, ModType::Inc, s.aura_effect) } else { 0.0 };
                let profaned = build.game == Game::Poe1 && config_checked(build, "conditionEnemyOnProfaneGround");
                let by_minion = gem_idx >= own_skills;
                let own_inc = if by_minion {
                    scope.gem_sum(ModType::Inc, s.curse_effect)
                } else {
                    scope.sum(mod_db, ModType::Inc, s.curse_effect)
                };
                let curse_inc = own_inc + aura_inc + if profaned { 10.0 } else { 0.0 };
                let scale = magnitude
                    * f64::from(!only_on_self)
                    * (1.0 + curse_inc / 100.0).max(0.0)
                    * scope.more(mod_db, s.curse_effect)
                    * if is_mark { 1.0 } else { boss_curse_mult };
                for (stat_name, val) in &stat_vals {
                    let Some(mappings) = skills.stat_mappings(eff, stat_name) else {
                        continue;
                    };
                    for m in mappings {
                        if let SkillModMapping::Mod {
                            name,
                            ty,
                            value,
                            flags,
                            keyword_flags,
                            div,
                            mult,
                            tags,
                            global_effect,
                            ..
                        } = m
                        {
                            let unmet = tags.iter().any(|tag| match tag {
                                SkillModTag::Condition { var, neg } if var == "LowLife" => {
                                    ctx.condition(parser.conds.enemy_low_life) == *neg
                                }
                                SkillModTag::Condition { var, neg } if var == "RareOrUnique" => {
                                    (enemy_is_boss || ctx.condition(parser.conds.enemy_rare_or_unique)) == *neg
                                }
                                _ => false,
                            });
                            if unmet || buff_only && global_effect.as_deref() != Some("Buff") {
                                continue;
                            }
                            let base_v = value.unwrap_or(*val) * (*mult) / (*div).max(1e-9);
                            let scaled = match build.game {
                                Game::Poe1 => scale_buff_value(fine_name(name, ty), base_v, scale),
                                Game::Poe2 => (base_v * scale).round(),
                            };
                            let s = parser.stats;
                            let target = match name.as_str() {
                                "FireResist" => Some((s.enemy_fire_resist, ModType::Base)),
                                "ColdResist" => Some((s.enemy_cold_resist, ModType::Base)),
                                "LightningResist" => Some((s.enemy_lightning_resist, ModType::Base)),
                                "ChaosResist" => Some((s.enemy_chaos_resist, ModType::Base)),
                                "TemporalChainsActionSpeed" => Some((s.enemy_temporal_chains, ModType::Inc)),
                                "ElementalResist" => {
                                    for st in [s.enemy_fire_resist, s.enemy_cold_resist, s.enemy_lightning_resist] {
                                        mod_db.add(Modifier::new(st, ModType::Base, scaled).with_source(src_id));
                                    }
                                    applied_any = true;
                                    None
                                }
                                "Damage" if !tags.iter().any(|t| matches!(t, SkillModTag::Multiplier { .. })) => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_damage, mty))
                                }
                                "DamageTaken" if eff.rule_id() == "WolfPounceMarkPlayer" => {
                                    let cap = stat_vals.get("skill_wolf_mark_damage_taken_+%_cap").copied().unwrap_or(0.0);
                                    if let Some(stat) = parser.named_multiplier("MinionPresenceCount") {
                                        mod_db.add(
                                            Modifier::new(s.enemy_damage_taken, ModType::Inc, scaled)
                                                .with_tag(ModTag::Multiplier { stat, div: 1.0, limit: None })
                                                .with_tag(ModTag::TotalLimit((cap * scale).round()))
                                                .with_source(src_id),
                                        );
                                    }
                                    None
                                }
                                "DamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_damage_taken, mty))
                                }
                                "Accuracy" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_accuracy_mod, mty))
                                }
                                "ProjectileDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_proj_taken, mty))
                                }
                                "PhysicalDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_phys_taken, mty))
                                }
                                "ChaosDamageTaken" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_chaos_taken, mty))
                                }
                                "SelfPhysicalMin" | "SelfPhysicalMax" if build.game == Game::Poe1 => {
                                    let own = name.trim_start_matches("Self");
                                    push_skill_mod(parser, mod_db, own, ty, scaled, 0, 0, &[], src_id);
                                    let mut shared = ModDb::default();
                                    push_skill_mod(parser, &mut shared, own, ty, scaled, 0, 0, &[], src_id);
                                    mod_db.extend(shared.into_modifiers().into_iter().map(Modifier::on_ally));
                                    applied_any = true;
                                    None
                                }
                                "FreezeBuildup" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_freeze_buildup, mty))
                                }
                                "PhysicalDamageReduction" => Some((s.enemy_own_phys_reduction, ModType::Base)),
                                "IgnoreArmour" => Some((s.enemy_ignored_armour, ModType::Base)),
                                "BuffExpireFaster" => Some((s.enemy_buff_expire, ModType::More)),
                                "SelfExtraCritChance" | "SelfCritChance" => Some((s.enemy_crit_chance_taken, ModType::Base)),
                                "SelfCritMultiplier" => Some((s.enemy_crit_multi_taken, ModType::Base)),
                                "SelfBleedChance" => Some((s.enemy_self_bleed_chance, ModType::Base)),
                                "SelfPoisonChance" => Some((s.enemy_self_poison_chance, ModType::Base)),
                                "SelfIgniteChance" => Some((s.enemy_self_ignite_chance, ModType::Base)),
                                "SelfIgniteDuration" | "SelfElementalAilmentDuration" => {
                                    let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                    Some((s.enemy_self_ignite_duration, mty))
                                }
                                "SelfDamageLifeLeech" | "SelfDamageManaLeech" | "SelfLifeOnHit" | "SelfManaOnHit" | "SelfShockChance"
                                | "SelfFreezeChance" | "SelfShockDuration" | "SelfFreezeDuration" => {
                                    push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), ty, scaled, *flags, *keyword_flags, &[], src_id);
                                    applied_any = true;
                                    None
                                }
                                "IgniteDpsAsBurningGround" => Some((s.ignite_as_ground, ModType::Override)),
                                "PoisonDpsAsCausticGround" => Some((s.poison_as_ground, ModType::Override)),
                                _ => {
                                    if is_mark && name.starts_with("DamageGainAs") {
                                        let scaled = if global_effect.as_deref() == Some("Buff") {
                                            scale_buff_value(name, base_v, buff_scale)
                                        } else {
                                            scaled
                                        };
                                        push_skill_mod(
                                            parser,
                                            mod_db,
                                            name,
                                            ty,
                                            scaled,
                                            *flags,
                                            *keyword_flags,
                                            tags,
                                            src_id,
                                        );
                                        applied_any = true;
                                    }
                                    None
                                }
                            };
                            if let Some((st, mty)) = target {
                                mod_db.add(Modifier::new(st, mty, scaled).with_source(src_id));
                                applied_any = true;
                            }
                        }
                    }
                }
                let counts = match build.game {
                    Game::Poe1 => !only_on_self,
                    Game::Poe2 => applied_any && !is_mark,
                };
                if counts {
                    curses_applied += 1;
                    if let Some(stat) = parser.named_multiplier("CurseOnEnemy") {
                        ctx.set_stat_value(stat, curses_applied as f64);
                    }
                    if let Some(cursed) = parser.cond_id("EnemyCursed") {
                        ctx.set_condition(cursed, true);
                    }
                }
                continue;
            }

            if let Some(&archmage_pct) = stat_vals.get("all_damage_%_to_gain_as_lightning_per_100_max_mana") {
                mod_db.add(
                    Modifier::new(
                        parser.stats.archmage_extra_lightning_per_100_mana,
                        ModType::Base,
                        archmage_pct,
                    )
                    .with_source(src_id),
                );
            } else if eff.rule_id() == "ArchmagePlayer" && eff.local_stat_map.is_empty() {
                if let Some(&archmage_pct) = stat_vals.get(
                    "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
                ) {
                    mod_db.add(
                        Modifier::new(
                            parser.stats.archmage_extra_lightning_per_100_mana,
                            ModType::Base,
                            archmage_pct,
                        )
                        .with_source(src_id),
                    );
                }
            }
            if eff.rule_id() == "SorceryWardPlayer" {
                let pct = stat_vals
                    .get("aegis_unique_shield_max_value_from_%_armour_evasion")
                    .copied()
                    .unwrap_or(30.0);
                mod_db.add(
                    Modifier::new(parser.stats.sorcery_ward_pct, ModType::Override, pct)
                        .with_source(src_id),
                );
            }
            if GUARD_SKILLS.contains(&eff.rule_id()) && !eff.has_skill_type("Vaal") && std::mem::replace(&mut res.guard_skill_used, true) {
                continue;
            }
            if eff.rule_id() == "ArcaneCloak" {
                let consume_pct = stat_vals
                    .get("arcane_cloak_consume_%_of_mana")
                    .copied()
                    .unwrap_or(64.0);
                let gain_pct = stat_vals
                    .get("arcane_cloak_gain_%_of_consumed_mana_as_lightning_damage")
                    .copied()
                    .unwrap_or(14.0);
                let absorb_rate = stat_vals
                    .get("arcane_cloak_damage_absorbed_%")
                    .copied()
                    .unwrap_or(75.0);
                if config_checked(build, "arcaneCloakUsedRecentlyCheck") {
                    res.cloak_mana_spent = parser.named_multiplier("ManaSpentRecently").map(|stat| (stat, consume_pct));
                }
                let buff_eff = 1.0
                    + stat_vals.get("skill_buff_effect_+%").copied().unwrap_or(0.0) / 100.0;
                let dmg_pct = (consume_pct / 100.0) * gain_pct * buff_eff;
                if dmg_pct > 0.0 {
                    for st in [parser.stats.lightning_min, parser.stats.lightning_max] {
                        mod_db.add(
                            Modifier::new(st, ModType::Base, 1.0)
                                .with_tag(ModTag::PercentStat {
                                    stat: parser.stats.mana_unreserved,
                                    percent: dmg_pct,
                                })
                                .with_source(src_id),
                        );
                    }
                }
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, 1.0)
                        .with_tag(ModTag::PercentStat {
                            stat: parser.stats.mana_unreserved,
                            percent: consume_pct,
                        })
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, absorb_rate)
                        .with_source(src_id),
                );
            }
            if matches!(eff.rule_id(), "MoltenShell" | "VaalMoltenShell") {
                if let Some(&arm) = stat_vals.get("base_physical_damage_reduction_rating") {
                    mod_db.add(
                        Modifier::new(parser.stats.armour, ModType::Base, arm).with_source(src_id),
                    );
                }
                let pct = stat_vals
                    .get("molten_shell_damage_absorb_limit_%_of_armour")
                    .copied()
                    .unwrap_or(10.0);
                let max_absorb = stat_vals.get("molten_shell_max_damage_absorbed").copied().unwrap_or(f64::INFINITY);
                let rate = stat_vals
                    .get("molten_shell_damage_absorbed_%")
                    .copied()
                    .unwrap_or(75.0);
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, 1.0)
                        .with_tag(ModTag::UnroundedPercentStat {
                            stat: parser.stats.armour,
                            percent: pct,
                        })
                        .with_tag(ModTag::TotalLimit(max_absorb))
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, rate)
                        .with_source(src_id),
                );
            }
            if matches!(eff.rule_id(), "Steelskin" | "QuickGuard") {
                let lim = stat_vals
                    .get("steelskin_damage_absorb_limit")
                    .or_else(|| stat_vals.get("quick_guard_damage_absorb_limit"))
                    .copied()
                    .unwrap_or(2209.0);
                let rate = stat_vals
                    .get("steelskin_damage_absorbed_%")
                    .or_else(|| stat_vals.get("quick_guard_damage_absorbed_%"))
                    .copied()
                    .unwrap_or(70.0);
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_limit, ModType::Base, lim)
                        .with_source(src_id),
                );
                mod_db.add(
                    Modifier::new(parser.stats.guard_absorb_rate, ModType::Override, rate)
                        .with_source(src_id),
                );
                if eff.rule_id() == "QuickGuard" {
                    push_skill_mod(parser, mod_db, "AvoidBleed", "BASE", 100.0, 0, 0, &[], src_id);
                }
            }

            if eff.rule_id() == "ArchonOfChayulaPlayer" {
                if !config_checked(build, "archonOfChayulaActive") {
                    continue;
                }
                let more_v = 20.0 + (0.25 * gem.quality as f64).trunc();
                mod_db.add(Modifier::new(parser.stats.phys_damage, ModType::More, more_v).with_source(src_id));
                mod_db.add(Modifier::new(parser.stats.chaos_damage, ModType::More, more_v).with_source(src_id));
                continue;
            }
            if eff.rule_id() == "IntoTheBreachPlayer" {
                let base_gain = stat_vals.get("breach_flame_chaos_addition_%").copied().unwrap_or(7.0);
                let flames = mod_db.overlay(&[]);
                if flames.flag(s.breach_effect_red, ctx) || flames.flag(s.breach_effect_blue, ctx) {
                    continue;
                }
                let doubled = if flames.flag(s.breach_effect_doubled, ctx) { 2.0 } else { 1.0 };
                let stacks = config_number(build, "purpleFlameStacks").unwrap_or(10.0).min(10.0);
                let rem_mult = scope.effect(mod_db, &[s.remnant_effect]).max(0.0);
                let ally_gain = (base_gain * rem_mult).floor() * stacks;
                let only_allies = scope.flag(mod_db, s.remnants_only_allies);
                if only_allies || scope.flag(mod_db, s.remnants_reach_allies) {
                    let shared = Modifier::new(s.all_as_extra_chaos, ModType::Base, ally_gain).with_source(src_id);
                    mod_db.add(beyond_hidden_minions(parser, shared));
                }
                if only_allies {
                    continue;
                }
                let total_gain = (base_gain * rem_mult * doubled).floor() * stacks;
                if total_gain > 0.0 {
                    mod_db.add(
                        Modifier::new(parser.stats.all_as_extra_chaos, ModType::Base, total_gain)
                            .with_source(src_id),
                    );
                }
                continue;
            }
            if eff.rule_id() == "Pride" {
                let key = if pride_max_effect {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%_max"
                } else {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%"
                };
                if let Some(&v) = stat_vals.get(key) {
                    let p_scale = auras_reach_enemies
                        * scope.effect(mod_db, &[s.aura_effect, s.buff_effect, s.debuff_effect, s.pride_aura_effect]);
                    mod_db.add(
                        Modifier::new(parser.stats.enemy_phys_taken, ModType::More, scale_buff_value("", v, p_scale))
                            .with_source(src_id),
                    );
                }
                continue;
            }
            let has_data = |wanted: &str| has_skill_data(eff, wanted);
            let buffs_minions = has_data("buffMinions") || has_data("buffAllies");
            let only_minions = build.game == Game::Poe1 && !has_data("buffAllies");
            let offering = eff.has_skill_type("Offering");
            let buffs_player = !has_data("buffNotPlayer")
                || (offering && mod_db.overlay(&[]).flag(s.offerings_affect_player, ctx));
            let buff_scale = if offering {
                magnitude * scope.effect(mod_db, &[s.buff_effect, s.buff_effect_on_self, s.offering_effect_on_player])
            } else {
                buff_scale
            };
            let on_minion = |inc: f64, stats: &[StatId]| {
                let more: f64 = stats.iter().map(|&stat| scope.more(mod_db, stat)).product();
                magnitude * (scope.effect(mod_db, stats) / more + inc) * more
            };
            let minion_buff_scale = on_minion(minion_on_self(build, mod_db, &scope.ctx, &[s.buff_effect_on_self]), &[s.buff_effect]);
            let minion_aura_scale = on_minion(
                minion_on_self(build, mod_db, &scope.ctx, &[s.buff_effect_on_self, s.aura_effect_on_self]),
                &[s.aura_effect, s.buff_effect],
            );
            let through_flame_wall = ["FlameWallAddedDamage", "FlameWallInfused"].map(|var| parser.cond_id(var));
            let mut is_buff_aura = false;
            let sigil_stages = config_number(build, "sigilOfPowerStages").unwrap_or(0.0);
            let sigil_at_maximum = stat_vals.get("circle_of_power_max_stages").is_some_and(|&most| sigil_stages >= most);
            for (stat_name, &val) in &stat_vals {
                if stat_name.ends_with("while_accumulating_poison") && infecting {
                    continue;
                }
                if golem_buffs.get(&(eff.id.as_str(), stat_name.to_string())).is_some_and(|&(_, socket)| socket != (g_idx, gem_idx)) {
                    continue;
                }
                let Some(mappings) = skills.stat_mappings(eff, stat_name) else {
                    continue;
                };
                for m in mappings {
                    match m {
                        SkillModMapping::Mod { name, ty, value, global_effect: Some(kind), div, mult, tags, .. } if kind == "MinionBuff" => {
                            if scope_allows(parser, &scope.ctx, tags) {
                                let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                                let scaled = scale_buff_value(fine_name(name, ty), base_v, minion_buff_scale);
                                push_skill_mod(parser, mod_db, &format!("Minion:{name}"), ty, scaled, 0, 0, &[], src_id);
                            }
                        }
                        SkillModMapping::Mod {
                            name,
                            ty,
                            value,
                            flags,
                            keyword_flags,
                            global_effect: Some(ge_type),
                            div,
                            mult,
                            tags,
                            unscalable,
                            ..
                        } if matches!(ge_type.as_str(), "Aura" | "Buff" | "AuraDebuff" | "Debuff" | "Warcry")
                            || (ge_type == "Guard" && name.ends_with("DamageTaken")) =>
                        {
                            is_buff_aura |= ge_type == "Aura";
                            let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                            if ge_type == "Aura" && *flags == 0 && auras_affect_enemies && tags.iter().all(never_on_enemy) {
                                let scale = magnitude * scope.effect(mod_db, &[s.aura_effect, s.buff_effect]);
                                let shared = scale_buff_value(fine_name(name, ty), base_v, scale);
                                push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), ty, shared, 0, 0, &[], src_id);
                            }
                            let minion_scale = match ge_type.as_str() {
                                "Aura" if eff.rule_id() == "Smite" && vaal_smite => continue,
                                "Aura" if outshone => None,
                                "Aura" => Some(minion_aura_scale),
                                "Buff" if buffs_minions => Some(minion_buff_scale),
                                "Warcry" if shares_warcry_buffs => Some(
                                    minion_buff_scale
                                        * warcry_scale(&scope, mod_db, parser, tags, (warcry_power, warcry_always), &stat_vals, lvl_row.as_ref()),
                                ),
                                _ => None,
                            };
                            if let Some(scale) = minion_scale {
                                let scale = if *unscalable { 1.0 } else { scale };
                                let scaled = scale_buff_value(fine_name(name, ty), base_v, scale);
                                let mut shared = ModDb::default();
                                push_skill_mod(parser, &mut shared, name, ty, scaled, *flags, *keyword_flags, tags, src_id);
                                let everyone = ge_type == "Buff" || build.game == Game::Poe1;
                                let on_minion = |m| {
                                    let mut m = if ge_type == "Buff" && only_minions { Modifier::on_minion(m) } else if everyone { Modifier::on_ally(m) } else { beyond_hidden_minions(parser, m) };
                                    m.tags.sort_by_key(|tag| !matches!(tag, ModTag::Condition { id, .. } if through_flame_wall.contains(&Some(*id))));
                                    m
                                };
                                mod_db.extend(shared.into_modifiers().into_iter().map(on_minion));
                            }
                            if (ge_type == "Warcry" && !shares_warcry_buffs)
                                || (ge_type == "Aura" && !aura_on_self)
                                || (ge_type == "Buff" && !buffs_player)
                            {
                                continue;
                            }
                            if ge_type == "AuraDebuff" || ge_type == "Debuff" {
                                if !scope_allows(parser, &scope.ctx, tags) {
                                    continue;
                                }
                                let scale = if ge_type == "AuraDebuff" { aura_debuff_scale } else { debuff_scale };
                                let per_mine =
                                    tags.iter().any(|t| matches!(t, SkillModTag::Multiplier { var, .. } if var == "ActiveMineCount"));
                                let stacks = if per_mine {
                                    gem.skill_mine_count.unwrap_or(0) as f64
                                } else if let Some(&most) = stat_vals.get("spider_aspect_max_web_count") {
                                    config_number(build, "aspectOfTheSpiderWebStacks").unwrap_or(0.0).min(most)
                                } else {
                                    1.0
                                };
                                if stacks == 0.0 || (stat_name.starts_with("circle_of_power_enemy_damage") && !sigil_at_maximum) {
                                    continue;
                                }
                                let cap = tags.iter().find_map(|t| match t {
                                    SkillModTag::TotalLimit(limit) => Some(*limit),
                                    _ => None,
                                });
                                let scaled = scale_buff_value(fine_name(name, ty), base_v, scale * stacks).min(cap.unwrap_or(f64::INFINITY));
                                let s = parser.stats;
                                let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                match name.as_str() {
                                    "PhysicalDamageTaken" => mod_db.add(
                                        Modifier::new(s.enemy_phys_taken, mty, scaled)
                                            .with_flags(ModFlags::from_bits_truncate(*flags) & ModFlags::HIT, KeywordFlags::empty())
                                            .with_source(src_id),
                                    ),
                                    "Damage" => mod_db.add(Modifier::new(s.enemy_damage, mty, scaled).with_source(src_id)),
                                    "DamageTaken" if tags.iter().any(|t| matches!(t, SkillModTag::Condition { var, .. } if var == "ParryActive")) => {
                                        let magnitude = scope.effect(mod_db, &[parser.extra_stat("ParryDebuffMagnitude")]);
                                        mod_db.add(
                                            Modifier::new(s.enemy_damage_taken, mty, (scaled * magnitude).trunc())
                                                .with_flags(ModFlags::ATTACK, KeywordFlags::empty())
                                                .with_source(src_id),
                                        );
                                        mod_db.add(Modifier::new(s.cannot_be_evaded, ModType::Flag, 1.0).with_source(src_id));
                                    }
                                    "DamageTaken" => mod_db.add(Modifier::new(s.enemy_damage_taken, mty, scaled).with_source(src_id)),
                                    "ProjectileDamageTaken" => mod_db.add(Modifier::new(s.enemy_proj_taken, mty, scaled).with_source(src_id)),
                                    "ChaosDamageTaken" | "ElementalDamageTaken" | "FireDamageTaken" | "ColdDamageTaken"
                                    | "LightningDamageTaken" => {
                                        push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), ty, scaled, 0, 0, &[], src_id);
                                    }
                                    "TrapMineDamageTaken" => mod_db.add(Modifier::new(s.enemy_trap_mine_taken, mty, scaled).with_source(src_id)),
                                    "ProjectileAttackDamageTaken"
                                        if config_number(build, "multiplierEnsnaredStackCount").is_some_and(|n| n > 0.0) =>
                                    {
                                        mod_db.add(
                                            Modifier::new(s.enemy_proj_taken, mty, scaled)
                                                .with_flags(ModFlags::ATTACK, KeywordFlags::empty())
                                                .with_source(src_id),
                                        );
                                    }
                                    "EnemyAilmentThreshold" => {
                                        mod_db.add(Modifier::new(s.enemy_ailment_threshold, mty, scaled.max(-90.0)).with_source(src_id));
                                    }
                                    "EnemyStunThreshold" => {
                                        mod_db.add(Modifier::new(s.enemy_stun_threshold, mty, scaled).with_source(src_id));
                                    }
                                    "BlindEffect" => mod_db.add(Modifier::new(s.enemy_blind_effect, mty, scaled).with_source(src_id)),
                                    "MovementSpeed" => mod_db.add(Modifier::new(s.enemy_movement_speed, mty, scaled).with_source(src_id)),
                                    "Accuracy" => mod_db.add(Modifier::new(s.enemy_accuracy_mod, mty, scaled).with_source(src_id)),
                                    "SelfCritChance" => mod_db.add(Modifier::new(s.enemy_crit_chance_taken, mty, scaled).with_source(src_id)),
                                    "FireResist" => mod_db.add(Modifier::new(s.enemy_fire_resist, ModType::Base, scaled).with_source(src_id)),
                                    "ColdResist" => mod_db.add(Modifier::new(s.enemy_cold_resist, ModType::Base, scaled).with_source(src_id)),
                                    "LightningResist" => mod_db.add(Modifier::new(s.enemy_lightning_resist, ModType::Base, scaled).with_source(src_id)),
                                    "ChaosResist" => mod_db.add(Modifier::new(s.enemy_chaos_resist, ModType::Base, scaled).with_source(src_id)),
                                    _ if name.starts_with("DamageGainAs") => {
                                        push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, tags, src_id);
                                    }
                                    _ => {}
                                }
                            } else {
                                let scale = match ge_type.as_str() {
                                    "Aura" if !*unscalable => aura_scale,
                                    "Warcry" => {
                                        buff_scale
                                            * warcry_scale(&scope, mod_db, parser, tags, (warcry_power, warcry_always), &stat_vals, lvl_row.as_ref())
                                    }
                                    _ if *unscalable => 1.0,
                                    _ => buff_scale,
                                };
                                let consumed = tags.iter().find_map(|tag| match tag {
                                    SkillModTag::ConsumedCharge { power: true } => Some(s.consumed_power_charge_effect),
                                    SkillModTag::ConsumedCharge { power: false } => Some(s.consumed_frenzy_charge_effect),
                                    _ => None,
                                });
                                let consumed_scale = consumed.map_or(1.0, |stat| scope.ctx.stat_value(stat) / 100.0);
                                let tags: Vec<SkillModTag> =
                                    tags.iter().filter(|t| !matches!(t, SkillModTag::ConsumedCharge { .. })).cloned().collect();
                                let scaled = scale_buff_value(fine_name(name, ty), base_v, scale) * consumed_scale;
                                push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, &tags, src_id);
                            }
                        }
                        SkillModMapping::Flag {
                            name,
                            global_effect: Some(ge_type),
                            tags,
                        } if ge_type == "Aura" || ge_type == "Buff" => {
                            if ge_type == "Aura" && auras_affect_enemies && tags.iter().all(never_on_enemy) {
                                push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), "FLAG", 1.0, 0, 0, &[], src_id);
                            }
                            if ge_type == "Buff" || aura_on_self {
                                push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, tags, src_id);
                            }
                        }
                        SkillModMapping::Flag { name, global_effect: Some(ge_type), .. } if ge_type == "AuraDebuff" => {
                            push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), "FLAG", 1.0, 0, 0, &[], src_id);
                        }
                        _ => {}
                    }
                }
            }
            for m in &eff.base_mods {
                if let SkillModMapping::Flag { name, global_effect: Some(_), tags } = m {
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, tags, src_id);
                }
            }
            if is_buff_aura {
                extend_aura(parser, mod_db, &scope.ctx, (!outshone).then_some(minion_aura_scale), aura_on_self.then_some(aura_scale));
                if auras_affect_enemies {
                    let scale = magnitude * scope.effect(mod_db, &[s.aura_effect, s.buff_effect]);
                    let shared: Vec<Modifier> = aura_extras(mod_db, &scope.ctx).into_iter().filter(|m| m.stat == s.damage).collect();
                    for m in shared {
                        mod_db.add(Modifier { stat: s.enemy_damage, value: scale_mod_value(parser, &m, scale), ..m });
                    }
                }
            }
            let paired_add_id = skills
                .gems_by_id
                .get(&gem.gem_id)
                .and_then(|g| g.additional_granted_effect_id.as_deref())
                .or(match eff.rule_id() {
                    "WarBannerReservationPlayer" => Some("WarBannerPlayer"),
                    "DreadBannerReservationPlayer" => Some("DreadBannerPlayer"),
                    "DefianceBannerReservationPlayer" => Some("DefianceBannerPlayer"),
                    _ => None,
                });
            if let Some(add_id) = paired_add_id {
                if let Some(add_eff) = skills.effects.get(add_id) {
                    let supports = crate::skill_scope::compatible_supports(build.game, skills, grp, gem, add_eff).map(|(_, sup)| sup);
                    if !add_eff.support
                        && hands.can_use(build.game, add_eff, supports)
                        && (add_eff.is_aura()
                            || add_eff.has_skill_type("Buff")
                            || add_eff.id.contains("Banner"))
                    {
                        let (add_stats, _) = skills.eval_skill_stats(
                            build.game,
                            add_eff,
                            eff_level,
                            rank.quality,
                            build.level,
                        );
                        let add_scope = SkillScope::new(&ranker, gem, add_eff, rank, ctx, mod_db);
                        let add_magnitude = add_scope.magnitude(mod_db, parser);
                        let buff_scale =
                            add_magnitude * add_scope.effect(mod_db, &[s.buff_effect, s.buff_effect_on_self]);
                        let aura_scale = add_magnitude
                            * add_scope.effect(
                                mod_db,
                                &[
                                    s.aura_effect,
                                    s.aura_effect_on_self,
                                    s.own_aura_effect_on_self,
                                    s.buff_effect,
                                    s.buff_effect_on_self,
                                ],
                            );
                        let on_self = minion_on_self(build, mod_db, &add_scope.ctx, &[s.buff_effect_on_self, s.aura_effect_on_self]);
                        let shared_effects = [s.aura_effect, s.buff_effect];
                        let more: f64 = shared_effects.iter().map(|&stat| add_scope.more(mod_db, stat)).product();
                        let banner_minion_scale = add_magnitude * (add_scope.effect(mod_db, &shared_effects) / more + on_self) * more;
                        let mut grants_aura = false;
                        for (stat_name, val) in add_stats {
                            let Some(mappings) = skills.stat_mappings(add_eff, &stat_name) else {
                                continue;
                            };
                            for m in mappings {
                                if let SkillModMapping::Mod {
                                    name,
                                    ty,
                                    value,
                                    flags,
                                    keyword_flags,
                                    global_effect: Some(ge_type),
                                    div,
                                    mult,
                                    tags,
                                    ..
                                } = m
                                {
                                    grants_aura |= ge_type == "Aura";
                                    if ge_type == "Aura" || ge_type == "Buff" {
                                        let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                                        let scale = if ge_type == "Aura" { aura_scale } else { buff_scale };
                                        let scaled = scale_buff_value(fine_name(name, ty), base_v, scale);
                                        push_skill_mod(
                                            parser,
                                            mod_db,
                                            name,
                                            ty,
                                            scaled,
                                            *flags,
                                            *keyword_flags,
                                            tags,
                                            src_id + 50,
                                        );
                                        if ge_type == "Aura" {
                                            let scaled = scale_buff_value(fine_name(name, ty), base_v, banner_minion_scale);
                                            let mut shared = ModDb::default();
                                            push_skill_mod(parser, &mut shared, name, ty, scaled, *flags, *keyword_flags, tags, src_id + 50);
                                            mod_db.extend(shared.into_modifiers().into_iter().map(|m| beyond_hidden_minions(parser, m)));
                                        }
                                    }
                                }
                            }
                        }
                        if grants_aura {
                            extend_aura(parser, mod_db, &add_scope.ctx, Some(banner_minion_scale), Some(aura_scale));
                        }
                    }
                }
            }
        }
    }
    for &(eff, level) in item_curses.iter().filter(|(eff, _)| curse_slots.get(eff.id.as_str()) == Some(&ITEM_CURSE)) {
        let (stat_vals, _) = skills.eval_skill_stats(build.game, eff, level, 0u32, build.level);
        for (stat_name, val) in &stat_vals {
            for m in skills.stat_mappings(eff, stat_name).unwrap_or(&[]) {
                let SkillModMapping::Mod { name, ty, value, flags, keyword_flags, global_effect: Some(kind), div, mult, tags, .. } = m
                else {
                    continue;
                };
                if kind == "Curse" {
                    let granted = value.unwrap_or(*val) * mult / div.max(1e-9);
                    push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), ty, granted, *flags, *keyword_flags, tags, 390_011);
                }
            }
        }
        curses_applied += 1;
        if let Some(stat) = parser.named_multiplier("CurseOnEnemy") {
            ctx.set_stat_value(stat, curses_applied as f64);
        }
        if let Some(cursed) = parser.cond_id("EnemyCursed") {
            ctx.set_condition(cursed, true);
        }
    }
    apply_curses_on_player(build, skills, parser, ctx, mod_db);
    if build.game == Game::Poe1 {
        for (skill_ctx, inc, more) in &chilling_skills {
            let store = mod_db.overlay(&[]);
            let inc = inc + store.sum(ModType::Inc, s.enemy_chill_effect, skill_ctx, &mut NoopBreakdown);
            let more = more * store.more(s.enemy_chill_effect, skill_ctx, &mut NoopBreakdown);
            res.enemy_chill = res.enemy_chill.max(10.0 * (1.0 + inc / 100.0) * more);
        }
    }
    if loyalty_share > 0.0 {
        let redirect = s.ally_redirects[redux_mods::Ally::Companion as usize];
        mod_db.add(Modifier::new(redirect, ModType::Base, loyalty_share).with_source(350_000));
        if loyalty_recoup > 0.0 {
            mod_db.add(Modifier::new(s.loyalty_recoup, ModType::Base, loyalty_recoup).with_source(350_000));
        }
    }
    let summons_relics = skill_set
        .groups
        .iter()
        .filter(|g| g.enabled)
        .flat_map(|g| &g.gems)
        .any(|g| g.enabled && g.skill_id == "SummonElementalRelic");
    if summons_relics {
        apply_relic_auras(build, skills, parser, ctx, &applied_skills, mod_db);
    }
    if build.game == Game::Poe1 {
        let names = applied_skills.iter().filter_map(|id| skills.effects.get(*id)).map(|eff| eff.name.as_str()).collect();
        apply_minion_auras(build, skills, parser, ctx, names, mod_db);
    }
    let configured_ash = build.active_config_set_ref().is_some_and(|c| {
        matches!(c.inputs.get("conditionEnemyCoveredInAsh"), Some(redux_core::ConfigValue::Bool(true)))
    });
    let ash = mod_db.overlay(&[]).sum(ModType::Base, s.covered_in_ash, ctx, &mut NoopBreakdown)
        + if configured_ash { 20.0 } else { 0.0 };
    let configured_frost = if config_checked(build, "conditionEnemyCoveredInFrost") { 20.0 } else { 0.0 };
    let frost = mod_db.overlay(&[]).sum(ModType::Base, s.covered_in_frost, ctx, &mut NoopBreakdown) + configured_frost;
    if frost > 0.0 {
        mod_db.add(Modifier::new(s.enemy_cold_taken, ModType::Inc, frost.min(20.0)).with_source(390_006));
    }
    if ash > 0.0 {
        mod_db.add(Modifier::new(s.enemy_fire_taken, ModType::Inc, ash.min(20.0)).with_source(390_005));
    }
    for (pact, (mut own, local)) in res.pacts.iter_mut().zip(pact_casts) {
        for (id, _) in ctx.conditions.iter().enumerate().filter(|(_, met)| **met) {
            own.set_condition(redux_mods::CondId(id as u32), true);
        }
        let store = mod_db.overlay(&local);
        pact.cast_speed_inc = store.sum(ModType::Inc, s.speed, &own, &mut NoopBreakdown);
        pact.cast_speed_more = store.more(s.speed, &own, &mut NoopBreakdown);
        let waits = |m: &&Modifier| m.tags.iter().any(|tag| matches!(tag, ModTag::StatThreshold { .. })) && !m.applies(&own);
        pact.conditional_cast_speed = mod_db.slice(s.speed).iter().filter(waits).cloned().collect();
    }
    res
}

fn apply_own_buffs(
    ranker: &GemRanker<'_>,
    gem: &redux_core::Gem,
    [parent, eff]: [&GrantedEffectDef; 2],
    ctx: &EvalContext,
    mod_db: &mut ModDb,
    src_id: u32,
) {
    let GemRanker { build, skills, parser, .. } = *ranker;
    let mut rank = ranker.supported_rank(gem, parent, ctx, mod_db);
    rank.level = inherited_level(gem, rank.level);
    let (stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
    let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
    let scale = scope.magnitude(mod_db, parser) * scope.effect(mod_db, &[parser.stats.buff_effect, parser.stats.buff_effect_on_self]);
    for (stat, val) in stats {
        for m in skills.stat_mappings(eff, &stat).unwrap_or(&[]) {
            if let SkillModMapping::Mod { name, ty, value, flags, keyword_flags, global_effect: Some(kind), div, mult, tags, .. } = m {
                if kind == "Buff" {
                    let granted = scale_buff_value(fine_name(name, ty), value.unwrap_or(val) * mult / div.max(1e-9), scale);
                    push_skill_mod(parser, mod_db, name, ty, granted, *flags, *keyword_flags, tags, src_id);
                }
            }
        }
    }
}

fn unlevelled_curse_stat(id: &str) -> Option<(&'static str, f64)> {
    Some(match id {
        "DespairPlayer" => ("base_skill_buff_chaos_damage_resistance_%_to_apply", -30.0),
        "ElementalWeaknessPlayer" => ("base_skill_buff_all_elements_resistance_%_to_apply", -30.0),
        "EnfeeblePlayer" => ("base_skill_buff_damage_+%_final_to_apply", -20.0),
        "TemporalChainsPlayer" => ("base_skill_debuff_action_speed_+%_final_to_inflict", -26.0),
        "VulnerabilityPlayer" => ("base_skill_buff_total_armour_-_to_grant", 191.0),
        _ => return None,
    })
}

fn curses_on_player(build: &Build, skills: &SkillDatabase) -> Vec<(String, Option<u32>)> {
    let mut curses: Vec<(String, Option<u32>)> = Vec::new();
    if let Some(config) = build.active_config_set_ref() {
        for (option, value) in &config.inputs {
            if let (Some(id), redux_core::ConfigValue::Number(level)) = (option.strip_prefix("playerCursedWith"), value) {
                if *level > 0.0 {
                    curses.push((id.to_string(), Some(*level as u32)));
                }
            }
        }
    }
    curses.sort();
    let worn = build.equipped_items().into_iter().flat_map(|(_, item)| item.all_mod_lines()).map(|line| line.text.as_str());
    let custom = build
        .active_config_set_ref()
        .into_iter()
        .flat_map(|set| &set.custom_mods)
        .filter(|block| block.enabled)
        .flat_map(|block| block.text.lines());
    for text in worn.chain(custom) {
        {
            let text = text.trim().to_ascii_lowercase();
            let Some(rest) = text.strip_prefix("you are cursed with ") else {
                continue;
            };
            let (level, name) = match rest.strip_prefix("level ").and_then(|r| r.split_once(' ')) {
                Some((level, name)) => (level.parse().ok(), name),
                None => (None, rest),
            };
            let own = |id: &str| match build.game {
                Game::Poe1 => id.eq_ignore_ascii_case(&name.replace(' ', "")),
                Game::Poe2 => id.ends_with("Player"),
            };
            let named = |e: &&GrantedEffectDef| e.is_curse() && own(&e.id) && e.name.eq_ignore_ascii_case(name);
            if let Some(eff) = skills.effects.values().find(named) {
                curses.push((eff.id.clone(), level));
            }
        }
    }
    curses
}

fn apply_curses_on_player(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    mod_db: &mut ModDb,
) {
    let s = parser.stats;
    let mut count = 0.0;
    if mod_db.overlay(&[]).sum(ModType::Base, s.avoid_curse, ctx, &mut NoopBreakdown) < 100.0 {
        let on_ground = parser.cond_id("OnConsecratedGround").is_some_and(|c| ctx.condition(c));
        let store = mod_db.overlay(&[]);
        let ground = 1.0 + store.sum(ModType::Inc, s.consecrated_effect, ctx, &mut NoopBreakdown) / 100.0;
        let inc = store.sum(ModType::Inc, s.curse_effect_on_self, ctx, &mut NoopBreakdown)
            - if on_ground { 50.0 * ground } else { 0.0 };
        let more = store.more(s.curse_effect_on_self, ctx, &mut NoopBreakdown);
        for (id, level) in curses_on_player(build, skills) {
            let Some(eff) = skills.effects.get(&id) else {
                continue;
            };
            count += 1.0;
            for cond in ["Cursed".to_string(), format!("AffectedBy{}", eff.name.replace(' ', ""))] {
                if let Some(id) = parser.cond_id(&cond) {
                    ctx.set_condition(id, true);
                }
            }
            let (mut stat_vals, _) = skills.eval_skill_stats(build.game, eff, level.unwrap_or(1), 0u32, build.level);
            if let Some((stat, value)) = unlevelled_curse_stat(&id).filter(|_| level.is_none()) {
                stat_vals.insert(stat.to_string(), value);
            }
            let against_player = stat_vals.get("curse_effect_+%_final_vs_players").map_or(1.0, |v| 1.0 + v / 100.0);
            let scale = ((1.0 + inc / 100.0) * more * against_player).max(0.0);
            if scale == 0.0 {
                continue;
            }
            for (stat_name, val) in &stat_vals {
                for m in skills.stat_mappings(eff, stat_name).unwrap_or(&[]) {
                    let SkillModMapping::Mod { name, ty, value, flags, keyword_flags, global_effect: Some(kind), div, mult, tags, .. } = m
                    else {
                        continue;
                    };
                    let versus_rare = |t: &SkillModTag, negated: bool| {
                        matches!(t, SkillModTag::Condition { var, neg } if var == "RareOrUnique" && *neg == negated)
                    };
                    if kind != "Curse" || tags.iter().any(|t| versus_rare(t, false)) {
                        continue;
                    }
                    let tags: Vec<SkillModTag> = tags.iter().filter(|t| !versus_rare(t, true)).cloned().collect();
                    let base = value.unwrap_or(*val) * mult / div.max(1e-9);
                    let name = if name == "TemporalChainsActionSpeed" { "ActionSpeed" } else { name };
                    let scaled = if build.game == Game::Poe2 && base.fract() == 0.0 {
                        (base * scale).round()
                    } else {
                        scale_buff_value(fine_name(name, ty), base, scale)
                    };
                    push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, &tags, 390_010);
                }
            }
        }
    }
    if let Some(stat) = parser.named_multiplier("CurseOnSelf") {
        ctx.set_stat_value(stat, count);
    }
}

fn apply_relic_auras(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    applied_skills: &rustc_hash::FxHashSet<&str>,
    mod_db: &mut ModDb,
) {
    const MAX_RELIC_LEVEL: u32 = 85;
    let s = parser.stats;
    let conds = parser.conds;
    let on_self = [s.buff_effect_on_self, s.aura_effect_on_self];
    let scale = mod_db_effect(mod_db, ctx, &on_self);
    for (id, cond) in [
        ("Anger", conds.affected_by_anger),
        ("Hatred", conds.affected_by_hatred),
        ("Wrath", conds.affected_by_wrath),
    ] {
        if applied_skills.contains(id) {
            continue;
        }
        let Some(eff) = skills.effects.get(id) else {
            continue;
        };
        ctx.set_condition(cond, true);
        let mut aura_ctx = ctx.clone();
        crate::skill_scope::set_skill_identity(&mut aura_ctx, parser, skills, eff);
        let minion_scale = 1.0 + minion_on_self(build, mod_db, &aura_ctx, &on_self);
        share_minion_buffs(build, skills, parser, mod_db, eff, build.level.min(MAX_RELIC_LEVEL), [scale, minion_scale]);
    }
}

fn note_consumed_infusion(build: &Build, parser: &ModParser, eff: &GrantedEffectDef, stat_set: u32, ctx: &mut EvalContext) {
    let label = match stat_set {
        0 | 1 => "",
        _ => eff.extra_stat_sets.get(stat_set as usize - 2).map_or("", |set| set.label.as_str()),
    };
    let element = match (eff.rule_id(), label) {
        ("ArcPlayer", _) if config_checked(build, "arcLightningInfused") => "Lightning",
        ("BallLightningPlayer", "Fire-Infused" | "Ignited Ground")
        | ("CometPlayer", "Fire-Infused")
        | ("FireballPlayer", "Firebolts")
        | ("IncineratePlayer", "Ignited Ground") => "Fire",
        ("EmberFusilladePlayer", "Beam") | ("FrostWallPlayer", "Lightning-Infused") | ("FirestormPlayer", "Lightning Bolts") => "Lightning",
        ("FirestormPlayer", "Ice Bolts") | ("IceNovaPlayer", "Cold-Infused") => "Cold",
        ("FirestormPlayer", _) if config_checked(build, "firestormFireInfused") => "Fire",
        _ => return,
    };
    let banned = ["CannotConsumeInfusion".to_string(), format!("CannotConsume{element}Infusion")];
    if banned.iter().any(|name| parser.cond_id(name).is_some_and(|id| ctx.condition(id))) {
        return;
    }
    if let Some(consumed) = parser.cond_id("InfusionConsumedRecently") {
        ctx.set_condition(consumed, true);
    }
}

fn has_skill_data(eff: &GrantedEffectDef, wanted: &str) -> bool {
    eff.base_mods.iter().any(|m| matches!(m, SkillModMapping::SkillData { key, .. } if key == wanted))
}

fn share_minion_buffs(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    mod_db: &mut ModDb,
    eff: &GrantedEffectDef,
    actor_level: u32,
    [player_scale, minion_scale]: [f64; 2],
) {
    let level = highest_level_at(eff, actor_level);
    let (stats, _) = skills.eval_skill_stats(build.game, eff, level, 0, ActorLevel::minion(actor_level));
    for (stat, val) in stats {
        for m in skills.stat_mappings(eff, &stat).unwrap_or(&[]) {
            let SkillModMapping::Mod { name, ty, value, flags, keyword_flags, global_effect: Some(kind), div, mult, tags, .. } = m
            else {
                continue;
            };
            let (reaches_player, reaches_minions) = match kind.as_str() {
                "Aura" => (true, true),
                "Buff" => {
                    let allies = has_skill_data(eff, "buffAllies");
                    (allies, allies || has_skill_data(eff, "buffMinions"))
                }
                "Debuff" if name.ends_with("DamageTaken") => {
                    let value = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                    push_skill_mod(parser, mod_db, &format!("Enemy:{name}"), ty, value, *flags, *keyword_flags, tags, 390_000);
                    continue;
                }
                _ => continue,
            };
            let base = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
            if reaches_player {
                let scaled = scale_buff_value(fine_name(name, ty), base, player_scale);
                push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, tags, 390_000);
            }
            if reaches_minions {
                let mut shared = ModDb::default();
                let scaled = scale_buff_value(fine_name(name, ty), base, minion_scale);
                push_skill_mod(parser, &mut shared, name, ty, scaled, *flags, *keyword_flags, tags, 390_000);
                mod_db.extend(shared.into_modifiers().into_iter().map(Modifier::on_ally));
            }
        }
    }
}

pub(crate) const NOT_ON_CASTER: u32 = 391_000;

fn apply_minion_auras<'a>(
    build: &'a Build,
    skills: &'a SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    mut applied: rustc_hash::FxHashSet<&'a str>,
    mod_db: &mut ModDb,
) {
    let s = parser.stats;
    let on_self = [s.buff_effect_on_self, s.aura_effect_on_self];
    let scale = mod_db_effect(mod_db, ctx, &on_self);
    let groups = build.active_skill_set_ref().into_iter().flat_map(|set| &set.groups).enumerate().filter(|(_, g)| g.enabled);
    for (index, group, gem) in groups.flat_map(|(index, group)| group.gems.iter().filter(|gem| gem.enabled).map(move |gem| (index, group, gem))) {
        let Some(eff) = skills.effects.get(&gem.skill_id).filter(|eff| !eff.support) else {
            continue;
        };
        let mut buffs_enabled = true;
        let minion = match crate::minion::raised_spectre(build, skills, gem, eff) {
            Some(spectre) if config_unchecked(build, "raiseSpectreEnableBuffs") => {
                buffs_enabled = false;
                spectre
            }
            Some(spectre) => spectre,
            None => match eff.minion_list.first().and_then(|kind| skills.minions.get(kind)) {
                Some(golem) if golem.skills.iter().any(|id| id == "LightningGolemWrath") && config_checked(build, "summonLightningGolemEnableWrath") => golem,
                _ => continue,
            },
        };
        let level = GemRanker { build, skills, parser, group, home: None, remote_supports: &[] }.supported_rank(gem, eff, ctx, mod_db).level;
        let (stats, row) = skills.eval_skill_stats(build.game, eff, level, 0, build.level);
        let minion_level = match ["raised_spectre_level", "display_minion_monster_level"].iter().find_map(|&stat| stats.get(stat)) {
            Some(&level) => level as u32,
            None => row.map_or(build.level, |row| row.level_requirement),
        };
        for own in minion.skills.iter().filter_map(|id| skills.effects.get(id)) {
            let shares = buffs_enabled && (own.has_skill_type("Buff") || own.id == "LightningGolemWrath");
            if !(shares || weakens_enemies(skills, own)) || !applied.insert(own.name.as_str()) {
                continue;
            }
            if let Some(id) = parser.cond_id(&format!("AffectedBy{}", own.name.replace(' ', ""))) {
                ctx.set_condition(id, true);
            }
            let mut aura_ctx = ctx.clone();
            crate::skill_scope::set_skill_identity(&mut aura_ctx, parser, skills, own);
            let minion_scale = 1.0 + minion_on_self(build, mod_db, &aura_ctx, &on_self);
            let spares_caster = group
                .gems
                .iter()
                .filter(|sup| sup.enabled)
                .filter_map(|sup| skills.effects.get(&sup.skill_id))
                .any(|sup| sup.support && sup.stats.iter().any(|stat| stat == "aura_cannot_affect_self"));
            let mut granted = ModDb::default();
            share_minion_buffs(build, skills, parser, &mut granted, own, minion_level, [scale, minion_scale]);
            let on_minions = granted.minion_mods().to_vec();
            mod_db.extend(granted.into_modifiers().into_iter().chain(on_minions).map(|m| match spares_caster {
                true => m.with_source(NOT_ON_CASTER + index as u32 + 1),
                false => m,
            }));
        }
    }
}

fn deals_damage(build: &Build, skills: &SkillDatabase, gem: &redux_core::Gem, eff: &GrantedEffectDef) -> bool {
    let summons = !eff.minion_list.is_empty() || crate::minion::raised_spectre(build, skills, gem, eff).is_some();
    ["Damage", "Attack"].iter().any(|kind| {
        eff.has_skill_type(kind) || summons && eff.minion_skill_types.iter().any(|own| own == kind)
    })
}

fn weakens_enemies(skills: &SkillDatabase, eff: &GrantedEffectDef) -> bool {
    eff.stats.iter().filter_map(|stat| skills.stat_mappings(eff, stat)).flatten().any(|m| {
        matches!(m, SkillModMapping::Mod { name, global_effect: Some(kind), .. } if kind == "Debuff" && name.ends_with("DamageTaken"))
    })
}

fn beyond_hidden_minions(parser: &ModParser, mut m: Modifier) -> Modifier {
    m.tags.extend(parser.cond_id(HIDDEN_MINION).map(|id| ModTag::Condition { id, neg: true }));
    m.on_ally()
}

fn minion_on_self(build: &Build, mod_db: &ModDb, ctx: &EvalContext, stats: &[StatId]) -> f64 {
    let is_mercenary = build.mercenary_groups.as_ref().is_some_and(|hired| hired.chosen.is_some());
    let mods = if is_mercenary { mod_db.mercenary_mods() } else { mod_db.minion_mods() };
    mods.iter()
        .filter_map(|m| m.settle(ctx))
        .filter(|m| m.ty == ModType::Inc && stats.contains(&m.stat) && m.applies(ctx))
        .map(|m| m.value / 100.0)
        .sum()
}

fn mod_db_effect(mod_db: &ModDb, ctx: &EvalContext, stats: &[StatId]) -> f64 {
    let store = mod_db.overlay(&[]);
    let inc: f64 = stats
        .iter()
        .map(|&s| store.sum(ModType::Inc, s, ctx, &mut NoopBreakdown))
        .sum();
    let more: f64 = stats.iter().map(|&s| store.more(s, ctx, &mut NoopBreakdown)).product();
    (1.0 + inc / 100.0).max(0.0) * more
}

fn part_allows(parser: &ModParser, ctx: &EvalContext, eff: &GrantedEffectDef, tags: &[SkillModTag], part: u32) -> bool {
    tags.iter().all(|t| match t {
        SkillModTag::SkillPart { parts, neg } => parts.contains(&part) != *neg,
        SkillModTag::Condition { var, neg } => {
            parser.cond_id(var).is_some_and(|id| ctx.condition(id)) != *neg
        }
        SkillModTag::SkillType { name, neg } => eff.has_skill_type(name) != *neg,
        _ => true,
    })
}

fn charge_damage(parser: &ModParser, key: &str, per_charge: f64, tags: &[SkillModTag]) -> Option<ChargeDamage> {
    let var = tags.iter().find_map(|tag| match tag {
        SkillModTag::Multiplier { var, .. } if var.starts_with("Removable") => Some(var),
        _ => None,
    })?;
    let charges = crate::cache_bridge::resolve_multiplier_stat(parser, var)?;
    let (element, is_max) = key.strip_suffix("Max").map(|e| (e, true)).or_else(|| Some((key.strip_suffix("Min")?, false)))?;
    let kind = ["Physical", "Lightning", "Cold", "Fire", "Chaos"].iter().position(|name| *name == element)?;
    Some(ChargeDamage { kind, is_max, per_charge, charges })
}

fn multiplied(parser: &ModParser, ctx: &EvalContext, tags: &[SkillModTag]) -> f64 {
    tags.iter()
        .filter_map(|tag| match tag {
            SkillModTag::Multiplier { var, div, limit } => {
                let count = crate::cache_bridge::resolve_multiplier_stat(parser, var).map_or(0.0, |s| ctx.stat_value(s));
                Some((count / div).floor().min(limit.unwrap_or(f64::INFINITY)))
            }
            _ => None,
        })
        .product()
}

fn without_part_tags(tags: &[SkillModTag]) -> Vec<SkillModTag> {
    tags.iter()
        .filter(|t| !matches!(t, SkillModTag::SkillPart { .. }))
        .cloned()
        .collect()
}

fn multiplier_from_stats(
    skills: &SkillDatabase,
    eff: &GrantedEffectDef,
    stats: &rustc_hash::FxHashMap<String, f64>,
    var: &str,
) -> Option<f64> {
    let wanted = format!("Multiplier:{var}");
    stats.iter().find_map(|(stat, &amount)| {
        let gives = |m: &SkillModMapping| matches!(m, SkillModMapping::Mod { name, .. } if *name == wanted);
        skills.stat_mappings(eff, stat)?.iter().any(gives).then_some(amount)
    })
}

fn in_part(tags: &[SkillModTag], part: u32) -> bool {
    tags.iter().all(|t| match t {
        SkillModTag::SkillPart { parts, neg } => parts.contains(&part) != *neg,
        _ => true,
    })
}

pub(crate) fn stage_limit(
    skills: &SkillDatabase,
    eff: &GrantedEffectDef,
    stat_vals: &rustc_hash::FxHashMap<String, f64>,
    part: u32,
) -> f64 {
    let limit = |m: &SkillModMapping, stat: f64| match m {
        SkillModMapping::Mod { name, value, global_effect: None, div, mult, tags, .. }
            if name.starts_with("Multiplier:") && name.ends_with("MaxStages") && in_part(tags, part) =>
        {
            value.unwrap_or(stat) * mult / div.max(1e-9)
        }
        _ => 0.0,
    };
    let from_base: f64 = eff.base_mods.iter().map(|m| limit(m, 0.0)).sum();
    let from_stats: f64 = stat_vals
        .iter()
        .filter_map(|(stat, &value)| Some((skills.stat_mappings(eff, stat)?, value)))
        .flat_map(|(ms, value)| ms.iter().map(move |m| (m, value)))
        .map(|(m, value)| limit(m, value))
        .sum();
    from_base + from_stats
}

fn scope_allows(parser: &ModParser, ctx: &EvalContext, tags: &[SkillModTag]) -> bool {
    tags.iter().all(|t| match t {
        SkillModTag::Condition { var, neg } => {
            parser.cond_id(var).is_some_and(|id| ctx.condition(id)) != *neg
        }
        _ => true,
    })
}

const SERVER_TICK_RATE: f64 = 1.0 / 0.033;

/// Flags of skills whose projectiles never come one after the other.
const FIRES_AT_ONCE: [&str; 3] = ["NoAdditionalProjectiles", "OneShotProj", "TriggeredBySnipe"];

#[derive(Clone, Copy, Debug)]
pub struct Barrage {
    pub repeats: f64,
    pub repeats_per_charge: f64,
    pub repeat_damage: f64,
    pub cooldown: f64,
    pub cooldown_per_attack_time: f64,
    pub max_cooldown: f64,
    pub recovery: f64,
}

fn empowering_warcry(
    scope: &SkillScope<'_>,
    mod_db: &ModDb,
    s: &redux_mods::WellKnownStats,
    stats: &rustc_hash::FxHashMap<String, f64>,
    level: Option<&SkillLevelDef>,
    gain_stat: &str,
    power: f64,
) -> EmpoweringWarcry {
    let stat = |name: &str, default: f64| stats.get(name).copied().unwrap_or(default);
    let counted = (power * scope.more(mod_db, s.counted_warcry_power))
        .min(stat("warcry_empowers_per_X_monster_power_mp_cap", 50.0));
    let base = (counted / stat("warcry_empowers_per_X_monster_power", 10.0)).floor();
    let not_counted = scope.sum(mod_db, ModType::Base, s.empowerment_not_counted).min(95.0);
    let empowers = if base > 0.0 {
        (base + scope.sum(mod_db, ModType::Base, s.extra_empowered_attacks))
            * scope.more(mod_db, s.extra_empowered_attacks)
            / (1.0 - not_counted / 100.0)
    } else {
        0.0
    };
    let extra_uses = scope.sum(mod_db, ModType::Base, s.additional_cooldown_uses);
    let level_uses = level.and_then(|l| l.stored_uses);
    let fixed = scope.store(mod_db).override_val(s.cooldown_recovery, &scope.ctx, &mut NoopBreakdown).is_some();
    let mut recovery_from_buffs = 0.0;
    scope.store(mod_db).for_each_matching(s.cooldown_recovery, ModType::Inc, &scope.ctx, |value, source| {
        if BUFF_SOURCES.contains(&source) {
            recovery_from_buffs += value;
        }
    });
    let instant = scope.flag(mod_db, s.instant_warcry);
    EmpoweringWarcry {
        gain: stat(gain_stat, 0.0),
        gain_max: stat(&gain_stat.replace("_min_", "_max_"), 0.0),
        empowers,
        cooldown: scope.cooldown(mod_db, level.and_then(|l| l.cooldown).unwrap_or(0.0), s.cooldown_recovery),
        recovery_inc: (!fixed).then(|| scope.sum(mod_db, ModType::Inc, s.cooldown_recovery)),
        recovery_from_buffs,
        whole_ticks: level_uses.unwrap_or(0.0) <= 1.0 && extra_uses <= 0.0,
        cast_time: if instant { 0.0 } else { 0.8 },
        speed_inc: if scope.is_away() {
            scope.sum(mod_db, ModType::Inc, s.warcry_speed)
        } else {
            scope.gem_sum(ModType::Inc, s.warcry_speed)
        },
        in_other_weapon_set: scope.is_away(),
        speed_more: scope.more(mod_db, s.warcry_speed),
        // PoB leaves extra uses out for Infernal Cry only.
        stored_uses: level_uses.unwrap_or(1.0) + if gain_stat.starts_with("infernal_cry") { 0.0 } else { extra_uses },
    }
}

impl EmpoweringWarcry {
    pub fn cooldown_with(&self, buffs_inc: f64) -> f64 {
        let factor = |inc: f64| (1.0 + inc / 100.0).max(0.05);
        let cooldown = self.recovery_inc.map_or(self.cooldown, |inc| self.cooldown * factor(inc) / factor(inc - self.recovery_from_buffs + buffs_inc));
        if self.whole_ticks { (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE } else { cooldown }
    }
}

fn exerting_warcry(
    skills: &SkillDatabase,
    scope: &SkillScope<'_>,
    mod_db: &ModDb,
    parser: &ModParser,
    eff: &GrantedEffectDef,
    stats: &rustc_hash::FxHashMap<String, f64>,
    level: Option<&SkillLevelDef>,
) -> Option<ExertingWarcry> {
    let s = parser.stats;
    let (base, gate) = stats.iter().find_map(|(stat, value)| {
        skills.stat_mappings(eff, stat)?.iter().find_map(|m| match m {
            SkillModMapping::Mod { name, tags, .. } if name.ends_with("ExertedAttacks") => {
                let gate = tags.iter().find_map(|t| match t {
                    SkillModTag::SkillType { name, .. } => parser.skill_type_conds.get(name).copied(),
                    _ => None,
                });
                Some((*value, gate))
            }
            _ => None,
        })
    })?;
    let extra = scope.sum(mod_db, ModType::Base, s.extra_exerted_attacks);
    let instant = scope
        .supports
        .iter()
        .any(|sup| sup.eff.rule_id() == "SupportAutoexertion");
    let extra_uses = scope.sum(mod_db, ModType::Base, s.additional_cooldown_uses);
    let stored_uses = level.and_then(|l| l.stored_uses).unwrap_or(1.0) + extra_uses;
    let mut cooldown = scope.cooldown(mod_db, level.and_then(|l| l.cooldown).unwrap_or(8.0), s.cooldown_recovery);
    if stored_uses <= 1.0 {
        cooldown = (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
    }
    Some(ExertingWarcry {
        gate,
        exerts: ((base + extra) * scope.more(mod_db, s.extra_exerted_attacks)).floor(),
        cooldown,
        cast_time: if instant {
            0.0
        } else {
            0.8 / scope.effect(mod_db, &[s.warcry_speed]).max(0.05)
        },
        stored_uses,
        intimidating: eff.rule_id().starts_with("IntimidatingCry"),
        rallying_pct_per_ally: stats
            .get("rallying_cry_damage_+%_final_from_osm_per_nearby_ally")
            .copied()
            .filter(|_| !instant)
            .unwrap_or(0.0),
        area_more: stats.get("seismic_cry_base_slam_skill_area_+%_final").copied().unwrap_or(0.0),
        duration: (stats.get("base_skill_effect_duration").copied().unwrap_or(0.0) / 1000.0
            * scope.effect(mod_db, &[s.duration])
            * SERVER_TICK_RATE)
            .ceil()
            / SERVER_TICK_RATE,
        triggers: match eff.name.as_str() {
            "Infernal Cry" => Some(CryTrigger::Combust),
            "Battlemage's Cry" => Some(CryTrigger::SupportedSpell),
            _ => None,
        },
    })
}

fn warcry_scale(
    scope: &SkillScope<'_>,
    mod_db: &ModDb,
    parser: &ModParser,
    tags: &[SkillModTag],
    (power, always_up): (f64, bool),
    stats: &rustc_hash::FxHashMap<String, f64>,
    level: Option<&SkillLevelDef>,
) -> f64 {
    let s = parser.stats;
    let bonus = tags.iter().find_map(|t| match t {
        SkillModTag::WarcryPower { div, limit } => {
            Some((power.min(limit.unwrap_or(f64::INFINITY)) / div).floor().max(1.0))
        }
        _ => None,
    });
    let duration = stats.get("base_skill_effect_duration").copied().unwrap_or(0.0) / 1000.0
        * scope.effect(mod_db, &[s.duration]);
    let cooldown = scope.cooldown(mod_db, level.and_then(|l| l.cooldown).unwrap_or(0.0), s.cooldown_recovery);
    let uptime = if cooldown > 0.0 && duration > 0.0 && !always_up {
        (duration / cooldown).min(1.0)
    } else {
        1.0
    };
    bonus.unwrap_or(1.0) * uptime
}

const ELEMENTS: [&str; 3] = ["Fire", "Cold", "Lightning"];

#[allow(clippy::too_many_arguments)]
fn collect_exposure(
    res: &mut ReservationSummary,
    skills: &SkillDatabase,
    scope: &SkillScope<'_>,
    mod_db: &ModDb,
    eff: &GrantedEffectDef,
    stat_vals: &rustc_hash::FxHashMap<String, f64>,
    parser: &ModParser,
    gem: &redux_core::Gem,
) {
    let beam_at_full_stages =
        eff.rule_id() == "ScorchingRay" && gem.skill_part.unwrap_or(1) == 1 && gem.skill_stage_count.unwrap_or(8) >= 8;
    let s = parser.stats;
    let mut magnitude = [0.0f64; 3];
    let pulses = parser.named_multiplier("ExposurePulse").map_or(0.0, |stat| scope.ctx.stat_value(stat));
    for (stat_name, val) in stat_vals {
        for m in skills.stat_mappings(eff, stat_name).unwrap_or(&[]) {
            let SkillModMapping::Mod { name, value, div, mult, global_effect: Some(kind), tags, .. } = m else {
                continue;
            };
            let Some(i) = ELEMENTS.iter().position(|e| name.strip_suffix("Exposure") == Some(e)) else {
                continue;
            };
            if beam_at_full_stages || scope_allows(parser, &scope.ctx, tags) {
                let base = value.unwrap_or(*val) * mult / div.max(1e-9);
                let effect = match kind.as_str() {
                    "AuraDebuff" if mod_db.overlay(&[]).flag(s.self_auras_only_you, &scope.ctx) => 0.0,
                    "AuraDebuff" => scope.effect(mod_db, &[s.aura_effect, s.buff_effect, s.debuff_effect]),
                    "Debuff" => scope.effect(mod_db, &[s.debuff_effect]),
                    _ => 1.0,
                };
                magnitude[i] = magnitude[i].max(scale_buff_value(name, base, effect).abs());
            }
        }
    }
    if let Some(per_pulse) = stat_vals.get("active_skill_all_elemental_exposure_compounding_magnitude").filter(|_| pulses > 0.0) {
        let effect = scope.effect(mod_db, &[s.debuff_effect]);
        let cap = stat_vals.get("active_skill_all_elemental_exposure_compounding_magnitude_cap").copied().unwrap_or(0.0);
        for value in &mut magnitude {
            *value = value.max((*value + per_pulse.abs() * effect * pulses).min(cap.abs() * effect));
        }
    }
    if eff.rule_id() == "AspectOfSolaris" {
        magnitude[0] = magnitude[0].max(10.0);
    }
    if magnitude.iter().any(|m| *m > 0.0) {
        let effect_inc = own_exposure_effect(scope, parser);
        res.exposures.push(ExposureSource { magnitude, effect_inc, per_armour: None });
    }
}

fn collect_support_exposure(
    res: &mut ReservationSummary,
    build: &Build,
    skills: &SkillDatabase,
    scope: &SkillScope<'_>,
    parser: &ModParser,
    aura_debuff_scale: f64,
) {
    for sup in &scope.supports {
        let (stats, _) = skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level);
        for (stat, amount) in &stats {
            for m in skills.stat_mappings(sup.eff, stat).unwrap_or(&[]) {
                let SkillModMapping::Mod { name, global_effect: Some(_), tags, .. } = m else {
                    continue;
                };
                let limit = tags.iter().find_map(|tag| if let SkillModTag::TotalLimit(limit) = tag { Some(*limit) } else { None });
                let div = tags.iter().find_map(|tag| match tag {
                    SkillModTag::PerStat { stat, div, .. } if stat == "Armour" => Some(*div),
                    _ => None,
                });
                let Some(div) = div.filter(|_| name == "FireExposure" && scope_allows(parser, &scope.ctx, tags)) else {
                    continue;
                };
                res.exposures.push(ExposureSource {
                    magnitude: [0.0; 3],
                    effect_inc: own_exposure_effect(scope, parser),
                    per_armour: Some(ArmourScaling {
                        each: scale_buff_value(name, *amount, aura_debuff_scale),
                        div,
                        limit: limit.unwrap_or(f64::INFINITY),
                    }),
                });
            }
        }
    }
}

fn own_exposure_effect(scope: &SkillScope<'_>, parser: &ModParser) -> [f64; 3] {
    let s = parser.stats;
    [s.fire_exposure_effect, s.cold_exposure_effect, s.lightning_exposure_effect].map(|stat| scope.gem_sum(ModType::Inc, stat))
}

fn note_exposure_source(
    res: &mut ReservationSummary,
    skills: &SkillDatabase,
    scope: &SkillScope<'_>,
    eff: &GrantedEffectDef,
    parser: &ModParser,
) {
    let mut can_expose = [false; 3];
    let sources = std::iter::once(eff).chain(scope.supports.iter().map(|sup| sup.eff));
    for source in sources {
        let mappings = source
            .stats
            .iter()
            .chain(source.constant_stats.iter().map(|(name, _)| name))
            .flat_map(|name| skills.stat_mappings(source, name).unwrap_or(&[]));
        for m in mappings {
            for (can, element) in can_expose.iter_mut().zip(ELEMENTS) {
                *can |= match m {
                    SkillModMapping::Mod { name, .. } => name.strip_suffix("ExposureChance") == Some(element),
                    SkillModMapping::Flag { name, .. } => name == "InflictExposure",
                    _ => false,
                };
            }
        }
    }
    for (total, can) in res.can_expose.iter_mut().zip(can_expose) {
        *total |= can;
    }
    if can_expose.contains(&true) {
        for (best, inc) in res.config_exposure_effect.iter_mut().zip(own_exposure_effect(scope, parser)) {
            *best = best.max(inc);
        }
    }
}

fn life_reserved_for_spirit(
    scope: &SkillScope<'_>,
    mod_db: &ModDb,
    parser: &ModParser,
    eff: &GrantedEffectDef,
    level: Option<&SkillLevelDef>,
    socketed_curses: impl Fn() -> f64,
) -> f64 {
    let s = parser.stats;
    let per_spirit = scope.sum(mod_db, ModType::Base, s.life_reserve_per_spirit);
    if per_spirit <= 0.0 || !eff.has_skill_type("HasReservation") || eff.has_skill_type("ReservationBecomesCost") {
        return 0.0;
    }
    let support_levels = || {
        scope
            .supports
            .iter()
            .filter_map(|sup| sup.eff.levels.get(&sup.rank.level).or_else(|| sup.eff.levels.get(&1)))
    };
    let spirit = level.and_then(|l| l.spirit_reservation_flat).unwrap_or(0.0)
        + support_levels().filter_map(|l| l.spirit_reservation_flat).sum::<f64>()
        + socketed_curses();
    let mult: f64 = support_levels()
        .filter_map(|l| l.reservation_multiplier)
        .map(|m| 1.0 + m / 100.0)
        .product();
    let efficiency = scope.sum(mod_db, ModType::Inc, s.life_reservation_efficiency)
        + scope.sum(mod_db, ModType::Inc, s.generic_reservation_efficiency);
    let reserved = [s.life_reserved, s.reserved];
    let reserved_inc: f64 = reserved.iter().map(|&stat| scope.sum(mod_db, ModType::Inc, stat)).sum();
    let reserved_more: f64 = reserved.iter().map(|&stat| scope.more(mod_db, stat)).product();
    let efficiency_more =
        scope.more(mod_db, s.life_reservation_efficiency) * scope.more(mod_db, s.generic_reservation_efficiency);
    if reserved_inc <= -100.0 || reserved_more <= 0.0 || efficiency_more <= 0.0 {
        return 0.0;
    }
    let mult = mult * (1.0 + reserved_inc / 100.0) * reserved_more;
    let pct = spirit * per_spirit * mult / (1.0 + efficiency.max(-99.0) / 100.0) / efficiency_more;
    (pct * 100.0).round() / 100.0
}

pub(crate) fn unreserved_skills(build: &Build) -> Vec<(String, bool)> {
    let items = build.equipped_items();
    let custom = build.active_config_set_ref().into_iter().flat_map(|cs| &cs.custom_mods);
    items
        .iter()
        .flat_map(|(_, item)| item.all_mod_lines())
        .map(|line| line.text.as_str())
        .chain(custom.filter(|block| block.enabled).flat_map(|block| block.text.lines()))
        .filter_map(|line| {
            let lower = line.trim().to_ascii_lowercase();
            let rest = lower.strip_suffix(" if cast as an aura");
            let name = rest.unwrap_or(&lower).strip_suffix(" has no reservation")?;
            Some((name.to_string(), rest.is_some()))
        })
        .collect()
}

struct ReservationCost {
    multiplier: f64,
    mana: (f64, f64),
    life: (f64, f64),
    mana_scale: [f64; 3],
    life_scale: [f64; 3],
}

impl ReservationCost {
    fn new(scope: &SkillScope, mod_db: &ModDb, s: &redux_mods::WellKnownStats, slot_efficiency: f64, slot_multiplier: f64) -> Self {
        let pool = |stat| {
            let stats = [stat, s.generic_reservation_efficiency];
            let inc: f64 = stats.iter().map(|&stat| scope.sum(mod_db, ModType::Inc, stat)).sum();
            let more: f64 = stats.iter().map(|&stat| scope.more(mod_db, stat)).product();
            ((inc + slot_efficiency).max(-99.0), more)
        };
        let scale = |stat| {
            let increased = [stat, s.reserved].iter().map(|&stat| scope.sum(mod_db, ModType::Inc, stat)).sum();
            [increased, scope.more(mod_db, stat), scope.more(mod_db, s.reserved)]
        };
        Self {
            mana_scale: scale(s.mana_reserved),
            life_scale: scale(s.life_reserved),
            multiplier: (scope.mana_multiplier * slot_multiplier * 10_000.0).floor() / 10_000.0,
            mana: pool(s.reservation_efficiency),
            life: pool(s.life_reservation_efficiency),
        }
    }

    fn mana(&self, base: f64) -> f64 {
        self.reserved(base, self.mana, self.mana_scale)
    }

    fn life(&self, base: f64) -> f64 {
        self.reserved(base, self.life, self.life_scale)
    }

    fn reserved(&self, base: f64, (efficiency, more): (f64, f64), [increased, resource_more, generic_more]: [f64; 3]) -> f64 {
        let mut whole = (base * self.multiplier).trunc();
        whole += (whole * increased / 100.0).trunc();
        whole += (whole * (resource_more - 1.0)).trunc();
        whole += (whole * (generic_more - 1.0)).trunc();
        (whole / (1.0 + efficiency / 100.0) / more).round().max(0.0)
    }
}

fn socketed_item_reservation_mods(build: &Build, slot: Option<&str>) -> (bool, f64, f64) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return (false, 0.0, 1.0);
    };
    let Some(item) = build.equipped_in(slot_name) else {
        return (false, 0.0, 1.0);
    };
    let mut bm = false;
    let mut res_eff = 0.0f64;
    let mut res_mult = 1.0f64;
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if matches!(lower.as_str(), "socketed gems have blood magic" | "socketed gems cost and reserve life instead of mana") {
            bm = true;
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower);
        let Some(&v) = nums.first() else {
            continue;
        };
        match norm.as_str() {
            "socketed gems have #% increased reservation efficiency"
            | "socketed gems have #% increased mana reservation efficiency"
            | "socketed skill gems have #% increased reservation efficiency" => {
                res_eff += v;
            }
            "socketed gems have #% reduced reservation efficiency"
            | "socketed gems have #% reduced mana reservation efficiency"
            | "socketed skill gems have #% reduced reservation efficiency" => {
                res_eff -= v;
            }
            "socketed skill gems get a #% cost & reservation multiplier"
            | "socketed gems have a #% cost & reservation multiplier" => {
                res_mult *= (v / 100.0).max(0.0);
            }
            _ => {}
        }
    }
    (bm, res_eff, res_mult)
}

const DOEDRE_CURSE_ZONES: f64 = 2.0;
const DOEDRE_FROGS_PER_ZONE: f64 = 4.0;

fn slots_supporting<'a>(build: &'a Build, target: &str) -> Vec<&'a str> {
    let linked_to = |line: &str| {
        let line = line.trim().to_ascii_lowercase();
        let source = line.strip_prefix("socketed support gems can also support skills from ")?;
        match source.trim_start_matches("your ").trim_start_matches("equipped ") {
            "main hand" => Some("Weapon 1"),
            "body armour" => Some("Body Armour"),
            _ => None,
        }
    };
    build
        .equipped_items()
        .into_iter()
        .filter(|(_, item)| item.all_mod_lines().any(|line| linked_to(&line.text) == Some(target)))
        .map(|(slot, _)| slot)
        .collect()
}

fn chaos_debuffs(build: &Build, skills: &SkillDatabase, poisoned: bool) -> f64 {
    let adds_debuff = |mapping: &SkillModMapping| match mapping {
        SkillModMapping::Mod { name, tags, .. } if name == "Multiplier:ChaosDebuff" => {
            poisoned || !tags.iter().any(|tag| matches!(tag, SkillModTag::Condition { var, .. } if var == "Poisoned"))
        }
        _ => false,
    };
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let mut found: Vec<&str> = Vec::new();
    for group in groups.iter().filter(|group| group.enabled) {
        let (actives, _) = active_candidates(build, skills, group);
        for ActiveCandidate { eff, .. } in actives {
            let adds = eff.base_mods.iter().chain(eff.extra_stat_sets.iter().flat_map(|set| &set.base_mods)).any(adds_debuff);
            if adds && !found.contains(&eff.id.as_str()) {
                found.push(&eff.id);
            }
        }
    }
    found.len() as f64
}

pub(crate) fn is_swapped_out(slot: &str, active_weapon_set: u32) -> bool {
    match active_weapon_set {
        2 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
        3 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap"),
        _ => matches!(slot, "Weapon 1 Swap" | "Weapon 2 Swap" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
    }
}

fn curse_name_rank(name: &str) -> usize {
    const NAMES: [&str; 13] = [
        "Temporal Chains",
        "Enfeeble",
        "Vulnerability",
        "Elemental Weakness",
        "Flammability",
        "Frostbite",
        "Conductivity",
        "Despair",
        "Punishment",
        "Warlord's Mark",
        "Assassin's Mark",
        "Sniper's Mark",
        "Poacher's Mark",
    ];
    NAMES.iter().position(|entry| *entry == name).map_or(0, |at| at + 1)
}

fn curse_priority(name: &str, group: &redux_core::SocketGroup, gem_idx: usize, is_aura: bool) -> usize {
    const SLOTS: [&str; 10] = [
        "Weapon 1",
        "Amulet",
        "Helmet",
        "Weapon 2",
        "Body Armour",
        "Gloves",
        "Boots",
        "Ring 1",
        "Ring 2",
        "Ring 3",
    ];
    let rank = |list: &[&str], wanted: &str| list.iter().position(|entry| *entry == wanted).map_or(0, |at| at + 1);
    let from_item = group.source.is_some();
    let slot = group.slot.as_deref().unwrap_or_default().trim_end_matches(" Swap");
    let slot = if from_item && slot.starts_with("Ring") { "Ring 1" } else { slot };
    let socket = (gem_idx + 1).min(8);
    let source = match (is_aura, from_item) {
        (true, _) => 20_000,
        (false, true) => 11_000,
        (false, false) => 0,
    };
    curse_name_rank(name) + socket * 100 + rank(&SLOTS, slot) * 1000 + source
}

fn grants_curse(skills: &SkillDatabase, eff: &GrantedEffectDef) -> bool {
    eff.stats
        .iter()
        .chain(eff.constant_stats.iter().map(|(name, _)| name))
        .flat_map(|name| skills.stat_mappings(eff, name).unwrap_or(&[]))
        .any(|m| match m {
            SkillModMapping::Mod { global_effect, .. } | SkillModMapping::Flag { global_effect, .. } => {
                matches!(global_effect.as_deref(), Some("Curse" | "CurseBuff"))
            }
            _ => false,
        })
}

fn strongest_mark(build: &Build, skills: &SkillDatabase, groups: &[redux_core::SocketGroup]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, (usize, usize))> = None;
    for (g_idx, group) in groups.iter().enumerate().filter(|(_, group)| group.enabled) {
        for (gem_idx, gem) in group.gems.iter().enumerate().filter(|(_, gem)| gem.enabled) {
            for eff in buff_effects(build.game, skills, gem).filter(|eff| eff.is_mark() && grants_curse(skills, eff)) {
                let own_gem = skills.gem_for_effect(&gem.gem_id, &eff.id).is_some_and(|info| info.name == eff.name);
                let priority = curse_priority(&eff.name, group, if own_gem { gem_idx } else { 0 }, false);
                if best.is_none_or(|(held, _)| held < priority) {
                    best = Some((priority, (g_idx, gem_idx)));
                }
            }
        }
    }
    best.map(|(_, socket)| socket)
}

type GolemBuffs<'a> = FxHashMap<(&'a str, String), (f64, (usize, usize))>;

fn strongest_golem_buffs<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    parser: &ModParser,
    groups: &[(usize, &redux_core::SocketGroup)],
    remote_supports: &[String],
    mod_db: &ModDb,
    ctx: &EvalContext,
) -> GolemBuffs<'a> {
    let mut best = GolemBuffs::default();
    for &(g_idx, group) in groups.iter().filter(|_| build.game == Game::Poe1) {
        let ranker = GemRanker { build, skills, parser, group, home: None, remote_supports };
        for (gem_idx, gem) in group.gems.iter().enumerate().take(own_skill_gems(skills, group)).filter(|(_, gem)| gem.enabled) {
            for eff in buff_effects(build.game, skills, gem).filter(|eff| eff.has_skill_type("Golem") && !eff.support) {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                let (stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                let effect = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db).effect(mod_db, &[parser.stats.buff_effect]);
                for (stat, value) in &stats {
                    let value = value.abs() * effect;
                    let held = best.entry((eff.id.as_str(), stat.to_string())).or_insert((value, (g_idx, gem_idx)));
                    if held.0 < value {
                        *held = (value, (g_idx, gem_idx));
                    }
                }
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn strongest_auras<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    parser: &ModParser,
    groups: &[(usize, &redux_core::SocketGroup)],
    other_sets: &[WeaponSetContext],
    remote_supports: &[String],
    mod_db: &ModDb,
    ctx: &EvalContext,
) -> [FxHashMap<&'a str, (usize, usize)>; 2] {
    type Best = ((u64, u32, u32), (usize, usize));
    let mut best: FxHashMap<&str, Best> = FxHashMap::default();
    let mut only_shared: FxHashMap<&str, Best> = FxHashMap::default();
    let grants = |eff: &GrantedEffectDef, name: &str, wanted: &str| {
        skills.stat_mappings(eff, name).is_some_and(|mapped| {
            mapped.iter().any(|m| matches!(m, SkillModMapping::Mod { global_effect: Some(kind), .. } if kind == wanted))
        })
    };
    for &(g_idx, group) in groups {
        let home = other_sets.iter().find(|other| other.weapon_set == build.group_weapon_set(Some(group)));
        let ranker = GemRanker { build, skills, parser, group, home, remote_supports };
        for (gem_idx, gem) in group.gems.iter().enumerate().take(own_skill_gems(skills, group)).filter(|(_, gem)| gem.enabled) {
            for eff in buff_effects(build.game, skills, gem).filter(|eff| (eff.is_aura() || eff.rule_id().contains("Banner") || eff.has_skill_type("Warcry") || build.game == Game::Poe2) && !eff.support && !eff.is_curse()) {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                let source = skills.effects.get(&eff.id.replace("BannerReservation", "Banner")).unwrap_or(eff);
                let (stats, level) = skills.eval_skill_stats(build.game, source, rank.level, rank.quality, build.level);
                let is_aura = eff.is_aura() || eff.rule_id().contains("Banner");
                let is_warcry = build.game == Game::Poe1 && eff.has_skill_type("Warcry");
                let kind = match (is_aura, is_warcry) {
                    (true, _) => "Aura",
                    (_, true) => "Warcry",
                    _ => "Buff",
                };
                if !is_aura && !stats.keys().any(|name| grants(source, name, kind)) {
                    continue;
                }
                let granted: f64 = stats
                    .iter()
                    .filter(|(name, _)| grants(source, name, kind))
                    .map(|(_, value)| value.abs())
                    .sum();
                let scope = SkillScope::new(&ranker, gem, source, rank, ctx, mod_db);
                let uptime = if is_warcry { warcry_scale(&scope, mod_db, parser, &[], (0.0, false), &stats, level.as_ref()) } else { 1.0 };
                let effect = scope.effect(mod_db, &[parser.stats.aura_effect]) * uptime;
                let only_for_allies = scope
                    .supports
                    .iter()
                    .any(|sup| matches!(sup.eff.id.as_str(), "SupportGenerosity" | "SupportAwakenedGenerosity"));
                let power = ((granted * effect * 1e3) as u64, rank.level, rank.quality.percent);
                let strength = if only_for_allies { (0, 0, 0) } else { power };
                if only_for_allies && build.game == Game::Poe1 {
                    let held = only_shared.entry(eff.id.as_str()).or_insert((power, (g_idx, gem_idx)));
                    if held.0 < power {
                        *held = (power, (g_idx, gem_idx));
                    }
                }
                let held = best.entry(eff.id.as_str()).or_insert((strength, (g_idx, gem_idx)));
                if held.0 < strength {
                    *held = (strength, (g_idx, gem_idx));
                }
            }
        }
    }
    only_shared.retain(|id, shared| best.get(id).is_some_and(|own| own.0 > (0, 0, 0) && own.0 < shared.0));
    [best, only_shared].map(|auras| auras.into_iter().map(|(id, (_, socket))| (id, socket)).collect())
}

struct SlottedCurse<'a> {
    id: &'a str,
    priority: usize,
    is_mark: bool,
    socket: (usize, usize),
}

const ITEM_CURSE: (usize, usize) = (usize::MAX, 0);
const MERCENARY_CURSE: (usize, usize) = (usize::MAX, 1);

fn slot_curse<'a>(slotted: &mut Vec<SlottedCurse<'a>>, curse: SlottedCurse<'a>, limit: usize) {
    if let Some(same) = slotted.iter_mut().find(|other| other.id == curse.id) {
        if same.priority < curse.priority {
            *same = curse;
        }
    } else if curse.is_mark && slotted.iter().any(|other| other.is_mark) {
    } else if slotted.len() < limit {
        slotted.push(curse);
    } else if let Some(weaker) = slotted.iter_mut().rev().find(|other| other.priority < curse.priority) {
        *weaker = curse;
    }
}

fn curses_from_flasks<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    parser: &ModParser,
    ctx: &EvalContext,
) -> Vec<(&'a GrantedEffectDef, u32)> {
    if build.game != Game::Poe1 || !parser.cond_id("UsingFlask").is_some_and(|id| ctx.condition(id)) {
        return Vec::new();
    }
    let mut curses = Vec::new();
    for line in build.equipped_items().into_iter().filter(|(slot, _)| slot.contains("Flask")).flat_map(|(_, flask)| flask.all_mod_lines()) {
        let text = line.text.trim().to_ascii_lowercase();
        let granted = text.strip_prefix("grants level ").and_then(|rest| rest.split_once(' ')).and_then(|(level, rest)| {
            let name = rest.strip_suffix(" curse aura during effect").or_else(|| rest.strip_suffix(" curse aura during flask effect"))?;
            let named = |eff: &&GrantedEffectDef| eff.is_curse() && !eff.support && eff.name.eq_ignore_ascii_case(name);
            Some((skills.effects.values().filter(named).min_by_key(|eff| eff.id.len())?, level.parse().ok()?))
        });
        if let Some((curse, level)) = granted.filter(|(curse, _): &(&GrantedEffectDef, u32)| curses.iter().all(|(own, _): &(&GrantedEffectDef, u32)| own.id != curse.id)) {
            curses.push((curse, level));
        }
    }
    curses
}

fn curses_within_limit<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    groups: &[redux_core::SocketGroup],
    linked_groups: &[Option<redux_core::SocketGroup>],
    item_curses: &[(&'a GrantedEffectDef, u32)],
    limit: usize,
) -> FxHashMap<&'a str, (usize, usize)> {
    let active_set = build.active_weapon_set();
    let mut slotted: Vec<SlottedCurse<'a>> = Vec::new();
    let mut unlimited: Vec<SlottedCurse<'a>> = Vec::new();
    let mut by_minions: Vec<SlottedCurse<'a>> = Vec::new();
    for (g_idx, group) in groups.iter().enumerate() {
        let in_use = build.game == Game::Poe2
            || !group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, active_set))
            || g_idx == build.main_group_index();
        if !group.enabled || !in_use {
            continue;
        }
        let supports: Vec<&GrantedEffectDef> = linked_groups[g_idx]
            .as_ref()
            .unwrap_or(group)
            .gems
            .iter()
            .filter(|gem| gem.enabled)
            .filter_map(|gem| Some((gem, skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?)))
            .flat_map(|(gem, own)| {
                let paired = skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id);
                std::iter::once(own).chain(paired.filter(|eff| eff.id != own.id))
            })
            .filter(|eff| eff.support)
            .collect();
        let own_skills = own_skill_gems(skills, group);
        for (gem_idx, gem) in group.gems.iter().enumerate().filter(|(_, gem)| gem.enabled) {
            for eff in buff_effects(build.game, skills, gem) {
                let is_mark = eff.is_mark();
                if eff.support || !(eff.is_curse() || is_mark) || !grants_curse(skills, eff) {
                    continue;
                }
                if is_mark && build.game == Game::Poe2 {
                    continue;
                }
                let own_gem = build.game == Game::Poe1
                    || skills.gem_for_effect(&gem.gem_id, &eff.id).is_some_and(|info| info.name == eff.name);
                let is_aura = eff.has_skill_type("Aura")
                    || supports
                        .iter()
                        .any(|sup| sup.add_skill_types.iter().any(|ty| ty == "Aura") && sup.can_support(build.game, eff));
                let curse = SlottedCurse {
                    id: &eff.id,
                    priority: curse_priority(&eff.name, group, if own_gem { gem_idx } else { 0 }, is_aura),
                    is_mark,
                    socket: (g_idx, gem_idx),
                };
                if gem_idx >= own_skills {
                    by_minions.push(curse);
                    continue;
                }
                let ignores_limit = |sup: &&GrantedEffectDef| {
                    sup.stats.iter().any(|stat| stat == "curse_ignores_curse_limit") && sup.can_support(build.game, eff)
                };
                if !is_mark && supports.iter().any(ignores_limit) {
                    unlimited.push(curse);
                    continue;
                }
                slot_curse(&mut slotted, curse, limit);
            }
        }
    }
    for (eff, _) in item_curses {
        let priority = curse_name_rank(&eff.name) + 100;
        slot_curse(&mut slotted, SlottedCurse { id: &eff.id, priority, is_mark: eff.is_mark(), socket: ITEM_CURSE }, limit);
    }
    for curse in by_minions {
        slot_curse(&mut slotted, curse, limit);
    }
    for (id, name, is_mark, gem_idx) in crate::mercenary::curses(build, skills) {
        let priority = curse_priority(name, &redux_core::SocketGroup::default(), gem_idx, false);
        let curse = SlottedCurse { id, priority, is_mark, socket: MERCENARY_CURSE };
        if is_mark && slotted.iter().any(|other| other.is_mark) {
            continue;
        }
        // PoB gives a mercenary's curses only the first slot.
        match slotted.first_mut() {
            Some(first) if first.priority < curse.priority => *first = curse,
            Some(_) => {}
            None => slotted.push(curse),
        }
    }
    for curse in unlimited {
        match slotted.iter_mut().find(|other| other.id == curse.id) {
            Some(same) if same.priority < curse.priority => *same = curse,
            Some(_) => {}
            None => slotted.push(curse),
        }
    }
    slotted.into_iter().map(|curse| (curse.id, curse.socket)).collect()
}

fn takes_no_supports(build: &Build, group: &redux_core::SocketGroup) -> bool {
    let id = group.source.as_deref().and_then(|source| source.strip_prefix("Item:")?.split(':').next()?.parse::<u32>().ok());
    let (Some(item), Some(gem)) = (id.and_then(|id| build.items.get(&id)), group.gems.first()) else {
        return false;
    };
    let name = gem.name_spec.to_ascii_lowercase();
    let without_level = |line: &str| {
        let text = line.to_ascii_lowercase();
        let Some((before, after)) = text.split_once(&name).filter(|_| !name.is_empty()) else { return false };
        if before.contains("curse ") && before.contains("enemies with ") {
            return true;
        }
        let verb = before.trim_end().trim_end_matches(" with").rsplit(' ').next().unwrap_or_default();
        matches!(verb, "trigger" | "triggers" | "cast" | "casts" | "attack" | "attacks")
            && [" on ", " when hit", " when your skills or minions kill", " when you take a critical strike"].iter().any(|when| after.starts_with(when))
    };
    item.all_mod_lines().any(|line| without_level(line.text.trim()))
}

pub(crate) fn with_slot_supports(
    build: &Build,
    skills: &SkillDatabase,
    groups: &[redux_core::SocketGroup],
    group: &redux_core::SocketGroup,
) -> Option<redux_core::SocketGroup> {
    let slot = group.slot.as_deref()?;
    if build.game == Game::Poe1 && takes_no_supports(build, group) {
        return None;
    }
    let mut support_slots = slots_supporting(build, slot);
    let from_item = group.source.as_deref().is_some_and(|s| s.starts_with("Item:"));
    if from_item || (group.source.is_some() && build.game == Game::Poe1) {
        support_slots.push(slot);
    }
    if support_slots.is_empty() {
        return None;
    }
    let is_support = |gem: &redux_core::Gem| {
        skills
            .resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
            .is_some_and(|eff| eff.support && !(group.source.is_some() && eff.support_gems_only))
    };
    let mut linked = group.clone();
    for (home, place, gem) in groups
        .iter()
        .filter(|g| g.enabled && !std::ptr::eq(*g, group))
        .filter(|g| g.source.is_none() || build.game == Game::Poe1)
        .filter(|g| g.slot.as_deref().is_some_and(|s| support_slots.contains(&s)))
        .flat_map(|g| g.gems.iter().enumerate().map(move |(place, gem)| (g, place, gem)))
        .filter(|(_, _, gem)| gem.enabled && is_support(gem))
    {
        let in_slot = groups.iter().filter(|g| g.slot == home.slot).flat_map(|g| &g.gems).filter(|g| !g.imbued);
        let borrowed = redux_core::Gem {
            borrowed_from: Some(redux_core::BorrowedSocket {
                slot: home.slot.clone().unwrap_or_default(),
                place_in_slot: in_slot.into_iter().position(|g| std::ptr::eq(g, gem)).unwrap_or(usize::MAX),
                place_in_group: place - home.gems[..place].iter().filter(|g| g.imbued).count(),
            }),
            ..gem.clone()
        };
        match linked.gems.iter_mut().find(|own| own.skill_id == gem.skill_id) {
            Some(own) if own.level < gem.level => *own = borrowed,
            Some(_) => {}
            None => linked.gems.push(borrowed),
        }
    }
    Some(linked)
}

pub(crate) struct ActiveCandidate<'a> {
    pub gem: &'a redux_core::Gem,
    pub eff: &'a GrantedEffectDef,
    trigger_rate: Option<f64>,
    pub is_triggered: bool,
    pub inherits_level_of: Option<&'a GrantedEffectDef>,
    pub(crate) granted_by: Option<&'a redux_core::Gem>,
}
type SupportGems<'a> = Vec<(&'a redux_core::Gem, &'a GrantedEffectDef)>;

/// A support works once: the highest level of those linked and those items give, and an Awakened gem before its plain form.
fn keep_best_supports(linked: &mut SupportGems, granted: &mut Vec<(u32, &GrantedEffectDef)>) {
    let mut kept: SupportGems = Vec::with_capacity(linked.len());
    for &(gem, sup) in linked.iter() {
        match kept.iter_mut().find(|(_, other)| other.id == sup.id) {
            Some(other) if (gem.level, gem.quality) > (other.0.level, other.0.quality) => *other = (gem, sup),
            Some(_) => {}
            None => kept.push((gem, sup)),
        }
    }
    *linked = kept.iter().filter(|(_, sup)| !kept.iter().any(|(_, other)| other.is_awakened_form_of(sup))).copied().collect();
    let mut best: Vec<(u32, &GrantedEffectDef)> = Vec::with_capacity(granted.len());
    for &(level, sup) in granted.iter() {
        match best.iter_mut().find(|(_, other)| other.id == sup.id) {
            Some(other) => other.0 = other.0.max(level),
            None => best.push((level, sup)),
        }
    }
    best.retain(|&(level, sup)| {
        !linked.iter().any(|(gem, own)| own.id == sup.id && gem.level >= level || own.is_awakened_form_of(sup))
    });
    linked.retain(|(_, own)| !best.iter().any(|(_, sup)| sup.id == own.id));
    *granted = best;
}

pub(crate) fn active_candidates<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    grp: &'a redux_core::SocketGroup,
) -> (Vec<ActiveCandidate<'a>>, SupportGems<'a>) {
    let mut active_gems: Vec<ActiveCandidate<'a>> = Vec::new();
    let mut support_gems: SupportGems<'a> = Vec::new();
    let mut first_active: Option<(&redux_core::Gem, &GrantedEffectDef)> = None;

    let own_skills = own_skill_gems(skills, grp);
    for (gem_idx, gem) in grp.gems.iter().enumerate() {
        if !gem.enabled {
            continue;
        }
        let Some(eff) =
            skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
        else {
            continue;
        };
        let mut granted: Vec<&GrantedEffectDef> = skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id).collect();
        if !granted.iter().any(|e| e.id == eff.id) {
            granted.insert(0, eff);
        }
        for (idx, granted_eff) in granted.into_iter().enumerate() {
            if granted_eff.support {
                support_gems.push((gem, granted_eff));
                continue;
            }
            if gem_idx >= own_skills {
                continue;
            }
            if granted_eff.has_global_effect() && !gem.enable_global.get(idx).copied().unwrap_or(false) {
                continue;
            }
            if !eff.support {
                first_active.get_or_insert((gem, granted_eff));
            }
            active_gems.push(ActiveCandidate {
                gem,
                eff: granted_eff,
                trigger_rate: None,
                is_triggered: idx > 0 && granted_eff.has_skill_type("Triggered"),
                inherits_level_of: None,
                granted_by: (eff.support && build.game == Game::Poe2).then_some(gem),
            });
        }
    }
    for &(sup_gem, sup_eff) in &support_gems {
        let granted = match sup_eff.id.as_str() {
            "SupportImpendingDoomPlayer" => Some("DoomBlastPlayer"),
            "SupportImpendingDoomTwoPlayer" => Some("DoomBlastPlayerTwo"),
            _ => None,
        };
        if let Some(gid) = granted {
            if let Some(geff) = skills.effects.get(gid).filter(|_| !active_gems.iter().any(|known| known.eff.id == gid)) {
                active_gems.push(ActiveCandidate {
                    gem: first_active.map_or(sup_gem, |(gem, _)| gem),
                    eff: geff,
                    trigger_rate: None,
                    is_triggered: true,
                    inherits_level_of: first_active.map(|(_, eff)| eff),
                    granted_by: None,
                });
            }
        }
    }

    let extra_zones: f64 = support_gems
        .iter()
        .flat_map(|(_, sup)| &sup.constant_stats)
        .filter(|(stat, _)| stat == "base_limit_+")
        .map(|(_, value)| value)
        .sum();
    for frog in active_gems.iter_mut().filter(|c| c.eff.rule_id() == "ChaosFrogExplosionPlayer") {
        frog.trigger_rate = Some(DOEDRE_FROGS_PER_ZONE * (DOEDRE_CURSE_ZONES + extra_zones));
    }
    drop_unmatched_contexts(build.game, &mut active_gems, &support_gems);
    let own: Vec<_> = active_gems.iter().filter(|c| c.granted_by.is_none()).map(|c| (c.gem, c.eff)).collect();
    for granted in &mut active_gems {
        let Some(support) = granted.granted_by else { continue };
        let supported = own.iter().find(|(gem, eff)| {
            compatible_supports(build.game, skills, grp, gem, eff).any(|(source, _)| std::ptr::eq(source, support))
        });
        if let Some(&(gem, eff)) = supported {
            granted.gem = gem;
            granted.inherits_level_of = Some(eff);
        }
    }
    (active_gems, support_gems)
}

fn corrupted_blood_life_share(build: &Build, group: &redux_core::SocketGroup) -> f64 {
    let id = group.source.as_deref().and_then(|source| source.strip_prefix("Item:")?.split(':').next()?.parse::<u32>().ok());
    let text = id.and_then(|id| build.items.get(&id)).map_or_else(String::new, |item| item.raw.split_whitespace().collect::<Vec<_>>().join(" "));
    text.split_once("Inflict Corrupted Blood for ")
        .and_then(|(_, rest)| rest.split_once("on Block, dealing "))
        .and_then(|(_, rest)| rest.split_once('%')?.0.parse::<f64>().ok())
        .map_or(0.0, |percent| percent / 100.0)
}

fn inherited_level(gem: &redux_core::Gem, level: u32) -> u32 {
    i64::from(level).saturating_sub(i64::from(gem.corrupt_level)).max(1) as u32
}

pub(crate) fn is_living_bolt(eff: &GrantedEffectDef) -> bool {
    eff.rule_id().contains("LivingLightningZap")
}

fn support_context(eff: &GrantedEffectDef) -> Option<&'static str> {
    ["Attack", "Spell"].into_iter().find(|kind| eff.name.ends_with(&format!("(<<support_context_{}>>)", kind.to_ascii_lowercase())))
}

fn drop_unmatched_contexts(game: Game, candidates: &mut Vec<ActiveCandidate<'_>>, supports: &SupportGems<'_>) {
    let mut seen: Vec<*const redux_core::Gem> = Vec::new();
    let mut keep = Vec::with_capacity(candidates.len());
    for candidate in candidates.iter() {
        let (Some(gem), Some(own)) = (candidate.granted_by, support_context(candidate.eff)) else {
            keep.push(true);
            continue;
        };
        let supported = |kind: &str| {
            candidates.iter().filter(|other| support_context(other.eff).is_none() && other.eff.has_skill_type(kind)).any(|other| {
                supports.iter().any(|(source, support)| std::ptr::eq(*source, gem) && support.can_support(game, other.eff))
            })
        };
        let any = supported("Attack") || supported("Spell");
        keep.push(if any { supported(own) } else { !seen.contains(&std::ptr::from_ref(gem)) });
        seen.push(gem);
    }
    let mut keep = keep.into_iter();
    candidates.retain(|_| keep.next().unwrap_or(true));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_main_active_skill(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    rules: crate::GameRules,
    weapon: Option<LocalWeaponStats>,
    offhand_weapon: Option<(LocalWeaponStats, &str)>,
    life_flask_recovery: f64,
    remote_support_lines: &[String],
    hands: Option<&crate::gear_state::Hands>,
    ctx: &mut EvalContext,
    combat: &mut crate::env::CombatConfig,
    mod_db: &mut ModDb,
    link: &mut crate::minion::MinionLink<'_>,
) -> Option<SkillInput> {
    let skill_set = build.active_skill_set_ref()?;
    let grp_idx = build.main_group_index();
    let grp = skill_set
        .groups
        .get(grp_idx)
        .or_else(|| skill_set.groups.iter().find(|g| g.enabled))?;
    let linked = with_slot_supports(build, skills, &skill_set.groups, grp);
    let grp = linked.as_ref().unwrap_or(grp);

    let ranker = GemRanker {
        build,
        skills,
        parser,
        group: grp,
        home: None,
        remote_supports: remote_support_lines,
    };

    let (active_gems, mut support_gems) = active_candidates(build, skills, grp);
    let active_idx = grp.main_active_skill.saturating_sub(1) as usize;
    let has_meta_trigger = active_gems
        .iter()
        .any(|c| c.eff.has_skill_type("Meta") && !c.eff.has_base_flag("totem") && !c.eff.rule_id().starts_with("MetaMirage"))
        || support_gems.iter().any(|(_, se)| {
            (se.id.starts_with("SupportMeta") && !is_totem_support(se))
                || se.id == "SupportSpellslingerPlayer"
        });
    let chosen = active_gems.get(active_idx).or_else(|| active_gems.last())?;
    let (main_gem, mut main_eff) = (chosen.gem, chosen.eff);
    let mut crossbow_bolt_count = 1.0f64;
    let mut crossbow_reload_time = 0.0f64;
    if main_eff.has_skill_type("CrossbowAmmoSkill") {
        let ammo = ranker.supported_rank(main_gem, main_eff, ctx, mod_db);
        let (ammo_stats, _) =
            skills.eval_skill_stats(build.game, main_eff, ammo.level, ammo.quality, build.level);
        crossbow_bolt_count = ammo_stats.get("base_number_of_crossbow_bolts").copied().unwrap_or(0.0);
        if let Some(&rel_more) = ammo_stats.get("active_skill_reload_speed_+%_final") {
            mod_db.add(Modifier::new(parser.stats.reload_speed, ModType::More, rel_more).with_source(400_000));
        }
        let paired = skills
            .gems_by_id
            .get(&main_gem.gem_id)
            .and_then(|g| g.additional_granted_effect_id.as_deref())
            .and_then(|id| skills.effects.get(id))
            .or_else(|| {
                main_eff
                    .id
                    .strip_suffix("AmmoPlayer")
                    .and_then(|p| skills.effects.get(&format!("{p}Player")))
            });
        if let Some(firing) = paired {
            main_eff = firing;
        }
        crossbow_reload_time = weapon.map_or(0.0, |w| w.reload_time);
    } else if main_eff.has_skill_type("CrossbowSkill") {
        crossbow_reload_time = weapon.map_or(0.0, |w| w.reload_time);
        let basic_bolts = || skills.effects.get("UnloadAmmoPlayer").filter(|_| main_eff.rule_id() == "MeleeCrossbowPlayer");
        if let Some(ammo_eff) = active_gems
            .iter()
            .find(|c| c.gem.gem_id == main_gem.gem_id && c.eff.has_skill_type("CrossbowAmmoSkill"))
            .map(|c| c.eff)
            .or_else(basic_bolts)
        {
            let ammo = ranker.supported_rank(main_gem, ammo_eff, ctx, mod_db);
            let (ammo_stats, _) =
                skills.eval_skill_stats(build.game, ammo_eff, ammo.level, ammo.quality, build.level);
            crossbow_bolt_count = ammo_stats.get("base_number_of_crossbow_bolts").copied().unwrap_or(0.0);
            if let Some(&rel_more) = ammo_stats.get("active_skill_reload_speed_+%_final") {
                mod_db.add(Modifier::new(parser.stats.reload_speed, ModType::More, rel_more).with_source(400_000));
            }
        }
    }
    let is_meta_triggered = has_meta_trigger && !main_eff.has_skill_type("Meta") && !is_living_bolt(main_eff);
    let is_triggered = chosen.is_triggered || is_meta_triggered;
    let trigger_rate = chosen.trigger_rate;
    let meta_trigger = if is_meta_triggered && trigger_rate.is_none() {
        crate::meta_trigger::MetaTrigger::resolve(&ranker, ctx, mod_db).map(Box::new)
    } else {
        None
    };

    let link_trigger = crate::link_trigger::LinkTrigger::resolve(&ranker, main_gem, main_eff, hands, ctx, mod_db).map(Box::new);
    let event_trigger =
        crate::event_trigger::EventTrigger::resolve(&ranker, main_gem, main_eff, ctx, mod_db).map(Box::new);
    let link_trigger_found = link_trigger.is_some();
    let is_triggered = is_triggered || link_trigger_found;
    let waits_for_trigger = is_triggered && (build.game == Game::Poe1 || meta_trigger.is_some());
    let snipe = crate::link_trigger::SnipeUse::resolve(&ranker, main_gem, main_eff, ctx, mod_db);
    if let Some(snipe) = &snipe {
        for (flags, more) in [(ModFlags::HIT, snipe.hit_more), (ModFlags::AILMENT, snipe.ailment_more)] {
            let bonus = Modifier::new(parser.stats.damage, ModType::More, more).with_source(redux_mods::store::TRIGGER_BONUS_SOURCE);
            mod_db.add(bonus.with_flags(flags, KeywordFlags::empty()));
        }
    }

    let mut implicit_supports: Vec<(u32, &GrantedEffectDef)> =
        socketed_item_supported_by_gems(build, grp.slot.as_deref(), skills);
    implicit_supports.extend(supports_granted_elsewhere(
        remote_support_lines,
        grp.slot.as_deref(),
        grp.source.as_deref(),
        skills,
    ));
    keep_best_supports(&mut support_gems, &mut implicit_supports);
    let main_gem_info = skills.gem_for_effect(&main_gem.gem_id, &main_eff.id);
    apply_socketed_item_local_skill_mods(build, grp.slot.as_deref(), main_gem_info, parser, mod_db);
    let candidates: Vec<&GrantedEffectDef> = support_gems
        .iter()
        .map(|(_, sup)| *sup)
        .chain(implicit_supports.iter().map(|(_, sup)| *sup))
        .collect();
    let supported = link.summoner.filter(|_| !link.socketed).unwrap_or(main_eff);
    let blocked = |sup: &GrantedEffectDef| {
        link.summoner.is_some() && sup.is_trigger
            || link.socketed
            && sup.ignore_minion_types
            && link.summoner.is_some_and(|summoner| summoner.minion_skill_support.as_ref() != Some(&sup.id))
    };
    let allowed: Vec<&GrantedEffectDef> = candidates.iter().copied().filter(|sup| !blocked(sup)).collect();
    let mut fitting = accepted_supports(build.game, supported, &allowed).into_iter();
    let mut accepted = candidates.iter().map(|sup| !blocked(sup) && fitting.next().unwrap_or(false)).collect::<Vec<_>>().into_iter();
    let every_support = support_gems.clone();
    support_gems.retain(|_| accepted.next().unwrap_or(false));
    implicit_supports.retain(|_| accepted.next().unwrap_or(false));
    let linked_supports: Vec<&GrantedEffectDef> =
        support_gems.iter().map(|&(_, sup)| sup).chain(implicit_supports.iter().map(|&(_, sup)| sup)).collect();
    let connected_supports: Vec<&GrantedEffectDef> = every_support
        .iter()
        .map(|&(_, sup)| sup)
        .enumerate()
        .filter(|(index, sup)| !replaced_by_later(sup, every_support[index + 1..].iter().map(|&(_, later)| later)))
        .map(|(_, sup)| sup)
        .chain(implicit_supports.iter().map(|&(_, sup)| sup))
        .collect();
    for (per_support, colour, raised) in [
        (parser.stats.damage_per_red_support, 1, &["Damage"][..]),
        (parser.stats.speed_per_green_support, 2, &["Speed", "WarcrySpeed", "TotemPlacementSpeed"][..]),
        (parser.stats.crit_chance_per_blue_support, 3, &["CritChance"][..]),
    ] {
        let mut granted = None;
        mod_db.overlay(&[]).for_each_matching(per_support, ModType::Flag, ctx, |value, source| {
            granted.get_or_insert((value, source));
        });
        let Some((value, source)) = granted else { continue };
        let connected = connected_supports.iter().filter(|sup| sup.color == colour).count() as f64;
        for stat in raised.iter().flat_map(|name| parser.resolve_pob_stat(name, None)) {
            mod_db.add(Modifier::new(stat, ModType::Inc, value * connected).with_source(source));
        }
    }
    for (_, sup_eff) in &implicit_supports {
        if sup_eff.id == "SupportArcaneSurge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
    }

    let mut sup_adds_mine = false;
    let mut sup_adds_trap = false;
    let mut sup_adds_totem = false;
    for &(sup_gem, sup_eff) in &support_gems {
        if build.game == Game::Poe1 && link.summoner.is_none() && (sup_eff.id == "SupportArcaneSurge" || sup_gem.name_spec == "Arcane Surge") {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
        if sup_eff.add_flags.iter().any(|f| f == "mine") {
            sup_adds_mine = true;
        }
        if sup_eff.add_flags.iter().any(|f| f == "trap") {
            sup_adds_trap = true;
        }
        if is_totem_support(sup_eff) {
            sup_adds_totem = true;
        }
        for fname in &sup_eff.base_mod_flags {
            push_skill_mod(parser, mod_db, fname, "FLAG", 1.0, 0, 0, &[], 410_000);
        }
    }

    for (_, sup_eff) in &implicit_supports {
        let adds = |flag: &str| sup_eff.add_flags.iter().any(|f| f == flag);
        sup_adds_mine |= adds("mine");
        sup_adds_trap |= adds("trap");
        sup_adds_totem |= is_totem_support(sup_eff);
    }

    let mirage_warriors = support_gems
        .iter()
        .any(|(_, sup)| sup.id == "GeneralsCrySupport" && main_eff.has_skill_type("Melee") && main_eff.is_attack());

    let GemRank {
        level: eff_level,
        quality: mut eff_quality,
        mut level_parts,
        mut quality_parts,
    } = ranker.supported_rank(main_gem, chosen.inherits_level_of.unwrap_or(main_eff), ctx, mod_db);
    if let Some(support) = chosen.granted_by {
        eff_quality.percent = eff_quality.percent.saturating_sub(main_gem.quality) + support.quality;
        quality_parts.own += f64::from(support.quality) - f64::from(main_gem.quality);
    }
    let eff_level = match chosen.inherits_level_of {
        Some(_) => inherited_level(main_gem, eff_level),
        None => eff_level,
    };
    if chosen.inherits_level_of.is_some() {
        level_parts = GemParts { own: eff_level.into(), ..GemParts::default() };
    }
    let picked_ss = main_gem.stat_sets.iter().find(|(effect, _)| *effect == main_eff.id).map(|(_, index)| *index);
    let chosen_ss = picked_ss.unwrap_or_else(|| main_eff.default_stat_set());
    let actor = if link.summoner.is_some() { ActorLevel::minion(build.level) } else { build.level.into() };
    let (stat_vals, lvl_row) = skills.eval_stat_set_stats(
        build.game,
        main_eff,
        chosen_ss,
        eff_level,
        eff_quality,
        actor,
    );
    if main_eff.rule_id() == "ShieldWallPlayer" && combat.shield_wall_destroyed != Some(false) {
        ctx.set_condition(parser.conds.shield_wall_destroyed_by_you, true);
    }
    let bypasses_cooldown = setting_skips_cooldown(build, &main_eff.id)
        .unwrap_or_else(|| main_eff.base_mod_flags.iter().any(|flag| flag == "CooldownDoesNotLimitSkillSpeed"));
    let active_ss_map = if chosen_ss >= 2 {
        main_eff
            .extra_stat_sets
            .get((chosen_ss - 2) as usize)
            .map(|ss| &ss.local_stat_map)
    } else {
        None
    };
    let show_average_mapped = stat_vals.contains_key("base_skill_show_average_damage_instead_of_dps")
        && active_ss_map
            .and_then(|m| m.get("base_skill_show_average_damage_instead_of_dps").map(Vec::as_slice))
            .or_else(|| skills.stat_mappings(main_eff, "base_skill_show_average_damage_instead_of_dps"))
            .is_some_and(|ms| !ms.is_empty());
    let marked_as_triggered = stat_vals.keys().filter_map(|stat| skills.stat_mappings(main_eff, stat)).flatten().any(
        |m| matches!(m, SkillModMapping::SkillData { key, .. } if key == "triggered"),
    );
    let part_no = main_gem.skill_part.unwrap_or(1).max(1);
    let show_average_from_data = main_eff
        .base_mods_of(chosen_ss)
        .filter_map(|m| match m {
            SkillModMapping::SkillData { key, value, tags, .. }
                if key == "showAverage" && part_allows(parser, ctx, main_eff, tags, part_no) =>
            {
                Some(value.unwrap_or(1.0) > 0.0)
            }
            _ => None,
        })
        .last();
    let adds_cooldown = |sup: &GrantedEffectDef| {
        let (_, row) = skills.eval_skill_stats(build.game, sup, 1, 0, build.level);
        row.and_then(|row| row.cooldown).is_some_and(|added| added > 0.0)
    };
    let has_cooldown = lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0) > 0.0
        || build.game == Game::Poe2 && !is_triggered && linked_supports.iter().any(|sup| adds_cooldown(sup));
    let thrown = |flag: &str, ty: &str| main_eff.has_base_flag(flag) || main_eff.has_skill_type(ty);
    let is_thrown = sup_adds_mine || sup_adds_trap || thrown("mine", "Mine") || thrown("trap", "Trap");
    let is_totem = sup_adds_totem || thrown("totem", "Totem");
    if linked_supports.iter().any(|sup| sup.id == "SupportCruelty") {
        let configured = config_number(build, "overrideCruelty").unwrap_or(40.0).min(40.0);
        ctx.set_stat_value(parser.stats.mult_cruelty, if is_totem || is_thrown { 0.0 } else { configured });
    }
    let timed_hits = build.game == Game::Poe2
        && ["hitTimeOverride", "maxHitRatePerEnemy"].iter().any(|key| {
            stat_vals.keys().any(|stat| {
                active_ss_map
                    .and_then(|m| m.get(stat).map(Vec::as_slice))
                    .or_else(|| skills.stat_mappings(main_eff, stat))
                    .unwrap_or(&[])
                    .iter()
                    .any(|m| matches!(m, SkillModMapping::SkillData { key: k, .. } if k == key))
            })
        });
    let is_instant = main_eff.cast_time == 0.0;
    let self_cast_cooldown = has_cooldown && !is_thrown && !is_totem && !is_instant;
    let warcry_max = config_choice(build, "warcryMode") == Some("MAX");
    let averaged_by_support = build.game == Game::Poe1
        && !self_cast_cooldown
        && !bypasses_cooldown
        && linked_supports.iter().flat_map(|sup| &sup.base_mods).any(|m| matches!(m, SkillModMapping::SkillData { key, .. } if key == "showAverage"));
    let averaged = show_average_from_data.unwrap_or(show_average_mapped)
        && !self_cast_cooldown
        && !bypasses_cooldown
        && !timed_hits
        && (!is_thrown || has_cooldown);
    let show_average = averaged
        && !(is_triggered && (trigger_rate.is_some() || meta_trigger.is_some()))
        && !main_eff.has_skill_type("CrossbowSkill")
        && main_eff.rule_id() != "CometPlayer"
        || warcry_max
            && !is_triggered
            && (!main_eff.has_skill_type("CrossbowSkill") || main_eff.has_skill_type("Grenade"))
            && !["NeverExertable", "Triggered", "OtherThingUsesSkill", "Retaliation"].iter().any(|ty| main_eff.has_skill_type(ty));
    let default_stages = if main_eff.rule_id() == "PenanceBrandAltX" {
        20.0
    } else if !show_average {
        stat_vals
            .get("cyclone_max_number_of_stages")
            .or_else(|| stat_vals.get("frost_fury_max_stages"))
            .or_else(|| stat_vals.get("skill_maximum_stages"))
            .or_else(|| stat_vals.get("static_strike_maximum_gathering_lightning_stacks"))
            .copied()
            .unwrap_or(1.0)
    } else {
        1.0
    };
    let max_stages = if build.game == Game::Poe1 {
        stage_limit(skills, main_eff, &stat_vals, part_no)
    } else {
        0.0
    };
    let configured_stages = main_gem
        .skill_stage_count
        .map(|v| v as f64)
        .or(combat.skill_stage_count)
        .or(config_number(build, "volcanoStages").filter(|n| main_eff.rule_id() == "VolcanoPlayer" && *n > 0.0).map(|n| n.min(4.0)));
    note_consumed_infusion(build, parser, main_eff, chosen_ss, ctx);
    let spends_heat = |stat: &str| stat == "consume_X_heat_on_skill_use";
    if main_eff.stats.iter().any(|stat| spends_heat(stat)) || main_eff.constant_stats.iter().any(|(stat, _)| spends_heat(stat)) {
        if let Some(can_spend) = parser.cond_id("CanConsumeHeat") {
            ctx.set_condition(can_spend, true);
        }
    }
    let sustains_all_stages = matches!(main_eff.rule_id(), "ScorchingRay" | "ScorchingRayAltX") && part_no == 2;
    let stages = if sustains_all_stages {
        8.0
    } else if max_stages > 0.0 {
        configured_stages.unwrap_or(max_stages).min(max_stages)
    } else {
        configured_stages.unwrap_or(default_stages)
    }
    .max(1.0);
    ctx.set_stat_value(parser.stats.mult_skill_stages, stages);
    if let Some(at_limit) = parser.cond_id("AtMaximumStages") {
        ctx.set_condition(at_limit, stages >= max_stages.max(1.0));
    }
    ctx.set_stat_value(
        parser.stats.mult_skill_stages_after_first,
        (stages - 1.0).max(0.0),
    );
    for (share, option) in [
        ("CurrentLifeShare", "multiplierCurrentLifePercentage"),
        ("CurrentManaShare", "multiplierCurrentManaPercentage"),
    ] {
        if let Some(stat) = parser.named_multiplier(share) {
            ctx.set_stat_value(stat, config_number(build, option).unwrap_or(100.0).clamp(0.0, 100.0) / 100.0);
        }
    }
    if let Some(i) = combat.intensity_stacks {
        let raised = mod_db.overlay(&[]).sum(ModType::Base, parser.stats.intensity_limit, ctx, &mut NoopBreakdown);
        ctx.set_stat_value(parser.stats.mult_intensity, i.min(3.0 + raised));
        ctx.set_stat_value(parser.stats.mult_gained_intensity, i);
    }
    if let Some(oi) = combat.overloaded_intensity {
        ctx.set_stat_value(parser.stats.mult_overloaded_intensity, oi);
    }
    if link.summoner.is_none() {
        combat.inspiration_charges.get_or_insert(5.0);
    }
    if let Some(insp) = combat.inspiration_charges {
        ctx.set_stat_value(parser.stats.mult_inspiration, insp);
    }
    if let Some(bl) = combat.blade_stacks {
        ctx.set_stat_value(parser.stats.mult_blade, bl);
    }

    let part_idx = main_gem.skill_part.unwrap_or(1).max(1) as usize;
    let part_area = main_eff
        .parts_area
        .get(part_idx - 1)
        .copied()
        .flatten()
        .or(main_eff.first_part_area);
    let mut part_dps_mult = main_eff
        .parts_dps_mult
        .get(part_idx - 1)
        .copied()
        .unwrap_or(if main_eff.parts_dps_mult.is_empty() { main_eff.first_part_dps_mult } else { 1.0 });
    if let Some(ss) = main_eff.extra_stat_set(chosen_ss) {
        part_dps_mult = ss.dps_mult.unwrap_or(1.0);
    }
    if main_eff.rule_id() == "StormRain" && part_idx == 2 {
        part_dps_mult *= config_number(build, "stormRainBeamOverlap").unwrap_or(1.0);
    }
    if main_eff.rule_id() == "TornadoAltY"
        || (matches!(main_eff.rule_id(), "BladeBlast" | "BladeBlastAltX") && stages > 1.0)
    {
        part_dps_mult *= stages;
    } else if main_eff.rule_id() == "DarkEffigyProjectilePlayer" {
        part_dps_mult *= 1.0 + chaos_debuffs(build, skills, ctx.condition(parser.conds.enemy_poisoned));
    }
    if stat_vals.contains_key("display_skill_poisons_without_hit") {
        mod_db.add(
            Modifier::new(parser.stats.poison_chance, ModType::Base, 100.0).with_source(405_000),
        );
    }
    let base_bleed_duration = if build.game == Game::Poe1 && stat_vals.contains_key("bleed_duration_is_skill_duration") {
        stat_vals.get("base_skill_effect_duration").map_or(5.0, |ms| ms / 1000.0)
    } else {
        5.0
    };
    let base_poison_duration = if stat_vals.contains_key("poison_duration_is_skill_duration")
        || main_eff.rule_id() == "PoisonBurstArrowPlayer"
    {
        (stat_vals
            .get("base_skill_effect_duration")
            .copied()
            .unwrap_or(4000.0)
            / 1000.0)
            .max(2.0)
    } else if build.game == Game::Poe2 {
        4.0
    } else {
        2.0
    };
    let base_flags = chosen_ss
        .checked_sub(2)
        .and_then(|i| main_eff.extra_stat_sets.get(i as usize))
        .map_or(&main_eff.base_flags, |ss| &ss.base_flags);
    let set_has = |flag: &str| base_flags.iter().any(|f| f == flag);
    let has_stat = |stat: &str| stat_vals.get(stat).is_some_and(|&v| v != 0.0);
    let gas_cloud = has_stat("display_fake_attack_hit_gas_poison") || has_stat("corpse_explosion_monster_life_permillage_chaos");
    let fake_hit_ailment = if build.game == Game::Poe1 {
        None
    } else if gas_cloud || has_stat("display_fake_attack_hit_poison") || has_stat("display_fake_attack_hit_stacking_poison") {
        Some(FakeHitAilment::Poison)
    } else if has_stat("display_fake_attack_hit_bleed") {
        Some(FakeHitAilment::Bleed)
    } else if has_stat("display_fake_attack_hit_chill") {
        Some(FakeHitAilment::Chill)
    } else if has_stat("display_fake_attack_hit_ignite") || set_has("fakeHit") {
        Some(FakeHitAilment::Ignite)
    } else {
        None
    };
    let poison_pile = if gas_cloud {
        PoisonPile::GasCloud
    } else if has_stat("display_fake_attack_hit_stacking_poison") || has_stat("poisons_you_inflict_can_stack_infintely") {
        PoisonPile::Necrotic
    } else {
        PoisonPile::Limited
    };
    let deals_no_damage =
        stat_vals.contains_key("base_deal_no_damage") || snipe.as_ref().is_some_and(|snipe| snipe.only_triggers);
    let no_hit_damage = fake_hit_ailment.is_some()
        || deals_no_damage
        || stat_vals.contains_key("display_statset_no_hit_damage")
        || main_eff.rule_id() == "PoisonBurstArrowPlayer" && chosen_ss == 2
        || set_has("noHit")
        || !set_has("hit")
            && !["Attack", "Hit", "Damage", "Projectile"].iter().any(|ty| main_eff.has_skill_type(ty));
    let hits = !set_has("noHit") && (set_has("hit") || ["Attack", "Hit", "Damage", "Projectile"].iter().any(|ty| main_eff.has_skill_type(ty)));
    let crit_recently = parser.cond_id("CritInPast8Sec").filter(|_| build.game == Game::Poe1 && !no_hit_damage);

    let is_shield_attack = main_eff.has_base_flag("shieldAttack");
    if is_shield_attack {
        ctx.set_condition(parser.conds.off_hand_attack, true);
    }

    let ignores_weapon = build.game == Game::Poe2 && set_has("nonWeaponAttack");
    let is_attack = main_eff.is_attack() && !ignores_weapon;
    let part_is_spell = main_eff
        .parts_spell
        .get(part_idx - 1)
        .copied()
        .flatten()
        .unwrap_or(build.game == Game::Poe2 || set_has("spell"));
    let is_spell = main_eff.is_spell() && !main_eff.is_attack() && part_is_spell;
    let (mut flags, mut kw) = if hits { (ModFlags::HIT, KeywordFlags::HIT) } else { Default::default() };
    if ignores_weapon {
        flags |= ModFlags::ATTACK;
        kw |= KeywordFlags::ATTACK;
    }
    if is_attack {
        flags |= ModFlags::ATTACK;
        kw |= KeywordFlags::ATTACK;
        if !is_shield_attack {
            flags |= weapon.map_or(ModFlags::UNARMED, |w| w.mod_flags);
        }
    } else if set_has("thorns") {
        flags |= ModFlags::THORNS;
    } else if !ignores_weapon {
        flags |= ModFlags::CAST;
        if is_spell {
            flags |= ModFlags::SPELL;
        }
        let part_is_cast = main_eff.parts_spell.get(part_idx - 1).copied().flatten() == Some(false);
        if main_eff.is_spell() && !set_has("cast") && !part_is_cast {
            kw |= KeywordFlags::SPELL;
        }
    }
    let has_flag = |f: &str| {
        base_flags.iter().any(|b| b == f)
            || linked_supports.iter().any(|se| se.add_flags.iter().any(|b| b == f))
    };
    let ranged_weapon = weapon.is_some_and(|w| w.mod_flags.intersects(ModFlags::WEAPON_RANGED));
    let part_flag = |parts: &[Option<bool>], base: &str| {
        parts.get(part_idx - 1).copied().flatten().unwrap_or_else(|| has_flag(base))
    };
    let is_melee = part_flag(&main_eff.parts_melee, "melee");
    let is_projectile = part_flag(&main_eff.parts_projectile, "projectile");
    let strikes = is_melee && !(is_attack && ranged_weapon && is_projectile);
    if strikes {
        flags |= ModFlags::MELEE | ModFlags::MELEE_HIT;
    } else if is_projectile {
        flags |= ModFlags::PROJECTILE;
    }
    if has_flag("area") && part_area != Some(false) {
        flags |= ModFlags::AREA;
    }
    if build.game == Game::Poe1 {
        let option = if strikes { ("meleeDistance", 15.0) } else { ("projectileDistance", 40.0) };
        ctx.set_stat_value(
            parser.stats.enemy_distance,
            config_number(build, option.0).unwrap_or(option.1),
        );
    }
    if main_eff.has_skill_type("Fire") {
        kw |= KeywordFlags::FIRE;
    }
    if main_eff.has_skill_type("Cold") {
        kw |= KeywordFlags::COLD;
    }
    if main_eff.has_skill_type("Lightning") {
        kw |= KeywordFlags::LIGHTNING;
    }
    if main_eff.has_skill_type("Chaos") {
        kw |= KeywordFlags::CHAOS;
    }
    if main_eff.has_skill_type("Physical") {
        kw |= KeywordFlags::PHYSICAL;
    }
    for (ty, keyword) in [
        ("Aura", KeywordFlags::AURA),
        ("AppliesCurse", KeywordFlags::CURSE),
        ("Warcry", KeywordFlags::WARCRY),
        ("Movement", KeywordFlags::MOVEMENT),
        ("Vaal", KeywordFlags::VAAL),
    ] {
        let added = |sup: &&GrantedEffectDef| sup.add_skill_types.iter().any(|added| added == ty);
        if main_eff.has_skill_type(ty) || linked_supports.iter().any(added) {
            kw |= keyword;
        }
    }
    if is_attack && flags.contains(ModFlags::BOW) {
        kw |= KeywordFlags::BOW;
    }
    if stat_vals.contains_key("skill_can_fire_arrows") {
        kw |= KeywordFlags::ARROW;
    }
    if main_eff.has_skill_type("Totem") || main_eff.has_base_flag("totem") || sup_adds_totem {
        kw |= KeywordFlags::TOTEM;
        flags |= ModFlags::TOTEM;
    }
    if main_eff.has_skill_type("Trap") || main_eff.has_base_flag("trap") || sup_adds_trap {
        kw |= KeywordFlags::TRAP;
        flags |= ModFlags::TRAP;
    }
    if main_eff.has_skill_type("ThrowsTrap") || main_eff.has_skill_type("TriggeredByTrap") {
        kw |= KeywordFlags::TRAP;
    }
    if main_eff.has_skill_type("Mine") || main_eff.has_base_flag("mine") || sup_adds_mine {
        kw |= KeywordFlags::MINE;
        flags |= ModFlags::MINE;
    }
    if kw.contains(KeywordFlags::TOTEM) {
        kw &= !(KeywordFlags::TRAP | KeywordFlags::MINE);
    } else if kw.contains(KeywordFlags::TRAP) {
        kw &= !KeywordFlags::MINE;
    }

    set_skill_identity(ctx, parser, skills, main_eff);
    crate::skill_scope::set_detonator(ctx, parser, main_eff, mod_db);
    if let Some(id) = parser.cond_id("GemCorrupted").filter(|_| main_gem.corrupted && grp.source.is_none() && !main_eff.from_item) {
        ctx.set_condition(id, true);
    }
    let granted_types: Vec<&String> = support_gems
        .iter()
        .map(|(_, se)| *se)
        .chain(implicit_supports.iter().map(|(_, se)| *se))
        .flat_map(|se| &se.add_skill_types)
        .collect();
    for &ty in &granted_types {
        if let Some(&id) = parser.skill_type_conds.get(ty) {
            ctx.set_condition(id, true);
        }
    }
    let gains_glory = main_eff.has_skill_type("CanGainGlory") || granted_types.into_iter().any(|ty| ty == "CanGainGlory");
    if let Some(stat) = parser.named_multiplier("CurseApplied").filter(|_| matches!(main_eff.rule_id(), "Bane" | "BaneAltX")) {
        let hexes = grp
            .gems
            .iter()
            .filter(|gem| gem.enabled)
            .filter_map(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
            .filter(|eff| !eff.support && eff.has_skill_type("AppliesCurse") && eff.has_skill_type("Hex"))
            .filter(|eff| !eff.has_skill_type("AuraAffectsEnemies") && !eff.has_skill_type("InbuiltTrigger"))
            .count() as f64;
        ctx.set_stat_value(stat, hexes.min(ctx.stat_value(parser.stats.curse_limit)));
    }
    for m in main_eff.base_mods_of(chosen_ss) {
        let SkillModMapping::Mod { name, value: Some(v), tags, .. } = m else {
            continue;
        };
        let stat = name
            .strip_prefix("Multiplier:")
            .and_then(|var| crate::cache_bridge::resolve_multiplier_stat(parser, var));
        if let Some(stat) = stat.filter(|_| in_part(tags, part_no) && scope_allows(parser, ctx, tags)) {
            ctx.set_stat_value(stat, ctx.stat_value(stat) + v);
        }
    }
    let is_channeled = main_eff.has_skill_type("Channel");
    let used_through = flags.intersects(ModFlags::TOTEM | ModFlags::MINE | ModFlags::TRAP);
    let never_used = match build.game {
        Game::Poe1 => main_eff.has_skill_type("Triggerable")
            && linked_supports.iter().any(|support| support.stats.iter().any(|stat| stat == "spell_uncastable_if_triggerable")),
        Game::Poe2 => is_triggered && (is_meta_triggered || link_trigger_found || marked_as_triggered),
    };
    let unusable = hands.is_some_and(|hands| !hands.can_use(build.game, main_eff, linked_supports.iter().copied()));
    for name in recent_use_conditions(build.game, main_eff, flags, [is_attack, is_spell], never_used, gains_glory, [hits, fake_hit_ailment.is_some()]) {
        if name == "UsedMinionSkillRecently" && is_triggered || unusable && NEEDS_A_USABLE_SKILL.contains(&name) {
            continue;
        }
        if let Some(id) = parser.cond_id(name) {
            ctx.set_condition(id, true);
        }
    }
    let set_to_channel = config_checked(build, "conditionChannelling") || config_number(build, "multiplierChannelling").is_some_and(|n| n > 0.0);
    ctx.set_condition(parser.conds.is_channeled, (is_channeled && !is_triggered && !used_through) || set_to_channel);
    let cooldown = if bypasses_cooldown {
        0.0
    } else {
        lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0)
    };
    if is_triggered || main_eff.has_skill_type("Triggered") {
        kw |= KeywordFlags::TRIGGERED;
    }
    let is_minion = main_eff.is_minion() && !main_eff.hits_for_player();
    if is_minion {
        kw |= KeywordFlags::MINION;
        flags |= ModFlags::MINION;
    }
    let repeat_strikes = stat_vals.get("flicker_strike_repeat_attack_speed_+%_final").map(|&more_speed| RepeatStrikes {
        more_speed,
        base: stat_vals.get("passions_rebuke_base_flicker_count").copied().unwrap_or(1.0)
            + stat_vals.get("passions_rebuke_extra_flickers_per_sacrificial_flame_stack").copied().unwrap_or(0.0)
                * config_number(build, "multiplierSacrificialFlame").unwrap_or(0.0),
        per_power_charge: stat_vals.get("flicker_strike_additional_flickers_from_power_charges").copied().unwrap_or(0.0),
    });
    let eviscerate_strikes_per_charge = if main_eff.rule_id() == "EvisceratePlayer" {
        stat_vals
            .get("eviscerate_number_of_flickers_per_frenzy_charges_consumed")
            .copied()
            .unwrap_or(3.0)
    } else {
        0.0
    };

    let charge_time = stat_vals
        .get("active_skill_base_attack_time_override")
        .zip(stat_vals.get("shield_charge_base_movement_speed"))
        .map(|(footstep_ms, charge_speed)| {
            let metres = config_number(build, "stampedeDistance").unwrap_or(5.0).max(1.0);
            (metres * 10.0 / charge_speed).max(footstep_ms / 1000.0)
        });
    let min_channel_time = if main_eff.has_base_flag("channelRelease") {
        stat_vals
            .get("base_minimum_channel_time_ms")
            .copied()
            .unwrap_or(0.0)
            / 1000.0
    } else {
        0.0
    };
    let fires_at_once = stat_vals.keys().filter_map(|name| skills.stat_mappings(main_eff, name)).flatten().any(|m| {
        matches!(m, SkillModMapping::Flag { name, .. } if FIRES_AT_ONCE.contains(&name.as_str()))
    });
    let is_barrageable = main_eff.has_skill_type("Barrageable") && !fires_at_once;
    let can_rapid_fire = main_eff.has_skill_type("CanRapidFire");
    let is_unleashable = main_eff.is_spell()
        && main_eff.has_skill_type("Unleashable")
        && !main_eff.has_skill_type("Triggered")
        && lvl_row.as_ref().and_then(|l| l.cooldown).is_none();
    let is_brand = main_eff.has_base_flag("brand")
        || main_eff.has_skill_type("Brand")
        || linked_supports.iter().any(|sup| sup.add_flags.iter().any(|flag| flag == "brand"));
    let carries_brand = || {
        let weapon_set = build.active_weapon_set();
        let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        groups
            .iter()
            .filter(|group| group.enabled && !group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, weapon_set)))
            .flat_map(|group| &group.gems)
            .filter(|gem| gem.enabled)
            .any(|gem| buff_effects(build.game, skills, gem).any(|eff| !eff.support && eff.has_skill_type("Brand")))
    };
    if is_brand {
        kw |= KeywordFlags::BRAND;
    }
    if is_brand || build.game == Game::Poe1 && carries_brand() {
        if let Some(&extra) = stat_vals.get("active_skill_brands_allowed_on_enemy_+") {
            mod_db.add(Modifier::new(parser.stats.brands_attached_max, ModType::Base, extra).with_source(400_000));
        }
        let limit = 1.0 + mod_db.overlay(&[]).sum(ModType::Base, parser.stats.brands_attached_max, ctx, &mut NoopBreakdown);
        let attached = if combat.attached_brands > 0.0 { limit.min(combat.attached_brands) } else { limit };
        for name in ["BrandsAttached", "BrandsAttachedToEnemy"] {
            if let Some(stat) = parser.named_multiplier(name) {
                ctx.set_stat_value(stat, attached);
            }
        }
    }
    let own_brand = main_eff.has_base_flag("brand") || main_eff.has_skill_type("Brand");
    let brand_base_freq = if is_brand && (own_brand || build.game == Game::Poe2) {
        stat_vals
            .get("base_sigil_repeat_frequency_ms")
            .or_else(|| stat_vals.get("base_brand_activation_frequency"))
            .or_else(|| stat_vals.get("skill_repeat_frequency_ms"))
            .copied()
            .map(|v| if v > 10.0 { v / 1000.0 } else { v })
            .unwrap_or(0.50)
            * if main_eff.rule_id() == "PenanceBrand" { 20.0 } else { 1.0 }
    } else {
        0.0
    };
    let typed_any = |types: &[&str]| {
        types.iter().any(|ty| {
            main_eff.has_skill_type(ty)
                || linked_supports.iter().any(|sup| sup.add_skill_types.iter().any(|added| added == ty))
        })
    };
    let mut sk = SkillInput {
        trauma_duration: stat_vals.get("boneshatter_trauma_base_duration_ms").map_or(0.0, |ms| ms / 1000.0),
        trauma_limit: stat_vals.get("lose_all_trauma_at_X_trauma").copied().unwrap_or(f64::INFINITY),
        trauma_stacks: combat.trauma_stacks.filter(|&stacks| stacks > 0.0),
        skill_id: main_eff.rule_id().to_string(),
        gem_level: eff_level,
        gem_quality: eff_quality.percent,
        gem_level_parts: level_parts,
        gem_quality_parts: quality_parts,
        is_attack,
        is_spell,
        flags,
        keyword_flags: kw,
        base_phys_min: 0.0,
        base_phys_max: 0.0,
        base_fire_min: 0.0,
        base_fire_max: 0.0,
        base_cold_min: 0.0,
        base_cold_max: 0.0,
        base_lightning_min: 0.0,
        base_lightning_max: 0.0,
        base_chaos_min: 0.0,
        base_chaos_max: 0.0,
        base_phys_dot: 0.0,
        phys_dot_life_share: if main_eff.rule_id() == "BloodbarrierPlayer" { corrupted_blood_life_share(build, grp) } else { 0.0 },
        base_fire_dot: 0.0,
        base_cold_dot: 0.0,
        base_lightning_dot: 0.0,
        base_chaos_dot: 0.0,
        spell_damage_applies_to_dot: stat_vals.contains_key("spell_damage_modifiers_apply_to_skill_dot")
            || main_eff.has_skill_type("DegenOnlySpellDamage"),
        dot_is_area: false,
        dot_is_projectile: false,
        dot_rule: DotRule::Single,
        base_duration: 0.0,
        fuse_limit: None,
        dps_per_chain: main_eff.rule_id() == "PoisonousConcoctionAltX",
        dot_scales_with_aura: main_eff.has_skill_type("Aura")
            && !main_eff.has_skill_type("RemoteMined")
            && !main_eff.has_skill_type("Banner"),
        damage_effectiveness: lvl_row.as_ref().and_then(|l| l.damage_effectiveness).unwrap_or(1.0),
        weapon_multiplier: 1.0,
        base_crit_chance: lvl_row.as_ref().and_then(|l| l.crit_chance).unwrap_or(0.0),
        base_speed: if flags.contains(ModFlags::MINE) {
            1.0 / 0.30
        } else if flags.contains(ModFlags::TRAP) {
            1.0 / 0.60
        } else {
            1.0 / main_eff.cast_time.max(0.05)
        },
        dps_multiplier: part_dps_mult,
        hits_with_both_weapons: stat_vals.contains_key("display_skill_hits_with_both_weapons_when_dual_wielding")
            || stat_vals.contains_key("skill_double_hits_when_dual_wielding"),
        off_hand: None,
        weapon_accuracy_flat: weapon.map_or(0.0, |w| w.accuracy_flat),
        is_channeled,
        is_beam_chain: main_eff.has_skill_type("Chains") && !flags.contains(ModFlags::PROJECTILE),
        pacts: [PactKind::Beidat, PactKind::Ghorr, PactKind::Ktash, PactKind::Lycia]
            .into_iter()
            .filter(|p| p.empowers(main_eff) && (*p != PactKind::Lycia || !is_totem && !is_thrown && !is_triggered))
            .collect(),
        show_average,
        single_poison: averaged || show_average || averaged_by_support,
        warcry_max,
        cooldown,
        own_cooldown: lvl_row.as_ref().and_then(|row| row.cooldown),
        is_ballista: main_eff.has_base_flag("ballista") || linked_supports.iter().any(|sup| sup.add_flags.iter().any(|flag| flag == "ballista")),
        lists_cooldown: lvl_row.as_ref().is_some_and(|row| row.cooldown.is_some()),
        stored_uses: lvl_row.as_ref().and_then(|l| l.stored_uses).unwrap_or(1.0),
        trigger_rate,
        meta_trigger,
        lacks_channelling: build.game == Game::Poe1
            && !link_trigger_found
            && linked_supports.iter().any(|sup| sup.id.ends_with("CastWhileChannellingTriggered")),
        link_trigger,
        event_trigger,
        triggers_overlap: main_eff.rule_id() == "ElementalStormPlayer",
        is_triggered: is_triggered || main_eff.has_skill_type("Triggered"),
        used_by_something_else: ["Triggered", "UsedByProxy", "OtherThingUsesSkill"].iter().any(|ty| main_eff.has_skill_type(ty)),
        is_minion,
        eviscerate_strikes_per_charge,
        repeat_strikes,
        has_cost: lvl_row.as_ref().is_some_and(|l| l.has_cost) && !(build.game == Game::Poe1 && takes_no_supports(build, grp)),
        base_mana_cost: lvl_row.as_ref().and_then(|l| l.mana_cost).unwrap_or(0.0),
        base_life_cost: lvl_row.as_ref().and_then(|l| l.life_cost).unwrap_or(0.0),
        costs: lvl_row.as_ref().map(|l| l.costs).filter(|_| !(build.game == Game::Poe1 && takes_no_supports(build, grp))).unwrap_or_default(),
        costs_mana_per_second: lvl_row.as_ref().is_some_and(|l| l.mana_cost_per_minute.is_some()),
        cost_multiplier: 1.0,
        rf_life_mult: 0.0,
        rf_es_mult: 0.0,
        rf_mana_mult: 0.0,
        life_as_base_chaos: 0.0,
        mana_as_base_lightning: stat_vals
            .get("skill_has_added_lightning_damage_equal_to_%_of_maximum_mana")
            .map_or(0.0, |pct| pct / 100.0),
        charge_damage: Vec::new(),
        sacrificed_life_as_chaos: 0.0,
        es_as_base_chaos: 0.0,
        crossbow_reload_time: if stat_vals.contains_key("crossbow_skill_has_no_ammo") { 0.0 } else { crossbow_reload_time },
        crossbow_bolt_count,
        fixed_attack_speed: stat_vals.contains_key("attack_speed_cannot_be_modified"),
        fixed_cast_time: build.game == Game::Poe1 && stat_vals.contains_key("spell_cast_time_cannot_be_modified"),
        min_channel_time,
        has_own_channel_time: matches!(
            main_eff.id.as_str(),
            "BonestormPlayer"
                | "DetonatingArrowPlayer"
                | "FlameblastPlayer"
                | "GatheringStormPlayer"
                | "IncineratePlayer"
                | "PlasmaBlastPlayer"
                | "ShieldChargePlayer"
                | "SnipePlayer"
                | "SuperchargedSlamPlayer"
        ),
        is_barrageable,
        keeps_charges: typed_any(&["CannotConsumeCharges"])
            || linked_supports.iter().any(|sup| sup.stats.iter().any(|stat| stat == "cannot_consume_power_frenzy_endurance_charges")),
        is_unleashable,
        can_rapid_fire,
        is_brand,
        energy_blade_shares: [0.0; 3],
        blade_added: [[0.0; 2]; 5],
        weapon_added: Default::default(),
        corpse_damage: [0.0; 5],
        own_interval: 0.0,
        brand_base_freq,
        never_repeats: typed_any(&["Instant", "Channel", "Triggered", "Retaliation", "NonRepeatable"]),
        is_shield_skill: main_eff.has_skill_type("ShieldSkill")
            || main_eff.has_base_flag("shieldAttack"),
        is_grenade: main_eff.has_skill_type("Grenade"),
        uses_mortar_limit: typed_any(&["SupportedByMortarTotem"]),
        aggravates_bleeding: config_checked(build, "conditionBleedAggravated")
            || stat_vals.get(AGGRAVATES_BLEEDING).is_some_and(|&chance| chance >= 100.0),
        triggered_by_trap: main_eff.has_skill_type("TriggeredByTrap"),
        base_poison_duration,
        base_bleed_duration,
        no_hit_damage,
        hits,
        hits_for_nothing: deals_no_damage && hits && fake_hit_ailment.is_none(),
        deals_no_damage,
        unscalable_phys: 0.0,
        crit_recently,
        no_use_time: main_eff.cast_time == 0.0
            && trigger_rate.is_none()
            && (!waits_for_trigger || main_eff.stats.iter().any(|stat| stat == "triggered_by_pact_of_ghorr")),
        unusable,
        ignite_from_mana: stat_vals.get("support_burning_runes_base_fire_damage_equal_to_%_maximum_mana").copied().unwrap_or(0.0),
        fake_hit_ailment,
        poison_pile,
        poison_is_skill_effect: build.game == Game::Poe2 && has_stat("poison_duration_is_skill_duration"),
        hit_interval: 0.0,
        min_hit_interval: 0.0,
        used_by_clone: typed_any(&["UsedByClone"]) && !typed_any(&["Triggered"]),
        never_exertable: ["NeverExertable", "Retaliation", "OtherThingUsesSkill"].iter().any(|ty| {
            main_eff.has_skill_type(ty) || linked_supports.iter().any(|sup| sup.add_skill_types.iter().any(|added| added == ty))
        }),
        is_slam: main_eff.has_skill_type("Slam") && !main_eff.has_skill_type("Vaal"),
        no_aftershocks: main_eff
            .base_mods_of(chosen_ss)
            .any(|m| matches!(m, SkillModMapping::SkillData { key, .. } if key == "cannotCauseAftershock")),
        is_strike: main_eff.has_skill_type("Strike"),
        charge_time,
        ancestors_copy: main_eff.has_skill_type("Strike")
            && main_eff.rule_id() != "StormhuntPlayer"
            && !typed_any(&["HasUsageCondition", "CannotSpiritStrike", "UsedByProxy", "Triggered"]),
        ancestral_call_boosts: !main_eff.has_skill_type("Strike")
            && main_eff.has_skill_type("SpecialAncestralBoost")
            && !typed_any(&["CannotSpiritStrike", "UsedByProxy", "Triggered"]),
        ..SkillInput::default()
    };

    if ignores_weapon {
        sk.damage_effectiveness = lvl_row.as_ref().and_then(|l| l.base_multiplier).unwrap_or(1.0);
    }
    if is_attack {
        let base_mult = lvl_row
            .as_ref()
            .and_then(|l| l.base_multiplier)
            .or_else(|| {
                let explosion = stat_vals.get("explosive_arrow_explosion_base_damage_+permyriad").filter(|_| part_no <= 2);
                explosion.map(|permyriad| permyriad / -10_000.0)
            })
            .unwrap_or(1.0);
        sk.weapon_multiplier = base_mult;
        let attack_effectiveness = match build.game {
            Game::Poe1 => lvl_row.as_ref().and_then(|l| l.damage_effectiveness).unwrap_or(1.0),
            Game::Poe2 => base_mult,
        };
        let from_level = lvl_row.as_ref().and_then(|l| l.attack_speed_multiplier).unwrap_or(0.0);
        let from_stats = match build.game {
            Game::Poe1 => 0.0,
            Game::Poe2 => stat_vals.get("active_skill_attack_speed_+%_final").copied().unwrap_or(0.0),
        };
        let as_mult = 1.0 + (from_level + from_stats) / 100.0;
        if is_shield_attack {
            let off_min = stat_vals
                .get("off_hand_weapon_minimum_physical_damage")
                .or_else(|| stat_vals.get("off_hand_local_minimum_added_physical_damage"))
                .copied()
                .unwrap_or(0.0);
            let off_max = stat_vals
                .get("off_hand_weapon_maximum_physical_damage")
                .or_else(|| stat_vals.get("off_hand_local_maximum_added_physical_damage"))
                .copied()
                .unwrap_or(0.0);
            sk.base_phys_min = off_min * base_mult;
            sk.base_phys_max = off_max * base_mult;
            let own_base = |stat: &str| stat_vals.get(stat).copied().unwrap_or(0.0) * base_mult;
            sk.base_fire_min = own_base("off_hand_local_minimum_added_fire_damage") + own_base("off_hand_weapon_minimum_fire_damage");
            sk.base_fire_max = own_base("off_hand_local_maximum_added_fire_damage") + own_base("off_hand_weapon_maximum_fire_damage");
            sk.base_cold_min = own_base("off_hand_local_minimum_added_cold_damage");
            sk.base_cold_max = own_base("off_hand_local_maximum_added_cold_damage");
            sk.damage_effectiveness = attack_effectiveness;
            sk.base_crit_chance = lvl_row.as_ref().and_then(|l| l.crit_chance).unwrap_or(5.0);
            sk.base_speed = lvl_row
                .as_ref()
                .and_then(|l| l.attack_time)
                .filter(|&t| t > 0.0)
                .map(|t| 1000.0 / t)
                .unwrap_or(1.0)
                * as_mult;
        } else {
            let mut w = weapon.unwrap_or(match build.game {
                Game::Poe1 => LocalWeaponStats {
                    phys_min: 2.0,
                    phys_max: match build.active_spec_ref().map_or(0, |spec| spec.class_id) {
                        1 => 8.0,
                        2 | 3 | 6 => 5.0,
                        _ => 6.0,
                    },
                    attack_rate: 1.2,
                    ..Default::default()
                },
                Game::Poe2 => LocalWeaponStats {
                    phys_min: 2.0,
                    phys_max: match build.active_spec_ref().map_or(0, |spec| spec.class_id) {
                        6 => 8.0,
                        0 | 3 | 9 | 11 => 6.0,
                        _ => 5.0,
                    },
                    crit_chance: 5.0,
                    attack_rate: 1.65,
                    ..Default::default()
                },
            });
            let replaced_attack_ms = stat_vals
                .get("main_hand_base_weapon_attack_duration_ms")
                .filter(|&&ms| ms > 0.0 && stat_vals.contains_key("replace_main_hand_unarmed_attack_stats_with_nothing_type"));
            if let Some(ms) = replaced_attack_ms.filter(|_| weapon.is_none()) {
                w = LocalWeaponStats { crit_chance: w.crit_chance, attack_rate: 1000.0 / ms, ..Default::default() };
            }
            let s = parser.stats;
            let facebreaker = weapon.is_none()
                && main_eff.weapon_types.iter().any(|t| t == "One Hand Mace")
                && mod_db.overlay(&[]).flag(s.use_facebreaker_damage, ctx);
            if facebreaker {
                let store = mod_db.overlay(&[]);
                let base = |stat| store.sum(ModType::Base, stat, ctx, &mut NoopBreakdown);
                w.phys_min = base(s.facebreaker_phys_min);
                w.phys_max = base(s.facebreaker_phys_max);
                w.fire_min = base(s.facebreaker_fire_min);
                w.fire_max = base(s.facebreaker_fire_max);
            }
            let hollow_palm = parser.cond_id("HollowPalm").is_some_and(|c| ctx.condition(c));
            let mut palm_damage = [0.0; 2];
            if hollow_palm && main_eff.weapon_types.iter().any(|t| t == "Quarterstaff") {
                let (min, max) = rules.hollow_palm_damage(eff_level);
                palm_damage = [min, max];
                sk.blade_added[0] = [sk.blade_added[0][0] + min, sk.blade_added[0][1] + max];
                w.phys_min += min;
                w.phys_max += max;
            }
            let add_atk_time = lvl_row.as_ref().and_then(|l| l.additional_attack_time).unwrap_or(0.0);
            let windup = stat_vals.get("additional_weapon_base_attack_time_ms").map_or(0.0, |ms| ms / 1000.0);
            let own_rate = lvl_row.as_ref().and_then(|l| l.attack_time).filter(|&t| t > 0.0).map(|t| 1000.0 / t);
            let attack_speed = |weapon_rate: f64| {
                let rate = own_rate.unwrap_or(weapon_rate);
                if windup > 0.0 && build.game == Game::Poe1 {
                    1.0 / (1.0 / (rate * as_mult).max(0.05) + windup)
                } else if add_atk_time > 0.0 {
                    let rate = if build.game == Game::Poe2 { rate * as_mult } else { rate };
                    1.0 / (1.0 / rate.max(0.05) + add_atk_time / as_mult.max(0.1)).max(0.05)
                } else {
                    (rate * as_mult).max(0.05)
                }
            };
            sk.weapon_added[0] = palm_damage.map(|amount| amount * base_mult);
            sk.base_phys_min = w.phys_min * base_mult;
            sk.base_phys_max = w.phys_max * base_mult;
            sk.base_fire_min = w.fire_min * base_mult;
            sk.base_fire_max = w.fire_max * base_mult;
            sk.base_cold_min = w.cold_min * base_mult;
            sk.base_cold_max = w.cold_max * base_mult;
            sk.base_lightning_min = w.lightning_min * base_mult;
            sk.base_lightning_max = w.lightning_max * base_mult;
            sk.base_chaos_min = w.chaos_min * base_mult;
            sk.base_chaos_max = w.chaos_max * base_mult;
            sk.damage_effectiveness = attack_effectiveness;
            let own_crit = lvl_row.as_ref().and_then(|l| l.crit_chance).filter(|_| build.game == Game::Poe2);
            sk.base_crit_chance = own_crit.unwrap_or(w.crit_chance);
            if build.game == Game::Poe2 || !flags.intersects(ModFlags::TRAP | ModFlags::MINE) {
                sk.base_speed = attack_speed(w.attack_rate);
            }
            let one_handed = !flags.contains(ModFlags::TWO_HAND);
            sk.energy_blade_speed = attack_speed(if one_handed { 1.7 } else { 1.6 });
            let main_hand_only = linked_supports.iter().any(|sup| sup.add_flags.iter().any(|flag| flag == "forceMainHand"));
            let main = LocalWeaponStats { mod_flags: weapon.map_or(ModFlags::UNARMED, |held| held.mod_flags), ..w };
            let off_hand = offhand_weapon.filter(|_| weapon.is_some() || build.game == Game::Poe1);
            sk.off_hand = off_hand.filter(|_| !is_minion && !main_hand_only).and_then(|(off, class)| {
                let usable = main_eff.weapon_types.is_empty() || main_eff.weapon_types.iter().any(|t| t == class);
                usable.then(|| OffHandWeapon {
                    weapon: off,
                    main,
                    damage_mult: base_mult,
                    speed: attack_speed(off.attack_rate),
                    own_crit: own_crit.is_some(),
                    sets_attack_time: stat_vals.contains_key("dual_strike_off_hand_weapon_determines_attack_time"),
                })
            });
        }
    }

    let extra_ss_map = if chosen_ss >= 2 {
        main_eff
            .extra_stat_sets
            .get((chosen_ss - 2) as usize)
            .map(|ss| &ss.local_stat_map)
    } else {
        None
    };
    let mut chaos_dot_if_decay = 0.0f64;
    let mut dot_if_ground_boosted = [0.0f64; 3];
    let mut own_mods: rustc_hash::FxHashMap<String, f64> = rustc_hash::FxHashMap::default();
    let mut skill_data: rustc_hash::FxHashMap<&str, f64> = rustc_hash::FxHashMap::default();
    for m in main_eff.base_mods_of(chosen_ss) {
        match m {
            SkillModMapping::SkillData { key, value: Some(v), tags, .. }
                if part_allows(parser, ctx, main_eff, tags, part_no) =>
            {
                skill_data.insert(key, *v * multiplied(parser, ctx, tags));
            }
            SkillModMapping::Mod {
                name,
                ty,
                value: Some(v),
                flags,
                keyword_flags,
                global_effect: None,
                tags,
                ..
            } if name != "MovementSpeed" && in_part(tags, part_no) => {
                *own_mods.entry(name.clone()).or_default() += *v * multiplied(parser, ctx, tags);
                let mut tags = without_part_tags(tags);
                for tag in &mut tags {
                    if let SkillModTag::PerStat { div, div_var: Some(var), .. } = tag {
                        *div = multiplier_from_stats(skills, main_eff, &stat_vals, var).unwrap_or(*div);
                    }
                }
                push_skill_mod(parser, mod_db, name, ty, *v, *flags, *keyword_flags, &tags, 400_000);
            }
            _ => {}
        }
    }
    for (stat_name, &val) in &stat_vals {
        let Some(mappings) = extra_ss_map
            .and_then(|m| m.get(stat_name).map(Vec::as_slice))
            .or_else(|| skills.stat_mappings(main_eff, stat_name))
        else {
            continue;
        };
        for m in mappings {
            match m {
                SkillModMapping::SkillData { key, value, div, tags } => {
                    let flagged = |tag: &SkillModTag| match tag {
                        SkillModTag::Condition { var, neg: false } => parser
                            .condition_flag(&format!("Condition:{var}"))
                            .is_some_and(|flag| mod_db.slice(flag).iter().any(|m| m.applies(ctx))),
                        _ => false,
                    };
                    let allowed = |tag: &SkillModTag| {
                        part_allows(parser, ctx, main_eff, std::slice::from_ref(tag), part_no) || flagged(tag)
                    };
                    if !tags.iter().all(allowed) {
                        continue;
                    }
                    if let Some(damage) = charge_damage(parser, key, value.unwrap_or(val) / (*div).max(1e-9), tags) {
                        sk.charge_damage.push(damage);
                        continue;
                    }
                    let v = tags.iter().fold(value.unwrap_or(val) / (*div).max(1e-9) * multiplied(parser, ctx, tags), |v, tag| match tag {
                        SkillModTag::TotalLimit(limit) => v.min(*limit),
                        SkillModTag::LimitVar { var, total: true } => v.min(multiplier_from_stats(skills, main_eff, &stat_vals, var).unwrap_or(0.0)),
                        _ => v,
                    });
                    let grows = sk.mana_as_base_lightning <= 0.0
                        && tags.iter().any(|tag| matches!(tag, SkillModTag::PerStat { .. } | SkillModTag::PercentStat { .. }));
                    if grows && (key.ends_with("Min") || key.ends_with("Max")) {
                        push_skill_mod(parser, mod_db, key, "BASE", v / sk.damage_effectiveness.max(1e-9), 0, 0, tags, 400_000);
                        continue;
                    }
                    skill_data.insert(key, v);
                    match key.as_str() {
                        "PhysicalMin" => sk.base_phys_min += v,
                        "PhysicalMax" => sk.base_phys_max += v,
                        "FireMin" => sk.base_fire_min += v,
                        "FireMax" => sk.base_fire_max += v,
                        "ColdMin" => sk.base_cold_min += v,
                        "ColdMax" => sk.base_cold_max += v,
                        "LightningMin" | "LightningMax" if sk.mana_as_base_lightning > 0.0 => {}
                        "LightningMin" => sk.base_lightning_min += v,
                        "LightningMax" => sk.base_lightning_max += v,
                        "ChaosMin" => sk.base_chaos_min += v,
                        "ChaosMax" => sk.base_chaos_max += v,
                        "PhysicalDot" => sk.base_phys_dot += v,
                        "FireDot" => sk.base_fire_dot += v,
                        "ColdDot" => sk.base_cold_dot += v,
                        "LightningDot" => sk.base_lightning_dot += v,
                        "ChaosDot" => sk.base_chaos_dot += v,
                        "ChaosDotIfDecay" => chaos_dot_if_decay += v,
                        "LightningDotIfGroundBoosted" => dot_if_ground_boosted[0] += v,
                        "ColdDotIfGroundBoosted" => dot_if_ground_boosted[1] += v,
                        "FireDotIfGroundBoosted" => dot_if_ground_boosted[2] += v,
                        "CritChance" => sk.base_crit_chance = v,
                        "damageEffectiveness" => sk.damage_effectiveness = v,
                        "RFLifeMultiplier" => sk.rf_life_mult = v,
                        "RFESMultiplier" => sk.rf_es_mult = v,
                        "RFManaMultiplier" => sk.rf_mana_mult = v,
                        "lifeDealtAsChaos" if main_eff.rule_id() != "DarkPact" => sk.life_as_base_chaos = v,
                        "energyShieldDealtAsChaos" => sk.es_as_base_chaos = v,
                        "hitTimeOverride" if build.game == Game::Poe2 => sk.hit_interval = v,
                        "maxHitRatePerEnemy" if build.game == Game::Poe2 => sk.min_hit_interval = v,
                        "cannotCauseAftershock" => sk.is_slam = false,
                        "cannotBeEvaded" => mod_db.add(
                            Modifier::new(parser.stats.cannot_be_evaded, ModType::Flag, 1.0).with_source(400_000),
                        ),
                        "dpsMultiplier" if build.game == Game::Poe2 => sk.dps_multiplier *= v,
                        _ => {}
                    }
                }
                SkillModMapping::Mod {
                    name,
                    ty,
                    value,
                    flags,
                    keyword_flags,
                    global_effect: None,
                    buff_name: _,
                    div,
                    mult,
                    added,
                    tags,
                    ..
                } => {
                    if name == "MovementSpeed" || !in_part(tags, part_no) {
                        continue;
                    }
                    let v = mapped_value(*value, val, *mult, *div, *added);
                    *own_mods.entry(name.clone()).or_default() += v * multiplied(parser, ctx, tags);
                    push_skill_mod(parser, mod_db, name, ty, v, *flags, *keyword_flags, &without_part_tags(tags), 400_000);
                }
                SkillModMapping::Flag {
                    name,
                    global_effect: None,
                    tags,
                } if part_allows(parser, ctx, main_eff, tags, part_no) => {
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, &[], 400_000);
                }
                _ => {}
            }
        }
    }

    if build.game == Game::Poe2 && sk.hit_interval <= 0.0 {
        sk.hit_interval = skill_data.get("hitTimeOverride").copied().unwrap_or(0.0);
    }
    let data_flag = |key: &str| skill_data.get(key).is_some_and(|v| *v > 0.0);
    sk.radius_from_weapon = data_flag("radiusIsWeaponRange");
    sk.radius = skill_data.get("radius").map(|radius| radius + skill_data.get("radiusExtra").unwrap_or(&0.0));
    sk.dot_is_area = data_flag("dotIsArea");
    sk.dot_is_projectile = data_flag("dotIsProjectile");
    if let (Some(sacrificed), Some(burned)) = (skill_data.get("percentSacrificed"), skill_data.get("RFMultiplier")) {
        sk.rf_life_mult = sacrificed * burned;
        sk.rf_es_mult = sacrificed * burned;
    }
    sk.base_duration = skill_data.get("duration").copied().unwrap_or(0.0);
    if main_eff.base_mod_flags.iter().any(|flag| flag == "NeverCrit") {
        mod_db.add(Modifier::new(parser.stats.never_crit, ModType::Flag, 1.0).with_source(400_000));
    }
    if build.game == Game::Poe1 {
        let has_flag = |name: &str| main_eff.base_mod_flags.iter().any(|flag| flag == name);
        if part_no == 2 && has_flag("CannotBeEvaded") {
            mod_db.add(Modifier::new(parser.stats.cannot_be_evaded, ModType::Flag, 1.0).with_source(400_000));
        }
        if let Some(share) = skill_data.get("MaxRageVortexSacrificePercentage").filter(|_| part_no == 2) {
            let held = 30.0 + mod_db.overlay(&[]).sum(ModType::Base, parser.stats.rage_max, ctx, &mut NoopBreakdown);
            let most = (share / 100.0 * held).floor();
            let chosen = config_number(build, "sacrificedRageCount").filter(|stacks| *stacks > 0.0);
            ctx.set_stat_value(parser.stats.rage_sacrificed, chosen.unwrap_or(most).min(most));
        }
        if main_eff.rule_id() == "LightningArrowAltX" {
            sk.dps_multiplier *= ctx.stat_value(parser.stats.mult_skill_stages);
        }
        sk.dot_rule = if has_flag("DotCanStack") {
            DotRule::PerUse
        } else if has_flag("dotIsBurningGround") {
            DotRule::BurningGround
        } else if has_flag("dotIsCausticGround") {
            DotRule::CausticGround
        } else if has_flag("dotIsCorruptingBlood") {
            DotRule::CorruptingBlood
        } else if main_eff.rule_id().starts_with("Blight") && part_no == 2 {
            DotRule::Sustained { max: stat_vals.get("display_max_blight_stacks").copied().unwrap_or(1.0) }
        } else if main_eff.rule_id() == "WintertideBrand" && part_no == 1 {
            let stat = |name: &str| stat_vals.get(name).copied().unwrap_or(0.0);
            DotRule::RisingBrand {
                period: stat("base_sigil_repeat_frequency_ms") / 1000.0,
                max_stages: stat("winter_brand_max_number_of_stages"),
                per_stage: stat("immolation_brand_burn_damage_+%_final_per_stage") / 100.0,
                end_duration: stat("base_tertiary_skill_effect_duration") / 1000.0,
            }
        } else {
            DotRule::Single
        };
        if main_eff.rule_id() == "ExplosiveArrow" && part_no <= 2 {
            sk.fuse_limit = stat_vals.get("explosive_arrow_stack_limit").copied();
            if part_no == 2 {
                ctx.set_stat_value(parser.stats.mult_skill_stages, 0.0);
            }
        }
        if has_flag("DotCanStack") {
            let overlap = config_number(build, "toxicRainPodOverlap").unwrap_or(1.0);
            sk.projectile_rule = ProjectileRule::Overlapping(overlap);
        }
    }

    if main_eff.rule_id() == "EnemyExplode" {
        let life = config_number(build, "detonateDeadCorpseLife").unwrap_or(rules.monster_life(combat.enemy_level));
        let gem_index = grp.gems.iter().position(|gem| std::ptr::eq(gem, main_gem)).unwrap_or(0);
        let explosion = Explosion::new(&mod_db.overlay(&[]), &parser.stats, ctx, part_no, gem_index);
        sk.explode_chance = (part_no < 3).then_some(if part_no == 2 { 1.0 } else { explosion.chance });
        let base = explosion.percent.map(|percent| percent * life / 100.0);
        (sk.base_phys_min, sk.base_phys_max) = (base[0], base[0]);
        (sk.base_lightning_min, sk.base_lightning_max) = (base[1], base[1]);
        (sk.base_cold_min, sk.base_cold_max) = (base[2], base[2]);
        (sk.base_fire_min, sk.base_fire_max) = (base[3], base[3]);
        (sk.base_chaos_min, sk.base_chaos_max) = (base[4], base[4]);
    } else if skill_data.contains_key("explodeCorpse") {
        let share = skill_data
            .get("corpseExplosionLifeMultiplier")
            .or_else(|| skill_data.get("selfFireExplosionLifeMultiplier"));
        let life = config_number(build, "detonateDeadCorpseLife").unwrap_or(rules.monster_life(combat.enemy_level));
        let added = life * share.copied().unwrap_or(0.0);
        let own = base_hit(&sk);
        let (min, max) = match (main_eff.rule_id(), build.game) {
            ("CorpseCloudPlayer" | "CorpsewadeCorpseCloudPlayer", _) => (&mut sk.base_chaos_min, &mut sk.base_chaos_max),
            ("TriggeredLightningDetonateDeadPlayer", _) => (&mut sk.base_lightning_min, &mut sk.base_lightning_max),
            ("TriggeredSupportFrozenSpiteIceFragmentPlayer", _) => (&mut sk.base_cold_min, &mut sk.base_cold_max),
            ("TriggeredFieryDeathPlayer", _) | (_, Game::Poe1) => (&mut sk.base_fire_min, &mut sk.base_fire_max),
            (_, Game::Poe2) => (&mut sk.base_phys_min, &mut sk.base_phys_max),
        };
        *min += added;
        *max += added;
        sk.corpse_damage = std::array::from_fn(|kind| base_hit(&sk)[kind][0] - own[kind][0]);
    }
    if let (Some(per_pillar), Some(limit)) =
        (stat_vals.get("earthshatter_damage_+%_final_per_spike"), stat_vals.get("spike_slam_max_spikes"))
    {
        let most = limit + mod_db.overlay(&[]).sum(ModType::Base, parser.extra_stat("SkillLimit"), ctx, &mut NoopBreakdown);
        let pillars = config_number(build, "earthenPillars").unwrap_or(0.0).min(most);
        push_skill_mod(parser, mod_db, "Damage", "MORE", per_pillar * pillars, ModFlags::HIT.bits(), 0, &[], 400_000);
    }
    if build.game == Game::Poe1 {
        sk.impale_stacks = config_number(build, "multiplierImpalesOnEnemy");
        if config_choice(build, "conditionHaveAugyre") == Some("EleOverload") {
            mod_db.add(Modifier::new(parser.stats.elemental_overload, ModType::Flag, 1.0).with_source(205_000));
            if let Some(cond) = parser.cond_id("HaveElementalOverload") {
                ctx.set_condition(cond, true);
            }
        }
        let sequential = linked_supports.iter().find(|sup| sup.id == "SupportBarrage");
        let shoots = sk.flags.intersects(ModFlags::BOW | ModFlags::WAND);
        sk.sequential_time_per_projectile = sequential.filter(|_| is_attack && shoots).map(|_| 10.0);
        sk.fires_at_once = fires_at_once || main_eff.base_mod_flags.iter().any(|name| FIRES_AT_ONCE.contains(&name.as_str()));
        let is_self_cast = !is_thrown && !is_totem && !is_triggered;
        let has_fanaticism = config_checked(build, "buffFanaticism")
            && parser
                .condition_flag("Condition:CanGainFanaticism")
                .is_some_and(|flag| mod_db.overlay(&[]).flag(flag, ctx));
        if is_self_cast && has_fanaticism {
            let on_self =
                mod_db.overlay(&[]).sum(ModType::Inc, parser.stats.buff_effect_on_self, ctx, &mut NoopBreakdown);
            let effect = (75.0 * (1.0 + on_self / 100.0)).floor();
            for (name, ty, value) in
                [("Speed", ModType::More, effect), ("Cost", ModType::More, -effect), ("AreaOfEffect", ModType::Inc, effect)]
            {
                for stat in parser.resolve_pob_stat(name, None) {
                    let buff = Modifier::new(stat, ty, value).with_flags(ModFlags::CAST, KeywordFlags::empty());
                    mod_db.add(buff.with_source(FANATICISM_SOURCE));
                }
            }
        }
    }
    if mirage_warriors {
        sk.has_cost = false;
        let cry = skill_set.groups.iter().filter(|g| g.enabled && g.slot == grp.slot).find_map(|group| {
            let (actives, _) = active_candidates(build, skills, group);
            let cry = actives.into_iter().find(|c| c.eff.rule_id() == "GeneralsCry")?;
            Some((GemRanker { group, ..ranker }, cry.gem, cry.eff))
        });
        sk.mirage_cooldown = cry.map(|(ranker, gem, eff)| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
            sk.mirage_count = scope.sum(mod_db, ModType::Base, parser.extra_stat("GeneralsCryDoubleMaxCount"));
            let cooldown = scope.cooldown(mod_db, 3.0, parser.stats.cooldown_recovery);
            if scope.sum(mod_db, ModType::Base, parser.stats.additional_cooldown_uses) > 0.0 {
                cooldown
            } else {
                (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE
            }
        });
        if !main_eff.has_skill_type("Channel") {
            sk.cadence = Some(HitCadence::Fixed(1.0));
        }
    }

    if build.game == Game::Poe1 {
        apply_skill_timing(&mut sk, main_eff.rule_id(), part_no, stages, &skill_data, &own_mods);
        if main_eff.rule_id() == "HeraldOfTheBreach" {
            let stat = |name: &str| stat_vals.get(name).copied().unwrap_or(0.0);
            let stacks = config_number(build, "heraldOfTheHivePressure").unwrap_or(0.0).min(stat("maximum_otherwordly_pressure_stacks"));
            let faster = stat("herald_of_the_breach_pulse_frequency_+%_per_otherworldly_pressure") * stacks / 100.0;
            sk.cadence = Some(HitCadence::Fixed(stat("base_herald_of_the_breach_pulse_delay_ms") / 1000.0 / (1.0 + faster)));
        }
        if let Some(snipe) = snipe.filter(|snipe| snipe.is_snipe) {
            sk.cadence = Some(HitCadence::Casts(snipe.stages.max(1.0) - 0.5));
        }
        if crate::skill_rules::has_rule(main_eff.rule_id()) {
            let mut data: rustc_hash::FxHashMap<String, f64> =
                skill_data.iter().map(|(key, value)| ((*key).to_owned(), *value)).collect();
            data.insert("enemyRadius".to_owned(), enemy_radius(build));
            data.insert("numStages".to_owned(), stages);
            sk.rule = Some(Box::new(crate::skill_rules::SkillRule { part: part_no, data, mods: own_mods }));
        }
    } else {
        match main_eff.rule_id() {
            "PerfectStrikePlayer" | "SnipePlayer" | "GatheringStormPlayer" => {
                sk.cadence = skill_data.get("channelPercentOfAttackTime").copied().map(HitCadence::Casts);
            }
            "ThrashingVinesPlayer" => {
                let share = stat_vals.get("awakened_forest_spawn_vines_per_X%_cast_time").map_or(0.5, |percent| percent / 100.0);
                sk.cadence = Some(HitCadence::VineGrowth { cast_time: main_eff.cast_time, share });
            }
            "FlameblastPlayer" | "SuperchargedSlamPlayer" => sk.cadence = Some(HitCadence::Casts(stages)),
            _ => {}
        }
        if let Some(&seconds) = skill_data.get("timeOverride") {
            sk.use_time_override = seconds;
        }
        sk.embers = skill_data.get("maxEmbers").copied().zip(skill_data.get("damagePerPreviousEmber").copied());
    }

    if matches!(main_eff.rule_id(), "PoisonousConcoction" | "PoisonousConcoctionAltX") {
        sk.base_crit_chance = 0.0;
        if main_gem.skill_part == Some(2) && life_flask_recovery > 0.0 {
            let pct = stat_vals
                .get("flask_throw_added_chaos_damage_%_of_flask_life_to_recover")
                .copied()
                .unwrap_or(14.0);
            let added = life_flask_recovery * (pct / 100.0);
            sk.base_chaos_min += added;
            sk.base_chaos_max += added;
            sk.blade_added[4] = sk.blade_added[4].map(|listed| listed + added);
        }
    }
    if main_eff.rule_id() == "EssenceDrainPlayer" && chosen_ss == 2 {
        sk.base_chaos_min = 0.0;
        sk.base_chaos_max = 0.0;
    }

    for (dot, boosted, chance) in [
        (&mut sk.base_lightning_dot, dot_if_ground_boosted[0], parser.stats.lightning_ground_boost_chance),
        (&mut sk.base_cold_dot, dot_if_ground_boosted[1], parser.stats.cold_ground_boost_chance),
        (&mut sk.base_fire_dot, dot_if_ground_boosted[2], parser.stats.fire_ground_boost_chance),
    ] {
        if *dot == 0.0 && boosted > 0.0 {
            let chance = mod_db.overlay(&[]).sum(ModType::Base, chance, ctx, &mut NoopBreakdown);
            *dot = boosted * chance.min(100.0) / 100.0;
        }
    }
    if chaos_dot_if_decay > 0.0 {
        sk.removes_decay = true;
        sk.base_chaos_dot += chaos_dot_if_decay * crate::decay::decay_uptime(&ranker, ctx, mod_db);
    }

    let mut shared_supports: Vec<redux_core::Gem> = Vec::new();
    let mut added_minions: Vec<(String, u32)> = Vec::new();
    let mut wand_damage_share = 0.0;
    for (s_idx, (sup_gem, sup_eff)) in support_gems.into_iter().enumerate() {
        let rank = ranker.rank(sup_gem, sup_eff, ctx, mod_db);
        let (s_stats, row) =
            skills.eval_skill_stats(build.game, sup_eff, rank.level, rank.quality, build.level);
        let requirement = row.as_ref().map_or(0, |row| row.level_requirement);
        if s_stats.contains_key("support_double_number_of_cooldown_uses") {
            sk.stored_uses *= 2.0;
        }
        sk.aggravates_bleeding |= s_stats.get(AGGRAVATES_BLEEDING).is_some_and(|&chance| chance >= 100.0);
        if let Some(added) = row.as_ref().and_then(|row| row.cooldown).filter(|_| build.game == Game::Poe2) {
            sk.cooldown_from_supports |= sk.cooldown <= 0.0;
            sk.cooldown += added;
            sk.own_cooldown = Some(sk.own_cooldown.unwrap_or(0.0) + added);
            sk.lists_cooldown = true;
            sk.stored_uses = row.as_ref().and_then(|row| row.stored_uses).unwrap_or(sk.stored_uses);
        }
        sk.cost_multiplier *= 1.0 + row.and_then(|row| row.mana_multiplier).unwrap_or(0.0) / 100.0;
        added_minions.extend(sup_eff.added_minions.iter().map(|kind| (kind.clone(), requirement)));
        if !shared_supports.iter().any(|gem| gem.gem_id == sup_gem.gem_id && gem.skill_id == sup_gem.skill_id) {
            shared_supports.push(redux_core::Gem { level: rank.level, corrupt_level: 0, quality: rank.quality.percent, ..sup_gem.clone() });
        }
        for kind in ["Life", "Mana"] {
            let stat = format!("consume_%_of_maximum_{}_flask_charges_on_skill_use", kind.to_ascii_lowercase());
            let Some(share) = s_stats.get(&stat) else { continue };
            let consumed = (1..=2)
                .filter_map(|slot| parser.named_multiplier(&format!("{kind}Flask{slot}MaxCharges")))
                .map(|max| (ctx.stat_value(max) * share / 100.0).floor())
                .sum();
            if let Some(stat) = parser.named_multiplier(&format!("{kind}FlaskChargeConsumed")) {
                ctx.set_stat_value(stat, consumed);
            }
        }
        sk.darkness_cost = s_stats.get("support_dark_torture_darkness_cost").copied().or(sk.darkness_cost);
        let crit_wait = |suffix: &str| s_stats.get(&format!("support_inevitable_criticals_critical_strike_chance_+%_{suffix}"));
        if let (Some(per_second), Some(cap)) = (crit_wait("per_second"), crit_wait("cap")) {
            if let Some(stat) = parser.named_multiplier("SecondsSinceInevitableCrit") {
                let seconds = config_number(build, "SecondsSinceInevitableCrit").unwrap_or(10.0);
                ctx.set_stat_value(stat, seconds.min(cap / per_second));
            }
        }
        if sup_eff.id == "SupportFrigidBond" {
            sk.base_cold_dot += s_stats.get("base_cold_damage_to_deal_per_minute").map_or(0.0, |per_minute| per_minute / 60.0);
            sk.spell_damage_applies_to_dot = true;
        }
        for (stat, multiplied_by, stages) in CORRUPTED_BLOOD_SUPPORTS {
            let Some(per_minute) = s_stats.get(stat) else { continue };
            sk.base_phys_dot += per_minute / 60.0 * multiplied_by.map_or(1.0, |option| config_number(build, option).unwrap_or(0.0));
            if sk.dot_rule == DotRule::Single {
                sk.dot_rule = DotRule::CorruptingBlood;
            }
            let extra_stages = (config_number(build, stages).unwrap_or(1.0) - 1.0).clamp(0.0, 9.0);
            let bonus = Modifier::new(parser.stats.damage, ModType::More, 100.0 * extra_stages).with_source(410_000 + s_idx as u32);
            mod_db.add(bonus.with_flags(ModFlags::empty(), KeywordFlags::PHYSICAL_DOT));
        }
        if let Some(ms) = s_stats.get("support_trauma_base_duration_ms") {
            sk.trauma_duration = ms / 1000.0;
        }
        wand_damage_share += s_stats.get("gain_%_of_base_wand_damage_as_added_spell_damage").copied().unwrap_or(0.0) / 100.0;
        if sup_eff.id == "SupportSacrifice" {
            let share = |stat: &str| s_stats.get(stat).copied().unwrap_or(0.0) / 100.0;
            sk.sacrificed_life_as_chaos = share("support_sacrifice_sacrifice_%_of_current_life")
                * share("support_sacrifice_gain_%_of_sacrificed_life_as_added_chaos_damage");
        }
        let src_id = 410_000 + s_idx as u32;
        if let Some(totem) = skills.effects.get("SummonMetaTotemSpellTotemPlayer").filter(|_| sup_eff.id == "SupportMetaTotemSpellTotemPlayer") {
            let (stats, _) = skills.eval_skill_stats(build.game, totem, rank.level, rank.quality, build.level);
            let allowed = stats.get("base_number_of_totems_allowed").copied().unwrap_or(1.0);
            mod_db.add(Modifier::new(parser.stats.active_totem_limit, ModType::Base, allowed).with_source(src_id));
        }
        apply_support_stat_vals(skills, parser, sup_eff, s_stats, src_id, mod_db);
        apply_support_base_mods(parser, sup_eff, src_id, mod_db);
    }
    let dagger_damage_share =
        stat_vals.get("gain_%_of_base_dagger_damage_as_added_spell_damage").copied().unwrap_or(0.0) / 100.0;
    let weapon_damage_shares = [
        (ModFlags::WAND, wand_damage_share),
        (ModFlags::DAGGER, dagger_damage_share),
    ];
    for (s_idx, (sup_lvl, sup_eff)) in implicit_supports.drain(..).enumerate() {
        shared_supports.push(redux_core::Gem {
            skill_id: sup_eff.id.clone(),
            level: sup_lvl,
            count: 1,
            enabled: true,
            enable_global: [true, false],
            ..Default::default()
        });
        let (s_stats, row) = skills.eval_skill_stats(build.game, sup_eff, sup_lvl, 0, build.level);
        sk.cost_multiplier *= 1.0 + row.and_then(|row| row.mana_multiplier).unwrap_or(0.0) / 100.0;
        if let Some(ms) = s_stats.get("support_trauma_base_duration_ms") {
            sk.trauma_duration = ms / 1000.0;
        }
        let src_id = 420_000 + s_idx as u32;
        apply_support_stat_vals(skills, parser, sup_eff, s_stats, src_id, mod_db);
        apply_support_base_mods(parser, sup_eff, src_id, mod_db);
    }
    if build.game == Game::Poe1 {
        sk.cost_multiplier *= socketed_item_reservation_mods(build, grp.slot.as_deref()).2;
    }
    if is_spell {
        let own = base_hit(&sk);
        apply_weapon_damage_to_spell(&mut sk, weapon, offhand_weapon.map(|(w, _)| w), weapon_damage_shares, parser, ctx, mod_db);
        let boosted = base_hit(&sk);
        sk.weapon_added = std::array::from_fn(|kind| [0, 1].map(|end| boosted[kind][end] - own[kind][end]));
    }
    apply_stack_counts(build, parser, ctx, mod_db);
    set_consumed_charge_effects(parser, ctx, &mod_db.overlay(&[]));
    if link.summoner.is_none() {
        let socketed = crate::minion::socketed_skills(&ranker, main_gem, main_eff, ctx, mod_db);
        if socketed.is_some() {
            shared_supports = every_support
                .iter()
                .map(|&(sup_gem, sup_eff)| {
                    let rank = ranker.rank(sup_gem, sup_eff, ctx, mod_db);
                    redux_core::Gem { level: rank.level, corrupt_level: 0, quality: rank.quality.percent, ..sup_gem.clone() }
                })
                .collect();
            shared_supports.dedup_by(|a, b| a.gem_id == b.gem_id && a.skill_id == b.skill_id);
        }
        link.summon = crate::minion::Summoning {
            build,
            skills,
            gem: main_gem,
            eff: main_eff,
            level_requirement: lvl_row.as_ref().map_or(1, |row| row.level_requirement),
            gem_level: eff_level,
            enemy_level: combat.enemy_level,
            stats: &stat_vals,
            data: &skill_data,
        }
        .summon(shared_supports, added_minions)
        .map(|summon| crate::minion::MinionSummon { socketed: summon.socketed.clone().or(socketed), ..summon });
    }

    Some(sk)
}

pub(crate) fn set_consumed_charge_effects(parser: &ModParser, ctx: &mut EvalContext, store: &redux_mods::LayeredModStore) {
    for stat in [parser.stats.consumed_power_charge_effect, parser.stats.consumed_frenzy_charge_effect] {
        let percent = 100.0 + store.sum(ModType::Base, stat, ctx, &mut NoopBreakdown);
        ctx.set_stat_value(stat, percent);
    }
}

fn apply_stack_counts(build: &Build, parser: &ModParser, ctx: &mut EvalContext, mod_db: &ModDb) {
    const BASE_BLOOD_CHARGES: f64 = 5.0;
    let s = parser.stats;
    let store = mod_db.overlay(&[]);
    let sum = |stat, ctx: &EvalContext| store.sum(ModType::Base, stat, ctx, &mut NoopBreakdown);
    if let Some(stat) = parser.named_multiplier("MomentumStacks") {
        let max = sum(s.momentum_max, ctx);
        let average = (max + sum(s.momentum_extra, ctx)) / 2.0;
        ctx.set_stat_value(stat, ctx.stat_value_opt(stat).unwrap_or(average).min(max));
    }
    let element = config_number(build, "elementalConfluxElement").unwrap_or(1.0);
    for (choice, name) in [(2.0, "Lightning"), (3.0, "Cold"), (4.0, "Fire")] {
        if let Some(stat) = parser.named_multiplier(&format!("ElementalConflux{name}Effect")) {
            let share = if element == 1.0 { 1.0 / 3.0 } else { f64::from(u8::from(element == choice)) };
            ctx.set_stat_value(stat, share);
        }
    }
    if let Some(stat) = parser.named_multiplier("BloodCharge") {
        let max = BASE_BLOOD_CHARGES + sum(s.blood_charges_max, ctx);
        let charges = config_number(build, "overrideBloodCharges").unwrap_or(max);
        ctx.set_stat_value(stat, charges.min(max));
    }
}

pub(crate) fn config_choice<'a>(build: &'a Build, option: &str) -> Option<&'a str> {
    let config = build.active_config_set_ref()?;
    match config.inputs.get(option).or_else(|| config.placeholders.get(option))? {
        redux_core::ConfigValue::String(choice) => Some(choice),
        _ => None,
    }
}

fn config_unchecked(build: &Build, option: &str) -> bool {
    let config = build.active_config_set_ref();
    config.is_some_and(|c| matches!(c.inputs.get(option), Some(redux_core::ConfigValue::Bool(false))))
}

pub(crate) fn setting_skips_cooldown(build: &Build, skill_id: &str) -> Option<bool> {
    Some(match skill_id {
        "ColdSnap" | "ColdSnapAltX" => config_checked(build, "ColdSnapBypassCD"),
        "ConsecratedPathAltX" => !config_unchecked(build, "ConcPathBypassCD"),
        "FlickerStrike" | "FlickerStrikeAltX" => !config_unchecked(build, "FlickerStrikeBypassCD"),
        "VigilantStrike" => !config_unchecked(build, "VigilantStrikeBypassCD"),
        _ => return None,
    })
}

pub(crate) fn config_checked(build: &Build, option: &str) -> bool {
    let config = build.active_config_set_ref();
    config.is_some_and(|c| matches!(c.inputs.get(option), Some(redux_core::ConfigValue::Bool(true))))
}

pub(crate) fn config_number(build: &Build, option: &str) -> Option<f64> {
    let config = build.active_config_set_ref()?;
    match config.inputs.get(option).or_else(|| config.placeholders.get(option))? {
        redux_core::ConfigValue::Number(n) => Some(*n),
        _ => None,
    }
}

const CORRUPTED_BLOOD_SUPPORTS: [(&str, Option<&str>, &str); 2] = [
    ("support_corrupting_cry_corrupted_blood_base_physical_damage_to_deal_per_minute", None, "conditionCorruptingCryStages"),
    (
        "support_bloodstained_banner_corrupted_blood_base_physical_damage_to_deal_per_minute_per_valour",
        Some("bannerValour"),
        "bloodsoakedBannerStages",
    ),
];

fn enemy_radius(build: &Build) -> f64 {
    let preset = match config_choice(build, "enemySizePreset") {
        Some("Small") => 2.0,
        Some("Large") => 5.0,
        Some("Huge") => 11.0,
        _ => 3.0,
    };
    config_number(build, "enemyRadius").map_or(preset, |radius| radius.max(1.0))
}

fn apply_skill_timing(
    sk: &mut SkillInput,
    id: &str,
    part: u32,
    stages: f64,
    data: &rustc_hash::FxHashMap<&str, f64>,
    own_mods: &rustc_hash::FxHashMap<String, f64>,
) {
    let own = |name: &str| own_mods.get(name).copied().unwrap_or(0.0);
    let get = |key: &str| data.get(key).copied().filter(|v| *v > 0.0);
    let ticks = |period: Option<f64>| {
        Some(SkillTicks { duration: get("duration")?, period: period? })
    };
    sk.poison_is_skill_effect = get("poisonIsSkillEffect").is_some();
    sk.bleed_is_skill_effect = get("bleedIsSkillEffect").is_some();
    sk.cadence = sk
        .cadence
        .or(get("hitTimeOverride").map(HitCadence::Fixed))
        .or(get("hitTimeMultiplier").map(HitCadence::Casts));
    match (id, part) {
        ("StaticStrike", 2) | ("VoidSphereAltX", _) => {
            sk.cadence = get("repeatFrequency").map(HitCadence::Scaled);
        }
        ("StormRain", 2) => sk.cadence = get("hitFrequency").map(HitCadence::Scaled),
        ("VoidSphere" | "HeraldOfThunder", _) | ("Hydrosphere", 1..=3) => {
            sk.cadence = get("repeatFrequency").map(HitCadence::Scaled);
        }
        ("GalvanicField" | "GalvanicFieldAltX", _) => sk.cadence = get("repeatFrequency").map(HitCadence::Fixed),
        ("Tornado", _) => sk.cadence = get("damageInterval").map(HitCadence::Fixed),
        ("OrbOfStorms", _) => sk.cadence = get("hitFrequency").map(HitCadence::CastSpeed),
        ("BladeVortex", _) => {
            let blades = own("Multiplier:BladeVortexBlade");
            let time = |t: f64| HitCadence::Fixed(t / (1.0 + blades * get("hitFrequencyPerBlade").unwrap_or(0.0)));
            sk.cadence = get("hitFrequency").map(time);
        }
        ("VaalBladeVortex", _) => {
            let blades = get("VaalBladeVortexBlade").unwrap_or(0.0) * get("hitFrequencyPerBlade").unwrap_or(0.0);
            sk.cadence = get("hitFrequency").map(|t| HitCadence::Fixed(t / (1.0 + blades)));
        }
        ("BladefallAltZ", _) => {
            let faster = get("incVolleyFrequency").unwrap_or(0.0);
            sk.cadence = get("hitFrequency").map(|t| HitCadence::FasterPer100Mana(t, faster));
        }
        ("Cremation" | "CremationAltX", 1) | ("CremationAltY", _) => {
            let faster = 1.0 + get("cremationFireRateIncrease").unwrap_or(0.0);
            sk.cadence = get("cremationFireRate").map(|t| HitCadence::Fixed(t / faster));
        }
        ("DivineIre" | "DivineIreAltX", 2) | ("DivineIreAltY", _) => sk.cadence = Some(HitCadence::Casts(stages)),
        ("Flameblast" | "FlameblastAltX" | "FlameblastAltY", _) => {
            sk.cadence = Some(HitCadence::Casts((stages - own("Multiplier:FlameblastMinimumStage")).max(1.0)));
        }
        ("Incinerate" | "IncinerateAltX" | "IncinerateAltY", 2) => {
            let channelled = stages - own("Multiplier:IncinerateMinimumStage") - 0.4175;
            sk.cadence = Some(HitCadence::Casts(channelled.max(0.5825)));
        }
        ("Barrage" | "BarrageAltX" | "BlastRain" | "VaalLightningArrow" | "BlazingSalvo", 2)
        | ("IceSpear" | "IceSpearAltX", 3 | 4) => sk.projectile_rule = ProjectileRule::AllHit,
        ("Vortex" | "VortexAltX" | "FrozenSweep" | "FrozenSweepAltX" | "LightningBolt", _) => {
            sk.cadence = Some(HitCadence::OwnCooldown);
        }
        ("WinterOrb", _) => sk.cadence = get("repeatFrequency").map(HitCadence::HitRate),
        ("TornadoAltY", _) => sk.cadence = get("damageInterval").map(HitCadence::Fixed),
        ("BladeBlast" | "BladeBlastAltX", 2) => sk.cadence = Some(HitCadence::Fixed(1.0)),
        ("ScourgeArrow", _) => sk.cadence = Some(HitCadence::Casts((stages - 0.5).max(0.5))),
        ("StormBurst", 2) => sk.ticks = ticks(get("repeatFrequency")),
        ("LightningTendrilsAltX", 1) => sk.crit_pulse = get("pulseInterval").zip(get("pulseDamage")),
        ("Spark" | "SparkAltX" | "SparkAltY", 2) => sk.ticks = ticks(Some(0.66)),
        ("StormBurst", 3) | ("StormBurstAltX", 2) => {
            sk.ramping_jumps = ticks(get("repeatFrequency")).zip(get("remainingDurationDamage"));
        }
        ("KineticFusillade" | "KineticFusilladeAltX", 1) => {
            sk.projectile_rule = ProjectileRule::Fusillade {
                more_per_previous: get("damagePerProjectile").unwrap_or(0.0),
                delay: get("delayPerProjectile").unwrap_or(0.0),
                hover: get("duration").unwrap_or(0.0),
            };
        }
        ("ForbiddenRite" | "ForbiddenRiteAltX", 2) => sk.projectile_rule = ProjectileRule::AllHitPlusOne,
        _ => {}
    }
}

pub(crate) const GUARD_SKILLS: [&str; 5] = ["ArcaneCloak", "ImmortalCall", "MoltenShell", "QuickGuard", "Steelskin"];

pub(crate) fn is_totem_support(eff: &GrantedEffectDef) -> bool {
    eff.add_flags.iter().any(|f| f == "totem")
}

pub(crate) fn apply_support_stat_vals(
    skills: &SkillDatabase,
    parser: &ModParser,
    sup_eff: &GrantedEffectDef,
    s_stats: rustc_hash::FxHashMap<String, f64>,
    src_id: u32,
    mod_db: &mut ModDb,
) {
    for (stat_name, val) in s_stats {
        let Some(mappings) = skills.stat_mappings(sup_eff, &stat_name) else {
            continue;
        };
        for m in mappings {
            match m {
                SkillModMapping::Mod {
                    name,
                    ty,
                    value,
                    flags,
                    keyword_flags,
                    global_effect: None,
                    buff_name: _,
                    div,
                    mult,
                    added,
                    tags,
                    ..
                } => {
                    let v = mapped_value(*value, val, *mult, *div, *added);
                    push_skill_mod(parser, mod_db, name, ty, v, *flags, *keyword_flags, tags, src_id);
                }
                SkillModMapping::Flag {
                    name,
                    global_effect: None,
                    tags,
                } => {
                    push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, tags, src_id);
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn socketed_item_supported_by_gems<'a>(
    build: &Build,
    slot: Option<&str>,
    skills: &'a SkillDatabase,
) -> Vec<(u32, &'a GrantedEffectDef)> {
    let mut out = Vec::new();
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return out;
    };
    let Some(item) = build.equipped_in(slot_name) else {
        return out;
    };
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        if let Some((level, id)) = trigger_from_text(&lower) {
            out.extend(skills.effects.get(id).map(|eff| (level, eff)));
        }
        let Some(rest) = lower.strip_prefix("socketed gems are supported by level ") else {
            continue;
        };
        out.extend(support_from_text(rest, skills));
    }
    out
}

pub(crate) fn supports_granted_elsewhere<'a>(
    lines: &[String],
    slot: Option<&str>,
    source: Option<&str>,
    skills: &'a SkillDatabase,
) -> Vec<(u32, &'a GrantedEffectDef)> {
    let slot = slot.unwrap_or_default().to_ascii_lowercase();
    let from_tree = source.is_some_and(|s| s.starts_with("Tree:"));
    lines
        .iter()
        .filter_map(|line| {
            let (target, rest) = line.split_once(" are supported by level ")?;
            let applies = match target {
                "skills granted by your passive tree" => from_tree,
                "skills from equipped main hand weapon" => slot == "weapon 1",
                _ => target
                    .strip_prefix("skills socketed in your ")
                    .or_else(|| target.strip_prefix("skills from equipped "))
                    .is_some_and(|wanted| wanted == slot),
            };
            applies.then(|| support_from_text(rest, skills)).flatten()
        })
        .collect()
}

fn trigger_from_text(line: &str) -> Option<(u32, &'static str)> {
    if line.contains("a socketed spell ") && (line.contains("when you use a skill") || line.contains("on using a skill")) {
        let level = if line.contains("with a 4 second cooldown") { 2 } else { 1 };
        return line.starts_with("trigger").then_some((level, "SupportTriggerSpellOnSkillUse"));
    }
    if line == "trigger level 20 temporal mirage on using a movement attack" {
        return Some((1, "SupportUniqueSuspendInTimeCanUse"));
    }
    let id = match line {
        _ if line.contains("socketed spells when you spend at least") => {
            if line.contains(" life ") { "SupportCastOnLifeSpent" } else { "SupportCastOnManaSpent" }
        }
        _ if line.contains("socketed lightning spell on hit") || line.contains("socketed lightning spells on hit") => {
            "SupportUniqueMjolnerLightningSpellsCastOnHit"
        }
        _ if line.contains("a socketed cold spell on melee critical strike") => {
            "SupportUniqueCosprisMaliceColdSpellsCastOnMeleeCriticalStrike"
        }
        _ if line.starts_with("trigger a socketed spell when you attack with this weapon") => "SupportTriggerSpellOnAttack",
        _ if line.starts_with("trigger a socketed spell when you attack with a bow") => "SupportTriggerSpellOnBowAttack",
        _ if line.starts_with("trigger a socketed bow skill when you ") => "SupportTriggerBowSkillOnBowAttack",
        _ if line.starts_with("trigger socketed spells when you focus") => "SupportTriggerSpellFromHelmet",
        _ if line.contains("chance to trigger socketed spell on kill") => "SupportTriggerSpellOnKill",
        _ if line.starts_with("trigger a socketed fire spell on hit") => "SupportTriggerFireSpellOnHit",
        _ if line.starts_with("trigger a socketed spell when a hit from this weapon freezes a target") => {
            "SupportTriggerSpellOnBowAttackFreezeHit"
        }
        _ if line.starts_with("trigger a socketed spell on unarmed melee critical strike") => {
            "SupportTriggerSpellOnUnarmedMeleeCriticalHit"
        }
        _ if line.starts_with("trigger a socketed elemental spell on block") => "SupportTriggerElementalSpellOnBlock",
        _ if line.starts_with("trigger a socketed spell when you block") => "SupportUniqueVirulenceSpellsCastOnBlock",
        _ if line.ends_with("inflict socketed hexes on enemies that trigger your traps") => "SupportCurseOnTrapTriggered",
        _ => "",
    };
    if !id.is_empty() {
        return Some((1, id));
    }
    line.starts_with("trigger socketed curse spell when you cast a curse spell").then_some((1, "SupportUniqueCastCurseOnCurse"))
}

fn support_from_text<'a>(text: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    let (level, name) = text.split_once(' ')?;
    let level = level.parse().ok()?;
    let name = name.trim();
    let name = name.strip_suffix(" support").unwrap_or(name).trim();
    let eff = skills.resolve_effect("", "", None, name).filter(|eff| eff.support).or_else(|| {
        let compact: String = name.split_whitespace().map(title_word).collect();
        skills.effects.get(&format!("Support{compact}"))
    });
    eff.filter(|e| e.support).map(|e| (level, e))
}

fn title_word(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| first.to_ascii_uppercase().to_string() + chars.as_str())
}

fn socketed_gem_kinds(gem: Option<&GemInfo>, parser: &ModParser) -> Vec<CondId> {
    parser
        .conditions_starting_with(SOCKETED_GEM)
        .filter(|(kind, _)| kind.is_empty() || gem.is_some_and(|gem| gem.is_type(kind)))
        .map(|(_, id)| id)
        .collect()
}

fn socketed_gem_mods(line: &str, kinds: &[CondId], parser: &ModParser) -> Vec<Modifier> {
    let for_socketed = |tag: &ModTag| matches!(tag, ModTag::Condition { id, neg: false } if kinds.contains(id));
    let mut mods = parser.parse_line(line, 425_000).mods.to_vec();
    mods.retain(|m| m.tags.iter().any(for_socketed));
    for modifier in &mut mods {
        modifier.tags.retain(|tag| !for_socketed(tag));
    }
    mods
}

pub(crate) fn mods_of_socketed_gem(build: &Build, slot: Option<&str>, gem: Option<&GemInfo>, parser: &ModParser) -> Vec<Modifier> {
    let Some(item) = slot.and_then(|slot| build.equipped_in(slot)) else {
        return Vec::new();
    };
    let kinds = socketed_gem_kinds(gem, parser);
    item.all_mod_lines()
        .filter(|line| !line.text.contains("Reservation"))
        .flat_map(|line| socketed_gem_mods(&line.text, &kinds, parser))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn apply_socketed_item_local_skill_mods(
    build: &Build,
    slot: Option<&str>,
    main_gem: Option<&GemInfo>,
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return;
    };
    let Some(item) = build.equipped_in(slot_name) else {
        return;
    };
    let s = parser.stats;
    let mut add = |modifier: Modifier| {
        mod_db.add(Modifier { stat: modifier.stat.on_minion(), ..modifier.clone() });
        mod_db.add(modifier);
    };
    let supported = socketed_gem_kinds(main_gem, parser);
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        let socketed = socketed_gem_mods(&line.text, &supported, parser);
        if !socketed.is_empty() {
            socketed.into_iter().for_each(&mut add);
            continue;
        }
        let (norm, nums) = normalize_numbers(&lower.replace("socketed skills deal ", "socketed gems deal "));
        let Some(&v) = nums.first() else {
            continue;
        };
        match norm.as_str() {
            "socketed spells have #% to critical strike chance" => {
                let spell = Modifier::new(s.crit_chance, ModType::Base, v).with_flags(ModFlags::SPELL, KeywordFlags::empty());
                add(spell.with_source(425_000));
            }
            "socketed spells have #% to critical strike multiplier" => {
                let spell = Modifier::new(s.crit_multiplier, ModType::Base, v).with_flags(ModFlags::SPELL, KeywordFlags::empty());
                add(spell.with_source(425_000));
            }
            "socketed gems deal #% more elemental damage" => {
                add(Modifier::new(s.elemental_damage, ModType::More, v).with_source(425_000));
            }
            "socketed gems deal #% more damage over time" => {
                add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::DOT, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more spell damage" => {
                add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::SPELL, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more attack damage" => {
                add(
                    Modifier::new(s.damage, ModType::More, v)
                        .with_flags(ModFlags::ATTACK, KeywordFlags::empty())
                        .with_source(425_000),
                );
            }
            "socketed gems deal #% more physical damage" => {
                add(Modifier::new(s.phys_damage, ModType::More, v).with_source(425_000));
            }
            "socketed gems have #% more attack and cast speed"
            | "socketed gems deal #% more attack and cast speed" => {
                add(Modifier::new(s.speed, ModType::More, v).with_source(425_000));
            }
            "socketed gems have #% to critical strike chance" => {
                add(Modifier::new(s.crit_chance, ModType::Base, v).with_source(425_000));
            }
            "socketed gems have #% to critical strike multiplier" => {
                add(Modifier::new(s.crit_multiplier, ModType::Base, v).with_source(425_000));
            }
            _ => {
                if let Some(rest) = lower.strip_prefix("socketed gems deal ") {
                    parser.parse_line(rest, 425_000).mods.into_iter().for_each(&mut add);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn aura_extras(mod_db: &ModDb, ctx: &EvalContext) -> Vec<Modifier> {
    let mut granted: Vec<Modifier> = Vec::new();
    for m in mod_db.aura_grants().iter().filter_map(|m| m.settle(ctx)) {
        let same = |g: &&mut Modifier| {
            g.stat == m.stat && g.ty == m.ty && g.flags == m.flags && g.keyword_flags == m.keyword_flags && g.tags == m.tags
        };
        match granted.iter_mut().find(same).filter(|_| matches!(m.ty, ModType::Base | ModType::Inc)) {
            Some(merged) => merged.value += m.value,
            None => granted.push(m),
        }
    }
    granted
}

fn extend_aura(parser: &ModParser, mod_db: &mut ModDb, ctx: &EvalContext, minion_scale: Option<f64>, self_scale: Option<f64>) {
    for m in aura_extras(mod_db, ctx) {
        let scaled = |scale: f64| Modifier { value: scale_mod_value(parser, &m, scale), ..m.clone() };
        if let Some(scale) = minion_scale {
            mod_db.add(scaled(scale).on_ally());
        }
        if let Some(scale) = self_scale {
            mod_db.add(scaled(scale));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_skill_mod(
    parser: &ModParser,
    mod_db: &mut ModDb,
    name: &str,
    ty: &str,
    val: f64,
    flags: u64,
    keyword_flags: u64,
    skill_tags: &[SkillModTag],
    src_id: u32,
) {
    if let Some(at) = skill_tags.iter().position(|t| matches!(t, SkillModTag::AnyCondition { .. })) {
        let SkillModTag::AnyCondition { vars, neg } = &skill_tags[at] else {
            return;
        };
        let known: Vec<&String> = vars.iter().filter(|v| parser.cond_id(v).is_some()).collect();
        let rest = || skill_tags.iter().enumerate().filter(|&(i, _)| i != at).map(|(_, t)| t.clone());
        let condition = |var: &&String, neg| SkillModTag::Condition { var: var.to_string(), neg };
        let cases = if *neg { 1 } else { known.len() };
        for case in 0..cases {
            let excluded = if *neg { &known[..] } else { &known[..case] };
            let mut tags: Vec<SkillModTag> = rest().chain(excluded.iter().map(|v| condition(v, true))).collect();
            if !*neg {
                tags.push(condition(&known[case], false));
            }
            push_skill_mod(parser, mod_db, name, ty, val, flags, keyword_flags, &tags, src_id);
        }
        return;
    }
    if let Some(at) = skill_tags.iter().position(|t| matches!(t, SkillModTag::AnySkillType(_))) {
        let SkillModTag::AnySkillType(names) = &skill_tags[at] else {
            return;
        };
        let of_type = |name: &String, neg| SkillModTag::SkillType { name: name.clone(), neg };
        for case in 0..names.len() {
            let mut tags = skill_tags.to_vec();
            tags[at] = of_type(&names[case], false);
            tags.extend(names[..case].iter().map(|earlier| of_type(earlier, true)));
            push_skill_mod(parser, mod_db, name, ty, val, flags, keyword_flags, &tags, src_id);
        }
        return;
    }
    if name == "Minion:Damage" && ty == "INC" {
        push_skill_mod(parser, mod_db, "MinionDamage", ty, val, flags, keyword_flags, skill_tags, src_id);
    }
    let (mty, val) = match ty {
        "BASE" => (ModType::Base, val),
        "CHANCE" => (ModType::Base, val * 100.0),
        "INC" => (ModType::Inc, val),
        "MORE" => (ModType::More, val),
        "FLAG" => (ModType::Flag, val),
        "OVERRIDE" | "MAX" | "MIN" => (ModType::Override, val),
        _ => return,
    };
    let (name, src_id) = if name == "TriggeredDamage" {
        ("Damage", redux_mods::store::TRIGGER_BONUS_SOURCE)
    } else {
        (name, src_id)
    };
    let mut mod_tags: SmallVec<[ModTag; 2]> = SmallVec::new();
    for t in skill_tags {
        match t {
            SkillModTag::Condition { var, neg } => {
                if let Some(cid) = parser.cond_id(var) {
                    mod_tags.push(ModTag::Condition { id: cid, neg: *neg });
                } else if !*neg {
                    return;
                }
            }
            SkillModTag::Multiplier { var, div, limit } => {
                if let Some(stat) = crate::cache_bridge::resolve_multiplier_stat(parser, var) {
                    mod_tags.push(ModTag::Multiplier {
                        stat,
                        div: *div,
                        limit: *limit,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::AnyCondition { .. } | SkillModTag::AnySkillType(_) => {}
            SkillModTag::InverseMultiplier { var } => {
                let Some(stat) = parser.named_multiplier(var) else {
                    return;
                };
                mod_tags.push(ModTag::UnroundedPercentStat { stat, percent: 100.0 });
            }
            SkillModTag::TotalLimit(limit) => mod_tags.push(ModTag::TotalLimit(*limit)),
            SkillModTag::LimitVar { var, total } => {
                let tag = if *total { ModTag::TotalLimitStat } else { ModTag::CountLimit };
                mod_tags.extend(parser.named_multiplier(var).map(tag));
            }
            SkillModTag::PerStat { stat, div, .. } => {
                let sid = parser.resolve_pob_stat(stat, None).first().copied();
                if let Some(sid) = sid.or_else(|| crate::cache_bridge::resolve_multiplier_stat(parser, stat)) {
                    mod_tags.push(ModTag::Multiplier {
                        stat: sid,
                        div: *div,
                        limit: None,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::PercentStat { stat, percent } => {
                if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                    mod_tags.push(ModTag::PercentStat {
                        stat: sid,
                        percent: *percent,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::MultiplierThreshold {
                var,
                threshold,
                upper,
            } => {
                if let Some(stat) = crate::cache_bridge::resolve_multiplier_stat(parser, var) {
                    mod_tags.push(ModTag::StatThreshold {
                        stat,
                        threshold: *threshold,
                        upper: *upper,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::StatThreshold {
                stat,
                threshold,
                upper,
            } => {
                if let Some(&sid) = parser.resolve_pob_stat(stat, None).first() {
                    mod_tags.push(ModTag::StatThreshold {
                        stat: sid,
                        threshold: *threshold,
                        upper: *upper,
                    });
                } else {
                    return;
                }
            }
            SkillModTag::WarcryPower { .. } => {}
            SkillModTag::ConsumedCharge { power } => {
                let s = parser.stats;
                let stat = if *power { s.consumed_power_charge_effect } else { s.consumed_frenzy_charge_effect };
                mod_tags.push(ModTag::UnroundedPercentStat { stat, percent: 1.0 });
            }
            SkillModTag::MinionSide => mod_tags.push(ModTag::MinionSide),
            SkillModTag::SkillPart { .. } => return,
            SkillModTag::DistanceRamp { from, to } => mod_tags.push(ModTag::Ramp {
                stat: parser.stats.enemy_distance,
                from: *from,
                to: *to,
            }),
            SkillModTag::SkillType { name, neg } => {
                if let Some(&id) = parser.skill_type_conds.get(name) {
                    mod_tags.push(ModTag::Condition { id, neg: *neg });
                }
            }
        }
    }
    let stats = parser.resolve_pob_stat(name, None);
    let mf = ModFlags::from_bits_truncate(flags);
    let kw = KeywordFlags::from_bits_truncate(keyword_flags);
    for st in stats {
        let mut m = Modifier::new(st, mty, val)
            .with_flags(mf, kw)
            .with_source(src_id);
        for &mt in &mod_tags {
            m = m.with_tag(mt);
        }
        mod_db.add(m);
    }
}

fn apply_umbral_well(
    parser: &ModParser,
    skills: &SkillDatabase,
    mod_db: &mut ModDb,
    scope: &SkillScope,
    gem: &redux_core::Gem,
    eff: &GrantedEffectDef,
) {
    let buff = scope.sum(mod_db, ModType::Base, parser.stats.umbral_well_buff) * f64::from(gem.count.max(1));
    let granted = eff.minion_list.iter().find_map(|kind| skills.minions.get(kind)?.umbral_well_buff.as_ref());
    if let Some(SkillModMapping::Mod { name, ty, value: Some(value), flags, keyword_flags, .. }) = granted.filter(|_| buff > 0.0) {
        push_skill_mod(parser, mod_db, name, ty, value * buff, *flags, *keyword_flags, &[], 350_000);
    }
}

pub(crate) fn apply_support_base_mods(parser: &ModParser, support: &GrantedEffectDef, src_id: u32, mod_db: &mut ModDb) {
    for m in &support.base_mods {
        if let SkillModMapping::Mod { name, ty, value: Some(value), flags, keyword_flags, global_effect: None, tags, .. } = m {
            push_skill_mod(parser, mod_db, name, ty, *value, *flags, *keyword_flags, tags, src_id);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct MinionCount {
    total: f64,
    non_vaal: f64,
    permanent: f64,
}

fn publish_minion_counts(build: &Build, parser: &ModParser, ctx: &mut EvalContext, counts: &FxHashMap<String, MinionCount>) {
    let counted = counts.iter().filter(|(key, _)| !key.contains(':')).map(|(_, c)| c.total).sum();
    for (var, option) in [("MinionPresenceCount", "multiplierMinionsInPresence"), ("SummonedMinion", "multiplierSummonedMinion")] {
        if let Some(stat) = parser.named_multiplier(var) {
            ctx.set_stat_value(stat, config_number(build, option).unwrap_or(counted));
        }
    }
}

fn count_minions(
    build: &Build,
    skills: &SkillDatabase,
    scope: &SkillScope,
    mod_db: &ModDb,
    parser: &ModParser,
    eff: &GrantedEffectDef,
    counts: &mut FxHashMap<String, MinionCount>,
) {
    let raises_spectres = eff.is_minion() && eff.minion_list.is_empty() && eff.rule_id().starts_with("RaiseSpectre");
    let own_kinds = if raises_spectres { &build.spectres } else { &eff.minion_list };
    let added_kinds = scope.supports.iter().flat_map(|sup| &sup.eff.added_minions).map(|kind| (kind, false));
    for (kind, raises_spectres) in own_kinds.iter().map(|kind| (kind, raises_spectres)).chain(added_kinds) {
        let limit = if raises_spectres {
            Some("ActiveSpectreLimit")
        } else {
            let Some(def) = skills.minions.get(kind).filter(|def| !def.hostile && !def.mercenary) else { continue };
            def.limit.as_deref()
        };
        let (key, count) = match limit {
            Some(limit) => {
                let limit_stat = if limit == "ActiveGolemLimit" {
                    Some(parser.stats.active_golem_limit)
                } else {
                    parser.named_multiplier(limit)
                };
                let base = limit_stat.map_or(0.0, |stat| scope.sum(mod_db, ModType::Base, stat));
                let more = limit_stat
                    .into_iter()
                    .chain(parser.named_multiplier("ActiveMinionLimit"))
                    .map(|stat| scope.more(mod_db, stat))
                    .product::<f64>();
                (limit.to_string(), (base * more).floor())
            }
            None => (format!("{}:{kind}", eff.id), 1.0),
        };
        let entry = counts.entry(key).or_default();
        entry.total = entry.total.max(count);
        if !eff.has_skill_type("Vaal") {
            entry.non_vaal = entry.non_vaal.max(count);
        }
        if eff.has_base_flag("permanentMinion") {
            entry.permanent = entry.permanent.max(count);
        }
    }
}

const NEEDS_A_USABLE_SKILL: [&str; 11] = [
    "AttackedRecently",
    "CastSpellRecently",
    "UsedMinionSkillRecently",
    "HitRecently",
    "HitSpellRecently",
    "HaveTotem",
    "SummonedTotemRecently",
    "TotemsHitRecently",
    "TotemsSpellHitRecently",
    "DetonatedMinesRecently",
    "TriggeredTrapsRecently",
];

fn recent_use_conditions(
    game: Game,
    eff: &GrantedEffectDef,
    flags: ModFlags,
    [is_attack, is_spell]: [bool; 2],
    is_triggered: bool,
    gains_glory: bool,
    [hits, fake_hit]: [bool; 2],
) -> Vec<&'static str> {
    let mut out = Vec::new();
    let totem = flags.contains(ModFlags::TOTEM);
    let mine = flags.contains(ModFlags::MINE);
    let trap = flags.contains(ModFlags::TRAP);
    if !is_triggered && !totem && !mine && !trap {
        if is_attack {
            out.push("AttackedRecently");
        } else if is_spell {
            out.push("CastSpellRecently");
        }
        for (gained, name) in [
            (eff.has_skill_type("Movement"), "UsedMovementSkillRecently"),
            (eff.has_skill_type("Vaal"), "UsedVaalSkillRecently"),
            (gains_glory, "UsedGlorySkillInPast20Sec"),
        ] {
            if gained {
                out.push(name);
            }
        }
        let summons = match game {
            Game::Poe1 => {
                let lasts = eff.has_base_flag("permanentMinion") || eff.stats.iter().any(|stat| stat == "infinite_minion_duration");
                eff.has_base_flag("minion") && !lasts
            }
            Game::Poe2 => eff.is_minion() && eff.has_base_flag("duration"),
        };
        if summons {
            out.push("UsedMinionSkillRecently");
        }
    }
    for (ty, name) in [("Bear", "BearForm"), ("Wolf", "WolfForm"), ("Wyvern", "WyvernForm")] {
        if eff.has_skill_type(ty) {
            out.extend(["Shapeshifted", name]);
        }
    }
    if eff.has_skill_type("Bear") {
        out.push("BearSkill");
    }
    if eff.has_skill_type("Wolf") {
        out.push("WolfSkill");
    }
    if eff.has_skill_type("Wyvern") {
        out.push("WyvernSkill");
    }
    if hits && !fake_hit && !totem && !mine && !trap {
        out.push("HitRecently");
        if is_spell {
            out.push("HitSpellRecently");
        }
    }
    if totem {
        out.extend(["HaveTotem", "SummonedTotemRecently"]);
        if hits {
            out.push("TotemsHitRecently");
            if is_spell {
                out.push("TotemsSpellHitRecently");
            }
        }
    }
    if mine {
        out.push("DetonatedMinesRecently");
    }
    if trap {
        out.push("TriggeredTrapsRecently");
    }
    out
}

fn base_hit(sk: &SkillInput) -> [[f64; 2]; 5] {
    [
        [sk.base_phys_min, sk.base_phys_max],
        [sk.base_lightning_min, sk.base_lightning_max],
        [sk.base_cold_min, sk.base_cold_max],
        [sk.base_fire_min, sk.base_fire_max],
        [sk.base_chaos_min, sk.base_chaos_max],
    ]
}

fn apply_weapon_damage_to_spell(
    sk: &mut SkillInput,
    weapon: Option<LocalWeaponStats>,
    offhand: Option<LocalWeaponStats>,
    class_shares: [(ModFlags, f64); 2],
    parser: &ModParser,
    ctx: &EvalContext,
    mod_db: &ModDb,
) {
    for (class, share) in class_shares {
        let matching: Vec<LocalWeaponStats> =
            [weapon, offhand].into_iter().flatten().filter(|w| w.mod_flags.contains(class)).collect();
        let share = share / matching.len().max(1) as f64;
        let total = |amount: fn(&LocalWeaponStats) -> f64| (matching.iter().map(amount).sum::<f64>() * share).floor() * sk.damage_effectiveness;
        let added = [
            total(|w| w.phys_min),
            total(|w| w.phys_max),
            total(|w| w.lightning_min),
            total(|w| w.lightning_max),
            total(|w| w.cold_min),
            total(|w| w.cold_max),
            total(|w| w.fire_min),
            total(|w| w.fire_max),
            total(|w| w.chaos_min),
            total(|w| w.chaos_max),
        ];
        let bases = [
            &mut sk.base_phys_min,
            &mut sk.base_phys_max,
            &mut sk.base_lightning_min,
            &mut sk.base_lightning_max,
            &mut sk.base_cold_min,
            &mut sk.base_cold_max,
            &mut sk.base_fire_min,
            &mut sk.base_fire_max,
            &mut sk.base_chaos_min,
            &mut sk.base_chaos_max,
        ];
        for (base, extra) in bases.into_iter().zip(added) {
            *base += extra;
        }
        for (listed, extra) in sk.blade_added.iter_mut().flatten().zip(added) {
            *listed += extra / sk.damage_effectiveness.max(1e-9);
        }
    }
    let Some(main) = weapon else {
        return;
    };
    let store = mod_db.overlay(&[]);
    let battlemage = if store.flag(parser.stats.battlemage, ctx) { 1.0 } else { 0.0 };
    let spellblade = store
        .override_val(parser.stats.spellblade_pct, ctx, &mut NoopBreakdown)
        .filter(|_| main.mod_flags.contains(ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE))
        .map_or(0.0, |pct| pct / 100.0 * if offhand.is_some() { 0.6 } else { 1.0 });
    for (index, (w, share)) in [(Some(main), battlemage), (Some(main), spellblade), (offhand, spellblade)].into_iter().enumerate() {
        let Some(w) = w else { continue };
        let effectiveness = sk.damage_effectiveness;
        let added = |amount: f64| (amount * share).floor() * effectiveness;
        sk.energy_blade_shares[index] = share;
        let of_blade = [
            [w.phys_min, w.phys_max],
            [w.lightning_min, w.lightning_max],
            [w.cold_min, w.cold_max],
            [w.fire_min, w.fire_max],
            [w.chaos_min, w.chaos_max],
        ];
        for (added, own) in sk.blade_added.iter_mut().flatten().zip(of_blade.into_iter().flatten()) {
            *added += (own * share).floor();
        }
        sk.base_phys_min += added(w.phys_min);
        sk.base_phys_max += added(w.phys_max);
        sk.base_fire_min += added(w.fire_min);
        sk.base_fire_max += added(w.fire_max);
        sk.base_cold_min += added(w.cold_min);
        sk.base_cold_max += added(w.cold_max);
        sk.base_lightning_min += added(w.lightning_min);
        sk.base_lightning_max += added(w.lightning_max);
        sk.base_chaos_min += added(w.chaos_min);
        sk.base_chaos_max += added(w.chaos_max);
    }
}

struct Explosion {
    percent: [f64; 5],
    chance: f64,
}

impl Explosion {
    fn new(
        store: &redux_mods::LayeredModStore,
        s: &redux_mods::WellKnownStats,
        ctx: &EvalContext,
        part: u32,
        gem_index: usize,
    ) -> Self {
        let mut found: Vec<(usize, (u32, usize), f64, f64)> = Vec::new();
        for kind in 0..s.explode.len() {
            let mut amounts = Vec::new();
            store.for_each_matching(s.explode[kind], ModType::Base, ctx, |amount, source| amounts.push((amount, source)));
            let mut chances = Vec::new();
            store.for_each_matching(s.explode_chance[kind], ModType::Base, ctx, |chance, _| chances.push(chance / 100.0));
            let is_item = |source: u32| (100_000..200_000).contains(&source);
            for (nth, ((amount, source), chance)) in amounts.iter().copied().zip(chances).enumerate() {
                let copy = if is_item(source) { 0 } else { amounts[..nth].iter().filter(|(_, other)| *other == source).count() };
                found.push((kind, (source, copy), amount, chance));
            }
        }
        let mut sources: Vec<(u32, usize)> = found.iter().map(|&(_, source, ..)| source).collect();
        sources.sort_unstable();
        sources.dedup();
        sources.sort_by_key(|(source, _)| (100_000..200_000).contains(source));
        let own_source = sources.get(gem_index).copied();
        let mut explosion = Self { percent: [0.0; 5], chance: 0.0 };
        for (kind, source, amount, chance) in found {
            let average = part >= 3;
            if !average && Some(source) != own_source {
                continue;
            }
            let amount = if average { amount * chance } else { amount };
            match kind {
                0..5 => explosion.percent[kind] += amount,
                _ => explosion.percent[1..4].iter_mut().for_each(|percent| *percent += amount / 3.0),
            }
            explosion.chance = 1.0 - (1.0 - explosion.chance) * (1.0 - chance);
        }
        explosion
    }
}

#[cfg(test)]
mod curse_tests {
    use super::curse_priority;

    #[test]
    fn a_later_gem_ranks_higher_in_a_granted_group_too() {
        let group = redux_core::SocketGroup { source: Some("Tree:1".into()), ..Default::default() };
        assert_eq!(curse_priority("Despair", &group, 2, false), curse_priority("Despair", &group, 0, false) + 200);
    }
}

#[cfg(test)]
mod tests {
    use super::{finalize_weapon, EmpoweringWarcry, LocalWeaponAccum};
    use redux_core::{Game, Item};
    use redux_data::ItemBaseDef;

    #[test]
    fn weapon_damage_is_scaled_before_quality() {
        let base = ItemBaseDef { phys_min: Some(74.0), phys_max: Some(155.0), attack_rate: Some(1.3), ..Default::default() };
        let item = Item { quality: 20, ..Default::default() };
        let rolled = LocalWeaponAccum { phys_max: 70.0, phys_inc: 165.0, ..Default::default() };
        assert_eq!(finalize_weapon(Game::Poe1, &item, Some(&base), &rolled).phys_max, 716.0);
    }

    #[test]
    fn a_buff_shortens_the_cooldown_of_a_warcry_that_other_skills_use() {
        let warcry = EmpoweringWarcry { cooldown: 8.0, recovery_inc: Some(0.0), ..Default::default() };
        assert_eq!((warcry.cooldown_with(0.0), warcry.cooldown_with(60.0)), (8.0, 5.0));
        let counted = EmpoweringWarcry { cooldown: 5.0, recovery_inc: Some(60.0), recovery_from_buffs: 60.0, ..warcry };
        assert_eq!(counted.cooldown_with(60.0), 5.0);
        let fixed = EmpoweringWarcry { recovery_inc: None, ..warcry };
        assert_eq!(fixed.cooldown_with(60.0), 8.0);
        let ticks = EmpoweringWarcry { whole_ticks: true, ..warcry };
        assert!((ticks.cooldown_with(60.0) - 5.016).abs() < 1e-9);
    }
}
