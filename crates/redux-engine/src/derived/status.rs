use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::{LeechSteps, ModParser};

use super::{Character, Found};
use crate::outputs::ActorOutputs;

pub(super) const SHOWN: &[&str] = &[
    "BrittleAsThoughDealing",
    "BrittleMax",
    "CanChill",
    "CanShock",
    "CannotBrittle",
    "CannotChill",
    "CannotSap",
    "CannotScorch",
    "ChaosCanBrittle",
    "ChaosCanChill",
    "ChaosCanSap",
    "ChaosCanScorch",
    "ChecksHighestDamage",
    "ChillAsThoughDealing",
    "ColdCanSap",
    "ColdCanScorch",
    "ColdCannotBrittle",
    "ColdCannotChill",
    "CritAlwaysAltAilments",
    "CritsDontAlwaysBrittle",
    "CritsDontAlwaysChill",
    "CritsDontAlwaysFreeze",
    "CritsDontAlwaysSap",
    "CritsDontAlwaysScorch",
    "CritsDontAlwaysShock",
    "Enemy:AilmentMagnitude",
    "Enemy:AilmentThreshold",
    "Enemy:AvoidAilments",
    "Enemy:AvoidBrittle",
    "Enemy:AvoidChill",
    "Enemy:AvoidElementalAilments",
    "Enemy:AvoidFreeze",
    "Enemy:AvoidSap",
    "Enemy:AvoidScorch",
    "Enemy:AvoidShock",
    "Enemy:BrittleImmune",
    "Enemy:ChillImmune",
    "Enemy:FreezeImmune",
    "Enemy:HoarfrostFreezeDuration",
    "Enemy:Life",
    "Enemy:SapImmune",
    "Enemy:ScorchImmune",
    "Enemy:SelfAilmentDuration",
    "Enemy:SelfBrittleChance",
    "Enemy:SelfBrittleDuration",
    "Enemy:SelfBrittleEffect",
    "Enemy:SelfChillDuration",
    "Enemy:SelfChillEffect",
    "Enemy:SelfChillMagnitude",
    "Enemy:SelfFreezeChance",
    "Enemy:SelfFreezeDuration",
    "Enemy:SelfSapChance",
    "Enemy:SelfSapDuration",
    "Enemy:SelfSapEffect",
    "Enemy:SelfScorchChance",
    "Enemy:SelfScorchDuration",
    "Enemy:SelfScorchEffect",
    "Enemy:SelfShockChance",
    "Enemy:SelfShockDuration",
    "Enemy:SelfShockEffect",
    "Enemy:SelfShockMagnitude",
    "Enemy:ShockImmune",
    "EnemyBrittleChance",
    "EnemyBrittleDuration",
    "EnemyBrittleEffect",
    "EnemyChillDuration",
    "EnemyFreezeChance",
    "EnemySapChance",
    "EnemySapDuration",
    "EnemyScorchChance",
    "EnemyScorchDuration",
    "EnemyShockDuration",
    "FireCanBrittle",
    "FireCanChill",
    "FireCanSap",
    "FireCannotScorch",
    "FreezeAsThoughDealing",
    "IgniteCanScorch",
    "LightningCanBrittle",
    "LightningCanChill",
    "LightningCanScorch",
    "LightningCannotSap",
    "PhysicalCanBrittle",
    "PhysicalCanChill",
    "PhysicalCanSap",
    "PhysicalCanScorch",
    "SapAsThoughDealing",
    "SapMax",
    "ScorchAsThoughDealing",
    "ScorchMax",
    "ShockAsThoughDealing",
    "ShockCanStack",
];

const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
const LIGHTNING: usize = 1;
const COLD: usize = 2;
const FIRE: usize = 3;

/// An ailment that deals no damage, as the game treats it before any modifier.
pub(crate) struct Kind {
    pub name: &'static str,
    of_type: usize,
    is_alternate: bool,
    seconds: f64,
    pub least: f64,
    most: f64,
    outputs: [&'static str; 5],
}

macro_rules! kind {
    ($name:literal, $of_type:expr, $alternate:expr, $seconds:expr, $least:expr, $most:expr, $effect:literal) => {
        Kind {
            name: $name,
            of_type: $of_type,
            is_alternate: $alternate,
            seconds: $seconds,
            least: $least,
            most: $most,
            outputs: [concat!($name, "Chance"), concat!($name, $effect), concat!($name, "Duration"), concat!("Maximum", $name), concat!("Current", $name)],
        }
    };
}

const POE1: [Kind; 6] = [
    kind!("Chill", COLD, false, 2.0, 5.0, 30.0, "EffectMod"),
    kind!("Freeze", COLD, false, 0.0, 0.3, 3.0, "DurationMod"),
    kind!("Shock", LIGHTNING, false, 2.0, 5.0, 50.0, "EffectMod"),
    kind!("Scorch", FIRE, true, 4.0, 0.0, 30.0, "EffectMod"),
    kind!("Brittle", COLD, true, 4.0, 0.0, 6.0, "EffectMod"),
    kind!("Sap", LIGHTNING, true, 4.0, 0.0, 20.0, "EffectMod"),
];
const POE2: [Kind; 2] = [
    kind!("Chill", COLD, false, 8.0, 30.0, 50.0, "EffectMod"),
    kind!("Shock", LIGHTNING, false, 8.0, 20.0, 100.0, "EffectMod"),
];

/// How one weapon, or a skill without one, inflicts an ailment that deals no damage.
/// Pairs hold what a normal hit does, then what a critical one does.
#[derive(Clone, Copy)]
pub(crate) struct Status {
    pub kind: &'static Kind,
    /// Percentages.
    pub chance: [f64; 2],
    pub source: [f64; 2],
    pub crit_chance: f64,
    pub as_though: f64,
    /// For Freeze this is what its duration is multiplied by.
    pub effect: f64,
    pub increased: f64,
    pub more: f64,
    pub expiry: f64,
    pub threshold: f64,
    pub most: f64,
}

impl std::fmt::Debug for Status {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Status").field("name", &self.kind.name).field("chance", &self.chance).field("source", &self.source).finish()
    }
}

impl Status {
    pub fn per_source(&self) -> [f64; 2] {
        [self.chance[0] * (1.0 - self.crit_chance), self.chance[1] * self.crit_chance]
    }

    pub fn total_chance(&self) -> f64 {
        self.per_source().iter().sum()
    }

    /// What the damage of either hit adds to the average.
    pub fn parts(&self) -> [f64; 2] {
        let total = self.total_chance();
        let from = self.per_source();
        if total > 0.0 {
            [self.source[0] * from[0] / total, self.source[1] * from[1] / total]
        } else {
            [0.0; 2]
        }
    }

    pub fn damage(&self) -> f64 {
        self.parts().iter().sum::<f64>() * self.as_though
    }

    pub fn own_seconds(&self) -> f64 {
        self.kind.seconds
    }

    pub fn seconds(&self) -> f64 {
        self.kind.seconds * self.increased * self.more / self.expiry
    }

    /// PoB's names with the numbers this hand gives.
    fn numbers(&self) -> Vec<(&'static str, f64)> {
        let [chance, effect, duration, ..] = self.kind.outputs;
        let mut out = vec![(chance, self.total_chance())];
        if self.damage() > 0.0 {
            out.push((effect, self.effect));
            if self.kind.seconds > 0.0 {
                out.push((duration, self.seconds()));
            }
        }
        out
    }
}

struct Reader<'a> {
    c: &'a Character<'a>,
    on_crit: &'a Character<'a>,
    known: &'a ActorOutputs,
    game: Game,
    hits: &'a LeechSteps,
    threshold: f64,
    expiry: f64,
}

impl Reader<'_> {
    fn source(&self, kind: &Kind) -> [f64; 2] {
        let c = self.c;
        let every = self.game == Game::Poe2 && c.flag("AllDamageContributesToElementalAilments");
        let counts: [bool; 5] = std::array::from_fn(|i| {
            if i == kind.of_type || every {
                let cannot = c.flag(&format!("{}Cannot{}", TYPES[i], kind.name));
                !cannot && !(self.game == Game::Poe2 && c.flag(&format!("Cannot{}", kind.name)))
            } else {
                c.flag(&format!("{}Can{}", TYPES[i], kind.name)) || self.game == Game::Poe2 && c.flag(&format!("Can{}", kind.name))
            }
        });
        let sum = |hit: [f64; 5]| hit.into_iter().zip(counts).filter(|(_, counts)| *counts).map(|(damage, _)| damage).sum::<f64>();
        let [normal, crit] = self.hits.average.map(sum);
        [normal, if self.game == Game::Poe2 && c.flag("AilmentsAreNeverFromCrit") { 0.0 } else { crit }]
    }

    fn chance_poe1(&self, kind: &Kind, crits_only: bool) -> Option<[f64; 2]> {
        let c = self.c;
        let name = kind.name;
        if c.flag("IgniteCanScorch") && kind.name == "Scorch" {
            return None;
        }
        let avoided = |names: &[&str]| names.iter().map(|name| c.base(name)).sum::<f64>().min(100.0) / 100.0;
        let own_avoid = format!("Enemy:Avoid{name}");
        let is_immune = c.flag(&format!("Enemy:{name}Immune"));
        let lands = if is_immune || c.flag("Enemy:ElementalAilmentImmune") {
            0.0
        } else {
            1.0 - avoided(&[&own_avoid, "Enemy:AvoidAilments", "Enemy:AvoidElementalAilments"])
        };
        if lands == 0.0 || c.flag(&format!("Cannot{name}")) {
            return Some([0.0; 2]);
        }
        let own = c.base(&format!("Enemy{name}Chance")) + c.base(&format!("Enemy:Self{name}Chance"));
        let on_hit = if name == "Chill" { 100.0 } else { own } * lands;
        let on_hit = on_hit.min(100.0);
        let as_hits = c.flag(&format!("CritsDontAlways{name}")) || (kind.is_alternate && !c.flag("CritAlwaysAltAilments"));
        let twice = if is_immune { 0.0 } else { 1.0 - c.base(&own_avoid) / 100.0 };
        let [mut on_hit, mut on_crit] = [on_hit, if as_hits { on_hit } else { 100.0 }].map(|chance| chance * twice);
        let only_crits = c.flag("AilmentsOnlyFromCrit");
        if crits_only || only_crits {
            on_hit = 0.0;
        }
        if c.flag("AilmentsAreNeverFromCrit") {
            on_crit = if only_crits { 0.0 } else { on_hit };
        }
        Some([on_hit, on_crit])
    }

    fn chance_poe2(&self, kind: &Kind, source: [f64; 2], hand: Option<&str>, crits_only: bool) -> Option<[f64; 2]> {
        let [on_hit, on_crit] = if kind.name == "Chill" {
            [if source[0] > self.threshold / 100.0 { 100.0 } else { 0.0 }; 2]
        } else {
            let of_hand = |name: &str| self.known.get(&hand.map_or_else(|| name.into(), |hand| format!("{hand}.{name}")));
            [of_hand("StepShockOnHit")?, of_hand("StepShockOnCrit")?]
        };
        Some([if crits_only { 0.0 } else { on_hit }, on_crit])
    }

    fn effect(&self, c: &Character, kind: &Kind) -> f64 {
        let name = kind.name;
        match self.game {
            Game::Poe1 => {
                let charged = 1.0 + 8.0 * self.known.get("AfflictionCharges").unwrap_or(0.0) / 100.0;
                c.scale(&[&format!("Enemy{name}Effect")]) * charged * c.scale(&[&format!("Enemy:Self{name}Effect")])
            }
            Game::Poe2 => {
                let own = c.scale(&[&format!("Enemy{name}Magnitude"), "AilmentMagnitude"]);
                own * c.scale(&[&format!("Enemy:Self{name}Magnitude"), "Enemy:AilmentMagnitude"])
            }
        }
    }

    fn read(&self, kind: &'static Kind, hand: Option<&str>, crits_only: bool) -> Option<Status> {
        let (c, name) = (self.c, kind.name);
        let source = self.source(kind);
        let chance = match self.game {
            Game::Poe1 => self.chance_poe1(kind, crits_only)?,
            Game::Poe2 => self.chance_poe2(kind, source, hand, crits_only)?,
        };
        if name == "Shock" && ["ManaAppliesToShockEffect", "ImprovedManaAppliesToShockEffect"].iter().any(|flag| c.flag(flag)) {
            return None;
        }
        // Its name also finds what only the duration of Ignite has.
        if c.inc(&["Enemy:SelfElementalAilmentDuration"]) != 0.0 {
            return None;
        }
        let durations = [format!("Enemy{name}Duration"), "EnemyElementalAilmentDuration".into(), "EnemyAilmentDuration".into()];
        let on_enemy = [format!("Enemy:Self{name}Duration"), "Enemy:SelfAilmentDuration".into()];
        let [own, theirs] = [&durations[..], &on_enemy[..]].map(|names| names.iter().map(String::as_str).collect::<Vec<_>>());
        let increased = 1.0 + (c.inc(&own) + c.inc(&theirs)) / 100.0;
        let of_freeze = increased + c.inc(&["Enemy:HoarfrostFreezeDuration"]) / 100.0;
        let highest = format!("{name}Max");
        let effect = if name == "Freeze" { of_freeze } else { self.effect(c, kind) };
        if self.game == Game::Poe2 && self.effect(self.on_crit, kind) != effect {
            return None;
        }
        Some(Status {
            kind,
            chance,
            source,
            crit_chance: self.hits.crit_chance,
            as_though: c.more(&[&format!("{name}AsThoughDealing")]),
            effect,
            increased,
            more: c.more(&own) * c.more(&theirs),
            expiry: self.expiry,
            threshold: self.threshold,
            most: c.fixed(&highest).unwrap_or_else(|| kind.most + c.base(&highest)),
        })
    }
}

/// What the main hand inflicts, or a skill without weapons, then what the off hand does.
pub(crate) fn statuses(base: &CalcedBase, known: &ActorOutputs, names: &ModParser, hands: [Option<&LeechSteps>; 2], crits_only: bool) -> [Vec<Status>; 2] {
    if base.skill.no_hit_damage || base.skill.is_minion {
        return Default::default();
    }
    let kinds: &'static [Kind] = if base.game == Game::Poe1 { &POE1 } else { &POE2 };
    let contexts = [known.context.as_ref(), known.off_hand_context.as_ref()];
    let labels = [known.has_hands().then_some("MainHand"), Some("OffHand")];
    let never_from_crit = |c: &Character| c.flag("AilmentsAreNeverFromCrit");
    let mut of_off_hand = ActorOutputs::default();
    of_off_hand.inherent.clone_from(&known.off_hand_inherent);
    let on_crit = names.cond_id("CriticalStrike");
    std::array::from_fn(|at| {
        let (Some(hits), Some(context)) = (hands[at], contexts[at]) else { return Vec::new() };
        let mut c = Character { names, store: base.mod_db.overlay(&[]), context: context.clone(), known: [known, &of_off_hand][at], for_skill: true };
        if let Some(on_crit) = on_crit {
            let counts = base.game == Game::Poe1 && crits_only && !never_from_crit(&c);
            c.context.set_condition(on_crit, counts);
        }
        let mut with_crit = Character { store: base.mod_db.overlay(&[]), context: c.context.clone(), ..c };
        if let Some(on_crit) = on_crit {
            with_crit.context.set_condition(on_crit, true);
        }
        let enemy = c.more(&["Enemy:Life"]) * c.more(&["Enemy:AilmentThreshold"]);
        let own = base.rules.status_threshold(base.enemy.level, base.enemy.is_boss);
        let threshold = if base.game == Game::Poe1 { own * enemy * base.enemy.ailment_threshold_more } else { known.get("EnemyAilmentThreshold").unwrap_or(own) };
        let expiry = c.scale(&["Enemy:BuffExpireFaster"]).max(0.25);
        let reader = Reader { c: &c, on_crit: &with_crit, known, game: base.game, hits, threshold, expiry };
        kinds.iter().filter_map(|kind| reader.read(kind, labels[at], crits_only)).collect()
    })
}

/// Under PoB's names: for the main hand, for the off hand and for the character.
pub(crate) fn numbers(statuses: &[Vec<Status>; 2], both: bool) -> [Found; 3] {
    let [main, off] = statuses.each_ref().map(|hand| hand.iter().filter(|status| status.chance != [0.0; 2]).flat_map(Status::numbers).collect::<Found>());
    let mut total: Found = Vec::new();
    if both {
        for &(name, _) in main.iter().chain(&off) {
            if total.iter().any(|(seen, _)| *seen == name) {
                continue;
            }
            let of = |hand: &Found| hand.iter().find(|(own, _)| *own == name).map_or(0.0, |(_, value)| *value);
            total.push((name, (of(&main) + of(&off)) / 2.0));
        }
    } else {
        total.clone_from(&main);
    }
    total.extend(statuses.iter().flatten().filter(|status| status.kind.name != "Freeze").map(|status| (status.kind.outputs[3], status.most)));
    [main, off, total]
}
