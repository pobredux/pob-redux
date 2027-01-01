use redux_calc::{CalcOutput, CalcedBase};
use redux_core::Game;
use redux_data::skills::COSTS;

use super::Character;

pub(super) const SHOWN: &[&str] = &[
    "BaseESCostOverride",
    "BaseESPerMinuteCostOverride",
    "BaseLifeCostOverride",
    "BaseLifePerMinuteCostOverride",
    "BaseManaCostOverride",
    "BaseManaPerMinuteCostOverride",
    "BaseSoulCostOverride",
    "CostRageInsteadOfSouls",
    "ESCost",
    "ESCostBase",
    "ESCostEfficiency",
    "ESCostNoMult",
    "ESPercentCost",
    "ESPercentCostBase",
    "LifeCostNoMult",
    "LifePercentCost",
    "LifePercentCostBase",
    "ManaCostAsEnergyShieldCost",
    "ManaPercentCost",
    "ManaPercentCostBase",
    "RageCost",
    "RageCostBase",
    "RageCostEfficiency",
    "SoulCost",
    "SoulCostEfficiency",
    "WardCost",
    "WardCostAsPercentOfLifeCost",
    "WardCostAsPercentOfManaCost",
    "WardCostBase",
    "WardCostEfficiency",
    "WardPercentCost",
    "WardPercentCostBase",
];

struct Resource {
    kind: &'static str,
    /// The key of the skill's own cost, and what PoB's names for it start with.
    name: &'static str,
    cost: &'static str,
    per_second: Option<&'static str>,
    percent: bool,
    upfront: bool,
}

const fn upfront(kind: &'static str, name: &'static str, cost: &'static str, per_second: &'static str) -> Resource {
    Resource { kind, name, cost, per_second: Some(per_second), percent: false, upfront: true }
}

const fn percent(kind: &'static str, name: &'static str, cost: &'static str, per_second: &'static str) -> Resource {
    Resource { kind, name, cost, per_second: Some(per_second), percent: true, upfront: true }
}

const fn drained(kind: &'static str, name: &'static str, cost: &'static str) -> Resource {
    Resource { kind, name, cost, per_second: None, percent: false, upfront: false }
}

const MANA: usize = 0;
const LIFE: usize = 1;
const WARD: usize = 3;
const SOUL: usize = 4;
const RAGE: usize = 5;
/// Mana comes before life and life before energy shield, because each can take over the cost of the one before.
const RESOURCES: [Resource; 17] = [
    upfront("Mana", "Mana", "ManaCost", "ManaPerSecondCost"),
    upfront("Life", "Life", "LifeCost", "LifePerSecondCost"),
    upfront("ES", "ES", "ESCost", "ESPerSecondCost"),
    upfront("Ward", "Ward", "WardCost", "WardPerSecondCost"),
    upfront("Soul", "Soul", "SoulCost", "SoulPerSecondCost"),
    upfront("Rage", "Rage", "RageCost", "RagePerSecondCost"),
    percent("Mana", "ManaPercent", "ManaPercentCost", "ManaPercentPerSecondCost"),
    percent("Life", "LifePercent", "LifePercentCost", "LifePercentPerSecondCost"),
    percent("ES", "ESPercent", "ESPercentCost", "ESPercentPerSecondCost"),
    percent("Ward", "WardPercent", "WardPercentCost", "WardPercentPerSecondCost"),
    drained("Mana", "ManaPerMinute", "ManaPerSecondCost"),
    drained("Life", "LifePerMinute", "LifePerSecondCost"),
    drained("ES", "ESPerMinute", "ESPerSecondCost"),
    drained("Ward", "WardPerMinute", "WardPerSecondCost"),
    drained("Mana", "ManaPercentPerMinute", "ManaPercentPerSecondCost"),
    drained("Life", "LifePercentPerMinute", "LifePercentPerSecondCost"),
    drained("ES", "ESPercentPerMinute", "ESPercentPerSecondCost"),
];

#[derive(Clone, Copy, Default)]
struct Line {
    base: f64,
    unmultiplied: f64,
    settled: f64,
    flat: f64,
}

impl Line {
    fn take(&mut self, from: &mut Line, flat: f64) {
        self.base += from.base;
        self.unmultiplied += from.unmultiplied;
        self.settled += from.settled;
        self.flat += flat.max(0.0);
        *from = Line { flat: from.flat - flat, ..Line::default() };
    }

    fn is_cost(&self) -> bool {
        self.base > 0.0 || self.flat > 0.0 || self.unmultiplied > 0.0 || self.settled > 0.0
    }
}

/// The costs the main skill has by its data, also where nothing of them is left.
pub(super) fn with_a_cost(read: &Character, base: &CalcedBase, found: &[(&'static str, f64)]) -> Vec<&'static str> {
    if read.flag("HasNoCost") || base.game == Game::Poe2 && !base.skill.has_cost {
        return Vec::new();
    }
    let lines = lines(read, base);
    let own = RESOURCES.iter().zip(&lines).filter(|(_, line)| line.is_cost()).map(|(resource, _)| resource.cost);
    own.chain(found.iter().map(|(name, _)| *name)).collect()
}

/// Every cost of the main skill, for one use and for each second, that is not zero.
pub(super) fn costs(read: &Character, base: &CalcedBase, out: &CalcOutput, uses: Option<f64>) -> Vec<(&'static str, f64)> {
    let skill = &base.skill;
    let poe1 = base.game == Game::Poe1;
    if read.flag("HasNoCost") || !poe1 && !skill.has_cost {
        return Vec::new();
    }
    let lines = lines(read, base);
    let mut found: Vec<(&'static str, f64)> = Vec::new();
    for (resource, line) in RESOURCES.iter().zip(&lines) {
        let cost = match resource.name {
            "Mana" => out.mana_cost,
            "Life" => out.life_cost,
            _ if line.is_cost() => settled(read, resource, line),
            _ => 0.0,
        };
        if cost > 0.0 {
            found.push((resource.cost, cost));
        }
    }
    let Some(uses) = uses else {
        found.retain(|(name, _)| !name.ends_with("PerSecondCost"));
        return found;
    };
    if uses <= 0.0 {
        return found;
    }
    let shield_pays = poe1 && read.flag("EnergyShieldProtectsMana");
    let get = |found: &[(&'static str, f64)], name: &str| found.iter().find(|(known, _)| *known == name).map(|(_, cost)| *cost);
    for resource in RESOURCES.iter().filter(|resource| resource.upfront) {
        let (Some(cost), Some(own)) = (get(&found, resource.cost), resource.per_second) else { continue };
        if get(&found, own).is_some() && !shield_pays {
            continue;
        }
        let name = if shield_pays && resource.name == "Mana" { "ESPerSecondCost" } else { own };
        let refunded = if poe1 && name == "ManaPerSecondCost" && read.flag("Every2UseManaCostRefund") { 0.5 } else { 1.0 };
        let cost = cost * uses * refunded;
        match found.iter_mut().find(|(known, _)| *known == name) {
            Some((_, total)) => *total += cost,
            None => found.push((name, cost)),
        }
    }
    found
}

fn lines(read: &Character, base: &CalcedBase) -> [Line; RESOURCES.len()] {
    let skill = &base.skill;
    let poe1 = base.game == Game::Poe1;
    let multiplier = (skill.cost_multiplier * 10_000.0).floor() / 10_000.0;
    let share = |name: &str| read.base(name) / 100.0;
    let extra_life = share("BaseManaCostAsLifeCost");
    let extra_shield = share("ManaCostAsEnergyShieldCost");
    let life_share = share("HybridManaAndLifeCost_Life").min(1.0);
    let life_pays = read.flag("CostLifeInsteadOfMana");
    let shield_pays = if poe1 { read.flag("CostESInsteadOfManaOrLife") } else { read.flag("SpellCostESInsteadOfMana") && skill.is_spell };
    let mut lines = [Line::default(); RESOURCES.len()];
    for (at, resource) in RESOURCES.iter().enumerate() {
        let name = resource.name;
        let own = COSTS.iter().position(|cost| *cost == name).map_or(0.0, |cost| skill.costs[cost]);
        let own = read.fixed(&format!("Base{name}CostOverride")).unwrap_or(own);
        let own = if resource.upfront { own } else { (own / 60.0 * 100.0).round() / 100.0 };
        let mut line = Line { base: own, unmultiplied: read.base(&format!("{name}CostNoMult")), ..Line::default() };
        if resource.upfront {
            line.base += read.base(&format!("{name}CostBase"));
            line.flat = read.base(&format!("{name}Cost")) + read.base("Cost");
        }
        let exact = line.base * multiplier + line.unmultiplied;
        line.settled = if poe1 { (line.base * multiplier).floor() + line.unmultiplied } else { exact.floor() };
        let mana = RESOURCES.iter().position(|from| from.name == name.replace(resource.kind, "Mana"));
        match (resource.kind, mana) {
            ("Life", Some(from)) if life_pays => {
                let flat = if resource.upfront { read.base(&format!("{}Cost", RESOURCES[from].name)) } else { 0.0 };
                line.take(&mut lines[from], flat);
            }
            ("Life", Some(from)) if extra_life > 0.0 || life_share > 0.0 => {
                if poe1 && shield_pays {
                    lines[at] = line;
                    continue;
                }
                line.base = lines[from].base;
                line.settled = if poe1 {
                    line.settled + (lines[from].settled * (life_share + extra_life)).round()
                } else {
                    (exact + (lines[from].settled * life_share).round() + (line.base * multiplier).floor() * extra_life).round()
                };
                if resource.upfront && life_share > 0.0 {
                    line.flat += (read.base(&format!("{}Cost", RESOURCES[from].name)).max(0.0) * life_share).round();
                }
            }
            ("ES", Some(from)) if shield_pays => {
                let mut payers = vec![from];
                if poe1 {
                    payers.extend(RESOURCES.iter().position(|other| other.name == name.replace("ES", "Life")));
                }
                for from in payers {
                    let flat = if resource.upfront { read.base(&format!("{}Cost", RESOURCES[from].name)) } else { 0.0 };
                    line.take(&mut lines[from], flat);
                }
            }
            ("ES", Some(from)) if extra_shield > 0.0 => {
                line.base = lines[from].base;
                let added = (lines[from].settled * extra_shield).round();
                line.settled = if poe1 { line.settled + added } else { (exact + added).round() };
            }
            _ => {}
        }
        if at == WARD {
            let added = (lines[MANA].settled * share("WardCostAsPercentOfManaCost")).round()
                + (lines[LIFE].settled * share("WardCostAsPercentOfLifeCost")).round();
            if added > 0.0 {
                line.base += added;
                line.settled += added;
            }
        }
        if at == RAGE && read.flag("CostRageInsteadOfSouls") {
            line.base = lines[SOUL].base;
            line.unmultiplied += lines[SOUL].unmultiplied;
            line.settled = lines[SOUL].base;
            lines[SOUL] = Line { flat: lines[SOUL].flat, ..Line::default() };
        }
        lines[at] = line;
    }
    lines
}

fn settled(read: &Character, resource: &Resource, line: &Line) -> f64 {
    let own = format!("{}Cost", resource.kind);
    let efficiency = read.scale(&[&format!("{}CostEfficiency", resource.kind), "CostEfficiency"]);
    let whole = resource.upfront && !resource.percent;
    let finish = |cost: f64| {
        let cost = (cost / efficiency).max(0.0);
        ((if whole { cost.round() } else { cost }) + line.flat).max(0.0)
    };
    if resource.kind == "Soul" {
        let cost = (line.base + line.unmultiplied).floor() * (1.0 + read.inc(&[&own]) / 100.0) * read.more(&[&own]);
        return finish(cost.max(0.0));
    }
    let cost = [1.0 + read.inc(&[&own, "Cost"]) / 100.0, read.more(&[&own]), read.more(&["Cost"])].into_iter().fold(line.settled, |cost, factor| {
        let scaled = cost * factor;
        (if factor < 1.0 { scaled.ceil() } else { scaled.floor() }).max(0.0)
    });
    let cost = finish(cost);
    let life_share = read.base("HybridManaAndLifeCost_Life") / 100.0;
    if resource.kind == "Mana" && life_share > 0.0 { ((1.0 - life_share) * cost).floor().max(0.0) } else { cost }
}
