use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::{DamagingAilment, ModFlags, ModParser, ModType};
use rustc_hash::FxHashMap;

use super::Character;
use crate::ActorOutputs;

pub(super) const SHOWN: &[&str] = &[
    "Enemy:BlindEffect",
    "ArmourDefense",
    "InherentRageLossIsPrevented",
    "InherentRageLoss",
    "SelfFreezeEffect",
    "AvoidInterruptStun",
    "AdditionalFissureChance",
    "AdditionalFissureCount",
    "AdditionalStrikeTarget",
    "AegisValue",
    "AncestralBoostDamage",
    "AncestralEmpowerment",
    "ArchonDuration",
    "AreaOfEffectRadius",
    "BlockEffect",
    "CannotGainEnergyShield",
    "CannotGainLife",
    "CannotGainMana",
    "CannotPierce",
    "CannotRecoverLifeOutsideLeech",
    "ChaosAegisValue",
    "ChaosDamagePreventedLifeRecoup",
    "ChaosDamageTakenFromManaBeforeLife",
    "ChaosEnergyShieldBypass",
    "ChaosGuardAbsorbRate",
    "ChaosNotBypassEnergyShield",
    "ColdAegisValue",
    "ColdDamagePreventedLifeRecoup",
    "ColdDamageTakenFromManaBeforeLife",
    "ColdEnergyShieldBypass",
    "ColdGuardAbsorbRate",
    "CorruptedBloodImmune",
    "CriticalCullPercent",
    "CullPercent",
    "DamageTakenFromManaBeforeLife",
    "DoubleEnemyStunDurationChance",
    "ElementalAegisValue",
    "EnemyStunDuration",
    "EnemyStunDurationOnCrit",
    "EmpoweredIncrease",
    "EnemyStunThreshold",
    "EnergyShieldOnBlock",
    "EnergyShieldOnKill",
    "EnergyShieldOnSpellBlock",
    "FireAegisValue",
    "FireDamagePreventedLifeRecoup",
    "FireDamageTakenFromManaBeforeLife",
    "FireEnergyShieldBypass",
    "FireGuardAbsorbRate",
    "BleedStacksMax",
    "FissureBranchChance",
    "FortifyDuration",
    "FistOfWarCooldown",
    "IgniteStacksMax",
    "PoisonStacksMax",
    "FissureBranches",
    "FissureCount",
    "GuardAbsorbLimit",
    "GuardAbsorbRate",
    "GuardMaximumBasedOnEnergyShield",
    "LifeOnBlock",
    "LifeOnKill",
    "LightningAegisValue",
    "LightningDamagePreventedLifeRecoup",
    "LightningDamageTakenFromManaBeforeLife",
    "LightningEnergyShieldBypass",
    "LightningGuardAbsorbRate",
    "MaimImmune",
    "ManaOnBlock",
    "ManaOnKill",
    "NoAdditionalProjectiles",
    "NoEnergyShieldRecharge",
    "PhysicalAegisValue",
    "PhysicalDamagePreventedLifeRecoup",
    "PhysicalDamageTakenFromManaBeforeLife",
    "PhysicalEnergyShieldBypass",
    "PhysicalGuardAbsorbRate",
    "PierceAllTargets",
    "PierceCount",
    "ProjectileCount",
    "ProjectileCountMaximum",
    "ProjectileCountMinimum",
    "ProjectileSpeed",
    "ShadeLimit",
    "SingleProjectile",
    "StrikesSplash",
    "SurpassingProjectileChance",
    "TwoAdditionalProjectilesChance",
    "UnblockedDamageDoesBypassES",
];

const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
const RECOUPED: [&str; 3] = ["Life", "Mana", "EnergyShield"];
const BASE_SHADES: f64 = 3.0;
const FORTIFY_DURATION: f64 = 6.0;
const STUN_DURATION: f64 = 0.35;
const STRIKE_SPLASH_RADIUS: f64 = 15.0;

/// The store keeps PoB's `MAX` modifiers with the overrides.
fn highest(c: &Character, name: &str) -> Option<f64> {
    let mut found: Option<f64> = None;
    c.each(ModType::Override, name, |value| found = Some(found.map_or(value, |best| best.max(value))));
    found
}

/// What only the Calcs tab shows, under PoB's output names.
#[derive(Default)]
pub(crate) struct CalcsTabNumbers {
    pub numbers: FxHashMap<String, f64>,
    pub words: FxHashMap<&'static str, String>,
}

impl CalcsTabNumbers {
    fn put(&mut self, name: impl Into<String>, value: f64) {
        self.numbers.insert(name.into(), value);
    }

    fn set(&mut self, name: impl Into<String>, is_on: bool) {
        if is_on {
            self.put(name, 1.0);
        }
    }

    fn put_if_any(&mut self, name: &str, value: f64) {
        if value != 0.0 {
            self.put(name, value);
        }
    }

    pub(crate) fn new(base: &CalcedBase, known: &ActorOutputs, names: &ModParser, shown: &dyn Fn(&str) -> Option<f64>) -> Self {
        let mut out = Self::default();
        let (Some(context), Some(own)) = (&known.context, &known.character_context) else { return out };
        let skill = Character { names, store: base.mod_db.overlay(&[]), context: context.clone(), known, for_skill: true };
        let character = Character { names, store: base.mod_db.overlay(&[]), context: own.clone(), known, for_skill: false };
        out.defences(&character, base.game);
        out.pools(&character, base.game);
        out.uses(&skill, base, shown);
        out.reach(&skill, base, shown("AreaOfEffectRadiusMetres"));
        out.projectiles(&skill, base);
        out.gains(&skill, base);
        out.over_time(&skill, base);
        out.ailments(known);
        out.numbers.extend(known.withheld.iter().map(|(name, value)| (name.to_string(), *value)));
        if base.game == Game::Poe2 {
            out.empowered(&skill, base);
        }
        out.stun(&skill, "");
        out.stun(&skill, "MainHand.");
        if let Some(context) = &known.off_hand_context {
            let off = Character { names, store: base.mod_db.overlay(&[]), context: context.clone(), known, for_skill: true };
            out.stun(&off, "OffHand.");
        }
        out
    }

    fn defences(&mut self, c: &Character, game: Game) {
        self.set("ShowBlockEffect", c.base("BlockEffect") != 100.0);
        self.set("EnergyShieldRechargeAppliesToEnergyShield", !c.flag("NoEnergyShieldRecharge") && !c.flag("CannotGainEnergyShield"));
        self.put("SelfFreezeEffect", c.scale(&["SelfFreezeEffect"]) * 100.0);
        self.put_if_any("InterruptStunAvoidChance", c.base("AvoidInterruptStun").min(100.0));
        if c.known("MaximumRage") > 0.0 && game == Game::Poe1 && !c.flag("InherentRageLossIsPrevented") {
            self.put("InherentRageLoss", 10.0 * (1.0 + c.inc(&["InherentRageLoss"]) / 100.0));
        }
        if c.condition("EnemyBlinded") {
            let effect = 100.0 + c.inc(&["Enemy:BlindEffect"]);
            self.put("BlindEffectMod", c.fixed("Enemy:BlindEffect").map_or(effect, |chosen| effect.min(chosen)));
        }
        let armour = highest(c, "ArmourDefense").unwrap_or(0.0);
        self.put_if_any("RawArmourDefense", if armour > 0.0 { 100.0 + armour } else { 0.0 });
        if c.condition("LowLife") && c.known("LifeRecoverable") < c.known("LifeUnreserved") {
            self.set("CappingLife", true);
        }
        self.set("CorruptedBloodImmunity", c.flag("CorruptedBloodImmune"));
        self.set("MaimImmunity", c.flag("MaimImmune"));
        self.words.insert("CorruptedBloodImmunity", "True".into());
        self.words.insert("MaimImmunity", "True".into());
        let evades = ["MeleeEvadeChance", "ProjectileEvadeChance", "SpellEvadeChance", "SpellProjectileEvadeChance"].map(|name| c.known.get(name));
        let is_split = evades[1..].iter().flatten().all(|own| Some(*own) != evades[0]) && evades[0].is_some() && evades[1].is_some();
        let is_known = c.known.get("EvadeChance").is_some() || !is_split;
        self.set(if is_split { "splitEvade" } else { "noSplitEvade" }, is_known && !c.flag("CannotEvade"));
        let recouped = RECOUPED.iter().map(|pool| {
            let typed = TYPES.iter().map(|kind| c.known(&format!("{kind}{pool}Recoup"))).sum::<f64>();
            c.known(&format!("{pool}Recoup")) + typed
        });
        let shifted = TYPES.iter().map(|kind| c.base(&format!("{kind}DamagePreventedLifeRecoup"))).sum::<f64>();
        self.put_if_any("anyRecoup", recouped.sum::<f64>() + shifted);
        if let Some(stacks) = c.known.get("StepFortification") {
            self.put_if_any("MaximumFortification", c.known("StepMostFortification"));
            self.put_if_any("MinimumFortification", c.known("StepLeastFortification"));
            self.put("FortifyDuration", c.fixed("FortifyDuration").unwrap_or(FORTIFY_DURATION) * (1.0 + c.inc(&["FortifyDuration"]) / 100.0));
            self.put_if_any("FortificationEffect", stacks);
        }
        self.put_if_any("LifeOnBlock", c.base("LifeOnBlock"));
        self.put_if_any("ManaOnBlock", c.base("ManaOnBlock"));
        self.put_if_any("EnergyShieldOnBlock", c.base("EnergyShieldOnBlock"));
        self.put_if_any("EnergyShieldOnSpellBlock", c.base("EnergyShieldOnSpellBlock"));
        let lasting = c.known("DebuffExpirationModifier");
        self.set("showDebuffExpirationModifier", lasting != 0.0 && lasting != 100.0);
        if game == Game::Poe2 {
            for (name, usual) in [("Presence", 40.0), ("Surrounded", 30.0)] {
                self.put(format!("{name}Radius"), c.known(&format!("{name}RadiusMetres")) * 10.0);
                let radius = format!("{name}Radius");
                let scaled = c.fixed(&radius).unwrap_or((usual + c.base(&radius)) * c.scale(&[&radius])) / (usual + c.base(&radius));
                if scaled != 1.0 {
                    self.put(format!("{name}Mod"), scaled);
                }
            }
            if c.known.get("MaximumDarkness").is_some() {
                self.put_if_any("ShadeLimit", ((BASE_SHADES + c.base("ShadeLimit")) * c.more(&["ShadeLimit"])).floor());
            }
        }
    }

    fn pools(&mut self, c: &Character, game: Game) {
        let all_bypass = c.flag("UnblockedDamageDoesBypassES");
        let bypass = |kind: &str| c.fixed(&format!("{kind}EnergyShieldBypass")).unwrap_or_else(|| c.base(&format!("{kind}EnergyShieldBypass")));
        self.set("AnyBypass", all_bypass || TYPES.iter().any(|kind| bypass(kind) != 0.0) || game == Game::Poe1 && c.flag("ChaosNotBypassEnergyShield"));
        let shared = c.base("DamageTakenFromManaBeforeLife").min(100.0);
        let of_type = |name: &str| TYPES.iter().map(|kind| c.base(&format!("{kind}{name}"))).any(|own| own > 0.0);
        if shared > 0.0 {
            self.put("sharedMindOverMatter", shared);
            self.set("OnlySharedMindOverMatter", !of_type("DamageTakenFromManaBeforeLife"));
        }
        let mut specific = of_type("DamageTakenFromManaBeforeLife");
        self.set("AnySpecificMindOverMatter", specific);
        let guard = c.base("GuardAbsorbRate").min(100.0);
        let guards_type = of_type("GuardAbsorbRate");
        specific |= guards_type;
        self.set("AnyGuard", guards_type);
        if guard > 0.0 {
            self.put("sharedGuardAbsorbRate", guard);
            self.set("OnlySharedGuard", !guards_type);
            let limit = match game {
                Game::Poe1 => c.base("GuardAbsorbLimit") * c.scale(&["GuardAbsorbLimit"]),
                Game::Poe2 => {
                    let of = if c.flag("GuardMaximumBasedOnEnergyShield") { "EnergyShield" } else { "Life" };
                    highest(c, "GuardAbsorbLimit").unwrap_or(0.0).min(2.0 * c.known(of))
                }
            };
            self.put("sharedGuardAbsorb", limit);
        }
        let [aegis, elemental] = ["AegisValue", "ElementalAegisValue"].map(|name| highest(c, name).unwrap_or(0.0));
        let mut has_aegis = aegis > 0.0 || elemental > 0.0;
        specific |= elemental > 0.0;
        self.put("sharedAegis", aegis);
        self.put("sharedElementalAegis", elemental);
        for kind in TYPES {
            let own = highest(c, &format!("{kind}AegisValue")).unwrap_or(0.0);
            has_aegis |= own > 0.0;
            specific |= own > 0.0;
            let is_elemental = ["Lightning", "Cold", "Fire"].contains(&kind);
            self.put(format!("{kind}Aegis"), own);
            if is_elemental {
                self.put(format!("{kind}AegisDisplay"), own + elemental);
            }
        }
        self.set("AnyAegis", has_aegis);
        self.set("ehpSectionAnySpecificTypes", specific);
    }

    fn uses(&mut self, c: &Character, base: &CalcedBase, shown: &dyn Fn(&str) -> Option<f64>) {
        let skill = &base.skill;
        self.set("GemHasLevel", skill.gem_level > 0);
        if skill.own_cooldown.is_some() || c.known.get("StepCooldown").is_some() {
            self.put("StoredUses", skill.stored_uses + if skill.stored_uses > 0.0 { 0.0 } else { 1.0 });
        }
        self.set("GemHasQuality", skill.gem_level > 0);
        self.set("ShowBurst", shown("AverageBurstHits").is_some_and(|hits| hits > 1.0));
        let repeats = super::compared::repeats(c, skill);
        if repeats > 0.0 {
            self.put("RepeatCount", 1.0 + repeats);
            self.words.insert("Repeats", (1.0 + repeats).to_string());
        }
        self.put_if_any("CullPercent", c.known("StepCull"));
        let is_type = |name: &str| c.names.skill_type_conds.get(name).is_some_and(|&id| c.context.condition(id));
        if base.game == Game::Poe2 && is_type("CreatesFissure") {
            let count = c.base("FissureCount").max(1.0) + c.base("AdditionalFissureCount");
            self.put("FissuresPerUse", count + c.base("AdditionalFissureChance") / 100.0);
            self.put_if_any("FissureBranches", c.base("FissureBranches") + c.base("FissureBranchChance") / 100.0);
        }
    }

    fn reach(&mut self, c: &Character, base: &CalcedBase, radius_metres: Option<f64>) {
        let skill = &base.skill;
        if let Some(radius) = radius_metres {
            self.put("AreaOfEffectRadius", radius * 10.0);
        }
        let is_type = |name: &str| c.names.skill_type_conds.get(name).is_some_and(|&id| c.context.condition(id));
        let (increased, more) = super::compared::area_growth(c, base);
        let area = super::skill::area_scale(increased, more);
        if skill.flags.contains(ModFlags::AREA) || radius_metres.is_some() {
            self.put("AreaOfEffectMod", area);
        }
        if skill.is_strike && c.flag("StrikesSplash") && base.game == Game::Poe2 {
            let percent = ((100.0 * area.sqrt()).floor() * c.scale(&["AreaOfEffectRadius"])).floor();
            self.put("SplashRadiusMetres", (STRIKE_SPLASH_RADIUS * percent / 100.0).floor() / 10.0);
        }
        let strikes = match base.game {
            Game::Poe1 => is_type("MeleeSingleTarget"),
            Game::Poe2 => skill.is_strike,
        };
        if strikes && skill.flags.contains(ModFlags::MELEE) {
            self.put("StrikeTargets", 1.0 + c.base("AdditionalStrikeTarget"));
        }
    }

    fn projectiles(&mut self, c: &Character, base: &CalcedBase) {
        if !c.context.flags.contains(ModFlags::PROJECTILE) {
            return;
        }
        let two = c.base("TwoAdditionalProjectilesChance");
        let count = match base.game {
            _ if c.flag("NoAdditionalProjectiles") => 1.0,
            Game::Poe1 if c.flag("SingleProjectile") => 1.0,
            Game::Poe1 => {
                let own = ((1.0 + c.base("ProjectileCount")) * c.more(&["ProjectileCount"]) + 1e-9).floor();
                own.min(c.fixed("ProjectileCountMaximum").unwrap_or(f64::INFINITY)).max(c.base("ProjectileCountMinimum"))
            }
            Game::Poe2 => (1.0 + c.base("ProjectileCount") + 2.0 * two / 100.0 + c.base("SurpassingProjectileChance") / 100.0) * c.more(&["ProjectileCount"]),
        };
        self.put("ProjectileCount", count);
        if base.game == Game::Poe2 {
            self.put_if_any("TwoAdditionalProjectiles", two.min(100.0));
        }
        self.put("ProjectileSpeedMod", c.scale(&["ProjectileSpeed"]));
        let [cannot, all] = [c.flag("CannotPierce"), c.flag("PierceAllTargets")];
        let pierced = if cannot { 0.0 } else if all { 100.0 } else { c.base("PierceCount") };
        self.put("PierceCount", pierced);
        self.words.insert("PierceCountString", if cannot { "Cannot pierce".into() } else if all { "All targets".into() } else { pierced.to_string() });
    }

    fn gains(&mut self, c: &Character, base: &CalcedBase) {
        let skill = &base.skill;
        let used_through = skill.flags.intersects(match base.game {
            Game::Poe1 => ModFlags::TOTEM | ModFlags::MINE | ModFlags::TRAP,
            Game::Poe2 => ModFlags::TOTEM,
        });
        if used_through {
            return;
        }
        if !c.flag("CannotGainLife") && !c.flag("CannotRecoverLifeOutsideLeech") {
            self.put_if_any("LifeOnKill", c.base("LifeOnKill").floor());
        }
        if !c.flag("CannotGainEnergyShield") {
            self.put_if_any("EnergyShieldOnKill", c.base("EnergyShieldOnKill").floor());
        }
        if !c.flag("CannotGainMana") {
            self.put_if_any("ManaOnKill", c.base("ManaOnKill").floor());
        }
    }

    fn ailments(&mut self, known: &ActorOutputs) {
        for (name, ailment, source) in [("Bleed", DamagingAilment::Bleed, "Physical"), ("Ignite", DamagingAilment::Ignite, "Fire"), ("Poison", DamagingAilment::Poison, "")] {
            for (hand, prefix) in [(None, ""), (Some("MainHand"), "MainHand."), (Some("OffHand"), "OffHand.")] {
                let Some(steps) = known.ailment_steps(hand, ailment) else { continue };
                let crit = steps.crit_chance;
                let chance = steps.chance[0] * (1.0 - crit) + steps.chance[1] * crit;
                self.put(format!("{prefix}{name}Chance"), chance * 100.0);
                self.numbers.entry(format!("{name}Chance")).or_insert(chance * 100.0);
                let weight = if chance > 0.0 { steps.chance[1] * crit / chance } else { 0.0 };
                self.put(format!("{prefix}{name}DotMulti"), steps.dot_multi[0] * (1.0 - weight) + steps.dot_multi[1] * weight);
                if !source.is_empty() {
                    self.put(format!("{prefix}{name}{source}Min"), steps.ranges[0][0]);
                    self.put(format!("{prefix}{name}{source}Max"), steps.ranges[0][1]);
                }
            }
        }
    }

    fn over_time(&mut self, c: &Character, base: &CalcedBase) {
        for ailment in ["Ignite", "Bleed", "Poison"] {
            let most = format!("{ailment}StacksMax");
            self.put(&*most, c.fixed(&most).unwrap_or_else(|| ((1.0 + c.base(&most)) * c.more(&[&most])).floor()));
        }
        let mut total = 0.0;
        for kind in TYPES {
            if let Some(own) = c.known.get(&format!("StepDot{kind}")) {
                self.put(format!("{kind}Dot"), own);
                total += own;
            }
        }
        self.put("TotalDotInstance", total);
        self.put("TotalDotCalcSection", total * c.known.get("StepDotUses").unwrap_or(1.0));
        if let Some(rate) = base.skill.trigger_rate {
            self.put("SkillTriggerRate", rate);
            if base.game == Game::Poe2 {
                self.put("TriggerRateCap", f64::INFINITY);
                self.put("EffectiveSourceRate", rate);
            }
        }
    }

    fn empowered(&mut self, c: &Character, base: &CalcedBase) {
        let step = |name: &str| c.known(name);
        let mut has_any = false;
        for (name, uptime, count) in [
            ("InfernalCry", "StepInfernalUptime", "StepInfernalCount"),
            ("Whispers", "StepWhispersUptime", "StepWhispersCount"),
            ("ArcticHowl", "StepHowlUptime", "StepHowlCount"),
            ("VampiricBoost", "StepVampiricUptime", ""),
            ("HolyflameBoost", "StepHolyflameUptime", ""),
        ] {
            let uptime = step(uptime) * 100.0;
            if uptime > 0.0 {
                has_any = true;
                self.put(format!("{name}UptimeRatio"), uptime);
                self.put(format!("{}EmpoweredCount", name.trim_end_matches("Cry")), step(count));
            }
        }
        let [boosted, empowered] = ["StepBoostedUptime", "StepEmpoweredUptime"].map(step);
        for (name, uptime, scale) in [("Exerted", empowered, "EmpoweredIncrease"), ("Boosted", boosted, "AncestralBoostDamage")] {
            if uptime > 0.0 {
                has_any = true;
                let each = c.scale(&[scale]);
                self.put(format!("{name}AttackUptimeRatio"), uptime * 100.0);
                self.put(format!("{name}AttackAvgDmg"), each);
                self.put(format!("{name}AttackHitEffect"), each * uptime);
                self.put(format!("{name}AttackMaxHitEffect"), each);
            }
        }
        let mut impact = [1.0, 1.0];
        if base.skill.ancestors_copy && boosted > 0.0 {
            self.put("AncestralSpiritCount", 2.0);
            self.put("AncestralCallUptimeRatio", boosted * 100.0);
        } else if !base.skill.is_strike && boosted > 0.0 {
            let more = 0.3 * c.known.get("StepBoostEffect").unwrap_or(1.0);
            impact = [1.0 + more * boosted, 1.0 + more];
            let name = match (c.flag("AncestralEmpowerment"), base.skill.is_slam) {
                (true, true) if c.base("FistOfWarCooldown") > 0.0 => "AncestralEmpowermentCombined",
                (true, true) => "AncestralEmpowerment",
                (false, true) if c.base("FistOfWarCooldown") > 0.0 => "FistOfWar",
                _ => "AncestralBoost",
            };
            self.put(format!("{name}UptimeRatio"), boosted * 100.0);
            self.put(format!("Avg{name}Damage"), more);
            self.put(format!("Avg{name}DamageEffect"), impact[0]);
            self.put(format!("Max{name}DamageEffect"), impact[1]);
        }
        if !(base.skill.ancestors_copy && boosted > 0.0) {
            self.put("TheoreticalOffensiveWarcryEffect", impact[0]);
            self.put("TheoreticalMaxOffensiveWarcryEffect", impact[1]);
        }
        self.set("CreateWarcryOffensiveCalcSection", has_any);
        if base.skill.is_strike && base.skill.ancestors_copy && boosted > 0.0 {
            if let Some(targets) = self.numbers.get_mut("StrikeTargets") {
                *targets += 2.0;
            }
        }
    }

    fn stun(&mut self, c: &Character, hand: &str) {
        let reduced = -c.inc(&["EnemyStunThreshold"]);
        let lowered = if reduced > 75.0 { 75.0 + (reduced - 75.0) * 25.0 / (reduced - 50.0) } else { reduced };
        self.put(format!("{hand}EnemyStunThresholdMod"), 1.0 - lowered / 100.0);
        let crit = c.known.get(&format!("{hand}CritChance")).unwrap_or_else(|| c.known("CritChance")) / 100.0;
        let longer = 1.0 + (c.inc(&["EnemyStunDuration"]) + c.inc(&["EnemyStunDurationOnCrit"]) * crit) / 100.0;
        let doubled = 1.0 + c.base("DoubleEnemyStunDurationChance").min(100.0) / 100.0;
        self.put(format!("{hand}EnemyStunDuration"), STUN_DURATION * c.more(&["EnemyStunDuration"]) * longer * doubled);
    }

    pub(crate) fn add_needs(&mut self, needs: impl IntoIterator<Item = (&'static str, f64, f64)>) {
        for (attribute, needed, held) in needs {
            let name = match attribute {
                "Str" => "ReqStrString",
                "Dex" => "ReqDexString",
                "Int" => "ReqIntString",
                _ => "ReqOmniString",
            };
            let colour = if needed > held { "^xDD0022" } else { "" };
            self.words.insert(name, format!("{colour}{needed}"));
        }
    }
}
