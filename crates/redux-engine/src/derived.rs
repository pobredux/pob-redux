use std::ops::Range;

use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::store::{LayeredModStore, BUFF_SOURCES, SKILL_SOURCES};
use redux_mods::{BonusScope, EvalContext, ModFlags, ModParser, ModType, StatId};

use crate::leech::{poe1, poe2, Hands, Leech, Pools};
use crate::ActorOutputs;

mod calcs_tab;
mod compared;
mod costs;
mod degen;
mod extras;
mod general;
mod pools;
mod recoup;
mod skill;
mod status;

pub(crate) use calcs_tab::CalcsTabNumbers;
pub(crate) use compared::Shown;
pub(crate) use status::{numbers as status_numbers, statuses, Status};

pub(crate) const FLASK_SOURCES: Range<u32> = 150_000..200_000;
const SERVER_TICK: f64 = 0.033;
const OTHER_AILMENTS: &[&str] = &["Bleed", "Poison"];
const ELEMENTAL_AILMENTS_POE1: &[&str] = &["Ignite", "Chill", "Freeze", "Shock", "Scorch", "Brittle", "Sap"];
const ELEMENTAL_AILMENTS_POE2: &[&str] = &["Ignite", "Chill", "Freeze", "Shock"];

/// PoB names the numbers here need, whether or not the calculation reads them.
const SHOWN: &[&str] = &[
    "AddESToStunThreshold",
    "AilmentMagnitude",
    "AilmentThreshold",
    "AilmentThresholdFromEnergyShield",
    "ArmourAppliesToEnergyShieldRecharge",
    "AttackDodgeChance",
    "AvoidAilments",
    "AvoidBleed",
    "AvoidBlind",
    "AvoidBrittle",
    "AvoidChill",
    "AvoidElementalAilments",
    "AvoidFreeze",
    "AvoidIgnite",
    "AvoidPoison",
    "AvoidProjectilesChance",
    "AvoidSap",
    "AvoidScorch",
    "AvoidShock",
    "AvoidStun",
    "BleedImmune",
    "BlindImmune",
    "BlockRecovery",
    "BrittleImmune",
    "CannotGainEnergyShield",
    "CannotRecoverLifeOutsideLeech",
    "ChaosInoculation",
    "ChargeDuration",
    "CharmEffect",
    "CharmLimit",
    "ChillImmune",
    "CurseEffectOnSelf",
    "CurseLimitIsMaximumPowerCharges",
    "DeflectedHitsCannotBleed",
    "DeflectedHitsCannotLightStun",
    "ESToStunThresholdPercent",
    "ElementalAilmentImmune",
    "EnduranceChargesDuration",
    "EnemyBleedEffect",
    "EnemyBleedMagnitude",
    "EnemyBrittleEffect",
    "EnemyBrittleMagnitude",
    "EnemyChillEffect",
    "EnemyChillMagnitude",
    "EnemyCurseLimit",
    "EnemyFreezeEffect",
    "EnemyFreezeMagnitude",
    "EnemyIgniteEffect",
    "EnemyIgniteMagnitude",
    "EnemyPoisonEffect",
    "EnemyPoisonMagnitude",
    "EnemySapEffect",
    "EnemySapMagnitude",
    "EnemyScorchEffect",
    "EnemyScorchMagnitude",
    "EnemyShockEffect",
    "EnemyShockMagnitude",
    "EnergyShieldProtectsMana",
    "EnergyShieldRecharge",
    "EnergyShieldRechargeAppliesToLife",
    "EnergyShieldRechargeBase",
    "EnergyShieldRechargeFaster",
    "EnergyShieldRecoveryRate",
    "ExposureEffectOnSelf",
    "FlaskChargeOnCritChance",
    "FlaskChargesGenerated",
    "FlaskChargesGeneratedPerEmptyFlask",
    "FlaskEffect",
    "FreezeImmune",
    "FrenzyChargesDuration",
    "IgniteDurationAppliesToElementalAilments",
    "IgniteImmune",
    "IndomitableWill",
    "InherentRageLoss",
    "InherentRageLossDelay",
    "InherentRageLossIsPrevented",
    "Life",
    "LifeFlaskChargesGenerated",
    "LifeReservationEfficiency",
    "LightRadius",
    "ManaFlaskChargesGenerated",
    "ManaRegenAppliesToEnergyShieldRecharge",
    "ManaReservationEfficiency",
    "MinionFreeSpiritCount",
    "MovementSpeedAppliesToEnergyShieldRecharge",
    "NoBaseReservation",
    "NoEnergyShieldRecharge",
    "PoisonImmune",
    "PowerChargesDuration",
    "ReduceCritExtraDamage",
    "ReservationEfficiency",
    "SapImmune",
    "ScorchImmune",
    "SelfAilmentDuration",
    "SelfBleedDebuffExpirationRate",
    "SelfBleedDuration",
    "SelfBleedEffect",
    "SelfBlindDuration",
    "SelfBrittleDebuffExpirationRate",
    "SelfBrittleDuration",
    "SelfBrittleEffect",
    "SelfChillDebuffExpirationRate",
    "SelfChillDuration",
    "SelfChillEffect",
    "SelfDebuffExpirationRate",
    "SelfElementalAilmentDuration",
    "SelfFreezeDebuffExpirationRate",
    "SelfFreezeDuration",
    "SelfFreezeEffect",
    "SelfIgniteDebuffExpirationRate",
    "SelfIgniteDuration",
    "SelfIgniteEffect",
    "SelfPoisonDebuffExpirationRate",
    "SelfPoisonDuration",
    "SelfPoisonEffect",
    "SelfSapDebuffExpirationRate",
    "SelfSapDuration",
    "SelfSapEffect",
    "SelfScorchDebuffExpirationRate",
    "SelfScorchDuration",
    "SelfScorchEffect",
    "SelfShockDebuffExpirationRate",
    "SelfShockDuration",
    "SelfShockEffect",
    "ShockAvoidAppliesToElementalAilments",
    "ShockImmune",
    "SpellDodgeChance",
    "SpellDodgeChanceMax",
    "SpellSuppressionAppliesToAilmentAvoidance",
    "SpellSuppressionAppliesToAilmentAvoidancePercent",
    "SpellSuppressionChance",
    "StunDuration",
    "StunImmune",
    "StunRecovery",
    "StunThreshold",
    "StunThresholdBasedOnEnergyShieldInsteadOfLife",
    "StunThresholdBasedOnManaInsteadOfLife",
    "StunThresholdEnergyShieldPercent",
    "StunThresholdFromEnergyShield",
    "StunThresholdManaPercent",
    "UtilityFlaskChargesGenerated",
    "WardRechargeFaster",
    "WeaponSwapSpeed",
    "WitherEffectOnSelf",
];

pub(crate) fn shown_stats() -> impl Iterator<Item = &'static str> {
    SHOWN.iter().chain(pools::SHOWN).chain(general::SHOWN).chain(recoup::SHOWN).chain(skill::SHOWN).chain(degen::SHOWN).chain(status::SHOWN).chain(costs::SHOWN).chain(crate::bridge::calcs::SHOWN).chain(calcs_tab::SHOWN).copied().chain(compared::names())
}

/// Reads the character's own modifiers by PoB name, without what counts for one skill only.
struct Character<'a> {
    names: &'a ModParser,
    store: LayeredModStore<'a, 'a>,
    context: EvalContext,
    known: &'a ActorOutputs,
    /// Reads what counts for the main skill too.
    for_skill: bool,
}

impl Character<'_> {
    fn each(&self, ty: ModType, name: &str, mut add: impl FnMut(f64)) {
        self.each_with_source(ty, name, |value, _| add(value));
    }

    fn each_with_source(&self, ty: ModType, name: &str, mut add: impl FnMut(f64, u32)) {
        // A name for all elements is stored under each element, where its own readers find it.
        let [stat] = self.names.resolve_pob_stat(name, None)[..] else { return };
        self.each_of(ty, stat, &mut add);
    }

    fn each_of(&self, ty: ModType, stat: StatId, add: &mut impl FnMut(f64, u32)) {
        self.store.for_each_matching(stat, ty, &self.context, |value, from| {
            if self.for_skill || !SKILL_SOURCES.contains(&from) {
                add(value, from);
            }
        });
        for bonus in &self.known.inherent {
            if bonus.stat == stat && bonus.ty == ty && (self.for_skill || bonus.scope == BonusScope::Character) {
                add(bonus.value, 0);
            }
        }
    }

    fn sum(&self, ty: ModType, names: &[&str]) -> f64 {
        let mut total = 0.0;
        for name in names {
            self.each(ty, name, |value| total += value);
        }
        total
    }

    fn highest(&self, name: &str) -> Option<f64> {
        let mut found: Option<f64> = None;
        self.each(ModType::Max, name, |value| found = Some(found.map_or(value, |best| best.max(value))));
        found
    }

    fn base_with(&self, name: &str, flags: ModFlags) -> f64 {
        let [stat] = self.names.resolve_pob_stat(name, None)[..] else { return 0.0 };
        let context = EvalContext { flags, ..self.context.clone() };
        let mut total = 0.0;
        self.store.for_each_matching(stat, ModType::Base, &context, |value, from| {
            if !SKILL_SOURCES.contains(&from) {
                total += value;
            }
        });
        let inherent = self.known.inherent.iter().filter(|b| b.stat == stat && b.ty == ModType::Base && b.scope == BonusScope::Character);
        total + inherent.map(|bonus| bonus.value).sum::<f64>()
    }

    fn base(&self, name: &str) -> f64 {
        self.sum(ModType::Base, &[name])
    }

    /// How much of a damage type is taken as another when it comes from damage over time.
    fn taken_over_time_as(&self, name: &str) -> f64 {
        let [stat] = self.names.resolve_pob_stat(name, None)[..] else { return 0.0 };
        let mut total = self.base(name);
        if let Some(from_hits) = self.names.from_hits_only(stat) {
            self.each_of(ModType::Base, from_hits, &mut |value, _| total -= value);
        }
        total
    }

    fn inc(&self, names: &[&str]) -> f64 {
        self.sum(ModType::Inc, names)
    }

    fn more(&self, names: &[&str]) -> f64 {
        names
            .iter()
            .map(|name| {
                let (mut own, mut skill) = (1.0, 1.0);
                self.each_with_source(ModType::More, name, |value, from| {
                    *if SKILL_SOURCES.contains(&from) { &mut skill } else { &mut own } *= 1.0 + value / 100.0;
                });
                [own, skill].map(|product: f64| (product * 100.0 + 0.5).floor() / 100.0).iter().product::<f64>()
            })
            .product()
    }

    fn scale(&self, names: &[&str]) -> f64 {
        (1.0 + self.inc(names) / 100.0) * self.more(names)
    }

    fn flag(&self, name: &str) -> bool {
        let mut found = false;
        self.each(ModType::Flag, name, |value| found |= value != 0.0);
        found
    }

    fn fixed(&self, name: &str) -> Option<f64> {
        let mut found = None;
        self.each(ModType::Override, name, |value| found = found.or(Some(value)));
        found
    }

    fn condition(&self, name: &str) -> bool {
        self.names.cond_id(name).is_some_and(|id| self.context.condition(id))
    }

    fn known(&self, name: &str) -> f64 {
        self.known.get(name).unwrap_or(0.0)
    }
}

pub(crate) fn derived(base: &CalcedBase, known: &ActorOutputs, names: &ModParser, has_darkness_gem: bool) -> Vec<(&'static str, f64)> {
    let (Some(context), Some(own)) = (&known.context, &known.character_context) else { return Vec::new() };
    let main_skill = Character { names, store: base.mod_db.overlay(&[]), context: context.clone(), known, for_skill: true };
    let character = Character { names, store: base.mod_db.overlay(&[]), context: own.clone(), known, for_skill: false };
    let mut out = Vec::new();
    charges(&character, base.game, &mut out);
    flasks(&character, base.game, &mut out);
    recovery(&character, base.game, &mut out);
    avoidance(&character, base.game, &mut out);
    effects_on_self(&character, base.game, &mut out);
    pools::pools(&character, base.game, &mut out);
    stun(&character, base, &mut out);
    general::general(&character, base, &mut out);
    if base.game == Game::Poe2 {
        general::darkness(&character, has_darkness_gem, &mut out);
    }
    recoup::recoup(&character, base, &mut out);
    let lost = degen::degen(&character, base.game, &out);
    out.extend(lost.into_iter().flatten());
    skill::skill(&main_skill, base, &mut out);
    out
}

pub(crate) fn leech(base: &CalcedBase, known: &ActorOutputs, names: &ModParser, hands: Hands) -> Option<Leech> {
    let character = Character {
        names,
        store: base.mod_db.overlay(&[]),
        context: known.character_context.clone()?,
        known,
        for_skill: false,
    };
    let pools = Pools {
        size: [known.get("Life")?, known.get("Mana").unwrap_or(0.0), known.get("EnergyShield")?],
        recovery: ["LifeRecoveryRate", "ManaRecoveryRate", "EnergyShieldRecoveryRate"].map(|name| character.scale(&[name])),
    };
    Some(match base.game {
        Game::Poe1 => Leech::Poe1(Box::new(poe1::Leech::new(hands, pools))),
        Game::Poe2 => Leech::Poe2(Box::new(poe2::Leech::new(hands, pools, base.rules.leech_resistance(base.enemy.level)))),
    })
}

type Found = Vec<(&'static str, f64)>;

fn charges(c: &Character, game: Game, out: &mut Found) {
    let base = c.base("ChargeDuration") + if game == Game::Poe1 { 10.0 } else { 15.0 };
    for (output, own) in [
        ("PowerChargesDuration", "PowerChargesDuration"),
        ("FrenzyChargesDuration", "FrenzyChargesDuration"),
        ("EnduranceChargesDuration", "EnduranceChargesDuration"),
    ] {
        out.push((output, (base * c.scale(&[own, "ChargeDuration"])).floor()));
    }
    let limit = if c.flag("CurseLimitIsMaximumPowerCharges") { c.known("PowerChargesMax") } else { 1.0 + c.base("EnemyCurseLimit") };
    out.push(("EnemyCurseLimit", limit));
    if c.known("MaximumRage") > 0.0 {
        let delay = if game == Game::Poe1 { 2.0 } else { 4.0 };
        out.push(("InherentRageLossDelay", delay + c.base("InherentRageLossDelay")));
        // PoE1's Vengeful Cry stops the loss, and its flag never reaches the store.
        if game == Game::Poe2 {
            let loss = if c.flag("InherentRageLossIsPrevented") { 0.0 } else { 5.0 * (1.0 + c.inc(&["InherentRageLoss"]) / 100.0) };
            out.push(("InherentRageLoss", loss));
        }
    } else {
        out.extend([("InherentRageLossDelay", 0.0), ("InherentRageLoss", 0.0)]);
    }
}

fn flasks(c: &Character, game: Game, out: &mut Found) {
    let worn = |name: &str, buffs: bool| {
        let mut total = 0.0;
        c.each_with_source(ModType::Base, name, |value, from| {
            if !FLASK_SOURCES.contains(&from) && (buffs || !BUFF_SOURCES.contains(&from)) {
                total += value;
            }
        });
        total
    };
    out.push(("FlaskEffect", c.inc(&["FlaskEffect"])));
    if c.base("FlaskChargesGeneratedPerEmptyFlask") == 0.0 {
        let [shared, buffed] = [false, true].map(|buffs| worn("FlaskChargesGenerated", buffs));
        out.push(("FlaskChargeGen", shared));
        out.push(("UtilityFlaskChargeGen", shared + worn("UtilityFlaskChargesGenerated", false)));
        out.push(("LifeFlaskChargeGen", buffed + worn("LifeFlaskChargesGenerated", true)));
        out.push(("ManaFlaskChargeGen", buffed + worn("ManaFlaskChargesGenerated", true)));
    }
    if game == Game::Poe1 {
        // PoB reads this before auras are on, which decides what Watcher's Eye gives.
        if worn("FlaskChargeOnCritChance", false) == 0.0 {
            out.push(("FlaskChargeOnCritChance", 0.0));
        }
        out.push(("LifeReservationEfficiency", c.inc(&["LifeReservationEfficiency", "ReservationEfficiency"])));
        out.push(("ManaReservationEfficiency", c.inc(&["ManaReservationEfficiency", "ReservationEfficiency"])));
        out.push(("WardRechargeDelay", 2.0 / (1.0 + c.inc(&["WardRechargeFaster"]) / 100.0)));
    } else {
        out.push(("CharmEffect", c.inc(&["CharmEffect"])));
        out.push(("CharmLimit", c.fixed("CharmLimit").unwrap_or_else(|| c.base("CharmLimit")).min(6.0)));
        out.push(("WeaponSwapSpeed", 0.0));
    }
}

fn tenths(value: f64) -> f64 {
    (value * 10.0 + 0.5).floor() / 10.0
}

fn recovery(c: &Character, game: Game, out: &mut Found) {
    for (output, regen, pool) in [
        ("LifeRegenPercent", "LifeRegenRecovery", "Life"),
        ("ManaRegenPercent", "ManaRegenRecovery", "Mana"),
        ("EnergyShieldRegenPercent", "EnergyShieldRegenRecovery", "EnergyShield"),
    ] {
        let pool = c.known(pool);
        out.push((output, if pool > 0.0 { tenths(c.known(regen) / pool * 100.0) } else { 0.0 }));
    }
    let to_shield = !(c.flag("NoEnergyShieldRecharge") || c.flag("CannotGainEnergyShield"));
    let to_life = c.flag("EnergyShieldRechargeAppliesToLife") && !c.flag("CannotRecoverLifeOutsideLeech");
    let (share, wait) = if game == Game::Poe1 { (2000.0, 2.0) } else { (750.0, 4.0) };
    let counts_armour = c.flag("ArmourAppliesToEnergyShieldRecharge");
    if to_shield && !counts_armour {
        let mut increased = vec!["EnergyShieldRecharge"];
        if c.flag("ManaRegenAppliesToEnergyShieldRecharge") {
            increased.push("ManaRegen");
        }
        if c.flag("MovementSpeedAppliesToEnergyShieldRecharge") {
            increased.push("MovementSpeed");
        }
        let scale = (1.0 + c.inc(&increased) / 100.0) * c.more(&["EnergyShieldRecharge"]);
        let recharge = c.known("EnergyShield") * (share / 60.0 / 100.0) * scale;
        let rate = c.scale(&["EnergyShieldRecoveryRate"]);
        out.extend([
            ("StepRechargeIncreased", 1.0 + c.inc(&increased) / 100.0),
            ("StepRechargeMore", c.more(&["EnergyShieldRecharge"])),
            ("StepRechargeRate", rate),
        ]);
        let recharge = recharge * rate;
        out.push(("EnergyShieldRecharge", if game == Game::Poe1 { (recharge + 0.5).floor() } else { tenths(recharge) }));
    } else if !to_shield && !to_life {
        out.push(("EnergyShieldRecharge", 0.0));
    }
    if to_shield || to_life {
        let wait = match game {
            Game::Poe1 => wait,
            Game::Poe2 => c.fixed("EnergyShieldRechargeBase").unwrap_or_else(|| wait + c.base("EnergyShieldRechargeFaster")),
        };
        out.push(("EnergyShieldRechargeDelay", wait / (1.0 + c.inc(&["EnergyShieldRechargeFaster"]) / 100.0)));
    }
}

fn avoidance(c: &Character, game: Game, out: &mut Found) {
    let over = |total: f64, cap: f64| (total - cap).max(0.0);
    out.push(("AttackDodgeChanceOverCap", over(c.base("AttackDodgeChance"), 75.0)));
    let cap = c.fixed("SpellDodgeChanceMax").unwrap_or_else(|| 75.0 + c.base("SpellDodgeChanceMax"));
    let converted = if c.flag("ConvertSpellSuppressionToSpellDodge") { c.base("SpellSuppressionChance") / 2.0 } else { 0.0 };
    out.push(("SpellDodgeChanceOverCap", over(c.base("SpellDodgeChance") + converted, cap)));
    out.push(("AvoidProjectilesChance", c.base("AvoidProjectilesChance").min(75.0)));
    out.push(("BlindAvoidChance", if c.flag("BlindImmune") { 100.0 } else { c.base("AvoidBlind").min(100.0) }));
    out.push(("CritExtraDamageReduction", c.base("ReduceCritExtraDamage").min(100.0)));
    let suppression = if c.flag("SpellSuppressionAppliesToAilmentAvoidance") {
        (c.base("SpellSuppressionAppliesToAilmentAvoidancePercent") / 100.0 * c.base("SpellSuppressionChance")).floor()
    } else {
        0.0
    };
    let shared = c.base("AvoidAilments");
    let elemental = c.base("AvoidElementalAilments") + suppression;
    let shock = if c.flag("ShockAvoidAppliesToElementalAilments") { c.base("AvoidShock") } else { 0.0 };
    for (output, ailment, own, immune) in [
        ("BleedAvoidChance", "Bleed", "AvoidBleed", "BleedImmune"),
        ("PoisonAvoidChance", "Poison", "AvoidPoison", "PoisonImmune"),
        ("IgniteAvoidChance", "Ignite", "AvoidIgnite", "IgniteImmune"),
        ("ChillAvoidChance", "Chill", "AvoidChill", "ChillImmune"),
        ("FreezeAvoidChance", "Freeze", "AvoidFreeze", "FreezeImmune"),
        ("ShockAvoidChance", "Shock", "AvoidShock", "ShockImmune"),
        ("ScorchAvoidChance", "Scorch", "AvoidScorch", "ScorchImmune"),
        ("BrittleAvoidChance", "Brittle", "AvoidBrittle", "BrittleImmune"),
        ("SapAvoidChance", "Sap", "AvoidSap", "SapImmune"),
    ] {
        let is_elemental = elemental_ailments(game).contains(&ailment);
        if !is_elemental && !OTHER_AILMENTS.contains(&ailment) {
            continue;
        }
        let mut chance = c.base(own) + shared;
        if is_elemental {
            chance += elemental + if ailment == "Shock" { 0.0 } else { shock };
        }
        let immune = c.flag(immune) || is_elemental && c.flag("ElementalAilmentImmune");
        let mut chance = if immune { 100.0 } else { chance.min(100.0).floor() };
        if game == Game::Poe2 && ailment == "Bleed" && c.flag("DeflectedHitsCannotBleed") {
            chance = (100.0 - (100.0 - chance) * (1.0 - c.known("DeflectChance") / 100.0)).floor();
        }
        out.push((output, chance));
    }
}

fn elemental_ailments(game: Game) -> &'static [&'static str] {
    match game {
        Game::Poe1 => ELEMENTAL_AILMENTS_POE1,
        Game::Poe2 => ELEMENTAL_AILMENTS_POE2,
    }
}

fn effects_on_self(c: &Character, game: Game, out: &mut Found) {
    out.push(("LightRadiusMod", c.scale(&["LightRadius"])));
    for (output, name) in [
        ("CurseEffectOnSelf", "CurseEffectOnSelf"),
        ("ExposureEffectOnSelf", "ExposureEffectOnSelf"),
        ("WitherEffectOnSelf", "WitherEffectOnSelf"),
    ] {
        let effect = c.more(&[name]) * (100.0 + c.inc(&[name]));
        out.push((output, if name == "CurseEffectOnSelf" { effect.max(0.0) } else { effect }));
    }
    let expiry = 100.0 + c.base("SelfDebuffExpirationRate");
    out.push(("DebuffExpirationModifier", 10_000.0 / expiry));
    out.push(("SelfBlindDuration", c.more(&["SelfBlindDuration"]) * (100.0 + c.inc(&["SelfBlindDuration"])) * 100.0 / expiry));
    let ignite_for_all = c.flag("IgniteDurationAppliesToElementalAilments");
    for (duration, effect, ailment) in [
        ("SelfBleedDuration", "SelfBleedEffect", "Bleed"),
        ("SelfPoisonDuration", "SelfPoisonEffect", "Poison"),
        ("SelfIgniteDuration", "SelfIgniteEffect", "Ignite"),
        ("SelfChillDuration", "SelfChillEffect", "Chill"),
        ("SelfFreezeDuration", "SelfFreezeEffect", "Freeze"),
        ("SelfShockDuration", "SelfShockEffect", "Shock"),
        ("SelfScorchDuration", "SelfScorchEffect", "Scorch"),
        ("SelfBrittleDuration", "SelfBrittleEffect", "Brittle"),
        ("SelfSapDuration", "SelfSapEffect", "Sap"),
    ] {
        let is_elemental = elemental_ailments(game).contains(&ailment);
        if !is_elemental && !OTHER_AILMENTS.contains(&ailment) {
            continue;
        }
        let mut names = vec![duration, "SelfAilmentDuration"];
        if is_elemental {
            names.push("SelfElementalAilmentDuration");
            if ignite_for_all && ailment != "Ignite" {
                names.push("SelfIgniteDuration");
            }
        }
        let expiry = expiry + c.base(&format!("Self{ailment}DebuffExpirationRate"));
        out.push((duration, c.more(&names) * (100.0 + c.inc(&names)) * 100.0 / expiry));

        let own = c.flag(&format!("Condition:{ailment}edSelf"));
        let from = if own { "" } else { "Enemy:" };
        let dealt = match game {
            Game::Poe1 => c.scale(&[&format!("{from}Enemy{ailment}Effect")]),
            Game::Poe2 => c.scale(&[&format!("{from}Enemy{ailment}Magnitude"), &format!("{from}AilmentMagnitude")]),
        };
        // Flask suffixes against freeze are not in the store.
        if ailment != "Freeze" || game == Game::Poe2 || !c.condition("UsingFlask") {
            out.push((effect, c.scale(&[effect]) * dealt * 100.0));
        }
    }
}

fn stun(c: &Character, base: &CalcedBase, out: &mut Found) {
    let game = base.game;
    let shield = c.known("EnergyShield");
    let pool = if c.flag("StunThresholdBasedOnEnergyShieldInsteadOfLife") {
        shield * c.base("StunThresholdEnergyShieldPercent") / 100.0
    } else if c.flag("StunThresholdBasedOnManaInsteadOfLife") {
        c.known("Mana") * c.base("StunThresholdManaPercent") / 100.0
    } else if c.flag("ChaosInoculation") {
        if game == Game::Poe1 { c.base("Life") } else { c.known("LifeBeforeChaosInoculation") }
    } else {
        c.known("Life")
    };
    let second = if c.flag("IndomitableWill") { c.known("Mana") } else { shield };
    let threshold = match game {
        Game::Poe1 => {
            let added = if c.flag("AddESToStunThreshold") { shield * c.base("ESToStunThresholdPercent") / 100.0 } else { 0.0 };
            (pool + added) * (1.0 + c.inc(&["StunThreshold"]) / 100.0)
        }
        Game::Poe2 => {
            let added = (second * c.base("StunThresholdFromEnergyShield") / 100.0).floor();
            (pool + c.base("StunThreshold") + added) * c.scale(&["StunThreshold"])
        }
    };
    out.push(("StunThreshold", threshold));
    out.push(("StepStunThresholdBase", pool));
    if game == Game::Poe2 {
        let added = (second * c.base("AilmentThresholdFromEnergyShield") / 100.0).floor();
        let from_life = (50.0 * (c.known("LifeBeforeChaosInoculation") * 0.01)).ceil();
        out.extend([("StepAilmentThresholdFromLife", from_life), ("StepAilmentThresholdOther", c.base("AilmentThreshold"))]);
        let own = from_life + c.base("AilmentThreshold");
        out.push(("AilmentThreshold", (own + added) * c.scale(&["AilmentThreshold"])));
    }

    let mut not_avoided = if c.flag("StunImmune") { 0.0 } else { 100.0 - c.base("AvoidStun").min(100.0) };
    if shield > c.known("totalTakenHit") && (game == Game::Poe2 || !c.flag("EnergyShieldProtectsMana")) {
        not_avoided *= 0.5;
    }
    if game == Game::Poe2 && c.flag("DeflectedHitsCannotLightStun") {
        not_avoided *= 1.0 - c.known("DeflectChance") / 100.0;
    }
    out.push(("StunAvoidChance", 100.0 - not_avoided));
    out.push(("StepStunDamage", pools::stun_damage(c, game, base.combat.incoming_hits)));
    out.push(("SelfStunChance", pools::stun_chance(c, game, base.combat.incoming_hits, threshold, not_avoided)));
    if not_avoided <= 0.0 {
        out.extend([("StunDuration", 0.0), ("BlockDuration", 0.0)]);
        return;
    }
    let lasting = if game == Game::Poe1 { 0.35 } else { 0.5 };
    let duration = lasting * (1.0 + c.inc(&["StunDuration"]) / 100.0);
    out.extend([
        ("StepStunIncreased", 1.0 + c.inc(&["StunDuration"]) / 100.0),
        ("StepStunRecovery", 1.0 + c.inc(&["StunRecovery"]) / 100.0),
        ("StepStunBlockRecovery", 1.0 + c.inc(&["StunRecovery", "BlockRecovery"]) / 100.0),
    ]);
    let lasts = |recovery: f64| (duration / (1.0 + recovery / 100.0) * (1.0 / SERVER_TICK)).ceil() / (1.0 / SERVER_TICK);
    out.push(("StunDuration", lasts(c.inc(&["StunRecovery"]))));
    out.push(("BlockDuration", lasts(c.inc(&["StunRecovery", "BlockRecovery"]))));
}
