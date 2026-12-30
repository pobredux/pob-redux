use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::ModType;

use super::{tenths, Character, Found};

pub(super) const SHOWN: &[&str] = &[
    "CharmChargesGained",
    "CorruptedBloodImmune",
    "DeflectedLifeRecoup",
    "LifeRecoveryRate",
    "LootQuantity",
    "LootRarity",
    "ManaRecoveryRate",
    "GlobalAttributeRequirements",
    "GlobalGemAttributeRequirements",
    "GlobalItemAttributeRequirements",
    "GlobalWeaponAttributeRequirements",
    "LifeFlaskRecoveryAppliesToWard",
    "LoyaltyLifeRecoup",
    "ManaRegenAppliesToRageRegen",
    "ManaRegenerationRecoversWard",
    "PresenceArea",
    "PresenceRadius",
    "RageDegen",
    "RageRecovery",
    "RageRecoveryPerRegen",
    "RageRecoveryRate",
    "RageRegen",
    "RageRegenPercent",
    "SpellSuppressionEffect",
    "SurroundedArea",
    "SurroundedRadius",
    "WardDegen",
    "WardRecovery",
    "WardRecoveryRate",
    "WardRegen",
    "WardRegenPercent",
    "PhysicalDamageMitigatedLifePseudoRecoup",
    "PhysicalDamagePreventedLifeRecoup",
    "LightningDamagePreventedLifeRecoup",
    "ColdDamagePreventedLifeRecoup",
    "FireDamagePreventedLifeRecoup",
    "ChaosDamagePreventedLifeRecoup",
    "PhysicalDamageMitigatedManaPseudoRecoup",
    "PhysicalDamageMitigatedEnergyShieldPseudoRecoup",
    "LifeLossPrevented",
    "LifeLossBelowHalfPrevented",
    "MaximumDarkness",
    "TinctureEffect",
    "MagicTinctureEffect",
    "TinctureLimit",
    "Omniscience",
    "Condition:CanGainDarkness",
    "DeflectedManaRecoup",
    "DeflectedEnergyShieldRecoup",
    "PowerChargesConvertToAbsorptionCharges",
    "LifeRecoup",
    "ManaRecoup",
    "EnergyShieldRecoup",
    "PhysicalLifeRecoup",
    "LightningLifeRecoup",
    "ColdLifeRecoup",
    "FireLifeRecoup",
    "ChaosLifeRecoup",
    "ElementalLifeRecoup",
    "PhysicalManaRecoup",
    "LightningManaRecoup",
    "ColdManaRecoup",
    "FireManaRecoup",
    "ChaosManaRecoup",
    "ElementalManaRecoup",
    "PhysicalEnergyShieldRecoup",
    "LightningEnergyShieldRecoup",
    "ColdEnergyShieldRecoup",
    "FireEnergyShieldRecoup",
    "ChaosEnergyShieldRecoup",
    "ElementalEnergyShieldRecoup",
];

pub(super) const RECOUP_MOVES: &[&str] = &[
    "AddLifeRecoupToManaRecoup",
    "AddLifeRecoupToEnergyShieldRecoup",
    "AddManaRecoupToLifeRecoup",
    "AddManaRecoupToEnergyShieldRecoup",
    "AddEnergyShieldRecoupToLifeRecoup",
    "AddEnergyShieldRecoupToManaRecoup",
    "EnergyShieldRecoupInsteadOfLife",
];

pub(super) fn general(c: &Character, base: &CalcedBase, out: &mut Found) {
    let worn = [&base.body_def, &base.helmet_def, &base.gloves_def, &base.boots_def, &base.shield_def, &base.other_def];
    out.push(("Gear:Armour", worn.iter().map(|slot| slot.armour).sum()));
    out.push(("Gear:Evasion", worn.iter().map(|slot| slot.evasion).sum()));
    out.push(("Gear:EnergyShield", worn.iter().map(|slot| slot.energy_shield).sum()));
    out.push(("Gear:Ward", base.gear_ward));
    regeneration(c, base.game, &RAGE, [c.known("Rage"), 0.0], out);
    recoup(c, out);
    match base.game {
        Game::Poe1 => {
            if c.inc(&["TinctureEffect", "MagicTinctureEffect"]) == 0.0 && c.base("TinctureLimit") == 0.0 {
                out.extend([("TinctureEffect", 0.0), ("TinctureLimit", 1.0)]);
            }
            if !c.flag("Omniscience") {
                out.push(("Omni", 0.0));
            }
            out.push(("SpellSuppressionEffect", (40.0 + c.base("SpellSuppressionEffect")).max(0.0)));
        }
        Game::Poe2 => {
            for ailment in ["SelfSapEffect", "SelfBrittleEffect", "SelfScorchEffect", "SelfSapDuration", "SelfBrittleDuration", "SelfScorchDuration"] {
                out.push((ailment, 0.0));
            }
            regeneration(c, base.game, &WARD, [c.known("Ward"), 5.0], out);
            out.push(("PresenceRadiusMetres", buff_radius(c, "Presence", 40.0)));
            out.push(("SurroundedRadiusMetres", buff_radius(c, "Surrounded", 30.0)));
            out.push(("GlobalItemAttributeRequirements", c.scale(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements"])));
            out.push(("GlobalGemAttributeRequirements", c.scale(&["GlobalAttributeRequirements", "GlobalGemAttributeRequirements"])));
            out.push((
                "GlobalWeaponAttributeRequirements",
                c.scale(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements"]),
            ));
        }
    }
}

pub(super) fn darkness(c: &Character, has_gem: bool, out: &mut Found) {
    let maximum = ((30.0 + c.base("MaximumDarkness")) * c.scale(&["MaximumDarkness"])).floor();
    // Skills that items grant can give Darkness too, and they are not looked up here.
    if has_gem || maximum > 30.0 || c.flag("Condition:CanGainDarkness") {
        out.push(("MaximumDarkness", maximum));
    }
}

/// Only a character without any recoup, whose answer needs no damage taken.
fn recoup(c: &Character, out: &mut Found) {
    if RECOUP_MOVES.iter().any(|name| c.flag(name)) || c.flag("PowerChargesConvertToAbsorptionCharges") {
        return;
    }
    let has = |resource: &str| {
        let sources = ["", "Physical", "Lightning", "Cold", "Fire", "Chaos", "Elemental", "Deflected", "Loyalty"];
        let prevented = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
        sources.iter().any(|kind| c.base(&format!("{kind}{resource}Recoup")) != 0.0)
            || prevented.iter().any(|kind| c.base(&format!("{kind}DamagePrevented{resource}Recoup")) != 0.0)
            || c.base(&format!("PhysicalDamageMitigated{resource}PseudoRecoup")) != 0.0
    };
    if !has("Life") {
        out.extend([("LifeRecoupRecoveryAvg", 0.0), ("LifeRecoupRecoveryMax", 0.0)]);
        if c.base("LifeLossPrevented") == 0.0 && c.base("LifeLossBelowHalfPrevented") == 0.0 {
            out.push(("netLifeRecoupAndLossLostOverTimeAvg", 0.0));
        }
    }
    if !has("Mana") {
        out.extend([("ManaRecoupRecoveryAvg", 0.0), ("ManaRecoupRecoveryMax", 0.0)]);
    }
    if !has("EnergyShield") {
        out.extend([("EnergyShieldRecoupRecoveryAvg", 0.0), ("EnergyShieldRecoupRecoveryMax", 0.0)]);
    }
}

struct Regenerated {
    name: &'static str,
    recovery: &'static str,
    percent: &'static str,
    steps: [&'static str; 9],
}

const RAGE: Regenerated = Regenerated {
    name: "Rage",
    recovery: "RageRegenRecovery",
    percent: "RageRegenPercent",
    steps: [
        "StepRageRegenBase",
        "StepRageRegenIncreased",
        "StepRageRegenMore",
        "StepRageRegenRecoveryRate",
        "StepRageRegenRate",
        "StepRageRegenKept",
        "RageDegen",
        "RageRecovery",
        "StepRageOverflow",
    ],
};

const WARD: Regenerated = Regenerated {
    name: "Ward",
    recovery: "WardRegenRecovery",
    percent: "WardRegenPercent",
    steps: [
        "StepWardRegenBase",
        "StepWardRegenIncreased",
        "StepWardRegenMore",
        "StepWardRegenRecoveryRate",
        "StepWardRegenRate",
        "StepWardRegenKept",
        "WardDegen",
        "WardRecovery",
        "StepWardOverflow",
    ],
};

fn regeneration(c: &Character, game: Game, of: &Regenerated, [pool, inherent]: [f64; 2], out: &mut Found) {
    let name = of.name;
    let from_elsewhere = c.flag("ManaRegenerationRecoversWard") || c.base("LifeFlaskRecoveryAppliesToWard") != 0.0;
    if name == "Ward" && from_elsewhere {
        return;
    }
    let part = |part: &str| format!("{name}{part}");
    let regen = part("Regen");
    let recovers = c.scale(&[&part("RecoveryRate")]);
    let mana_too = if name == "Rage" && c.flag("ManaRegenAppliesToRageRegen") { c.inc(&["ManaRegen"]) } else { 0.0 };
    let base = c.base(&regen) + pool * (inherent + c.base(&part("RegenPercent"))) / 100.0;
    let names = [&regen[..], &part("RecoveryRate")];
    let names = if game == Game::Poe1 { &names[..1] } else { &names[..] };
    let [increased, more] = [1.0 + (c.inc(names) + mana_too) / 100.0, c.more(names)];
    let rate_after = if game == Game::Poe1 { recovers } else { 1.0 };
    let rate = tenths(base * increased * more * rate_after);
    let degen = (c.base(&part("Degen")) + pool * c.base(&part("DegenPercent")) / 100.0).max(0.0) * c.scale(&[&part("Degen")]);
    let recovery = (c.base(&part("Recovery")) + rate * c.base(&part("RecoveryPerRegen"))) * recovers;
    let total = rate - degen + recovery;
    out.push((of.recovery, total));
    out.push((of.percent, if pool > 0.0 { tenths(total / pool * 100.0) } else { 0.0 }));
    out.extend(of.steps.into_iter().zip([base, increased, more, recovers, rate, rate, degen, recovery, 0.0]));
}

fn buff_radius(c: &Character, name: &str, base: f64) -> f64 {
    let (radius, area) = (format!("{name}Radius"), format!("{name}Area"));
    let radius = c.fixed(&radius).unwrap_or((base + c.base(&radius)) * c.scale(&[&radius]));
    let area = (1.0 + c.sum(ModType::Inc, &[&area]) / 100.0) * c.more(&[&area]);
    (radius * area.max(0.0).sqrt() + 1e-9).floor() / 10.0
}
