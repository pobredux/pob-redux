use crate::gem_level::{highest_level_at, GemRank, GemRanker, WeaponSetContext};
use rustc_hash::FxHashMap;
use redux_core::{Build, Game, Item};
use redux_data::{
    mapped_value, ActorLevel, GrantedEffectDef, ItemBaseDef, SkillDatabase, SkillLevelDef, SkillModMapping, SkillModTag,
};
use redux_mods::{
    normalize_numbers, EvalContext, KeywordFlags, ModDb, ModFlags, ModParser, ModTag, ModType,
    Modifier, NoopBreakdown, StatId,
};
use smallvec::SmallVec;

use crate::skill_scope::{accepted_supports, scale_buff_value, set_skill_identity, SkillScope};
use crate::env::{DotRule, FakeHitAilment, HitCadence, OffHandWeapon, PoisonPile, ProjectileRule, RepeatStrikes, SkillTicks};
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

fn grants_flag(build: &Build, skills: &SkillDatabase, group: &redux_core::SocketGroup, flag: &str) -> bool {
    group.gems.iter().filter(|gem| gem.enabled).any(|gem| {
        buff_effects(build.game, skills, gem).any(|eff| {
            let (stats, _) = skills.eval_skill_stats(build.game, eff, gem.level, gem.quality, build.level);
            let mut mapped = stats.keys().filter_map(|stat| skills.stat_mappings(eff, stat)).flatten();
            eff.base_mod_flags.iter().any(|name| name == flag)
                || mapped.any(|mapping| matches!(mapping, SkillModMapping::Flag { name, .. } if name == flag))
        })
    })
}

fn own_skill_gems(skills: &SkillDatabase, group: &redux_core::SocketGroup) -> usize {
    let minion_uses_the_rest = group
        .gems
        .first()
        .and_then(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
        .is_some_and(|eff| eff.minion_uses_socketed_skills);
    if minion_uses_the_rest { 1 } else { group.gems.len() }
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
        let mult = (1.0 + acc.phys_inc / 100.0).max(0.0) * (1.0 + phys_qual / 100.0);
        ((lo * mult).round(), (hi * mult).round())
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
    pub empowers: f64,
    pub cooldown: f64,
    pub cast_time: f64,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PactKind {
    Beidat,
    Ktash,
    Lycia,
}

impl PactKind {
    fn of(eff: &GrantedEffectDef) -> Option<Self> {
        match eff.name.as_str() {
            "Pact of Beidat" => Some(Self::Beidat),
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
            Self::Ktash => is("Vaal") && (is("Damage") || is("DamageOverTime")),
            Self::Lycia => !is("Vaal") && is("Channel") && !["SummonsTotem", "Trapped", "RemoteMined"].iter().any(|t| is(t)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Unleash {
    pub repeats: f64,
    pub cast_time: f64,
    pub cooldown: f64,
    pub cooldown_per_cast_time: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Pact {
    pub kind: PactKind,
    pub damage_more: f64,
    pub empowers: f64,
    pub cooldown: f64,
    pub base_cast_rate: f64,
    pub cast_speed_inc: f64,
    pub cast_speed_more: f64,
    pub stored_uses: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ExposureSource {
    pub magnitude: [f64; 3],
    pub effect_inc: [f64; 3],
}

#[derive(Clone, Debug, Default)]
pub struct ReservationSummary {
    pub guard_skill_used: bool,
    pub has_totem: bool,
    pub cloak_mana_spent: Option<(StatId, f64)>,
    pub life_reserved_pct: f64,
    pub life_reserved_flat: f64,
    pub mana_reserved_pct: f64,
    pub mana_reserved_flat: f64,
    pub has_petrified_blood: bool,
    pub has_pride: bool,
    pub exerting_warcry_count: u32,
    pub exerting_warcries: Vec<ExertingWarcry>,
    pub infernal_cry: EmpoweringWarcry,
    pub whispers_of_the_damned: EmpoweringWarcry,
    pub pacts: Vec<Pact>,
    pub aura_herald_count: u32,
    pub herald_count: u32,
    pub exposures: Vec<ExposureSource>,
    pub config_exposure_effect: [f64; 3],
    pub self_chill: Option<f64>,
    pub enemy_chill: f64,
    pub barrage: Option<Barrage>,
    pub unleash: Option<Unleash>,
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
    let mut curse_limit =
        (1.0 + store0.sum(ModType::Base, s.curse_limit, ctx, &mut NoopBreakdown)).max(1.0) as usize;
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let l = line.text.trim().to_ascii_lowercase();
            if l.contains("curse limit is equal to your maximum power charges") {
                let max_charges = 3.0 + store0.sum(ModType::Base, s.power_charges_max, ctx, &mut NoopBreakdown);
                curse_limit = match build.game {
                    Game::Poe1 => max_charges.max(0.0) as usize,
                    Game::Poe2 => curse_limit.max(4),
                };
            } else if l.contains("additional curse") && !l.contains("you can apply") {
                curse_limit += 1;
            }
        }
    }
    let mut curses_applied = 0usize;
    let mut chilling_skills: Vec<(EvalContext, f64, f64)> = Vec::new();
    let mut minion_counts: FxHashMap<String, (f64, f64)> = FxHashMap::default();
    let mut applied_skills: rustc_hash::FxHashSet<&str> = rustc_hash::FxHashSet::default();
    let warcry_power = config_number(build, "multiplierWarcryPower").unwrap_or_else(|| {
        let boss = if enemy_is_boss { 20.0 } else { 0.0 };
        let base = boss + store0.sum(ModType::Base, s.warcry_power, ctx, &mut NoopBreakdown);
        let inc = store0.sum(ModType::Inc, s.warcry_power, ctx, &mut NoopBreakdown);
        base * (1.0 + inc / 100.0)
    });
    let warcry_power = if store0.flag(s.warcry_infinite_power, ctx) { 999_999.0 } else { warcry_power };
    let unreserved = unreserved_skills(build);
    let warcry_always = config_choice(build, "warcryMode") == Some("MAX");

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
        .any(|eff| eff.id == "VaalSmite");
    let linked_groups: Vec<_> = skill_set
        .groups
        .iter()
        .map(|grp| with_slot_supports(build, skills, &skill_set.groups, grp).filter(|_| build.game == Game::Poe1))
        .collect();
    let curse_slots = curses_within_limit(build, skills, &skill_set.groups, &linked_groups, curse_limit);
    let mark_slot = strongest_mark(build, skills, &skill_set.groups);
    for (g_idx, grp) in skill_set.groups.iter().enumerate() {
        if !grp.enabled {
            continue;
        }
        let grp = linked_groups[g_idx].as_ref().unwrap_or(grp);
        let ranker = GemRanker {
            build,
            skills,
            parser,
            group: grp,
            home: other_sets.iter().find(|other| other.weapon_set == build.group_weapon_set(Some(grp))),
        };
        let inactive_swap = grp.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, active_ws));
        if inactive_swap && build.game == Game::Poe1 {
            continue;
        }
        if grants_flag(build, skills, grp, "Condition:CanGainRage") {
            mod_db.add(Modifier::new(parser.stats.can_gain_rage, ModType::Flag, 1.0).with_source(350_000));
        }
        if grants_flag(build, skills, grp, "Condition:CanWither") {
            mod_db.add(Modifier::new(s.can_wither, ModType::Flag, 1.0).with_source(300_000 + (g_idx as u32) * 100));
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
        let applied_effects = grp
            .gems
            .iter()
            .enumerate()
            .filter(|(_, gem)| gem.enabled)
            .flat_map(|(gem_idx, gem)| buff_effects(build.game, skills, gem).map(move |eff| (gem_idx, gem, eff)))
            .filter(|(gem_idx, _, eff)| *gem_idx < own_skills || eff.is_curse() || eff.is_mark());
        for (gem_idx, gem, eff) in applied_effects {
            if eff.support && build.game == Game::Poe2 {
                let summons = skills
                    .granted_effects(&gem.gem_id, None, &eff.id)
                    .filter(|granted| !granted.support && !granted.minion_list.is_empty());
                for granted in summons {
                    let rank = ranker.supported_rank(gem, granted, ctx, mod_db);
                    let scope = SkillScope::new(&ranker, gem, granted, rank, ctx, mod_db);
                    count_minions(build, skills, &scope, mod_db, parser, granted, &mut minion_counts);
                }
            }
            if eff.support {
                continue;
            }
            if eff.id == "PetrifiedBlood" {
                res.has_petrified_blood = true;
            }
            if let Some(id) = parser.cond_id("AffectedByApproachingFlames").filter(|_| eff.id == "ApproachingFlames") {
                ctx.set_condition(id, true);
            }
            if eff.id == "Pride" {
                res.has_pride = true;
                ctx.set_condition(parser.conds.affected_by_pride, true);
            }
            if let Some(id) = parser
                .cond_id(&format!("AffectedBy{}", eff.name.replace(' ', "")))
                .filter(|_| eff.is_herald() || eff.name == "Haste")
            {
                ctx.set_condition(id, true);
            }
            match eff.id.as_str() {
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
            if eff.is_mark() {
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
                || scope
                    .supports
                    .iter()
                    .any(|sup| matches!(sup.eff.id.as_str(), "SupportArrogance" | "SupportBloodMagic"));
            let reservation = ReservationCost::new(&scope, mod_db, &s, slot_res_eff, group_res_mult);
            if build.game == Game::Poe1 && eff.is_herald() {
                let base = lvl_row.as_ref().and_then(|l| l.mana_reservation_percent).unwrap_or(0.0);
                let reserved = if reserves_life { 0.0 } else { reservation.mana(base * 100.0) / 100.0 };
                scope.ctx.set_stat_value(s.mana_reserved_pct, reserved.floor());
            }
            if build.game == Game::Poe1 && eff.has_skill_type("Warcry") {
                res.exerting_warcries
                    .extend(exerting_warcry(skills, &scope, mod_db, parser, eff, &stat_vals, lvl_row.as_ref()));
            }
            let aura_on_self = !scope
                .supports
                .iter()
                .any(|sup| matches!(sup.eff.id.as_str(), "SupportGenerosity" | "SupportAwakenedGenerosity"));
            let affects_player = aura_on_self && !scope.has_skill_type(eff, "AuraAffectsEnemies");
            let counts = eff.is_herald() || (scope.has_skill_type(eff, "Aura") && affects_player);
            if counts && counted_auras.insert(eff.name.clone()) {
                res.aura_herald_count += 1;
            }
            let shares_warcry_buffs = !scope.supports.iter().any(|sup| sup.eff.id == "SupportAutoexertion")
                && !mod_db.overlay(&[]).flag(s.cannot_gain_warcry_buffs, ctx);
            if build.game == Game::Poe1 {
                count_minions(build, skills, &scope, mod_db, parser, eff, &mut minion_counts);
                if let Some(def) = crate::minion::raised_spectre(build, skills, gem, eff) {
                    for buff in def.player_buffs.iter().chain(&def.minion_buffs) {
                        if let SkillModMapping::Mod { name, ty, value: Some(v), flags, keyword_flags, tags, .. } = buff {
                            push_skill_mod(parser, mod_db, name, ty, *v, *flags, *keyword_flags, tags, 390_006);
                        }
                    }
                }
                for (var, vaal_included) in [("SummonedMinion", true), ("NonVaalSummonedMinion", false)] {
                    if let Some(stat) = parser.named_multiplier(var) {
                        let counted = minion_counts.values().map(|c| if vaal_included { c.0 } else { c.1 });
                        let summoned = config_number(build, &format!("multiplier{var}"));
                        let total = summoned.filter(|n| *n != 0.0).unwrap_or_else(|| counted.sum());
                        ctx.set_stat_value(stat, total);
                        if let Some(only) = parser.cond_id("OnlyMinion").filter(|_| vaal_included) {
                            ctx.set_condition(only, total == 1.0);
                        }
                    }
                }
                for (limit, (count, _)) in &minion_counts {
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
                if eff.minion_list.iter().any(limited) || eff.id.starts_with("RaiseSpectre") {
                    count_minions(build, skills, &scope, mod_db, parser, eff, &mut minion_counts);
                    if mod_db.overlay(&[]).flag(s.umbral_well, ctx) {
                        apply_umbral_well(parser, mod_db, &scope, gem, eff);
                    }
                }
                if let Some(stat) = parser.named_multiplier("MinionPresenceCount") {
                    let counted = minion_counts.iter().filter(|(key, _)| !key.contains(':')).map(|(_, c)| c.0).sum();
                    ctx.set_stat_value(stat, config_number(build, "multiplierMinionsInPresence").unwrap_or(counted));
                }
            }
            let magnitude = scope.magnitude(mod_db, parser);
            let aura_scale = magnitude
                * scope.effect(
                    mod_db,
                    &[s.aura_effect, s.aura_effect_on_self, s.own_aura_effect_on_self, s.buff_effect, s.buff_effect_on_self],
                );
            let aura_debuff_scale = magnitude
                * scope.effect(
                    mod_db,
                    &[s.aura_effect, s.buff_effect, s.debuff_effect, s.aura_effect_on_enemies],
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
            res.has_totem |= eff.has_skill_type("Totem")
                || eff.has_base_flag("totem")
                || scope.supports.iter().any(|sup| is_totem_support(sup.eff));
            if build.game == Game::Poe2 {
                collect_exposure(&mut res, skills, &scope, mod_db, eff, &stat_vals, parser, gem);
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
                res.pacts.push(Pact {
                    kind,
                    damage_more: find("pact_skill_damage_+%_final") + find("pact_skill_grant_damage_+%_final"),
                    empowers: if config_choice(build, "pactMode") == Some("MAX") {
                        f64::INFINITY
                    } else {
                        find("skill_empowers_next_x_spells_cast")
                    },
                    cooldown,
                    base_cast_rate: 1.0 / eff.cast_time.max(0.05),
                    cast_speed_inc: scope.sum(mod_db, ModType::Inc, s.speed),
                    cast_speed_more: scope.more(mod_db, s.speed),
                    stored_uses: level.and_then(|l| l.stored_uses).unwrap_or(1.0)
                        + scope.sum(mod_db, ModType::Base, s.additional_cooldown_uses),
                });
            }
            if eff.id == "UnleashPlayer" && res.unleash.is_none() && config_checked(build, "useStaffUnleash") {
                let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
                let cooldown = lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0) / recovery;
                res.unleash = Some(Unleash {
                    repeats: scope.sum(mod_db, ModType::Base, s.unleash_repeats),
                    cast_time: eff.cast_time / scope.effect(mod_db, &[s.speed]).max(0.05),
                    cooldown: (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE,
                    cooldown_per_cast_time: scope.sum(mod_db, ModType::Base, s.unleash_cast_time_cooldown)
                        / 100.0
                        / recovery,
                });
            }
            if eff.id == "BarragePlayer" && res.barrage.is_none() {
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
            let empowering = match eff.id.as_str() {
                "InfernalCryPlayer" => {
                    Some((&mut res.infernal_cry, "infernal_cry_exerted_attack_all_damage_%_to_gain_as_fire_%"))
                }
                "WhispersOfTheDamnedPlayer" => {
                    Some((&mut res.whispers_of_the_damned, "dark_whispers_cry_gain_all_damage_%_as_chaos"))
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
            if build.game == Game::Poe1
                && scope.has_skill_type(eff, "HasReservation")
                && !unreserved.iter().any(|(name, as_aura)| {
                    eff.name.eq_ignore_ascii_case(name) && (!as_aura || scope.has_skill_type(eff, "Aura"))
                })
                && !scope.has_skill_type(eff, "ReservationBecomesCost")
                && !scope.supports.iter().any(|sup| {
                    matches!(sup.eff.id.as_str(), "SupportEternalBlessing" | "SupportGuardiansBlessing") && eff.is_aura()
                })
            {
                if let Some(row) = lvl_row.as_ref() {
                    let forced_pct =
                        stat_vals.get("active_skill_always_reserves_unmodifiable_X%_of_mana").copied().unwrap_or(0.0);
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
                    res.mana_reserved_pct += forced_pct;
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
                }
            }
            if build.game == Game::Poe1 {
                let bots = eff.id == "SummonSkitterbots";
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
                if scope.supports.iter().any(|sup| sup.eff.id == "SupportCombustion")
                    && ctx.condition(parser.conds.enemy_ignited)
                    && !std::mem::replace(&mut combustion_applied, true)
                {
                    mod_db.add(Modifier::new(s.enemy_fire_resist, ModType::Base, -10.0).with_source(390_004));
                }
                let configured = config_number(build, "conditionEnemyChilledEffect").unwrap_or(0.0) > 0.0;
                if (guaranteed_chill || configured) && scope.supports.iter().any(|sup| sup.eff.id == "SupportBonechill") {
                    mod_db.add(Modifier::new(s.chill_cold_taken, ModType::Flag, 1.0).with_source(390_003));
                }
            }
            if eff.id == "SummonSkitterbots" {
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
                    }
                    if mod_db.overlay(&[]).flag(s.scorching_skitterbot, ctx) {
                        let inc = bot_effect + scope.sum(&ModDb::default(), ModType::Inc, s.enemy_scorch_effect);
                        mod_db.add(
                            Modifier::new(s.scorch_override, ModType::Base, 10.0 * (1.0 + inc / 100.0)).with_source(390_002),
                        );
                        ctx.set_condition(parser.conds.enemy_scorched, true);
                    }
                    mod_db.add(
                        Modifier::new(s.shock_override, ModType::Base, 15.0 * (1.0 + inc / 100.0)).with_source(390_001),
                    );
                }
            }
            let src_id = 300_000 + (g_idx as u32) * 100 + gem_idx as u32;
            let extra_scopes: Vec<SkillScope> = skills
                .granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id)
                .filter(|extra| extra.id != eff.id && !extra.support && !eff.has_skill_type("Vaal"))
                .map(|extra| {
                    SkillScope::new(&ranker, gem, extra, ranker.supported_rank(gem, extra, ctx, mod_db), ctx, mod_db)
                })
                .collect();
            let supports = std::iter::once(&scope).chain(&extra_scopes).flat_map(|scope| &scope.supports);
            for (idx, sup) in supports.enumerate() {
                if !applied_skills.insert(sup.eff.id.as_str()) {
                    continue;
                }
                let (sup_stats, _) = skills.eval_skill_stats(
                    build.game,
                    sup.eff,
                    sup.rank.level,
                    sup.rank.quality,
                    build.level,
                );
                for (stat_name, val) in sup_stats {
                    if stat_name == "support_loyalty_parent_damage_takes_%_from_companion_life" {
                        let redirect = s.ally_redirects[redux_mods::Ally::Companion as usize];
                        mod_db.add(Modifier::new(redirect, ModType::Base, val).with_source(src_id));
                    }
                    for m in skills.stat_mappings(sup.eff, &stat_name).unwrap_or(&[]) {
                        let lacks_shield = eff.has_skill_type("RequiresShield")
                            && parser.cond_id("UsingShield").is_some_and(|c| !ctx.condition(c));
                        if !lacks_shield && matches!(m, SkillModMapping::Flag { name, .. } if name == "Condition:Crushed") {
                            mod_db.add(Modifier::new(s.enemy_crushed, ModType::Flag, 1.0).with_source(350_000));
                        }
                        if let SkillModMapping::Flag { name, global_effect: Some(ge_type), tags } = m {
                            if ge_type == "Buff" {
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
                            div,
                            mult,
                            tags,
                            ..
                        } = m
                        else {
                            continue;
                        };
                        if ge_type == "Debuff" {
                            let enemy_ready = tags.iter().all(|tag| match tag {
                                SkillModTag::Condition { var, neg } => parser
                                    .cond_id(&format!("Enemy{var}"))
                                    .is_some_and(|cond| ctx.condition(cond) != *neg),
                                _ => false,
                            });
                            if enemy_ready {
                                let value = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                                let target = format!("Enemy:{name}");
                                push_skill_mod(parser, mod_db, &target, ty, value, *flags, *keyword_flags, &[], 350_000);
                            }
                            continue;
                        }
                        if ge_type == "AuraDebuff" && build.game == Game::Poe2 {
                            let scale = scope.effect(mod_db, &[s.aura_effect, s.buff_effect, s.debuff_effect]);
                            let value = scale_buff_value(name, value.unwrap_or(val) * (*mult) / (*div).max(1e-9), scale);
                            let target = format!("Enemy:{name}");
                            push_skill_mod(parser, mod_db, &target, ty, value, *flags, *keyword_flags, tags, 350_000);
                            continue;
                        }
                        if ge_type != "Buff" {
                            continue;
                        }
                        let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                        let scale = mod_db_effect(mod_db, ctx, &[s.buff_effect_on_self, s.buff_effect]);
                        let scaled = scale_buff_value(name, base_v, scale);
                        push_skill_mod(
                            parser,
                            mod_db,
                            name,
                            ty,
                            scaled,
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
            if !applied_skills.insert(eff.id.as_str()) {
                continue;
            }

            if eff.is_curse() || eff.is_mark() {
                let is_mark = eff.is_mark();
                if let Some(cond) = parser.cond_id(&format!("SelfCast{}", eff.name.replace(' ', ""))) {
                    let passive = ["Triggered", "Aura"]
                        .iter()
                        .any(|t| eff.has_skill_type(t) || scope.supports.iter().any(|sup| sup.eff.add_skill_types.iter().any(|a| a == t)));
                    ctx.set_condition(cond, !passive);
                }
                if curse_slot.is_none() && (build.game == Game::Poe1 || !is_mark) {
                    continue;
                }
                let buff_only = build.game == Game::Poe2 && is_mark && mark_slot != Some((g_idx, gem_idx));
                let mut applied_any = false;
                let scale = magnitude
                    * scope.effect(mod_db, &[s.curse_effect])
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
                                Game::Poe1 => scale_buff_value(name, base_v, scale),
                                Game::Poe2 => (base_v * scale).round(),
                            };
                            let s = parser.stats;
                            let target = match name.as_str() {
                                "FireResist" => Some((s.enemy_fire_resist, ModType::Base)),
                                "ColdResist" => Some((s.enemy_cold_resist, ModType::Base)),
                                "LightningResist" => Some((s.enemy_lightning_resist, ModType::Base)),
                                "ChaosResist" => Some((s.enemy_chaos_resist, ModType::Base)),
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
                                "DamageTaken" if eff.id == "WolfPounceMarkPlayer" => {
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
                                    applied_any = true;
                                    None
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
                    Game::Poe1 => true,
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
            } else if eff.id == "ArchmagePlayer" && eff.local_stat_map.is_empty() {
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
            if eff.id == "SorceryWardPlayer" {
                let pct = stat_vals
                    .get("aegis_unique_shield_max_value_from_%_armour_evasion")
                    .copied()
                    .unwrap_or(30.0);
                mod_db.add(
                    Modifier::new(parser.stats.sorcery_ward_pct, ModType::Override, pct)
                        .with_source(src_id),
                );
            }
            if GUARD_SKILLS.contains(&eff.id.as_str()) && !eff.has_skill_type("Vaal") && std::mem::replace(&mut res.guard_skill_used, true) {
                continue;
            }
            if eff.id == "ArcaneCloak" {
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
            if matches!(eff.id.as_str(), "MoltenShell" | "VaalMoltenShell") {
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
                        .with_tag(ModTag::PercentStat {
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
            if matches!(eff.id.as_str(), "Steelskin" | "QuickGuard") {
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
            }

            if eff.id == "ArchonOfChayulaPlayer" {
                if !config_checked(build, "archonOfChayulaActive") {
                    continue;
                }
                let more_v = 20.0 + (0.25 * gem.quality as f64).trunc();
                mod_db.add(Modifier::new(parser.stats.phys_damage, ModType::More, more_v).with_source(src_id));
                mod_db.add(Modifier::new(parser.stats.chaos_damage, ModType::More, more_v).with_source(src_id));
                continue;
            }
            if eff.id == "IntoTheBreachPlayer" {
                let base_gain = stat_vals.get("breach_flame_chaos_addition_%").copied().unwrap_or(7.0);
                let doubled = if mod_db.overlay(&[]).flag(parser.stats.breach_effect_doubled, ctx) { 2.0 } else { 1.0 };
                let stacks = config_number(build, "purpleFlameStacks").unwrap_or(10.0).min(10.0);
                let rem_mult = scope.effect(mod_db, &[s.remnant_effect]).max(0.0);
                let total_gain = (base_gain * rem_mult * doubled).floor() * stacks;
                if total_gain > 0.0 {
                    mod_db.add(
                        Modifier::new(parser.stats.all_as_extra_chaos, ModType::Base, total_gain)
                            .with_source(src_id),
                    );
                }
                continue;
            }
            if eff.id == "Pride" {
                let key = if pride_max_effect {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%_max"
                } else {
                    "physical_damage_aura_nearby_enemies_physical_damage_taken_+%"
                };
                if let Some(&v) = stat_vals.get(key) {
                    let p_scale = scope.effect(
                        mod_db,
                        &[s.aura_effect, s.buff_effect, s.aura_effect_on_enemies, s.pride_aura_effect],
                    );
                    mod_db.add(
                        Modifier::new(parser.stats.enemy_phys_taken, ModType::More, scale_buff_value("", v, p_scale))
                            .with_source(src_id),
                    );
                }
                continue;
            }
            let has_data = |wanted: &str| has_skill_data(eff, wanted);
            let buffs_minions = has_data("buffMinions") || has_data("buffAllies");
            let offering = eff.has_skill_type("Offering");
            let buffs_player = !has_data("buffNotPlayer")
                || (offering && mod_db.overlay(&[]).flag(s.offerings_affect_player, ctx));
            let buff_scale = if offering {
                magnitude * scope.effect(mod_db, &[s.buff_effect, s.buff_effect_on_self, s.offering_effect_on_player])
            } else {
                buff_scale
            };
            let minion_on_self = |stats: &[StatId]| -> f64 {
                mod_db
                    .minion_mods()
                    .iter()
                    .filter_map(|m| m.settle(ctx))
                    .filter(|m| m.ty == ModType::Inc && stats.contains(&m.stat) && m.applies(&scope.ctx))
                    .map(|m| m.value / 100.0)
                    .sum()
            };
            let on_minion = |inc: f64, stats: &[StatId]| {
                let more: f64 = stats.iter().map(|&stat| scope.more(mod_db, stat)).product();
                magnitude * (scope.effect(mod_db, stats) / more + inc) * more
            };
            let minion_buff_scale = on_minion(minion_on_self(&[s.buff_effect_on_self]), &[s.buff_effect]);
            let minion_aura_scale = on_minion(
                minion_on_self(&[s.buff_effect_on_self, s.aura_effect_on_self]),
                &[s.aura_effect, s.buff_effect],
            );
            let mut is_buff_aura = false;
            for (stat_name, &val) in &stat_vals {
                let Some(mappings) = skills.stat_mappings(eff, stat_name) else {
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
                            global_effect: Some(ge_type),
                            div,
                            mult,
                            tags,
                            ..
                        } if matches!(ge_type.as_str(), "Aura" | "Buff" | "AuraDebuff" | "Debuff" | "Warcry")
                            || (ge_type == "Guard" && name.ends_with("DamageTaken")) =>
                        {
                            is_buff_aura |= ge_type == "Aura";
                            let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                            let minion_scale = match ge_type.as_str() {
                                "Aura" if eff.id == "Smite" && vaal_smite => continue,
                                "Aura" => Some(minion_aura_scale),
                                "Buff" if buffs_minions => Some(minion_buff_scale),
                                "Warcry" => Some(
                                    minion_buff_scale
                                        * warcry_scale(&scope, mod_db, parser, tags, (warcry_power, warcry_always), &stat_vals, lvl_row.as_ref()),
                                ),
                                _ => None,
                            };
                            if let Some(scale) = minion_scale {
                                let scaled = scale_buff_value(if ty == "BASE" { name } else { "" }, base_v, scale);
                                let mut shared = ModDb::default();
                                push_skill_mod(parser, &mut shared, name, ty, scaled, *flags, *keyword_flags, tags, src_id);
                                mod_db.extend(shared.into_modifiers().into_iter().map(Modifier::on_minion));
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
                                if stacks == 0.0 {
                                    continue;
                                }
                                let cap = tags.iter().find_map(|t| match t {
                                    SkillModTag::TotalLimit(limit) => Some(*limit),
                                    _ => None,
                                });
                                let scaled = scale_buff_value(name, base_v, scale * stacks).min(cap.unwrap_or(f64::INFINITY));
                                let s = parser.stats;
                                let mty = if ty == "MORE" { ModType::More } else { ModType::Inc };
                                match name.as_str() {
                                    "PhysicalDamageTaken" => mod_db.add(
                                        Modifier::new(s.enemy_phys_taken, mty, scaled)
                                            .with_flags(ModFlags::from_bits_truncate(*flags) & ModFlags::HIT, KeywordFlags::empty())
                                            .with_source(src_id),
                                    ),
                                    "Damage" => mod_db.add(Modifier::new(s.enemy_damage, mty, scaled).with_source(src_id)),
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
                                    "Aura" => aura_scale,
                                    "Warcry" => {
                                        buff_scale
                                            * warcry_scale(&scope, mod_db, parser, tags, (warcry_power, warcry_always), &stat_vals, lvl_row.as_ref())
                                    }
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
                                let scaled = scale_buff_value(if ty == "BASE" { name } else { "" }, base_v, scale) * consumed_scale;
                                push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, &tags, src_id);
                            }
                        }
                        SkillModMapping::Flag {
                            name,
                            global_effect: Some(ge_type),
                            ..
                        } if (ge_type == "Aura" && aura_on_self) || ge_type == "Buff" => {
                            push_skill_mod(parser, mod_db, name, "FLAG", 1.0, 0, 0, &[], src_id);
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
                let granted: Vec<Modifier> =
                    mod_db.aura_grants().iter().filter_map(|m| m.settle(&scope.ctx)).collect();
                for m in granted {
                    let scaled = |scale: f64| Modifier { value: scale_buff_value("", m.value, scale), ..m.clone() };
                    mod_db.add(scaled(minion_aura_scale).on_minion());
                    if aura_on_self {
                        mod_db.add(scaled(aura_scale));
                    }
                }
            }
            let paired_add_id = skills
                .gems_by_id
                .get(&gem.gem_id)
                .and_then(|g| g.additional_granted_effect_id.as_deref())
                .or(match eff.id.as_str() {
                    "WarBannerReservationPlayer" => Some("WarBannerPlayer"),
                    "DreadBannerReservationPlayer" => Some("DreadBannerPlayer"),
                    "DefianceBannerReservationPlayer" => Some("DefianceBannerPlayer"),
                    _ => None,
                });
            if let Some(add_id) = paired_add_id {
                if let Some(add_eff) = skills.effects.get(add_id) {
                    if !add_eff.support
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
                                    if ge_type == "Aura" || ge_type == "Buff" {
                                        let base_v = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
                                        let scale = if ge_type == "Aura" { aura_scale } else { buff_scale };
                                        let scaled = scale_buff_value(name, base_v, scale);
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
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if build.game == Game::Poe1 {
        apply_curses_on_player(build, skills, parser, ctx, mod_db);
        for (skill_ctx, inc, more) in &chilling_skills {
            let store = mod_db.overlay(&[]);
            let inc = inc + store.sum(ModType::Inc, s.enemy_chill_effect, skill_ctx, &mut NoopBreakdown);
            let more = more * store.more(s.enemy_chill_effect, skill_ctx, &mut NoopBreakdown);
            res.enemy_chill = res.enemy_chill.max(10.0 * (1.0 + inc / 100.0) * more);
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
    if ash > 0.0 {
        mod_db.add(Modifier::new(s.enemy_fire_taken, ModType::Inc, ash.min(20.0)).with_source(390_005));
    }
    res
}

fn curses_on_player(build: &Build, skills: &SkillDatabase) -> Vec<(String, u32)> {
    let mut curses: Vec<(String, u32)> = Vec::new();
    if let Some(config) = build.active_config_set_ref() {
        for (option, value) in &config.inputs {
            if let (Some(id), redux_core::ConfigValue::Number(level)) = (option.strip_prefix("playerCursedWith"), value) {
                if *level > 0.0 {
                    curses.push((id.to_string(), *level as u32));
                }
            }
        }
    }
    curses.sort();
    for (_, item) in build.equipped_items() {
        for line in item.all_mod_lines() {
            let text = line.text.trim().to_ascii_lowercase();
            let Some(rest) = text.strip_prefix("you are cursed with ") else {
                continue;
            };
            let (level, name) = match rest.strip_prefix("level ").and_then(|r| r.split_once(' ')) {
                Some((level, name)) => (level.parse().unwrap_or(1), name),
                None => (1, rest),
            };
            if let Some(eff) = skills.effects.values().find(|e| e.is_curse() && e.name.eq_ignore_ascii_case(name)) {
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
            let (stat_vals, _) = skills.eval_skill_stats(build.game, eff, level, 0u32, build.level);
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
                    let unmet = tags.iter().any(|t| matches!(t, SkillModTag::Condition { neg: false, .. }));
                    if kind != "Curse" || unmet {
                        continue;
                    }
                    let base = value.unwrap_or(*val) * mult / div.max(1e-9);
                    let name = if name == "TemporalChainsActionSpeed" { "ActionSpeed" } else { name };
                    push_skill_mod(parser, mod_db, name, ty, scale_buff_value(name, base, scale), *flags, *keyword_flags, &[], 390_010);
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
    let scale = mod_db_effect(mod_db, ctx, &[s.buff_effect_on_self, s.aura_effect_on_self]);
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
        share_minion_buffs(build, skills, parser, mod_db, eff, build.level.min(MAX_RELIC_LEVEL), scale);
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
    player_scale: f64,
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
                _ => continue,
            };
            let base = value.unwrap_or(val) * (*mult) / (*div).max(1e-9);
            if reaches_player {
                let scaled = scale_buff_value(name, base, player_scale);
                push_skill_mod(parser, mod_db, name, ty, scaled, *flags, *keyword_flags, tags, 390_000);
            }
            if reaches_minions {
                let mut shared = ModDb::default();
                push_skill_mod(parser, &mut shared, name, ty, base, *flags, *keyword_flags, tags, 390_000);
                mod_db.extend(shared.into_modifiers().into_iter().map(Modifier::on_minion));
            }
        }
    }
}

fn apply_minion_auras<'a>(
    build: &'a Build,
    skills: &'a SkillDatabase,
    parser: &ModParser,
    ctx: &mut EvalContext,
    mut applied: rustc_hash::FxHashSet<&'a str>,
    mod_db: &mut ModDb,
) {
    let s = parser.stats;
    let scale = mod_db_effect(mod_db, ctx, &[s.buff_effect_on_self, s.aura_effect_on_self]);
    let groups = build.active_skill_set_ref().into_iter().flat_map(|set| &set.groups).filter(|g| g.enabled);
    for (group, gem) in groups.flat_map(|group| group.gems.iter().filter(|gem| gem.enabled).map(move |gem| (group, gem))) {
        let Some(eff) = skills.effects.get(&gem.skill_id).filter(|eff| !eff.support) else {
            continue;
        };
        let minion = match crate::minion::raised_spectre(build, skills, gem, eff) {
            Some(_) if config_unchecked(build, "raiseSpectreEnableBuffs") => continue,
            Some(spectre) => spectre,
            None => match eff.minion_list.first().and_then(|kind| skills.minions.get(kind)) {
                Some(golem) if golem.skills.iter().any(|id| id == "LightningGolemWrath") && config_checked(build, "summonLightningGolemEnableWrath") => golem,
                _ => continue,
            },
        };
        let level = GemRanker { build, skills, parser, group, home: None }.supported_rank(gem, eff, ctx, mod_db).level;
        let (stats, row) = skills.eval_skill_stats(build.game, eff, level, 0, build.level);
        let minion_level = match ["raised_spectre_level", "display_minion_monster_level"].iter().find_map(|&stat| stats.get(stat)) {
            Some(&level) => level as u32,
            None => row.map_or(build.level, |row| row.level_requirement),
        };
        for own in minion.skills.iter().filter_map(|id| skills.effects.get(id)) {
            let shares = own.has_skill_type("Buff") || own.id == "LightningGolemWrath";
            if !shares || !applied.insert(own.name.as_str()) {
                continue;
            }
            if let Some(id) = parser.cond_id(&format!("AffectedBy{}", own.name.replace(' ', ""))) {
                ctx.set_condition(id, true);
            }
            share_minion_buffs(build, skills, parser, mod_db, own, minion_level, scale);
        }
    }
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

fn without_part_tags(tags: &[SkillModTag]) -> Vec<SkillModTag> {
    tags.iter()
        .filter(|t| !matches!(t, SkillModTag::SkillPart { .. }))
        .cloned()
        .collect()
}

fn in_part(tags: &[SkillModTag], part: u32) -> bool {
    tags.iter().all(|t| match t {
        SkillModTag::SkillPart { parts, neg } => parts.contains(&part) != *neg,
        _ => true,
    })
}

fn stage_limit(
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
    let mut cooldown = scope.cooldown(mod_db, level.and_then(|l| l.cooldown).unwrap_or(0.0), s.cooldown_recovery);
    if level_uses.unwrap_or(0.0) <= 1.0 && extra_uses <= 0.0 {
        cooldown = (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
    }
    let instant = scope.flag(mod_db, s.instant_warcry);
    EmpoweringWarcry {
        gain: stat(gain_stat, 0.0),
        empowers,
        cooldown,
        cast_time: if instant { 0.0 } else { 0.8 / scope.effect(mod_db, &[s.warcry_speed]).max(0.05) },
        stored_uses: level_uses.unwrap_or(1.0),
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
        .any(|sup| sup.eff.id == "SupportAutoexertion");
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
        intimidating: eff.id.starts_with("IntimidatingCry"),
        rallying_pct_per_ally: stats
            .get("rallying_cry_damage_+%_final_from_osm_per_nearby_ally")
            .copied()
            .filter(|_| !instant)
            .unwrap_or(0.0),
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
        eff.id == "ScorchingRay" && gem.skill_part.unwrap_or(1) == 1 && gem.skill_stage_count.unwrap_or(8) >= 8;
    let s = parser.stats;
    let mut magnitude = [0.0f64; 3];
    let mut inflicts = false;
    let sources = std::iter::once(eff).chain(scope.supports.iter().map(|sup| sup.eff));
    for source in sources {
        inflicts |= source
            .stats
            .iter()
            .chain(source.constant_stats.iter().map(|(name, _)| name))
            .flat_map(|name| skills.stat_mappings(source, name).unwrap_or(&[]))
            .any(|m| match m {
                SkillModMapping::Mod { name, .. } => name.ends_with("ExposureChance"),
                SkillModMapping::Flag { name, .. } => name == "InflictExposure",
                _ => false,
            });
    }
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
                    "AuraDebuff" => scope.effect(mod_db, &[s.aura_effect, s.buff_effect, s.debuff_effect]),
                    "Debuff" => scope.effect(mod_db, &[s.debuff_effect]),
                    _ => 1.0,
                };
                magnitude[i] = magnitude[i].max(scale_buff_value(name, base, effect).abs());
            }
        }
    }
    let effect_inc = [s.fire_exposure_effect, s.cold_exposure_effect, s.lightning_exposure_effect]
        .map(|stat| scope.gem_sum(ModType::Inc, stat));
    if magnitude.iter().any(|m| *m > 0.0) {
        res.exposures.push(ExposureSource { magnitude, effect_inc });
        inflicts = true;
    }
    if inflicts {
        for (best, inc) in res.config_exposure_effect.iter_mut().zip(effect_inc) {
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
    let pct = spirit * per_spirit * mult / (1.0 + efficiency.max(-99.0) / 100.0);
    (pct * 100.0).round() / 100.0
}

fn unreserved_skills(build: &Build) -> Vec<(String, bool)> {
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
}

impl ReservationCost {
    fn new(scope: &SkillScope, mod_db: &ModDb, s: &redux_mods::WellKnownStats, slot_efficiency: f64, slot_multiplier: f64) -> Self {
        let pool = |stat| {
            let stats = [stat, s.generic_reservation_efficiency];
            let inc: f64 = stats.iter().map(|&stat| scope.sum(mod_db, ModType::Inc, stat)).sum();
            let more: f64 = stats.iter().map(|&stat| scope.more(mod_db, stat)).product();
            ((1.0 + (inc + slot_efficiency).max(-99.0) / 100.0), more)
        };
        Self {
            multiplier: (scope.mana_multiplier * slot_multiplier * 10_000.0).floor() / 10_000.0,
            mana: pool(s.reservation_efficiency),
            life: pool(s.life_reservation_efficiency),
        }
    }

    fn mana(&self, base: f64) -> f64 {
        self.reserved(base, self.mana)
    }

    fn life(&self, base: f64) -> f64 {
        self.reserved(base, self.life)
    }

    fn reserved(&self, base: f64, (efficiency, more): (f64, f64)) -> f64 {
        ((base * self.multiplier).trunc() / efficiency / more).round().max(0.0)
    }
}

fn socketed_item_reservation_mods(build: &Build, slot: Option<&str>) -> (bool, f64, f64) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return (false, 0.0, 1.0);
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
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

fn is_swapped_out(slot: &str, active_weapon_set: u32) -> bool {
    match active_weapon_set {
        2 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
        3 => matches!(slot, "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap"),
        _ => matches!(slot, "Weapon 1 Swap" | "Weapon 2 Swap" | "Weapon 1 Set 3" | "Weapon 2 Set 3"),
    }
}

fn curse_priority(name: &str, group: &redux_core::SocketGroup, gem_idx: usize, is_aura: bool) -> usize {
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
    let socket = if from_item { 1 } else { (gem_idx + 1).min(8) };
    let source = match (is_aura, from_item) {
        (true, _) => 20_000,
        (false, true) => 11_000,
        (false, false) => 0,
    };
    rank(&NAMES, name) + socket * 100 + rank(&SLOTS, slot) * 1000 + source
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

struct SlottedCurse<'a> {
    id: &'a str,
    priority: usize,
    is_mark: bool,
    socket: (usize, usize),
}

fn curses_within_limit<'a>(
    build: &Build,
    skills: &'a SkillDatabase,
    groups: &[redux_core::SocketGroup],
    linked_groups: &[Option<redux_core::SocketGroup>],
    limit: usize,
) -> FxHashMap<&'a str, (usize, usize)> {
    let active_set = build.active_weapon_set();
    let mut slotted: Vec<SlottedCurse<'a>> = Vec::new();
    let mut unlimited: Vec<SlottedCurse<'a>> = Vec::new();
    for (g_idx, group) in groups.iter().enumerate() {
        if !group.enabled || group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, active_set)) {
            continue;
        }
        let supports: Vec<&GrantedEffectDef> = linked_groups[g_idx]
            .as_ref()
            .unwrap_or(group)
            .gems
            .iter()
            .filter(|gem| gem.enabled)
            .filter_map(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
            .filter(|eff| eff.support)
            .collect();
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
                let ignores_limit = |sup: &&GrantedEffectDef| {
                    sup.stats.iter().any(|stat| stat == "curse_ignores_curse_limit") && sup.can_support(build.game, eff)
                };
                if !is_mark && supports.iter().any(ignores_limit) {
                    unlimited.push(curse);
                    continue;
                }
                if let Some(same) = slotted.iter_mut().find(|other| other.id == curse.id) {
                    if same.priority < curse.priority {
                        *same = curse;
                    }
                } else if is_mark && slotted.iter().any(|other| other.is_mark) {
                    continue;
                } else if slotted.len() < limit {
                    slotted.push(curse);
                } else if let Some(weaker) = slotted.iter_mut().rev().find(|other| other.priority < curse.priority) {
                    *weaker = curse;
                }
            }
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

fn with_slot_supports(
    build: &Build,
    skills: &SkillDatabase,
    groups: &[redux_core::SocketGroup],
    group: &redux_core::SocketGroup,
) -> Option<redux_core::SocketGroup> {
    let slot = group.slot.as_deref()?;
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
    for gem in groups
        .iter()
        .filter(|g| g.enabled && !std::ptr::eq(*g, group))
        .filter(|g| g.source.is_none() || build.game == Game::Poe1)
        .filter(|g| g.slot.as_deref().is_some_and(|s| support_slots.contains(&s)))
        .flat_map(|g| &g.gems)
        .filter(|gem| gem.enabled && is_support(gem))
    {
        match linked.gems.iter_mut().find(|own| own.skill_id == gem.skill_id) {
            Some(own) if own.level < gem.level => *own = gem.clone(),
            Some(_) => {}
            None => linked.gems.push(gem.clone()),
        }
    }
    Some(linked)
}

struct HexCast {
    cast_time: f64,
    extra_inc: f64,
    extra_more: f64,
}

impl HexCast {
    fn rate(&self) -> f64 {
        (1.0 + self.extra_inc / 100.0) * self.extra_more / self.cast_time
    }
}

fn hex_cast(ranker: GemRanker<'_>, ctx: &EvalContext, mod_db: &ModDb) -> Option<HexCast> {
    let speed = ranker.parser.stats.speed;
    let mut shared_ctx = ctx.clone();
    shared_ctx.flags |= ModFlags::SPELL | ModFlags::CAST;
    let shared = mod_db.overlay(&[]);
    let shared_inc = shared.sum(ModType::Inc, speed, &shared_ctx, &mut NoopBreakdown);
    let shared_more = shared.more(speed, &shared_ctx, &mut NoopBreakdown).max(0.01);
    ranker
        .group
        .gems
        .iter()
        .filter(|gem| gem.enabled)
        .filter_map(|gem| {
            let eff =
                ranker.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
            if eff.support || !eff.has_skill_type("Hex") {
                return None;
            }
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let mut scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
            scope.ctx.flags |= ModFlags::CAST;
            Some(HexCast {
                cast_time: eff.cast_time.max(0.05),
                extra_inc: scope.sum(mod_db, ModType::Inc, speed) - shared_inc,
                extra_more: scope.more(mod_db, speed) / shared_more,
            })
        })
        .max_by(|a, b| a.rate().total_cmp(&b.rate()))
}

pub(crate) struct ActiveCandidate<'a> {
    pub gem: &'a redux_core::Gem,
    pub eff: &'a GrantedEffectDef,
    trigger_rate: Option<f64>,
    pub is_triggered: bool,
    inherits_level_of: Option<&'a GrantedEffectDef>,
}
type SupportGems<'a> = Vec<(&'a redux_core::Gem, &'a GrantedEffectDef)>;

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
            let supported = first_active.filter(|_| eff.support && build.game == Game::Poe2);
            if !eff.support {
                first_active.get_or_insert((gem, granted_eff));
            }
            active_gems.push(ActiveCandidate {
                gem: supported.map_or(gem, |(g, _)| g),
                eff: granted_eff,
                trigger_rate: None,
                is_triggered: idx > 0 && granted_eff.has_skill_type("Triggered"),
                inherits_level_of: supported.map(|(_, e)| e),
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
            if let Some(geff) = skills.effects.get(gid) {
                active_gems.push(ActiveCandidate {
                    gem: first_active.map_or(sup_gem, |(gem, _)| gem),
                    eff: geff,
                    trigger_rate: None,
                    is_triggered: true,
                    inherits_level_of: first_active.map(|(_, eff)| eff),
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
    for frog in active_gems.iter_mut().filter(|c| c.eff.id == "ChaosFrogExplosionPlayer") {
        frog.trigger_rate = Some(DOEDRE_FROGS_PER_ZONE * (DOEDRE_CURSE_ZONES + extra_zones));
    }
    (active_gems, support_gems)
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_main_active_skill(
    build: &Build,
    skills: &SkillDatabase,
    parser: &ModParser,
    rules: crate::GameRules,
    weapon: Option<LocalWeaponStats>,
    offhand_weapon: Option<(LocalWeaponStats, &str)>,
    life_flask_recovery: f64,
    remote_support_lines: &[String],
    ctx: &mut EvalContext,
    combat: &mut crate::env::CombatConfig,
    mod_db: &mut ModDb,
    link: &mut crate::minion::MinionLink<'_>,
) -> Option<SkillInput> {
    let skill_set = build.active_skill_set_ref()?;
    let grp_idx = build.main_socket_group.saturating_sub(1) as usize;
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
    };

    let (active_gems, mut support_gems) = active_candidates(build, skills, grp);
    let active_idx = grp.main_active_skill.saturating_sub(1) as usize;
    let has_meta_trigger = active_gems
        .iter()
        .any(|c| c.eff.has_skill_type("Meta") && !c.eff.has_base_flag("totem"))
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
        if let Some(&bolts) = ammo_stats.get("base_number_of_crossbow_bolts") {
            crossbow_bolt_count = bolts.max(1.0);
        }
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
        let basic_bolts = || skills.effects.get("UnloadAmmoPlayer").filter(|_| main_eff.id == "MeleeCrossbowPlayer");
        if let Some(ammo_eff) = active_gems
            .iter()
            .find(|c| c.gem.gem_id == main_gem.gem_id && c.eff.has_skill_type("CrossbowAmmoSkill"))
            .map(|c| c.eff)
            .or_else(basic_bolts)
        {
            let ammo = ranker.supported_rank(main_gem, ammo_eff, ctx, mod_db);
            let (ammo_stats, _) =
                skills.eval_skill_stats(build.game, ammo_eff, ammo.level, ammo.quality, build.level);
            if let Some(&bolts) = ammo_stats.get("base_number_of_crossbow_bolts") {
                crossbow_bolt_count = bolts.max(1.0);
            }
            if let Some(&rel_more) = ammo_stats.get("active_skill_reload_speed_+%_final") {
                mod_db.add(Modifier::new(parser.stats.reload_speed, ModType::More, rel_more).with_source(400_000));
            }
        }
    }
    let is_meta_triggered = has_meta_trigger && !main_eff.has_skill_type("Meta");
    let is_triggered = chosen.is_triggered || is_meta_triggered;
    let trigger_rate = chosen.trigger_rate;
    let meta_trigger = if is_meta_triggered && trigger_rate.is_none() {
        crate::meta_trigger::MetaTrigger::resolve(&ranker, ctx, mod_db).map(Box::new)
    } else {
        None
    };

    let mut implicit_supports: Vec<(u32, &GrantedEffectDef)> =
        socketed_item_supported_by_gems(build, grp.slot.as_deref(), skills);
    implicit_supports.extend(supports_granted_elsewhere(
        remote_support_lines,
        grp.slot.as_deref(),
        grp.source.as_deref(),
        skills,
    ));
    apply_socketed_item_local_skill_mods(build, grp.slot.as_deref(), parser, mod_db);
    let candidates: Vec<&GrantedEffectDef> = support_gems
        .iter()
        .map(|(_, sup)| *sup)
        .chain(implicit_supports.iter().map(|(_, sup)| *sup))
        .collect();
    let mut accepted = accepted_supports(build.game, link.summoner.unwrap_or(main_eff), &candidates).into_iter();
    support_gems.retain(|_| accepted.next().unwrap_or(false));
    implicit_supports.retain(|_| accepted.next().unwrap_or(false));
    for (_, sup_eff) in &implicit_supports {
        if sup_eff.id == "SupportArcaneSurge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        } else if sup_eff.id == "SupportLifetap" {
            ctx.set_condition(parser.conds.lifetap, true);
        } else if sup_eff.id == "SupportCruelty" {
            ctx.set_stat_value(parser.stats.mult_cruelty, 40.0);
        }
    }

    let mut sup_adds_mine = false;
    let mut sup_adds_trap = false;
    let mut sup_adds_totem = false;
    for &(sup_gem, sup_eff) in &support_gems {
        if sup_eff.id == "SupportArcaneSurge" || sup_gem.name_spec == "Arcane Surge" {
            ctx.set_condition(parser.conds.arcane_surge, true);
        }
        if sup_eff.id == "SupportLifetap" || sup_gem.name_spec == "Lifetap" {
            ctx.set_condition(parser.conds.lifetap, true);
        }
        if sup_eff.id == "SupportCruelty" || sup_gem.name_spec == "Cruelty" {
            ctx.set_stat_value(parser.stats.mult_cruelty, 40.0);
        }
        if sup_eff.id == "SupportInfusedChannelling" {
            ctx.set_condition(parser.conds.infusion_active, true);
        }
        if sup_eff.id == "SupportTrinity" && link.summoner.is_none() && combat.resonance_count <= 0.0 {
            combat.resonance_count = 50.0;
        }
        if matches!(sup_eff.id.as_str(), "SupportIntensify" | "SupportPinpoint")
            && combat.intensity_stacks.is_none()
        {
            combat.intensity_stacks = Some(3.0);
        }
        if sup_eff.id == "SupportInspiration" && link.summoner.is_none() && combat.inspiration_charges.is_none() {
            combat.inspiration_charges = Some(5.0);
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
        .find(|(_, sup)| sup.id == "GeneralsCrySupport" && main_eff.has_skill_type("Melee") && main_eff.is_attack())
        .map(|(gem, _)| 5.0 + (gem.quality as f64 * 0.05).floor());

    let GemRank {
        level: eff_level,
        quality: eff_quality,
    } = ranker.supported_rank(main_gem, chosen.inherits_level_of.unwrap_or(main_eff), ctx, mod_db);
    let eff_level = match chosen.inherits_level_of {
        Some(_) => i64::from(eff_level).saturating_sub(i64::from(main_gem.corrupt_level)).max(1) as u32,
        None => eff_level,
    };
    let chosen_ss = main_gem.stat_set_index.unwrap_or_else(|| main_eff.default_stat_set());
    let actor = if link.summoner.is_some() { ActorLevel::minion(build.level) } else { build.level.into() };
    let (stat_vals, lvl_row) = skills.eval_stat_set_stats(
        build.game,
        main_eff,
        chosen_ss,
        eff_level,
        eff_quality,
        actor,
    );
    if main_eff.id == "ShieldWallPlayer" && combat.shield_wall_destroyed != Some(false) {
        ctx.set_condition(parser.conds.shield_wall_destroyed_by_you, true);
    }
    let bypasses_cooldown = main_eff.has_skill_type("ConsumesCharges")
        || matches!(
            main_eff.id.as_str(),
            "FlickerStrike"
                | "FlickerStrikeAltX"
                | "ColdSnapAltX"
                | "VigilantStrike"
                | "ConsecratedPath"
                | "Discharge"
        );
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
    let has_cooldown = lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0) > 0.0;
    let thrown = |flag: &str, ty: &str| main_eff.has_base_flag(flag) || main_eff.has_skill_type(ty);
    let is_thrown = sup_adds_mine || sup_adds_trap || thrown("mine", "Mine") || thrown("trap", "Trap");
    let is_totem = sup_adds_totem || thrown("totem", "Totem");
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
    let is_instant = build.game == Game::Poe1 && main_eff.cast_time == 0.0;
    let self_cast_cooldown = has_cooldown && !is_thrown && !is_totem && !is_instant;
    let warcry_max = config_choice(build, "warcryMode") == Some("MAX");
    let show_average = show_average_from_data.unwrap_or(show_average_mapped)
        && !self_cast_cooldown
        && !bypasses_cooldown
        && !timed_hits
        && (!is_thrown || has_cooldown)
        && !is_triggered
        && !main_eff.has_skill_type("CrossbowSkill")
        && main_eff.id != "CometPlayer"
        || warcry_max && main_eff.is_attack();
    let default_stages = if main_eff.id == "PenanceBrandAltX" {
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
        .or(combat.skill_stage_count);
    let sustains_all_stages = matches!(main_eff.id.as_str(), "ScorchingRay" | "ScorchingRayAltX") && part_no == 2;
    let stages = if sustains_all_stages {
        8.0
    } else if max_stages > 0.0 {
        configured_stages.unwrap_or(max_stages).min(max_stages)
    } else {
        configured_stages.unwrap_or(default_stages)
    }
    .max(1.0);
    ctx.set_stat_value(parser.stats.mult_skill_stages, stages);
    ctx.set_stat_value(
        parser.stats.mult_skill_stages_after_first,
        (stages - 1.0).max(0.0),
    );
    if let Some(i) = combat.intensity_stacks {
        let raised = mod_db.overlay(&[]).sum(ModType::Base, parser.stats.intensity_limit, ctx, &mut NoopBreakdown);
        ctx.set_stat_value(parser.stats.mult_intensity, i.min(3.0 + raised));
    }
    if let Some(oi) = combat.overloaded_intensity {
        ctx.set_stat_value(parser.stats.mult_overloaded_intensity, oi);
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
        .unwrap_or(main_eff.first_part_dps_mult);
    if let Some(ss) = main_eff.extra_stat_set(chosen_ss) {
        part_dps_mult = ss.dps_mult.unwrap_or(1.0);
    }
    if main_eff.id == "StormRain" && part_idx == 2 {
        part_dps_mult *= config_number(build, "stormRainBeamOverlap").unwrap_or(1.0);
    }
    if main_eff.id == "TornadoAltY"
        || (matches!(main_eff.id.as_str(), "BladeBlast" | "BladeBlastAltX") && stages > 1.0)
    {
        part_dps_mult *= stages;
    } else if main_eff.id == "ThrashingVinesPlayer" {
        part_dps_mult *= 2.0;
    }
    if stat_vals.contains_key("display_skill_poisons_without_hit")
        || main_eff.id == "PoisonBurstArrowPlayer"
    {
        mod_db.add(
            Modifier::new(parser.stats.poison_chance, ModType::Base, 100.0).with_source(405_000),
        );
    }
    let base_poison_duration = if stat_vals.contains_key("poison_duration_is_skill_duration")
        || main_eff.id == "PoisonBurstArrowPlayer"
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
    let no_hit_damage = fake_hit_ailment.is_some()
        || stat_vals.contains_key("display_statset_no_hit_damage")
        || main_eff.id == "PoisonBurstArrowPlayer"
        || set_has("noHit")
        || !set_has("hit")
            && !["Attack", "Hit", "Damage", "Projectile"].iter().any(|ty| main_eff.has_skill_type(ty));
    if let Some(cond) = parser.cond_id("CritInPast8Sec") {
        let can_crit = !no_hit_damage
            && (main_eff.is_attack() || lvl_row.as_ref().is_some_and(|l| l.crit_chance.is_some()))
            && !mod_db.overlay(&[]).flag(parser.stats.resolute_technique, ctx);
        if can_crit {
            ctx.set_condition(cond, true);
        }
    }

    let is_shield_attack = main_eff.has_base_flag("shieldAttack");
    if is_shield_attack {
        ctx.set_condition(parser.conds.off_hand_attack, true);
    }

    let is_attack = main_eff.is_attack();
    let is_spell = main_eff.is_spell() && !is_attack;
    let mut flags = ModFlags::HIT;
    let mut kw = KeywordFlags::HIT;
    if is_attack {
        flags |= ModFlags::ATTACK;
        kw |= KeywordFlags::ATTACK;
        if !is_shield_attack {
            flags |= weapon.map_or(ModFlags::UNARMED, |w| w.mod_flags);
        }
    } else if is_spell {
        flags |= ModFlags::SPELL | ModFlags::CAST;
        kw |= KeywordFlags::SPELL;
    }
    let has_flag = |f: &str| {
        base_flags.iter().any(|b| b == f)
            || support_gems.iter().any(|(_, se)| se.add_flags.iter().any(|b| b == f))
    };
    let ranged_weapon = weapon.is_some_and(|w| w.mod_flags.intersects(ModFlags::WEAPON_RANGED));
    let part_flag = |parts: &[Option<bool>], base: &str| {
        parts.get(part_idx - 1).copied().flatten().unwrap_or_else(|| has_flag(base))
    };
    let is_melee = part_flag(&main_eff.parts_melee, "melee");
    let is_projectile = part_flag(&main_eff.parts_projectile, "projectile");
    if is_melee && !(is_attack && ranged_weapon && is_projectile) {
        flags |= ModFlags::MELEE | ModFlags::MELEE_HIT;
    } else if is_projectile {
        flags |= ModFlags::PROJECTILE;
    }
    if has_flag("area") && part_area != Some(false) {
        flags |= ModFlags::AREA;
    }
    if build.game == Game::Poe1 {
        let option = if flags.contains(ModFlags::PROJECTILE) {
            ("projectileDistance", 40.0)
        } else {
            ("meleeDistance", 15.0)
        };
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
        if main_eff.has_skill_type(ty) {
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

    set_skill_identity(ctx, parser, skills, main_eff);
    let granted_types = support_gems
        .iter()
        .map(|(_, se)| *se)
        .chain(implicit_supports.iter().map(|(_, se)| *se))
        .flat_map(|se| &se.add_skill_types);
    for ty in granted_types {
        if let Some(&id) = parser.skill_type_conds.get(ty) {
            ctx.set_condition(id, true);
        }
    }
    if let Some(stat) = parser.named_multiplier("CurseApplied").filter(|_| matches!(main_eff.id.as_str(), "Bane" | "BaneAltX")) {
        let hexes = grp
            .gems
            .iter()
            .filter(|gem| gem.enabled)
            .filter_map(|gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec))
            .filter(|eff| !eff.support && eff.has_skill_type("AppliesCurse") && eff.has_skill_type("Hex"))
            .filter(|eff| !eff.has_skill_type("AuraAffectsEnemies") && !eff.has_skill_type("InbuiltTrigger"))
            .count() as f64;
        let limit = 1.0 + mod_db.overlay(&[]).sum(ModType::Base, parser.stats.curse_limit, ctx, &mut NoopBreakdown);
        ctx.set_stat_value(stat, hexes.min(limit));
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
    for name in recent_use_conditions(main_eff, flags, is_attack, is_spell, is_triggered) {
        if let Some(id) = parser.cond_id(name) {
            ctx.set_condition(id, true);
        }
    }
    ctx.set_condition(parser.conds.is_channeled, is_channeled);
    let has_hourglass = support_gems
        .iter()
        .any(|(_, se)| se.id == "SupportHourglassPlayer");
    let mut cooldown = if bypasses_cooldown {
        0.0
    } else {
        lvl_row.as_ref().and_then(|l| l.cooldown).unwrap_or(0.0)
    };
    if has_hourglass {
        cooldown += 10.0;
    }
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
    let eviscerate_strikes_per_charge = if main_eff.id == "EvisceratePlayer" {
        stat_vals
            .get("eviscerate_number_of_flickers_per_frenzy_charges_consumed")
            .copied()
            .unwrap_or(3.0)
    } else {
        0.0
    };

    let min_channel_time = if main_eff.has_base_flag("channelRelease") {
        stat_vals
            .get("base_minimum_channel_time_ms")
            .copied()
            .unwrap_or(0.0)
            / 1000.0
    } else {
        0.0
    };
    let is_barrageable = main_eff.has_skill_type("Barrageable")
        && !stat_vals.keys().filter_map(|name| skills.stat_mappings(main_eff, name)).flatten().any(|m| {
            matches!(m, SkillModMapping::Flag { name, .. }
                if matches!(name.as_str(), "NoAdditionalProjectiles" | "OneShotProj" | "TriggeredBySnipe"))
        });
    let can_rapid_fire = main_eff.has_skill_type("CanRapidFire");
    let is_unleashable = main_eff.is_spell()
        && main_eff.has_skill_type("Unleashable")
        && !main_eff.has_skill_type("Triggered")
        && lvl_row.as_ref().and_then(|l| l.cooldown).is_none();
    let is_brand = main_eff.has_base_flag("brand") || main_eff.has_skill_type("Brand");
    if is_brand {
        kw |= KeywordFlags::BRAND;
        let limit = 1.0 + mod_db.overlay(&[]).sum(ModType::Base, parser.stats.brands_attached_max, ctx, &mut NoopBreakdown);
        let attached = if combat.attached_brands > 0.0 { limit.min(combat.attached_brands) } else { limit };
        for name in ["BrandsAttached", "BrandsAttachedToEnemy"] {
            if let Some(stat) = parser.named_multiplier(name) {
                ctx.set_stat_value(stat, attached);
            }
        }
    }
    let brand_base_freq = if is_brand {
        stat_vals
            .get("base_sigil_repeat_frequency_ms")
            .or_else(|| stat_vals.get("base_brand_activation_frequency"))
            .or_else(|| stat_vals.get("skill_repeat_frequency_ms"))
            .copied()
            .map(|v| if v > 10.0 { v / 1000.0 } else { v })
            .unwrap_or(0.50)
            * if main_eff.id == "PenanceBrand" { 20.0 } else { 1.0 }
    } else {
        0.0
    };
    let mut sk = SkillInput {
        trauma_duration: stat_vals.get("boneshatter_trauma_base_duration_ms").map_or(0.0, |ms| ms / 1000.0),
        trauma_limit: stat_vals.get("lose_all_trauma_at_X_trauma").copied().unwrap_or(f64::INFINITY),
        trauma_stacks: combat.trauma_stacks.filter(|&stacks| stacks > 0.0),
        skill_id: main_eff.id.clone(),
        gem_level: eff_level,
        gem_quality: eff_quality.percent,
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
        dps_per_chain: main_eff.id == "PoisonousConcoctionAltX",
        dot_scales_with_aura: main_eff.has_skill_type("Aura")
            && !main_eff.has_skill_type("RemoteMined")
            && !main_eff.has_skill_type("Banner"),
        damage_effectiveness: lvl_row.as_ref().and_then(|l| l.damage_effectiveness).unwrap_or(1.0),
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
        pact: [PactKind::Beidat, PactKind::Ktash, PactKind::Lycia].into_iter().find(|p| p.empowers(main_eff)),
        show_average,
        warcry_max,
        cooldown,
        stored_uses: lvl_row.as_ref().and_then(|l| l.stored_uses).unwrap_or(1.0),
        trigger_rate,
        meta_trigger,
        is_triggered: is_triggered || main_eff.has_skill_type("Triggered"),
        is_minion,
        eviscerate_strikes_per_charge,
        repeat_strikes,
        has_cost: lvl_row.as_ref().is_some_and(|l| l.has_cost),
        base_mana_cost: lvl_row.as_ref().and_then(|l| l.mana_cost).unwrap_or(0.0),
        base_life_cost: lvl_row.as_ref().and_then(|l| l.life_cost).unwrap_or(0.0),
        costs_mana_per_second: lvl_row.as_ref().is_some_and(|l| l.mana_cost_per_minute.is_some()),
        cost_multiplier: 1.0,
        rf_life_mult: 0.0,
        rf_es_mult: 0.0,
        crossbow_reload_time,
        crossbow_bolt_count,
        min_channel_time,
        is_barrageable,
        is_unleashable,
        can_rapid_fire,
        is_brand,
        energy_blade_share: 0.0,
        brand_base_freq,
        is_shield_skill: main_eff.has_skill_type("ShieldSkill")
            || main_eff.has_base_flag("shieldAttack"),
        is_grenade: main_eff.has_skill_type("Grenade"),
        aggravates_bleeding: config_checked(build, "conditionBleedAggravated")
            || stat_vals.get(AGGRAVATES_BLEEDING).is_some_and(|&chance| chance >= 100.0),
        triggered_by_trap: main_eff.has_skill_type("TriggeredByTrap"),
        base_poison_duration,
        no_hit_damage,
        fake_hit_ailment,
        poison_pile,
        poison_is_skill_effect: build.game == Game::Poe2 && has_stat("poison_duration_is_skill_duration"),
        hit_interval: 0.0,
        min_hit_interval: 0.0,
        is_slam: main_eff.has_skill_type("Slam") && !main_eff.has_skill_type("Vaal"),
        is_strike: main_eff.has_skill_type("Strike"),
        ancestors_copy: main_eff.has_skill_type("Strike")
            && main_eff.id != "StormhuntPlayer"
            && !["HasUsageCondition", "CannotSpiritStrike", "UsedByProxy", "Triggered"]
                .iter()
                .any(|ty| {
                    main_eff.has_skill_type(ty)
                        || support_gems.iter().any(|(_, sup)| sup.add_skill_types.iter().any(|added| added == ty))
                }),
        ..SkillInput::default()
    };

    if is_attack {
        let base_mult = lvl_row.as_ref().and_then(|l| l.base_multiplier).unwrap_or(1.0);
        let as_mult = lvl_row
            .as_ref()
            .and_then(|l| l.attack_speed_multiplier)
            .map(|m| 1.0 + m / 100.0)
            .unwrap_or(1.0);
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
            sk.damage_effectiveness = base_mult;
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
                    phys_max: 6.0,
                    attack_rate: 1.2,
                    ..Default::default()
                },
                Game::Poe2 => LocalWeaponStats {
                    phys_min: 2.0,
                    phys_max: 5.0,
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
            if hollow_palm && main_eff.weapon_types.iter().any(|t| t == "Quarterstaff") {
                let (min, max) = rules.hollow_palm_damage(eff_level);
                w.phys_min += min;
                w.phys_max += max;
            }
            let add_atk_time = lvl_row.as_ref().and_then(|l| l.additional_attack_time).unwrap_or(0.0);
            let windup = stat_vals.get("additional_weapon_base_attack_time_ms").map_or(0.0, |ms| ms / 1000.0);
            let attack_speed = |rate: f64| {
                if windup > 0.0 && build.game == Game::Poe1 {
                    1.0 / (1.0 / (rate * as_mult).max(0.05) + windup)
                } else if add_atk_time > 0.0 {
                    1.0 / (1.0 / rate.max(0.05) + add_atk_time / as_mult.max(0.1)).max(0.05)
                } else {
                    (rate * as_mult).max(0.05)
                }
            };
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
            sk.damage_effectiveness = base_mult;
            let own_crit = lvl_row.as_ref().and_then(|l| l.crit_chance).filter(|_| build.game == Game::Poe2);
            sk.base_crit_chance = own_crit.unwrap_or(w.crit_chance);
            sk.base_speed = attack_speed(w.attack_rate);
            let one_handed = !flags.contains(ModFlags::TWO_HAND);
            sk.energy_blade_speed = attack_speed(if one_handed { 1.7 } else { 1.6 });
            sk.off_hand = weapon.and(offhand_weapon).filter(|_| !is_minion).and_then(|(off, class)| {
                let usable = main_eff.weapon_types.is_empty() || main_eff.weapon_types.iter().any(|t| t == class);
                usable.then(|| OffHandWeapon {
                    weapon: off,
                    main: w,
                    damage_mult: base_mult,
                    speed: attack_speed(off.attack_rate),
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
    let mut skill_data: rustc_hash::FxHashMap<&str, f64> = rustc_hash::FxHashMap::default();
    for m in main_eff.base_mods_of(chosen_ss) {
        match m {
            SkillModMapping::SkillData { key, value: Some(v), tags, .. }
                if part_allows(parser, ctx, main_eff, tags, part_no) =>
            {
                skill_data.insert(key, *v);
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
                push_skill_mod(parser, mod_db, name, ty, *v, *flags, *keyword_flags, &without_part_tags(tags), 400_000);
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
                    let v = value.unwrap_or(val) / (*div).max(1e-9);
                    skill_data.insert(key, v);
                    match key.as_str() {
                        "PhysicalMin" => sk.base_phys_min += v,
                        "PhysicalMax" => sk.base_phys_max += v,
                        "FireMin" => sk.base_fire_min += v,
                        "FireMax" => sk.base_fire_max += v,
                        "ColdMin" => sk.base_cold_min += v,
                        "ColdMax" => sk.base_cold_max += v,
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
                        "CritChance" => sk.base_crit_chance = v,
                        "damageEffectiveness" => sk.damage_effectiveness = v,
                        "RFLifeMultiplier" => sk.rf_life_mult = v,
                        "RFESMultiplier" => sk.rf_es_mult = v,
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
                    div,
                    mult,
                    added,
                    tags,
                } => {
                    if name == "MovementSpeed" || !in_part(tags, part_no) {
                        continue;
                    }
                    let v = mapped_value(*value, val, *mult, *div, *added);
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

    let data_flag = |key: &str| skill_data.get(key).is_some_and(|v| *v > 0.0);
    sk.dot_is_area = data_flag("dotIsArea");
    sk.dot_is_projectile = data_flag("dotIsProjectile");
    if build.game == Game::Poe1 {
        let has_flag = |name: &str| main_eff.base_mod_flags.iter().any(|flag| flag == name);
        sk.base_duration = skill_data.get("duration").copied().unwrap_or(0.0);
        sk.dot_rule = if has_flag("DotCanStack") {
            DotRule::PerUse
        } else if has_flag("dotIsBurningGround") {
            DotRule::BurningGround
        } else if has_flag("dotIsCausticGround") {
            DotRule::CausticGround
        } else if main_eff.id.starts_with("Blight") && part_no == 2 {
            DotRule::Sustained { max: stat_vals.get("display_max_blight_stacks").copied().unwrap_or(1.0) }
        } else {
            DotRule::Single
        };
        if main_eff.id == "ExplosiveArrow" && part_no <= 2 {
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

    if skill_data.contains_key("explodeCorpse") {
        let share = skill_data
            .get("corpseExplosionLifeMultiplier")
            .or_else(|| skill_data.get("selfFireExplosionLifeMultiplier"));
        let life = config_number(build, "detonateDeadCorpseLife").unwrap_or(rules.monster_life(combat.enemy_level));
        let added = life * share.copied().unwrap_or(0.0);
        let (min, max) = match (main_eff.id.as_str(), build.game) {
            ("CorpseCloudPlayer" | "CorpsewadeCorpseCloudPlayer", _) => (&mut sk.base_chaos_min, &mut sk.base_chaos_max),
            ("TriggeredLightningDetonateDeadPlayer", _) => (&mut sk.base_lightning_min, &mut sk.base_lightning_max),
            ("TriggeredSupportFrozenSpiteIceFragmentPlayer", _) => (&mut sk.base_cold_min, &mut sk.base_cold_max),
            ("TriggeredFieryDeathPlayer", _) | (_, Game::Poe1) => (&mut sk.base_fire_min, &mut sk.base_fire_max),
            (_, Game::Poe2) => (&mut sk.base_phys_min, &mut sk.base_phys_max),
        };
        *min += added;
        *max += added;
    }
    if build.game == Game::Poe1 {
        sk.impale_stacks = config_number(build, "multiplierImpalesOnEnemy");
        if config_choice(build, "conditionHaveAugyre") == Some("EleOverload") {
            mod_db.add(Modifier::new(parser.stats.elemental_overload, ModType::Flag, 1.0).with_source(205_000));
            if let Some(cond) = parser.cond_id("HaveElementalOverload") {
                ctx.set_condition(cond, true);
            }
        }
        let sequential = support_gems.iter().find(|(_, sup)| sup.id == "SupportBarrage");
        let shoots = sk.flags.intersects(ModFlags::BOW | ModFlags::WAND);
        sk.sequential_time_per_projectile = sequential.filter(|_| is_attack && shoots).map(|_| 10.0);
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
                    mod_db.add(buff.with_source(390_007));
                }
            }
        }
    }
    if main_eff.id == "DoomBlast" {
        let hex = skill_set
            .groups
            .iter()
            .filter(|g| g.enabled && g.slot == grp.slot)
            .filter_map(|group| hex_cast(GemRanker { group, ..ranker }, ctx, mod_db))
            .max_by(|a, b| a.rate().total_cmp(&b.rate()));
        if let Some(hex) = hex {
            sk.base_speed = 1.0 / hex.cast_time;
            for (ty, value) in [(ModType::Inc, hex.extra_inc), (ModType::More, (hex.extra_more - 1.0) * 100.0)] {
                mod_db.add(Modifier::new(parser.stats.speed, ty, value).with_source(440_000));
            }
        }
    }
    if let Some(count) = mirage_warriors {
        let cry = skill_set.groups.iter().filter(|g| g.enabled && g.slot == grp.slot).find_map(|group| {
            let (actives, _) = active_candidates(build, skills, group);
            let cry = actives.into_iter().find(|c| c.eff.id == "GeneralsCry")?;
            Some((GemRanker { group, ..ranker }, cry.gem, cry.eff))
        });
        sk.mirage_count = count;
        sk.mirage_cooldown = cry.map(|(ranker, gem, eff)| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(&ranker, gem, eff, rank, ctx, mod_db);
            let cooldown = scope.cooldown(mod_db, 3.0, parser.stats.cooldown_recovery);
            if scope.sum(mod_db, ModType::Base, parser.stats.additional_cooldown_uses) > 0.0 {
                cooldown
            } else {
                (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE
            }
        });
        sk.cadence = Some(HitCadence::Fixed(1.0));
    }

    if build.game == Game::Poe1 {
        apply_skill_timing(&mut sk, &main_eff.id, part_no, stages, &skill_data);
    } else if main_eff.id == "EmberFusilladePlayer" {
        sk.embers = skill_data.get("maxEmbers").copied().zip(skill_data.get("damagePerPreviousEmber").copied());
    }

    if matches!(main_eff.id.as_str(), "PoisonousConcoction" | "PoisonousConcoctionAltX") {
        sk.base_crit_chance = 0.0;
        if main_gem.skill_part == Some(2) && life_flask_recovery > 0.0 {
            let pct = stat_vals
                .get("flask_throw_added_chaos_damage_%_of_flask_life_to_recover")
                .copied()
                .unwrap_or(14.0);
            let added = life_flask_recovery * (pct / 100.0);
            sk.base_chaos_min += added;
            sk.base_chaos_max += added;
        }
    }
    if main_eff.id == "EssenceDrainPlayer" && chosen_ss == 2 {
        sk.base_chaos_min = 0.0;
        sk.base_chaos_max = 0.0;
    }

    if chaos_dot_if_decay > 0.0 && ctx.condition(parser.conds.enemy_decayed) {
        sk.base_chaos_dot = chaos_dot_if_decay;
    }

    let mut shared_supports: Vec<redux_core::Gem> = Vec::new();
    let mut added_minions: Vec<(String, u32)> = Vec::new();
    for (s_idx, (sup_gem, sup_eff)) in support_gems.into_iter().enumerate() {
        let rank = ranker.rank(sup_gem, sup_eff, ctx, mod_db);
        let (s_stats, row) =
            skills.eval_skill_stats(build.game, sup_eff, rank.level, rank.quality, build.level);
        let requirement = row.as_ref().map_or(0, |row| row.level_requirement);
        sk.aggravates_bleeding |= s_stats.get(AGGRAVATES_BLEEDING).is_some_and(|&chance| chance >= 100.0);
        if let Some(added) = row.as_ref().and_then(|row| row.cooldown).filter(|_| build.game == Game::Poe2) {
            sk.cooldown += added;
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
        let crit_wait = |suffix: &str| s_stats.get(&format!("support_inevitable_criticals_critical_strike_chance_+%_{suffix}"));
        if let (Some(per_second), Some(cap)) = (crit_wait("per_second"), crit_wait("cap")) {
            if let Some(stat) = parser.named_multiplier("SecondsSinceInevitableCrit") {
                let seconds = config_number(build, "SecondsSinceInevitableCrit").unwrap_or(10.0);
                ctx.set_stat_value(stat, seconds.min(cap / per_second));
            }
        }
        if let Some(ms) = s_stats.get("support_trauma_base_duration_ms") {
            sk.trauma_duration = ms / 1000.0;
        }
        let src_id = 410_000 + s_idx as u32;
        if let Some(totem) = skills.effects.get("SummonMetaTotemSpellTotemPlayer").filter(|_| sup_eff.id == "SupportMetaTotemSpellTotemPlayer") {
            let (stats, _) = skills.eval_skill_stats(build.game, totem, rank.level, rank.quality, build.level);
            let allowed = stats.get("base_number_of_totems_allowed").copied().unwrap_or(1.0);
            mod_db.add(Modifier::new(parser.stats.active_totem_limit, ModType::Base, allowed).with_source(src_id));
        }
        apply_support_stat_vals(skills, parser, sup_eff, s_stats, src_id, mod_db);
        for m in &sup_eff.base_mods {
            if let SkillModMapping::Mod { name, ty, value: Some(value), flags, keyword_flags, global_effect: None, tags, .. } = m {
                push_skill_mod(parser, mod_db, name, ty, *value, *flags, *keyword_flags, tags, src_id);
            }
        }
    }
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
    }
    if is_spell {
        apply_weapon_damage_to_spell(&mut sk, weapon, offhand_weapon.map(|(w, _)| w), parser, ctx, mod_db);
    }
    apply_stack_counts(build, parser, ctx, mod_db);
    set_consumed_charge_effects(parser, ctx, &mod_db.overlay(&[]));
    if link.summoner.is_none() {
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
        .summon(shared_supports, added_minions);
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

fn config_choice<'a>(build: &'a Build, option: &str) -> Option<&'a str> {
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

fn apply_skill_timing(
    sk: &mut SkillInput,
    id: &str,
    part: u32,
    stages: f64,
    data: &rustc_hash::FxHashMap<&str, f64>,
) {
    let get = |key: &str| data.get(key).copied().filter(|v| *v > 0.0);
    let ticks = |period: Option<f64>| {
        Some(SkillTicks { duration: get("duration")?, period: period? })
    };
    sk.poison_is_skill_effect = get("poisonIsSkillEffect").is_some();
    sk.bleed_is_skill_effect = get("bleedIsSkillEffect").is_some();
    sk.cadence = sk.cadence.or(get("hitTimeOverride").map(HitCadence::Fixed));
    match (id, part) {
        ("StaticStrike", 2) | ("VoidSphereAltX", _) => {
            sk.cadence = get("repeatFrequency").map(HitCadence::Scaled);
        }
        ("StormRain", 2) => sk.cadence = get("hitFrequency").map(HitCadence::Scaled),
        ("WinterOrb", _) => sk.cadence = get("repeatFrequency").map(HitCadence::HitRate),
        ("TornadoAltY", _) => sk.cadence = get("damageInterval").map(HitCadence::Fixed),
        ("BladeBlastAltX", 2) => sk.cadence = Some(HitCadence::Fixed(1.0)),
        ("ScourgeArrow", _) => sk.cadence = Some(HitCadence::Casts((stages - 0.5).max(0.5))),
        ("StormBurst", 2) => sk.ticks = ticks(get("repeatFrequency")),
        ("LightningTendrilsAltX", 1) => sk.crit_pulse = get("pulseInterval").zip(get("pulseDamage")),
        ("SparkAltX", 2) => sk.ticks = ticks(Some(0.66)),
        ("StormBurst", 3) | ("StormBurstAltX", 2) => {
            sk.ramping_jumps = ticks(get("repeatFrequency")).zip(get("remainingDurationDamage"));
        }
        ("KineticFusillade", 1) => {
            sk.projectile_rule = ProjectileRule::Fusillade {
                more_per_previous: get("damagePerProjectile").unwrap_or(0.0),
                delay: get("delayPerProjectile").unwrap_or(0.0),
                hover: get("duration").unwrap_or(0.0),
            };
        }
        ("LancingSteelAltX", 2) => sk.projectile_rule = ProjectileRule::AllHit,
        ("ForbiddenRite", 2) => sk.projectile_rule = ProjectileRule::AllHitPlusOne,
        _ => {}
    }
}

const GUARD_SKILLS: [&str; 5] = ["ArcaneCloak", "ImmortalCall", "MoltenShell", "QuickGuard", "Steelskin"];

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
                    div,
                    mult,
                    added,
                    tags,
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
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return out;
    };
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("socketed gems are supported by level ") else {
            continue;
        };
        out.extend(support_from_text(rest, skills));
    }
    out
}

fn supports_granted_elsewhere<'a>(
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

fn support_from_text<'a>(text: &str, skills: &'a SkillDatabase) -> Option<(u32, &'a GrantedEffectDef)> {
    let (level, name) = text.split_once(' ')?;
    let level = level.parse().ok()?;
    let name = name.trim();
    let name = name.strip_suffix(" support").unwrap_or(name).trim();
    let eff = skills.resolve_effect("", "", None, name).or_else(|| {
        let compact: String = name.split_whitespace().map(title_word).collect();
        skills.effects.get(&format!("Support{compact}"))
    });
    eff.filter(|e| e.support).map(|e| (level, e))
}

fn title_word(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| first.to_ascii_uppercase().to_string() + chars.as_str())
}

fn apply_socketed_item_local_skill_mods(
    build: &Build,
    slot: Option<&str>,
    parser: &ModParser,
    mod_db: &mut ModDb,
) {
    let Some(slot_name) = slot.filter(|s| !s.is_empty()) else {
        return;
    };
    let Some((_, item)) = build
        .equipped_items()
        .into_iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(slot_name))
    else {
        return;
    };
    let s = parser.stats;
    let mut add = |modifier: Modifier| {
        mod_db.add(Modifier { stat: modifier.stat.on_minion(), ..modifier.clone() });
        mod_db.add(modifier);
    };
    for line in item.all_mod_lines() {
        let lower = line.text.trim().trim_end_matches('.').to_ascii_lowercase();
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
    let name = if name == "TriggeredDamage" { "Damage" } else { name };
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
                mod_tags.push(ModTag::PercentStat { stat, percent: 100.0 });
            }
            SkillModTag::TotalLimit(limit) => mod_tags.push(ModTag::TotalLimit(*limit)),
            SkillModTag::PerStat { stat, div } => {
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
                mod_tags.push(ModTag::PercentStat { stat, percent: 1.0 });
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

fn apply_umbral_well(parser: &ModParser, mod_db: &mut ModDb, scope: &SkillScope, gem: &redux_core::Gem, eff: &GrantedEffectDef) {
    const ATTACK: u64 = 1;
    const SPELL: u64 = 2;
    let buff = scope.sum(mod_db, ModType::Base, parser.stats.umbral_well_buff) * f64::from(gem.count.max(1));
    let granted: &[(&str, u64)] = match gem.variant_id.as_deref().unwrap_or(&eff.id) {
        "SkeletalWarrior" => &[("Damage", ATTACK)],
        "SkeletalSniper" => &[("ProjectileSpeed", 0)],
        "SkeletalCleric" => &[("EnergyShieldRecharge", 0)],
        "SkeletalArsonist" => &[("AreaOfEffect", 0)],
        "SkeletalStormMage" => &[("Damage", SPELL)],
        "SkeletalFrostMage" => &[("EnergyShield", 0)],
        "SkeletalReaver" => &[("Speed", 0), ("WarcrySpeed", 0), ("ReloadSpeed", 0)],
        _ => &[],
    };
    for &(name, flags) in granted.iter().filter(|_| buff > 0.0) {
        push_skill_mod(parser, mod_db, name, "INC", buff, flags, 0, &[], 350_000);
    }
}

fn count_minions(
    build: &Build,
    skills: &SkillDatabase,
    scope: &SkillScope,
    mod_db: &ModDb,
    parser: &ModParser,
    eff: &GrantedEffectDef,
    counts: &mut FxHashMap<String, (f64, f64)>,
) {
    let raises_spectres = eff.is_minion() && eff.minion_list.is_empty() && eff.id.starts_with("RaiseSpectre");
    let own_kinds = if raises_spectres { &build.spectres } else { &eff.minion_list };
    let added_kinds = scope.supports.iter().flat_map(|sup| &sup.eff.added_minions).map(|kind| (kind, false));
    for (kind, raises_spectres) in own_kinds.iter().map(|kind| (kind, raises_spectres)).chain(added_kinds) {
        let limit = if raises_spectres {
            Some("ActiveSpectreLimit")
        } else {
            let Some(def) = skills.minions.get(kind) else { continue };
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
        entry.0 = entry.0.max(count);
        if !eff.has_skill_type("Vaal") {
            entry.1 = entry.1.max(count);
        }
    }
}

fn recent_use_conditions(
    eff: &GrantedEffectDef,
    flags: ModFlags,
    is_attack: bool,
    is_spell: bool,
    is_triggered: bool,
) -> Vec<&'static str> {
    let mut out = Vec::new();
    let totem = flags.contains(ModFlags::TOTEM);
    let mine = flags.contains(ModFlags::MINE);
    let trap = flags.contains(ModFlags::TRAP);
    let hits = is_attack || eff.has_skill_type("Damage") || eff.has_base_flag("hit");
    if !is_triggered && !totem && !mine && !trap {
        if is_attack {
            out.push("AttackedRecently");
        } else if is_spell {
            out.push("CastSpellRecently");
        }
        for (ty, name) in [
            ("Movement", "UsedMovementSkillRecently"),
            ("Vaal", "UsedVaalSkillRecently"),
            ("CanGainGlory", "UsedGlorySkillInPast20Sec"),
        ] {
            if eff.has_skill_type(ty) {
                out.push(name);
            }
        }
        if eff.is_minion() && eff.has_base_flag("duration") {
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
    if hits && !totem && !mine && !trap {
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

fn apply_weapon_damage_to_spell(
    sk: &mut SkillInput,
    weapon: Option<LocalWeaponStats>,
    offhand: Option<LocalWeaponStats>,
    parser: &ModParser,
    ctx: &EvalContext,
    mod_db: &ModDb,
) {
    let Some(main) = weapon else {
        return;
    };
    let store = mod_db.overlay(&[]);
    let battlemage = if store.flag(parser.stats.battlemage, ctx) { 1.0 } else { 0.0 };
    let spellblade = store
        .override_val(parser.stats.spellblade_pct, ctx, &mut NoopBreakdown)
        .filter(|_| main.mod_flags.contains(ModFlags::ONE_HAND | ModFlags::WEAPON_MELEE))
        .map_or(0.0, |pct| pct / 100.0 * if offhand.is_some() { 0.6 } else { 1.0 });
    let shares = [(Some(main), battlemage + spellblade), (offhand, spellblade)];
    for (w, share) in shares.into_iter().filter_map(|(w, share)| Some((w?, share))) {
        let scale = share * sk.damage_effectiveness;
        sk.energy_blade_share += scale;
        sk.base_phys_min += w.phys_min * scale;
        sk.base_phys_max += w.phys_max * scale;
        sk.base_fire_min += w.fire_min * scale;
        sk.base_fire_max += w.fire_max * scale;
        sk.base_cold_min += w.cold_min * scale;
        sk.base_cold_max += w.cold_max * scale;
        sk.base_lightning_min += w.lightning_min * scale;
        sk.base_lightning_max += w.lightning_max * scale;
        sk.base_chaos_min += w.chaos_min * scale;
        sk.base_chaos_max += w.chaos_max * scale;
    }
}
