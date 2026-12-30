use redux_core::Game;
use redux_mods::ModType;
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::steps::times;
use crate::derived::Status;

/// The effect of each ailment, before modifiers, on an enemy whose threshold equals the damage, and how fast it falls.
fn curve(game: Game, name: &str) -> (f64, f64) {
    match name {
        "Chill" if game == Game::Poe2 => (100.0, 1.0),
        "Brittle" => (10.0, 0.4),
        "Sap" => (100.0 / 3.0, 0.4),
        _ => (50.0, 0.4),
    }
}

fn split<'a>(lists: &Lists<'a>, hand: Option<&str>, key: &str) -> Option<(&'a Status, usize)> {
    let at = ["Chance", "DPS", "Duration"].iter().find_map(|part| key.strip_suffix(part))?.len();
    let found = lists.actor.status(hand, &key[..at])?;
    (found.chance != [0.0; 2]).then_some((found, at))
}

pub(super) fn status_steps(lists: &Lists, hand: Option<&str>, key: &str) -> Option<Vec<String>> {
    let (status, at) = split(lists, hand, key)?;
    let mut lines: Vec<String> = hand.map(|hand| format!("{}:", if hand == "MainHand" { "Main Hand" } else { "Off Hand" })).into_iter().collect();
    match &key[at..] {
        "Chance" => lines.extend(chance(status)?),
        "DPS" => lines.extend(damage(lists.base.game, status)?),
        _ => lines.extend(duration(status)?),
    }
    Some(lines)
}

fn chance(status: &Status) -> Option<Vec<String>> {
    if status.total_chance() == 0.0 {
        return None;
    }
    let [on_hit, on_crit] = status.chance;
    let [hit, crit] = status.chance.map(|chance| (chance + 1e-9).trunc());
    let mut lines = vec![format!("Chance on Non-crit: {hit}%"), format!("Chance on Crit: {crit}%")];
    if on_hit != on_crit {
        lines.extend([
            "Combined chance:".into(),
            format!("{hit} x (1 - {:.4}) ^8(chance from non-crits)", status.crit_chance),
            format!("+ {crit} x {:.4} ^8(chance from crits)", status.crit_chance),
            format!("= {:.2}", status.total_chance()),
        ]);
    }
    Some(lines)
}

fn damage(game: Game, status: &Status) -> Option<Vec<String>> {
    let [from_hit, from_crit] = status.parts();
    let total = from_hit + from_crit;
    if total <= 0.0 {
        return None;
    }
    let name = status.kind.name;
    let heading = if game == Game::Poe1 { "Total damage:".into() } else { format!("Total base DPS per {name}:") };
    let raised = status.as_though > 1.0;
    let mut lines = Vec::new();
    if status.source[0] == status.source[1] || status.crit_chance == 0.0 {
        lines.extend([heading, format!("{:.1} ^8(source damage)", status.source[0])]);
    } else {
        let portions = status.per_source().map(|chance| chance / status.total_chance());
        let sides = [("Non-crits", "non-crits", from_hit, from_crit), ("Crits", "crits", from_crit, from_hit)];
        for (at, (title, text, own, other)) in sides.into_iter().enumerate() {
            if own <= 0.0 {
                continue;
            }
            lines.extend([
                format!("Damage from {title}:"),
                format!("{:.1} ^8(source damage from {text})", status.source[at]),
                format!("x {:.3} ^8(portion of instances created by {text})", portions[at]),
            ]);
            if status.as_though == 1.0 || other != 0.0 {
                lines.push(format!("= {own:.1}"));
            }
        }
        if from_hit > 0.0 && from_crit > 0.0 {
            lines.extend([heading, format!("{from_hit:.1} + {from_crit:.1}")]);
            if status.as_though == 1.0 {
                lines.push(format!("= {total:.1}"));
            }
        }
    }
    if raised {
        lines.push(format!("x {:.2} ^8(inflicting as though dealing more damage)", status.as_though));
        lines.push(format!("= {:.1}", total * status.as_though));
    }
    if name == "Freeze" {
        let highest = total * status.as_though * 20.0 * status.effect;
        lines.push(format!("For freeze to apply for the minimum of 0.3 seconds, target must have no more than {highest:.0} Ailment Threshold."));
        lines.push("^8(Ailment Threshold is about equal to Life except on bosses where it is about half of their life)".into());
    }
    Some(lines)
}

fn duration(status: &Status) -> Option<Vec<String>> {
    let (base, total) = (status.own_seconds(), status.seconds());
    if base <= 0.0 || total == base || status.damage() <= 0.0 {
        return None;
    }
    let mut lines = vec![format!("{base:.2}s ^8(base duration)")];
    times(&mut lines, status.increased, "increased/reduced duration");
    times(&mut lines, status.more, "more/less duration");
    if status.expiry != 1.0 {
        lines.push(format!("/ {:.2} ^8(debuff expires slower/faster)", status.expiry));
    }
    lines.push(format!("= {total:.2}s"));
    Some(lines)
}

pub(super) fn status_rows(lists: &Lists, hand: Option<&str>, key: &str) -> Option<Vec<Value>> {
    let game = lists.base.game;
    let (status, _) = split(lists, hand, key).filter(|(_, at)| &key[*at..] == "DPS")?;
    let name = status.kind.name;
    let damage = status.damage();
    if damage <= 0.0 || name == "Freeze" {
        return None;
    }
    let most = status.most;
    let (strength, power) = curve(game, name);
    let [is_on, effect] = chosen(name);
    let current = if matches!(name, "Chill" | "Shock") {
        lists.actor.get(&format!("Current{name}"))?.min(most).max(0.0)
    } else if lists.is_configured(is_on) || lists.sum(&format!("{name}Override"), ModType::Base)? != 0.0 {
        return None;
    } else {
        0.0
    };
    let desired = if game == Game::Poe1 && !lists.is_checked(is_on) { lists.configured_number(effect).min(most).max(0.0) } else { 0.0 };
    let mut effects: Vec<f64> = match name {
        "Sap" => vec![5.0, 10.0],
        "Chill" => vec![10.0, 20.0],
        "Brittle" => vec![2.0, 4.0],
        "Scorch" => vec![5.0, 10.0, 20.0],
        _ => vec![10.0, 20.0, 40.0],
    };
    if status.kind.least != 0.0 {
        effects.push(status.kind.least);
    }
    if status.threshold > 0.0 {
        effects.push(strength * (damage / status.threshold).powf(power) * status.effect);
    }
    let mut add = |value: f64| {
        if !effects.contains(&value) {
            effects.push(value);
        }
    };
    add(most);
    if current > 0.0 {
        add(current);
    } else if desired > 0.0 {
        add(desired);
    }
    effects.sort_by(f64::total_cmp);
    let digits: usize = if name == "Brittle" { 2 } else { 0 };
    let chosen = lists.configured_choice("enemyIsBoss").unwrap_or_else(|| "Pinnacle".into());
    Some(
        effects
            .into_iter()
            .map(|value| {
                let threshold = damage * (strength * status.effect / value).powf(1.0 / power);
                let is_whole = value.fract() == 0.0 && value != 0.0;
                let power_of_ten = 10f64.powi(digits as i32);
                let shown = (value * power_of_ten).floor() / power_of_ten;
                let labels: Vec<&str> = [(current, "current"), (desired, "desired"), (most, "maximum"), (status.kind.least, "minimum")]
                    .into_iter()
                    .filter(|(own, _)| is_whole && *own == shown)
                    .map(|(_, label)| label)
                    .collect();
                let labels = if labels.is_empty() { String::new() } else { format!(" ^8({})", labels.join(", ")) };
                let is_own = (threshold + 0.5).floor() == (status.threshold + 0.5).floor();
                let boss = if is_own { format!(" ^8({chosen})") } else { String::new() };
                json!({ "effect": format!("{shown:.digits$}%{labels}"), "thresh": format!("{}{boss}", threshold.trunc()) })
            })
            .collect(),
    )
}

/// The options that put the ailment on the enemy and say how strong it is.
fn chosen(name: &str) -> [&'static str; 2] {
    match name {
        "Chill" => ["conditionEnemyChilled", "conditionEnemyChilledEffect"],
        "Shock" => ["conditionEnemyShocked", "conditionShockEffect"],
        "Scorch" => ["conditionEnemyScorched", "conditionScorchedEffect"],
        "Brittle" => ["conditionEnemyBrittle", "conditionBrittleEffect"],
        _ => ["conditionEnemySapped", "conditionSapEffect"],
    }
}
