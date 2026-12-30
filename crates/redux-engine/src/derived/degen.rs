use redux_core::Game;

use super::{Character, Found};

pub(super) const SHOWN: &[&str] = &[
    "ChaosDegen",
    "ColdDegen",
    "FireDegen",
    "LifeAndEnergyShieldLostPerChaosSkill",
    "LightningDegen",
    "PhysicalDamageTakenOverTimeAsChaos",
    "PhysicalDegen",
    "SelfIgniteFromCrit",
];

struct Degen {
    name: &'static str,
    base: &'static str,
    total: &'static str,
    /// What life, mana and energy shield lose.
    lost: [&'static str; 3],
    taken_as: [&'static str; 5],
}

macro_rules! degen {
    ($name:literal) => {
        Degen {
            name: $name,
            base: concat!("Step", $name, "DegenBase"),
            total: concat!($name, "BuildDegen"),
            lost: [
                concat!("Step", $name, "LifeDegen"),
                concat!("Step", $name, "ManaDegen"),
                concat!("Step", $name, "EnergyShieldDegen"),
            ],
            taken_as: [
                concat!("Step", $name, "DegenAsPhysical"),
                concat!("Step", $name, "DegenAsLightning"),
                concat!("Step", $name, "DegenAsCold"),
                concat!("Step", $name, "DegenAsFire"),
                concat!("Step", $name, "DegenAsChaos"),
            ],
        }
    };
}

const DEGENS: [Degen; 5] = [degen!("Physical"), degen!("Lightning"), degen!("Cold"), degen!("Fire"), degen!("Chaos")];

/// In percent, by the type it is taken as.
fn taken_as(c: &Character, from: usize) -> [f64; 5] {
    let own = DEGENS[from].name;
    let mut shares = [0.0; 5];
    for (at, (share, to)) in shares.iter_mut().zip(&DEGENS).enumerate() {
        if at != from {
            *share = c.taken_over_time_as(&format!("{own}DamageTakenAs{}", to.name));
        }
    }
    match own {
        "Physical" => shares[4] += c.base("PhysicalDamageTakenOverTimeAsChaos"),
        "Chaos" => {}
        _ => shares[4] += c.taken_over_time_as("ElementalDamageTakenAsChaos"),
    }
    shares[from] = (100.0 - shares.iter().sum::<f64>()).max(0.0);
    shares
}

/// What the build does to itself. Nothing for a character without it, or when a part is not known.
pub(super) fn degen(c: &Character, game: Game, derived: &Found) -> Option<Found> {
    let found = |name: &str| derived.iter().find(|(own, _)| *own == name).map(|(_, value)| *value).or_else(|| c.known.get(name));
    if c.base("LifeAndEnergyShieldLostPerChaosSkill") != 0.0 {
        return None;
    }
    let mut out = Vec::new();
    let mut damage = [0.0; 5];
    for (from, ty) in DEGENS.iter().enumerate() {
        let mut base = c.base(&format!("{}Degen", ty.name));
        if ty.name == "Fire" && game == Game::Poe2 {
            base += c.base("SelfIgniteFromCrit") / 100.0 * (c.known("Life") + c.known("EnergyShield")) * c.scale(&["SelfIgniteEffect"]);
        }
        if base <= 0.0 {
            continue;
        }
        out.push((ty.base, base));
        let shares = taken_as(c, from);
        out.extend(ty.taken_as.into_iter().zip(shares));
        for ((damage, share), to) in damage.iter_mut().zip(shares).zip(&DEGENS).filter(|((_, share), _)| *share > 0.0) {
            *damage += base * share / 100.0 * found(&format!("{}TakenDotMult", to.name))?;
        }
    }
    let total: f64 = damage.iter().sum();
    if total == 0.0 {
        return None;
    }
    let shared_mind = found("sharedMindOverMatter")?;
    let shield_regenerates = found("EnergyShieldRegenRecovery")? > 0.0;
    let mut lost = [0.0; 3];
    for (ty, damage) in DEGENS.iter().zip(damage).filter(|(_, damage)| *damage > 0.0) {
        let mana = (found(&format!("{}MindOverMatter", ty.name))? + shared_mind) / 100.0;
        let bypass = found(&format!("{}EnergyShieldBypass", ty.name))? / 100.0;
        let parts = if !shield_regenerates {
            [1.0 - mana, mana, 0.0]
        } else if c.flag("EnergyShieldProtectsMana") {
            [1.0 - mana, bypass * mana, (1.0 - bypass) * mana]
        } else {
            [bypass * (1.0 - mana), bypass * mana, 1.0 - bypass]
        };
        out.push((ty.total, damage));
        for ((sum, share), name) in lost.iter_mut().zip(parts).zip(ty.lost) {
            *sum += damage * share;
            out.push((name, damage * share));
        }
    }
    let net = [
        found("LifeRegenRecovery")? - lost[0],
        found("ManaRegenRecovery")? - lost[1],
        found("EnergyShieldRegenRecovery")? - lost[2],
    ];
    let mut net_total: f64 = net.iter().sum();
    if game == Game::Poe2 {
        let ward = found("WardRegenRecovery")?;
        out.push(("NetWardRegen", ward));
        net_total += ward;
    }
    out.extend([
        ("TotalBuildDegen", total),
        ("NetLifeRegen", net[0]),
        ("NetManaRegen", net[1]),
        ("NetEnergyShieldRegen", net[2]),
        ("TotalNetRegen", net_total),
        ("StepTotalLifeDegen", lost[0]),
        ("StepTotalManaDegen", lost[1]),
        ("StepTotalEnergyShieldDegen", lost[2]),
    ]);
    Some(out)
}
