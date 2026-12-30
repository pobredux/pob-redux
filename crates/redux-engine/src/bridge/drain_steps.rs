use redux_core::Game;
use redux_mods::{Ally, Drain, DrainSteps, Drained, MaxHitSteps, ALLIES};
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::defence_steps::{whole, DAMAGE_TYPES};
use super::steps::ends_at;

const GUARD: &str = "^xFF6E25";
const WARD: &str = "^xFFFF77";
const ENERGY_SHIELD: &str = "^x88FFFF";
const MANA: &str = "^x7070FF";
const LIFE: &str = "^xE05030";
const PREVENTED: &str = "^x33FF77";
const OVERKILL: &str = "^xDD0022";
const CHAOS: usize = 4;

pub(super) fn drain_steps(lists: &Lists, key: &str) -> Option<Vec<String>> {
    let steps = lists.actor.drain_steps()?;
    // The life of the nearest totem is not the one PoB finds.
    let hits = steps.max_hits.iter().flatten().map(|max| &max.drain).chain([&steps.enemy_hit]);
    if hits.flat_map(|drain| &drain.lost_allies).any(|lost| lost[Ally::Totems as usize] > 0.0) {
        return None;
    }
    let shown = Shown { game: lists.base.game, steps };
    if key == "totalTakenHit" {
        let mut lines = vec!["Such a hit would drain the following resources:".to_string()];
        lines.extend(shown.left(&steps.enemy_hit));
        return Some(lines);
    }
    if let Some(at) = damage_type(key, "TakenHit") {
        return shown.of_type(lists, at);
    }
    let at = damage_type(key, "MaximumHitTaken")?;
    let max = steps.max_hits[at].as_ref()?;
    ends_at(max.hit, lists.actor.get(key)?)?;
    let taken: f64 = max.drain.taken.iter().sum();
    let multiplier = taken / max.hit / max.enemy_multiplier;
    let mut lines = vec![
        "^8Maximum hit is calculated in reverse -".to_string(),
        "^8from health pools, via damage reductions, to the max hit:".into(),
        format!("{} ^8(used pool)", whole(taken)),
    ];
    if (multiplier * 100.0).round() != 100.0 {
        lines.push(format!("/ {multiplier:.2} ^8(modifiers to damage taken)"));
    }
    if max.enemy_multiplier != 1.0 {
        lines.push(format!("/ {:.2} ^8(modifiers to enemy damage)", max.enemy_multiplier));
    }
    let approximate = if max.approximate { " (approximate)" } else { "" };
    lines.push(format!("= {:.0} ^8maximum survivable enemy damage{approximate}", max.hit));
    lines.push("^8Such a hit would drain the following resources:".into());
    lines.extend(shown.left(&max.drain));
    Some(lines)
}

pub(super) fn max_hit_rows(lists: &Lists, key: &str) -> Option<Vec<Value>> {
    let source = damage_type(key, "MaximumHitTaken")?;
    let MaxHitSteps { hit, enemy_multiplier, taken_as, pools, drain, .. } = lists.actor.drain_steps()?.max_hits[source].as_ref()?;
    if hit <= &0.0 || (0..5).any(|at| taken_as[at] <= 0.0 && drain.taken[at] > 0.0) {
        return None;
    }
    let rows = (0..5).filter(|&at| taken_as[at] > 0.0).map(|at| {
        let incoming = hit * enemy_multiplier * taken_as[at];
        json!({
            "type": format!("{:.0}% as {}", taken_percent(taken_as, source, at).floor(), DAMAGE_TYPES[at]),
            "pool": whole(pools[at]).to_string(),
            "incoming": format!("{incoming:.0}"),
            "multi": format!("x{:.3}", drain.taken[at] / incoming),
            "taken": format!("{:.0}", drain.taken[at]),
        })
    });
    Some(rows.collect())
}

// PoB subtracts the converted shares one by one, so 95% can end just below 95 and print as 94.
fn taken_percent(taken_as: &[f64; 5], source: usize, at: usize) -> f64 {
    let percent = |at: usize| {
        let exact = taken_as[at] * 100.0;
        if (exact - exact.round()).abs() < 1e-9 { exact.round() } else { exact }
    };
    if at == source {
        100.0 - (0..5).filter(|&other| other != source).fold(0.0, |sum, other| sum + percent(other))
    } else {
        percent(at)
    }
}

fn damage_type(key: &str, number: &str) -> Option<usize> {
    let ty = key.strip_suffix(number)?;
    DAMAGE_TYPES.iter().position(|own| *own == ty)
}

struct Shown<'a> {
    game: Game,
    steps: &'a DrainSteps,
}

impl Shown<'_> {
    fn ally_colour(&self) -> &'static str {
        if self.game == Game::Poe1 { "^x1AA29B" } else { "^x74CABF" }
    }

    fn allies(&self) -> &'static [(Ally, &'static str)] {
        match self.game {
            Game::Poe1 => &[
                (Ally::Minion, "Minion Life"),
                (Ally::Mercenary, "Mercenary Life"),
                (Ally::RadianceSentinel, "Total Sentinel of Radiance Life"),
                (Ally::Spectres, "Total Spectre Life"),
                (Ally::Totems, "Nearest Totem Life"),
                (Ally::VaalRejuvenationTotem, "Total Vaal Rejuvenation Totem Life"),
                (Ally::VoidSpawn, "Total Void Spawn Life"),
                (Ally::StoneGolem, "Total Stone Golem Life"),
                (Ally::FrostShield, "Frost Shield Life"),
            ],
            Game::Poe2 => &[
                (Ally::FrostShield, "Navira's Embrace Life"),
                (Ally::Spectres, "Total Spectre Life"),
                (Ally::Totems, "Total Totem Life"),
                (Ally::VaalRejuvenationTotem, "Total Vaal Rejuvenation Totem Life"),
                (Ally::RadianceSentinel, "Total Sentinel of Radiance Life"),
                (Ally::Companion, "Total Companion Life"),
            ],
        }
    }

    fn left(&self, drain: &Drain) -> Vec<String> {
        let (full, left) = (&self.steps.full, &drain.left);
        let gem = self.ally_colour();
        let total = |from: Drained| drain.lost.iter().map(|lost| lost[from as usize]).sum::<f64>();
        let line = |lost: f64, colour: &str, text: &str, left: f64| format!("\t{} {colour}{text} ^7({} remaining)", whole(lost), whole(left));
        let mut lines = Vec::new();
        for (ally, text) in self.allies() {
            let at = ALLIES.iter().position(|own| own == ally).unwrap_or(0);
            if full.allies[at] > 0.0 {
                lines.push(line(full.allies[at] - left.allies[at], gem, text, left.allies[at]));
            }
        }
        for (at, ty) in DAMAGE_TYPES.iter().enumerate() {
            let lost = drain.lost[at][Drained::TypedAegis as usize];
            if lost > 0.0 {
                lines.push(line(lost, gem, &format!("{ty} Aegis charge"), left.typed_aegis[at]));
            }
        }
        if full.elemental_aegis != left.elemental_aegis {
            lines.push(line(full.elemental_aegis - left.elemental_aegis, gem, "Elemental Aegis charge", left.elemental_aegis));
        }
        if full.shared_aegis > 0.0 {
            lines.push(line(full.shared_aegis - left.shared_aegis, gem, "Shared Aegis charge", left.shared_aegis));
        }
        if full.guard > 0.0 {
            lines.push(line(full.guard - left.guard, GUARD, "Shared Guard charge", left.guard));
        }
        if self.game == Game::Poe1 && full.ward > 0.0 {
            lines.push(format!("\t{} {WARD}Ward", whole(full.ward)));
        }
        if full.energy_shield != left.energy_shield {
            lines.push(line(full.energy_shield - left.energy_shield, ENERGY_SHIELD, "Energy Shield", left.energy_shield));
        }
        if total(Drained::EternalLife) > 0.0 {
            lines.push(format!("\t{} {PREVENTED}Life change prevented by Eternal Life", whole(total(Drained::EternalLife))));
        }
        if full.mana != left.mana {
            lines.push(line(full.mana - left.mana, MANA, "Mana", left.mana));
        }
        let prevented = [total(Drained::LossPrevented), total(Drained::LossPreventedBelowHalf)];
        let prevented: f64 = if self.game == Game::Poe1 { prevented.iter().map(|part| part.ceil()).sum() } else { prevented.iter().sum() };
        if prevented > 0.0 {
            lines.push(format!("\t{} {LIFE}Life ^7Loss Prevented", whole(prevented)));
        }
        lines.push(line(full.life - left.life, LIFE, "Life", left.life));
        if self.game == Game::Poe2 && full.ward > 0.0 {
            lines.push(line(full.ward - left.ward, WARD, "Runic Ward", left.ward));
        }
        if drain.overkill >= 1.0 {
            lines.push(format!("\t{} {OVERKILL}Overkill damage", whole(drain.overkill)));
        }
        lines
    }

    fn of_type(&self, lists: &Lists, at: usize) -> Option<Vec<String>> {
        let ty = DAMAGE_TYPES[at];
        let number = |name: &str| lists.actor.get(&format!("{ty}{name}"));
        let hit = &self.steps.enemy_hit;
        let gem = self.ally_colour();
        let mut lines = vec![
            format!("Final {ty} Damage taken:"),
            format!("{:.1} incoming damage", number("TakenDamage")?),
            format!("x {:.3} damage mult", number("TakenHitMult")?),
            format!("= {:.1}", hit.taken[at]),
            "This part of the hit drains the following resources:".into(),
        ];
        let mut sum = 0.0;
        let mut add = |lost: f64, colour: &str, text: &str| {
            if lost > 0.0 {
                sum += lost;
                lines.push(format!("\t{} {colour}{text}", whole(lost)));
            }
        };
        for (ally, text) in self.allies().iter().filter(|(ally, _)| *ally != Ally::Companion) {
            let from = ALLIES.iter().position(|own| own == ally).unwrap_or(0);
            let text = if *ally == Ally::FrostShield { "Frost Shield Life" } else { text };
            add(hit.lost_allies[at][from], gem, text);
        }
        let lost = |from: Drained| hit.lost[at][from as usize];
        add(lost(Drained::TypedAegis), gem, &format!("{ty} Aegis charge"));
        add(lost(Drained::ElementalAegis), gem, "Elemental Aegis charge");
        add(lost(Drained::SharedAegis), gem, "Shared Aegis charge");
        add(lost(Drained::Guard), GUARD, "Shared Guard charge");
        let poe1 = self.game == Game::Poe1;
        if poe1 {
            add(lost(Drained::Ward), WARD, "Ward");
        }
        // PoB writes "true" in place of its note about doubled damage.
        if !poe1 && at == CHAOS && lost(Drained::EnergyShield) > 0.0 && !lists.flag("ChaosNotDoubleESDamage") {
            return None;
        }
        add(lost(Drained::EnergyShield), ENERGY_SHIELD, "Energy Shield");
        let unharmed = lost(Drained::EternalLife);
        add(unharmed, PREVENTED, "Life change prevented by Eternal Life");
        add(lost(Drained::Mana), MANA, "Mana");
        let prevented = lost(Drained::LossPrevented) + lost(Drained::LossPreventedBelowHalf);
        add(if prevented >= 1.0 { prevented } else { 0.0 }, LIFE, "Life ^7Loss Prevented");
        add(lost(Drained::Life), LIFE, "Life");
        if !poe1 {
            add(lost(Drained::Ward), WARD, "Runic Ward");
        }
        add(lost(Drained::Overkill), OVERKILL, "Overkill damage");
        lines.push(format!("\t^8({} total)", whole(sum - unharmed)));
        Some(lines)
    }
}
