use crate::{StatId, StatInterner};

/// Damage types go in the order Physical, Lightning, Cold, Fire, Chaos.
const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
pub const LEECHED: [&str; 3] = ["Life", "Mana", "EnergyShield"];

/// What decides the leech, and the gain on hit and on kill, of one resource.
#[derive(Clone, Copy, Debug)]
pub struct LeechStats {
    pub of_damage: StatId,
    pub of_type: [StatId; TYPES.len()],
    pub of_elements: StatId,
    pub to_player: StatId,
    pub of_enemy: StatId,
    pub cannot: StatId,
    pub cannot_from_enemy: StatId,
    pub cannot_gain: StatId,
    /// The leech of physical damage counts for this type too.
    pub based_on: [StatId; TYPES.len()],
    pub based_on_elements: StatId,
    pub none_from_physical: StatId,
    pub instant: StatId,
    pub rate: StatId,
    pub amount: StatId,
    pub max_instance: StatId,
    pub max_rate: StatId,
    pub on_hit: StatId,
    pub on_hit_of_enemy: StatId,
    pub on_kill: StatId,
}

impl LeechStats {
    pub(crate) fn new(i: &mut StatInterner, resource: &str) -> Self {
        let mut named = |name: String| i.intern(&name);
        Self {
            of_damage: named(format!("Damage{resource}Leech")),
            of_type: TYPES.map(|kind| named(format!("{kind}Damage{resource}Leech"))),
            of_elements: named(format!("ElementalDamage{resource}Leech")),
            to_player: named(format!("Damage{resource}LeechToPlayer")),
            of_enemy: named(format!("Enemy:SelfDamage{resource}Leech")),
            cannot: named(format!("CannotLeech{resource}")),
            cannot_from_enemy: named(format!("Enemy:CannotLeech{resource}FromSelf")),
            cannot_gain: named(format!("CannotGain{resource}")),
            based_on: TYPES.map(|kind| named(format!("{resource}LeechBasedOn{kind}Damage"))),
            based_on_elements: named(format!("{resource}LeechBasedOnElementalDamage")),
            none_from_physical: named(format!("Condition:No{resource}LeechFromPhysicalDamage")),
            instant: named(format!("Instant{resource}Leech")),
            rate: named(format!("{resource}LeechRate")),
            amount: named(format!("{resource}LeechAmount")),
            max_instance: named(format!("Max{resource}LeechInstance")),
            max_rate: named(format!("Max{resource}LeechRate")),
            on_hit: named(format!("{resource}OnHit")),
            on_hit_of_enemy: named(format!("Enemy:Self{resource}OnHit")),
            on_kill: named(format!("{resource}OnKill")),
        }
    }

    pub(crate) fn named(&self, resource: &str, name: &str) -> Option<StatId> {
        let at = |list: &[StatId; TYPES.len()], kind: &str| TYPES.iter().position(|own| *own == kind).map(|at| list[at]);
        let (before, after) = name.split_once(resource)?;
        match (before, after) {
            ("", "OnHit") => Some(self.on_hit),
            ("Enemy:Self", "OnHit") => Some(self.on_hit_of_enemy),
            ("", "OnKill") => Some(self.on_kill),
            ("Damage", "Leech") => Some(self.of_damage),
            ("ElementalDamage", "Leech") => Some(self.of_elements),
            ("Damage", "LeechToPlayer") => Some(self.to_player),
            ("Enemy:SelfDamage", "Leech") => Some(self.of_enemy),
            ("CannotLeech", "") => Some(self.cannot),
            ("Enemy:CannotLeech", "FromSelf") => Some(self.cannot_from_enemy),
            ("Instant", "Leech") => Some(self.instant),
            ("", "LeechRate") => Some(self.rate),
            ("", "LeechAmount") => Some(self.amount),
            ("Max", "LeechInstance") => Some(self.max_instance),
            ("Max", "LeechRate") => Some(self.max_rate),
            ("Condition:No", "LeechFromPhysicalDamage") => Some(self.none_from_physical),
            ("", "LeechBasedOnElementalDamage") => Some(self.based_on_elements),
            ("", basis) => at(&self.based_on, basis.strip_prefix("LeechBasedOn")?.strip_suffix("Damage")?),
            (kind, "Leech") => at(&self.of_type, kind.strip_suffix("Damage")?),
            _ => None,
        }
    }
}

/// What one weapon, or a skill without one, leeches from an enemy.
/// Resources go in the order of `LEECHED`; pairs of hits hold the normal one, then the critical one.
#[derive(Clone, Debug, Default)]
pub struct LeechSteps {
    pub least: [[f64; 5]; 2],
    pub most: [[f64; 5]; 2],
    pub average: [[f64; 5]; 2],
    /// Between 0 and 1.
    pub crit_chance: f64,
    pub hits_per_second: f64,
    pub shows_average: bool,
    pub ghost_reaver: bool,
    pub immortal_ambition: bool,
    pub only_instant_life: bool,
    pub mana_recovers_shield: bool,
    pub resources: [ResourceLeech; 3],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ResourceLeech {
    /// `None` where the hit leeches nothing of this resource.
    pub percent: [Option<[f64; 5]>; 2],
    pub instant: f64,
    pub rate: f64,
    pub amount: f64,
    /// Percentages of the pool.
    pub max_instance: f64,
    pub max_rate: f64,
    pub on_hit: f64,
    pub on_kill: f64,
}
