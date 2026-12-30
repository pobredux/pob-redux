use redux_calc::GemParts;
use redux_core::Game;
use redux_mods::KeywordFlags;

use super::breakdown::Lists;
use super::defence_steps::whole;
use super::steps::{ends_at, times};

type Lines = Option<Vec<String>>;

pub(super) fn skill_steps(lists: &Lists, key: &str) -> Lines {
    let skill = &lists.base.skill;
    match key {
        "GemLevel" => gem_part(lists, "level", &skill.gem_level_parts, skill.gem_level),
        "GemQuality" => gem_part(lists, "quality", &skill.gem_quality_parts, skill.gem_quality),
        "ManaCost" => cost(lists, "Mana"),
        "LifeCost" => cost(lists, "Life"),
        "ManaPerSecondCost" => cost_per_second(lists, "Mana"),
        "LifePerSecondCost" => cost_per_second(lists, "Life"),
        "FreezeDurationMod" | "ShockEffectMod" | "ChillEffectMod" | "ScorchEffectMod" | "BrittleEffectMod" | "SapEffectMod" => {
            let crits_only = lists.configured_choice("ailmentMode").as_deref() == Some("CRIT");
            let mode = if crits_only { "Crits Only" } else { "Average Damage" };
            Some(vec![format!("Ailment mode: {mode} ^8(can be changed in the Configuration tab)")])
        }
        "MovementSpeedWhileUsingSkill" if lists.base.game == Game::Poe2 => movement_while_using(lists),
        _ => None,
    }
}

fn gem_part(lists: &Lists, what: &str, parts: &GemParts, total: u32) -> Lines {
    let poe1 = lists.base.game == Game::Poe1;
    let total = f64::from(total);
    let from: Vec<(f64, &str)> = match (what, poe1) {
        (_, true) if what == "level" => vec![(parts.item, "items"), (parts.global, "global modifiers"), (parts.support, "support")],
        (_, true) => vec![(parts.item, "items"), (parts.global, "global modifiers"), (parts.support, "support"), (parts.socket, "socket colour")],
        ("level", _) => vec![(parts.support, "support"), (parts.item + parts.global, "items"), (parts.corruption, "corruption")],
        _ => vec![(parts.support, "supports"), (parts.item + parts.global, "global modifiers")],
    };
    let own = if poe1 { parts.own + parts.corruption } else { parts.own };
    let sum = own + from.iter().map(|(part, _)| part).sum::<f64>();
    let mut lines = vec![format!("{} ^8({what} from gem)", whole(own))];
    for (part, source) in from.into_iter().filter(|(part, _)| *part != 0.0) {
        let part = whole(part);
        if poe1 || part > 0 {
            lines.push(format!("{} {} ^8({what} from {source})", if part > 0 { "+" } else { "-" }, part.abs()));
        } else if source == "corruption" {
            lines.push(format!("{part} ^8({what} from {source})"));
        }
    }
    if ends_at(sum, total).is_none() {
        if !poe1 || what == "quality" {
            return None;
        }
        lines.push(format!("^8Limited to Level {}", whole(total)));
    }
    lines.push(format!("= {}", whole(total)));
    Some(lines)
}

fn cost_parts(lists: &Lists, resource: &str) -> Lines {
    let step = |name: &str| lists.actor.get(&format!("Step{name}"));
    let own = |name: &str| step(&format!("{resource}Cost{name}"));
    let text = resource.to_lowercase();
    let mut lines = vec![format!("{:.2} ^8(base {text} cost)", own("Base")?)];
    let multiplier = step("CostMultiplier")?;
    if multiplier != 1.0 {
        lines.push(format!("x {multiplier:.4} ^8(cost multiplier)"));
    }
    let unmultiplied = step("ManaCostUnmultiplied")?;
    if unmultiplied != 0.0 {
        if resource == "Life" {
            return None;
        }
        lines.push(format!("+ {} ^8(additional {text} cost)", whole(unmultiplied)));
    }
    let conversion = step("CostConversion")?;
    if resource == "Life" && conversion != 0.0 {
        lines.push(format!("x {conversion:.2} ^8(mana cost conversion)"));
    }
    times(&mut lines, own("Increased")?, &format!("increased/reduced {text} cost"));
    times(&mut lines, step("CostMore")?, "more/less cost");
    times(&mut lines, own("More")?, &format!("more/less {text} cost"));
    let efficiency = own("Efficiency")?;
    if efficiency != 1.0 {
        lines.push(format!("/ {efficiency:.2} ^8({text} cost efficiency)"));
    }
    let flat = own("Flat")?;
    if flat != 0.0 {
        lines.push(format!("{:+} ^8(total {text} cost)", whole(flat)));
    }
    let from_life = step("CostFromLife")?;
    if resource == "Mana" && from_life > 0.0 {
        lines.push(format!("x {:.2} ^8({}% paid for with life)", 1.0 - from_life, whole(from_life * 100.0)));
    }
    Some(lines)
}

fn cost(lists: &Lists, resource: &str) -> Lines {
    let mut lines = cost_parts(lists, resource)?;
    lines.push(format!("= {}", whole(lists.actor.get(&format!("{resource}Cost"))?)));
    Some(lines)
}

fn cost_per_second(lists: &Lists, resource: &str) -> Lines {
    let skill = &lists.base.skill;
    let speed = lists.actor.get("Speed")?;
    let laid = KeywordFlags::TRAP | KeywordFlags::MINE | KeywordFlags::TOTEM;
    let timed_otherwise = skill.keyword_flags.intersects(laid) || skill.crossbow_reload_time > 0.0 || skill.is_unleashable;
    if speed <= 0.0 || timed_otherwise || skill.costs_mana_per_second || lists.flag("EnergyShieldProtectsMana") {
        return None;
    }
    let per_second = speed / lists.actor.get("StepRepeats")?;
    let refunded = if resource == "Mana" && lists.flag("Every2UseManaCostRefund") { 0.5 } else { 1.0 };
    let timing = match () {
        () if skill.is_triggered => "trigger",
        () if skill.is_attack => "attack",
        () => "cast",
    };
    let mut lines = cost_parts(lists, resource)?;
    lines.push(format!("x {per_second:.2} ^8({timing} speed)"));
    if refunded != 1.0 {
        lines.push(format!("x {refunded} ^8(refunded every second use)"));
    }
    let total = lists.actor.get(&format!("{resource}Cost"))? * per_second * refunded;
    lines.push(format!("= {total:.2} per second"));
    Some(lines)
}

fn movement_while_using(lists: &Lists) -> Lines {
    let [slowed, increased, more, percent] =
        ["StepMovementWhileUsing", "StepMovementPenaltyIncreased", "StepMovementPenaltyMore", "MovementSpeedWhileUsingSkillPercent"]
            .map(|name| lists.actor.get(name));
    let (slowed, percent) = (slowed?, percent?);
    let penalty = 100.0 - percent;
    Some(vec![
        "Minimum Movement Speed while using this skill".into(),
        "^8(This is the lowest movement speed you will reach while using this skill,".into(),
        "^8subject to acceleration and deceleration)".into(),
        String::new(),
        format!("{}% ^8(movement speed penalty from using skill)", whole(100.0 - slowed * 100.0)),
        format!("x {:.2}) ^8(increased/reduced penalty)", increased?),
        format!("x {:.2}) ^8(more/less penalty)", more?),
        format!("= {penalty:.1}% ^8(movement speed penalty)"),
        String::new(),
        format!("100% - {penalty:.1}% ^8(100 - movement speed penalty)"),
        format!("= {percent:.1}% ^8(movement speed while casting)"),
    ])
}
