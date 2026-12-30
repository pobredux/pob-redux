use redux_calc::CalcedBase;
use redux_core::Game;

use super::{Character, Found};

pub(super) const SHOWN: &[&str] = &[
    "3SecondEnergyShieldRecoup",
    "3SecondLifeRecoup",
    "3SecondManaRecoup",
    "3SecondRecoup",
    "4SecondEnergyShieldRecoup",
    "4SecondLifeRecoup",
    "4SecondManaRecoup",
    "4SecondRecoup",
    "AddEnergyShieldRecoupToLifeRecoup",
    "AddEnergyShieldRecoupToManaRecoup",
    "AddLifeRecoupToEnergyShieldRecoup",
    "AddLifeRecoupToManaRecoup",
    "AddManaRecoupToEnergyShieldRecoup",
    "AddManaRecoupToLifeRecoup",
    "CannotGainEnergyShield",
    "CannotGainLife",
    "CannotGainMana",
    "CannotRecoupLife",
    "EnergyShieldRecoupInsteadOfLife",
    "EnergyShieldRecoveryRate",
    "LifeLossBelowHalfLost",
    "LifeLossBelowHalfPrevented",
    "LifeLossLost",
    "LifeLossPrevented",
    "LifeRecoveryRate",
    "LifeRegenerationRecoversEnergyShield",
    "LifeRegenerationRecoversMana",
    "ManaRecoveryRate",
    "ManaRegenerationRecoversEnergyShield",
    "NoEnergyShieldRegen",
    "NoLifeRegen",
    "NoManaRegen",
    "PhysicalDamageMitigatedEnergyShieldPseudoRecoupDuration",
    "PhysicalDamageMitigatedLifePseudoRecoupDuration",
    "PhysicalDamageMitigatedManaPseudoRecoupDuration",
    "PowerChargesConvertToAbsorptionCharges",
    "RecoupRecoveryAmount",
    "RecoupSpeed",
    "UnaffectedByEnergyShieldRegen",
    "UnaffectedByLifeRegen",
    "UnaffectedByManaRegen",
];

const LIFE: usize = 0;
const ENERGY_SHIELD: usize = 2;
const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

struct Recouped {
    name: &'static str,
    /// Of all damage, then of each type.
    percent: [&'static str; 6],
    base: [&'static str; 6],
    rate: &'static str,
    time: &'static str,
    total: &'static str,
    max: &'static str,
    average: &'static str,
    regen: &'static str,
    /// Physical damage prevented, regenerated over time.
    pseudo: [&'static str; 5],
    extra: [&'static str; 2],
}

macro_rules! recouped {
    ($name:literal) => {
        Recouped {
            name: $name,
            percent: [
                concat!($name, "Recoup"),
                concat!("Physical", $name, "Recoup"),
                concat!("Lightning", $name, "Recoup"),
                concat!("Cold", $name, "Recoup"),
                concat!("Fire", $name, "Recoup"),
                concat!("Chaos", $name, "Recoup"),
            ],
            base: [
                concat!("Step", $name, "RecoupBase"),
                concat!("StepPhysical", $name, "RecoupBase"),
                concat!("StepLightning", $name, "RecoupBase"),
                concat!("StepCold", $name, "RecoupBase"),
                concat!("StepFire", $name, "RecoupBase"),
                concat!("StepChaos", $name, "RecoupBase"),
            ],
            rate: concat!("Step", $name, "RecoveryRate"),
            time: concat!("Step", $name, "RecoupTime"),
            total: concat!("Total", $name, "RecoupRecovery"),
            max: concat!($name, "RecoupRecoveryMax"),
            average: concat!($name, "RecoupRecoveryAvg"),
            regen: concat!($name, "Regen"),
            pseudo: [
                concat!("PhysicalDamageMitigated", $name, "PseudoRecoup"),
                concat!("PhysicalDamageMitigated", $name, "PseudoRecoupDuration"),
                concat!("Total", $name, "PseudoRecoup"),
                concat!("Step", $name, "PseudoRecoupBase"),
                concat!("Step", $name, "PseudoRecoupRegen"),
            ],
            extra: [concat!("Step", $name, "ExtraPseudoRecoup"), concat!("Step", $name, "ExtraPseudoRecoupTime")],
        }
    };
}

const RECOUPED: [Recouped; 3] = [recouped!("Life"), recouped!("Mana"), recouped!("EnergyShield")];

/// Percentages before recovery rates, by resource and by what was hit with.
fn base_percentages(c: &Character, game: Game) -> [[f64; 6]; 3] {
    let own = RECOUPED.each_ref().map(|to| to.percent.map(|name| c.base(name)));
    let mut found = own;
    let adds = |from: usize, to: usize| from != to && c.flag(&format!("Add{}RecoupTo{}Recoup", RECOUPED[from].name, RECOUPED[to].name));
    for from in 0..3 {
        for to in (0..3).filter(|&to| adds(from, to) && (game == Game::Poe1 || to == ENERGY_SHIELD)) {
            found[to][0] += found[from][0];
            // PoB works out each resource before it moves typed recoup back to an earlier one.
            if to > from {
                for kind in 1..6 {
                    found[to][kind] += found[from][kind];
                }
            }
        }
    }
    if game == Game::Poe1 {
        let moved = c.flag("EnergyShieldRecoupInsteadOfLife");
        if c.flag("CannotRecoupLife") {
            found[LIFE] = [0.0; 6];
        } else if moved {
            let life = std::mem::take(&mut found[LIFE]);
            for (shield, life) in found[ENERGY_SHIELD].iter_mut().zip(life) {
                *shield += life;
            }
        }
    }
    found
}

pub(super) fn recoup(c: &Character, base: &CalcedBase, out: &mut Found) {
    let game = base.game;
    if c.flag("PowerChargesConvertToAbsorptionCharges") {
        return;
    }
    let percentages = base_percentages(c, game);
    let amount = if game == Game::Poe1 { [1.0 + c.inc(&["RecoupRecoveryAmount"]) / 100.0, c.more(&["RecoupRecoveryAmount"])] } else { [1.0; 2] };
    let rates = RECOUPED.each_ref().map(|to| match to.name {
        "Life" if c.flag("CannotRecoverLifeOutsideLeech") => 1.0,
        name => c.scale(&[&format!("{name}RecoveryRate")]),
    });
    let times = RECOUPED.each_ref().map(|to| {
        let seconds = |short: f64, long: f64| {
            let faster = c.flag(&format!("{short}Second{}Recoup", to.name)) || c.flag(&format!("{short}SecondRecoup"));
            if faster { short } else { long }
        };
        if game == Game::Poe1 { seconds(3.0, 4.0) } else { seconds(4.0, 8.0) / c.scale(&["RecoupSpeed"]).max(0.01) }
    });
    out.extend([("StepRecoupIncreased", amount[0]), ("StepRecoupMore", amount[1])]);
    let mut any = 0.0;
    let mut recouped = [[0.0; 6]; 3];
    for (at, to) in RECOUPED.iter().enumerate() {
        out.extend([(to.rate, rates[at]), (to.time, times[at])]);
        for (kind, percent) in recouped[at].iter_mut().enumerate() {
            *percent = percentages[at][kind] * rates[at] * amount[0] * amount[1];
            any += *percent;
            out.extend([(to.base[kind], percentages[at][kind]), (to.percent[kind], *percent)]);
        }
    }
    let mut deflected = [0.0; 3];
    let mut loyalty = 0.0;
    let mut prevented = [0.0; 5];
    if game == Game::Poe2 {
        let of_deflected = c.base("DeflectedLifeRecoup");
        let shield = if c.flag("AddLifeRecoupToEnergyShieldRecoup") { of_deflected } else { 0.0 };
        deflected = [of_deflected * rates[LIFE], 0.0, shield * rates[ENERGY_SHIELD]];
        loyalty = c.base("LoyaltyLifeRecoup") * rates[LIFE];
        prevented = TYPES.map(|kind| c.base(&format!("{kind}DamagePreventedLifeRecoup")) * rates[LIFE]);
        any += deflected.iter().sum::<f64>() + loyalty + prevented.iter().sum::<f64>();
        out.extend([
            ("StepDeflectedLifeRecoupBase", of_deflected),
            ("DeflectedLifeRecoup", deflected[LIFE]),
            ("StepDeflectedEnergyShieldRecoupBase", shield),
            ("DeflectedEnergyShieldRecoup", deflected[ENERGY_SHIELD]),
            ("StepLoyaltyLifeRecoupBase", c.base("LoyaltyLifeRecoup")),
            ("LoyaltyLifeRecoup", loyalty),
        ]);
    }
    let regenerated: [Option<[f64; 2]>; 3] = std::array::from_fn(|at| {
        let to = &RECOUPED[at];
        let blocked = c.flag(&format!("No{}Regen", to.name)) || c.flag(&format!("CannotGain{}", to.name));
        let own = c.base(to.pseudo[0]);
        if blocked || own <= 0.0 {
            return None;
        }
        let seconds = c.base(to.pseudo[1]);
        let seconds = if seconds == 0.0 { 4.0 } else { seconds };
        let regen = c.scale(&[to.regen]);
        let percent = own * regen * rates[at];
        any += percent;
        out.extend([(to.pseudo[0], percent), (to.pseudo[1], seconds), (to.pseudo[3], own), (to.pseudo[4], regen)]);
        Some([percent, seconds])
    });
    let prevents_loss = c.base("LifeLossPrevented") != 0.0 || c.base("LifeLossBelowHalfPrevented") != 0.0;
    if any <= 0.0 {
        out.extend(RECOUPED.iter().flat_map(|to| [(to.max, 0.0), (to.average, 0.0)]));
    }
    let known = |name: &str| c.known.get(name);
    // Only PoE1 has no survival time to rely on.
    let survives = known("EHPSurvivalTime");
    let mut life_per_second = [Some(0.0), Some(0.0)];
    if any > 0.0 {
        let Some(hits) = known("NumberOfMitigatedDamagingHits").filter(|hits| hits.is_finite()) else { return };
        let mut taken = [0.0; 5];
        for (taken, kind) in taken.iter_mut().zip(TYPES) {
            let Some(amount) = known(&format!("{kind}RecoupableDamageTaken")) else { return };
            *taken = amount;
        }
        let stopped = |kind: &str| c.known(&format!("{kind}TakenDamage")) - c.known(&format!("{kind}TakenHit"));
        let total: f64 = taken.iter().sum();
        let deflection = c.known("DeflectChance") / 100.0;
        let deflected_weight = deflection * (1.0 - c.known("DeflectEffect") / 100.0);
        let weight = 1.0 - deflection + deflected_weight;
        let from_deflected = if weight > 0.0 { total * deflected_weight / weight } else { 0.0 };
        out.extend([("StepRecoupableDamage", total), ("StepRecoupableDeflected", from_deflected)]);
        let mut extra: [Option<[f64; 2]>; 3] = [None; 3];
        for (at, to) in RECOUPED.iter().enumerate() {
            let mut recovered = recouped[at][0] / 100.0 * total + deflected[at] / 100.0 * from_deflected;
            for (percent, taken) in recouped[at][1..].iter().zip(taken) {
                recovered += (percent / 100.0 * taken).max(0.0);
            }
            if at == LIFE {
                let share = c.known("StepCompanionShare");
                if loyalty > 0.0 && share < 100.0 {
                    let redirected = (total * base.ally_lives.loyal_share() / (100.0 - share)).min(c.known("StepCompanionLife"));
                    out.push(("LoyaltyRedirectedDamage", redirected));
                    recovered += loyalty / 100.0 * redirected;
                }
                for (percent, kind) in prevented.iter().zip(TYPES) {
                    recovered += percent / 100.0 * stopped(kind).max(0.0) * hits;
                }
            }
            let [percent, seconds] = regenerated[at].unwrap_or([0.0, 4.0]);
            let mut pseudo = percent / 100.0 * hits * stopped("Physical");
            if pseudo != 0.0 {
                for next in at + 1..3 {
                    let name = RECOUPED[next].name;
                    let refused = ["UnaffectedBy{}Regen", "No{}Regen", "CannotGain{}"].iter().any(|flag| c.flag(&flag.replace("{}", name)));
                    if !refused && c.flag(&format!("{}RegenerationRecovers{name}", to.name)) {
                        extra[next] = Some([pseudo * rates[next] / rates[at], seconds]);
                    }
                }
            }
            if c.flag(&format!("UnaffectedBy{}Regen", to.name)) {
                pseudo = 0.0;
            }
            let per_second = |waits: f64| {
                let [more, over] = extra[at].unwrap_or([0.0, 4.0]);
                recovered / (waits + times[at]) + pseudo / (waits + seconds) + more / (waits + over)
            };
            out.extend([(to.total, recovered), (to.pseudo[2], pseudo), (to.max, per_second(0.0))]);
            let average = survives.map(per_second);
            out.extend(average.map(|average| (to.average, average)));
            if at == LIFE {
                life_per_second = [Some(per_second(0.0)), average];
            }
            if let Some(extra) = extra[at] {
                out.extend(to.extra.into_iter().zip(extra));
            }
        }
    }
    let mut lost_per_second = [Some(0.0), Some(0.0)];
    if prevents_loss {
        let [Some(lost), Some(below_half)] = ["LifeLossLostOverTime", "LifeBelowHalfLossLostOverTime"].map(known) else { return };
        let own_share = if game == Game::Poe1 { 1.0 } else { c.base("LifeLossLost") / 100.0 };
        let below_half_share = c.base("LifeLossBelowHalfLost") / 100.0;
        let total = lost * own_share + below_half * below_half_share;
        lost_per_second = [Some(total / 4.0), survives.map(|time| total / (time + 4.0))];
        out.extend([("StepLifeLossLost", own_share), ("StepLifeLossBelowHalfLost", below_half_share)]);
        out.extend(["LifeLossLostMax", "LifeLossLostAvg"].into_iter().zip(lost_per_second).filter_map(|(name, value)| Some((name, value?))));
    }
    let nets = ["netLifeRecoupAndLossLostOverTimeMax", "netLifeRecoupAndLossLostOverTimeAvg"];
    for (at, name) in nets.into_iter().enumerate() {
        if let (Some(gained), Some(lost)) = (life_per_second[at], lost_per_second[at]) {
            out.push((name, gained - lost));
        }
    }
}
