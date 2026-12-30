use redux_core::Game;
use redux_mods::ModType;

use super::breakdown::Lists;
use super::defence_steps::{known, DAMAGE_TYPES};
use super::steps::ends_at;

type Lines = Option<Vec<String>>;

pub(super) fn recoup_steps(lists: &Lists, key: &str) -> Lines {
    match key {
        "preventedLifeLossTotal" => return prevented_loss(lists),
        "LifeLossLostMax" | "LifeLossLostAvg" => return life_loss(lists, key),
        "netLifeRecoupAndLossLostOverTimeMax" => return net(lists, "Max"),
        "netLifeRecoupAndLossLostOverTimeAvg" => return net(lists, "Avg"),
        _ => {}
    }
    if let Some((resource, end)) = key.split_once("RecoupRecovery") {
        return recovery(lists, resource, end);
    }
    if let Some(resource) = key.strip_prefix("PhysicalDamageMitigated").and_then(|key| key.strip_suffix("PseudoRecoup")) {
        return regenerated(lists, key, resource);
    }
    percentage(lists, key)
}

fn whole(value: f64) -> f64 {
    value.trunc() + 0.0
}

fn percentage(lists: &Lists, key: &str) -> Lines {
    let resource = ["EnergyShield", "Mana", "Life"].into_iter().find(|name| key.ends_with(&format!("{name}Recoup")))?;
    let total = lists.actor.get(key)?;
    let number = |name: String| lists.actor.get(&name);
    let [base, rate, time] = [format!("Step{key}Base"), format!("Step{resource}RecoveryRate"), format!("Step{resource}RecoupTime")].map(number);
    let (base, rate, time) = (base?, rate?, time?);
    let [increased, more] = known(lists, ["StepRecoupIncreased", "StepRecoupMore"])?;
    ends_at(base * rate * increased * more, total)?;
    if lists.base.game == Game::Poe2 {
        if rate == 1.0 {
            return Some(vec![format!("{}% over {time:.2} seconds", whole(total))]);
        }
        return Some(vec![
            format!("{}% ^8(base)", whole(base)),
            format!("* {rate:.2} ^8(recovery rate modifier)"),
            format!("= {total:.1}% over {time:.2} seconds"),
        ]);
    }
    let mut lines = vec![format!("{}% ^8(base)", whole(base))];
    if increased != 1.0 {
        lines.push(format!("x {increased:.2} (increased/reduced)"));
    }
    if more != 1.0 {
        lines.push(format!("x {more:.2} (more/less)"));
    }
    if rate != 1.0 {
        lines.push(format!("* {rate:.2} ^8(recovery rate modifier)"));
    }
    let typed = key != format!("{resource}Recoup");
    let equals = if typed || rate != 1.0 { "= " } else { "" };
    lines.push(format!("{equals}{total:.1}% over {} seconds", whole(time)));
    Some(lines)
}

fn regenerated(lists: &Lists, key: &str, resource: &str) -> Lines {
    let number = |name: String| lists.actor.get(&name);
    let [base, regen, rate] =
        [format!("Step{resource}PseudoRecoupBase"), format!("Step{resource}PseudoRecoupRegen"), format!("Step{resource}RecoveryRate")].map(number);
    let (base, regen, rate) = (base?, regen?, rate?);
    let mut lines = Vec::new();
    if regen != 1.0 || rate != 1.0 {
        lines.push(format!("{}% ^8(base)", whole(base)));
        if regen != 1.0 {
            lines.push(format!("* {regen:.2} ^8(regeneration rate modifier)"));
        }
        if rate != 1.0 {
            lines.push(format!("* {rate:.2} ^8(recovery rate modifier)"));
        }
    }
    lines.push(format!("= {:.1}% over {} seconds", lists.actor.get(key)?, whole(number(format!("{key}Duration"))?)));
    Some(lines)
}

fn recovery(lists: &Lists, resource: &str, end: &str) -> Lines {
    let number = |name: String| lists.actor.get(&name);
    let percent = |kind: &str| number(format!("{kind}{resource}Recoup")).filter(|percent| *percent > 0.0);
    let recouped = number(format!("Total{resource}RecoupRecovery"))?;
    let time = number(format!("Step{resource}RecoupTime"))?;
    let per_second = number(format!("{resource}RecoupRecovery{end}"))?;
    let [total, from_deflected] = known(lists, ["StepRecoupableDamage", "StepRecoupableDeflected"])?;
    let mut lines: Vec<String> = Vec::new();
    if let Some(percent) = percent("") {
        lines.push(format!("{} ^8(total damage taken during ehp calcs)", whole(total)));
        lines.push(format!("* {:.2} ^8(percent of damage recouped)", percent / 100.0));
    }
    let and = |lines: &[String]| if lines.is_empty() { "" } else { "+ " };
    if let Some(percent) = percent("Deflected").filter(|_| from_deflected > 0.0) {
        lines.push(format!("{}{from_deflected:.1} ^8(estimated damage taken from deflected hits)", and(&lines)));
        lines.push(format!("* {:.2} ^8(percent of deflected hit damage recouped)", percent / 100.0));
    }
    if let Some(redirected) = lists.actor.get("LoyaltyRedirectedDamage").filter(|_| resource == "Life") {
        lines.push(format!("{}{} ^8(damage taken from Companions' Life)", and(&lines), whole(redirected)));
        lines.push(format!("* {:.2} ^8(percent of redirected damage recouped)", lists.actor.get("LoyaltyLifeRecoup")? / 100.0));
    }
    for kind in DAMAGE_TYPES {
        let Some(percent) = percent(kind) else { continue };
        if number(format!("{kind}RecoupableDamageTaken"))? <= 0.0 {
            continue;
        }
        let plus = if lines.is_empty() { "" } else { "+" };
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{plus}{} ^8(total {kind} damage taken during ehp calcs)", whole(total)));
        lines.push(format!("* {:.2} ^8(percent of damage recouped)", percent / 100.0));
    }
    lines.push(format!("= {} ^8(total damage recoup amount)", whole(recouped)));
    let shown = if lists.base.game == Game::Poe2 { format!("{time:.2}") } else { whole(time).to_string() };
    let waits = if end == "Avg" { lists.actor.get("EHPSurvivalTime")? } else { 0.0 };
    lines.push(match end {
        "Avg" => format!("/ {:.2} ^8(total time of the recoup (survival time + {shown} seconds))", waits + time),
        _ => format!("/ {time:.2} ^8(over {shown} seconds)"),
    });
    let own = number(format!("Total{resource}PseudoRecoup")).filter(|amount| *amount > 0.0);
    let own_time = number(format!("PhysicalDamageMitigated{resource}PseudoRecoupDuration")).unwrap_or(4.0);
    let extra = number(format!("Step{resource}ExtraPseudoRecoup"));
    let extra_time = number(format!("Step{resource}ExtraPseudoRecoupTime")).unwrap_or(4.0);
    for (amount, time) in [(own, own_time), (extra, extra_time)] {
        let Some(amount) = amount else { continue };
        lines.push(format!("+ {amount:.2} ^8(total damage mitigated pseudo recoup amount)"));
        lines.push(match end {
            "Avg" => format!("/ {:.2} ^8(total time of the recoup (survival time + {} seconds)", waits + time, whole(time)),
            _ => format!("/ {time:.2} ^8(over {} seconds)", whole(time)),
        });
    }
    lines.push(format!("= {per_second:.2} per second ^8"));
    Some(lines)
}

fn life_loss(lists: &Lists, key: &str) -> Lines {
    let [lost, below_half, share, below_half_share] =
        known(lists, ["LifeLossLostOverTime", "LifeBelowHalfLossLostOverTime", "StepLifeLossLost", "StepLifeLossBelowHalfLost"])?;
    let poe2 = lists.base.game == Game::Poe2;
    let mut lines = Vec::new();
    if lost != 0.0 {
        let from = if poe2 { "Grasping Wounds / Sacrifice of Flesh" } else { "Progenesis" };
        lines.push(format!("( {} ^8(total damage prevented by {from})", whole(lost)));
        if poe2 && share != 0.0 {
            lines.push(format!("* {share:.2} ^8(percent of damage taken from Sacrifice of Flesh)"));
        }
    }
    if below_half != 0.0 {
        let opens = if lost != 0.0 { "+" } else { "(" };
        lines.push(format!("{opens} {} ^8(total damage prevented by petrified blood)", whole(below_half)));
        lines.push(format!("* {below_half_share:.2} ^8(percent of damage taken from petrified blood)"));
    }
    lines.push(match key {
        "LifeLossLostMax" => ") / 4.00 ^8(over 4 seconds)".into(),
        _ => format!(") / {:.2} ^8(total time of the degen (survival time + 4 seconds))", lists.actor.get("EHPSurvivalTime")? + 4.0),
    });
    lines.push(format!("= {:.2} per second", lists.actor.get(key)?));
    Some(lines)
}

fn net(lists: &Lists, end: &str) -> Lines {
    let [gained, lost, net] = [format!("LifeRecoupRecovery{end}"), format!("LifeLossLost{end}"), format!("netLifeRecoupAndLossLostOverTime{end}")]
        .map(|name| lists.actor.get(&name));
    Some(vec![
        format!("{:.2} ^8(total life recouped per second)", gained?),
        format!("- {:.2} ^8(total life taken over time per second)", lost?),
        format!("= {:.2} per second", net?),
    ])
}

fn prevented_loss(lists: &Lists) -> Lines {
    let whole_life = lists.sum("LifeLossPrevented", ModType::Base)?.min(100.0) / 100.0;
    let low_life = lists.sum("LifeLossBelowHalfPrevented", ModType::Base)? / 100.0;
    let [life, recoverable] = known(lists, ["Life", "LifeRecoverable"])?;
    let on_low_life = if lists.is_configured("conditionLowLife") { 1.0 } else { (life * 0.5 / recoverable.max(1.0)).min(1.0) };
    let mut lines = vec!["Total life protected:".into()];
    if whole_life != 0.0 {
        lines.push(format!("{whole_life:.2} ^8(portion taken over 4 seconds instead)"));
    }
    let left = 1.0 - whole_life;
    if low_life * left != 0.0 {
        let both = whole_life != 0.0;
        let sign = if both { "+ " } else { "" };
        let splits = on_low_life != 1.0;
        if splits && both {
            lines.push(String::new());
        }
        let portion = if splits || both { "initial portion" } else { "portion" };
        lines.push(format!("{sign}{low_life:.2} ^8({portion} taken by petrified blood)"));
        if both {
            lines.push(format!("* {left:.2} ^8(portion not already taken over time)"));
        }
        if splits {
            lines.push(format!("* {on_low_life:.2} ^8(portion of life on low life)"));
        }
        if splits || both {
            lines.push(format!("= {:.2} ^8(final portion taken by petrified blood)", low_life * left * on_low_life));
        }
        if splits {
            lines.push(String::new());
        }
    }
    lines.push(format!("{:.2} ^8(portion taken from life)", left - low_life * left * on_low_life));
    Some(lines)
}
