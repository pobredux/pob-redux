use redux_calc::IncomingHits;
use redux_core::Game;
use redux_mods::store::BUFF_SOURCES;
use redux_mods::{ModFlags, ModType};

use super::{Character, Found};

pub(super) const SHOWN: &[&str] = &[
    "ChaosDamageReduction",
    "ChaosDamageTaken",
    "ChaosDamageTakenFromManaBeforeLife",
    "ChaosDamageTakenOverTime",
    "ChaosNotDoubleESDamage",
    "ChaosResistMax",
    "ColdDamageReduction",
    "ColdDamageTaken",
    "ColdDamageTakenFromManaBeforeLife",
    "ColdDamageTakenOverTime",
    "DamageReductionMax",
    "DamageTaken",
    "DamageTakenFromManaBeforeLife",
    "DamageTakenOverTime",
    "ElementalDamageReduction",
    "ElementalDamageTaken",
    "ElementalDamageTakenOverTime",
    "EternalLife",
    "FireDamageReduction",
    "FireDamageTaken",
    "FireDamageTakenFromManaBeforeLife",
    "FireDamageTakenOverTime",
    "LightningDamageReduction",
    "LightningDamageTaken",
    "LightningDamageTakenFromManaBeforeLife",
    "LightningDamageTakenOverTime",
    "ManaCanOverflow",
    "PhysicalDamageReduction",
    "PhysicalDamageTaken",
    "PhysicalDamageTakenFromManaBeforeLife",
    "PhysicalDamageTakenOverTime",
    "WardBypass",
];

struct DamageType {
    name: &'static str,
    elemental: bool,
    resist: Option<&'static str>,
    taken_dot_mult: &'static str,
    total_pool: &'static str,
    dot_ehp: &'static str,
    mana_life: &'static str,
    dot_steps: [&'static str; 4],
    mind_over_matter: &'static str,
}

macro_rules! damage_type {
    ($name:literal, $elemental:expr, $resist:expr) => {
        DamageType {
            name: $name,
            elemental: $elemental,
            resist: $resist,
            taken_dot_mult: concat!($name, "TakenDotMult"),
            total_pool: concat!($name, "TotalPool"),
            dot_ehp: concat!($name, "DotEHP"),
            mana_life: concat!($name, "ManaEffectiveLife"),
            dot_steps: [
                concat!("Step", $name, "DotResist"),
                concat!("Step", $name, "DotReduction"),
                concat!("Step", $name, "DotIncreased"),
                concat!("Step", $name, "DotMore"),
            ],
            mind_over_matter: concat!($name, "MindOverMatter"),
        }
    };
}

const DAMAGE_TYPES: [DamageType; 5] = [
    damage_type!("Physical", false, None),
    damage_type!("Lightning", true, Some("Lightning")),
    damage_type!("Cold", true, Some("Cold")),
    damage_type!("Fire", true, Some("Fire")),
    damage_type!("Chaos", false, Some("Chaos")),
];

/// The part of the pool Mind over Matter lets mana take, with `mind` and `bypass` as fractions.
fn life_with_mana(c: &Character, game: Game, mind: f64, bypass: f64) -> f64 {
    let life = c.known("LifeRecoverable");
    if mind <= 0.0 {
        return life;
    }
    let mana = c.known("ManaUnreserved").max(0.0);
    let shield = c.known("EnergyShieldRecoveryCap");
    let shield_first = game == Game::Poe1 && c.flag("EnergyShieldProtectsMana") && bypass < 1.0;
    if game == Game::Poe1 {
        let most = if mind < 1.0 { life / (1.0 - mind) - life } else { f64::INFINITY };
        let usable = mana.min(most).floor();
        let covered = if shield_first {
            shield
                .min(most * (1.0 - bypass))
                .min((life + usable) / (1.0 - (1.0 - bypass) * mind) - (life + usable))
                .floor()
        } else {
            0.0
        };
        return life + (most - covered).min(usable).floor() + covered;
    }
    let pool = match (shield_first, bypass > 0.0) {
        (false, _) => mana,
        (true, false) => mana + shield,
        (true, true) => {
            let protected = (mana / bypass - mana).min(shield);
            (mana - protected).max(-life) + (mana + life).min(protected) / bypass
        }
    };
    if mind >= 1.0 {
        return life + pool;
    }
    let protected = pool / mind * (1.0 - mind);
    (life - protected).max(0.0) + life.min(protected) / (1.0 - mind)
}

pub(super) fn pools(c: &Character, game: Game, out: &mut Found) {
    let shield = c.known("EnergyShieldRecoveryCap");
    let shared = c.base("DamageTakenFromManaBeforeLife").min(100.0);
    out.push(("sharedMindOverMatter", shared));
    let bypasses = DAMAGE_TYPES.each_ref().map(|ty| c.known(&format!("{}EnergyShieldBypass", ty.name)) / 100.0);
    let least_bypass = bypasses.into_iter().fold(1.0, f64::min);
    let overflows = c.flag("ManaCanOverflow");
    for (ty, bypass) in DAMAGE_TYPES.iter().zip(bypasses) {
        let own = c.base(&format!("{}DamageTakenFromManaBeforeLife", ty.name)).min(100.0 - shared);
        out.push((ty.mind_over_matter, own));
        let parts = over_time_parts(c, game, ty);
        let multiplier = parts.map(|parts| parts.iter().product::<f64>().max(0.0));
        out.extend(parts.into_iter().flat_map(|parts| ty.dot_steps.into_iter().zip(parts)));
        out.extend(multiplier.map(|multiplier| (ty.taken_dot_mult, multiplier)));
        if overflows {
            continue;
        }
        let specific = own > 0.0 || bypass > least_bypass && shared > 0.0;
        let bypassed = if specific { bypass } else { least_bypass };
        let mind = if specific { own + shared } else { shared };
        let mut pool = life_with_mana(c, game, mind / 100.0, bypassed);
        out.push((ty.mana_life, pool));
        let shield = if game == Game::Poe2 && ty.name == "Chaos" && !c.flag("ChaosNotDoubleESDamage") { shield / 2.0 } else { shield };
        if game == Game::Poe2 && c.flag("EternalLife") {
            pool += shield / (1.0 - bypass);
        } else if bypass < 1.0 && (game == Game::Poe2 || !c.flag("EnergyShieldProtectsMana")) {
            if bypass > 0.0 {
                let protected = shield / (1.0 - bypass) * bypass;
                pool = (pool - protected).max(0.0) + pool.min(protected) / bypass;
            } else {
                pool += shield;
            }
        }
        if game == Game::Poe2 && c.base("WardBypass") == 0.0 {
            pool += c.known("Ward");
        }
        out.push((ty.total_pool, pool));
        out.extend(multiplier.map(|multiplier| (ty.dot_ehp, pool / multiplier)));
    }
}

fn resistance_over_time(c: &Character, element: &str, elemental: bool) -> f64 {
    let resist = format!("{element}Resist");
    let known = c.known(&resist);
    let names = |suffix: &str| {
        let own = format!("{element}Resist{suffix}");
        if elemental { vec![own, format!("ElementalResist{suffix}")] } else { vec![own] }
    };
    let added: f64 = names("").iter().map(|name| c.base_with(name, ModFlags::DOT) - c.base(name)).sum();
    if added == 0.0 {
        return known;
    }
    let over = c.known(&format!("{element}ResistOverCap"));
    let cap = if over > 0.0 { known } else { (75.0 + names("Max").iter().map(|name| c.base(name)).sum::<f64>()).min(90.0) };
    let added = added * (1.0 + c.inc(&[&resist]) / 100.0);
    (known + over + added).trunc().min(cap)
}

/// None under an Arctic Armour buff, whose hit-only reduction is stored as one against all damage.
fn over_time_parts(c: &Character, game: Game, ty: &DamageType) -> Option<[f64; 4]> {
    let mut buffed = false;
    c.each_with_source(ModType::More, &format!("{}DamageTaken", ty.name), |_, from| buffed |= BUFF_SOURCES.contains(&from));
    if buffed {
        return None;
    }
    let resist = match ty.resist {
        Some(element) if !c.flag(&format!("SelfIgnore{element}Resistance")) => resistance_over_time(c, element, ty.elemental),
        _ => 0.0,
    };
    let suffixed = |suffix: &str| {
        let mut names = vec![suffix.to_string(), format!("{}{suffix}", ty.name)];
        if ty.elemental {
            names.push(format!("Elemental{suffix}"));
        }
        names
    };
    let own_reduction = format!("{}DamageReduction", ty.name);
    let reduction = if c.flag(&format!("SelfIgnoreBase{own_reduction}")) {
        0.0
    } else if let Some(fixed) = c.fixed(&own_reduction).filter(|_| game == Game::Poe1) {
        fixed
    } else {
        let mut total = c.base(&own_reduction);
        if ty.elemental {
            total += c.base("ElementalDamageReduction");
        }
        let cap = c.highest("DamageReductionMax").unwrap_or(90.0);
        let own_cap = c.highest(&format!("{}DamageReductionMax", ty.name)).unwrap_or(90.0);
        total.max(0.0).min(cap).min(own_cap)
    };
    let names = [suffixed("DamageTaken"), suffixed("DamageTakenOverTime")].concat();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let increased = 1.0 + c.sum(ModType::Inc, &names) / 100.0;
    Some([1.0 - resist / 100.0, 1.0 - reduction / 100.0, increased, c.more(&names)])
}

pub(super) fn stun_damage(c: &Character, game: Game, hits: IncomingHits) -> f64 {
    let damage = c.known("totalTakenHit") + c.known("PhysicalTakenHit") * 0.25;
    let average = hits == IncomingHits::default();
    damage * match (game, average) {
        (Game::Poe1, true) => 0.75,
        (Game::Poe1, false) => (1.0 + 0.75 * 3.0) / 4.0,
        (Game::Poe2, true) => PHYSICAL_STUN,
        (Game::Poe2, false) => PHYSICAL_STUN * (1.0 + MELEE_STUN * 3.0) / 4.0,
    }
}

pub(super) fn stun_chance(c: &Character, game: Game, hits: IncomingHits, threshold: f64, not_avoided: f64) -> f64 {
    let damage = stun_damage(c, game, hits);
    let chance = (200.0 * damage / threshold).min(100.0);
    let enough = if game == Game::Poe1 { chance > 20.0 } else { chance >= 15.0 };
    if enough { chance * not_avoided / 100.0 } else { 0.0 }
}

const PHYSICAL_STUN: f64 = 1.0;
const MELEE_STUN: f64 = 0.33;
