use std::hash::{Hash, Hasher};

use redux_calc::{CalcOutput, CalcedBase, FullDps, RepeatMode, SkillInput};
use redux_core::Game;
use redux_data::display_stats::Answered;
use redux_mods::parser::is_minion_limit;
use redux_mods::{KeywordFlags, ModFlags, ModParser, ModTag, ModType, Modifier};
use rustc_hash::{FxHashMap, FxHasher};
use serde_json::{json, Map, Value};

use super::extras::{totem_placement_time, totem_uses, traps_of_mines, unused_cooldown};
use super::Character;
use crate::bridge::breakdown::is_passive;
use crate::{ActorOutputs, Outputs};

pub(super) const SHOWN: &[&str] = &[
    "AftershockArea",
    "AlwaysEvade",
    "AncestralBoostAreaOfEffect",
    "AreaOfEffectRadius",
    "BrandAttachmentRange",
    "ChaosDegen",
    "ColdDegen",
    "CooldownRecovery",
    "Darkness",
    "DarknessEffect",
    "Devotion",
    "EnergyShieldCanOverflow",
    "EnergyShieldDegen",
    "EnergyShieldRecovery",
    "Every2UseManaCostRefund",
    "ExtraSpirit",
    "ExtraSpiritReserved",
    "FireDegen",
    "FistOfWarIncAoE",
    "LifeCanOverflow",
    "LifeDegen",
    "LifeRecovery",
    "LightningDegen",
    "ManaCanOverflow",
    "ManaDegen",
    "ManaRecovery",
    "MeleeEvadeChance",
    "MeleeEvasion",
    "MeleeWeaponRange",
    "MeleeWeaponRangeMetre",
    "MineLayingSpeed",
    "MineThrowCount",
    "Nightguard",
    "PhysicalDegen",
    "ProjectileEvadeChance",
    "ProjectileEvasion",
    "ReloadSpeed",
    "CannotRepeat",
    "RepeatCount",
    "RepeatFinalAreaOfEffect",
    "LightRadius",
    "LightRadiusAppliesToAreaOfEffect",
    "RepeatAreaOfEffect",
    "RepeatPerRepeatAreaOfEffect",
    "SealRepeatPenalty",
    "ReservedNightguard",
    "SpellBlockChanceIsLucky",
    "SpellBlockChanceIsUnlucky",
    "ReservationMultiplier",
    "Reserved",
    "SealCount",
    "SealGainFrequency",
    "SealGainInterval",
    "SpellEvadeChance",
    "SpellEvasion",
    "SpellProjectileEvadeChance",
    "SpellProjectileEvasion",
    "SpiritReservationEfficiency",
    "SpiritReserved",
    "TotemPlacementSpeed",
    "TrapThrowCount",
    "TrapThrowingSpeed",
    "Tribute",
    "UnarmedRange",
    "UnarmedRangeMetre",
    "UseMaxUnleash",
    "WardRecovery",
];

/// The numbers of an actor, the stats PoB leaves out, and the flags that are set.
#[derive(Clone, Debug, Default)]
pub(crate) struct Compared {
    values: FxHashMap<&'static str, f64>,
    none: Vec<&'static str>,
    set: Vec<&'static str>,
    unusable: bool,
    /// Numbers that are PoB's times something that stays the same.
    ratios: Vec<(&'static str, f64)>,
}

impl Compared {
    fn numbers(known: &ActorOutputs) -> Self {
        let values = known.own.iter().filter(|(name, _)| !name.starts_with("Step")).map(|(&name, &value)| (name, value)).collect();
        Self { values, ..Self::default() }
    }

    fn put(&mut self, name: &'static str, value: f64) {
        if !value.is_nan() {
            self.values.insert(name, value);
        }
    }

    /// PoB has no number at all where it would be zero.
    fn put_or_none(&mut self, name: &'static str, value: f64) {
        if value == 0.0 {
            self.values.remove(name);
            self.none.push(name);
        } else {
            self.put(name, value);
        }
    }

    /// PoB gives what a hit gains or what each second gains, never both.
    fn one_of_the_gains(&mut self) {
        for (stats, others) in [(LEECH_PER_HIT, LEECH_PER_SECOND), (LEECH_PER_SECOND, LEECH_PER_HIT)] {
            if stats.iter().all(|stat| self.values.contains_key(stat)) {
                self.none.extend(others);
            }
        }
    }

    /// PoB hides a row whose stat equals another, so rounding must not part equal stats.
    fn keep_equal(&mut self) {
        let get = |c: &Self, name: &str| c.values.get(name).copied();
        for &(name, sources) in EQUALS {
            let Some(value) = get(self, name) else { continue };
            let sum = get(self, "TotalDPS").map(|total| total + get(self, "TotalDot").unwrap_or(0.0)).filter(|_| name == "CombinedDPS");
            let found = sum.into_iter().chain(sources.iter().filter_map(|source| get(self, source)));
            let mut equal = found.filter(|other| (other - value).abs() <= 1e-9 * value.abs().max(other.abs()));
            if let Some(other) = equal.next() {
                self.values.insert(name, other);
            }
        }
    }

    fn flag(&mut self, name: &'static str, set: bool) {
        if set {
            self.set.push(name);
        } else {
            self.none.push(name);
        }
    }
}

const BRAND_RANGE_METRES: f64 = 3.0;

const LEECH_PER_HIT: [&str; 3] = ["LifeLeechGainPerHit", "ManaLeechGainPerHit", "EnergyShieldLeechGainPerHit"];
const LEECH_PER_SECOND: [&str; 3] = ["LifeLeechGainRate", "ManaLeechGainRate", "EnergyShieldLeechGainRate"];

const EQUALS: &[(&str, &[&str])] = &[
    ("AverageDamage", &["TotalDPS"]),
    ("TotalDotDPS", &["TotalDot", "TotalPoisonDPS", "CausticGroundDPS", "TotalIgniteDPS", "IgniteDPS", "BurningGroundDPS", "BleedDPS", "ImpaleDPS"]),
    ("WithBleedDPS", &["TotalDPS"]),
    ("WithIgniteDPS", &["TotalDPS"]),
    ("WithPoisonDPS", &["TotalDPS"]),
    ("WithImpaleDPS", &["TotalDPS"]),
    ("CombinedDPS", &["WithPoisonDPS", "WithIgniteDPS", "WithBleedDPS", "WithImpaleDPS"]),
    ("CombinedAvg", &["AverageDamage", "WithPoisonDPS", "WithIgniteDPS", "WithBleedDPS"]),
    ("CritChance", &["PreEffectiveCritChance"]),
];

struct Damage {
    base: f64,
    can_stack: [bool; 3],
    shows_average: bool,
}

fn damage(c: &mut Compared, out: &CalcOutput, game: Game, dealt: Damage) {
    let Damage { base, can_stack, shows_average } = dealt;
    let total_dot = out.skill_dot_dps - out.decay_dps;
    c.put("TotalDot", total_dot);
    c.put_or_none("WithDotDPS", if total_dot > 0.0 { base + total_dot } else { 0.0 });
    c.put_or_none("DecayDPS", out.decay_dps);
    c.put_or_none("BurningGroundDPS", out.burning_ground_dps);
    c.put_or_none("CausticGroundDPS", out.caustic_ground_dps);
    let ailments = [
        ("BleedDPS", "BleedDamage", "TotalBleedDPS", "WithBleedDPS", out.bleed_dps),
        ("IgniteDPS", "IgniteDamage", "TotalIgniteDPS", "WithIgniteDPS", out.ignite_dps),
        ("PoisonDPS", "PoisonDamage", "TotalPoisonDPS", "WithPoisonDPS", out.poison_dps),
    ];
    let stacked = out.hit_source.every_stack_dps.unwrap_or([out.bleed_dps, out.ignite_dps, out.poison_dps]);
    for (((name, per_hit, total, with, dps), can_stack), every_stack) in ailments.into_iter().zip(can_stack).zip(stacked) {
        c.values.remove(name);
        if dps == 0.0 {
            c.none.extend([name, per_hit, total]);
            c.put(with, base);
        } else if name == "PoisonDPS" && game == Game::Poe1 {
            c.put(total, dps);
            if let Some([per_second, whole]) = out.hit_source.single_poison {
                c.put(name, per_second);
                c.put(per_hit, whole);
            }
            if !shows_average {
                c.put(with, base + dps);
            }
        } else {
            c.put(name, dps);
            if !can_stack {
                c.none.push(total);
            } else if game == Game::Poe2 {
                c.put(total, every_stack);
            }
            if !shows_average && (!can_stack || game == Game::Poe2) {
                c.put(with, base + if can_stack { every_stack } else { dps });
            }
        }
    }
    let share = |multiplier: f64| if multiplier > 1.0 { multiplier } else { 1.0 };
    let cull = share(out.hit_source.own_cull_multiplier);
    let reserved = share(out.hit_source.cull_multiplier) / cull;
    let before = out.combined_dps / cull / reserved;
    c.put("CullingDPS", before * (cull - 1.0));
    c.put("ReservationDPS", if reserved > 1.0 + 1e-12 { before * (reserved - 1.0) } else { 0.0 });
}

fn average(c: &mut Compared, game: Game, out: &CalcOutput, dealt: f64, shows_average: bool, can_stack: [bool; 3]) {
    if !shows_average {
        c.put("CombinedAvg", dealt);
        return;
    }
    if game == Game::Poe1 && out.poison_dps > 0.0 {
        return;
    }
    let [bleed_stacks, ignite_stacks, poison_stacks] = can_stack;
    let mut total = dealt;
    for (dps, whole, with, stacks) in [
        (out.bleed_dps, "BleedDamage", "WithBleedDPS", bleed_stacks && game == Game::Poe2),
        (out.poison_dps, "PoisonDamage", "WithPoisonDPS", poison_stacks),
        (out.ignite_dps, "IgniteDamage", "WithIgniteDPS", ignite_stacks),
    ] {
        if dps == 0.0 {
            continue;
        }
        let Some(&damage) = c.values.get(whole) else { return };
        if stacks {
            total = dealt + damage;
        } else {
            total += damage;
            c.put(with, dealt + damage);
        }
    }
    let impaled = if game == Game::Poe1 { out.impale_dps } else { 0.0 };
    c.put("CombinedAvg", total + impaled);
}

fn thrown(skill: &SkillInput) -> [bool; 2] {
    [(ModFlags::TRAP, KeywordFlags::TRAP), (ModFlags::MINE, KeywordFlags::MINE)]
        .map(|(flag, keyword)| skill.flags.contains(flag) || skill.keyword_flags.contains(keyword))
}

pub(super) fn repeats(read: &Character, skill: &SkillInput) -> f64 {
    if skill.never_repeats || skill.is_channeled || read.flag("CannotRepeat") { 0.0 } else { read.base("RepeatCount") }
}

/// How often PoB charges the cost of the skill, or nothing when only PoB knows.
fn uses_per_second(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    let skill = &base.skill;
    let step = |name: &str| read.known.get(name);
    let cooldown = step("StepCooldown").filter(|&cooldown| cooldown > 0.0);
    if skill.flags.contains(ModFlags::TOTEM) {
        return None;
    }
    if out.speed <= 0.0 && cooldown.is_none() {
        return Some(0.0);
    }
    if let [_, true] | [true, _] = thrown(skill) {
        return match (thrown(skill), cooldown) {
            (_, Some(cooldown)) => Some(1.0 / cooldown),
            ([true, true], None) => None,
            _ => step("StepThrowTime").map(|time| 1.0 / time),
        };
    }
    if read.flag("HasSeals") && read.flag("UseMaxUnleash") {
        return None;
    }
    if skill.crossbow_reload_time > 0.0 {
        return step("StepReloadsPerSecond");
    }
    let rate = if out.speed > 0.0 { out.speed } else { 1.0 / cooldown? };
    Some(rate / (1.0 + repeats(read, skill)))
}

fn timing(c: &mut Compared, read: &Character, base: &CalcedBase, out: &CalcOutput) {
    let skill = &base.skill;
    let [traps, mines] = thrown(skill);
    let step = |name: &str| read.known.get(name);
    let mut put = |name: &'static str, value: Option<f64>| {
        if let Some(value) = value.filter(|value| value.is_finite()) {
            c.put(name, value);
        }
    };
    put(if traps { "TrapCooldown" } else { "Cooldown" }, step("StepCooldown"));
    if traps != mines {
        let [time, count] = if traps { ["TrapThrowingTime", "TrapThrowCount"] } else { ["MineLayingTime", "MineThrowCount"] };
        put(time, step("StepThrowTime"));
        put(count, step("StepThrowCount"));
    }
    if out.hit_source.hit_speed > 0.0 {
        put("HitSpeed", Some(out.hit_source.hit_speed));
        put("HitTime", Some(1.0 / out.hit_source.hit_speed));
    }
    // PoB keeps the time of a triggered attack with each hand, where no rule looks.
    if skill.trigger_rate.is_some() && !skill.is_attack && out.speed > 0.0 {
        put("TriggerTime", Some(1.0 / out.speed));
    }
    put("FiringRate", step("StepFiringRate"));
    put("ReloadTime", step("StepReloadTime"));
    let seals = step("StepSealInterval").zip(step("StepSealCount"));
    put("SealCooldown", seals.map(|(interval, _)| interval));
    put("SealMax", seals.map(|(_, count)| count));
    put("TimeMaxSeals", seals.map(|(interval, count)| interval * count));
    if skill.flags.contains(ModFlags::TOTEM) {
        let placed = read.scale(&["TotemPlacementSpeed"]) * out.action_speed_mod;
        c.ratios.push(("TotemPlacementTime", 1.0 / placed));
        if out.speed > 0.0 {
            let per_second = placed / (1.0 + repeats(read, skill));
            c.ratios.push(("ManaPerSecondCost", out.mana_cost * per_second));
            c.ratios.push(("ESPerSecondCost", out.mana_cost * per_second));
            c.ratios.push(("LifePerSecondCost", out.life_cost * per_second));
        }
    }
}

fn costs(c: &mut Compared, read: &Character, base: &CalcedBase, out: &CalcOutput) {
    let shield_pays = base.game == Game::Poe1 && read.flag("EnergyShieldProtectsMana");
    c.flag("ManaHasCost", out.mana_cost > 0.0);
    c.flag("LifeHasCost", out.life_cost > 0.0);
    if base.game == Game::Poe2 && !base.skill.has_cost {
        for name in ["ManaCost", "LifeCost"] {
            c.put_or_none(name, 0.0);
        }
    }
    if SHIELD_COSTS.iter().any(|name| read.base(name) != 0.0 || read.flag(name)) {
        return;
    }
    let rate = uses_per_second(read, base, out).filter(|_| !base.skill.costs_mana_per_second);
    let unsure = rate.is_none();
    let refunded = if base.game == Game::Poe1 && !shield_pays && read.flag("Every2UseManaCostRefund") { 0.5 } else { 1.0 };
    let (mana, life) = (out.mana_cost * rate.unwrap_or(1.0) * refunded, out.life_cost * rate.unwrap_or(1.0));
    let (from_mana, from_shield) = if shield_pays { (0.0, mana) } else { (mana, 0.0) };
    for (cost, has, value) in [
        ("ManaPerSecondCost", "ManaPerSecondHasCost", from_mana),
        ("LifePerSecondCost", "LifePerSecondHasCost", life),
        ("ESPerSecondCost", "ESPerSecondHasCost", from_shield),
    ] {
        if !unsure || value == 0.0 && !base.skill.costs_mana_per_second {
            c.put(cost, value);
        }
        c.flag(has, value > 0.0);
    }
}

fn burst(c: &mut Compared, read: &Character, base: &CalcedBase, out: &CalcOutput) {
    let skill = &base.skill;
    let both_hands = skill.off_hand.is_some() && skill.hits_with_both_weapons;
    if base.game == Game::Poe2 {
        let strikes = read.known.get("StepStrikes").unwrap_or(1.0);
        if strikes > 1.0 && skill.ancestors_copy {
            return;
        }
        let repeats = repeats(read, skill);
        let sealed = read.flag("HasSeals") && read.flag("DamageSeal") && !read.flag("NoRepeatBonuses");
        let hits = if strikes > 1.0 {
            strikes
        } else if repeats > 0.0 {
            1.0 + repeats
        } else if let Some(repeats) = read.known.get("SealRepeats") {
            1.0 + repeats
        } else if sealed {
            read.base("SealCount")
        } else {
            1.0
        };
        let hits = if both_hands { hits * 2.0 } else { hits };
        let kept = if sealed { read.scale(&["SealRepeatPenalty"]) } else { 1.0 };
        c.put("AverageBurstHits", hits);
        c.put("AverageBurstDamage", out.average_hit * (1.0 + (hits - 1.0) * kept));
        return;
    }
    let has_seals = read.flag("HasSeals") && skill.can_rapid_fire && !read.flag("NoRepeatBonuses");
    // PoB counts the repeats and seals of a burst for skills without a weapon only.
    if skill.is_attack {
        c.put("AverageBurstHits", 1.0);
        if let Some(hit) = burst_hit(read, base, out) {
            c.put("AverageBurstDamage", hit);
        }
        return;
    }
    let repeats = repeats(read, skill);
    let hits = match (repeats > 0.0, has_seals) {
        (true, _) => 1.0 + repeats,
        (false, true) => read.base("SealCount"),
        (false, false) => 1.0,
    };
    c.put("AverageBurstHits", hits);
    if let Some(hit) = burst_hit(read, base, out) {
        let kept = if has_seals { read.scale(&["SealRepeatPenalty"]) } else { 1.0 };
        c.put("AverageBurstDamage", hit + hit * (hits - 1.0) * kept);
    }
}

/// PoB overwrites the burst of the main hand with that of the off hand.
fn burst_hit(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    if base.skill.off_hand.is_some() { read.known.get("OffHand.AverageDamage") } else { Some(out.average_hit) }
}

fn area(c: &mut Compared, read: &Character, base: &CalcedBase) {
    let skill = &base.skill;
    if skill.radius_from_weapon {
        return;
    }
    let Some(radius) = skill.radius else {
        c.none.push("AreaOfEffectRadiusMetres");
        return;
    };
    let (increased, more) = area_growth(read, base);
    let grown = super::skill::area_scale(increased, more);
    let percent = ((100.0 * grown.sqrt()).floor() * read.scale(&["AreaOfEffectRadius"])).floor();
    c.put("AreaOfEffectRadiusMetres", ((radius + read.base("AreaOfEffect")) * percent / 100.0).floor() / 10.0);
}

pub(super) fn area_growth(read: &Character, base: &CalcedBase) -> (f64, f64) {
    let area = ["AreaOfEffect", "AreaOfEffectPrimary"];
    let step = |name: &str| read.known.get(name).unwrap_or(0.0);
    let mut context = read.context.clone();
    if let Some(added) = read.names.named_multiplier("AdditionalMeleeRange") {
        let [paces, metres] = if !base.skill.flags.contains(ModFlags::UNARMED) { ["MeleeWeaponRange", "MeleeWeaponRangeMetre"] } else { ["UnarmedRange", "UnarmedRangeMetre"] };
        context.set_stat_value(added, (read.base(paces) + 10.0 * read.base(metres)).round());
    }
    let read = &Character { context, ..*read };
    let boosted = if base.game == Game::Poe2 { step("StepBoostedUptime") } else { 0.0 };
    let light_share = read.base("LightRadiusAppliesToAreaOfEffect") / 100.0;
    let mut from_light = 0.0;
    if light_share != 0.0 {
        read.each_with_source(ModType::Inc, "LightRadius", |value, _| from_light += (value * light_share).floor());
    }
    let increased = read.inc(&area) + from_light + (read.base("FistOfWarIncAoE") * step("StepBoostedUptime") + 1e-9).floor() + repeated_area(read, base)
        + step("StepBoostedArea") + step("StepBoostedSkillArea") + step("StepTimeArea") + sealed_area(read, base) + read.inc(&["AncestralBoostAreaOfEffect"]) * boosted;
    (1.0 + increased / 100.0, read.more(&area) * (1.0 + step("StepExertedArea") / 100.0))
}

fn gains_seals(read: &Character) -> bool {
    read.flag("HasSeals") && !read.flag("NoRepeatBonuses")
}

fn sealed_area(read: &Character, base: &CalcedBase) -> f64 {
    let Some(cooldown) = read.known.get("StepSealCooldown").filter(|_| gains_seals(read) && read.flag("AreaSeal")) else { return 0.0 };
    let each = (read.scale(&["SealRepeatPenalty"]) - 1.0) * 100.0;
    if read.flag("UseMaxUnleash") {
        return read.base("SealCount") * each;
    }
    let casts = base.skill.base_speed * read.scale(&["Speed"]);
    (each / cooldown / casts * 100.0).round() / 100.0
}

fn repeated_area(read: &Character, base: &CalcedBase) -> f64 {
    let repeats = repeats(read, &base.skill);
    let always = read.inc(&["RepeatAreaOfEffect"]);
    let [each, last] = [read.inc(&["RepeatPerRepeatAreaOfEffect"]) * repeats, read.inc(&["RepeatFinalAreaOfEffect"])];
    match base.combat.options.repeats {
        RepeatMode::None => 0.0,
        _ if repeats <= 0.0 => 0.0,
        RepeatMode::Average => each / 2.0 + (last + always * repeats) / (1.0 + repeats),
        _ => each + last + always,
    }
}

fn whole(value: f64) -> f64 {
    if (value - value.round()).abs() <= 1e-9 { value.round() } else { value }
}

fn defences(c: &mut Compared, read: &Character, game: Game, out: &CalcOutput) {
    let against = ["StepMeleeEvade", "StepProjectileEvade", "StepSpellEvade", "StepSpellProjectileEvade"];
    let against = against.map(|name| whole(read.known.get(name).unwrap_or(0.0) * 100.0));
    for (name, chance) in ["MeleeEvadeChance", "ProjectileEvadeChance", "SpellEvadeChance", "SpellProjectileEvadeChance"].into_iter().zip(against) {
        c.put(name, chance);
    }
    let [melee, others @ ..] = against;
    let splits = if game == Game::Poe1 { others[0] != melee } else { others.iter().all(|&other| other != melee) };
    if !read.flag("AlwaysEvade") {
        c.flag("splitEvade", splits);
        c.flag("noSplitEvade", !splits && out.evade_chance > 0.0);
    }
    c.flag("ChaosInoculation", read.flag("ChaosInoculation"));
    if let Some(&reduction) = c.values.get("PhysicalDamageReduction") {
        // The tooltip cuts the decimals off, so the last bit has to be PoB's.
        c.put("PhysicalDamageReduction", 100.0 - (1.0 - whole(reduction) / 100.0) * 100.0);
    }
    if let Some(evade) = c.values.get_mut("EvadeChance") {
        *evade = whole(*evade);
    }
    let unusual_blocks = ["SpellBlockChanceIsLucky", "SpellBlockChanceIsUnlucky"].iter().any(|name| read.flag(name));
    if game == Game::Poe2 && !unusual_blocks {
        c.put("EffectiveSpellBlockChance", out.spell_block_chance);
        let night = read.base("Nightguard") * (1.0 + read.inc(&["Nightguard"]) / 100.0);
        c.put("Nightguard", night);
        c.put("ReservedNightguard", read.base("ReservedNightguard").min(night));
    }
    if !read.flag("LifeCanOverflow") {
        c.none.push("LifeOverflow");
    }
    if !read.flag("EnergyShieldCanOverflow") {
        c.none.push("EnergyShieldOverflow");
    }
    if game == Game::Poe2 && !read.flag("ManaCanOverflow") {
        c.put("ManaOverflow", 0.0);
        c.put("ManaWithOverflow", out.mana_unreserved);
    }
    c.flag("CappingES", out.es_recovery_cap < out.energy_shield);
    c.put("Devotion", read.base("Devotion"));
    c.put("Tribute", read.base("Tribute"));
}

pub(super) fn compared(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Compared {
    let skill = &base.skill;
    let mut c = Compared::numbers(read.known);
    if skill.is_attack {
        c.values.remove("AverageHit");
        c.none.push("AverageHit");
    }
    c.put("AverageDamage", out.average_hit);
    for (name, value) in [
        ("PhysicalMaximumHitTaken", out.physical_max_hit),
        ("FireMaximumHitTaken", out.fire_max_hit),
        ("ColdMaximumHitTaken", out.cold_max_hit),
        ("LightningMaximumHitTaken", out.lightning_max_hit),
        ("ChaosMaximumHitTaken", out.chaos_max_hit),
    ] {
        c.put(name, value);
    }
    let hands = ["MainHand.PreEffectiveCritChance", "OffHand.PreEffectiveCritChance"].map(|name| read.known.get(name));
    if let [Some(main), Some(off)] = hands {
        c.put("PreEffectiveCritChance", (main + off) / 2.0);
    }
    burst(&mut c, read, base, out);
    c.one_of_the_gains();
    let dealt = if skill.show_average { out.average_hit } else { out.hit_dps };
    let stacks = out.hit_source.strongest_share.map(|share| share < 1.0);
    damage(&mut c, out, base.game, Damage { base: dealt, can_stack: stacks, shows_average: skill.show_average });
    c.flag("showAverage", skill.show_average);
    let one_hand = hands.iter().flatten().count() < 2;
    if one_hand {
        let poison = (base.game == Game::Poe2).then_some(("PoisonDPS", "PoisonDuration", "PoisonDamage"));
        for (dps, duration, whole) in [("BleedDPS", "BleedDuration", "BleedDamage"), ("IgniteDPS", "IgniteDuration", "IgniteDamage")].into_iter().chain(poison) {
            if let (Some(dps), Some(duration)) = (c.values.get(dps).copied(), read.known.get(duration)) {
                c.put(whole, dps * duration);
            }
        }
    }
    if out.copied_damage == 0.0 {
        average(&mut c, base.game, out, dealt, skill.show_average, stacks);
    }
    if base.game == Game::Poe1 {
        c.put_or_none("MirageDPS", out.mirage_hit_dps + out.mirage_dot_dps);
        impale(&mut c, out, dealt);
    }
    costs(&mut c, read, base, out);
    area(&mut c, read, base);
    if let Some(cooldown) = read.known.get("StepSealCooldown").filter(|_| gains_seals(read)) {
        let most = read.base("SealCount");
        c.put("SealCooldown", cooldown);
        c.put("SealMax", most);
        c.put("TimeMaxSeals", cooldown * most);
    }
    timing(&mut c, read, base, out);
    if skill.is_brand && base.game == Game::Poe1 {
        c.put("BrandAttachmentRangeMetre", BRAND_RANGE_METRES * read.scale(&["BrandAttachmentRange"]));
    }
    if base.game == Game::Poe2 && !read.flag("ManaCanOverflow") {
        c.put("ManaOverflow", 0.0);
        c.put("ManaWithOverflow", out.mana_unreserved);
    }
    defences(&mut c, read, base.game, out);
    let hurts_itself = DEGEN_BASES.iter().any(|name| read.base(name) != 0.0);
    if !hurts_itself {
        c.none.extend(NET_STATS);
    }
    if let Some(&share) = c.values.get("MovementSpeedWhileUsingSkillPercent") {
        c.put_or_none("MovementSpeedWhileUsingSkill", share / 100.0 * out.movement_speed_mod);
    }
    c.keep_equal();
    if skill.unusable || read.flag("DisableSkill") && !read.flag("EnableSkill") {
        c.unusable = true;
        c.put("CombinedDPS", 0.0);
    }
    for name in ["sharedGuardAbsorb", "Rage"] {
        let value = c.values.get(name).copied().unwrap_or(0.0);
        c.put_or_none(name, value);
    }
    c
}

fn impale(c: &mut Compared, out: &CalcOutput, dealt: f64) {
    c.put_or_none("WithImpaleDPS", if out.impales { dealt + out.impale_dps } else { 0.0 });
    c.put_or_none("ImpaleDPS", out.impale_dps);
}

pub(super) fn compared_minion(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Compared {
    let game = base.game;
    let mut c = Compared::numbers(read.known);
    c.one_of_the_gains();
    timing(&mut c, read, base, out);
    c.put("LifeRegenRecovery", out.life_regen);
    c.put("EnergyShieldRegenRecovery", out.es_regen);
    if game == Game::Poe1 {
        impale(&mut c, out, out.hit_dps);
    }
    let stacks = out.hit_source.strongest_share.map(|share| share < 1.0);
    damage(&mut c, out, game, Damage { base: out.hit_dps, can_stack: stacks, shows_average: false });
    c.put("TotalDotDPS", out.total_dot_dps);
    c.keep_equal();
    c.unusable = base.skill.unusable;
    c
}

/// Stats PoB has only for a skill the character can use.
const OF_USABLE_SKILL: &[&str] = &[
    "AccuracyHitChanceUncapped",
    "ActiveMinionLimit",
    "AreaOfEffectRadiusMetres",
    "AverageBurstDamage",
    "AverageBurstHits",
    "AverageDamage",
    "AverageHit",
    "BleedDPS",
    "BleedDamage",
    "BrandAttachmentRangeMetre",
    "BrandTicks",
    "BurningGroundDPS",
    "CausticGroundDPS",
    "ChannelTime",
    "ChannelTimeToTrigger",
    "CombinedAvg",
    "CombinedAvgToMonsterLife",
    "ComboDPS",
    "Cooldown",
    "CorruptingBloodDPS",
    "CritBifurcates",
    "CritChance",
    "CritForks",
    "CritMultiplier",
    "CullingDPS",
    "DecayDPS",
    "ExplodeChance",
    "FiringRate",
    "HitChance",
    "HitSpeed",
    "HitTime",
    "IgniteDPS",
    "IgniteDamage",
    "ImpaleDPS",
    "KineticFusilladeMaxEffectiveAPS",
    "LifeHasCost",
    "LifeCost",
    "ManaCost",
    "ManaHasCost",
    "MineLayingTime",
    "MineThrowCount",
    "MirageBurningGroundDPS",
    "MirageCausticGroundDPS",
    "MirageDPS",
    "MovementSpeedWhileUsingSkill",
    "MovementSpeedWhileUsingSkillPercent",
    "PoisonDPS",
    "PoisonDamage",
    "PreEffectiveCritChance",
    "PreciseTechnique",
    "PvPTotalTakenHit",
    "PvpAverageDamage",
    "PvpAverageHit",
    "PvpTotalDPS",
    "QuantityMultiplier",
    "ReloadTime",
    "ReservationDPS",
    "ReserveDuration",
    "SealCooldown",
    "SealMax",
    "SoulGainPreventionDuration",
    "Speed",
    "StoredUses",
    "StormfireDPS",
    "SustainableTrauma",
    "TimeMaxSeals",
    "TotalBleedDPS",
    "TotalDPS",
    "TotalDot",
    "TotalDotDPS",
    "TotalIgniteDPS",
    "TotalPoisonDPS",
    "TotemPlacementTime",
    "TrapCooldown",
    "TrapThrowCount",
    "TrapThrowingTime",
    "TriggerTime",
    "WarcryCastTime",
    "WithBleedDPS",
    "WithDotDPS",
    "WithIgniteAverageDamage",
    "WithIgniteDPS",
    "WithImpaleDPS",
    "WithPoisonDPS",
    "enemyHasSpellBlock",
    "showTotalDotDPS",
];
const LEECH: &[&str] = &[
    "CannotLeechEnergyShield",
    "CannotLeechLife",
    "CannotLeechMana",
    "CannotRecoverLifeOutsideLeech",
    "ChaosDamageLifeLeech",
    "ColdDamageLifeLeech",
    "DamageEnergyShieldLeech",
    "DamageLeech",
    "DamageLifeLeech",
    "DamageManaLeech",
    "ElementalDamageEnergyShieldLeech",
    "ElementalDamageLifeLeech",
    "ElementalDamageManaLeech",
    "EnergyShieldLeechRate",
    "EnergyShieldOnHit",
    "FireDamageLifeLeech",
    "GhostReaver",
    "InstantEnergyShieldLeech",
    "InstantLifeLeech",
    "InstantManaLeech",
    "LifeLeechBasedOnChaosDamage",
    "LifeLeechRate",
    "LifeOnHit",
    "LightningDamageLifeLeech",
    "ManaLeechRate",
    "ManaLeechRecoversEnergyShield",
    "ManaOnHit",
    "MaxEnergyShieldLeechInstance",
    "MaxEnergyShieldLeechRate",
    "MaxLifeLeechInstance",
    "MaxLifeLeechRate",
    "MaxManaLeechInstance",
    "MaxManaLeechRate",
    "PhysicalDamageLifeLeech",
    "PhysicalDamageManaLeech",
];
fn gives_leech(name: &str) -> bool {
    name.ends_with("OnHit") || name.ends_with("Leech") && !name.starts_with("Instant")
}
const DEGEN_BASES: &[&str] = &[
    "PhysicalDegen",
    "FireDegen",
    "ColdDegen",
    "LightningDegen",
    "ChaosDegen",
    "LifeAndEnergyShieldLostPerChaosSkill",
    "SelfIgniteFromCrit",
];
const DEGEN: &[&str] =
    &["LifeDegen", "ManaDegen", "EnergyShieldDegen", "PhysicalDegen", "FireDegen", "ColdDegen", "LightningDegen", "ChaosDegen"];
const LEECH_STATS: &[&str] = &[
    "EnergyShieldLeechAmountPerHit",
    "EnergyShieldLeechAmountTotal",
    "EnergyShieldLeechDuration",
    "EnergyShieldLeechGainPerHit",
    "EnergyShieldLeechGainRate",
    "EnergyShieldLeechRateTotal",
    "LifeLeechAmountPerHit",
    "LifeLeechAmountTotal",
    "LifeLeechDuration",
    "LifeLeechGainPerHit",
    "LifeLeechGainRate",
    "LifeLeechRateTotal",
    "ManaLeechAmountPerHit",
    "ManaLeechAmountTotal",
    "ManaLeechDuration",
    "ManaLeechGainPerHit",
    "ManaLeechGainRate",
    "ManaLeechRateTotal",
];
const NET_STATS: &[&str] =
    &["NetEnergyShieldRegen", "NetLifeRegen", "NetManaRegen", "NetWardRegen", "TotalBuildDegen", "TotalNetRegen"];

const OTHER_COSTS: &[&str] = &[
    "ESCost",
    "ESHasCost",
    "ESPercentCost",
    "ESPercentHasCost",
    "ESPercentPerSecondCost",
    "ESPercentPerSecondHasCost",
    "LifePercentCost",
    "LifePercentHasCost",
    "LifePercentPerSecondCost",
    "LifePercentPerSecondHasCost",
    "ManaPercentCost",
    "ManaPercentHasCost",
    "ManaPercentPerSecondCost",
    "ManaPercentPerSecondHasCost",
    "RageCost",
    "RageHasCost",
    "RagePerSecondCost",
    "RagePerSecondHasCost",
    "SoulCost",
    "SoulHasCost",
    "WardCost",
    "WardHasCost",
    "WardPerSecondCost",
    "WardPerSecondHasCost",
    "WardPercentCost",
    "WardPercentHasCost",
];
const USE_COST_STATS: &[&str] = &[
    "ESPerSecondCost",
    "ESPerSecondHasCost",
    "LifePerSecondCost",
    "LifePerSecondHasCost",
    "ManaPerSecondCost",
    "ManaPerSecondHasCost",
];
const COST_MODS: &[&str] = &[
    "BaseManaCostAsLifeCost",
    "BaseManaCostOverride",
    "Cost",
    "CostESInsteadOfManaOrLife",
    "ManaCostAsEnergyShieldCost",
    "ManaCostAsLifeCost",
    "ManaCostNoMult",
    "SpellCostESInsteadOfMana",
    "CostEfficiency",
    "CostLifeInsteadOfMana",
    "HybridManaAndLifeCost_Life",
    "LifeCost",
    "LifeCostBase",
    "LifeCostEfficiency",
    "ManaCost",
    "ManaCostBase",
    "ManaCostEfficiency",
    "RepeatCount",
    "SupportManaMultiplier",
];
const LEECH_DURATIONS: &[&str] = &["EnergyShieldLeechDuration", "LifeLeechDuration", "ManaLeechDuration"];
const SHIELD_COSTS: &[&str] = &["CostESInsteadOfManaOrLife", "ManaCostAsEnergyShieldCost", "SpellCostESInsteadOfMana"];
const USE_SPEEDS: &[&str] = &["EnergyShieldProtectsMana", "MineLayingSpeed", "TotemPlacementSpeed", "TrapThrowingSpeed", "WarcrySpeed"];
const OTHER_COST_MODS: &[&str] = &[
    "CostESInsteadOfManaOrLife",
    "CostLifeInsteadOfMana",
    "CostRageInsteadOfSouls",
    "ESCostBase",
    "ESPercentCostBase",
    "LifePercentCostBase",
    "ManaCostAsEnergyShieldCost",
    "ManaPercentCostBase",
    "RageCostBase",
    "SpellCostESInsteadOfMana",
    "WardCostAsPercentOfLifeCost",
    "WardCostAsPercentOfManaCost",
    "WardCostBase",
];
const MINION_LIMITS: &[&str] = &[
    "ActiveAnimatedWeaponLimit",
    "ActiveArbalistLimit",
    "ActiveBeastMinionLimit",
    "ActiveGolemLimit",
    "ActiveHivebornLimit",
    "ActiveHolyRelicLimit",
    "ActiveInfernalHoundLimit",
    "ActiveLivingLightningLimit",
    "ActiveMinionLimit",
    "ActivePhantasmLimit",
    "ActiveRagingSpiritLimit",
    "ActiveReaperLimit",
    "ActiveSentinelOfAbsolutionLimit",
    "ActiveSentinelOfDominanceLimit",
    "ActiveSentinelOfPurityLimit",
    "ActiveSkeletonLimit",
    "ActiveSkitteringStoneLimit",
    "ActiveSpectreLimit",
    "ActiveSpiderLimit",
    "ActiveTigerLimit",
    "ActiveVoidSpawnLimit",
    "ActiveWolfLimit",
    "ActiveZombieLimit",
];
const MINION_REGEN: Unnamed = Unnamed {
    stats: &["LifeRegenRecovery", "EnergyShieldRegenRecovery"],
    mods: &[
        "LifeRegen",
        "LifeRegenPercent",
        "LifeRecoveryRate",
        "LifeRecovery",
        "NoLifeRegen",
        "EnergyShieldRegen",
        "EnergyShieldRegenPercent",
        "EnergyShieldRecoveryRate",
        "EnergyShieldRecovery",
        "ManaRegen",
        "LifeDegen",
    ],
    also: Also::Pools,
};

/// Any skill can inflict Decay, so PoB has none only while the skills stay the same.
const DECAY: Unnamed = Unnamed {
    stats: &["DecayInflictedTotal"],
    mods: &["DecayInflicted", "DecayInflictedPerSecond", "EnemyAlwaysDecayed"],
    also: Also::Gems,
};

#[derive(Clone, Copy, PartialEq)]
enum Also {
    Nothing,
    Timing,
    Costs,
    Pools,
    Hits,
    Gems,
    Reservations,
}

struct Unnamed {
    stats: &'static [&'static str],
    mods: &'static [&'static str],
    also: Also,
}

/// Stats the engine has no number for. PoB's own stands while everything it is made of stays the same.
const UNNAMED: &[Unnamed] = &[
    Unnamed {
        stats: &["AreaOfEffectRadiusMetres"],
        mods: &["AreaOfEffect", "AreaOfEffectPrimary", "AreaOfEffectRadius", "AftershockArea"],
        also: Also::Nothing,
    },
    Unnamed { stats: &["PresenceRadiusMetres"], mods: &["PresenceArea", "PresenceRadius"], also: Also::Nothing },
    Unnamed {
        stats: &["SpiritUnreserved", "SpiritUnreservedPercent"],
        mods: &[
            "Spirit",
            "SpiritReserved",
            "Reserved",
            "SpiritReservationEfficiency",
            "ReservationEfficiency",
            "ReservationMultiplier",
            "ExtraSpirit",
            "ExtraSpiritReserved",
        ],
        also: Also::Reservations,
    },
    Unnamed {
        stats: &["SpiritReservations"],
        mods: &[
            "SpiritReserved",
            "Reserved",
            "SpiritReservationEfficiency",
            "ReservationEfficiency",
            "ReservationMultiplier",
            "ExtraSpirit",
            "ExtraSpiritReserved",
        ],
        also: Also::Gems,
    },
    Unnamed {
        stats: &["Cooldown", "StoredUses", "TrapCooldown", "SealCooldown", "WarcryCastTime", "SealMax", "TimeMaxSeals"],
        mods: &["CooldownRecovery", "Duration", "SealGainFrequency", "SealGainInterval", "SealCount", "AdditionalCooldownUses", "WarcrySpeed"],
        also: Also::Timing,
    },
    Unnamed {
        stats: &["HitSpeed", "HitTime", "FiringRate", "ReloadTime", "ChannelTime", "ChannelTimeToTrigger", "TriggerTime", "KineticFusilladeMaxEffectiveAPS"],
        mods: &["Speed", "ReloadSpeed", "CooldownRecovery", "Duration", "PrimaryDuration"],
        also: Also::Timing,
    },
    Unnamed {
        stats: &["TotemPlacementTime", "TrapThrowingTime", "TrapThrowCount", "MineLayingTime", "MineThrowCount"],
        mods: &["TotemPlacementSpeed", "TrapThrowingSpeed", "TrapThrowCount", "MineLayingSpeed", "MineThrowCount", "Speed"],
        also: Also::Timing,
    },
    Unnamed {
        stats: &["CurrentDarkness"],
        mods: &["MaximumDarkness", "Darkness", "DarknessEffect", "Nightguard"],
        also: Also::Pools,
    },
    Unnamed { stats: &["BrandAttachmentRangeMetre", "BrandTicks"], mods: &["BrandAttachmentRange", "Duration", "PrimaryDuration"], also: Also::Timing },
    Unnamed { stats: NET_STATS, mods: DEGEN, also: Also::Pools },
    Unnamed { stats: LEECH_STATS, mods: LEECH, also: Also::Hits },
    Unnamed { stats: &["AverageBurstHits"], mods: &["RepeatCount", "RepeatPenalty", "SealCount", "HasSeals", "NoRepeatBonuses"], also: Also::Timing },
    Unnamed { stats: &["ActiveMinionLimit"], mods: MINION_LIMITS, also: Also::Nothing },
    Unnamed { stats: &["AccuracyHitChanceUncapped"], mods: &["Accuracy", "HitChance", "HitChanceCanExceed100"], also: Also::Hits },
    Unnamed { stats: &["Toughness"], mods: &["IncreasedLifeAppliesToToughness", "Life"], also: Also::Nothing },
    Unnamed { stats: LEECH_DURATIONS, mods: LEECH, also: Also::Nothing },
    Unnamed { stats: USE_COST_STATS, mods: COST_MODS, also: Also::Costs },
    Unnamed { stats: OTHER_COSTS, mods: OTHER_COST_MODS, also: Also::Costs },
    Unnamed {
        stats: &["LifeRecharge"],
        mods: &["EnergyShieldRechargeAppliesToLife", "EnergyShieldRecharge", "LifeRecoveryRate", "CannotRecoverLifeOutsideLeech"],
        also: Also::Pools,
    },
];

/// What PoB charges per second, when the rate of use is not known here but stays the same.
const USE_COSTS: &[(&str, &str, &str)] = &[
    ("ManaPerSecondCost", "ManaPerSecondHasCost", "ManaCost"),
    ("LifePerSecondCost", "LifePerSecondHasCost", "LifeCost"),
    ("ESPerSecondCost", "ESPerSecondHasCost", "ManaCost"),
];
/// What turns the regeneration of one resource into recovery of another. Flasks add theirs apart from these.
const RECOVERY: &[&str] = &[
    "EnergyShieldRecovery",
    "EnergyShieldRecoveryPerRegen",
    "LifeRecovery",
    "LifeRecoveryPerRegen",
    "LifeRegenerationRecoversEnergyShield",
    "ManaRecovery",
    "ManaRecoveryPerRegen",
    "ManaRegenerationRecoversEnergyShield",
    "ManaRegenerationRecoversLife",
    "WardRecovery",
    "WardRecoveryPerRegen",
];

const REQUIREMENTS: &[&str] = &[
    "GemAttributeRequirementsSatisfiedByHighestAttribute",
    "GlobalAttributeRequirements",
    "GlobalGemAttributeRequirements",
    "GlobalItemAttributeRequirements",
    "GlobalWeaponAttributeRequirements",
    "IgnoreAttributeRequirements",
    "IgnoreMainHandStrRequirement",
    "OmniscienceRequirements",
    "StrengthSatisfiesMeleeWeaponsAndSkills",
];

/// Stats PoB leaves out, or keeps at zero, for as long as the skill and these modifiers stay the same.
const LEFT_OUT: &[(&[&str], &[&str])] = &[
    (&["LifeRecharge"], &["EnergyShieldRechargeAppliesToLife"]),
    (&["LifeRecovery", "ManaRecovery", "EnergyShieldRecovery", "WardRecovery"], RECOVERY),
    (&["ReqOmni"], &["OmniscienceRequirements"]),
    (&["Toughness"], &["IncreasedLifeAppliesToToughness"]),
    (&["CritBifurcates", "CritForks"], &["BifurcateCrit", "ForkCrit"]),
    (&["AccuracyHitChanceUncapped"], &["HitChanceCanExceed100"]),
    (&["CurrentDarkness"], &["PlayerHasDarkness", "MaximumDarkness"]),
    (OTHER_COSTS, OTHER_COST_MODS),
    (LEECH_STATS, LEECH),
    (NET_STATS, DEGEN),
    (
        &[
            "ActiveMinionLimit",
            "BrandAttachmentRangeMetre",
            "BrandTicks",
            "ChannelTime",
            "ChannelTimeToTrigger",
            "CombinedAvgToMonsterLife",
            "ComboDPS",
            "Cooldown",
            "CorruptingBloodDPS",
            "AreaOfEffectRadiusMetres",
            "ExplodeChance",
            "FiringRate",
            "HitSpeed",
            "HitTime",
            "KineticFusilladeMaxEffectiveAPS",
            "MineLayingTime",
            "MineThrowCount",
            "MirageBurningGroundDPS",
            "MirageCausticGroundDPS",
            "PreciseTechnique",
            "PvPTotalTakenHit",
            "PvpAverageDamage",
            "PvpAverageHit",
            "PvpTotalDPS",
            "QuantityMultiplier",
            "ReloadTime",
            "ReserveDuration",
            "SealCooldown",
            "SealMax",
            "SoulGainPreventionDuration",
            "StoredUses",
            "StormfireDPS",
            "SustainableTrauma",
            "TimeMaxSeals",
            "TotemPlacementTime",
            "TrapCooldown",
            "TrapThrowCount",
            "TrapThrowingTime",
            "TriggerTime",
            "WarcryCastTime",
            "WithIgniteAverageDamage",
            "enemyHasSpellBlock",
            "showTotalDotDPS",
        ],
        &[],
    ),
];

pub(super) fn names() -> impl Iterator<Item = &'static str> {
    let unnamed = UNNAMED.iter().map(|unnamed| unnamed.mods).filter(|&mods| mods != MINION_LIMITS).flatten();
    let left_out = LEFT_OUT.iter().flat_map(|(_, mods)| *mods);
    SHOWN.iter().chain(unnamed).chain(left_out).chain(MINION_REGEN.mods).chain(DECAY.mods).chain(REQUIREMENTS).copied()
}

/// What the skill is, apart from its numbers.
fn kind(skill: &SkillInput, has_weapon: bool) -> String {
    let parts = [
        skill.is_attack,
        skill.is_spell,
        skill.is_triggered,
        skill.is_channeled,
        skill.is_brand,
        skill.is_minion,
        skill.show_average,
        skill.has_own_channel_time,
        skill.hits_with_both_weapons,
        skill.crossbow_reload_time > 0.0,
        skill.cooldown > 0.0,
        skill.mirage_count > 0.0,
        skill.trigger_rate.is_some(),
        skill.explode_chance.is_some(),
        skill.charge_time.is_some(),
        skill.off_hand.is_some(),
        skill.meta_trigger.is_some(),
        skill.link_trigger.is_some(),
        skill.event_trigger.is_some(),
        has_weapon,
    ];
    let of_weapon = ModFlags::AXE
        | ModFlags::BOW
        | ModFlags::CLAW
        | ModFlags::DAGGER
        | ModFlags::MACE
        | ModFlags::STAFF
        | ModFlags::SWORD
        | ModFlags::WAND
        | ModFlags::FLAIL
        | ModFlags::SPEAR
        | ModFlags::QUARTERSTAFF
        | ModFlags::TALISMAN
        | ModFlags::WEAPON_MELEE
        | ModFlags::WEAPON_RANGED
        | ModFlags::ONE_HAND
        | ModFlags::TWO_HAND;
    format!("{} {parts:?} {:?} {:?}", skill.skill_id, skill.flags - of_weapon, skill.keyword_flags)
}

fn hashed<'a>(modifiers: impl Iterator<Item = &'a Modifier>) -> f64 {
    let one = |m: &Modifier| {
        let mut hash = FxHasher::default();
        (m.ty as u8, m.value.to_bits(), m.flags.bits(), m.keyword_flags.bits()).hash(&mut hash);
        if !m.tags.is_empty() {
            format!("{:?}", m.tags).hash(&mut hash);
        }
        hash.finish()
    };
    let mut all: Vec<u64> = modifiers.map(one).collect();
    all.sort_unstable();
    let mut hash = FxHasher::default();
    all.hash(&mut hash);
    (hash.finish() >> 12) as f64
}

/// Stats that modifiers scale with. A modifier that follows one of them stays the same only while all of these do.
const FOLLOWED: &[&str] = &[
    "Life", "LifeUnreserved", "Mana", "ManaUnreserved", "EnergyShield", "Ward", "Spirit", "Str", "Dex", "Int", "Armour", "Evasion", "BlockChance",
    "PowerCharges", "FrenzyCharges", "EnduranceCharges", "FireResist", "ColdResist", "LightningResist", "ChaosResist",
];

/// The modifiers of a name, also those that do not reach the main skill. A name the engine does not know equals nothing.
fn fingerprint(read: &Character, base: &CalcedBase, name: &str) -> f64 {
    let mut stats = read.names.resolve_pob_stat(name, None);
    stats.extend(read.names.named_multiplier(name));
    if stats.is_empty() {
        // Every limit a modifier can raise is a named multiplier, so nothing raises this one.
        return if is_minion_limit(name) { 0.0 } else { f64::NAN };
    }
    let modifiers = || stats.iter().flat_map(|&stat| base.mod_db.slice(stat));
    let known = hashed(modifiers());
    if modifiers().any(|m| m.tags.iter().any(follows_a_stat)) {
        return (known + FOLLOWED.iter().enumerate().map(|(at, stat)| read.known(stat) * (at + 1) as f64).sum::<f64>()).floor();
    }
    known
}

fn follows_a_stat(tag: &ModTag) -> bool {
    !matches!(tag, ModTag::Condition { .. } | ModTag::TotalLimit(_) | ModTag::SharedLimit { .. } | ModTag::MinionSide | ModTag::AllySide)
}

/// Numbers that decide the stats the engine has no number for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inputs {
    unnamed: Vec<Vec<f64>>,
    left_out: Vec<Vec<f64>>,
    /// PoB shows no leech for a type of damage the skill does not deal, so a modifier can wait for that damage.
    leeches: bool,
    decay: Vec<f64>,
    requirements: Vec<f64>,
    skill: String,
    kind: String,
}

impl Inputs {
    pub(super) fn new(read: &Character, gems: u64, base: &CalcedBase, out: &CalcOutput) -> Self {
        let of = |names: &[&str]| -> Vec<f64> {
            let each = |name: &&str| {
                let fixed = read.fixed(name).unwrap_or(f64::MAX);
                [read.inc(&[name]), read.more(&[name]), read.base(name), fixed, f64::from(u8::from(read.flag(name)))]
            };
            names.iter().flat_map(each).chain(names.iter().map(|name| fingerprint(read, base, name))).collect()
        };
        let timing = [out.speed, out.hit_source.hit_speed, out.action_speed_mod];
        let pools = [
            out.life,
            out.mana,
            out.energy_shield,
            out.ward,
            out.life_regen,
            out.mana_regen,
            out.es_regen,
            out.fire_resist,
            out.cold_resist,
            out.lightning_resist,
            out.chaos_resist,
            out.physical_damage_reduction,
        ];
        let hits = [out.average_hit, out.hit_dps, out.hit_chance, out.crit_chance, out.crit_multiplier, out.speed];
        let unnamed = |unnamed: &Unnamed| {
            let mut made_of = of(unnamed.mods);
            match unnamed.also {
                Also::Nothing => {}
                Also::Timing => made_of.extend(timing),
                Also::Costs => made_of.extend(timing.into_iter().chain(of(COST_MODS)).chain(of(USE_SPEEDS))),
                Also::Pools => made_of.extend(pools),
                Also::Hits => made_of.extend(hits.into_iter().chain(out.hit_by_type).chain(out.off_hand_hit_by_type).chain(pools)),
                Also::Gems | Also::Reservations => {
                    let levels = read.names.gem_properties.iter().map(|property| hashed(base.mod_db.slice(property.stat).iter()));
                    made_of.extend([gems as f64].into_iter().chain(levels));
                    if unnamed.also == Also::Reservations {
                        made_of.push(out.spirit);
                    }
                }
            }
            made_of
        };
        Self {
            unnamed: UNNAMED.iter().chain([&MINION_REGEN]).map(unnamed).collect(),
            left_out: LEFT_OUT.iter().map(|(_, mods)| of(mods)).collect(),
            leeches: LEECH.iter().filter(|name| gives_leech(name)).any(|name| fingerprint(read, base, name) != hashed(std::iter::empty())),
            decay: unnamed(&DECAY),
            requirements: of(REQUIREMENTS),
            kind: kind(&base.skill, base.main_weapon.is_some()),
            skill: format!("{:?} {:?} {:?}", base.skill, base.main_weapon, base.off_weapon),
        }
    }

    fn same(&self, other: &Self) -> Vec<&'static str> {
        let same_skill = self.skill == other.skill;
        let pairs = UNNAMED.iter().chain([&MINION_REGEN]).zip(self.unnamed.iter().zip(&other.unnamed));
        let same = pairs.filter(|(unnamed, (from, to))| from == to && (same_skill || matches!(unnamed.also, Also::Gems | Also::Reservations)));
        same.flat_map(|(unnamed, _)| unnamed.stats).copied().collect()
    }

    fn left_out(&self, other: &Self) -> Vec<&'static str> {
        let same_skill = self.kind == other.kind;
        let pairs = LEFT_OUT.iter().zip(self.left_out.iter().zip(&other.left_out));
        let left_out = pairs.filter(|((_, mods), (from, to))| from == to && (same_skill || !mods.is_empty()) && (*mods != LEECH || !self.leeches)).flat_map(|((stats, _), _)| *stats);
        let no_decay = DECAY.stats.iter().filter(|_| self.decay == other.decay);
        left_out.chain(no_decay).copied().collect()
    }
}

fn increased_on_tree(character: &Character, game: Game) -> [(&'static str, f64); 5] {
    let increased = |name: &str, from_tree: bool| {
        let mut total = 0.0;
        character.each_with_source(ModType::Inc, name, |value, source| {
            if !from_tree || is_passive(source) {
                total += value;
            }
        });
        total
    };
    let shield_from: f64 = [
        ("EnergyShieldIncreasedByChanceToBlockSpellDamage", "SpellBlockChance"),
        ("EnergyShieldIncreasedByChaosResistance", "ChaosResist"),
    ]
    .iter()
    .map(|(flag, chance)| {
        let mut on_tree = false;
        character.each_with_source(ModType::Flag, flag, |_, source| on_tree |= is_passive(source));
        if on_tree { character.known(chance) } else { 0.0 }
    })
    .sum();
    // PoB leaves "increased Global Defences" out of these rows.
    let mut of_all = 0.0;
    character.each_of(ModType::Inc, character.names.stats.global_defences, &mut |value, source| {
        if is_passive(source) {
            of_all += value;
        }
    });
    [
        ("Spec:LifeInc", increased("Life", game == Game::Poe1)),
        ("Spec:ManaInc", increased("Mana", true)),
        ("Spec:ArmourInc", increased("Armour", true) - of_all),
        ("Spec:EvasionInc", increased("Evasion", true) - of_all),
        ("Spec:EnergyShieldInc", increased("EnergyShield", true) + shield_from - of_all),
    ]
}

/// One calculated build, ready to be compared with another.
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    player: Compared,
    minion: Option<Compared>,
    inputs: Inputs,
    summoned: Inputs,
    show_average: bool,
    /// Numbers with a row in the sidebar that no comparison shows.
    sidebar_only: Vec<(&'static str, f64)>,
    has_costs: Vec<&'static str>,
}

impl Shown {
    pub(crate) fn new(base: &CalcedBase, out: &CalcOutput, outputs: &Outputs, names: &ModParser, gems: u64) -> Option<Self> {
        let known = &outputs.player;
        let read = Character {
            names,
            store: base.mod_db.overlay(&[]),
            context: known.context.clone()?,
            known,
            for_skill: true,
        };
        let minion = outputs.minion.as_ref().zip(out.minion.as_deref());
        let summoned = minion.zip(base.minion.as_deref()).and_then(|((known, out), minion)| {
            let store = minion.base.mod_db.overlay(&[]);
            let read = Character { names, store, context: known.context.clone()?, known, for_skill: true };
            Some((compared_minion(&read, &minion.base, out), Inputs::new(&read, gems, &minion.base, out)))
        });
        let (minion, summoned) = summoned.unzip();
        let mut sidebar_only = super::costs::costs(&read, base, out, uses_per_second(&read, base, out).or_else(|| totem_uses(&read, base, out)));
        let has_costs = super::costs::with_a_cost(&read, base, &sidebar_only);
        sidebar_only.extend(totem_placement_time(&read, base, out).map(|time| ("TotemPlacementTime", time)));
        sidebar_only.extend(traps_of_mines(&read, base, out));
        sidebar_only.extend(unused_cooldown(&read, base).map(|cooldown| (if thrown(&base.skill)[0] { "TrapCooldown" } else { "Cooldown" }, cooldown)));
        sidebar_only.extend(known.get("StepChannelTime").map(|time| ("ChannelTime", time)));
        sidebar_only.extend(known.get("StepFusilladeRate").map(|rate| ("KineticFusilladeMaxEffectiveAPS", rate)));
        if let Some(context) = &known.character_context {
            let character = Character { names, store: base.mod_db.overlay(&[]), context: context.clone(), known, for_skill: false };
            sidebar_only.extend(increased_on_tree(&character, base.game));
        }
        Some(Self {
            player: compared(&read, base, out),
            minion,
            summoned: summoned.unwrap_or_default(),
            inputs: Inputs::new(&read, gems, base, out),
            show_average: base.skill.show_average,
            sidebar_only,
            has_costs,
        })
    }

    pub(crate) fn add_full_dps(&mut self, full: Option<&FullDps>) {
        self.player.put("FullDPS", full.map_or(0.0, |full| full.total));
        self.player.put("FullDotDPS", full.map_or(0.0, |full| full.dot));
    }

    pub(super) fn add_sidebar_number(&mut self, name: &'static str, value: f64) {
        self.sidebar_only.push((name, value));
    }

    pub(crate) fn is_unusable(&self) -> bool {
        self.player.unusable
    }

    pub(crate) fn add_spirit(&mut self, spirit: f64, reserved: f64) {
        self.sidebar_only.push(("SpiritUnreserved", spirit - reserved));
        if spirit > 0.0 {
            self.sidebar_only.push(("SpiritUnreservedPercent", (spirit - reserved) / spirit * 100.0));
        }
    }

    /// A number or a flag as PoB's sidebar rules read it.
    pub(crate) fn stat(&self, minion: bool, name: &str) -> Answered {
        let Some(own) = (if minion { self.minion.as_ref() } else { Some(&self.player) }) else { return Answered::Nothing };
        if !minion {
            if own.unusable && [OF_USABLE_SKILL, LEECH_STATS, OTHER_COSTS, USE_COST_STATS].iter().any(|stats| stats.contains(&name)) {
                return Answered::Nothing;
            }
            if let Some(cost) = name.strip_suffix("HasCost") {
                let is_cost = self.has_costs.iter().any(|own| own.strip_suffix("Cost") == Some(cost));
                return if is_cost { Answered::Is(true) } else { Answered::Nothing };
            }
            if let Some((_, value)) = self.sidebar_only.iter().find(|(own, _)| *own == name && !name.starts_with("Spec:") && !name.starts_with("SpiritUnreserved")) {
                return Answered::Number(*value);
            }
            if self.has_costs.contains(&name) {
                return Answered::Number(0.0);
            }
        }
        match own.values.get(name) {
            _ if own.set.contains(&name) => Answered::Is(true),
            _ if own.none.contains(&name) || own.unusable && OF_USABLE_SKILL.contains(&name) => Answered::Nothing,
            Some(&value) => Answered::Number(value),
            None => Answered::Nothing,
        }
    }

    /// Whether the stat has a number, a flag, or a reason to have none.
    pub(crate) fn knows(&self, minion: bool, name: &str) -> bool {
        let own = if minion { self.minion.as_ref() } else { Some(&self.player) };
        own.is_some_and(|own| own.unusable && OF_USABLE_SKILL.contains(&name) || own.values.contains_key(name) || own.set.contains(&name) || own.none.contains(&name))
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.player.values.keys().chain(self.player.set.iter()).copied()
    }

    pub(crate) fn has_minion(&self) -> bool {
        self.minion.is_some()
    }

    pub(crate) fn has_full_dps(&self) -> bool {
        self.player.values.contains_key("FullDPS")
    }

    pub(crate) fn number(&self, of_minion: bool, name: &str) -> Option<f64> {
        let actor = if of_minion { self.minion.as_ref()? } else { &self.player };
        let own = self.sidebar_only.iter().find(|(own, _)| !of_minion && *own == name).map(|(_, value)| *value);
        own.or_else(|| actor.values.get(name).copied())
    }

    /// Everything by name: a number, `true` for a flag that is set, or `false` for what PoB leaves out.
    pub(crate) fn all(&self) -> Value {
        json!({ "player": self.player.all(), "minion": self.minion.as_ref().map(Compared::all) })
    }

    /// What `after` has different, and which stats without a number keep PoB's own.
    pub(crate) fn changes(&self, after: &Self) -> Value {
        let minion = self.minion.as_ref().zip(after.minion.as_ref());
        json!({
            "player": self.player.changes(&after.player, &self.inputs, &after.inputs),
            "minion": if after.player.unusable { json!(false) } else { json!(minion.map(|(from, to)| from.changes(to, &self.summoned, &after.summoned))) },
            "sameRequirements": self.inputs.requirements == after.inputs.requirements,
            "showAverage": after.show_average,
        })
    }
}

fn number(value: f64) -> Value {
    if value.is_finite() { json!(value) } else { json!(value.to_string()) }
}

impl Compared {
    fn state(&self) -> FxHashMap<&'static str, Value> {
        let mut state: FxHashMap<_, _> = self.none.iter().map(|&name| (name, json!(false))).collect();
        state.extend(self.values.iter().map(|(&name, &value)| (name, number(value))));
        state.extend(self.set.iter().map(|&name| (name, json!(true))));
        state
    }

    fn all(&self) -> Value {
        Value::Object(self.state().into_iter().map(|(name, value)| (name.to_string(), value)).collect())
    }

    fn changes(&self, after: &Self, inputs: &Inputs, inputs_after: &Inputs) -> Value {
        let (from, to) = (self.state(), after.state());
        let close = |name: &str| {
            let (Some(a), Some(b)) = (self.values.get(name), after.values.get(name)) else { return false };
            (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
        };
        let mut changed = Map::new();
        for (&name, value) in &to {
            if from.get(name) != Some(value) && !close(name) {
                changed.insert(name.to_string(), value.clone());
            }
        }
        let mut lost: Vec<&str> = from.keys().filter(|name| !to.contains_key(*name)).copied().collect();
        // A skill can get its radius from an item, which PoB may ignore.
        if self.values.contains_key("AreaOfEffectRadiusMetres") && changed.get("AreaOfEffectRadiusMetres") == Some(&json!(false)) {
            changed.remove("AreaOfEffectRadiusMetres");
            lost.push("AreaOfEffectRadiusMetres");
        }
        let mut scaled = Map::new();
        let mut same = inputs.same(inputs_after);
        if ["Cooldown", "HitSpeed", "TotemPlacementTime"].iter().all(|stat| same.contains(stat)) {
            for (stat, has, cost) in USE_COSTS {
                if let (Some(a), Some(b)) = (self.values.get(cost), after.values.get(cost)) {
                    if !to.contains_key(stat) && !from.contains_key(stat) && *a > 0.0 && *b > 0.0 {
                        scaled.insert((*stat).to_string(), json!(b / a));
                        same.push(has);
                    }
                }
            }
        }
        for (stat, from) in &self.ratios {
            if let Some((_, to)) = after.ratios.iter().find(|(own, to)| own == stat && *from > 0.0 && *to > 0.0) {
                scaled.insert((*stat).to_string(), json!(to / from));
            }
        }
        let gone: Vec<&str> =
            if after.unusable { [OF_USABLE_SKILL, LEECH_STATS, OTHER_COSTS, USE_COST_STATS].concat() } else { Vec::new() };
        let fixed_out: Vec<&str> = LEFT_OUT.iter().filter(|(_, mods)| mods.is_empty()).flat_map(|(stats, _)| *stats).copied().collect();
        json!({ "fixedOut": fixed_out, "changed": changed, "lost": lost, "same": same, "gone": gone, "leftOut": inputs.left_out(inputs_after), "scaled": scaled })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_number_keeps_its_last_unit() {
        assert_eq!(whole(27.999_999_999_999_9), 28.0);
        assert_eq!(whole(27.99), 27.99);
    }

    #[test]
    fn rounding_does_not_part_equal_stats() {
        let mut c = Compared::default();
        c.put("TotalDPS", 0.1 + 0.2);
        c.put("CombinedDPS", 0.3);
        c.put("WithBleedDPS", 0.4);
        c.keep_equal();
        assert_eq!(c.values["CombinedDPS"], c.values["TotalDPS"]);
        assert_eq!(c.values["WithBleedDPS"], 0.4);
    }

    #[test]
    fn the_total_of_an_ailment_counts_the_stacks_of_both_hands() {
        let mut out = CalcOutput { ignite_dps: 70.0, ..Default::default() };
        out.hit_source.every_stack_dps = Some([0.0, 90.0, 0.0]);
        let mut c = Compared::default();
        damage(&mut c, &out, Game::Poe2, Damage { base: 100.0, can_stack: [true; 3], shows_average: false });
        assert_eq!((c.values["TotalIgniteDPS"], c.values["WithIgniteDPS"]), (90.0, 190.0));
    }
}
