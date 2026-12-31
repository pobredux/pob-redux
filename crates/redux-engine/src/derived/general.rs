use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::ModType;

use super::{tenths, Character, Found};

pub(super) const SHOWN: &[&str] = &[
    "CharmChargesGained",
    "CorruptedBloodImmune",
    "LifeRecoveryRate",
    "LootQuantity",
    "LootRarity",
    "ManaRecoveryRate",
    "GlobalAttributeRequirements",
    "GlobalGemAttributeRequirements",
    "GlobalItemAttributeRequirements",
    "GlobalWeaponAttributeRequirements",
    "LifeFlaskRecoveryAppliesToWard",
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
    "MaximumDarkness",
    "TinctureEffect",
    "MagicTinctureEffect",
    "TinctureLimit",
    "Omniscience",
    "Condition:CanGainDarkness",
];

pub(super) fn general(c: &Character, base: &CalcedBase, out: &mut Found) {
    let worn = [&base.body_def, &base.helmet_def, &base.gloves_def, &base.boots_def, &base.shield_def, &base.other_def];
    out.push(("Gear:Armour", worn.iter().map(|slot| slot.armour).sum()));
    out.push(("Gear:Evasion", worn.iter().map(|slot| slot.evasion).sum()));
    out.push(("Gear:EnergyShield", worn.iter().map(|slot| slot.energy_shield).sum()));
    out.push(("Gear:Ward", base.gear_ward));
    regeneration(c, base.game, &RAGE, [c.known("Rage"), 0.0], out);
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
        let held = if c.condition("EclipseActive") { None } else { c.fixed("Darkness") };
        out.push(("CurrentDarkness", held.unwrap_or(maximum).clamp(0.0, maximum.max(0.0))));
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
    let from_flask = if name == "Ward" { c.base("LifeFlaskRecoveryAppliesToWard") / 100.0 * c.known("StepLifeFlaskRate") } else { 0.0 };
    let from_mana = if name == "Ward" && c.flag("ManaRegenerationRecoversWard") {
        let steps = ["StepManaRegenBase", "StepManaRegenIncreased", "StepManaRegenMore"].map(|step| c.known.get(step));
        steps.into_iter().try_fold(1.0, |rate, step| Some(rate * step?))
    } else {
        Some(0.0)
    };
    let Some(from_mana) = from_mana else { return };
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
    let recovery = (c.base(&part("Recovery")) + from_mana + from_flask + rate * c.base(&part("RecoveryPerRegen"))) * recovers;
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
