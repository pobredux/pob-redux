use redux_core::Game;
use redux_mods::ModType;

use super::ailment_steps::ailment_steps;
use super::breakdown::Lists;
use super::buildup_steps::buildup_steps;
use super::defence_steps::{defence_steps, DAMAGE_TYPES};
use super::drain_steps::drain_steps;
use super::hit_steps::{hit_steps, luck_lines};
use super::leech_steps::leech_steps;
use super::recoup_steps::recoup_steps;
use super::recovery_steps::recovery_steps;
use super::skill_steps::skill_steps;
use super::status_steps::status_steps;

/// The step-by-step lines PoB shows for one number; `None` when the engine cannot write them all.
pub(super) fn steps(lists: &Lists, key: &str) -> Option<Vec<String>> {
    let (hand, name) = match key.split_once('.') {
        Some((hand @ ("MainHand" | "OffHand"), name)) => (Some(hand), name),
        Some(_) => return None,
        None => (None, key),
    };
    let of_hand = |name: &str| lists.actor.get(&hand.map_or_else(|| name.to_string(), |hand| format!("{hand}.{name}")));
    match name {
        "Str" | "Dex" | "Int" => attribute(lists, name),
        "FireResist" | "ColdResist" | "LightningResist" | "ChaosResist" => resistance(lists, name),
        "SpellBlockChance" => block(lists, name).map(Vec::from),
        "EffectiveMovementSpeedMod" => movement(lists),
        "Life" | "Mana" => pool(lists, name),
        "AttackDodgeChance" | "SpellDodgeChance" => dodge(lists, name),
        "StunThreshold" if lists.base.game == Game::Poe1 => stun_threshold(lists),
        "CritChance" => {
            let [chance, base, added, increased, more] =
                ["CritChance", "StepCritBase", "StepCritAdded", "StepCritIncreased", "StepCritMore"].map(of_hand);
            crit_chance(chance?, [base?, added?], [increased?, more?])
        }
        "Speed" if hand.is_some() || !lists.base.skill.is_attack => {
            let [speed, base, increased, more] = ["Speed", "StepSpeedBase", "StepSpeedIncreased", "StepSpeedMore"].map(of_hand);
            use_speed(lists, speed?, base?, [increased?, more?])
        }
        "CritEffect" => {
            let [chance, multiplier, effect] = [of_hand("CritChance")? / 100.0, of_hand("CritMultiplier")?, of_hand("CritEffect")?];
            Some(vec![
                format!("(1 - {chance:.4}) ^8(portion of damage from non-crits)"),
                format!("+ [ ({chance:.4} x {}) ^8(portion of damage from crits)", general(multiplier)),
                format!("= {effect:.3}"),
            ])
        }
        "AverageDamage" => {
            let [hit, chance, damage] = [of_hand("AverageHit")?, of_hand("HitChance").or_else(|| of_hand("AccuracyHitChance"))?, of_hand("AverageDamage")?];
            let label = match hand {
                Some("MainHand") => "Main Hand",
                Some(_) => "Off Hand",
                None => return None,
            };
            Some(vec![
                format!("{label}:"),
                format!("{hit:.1} ^8(average hit)"),
                format!("x {:.2} ^8(chance to hit)", chance / 100.0),
                format!("= {damage:.1}"),
            ])
        }
        "Accuracy" if lists.of_minion => None,
        "Accuracy" => {
            let names = ["Accuracy", "StepAccuracyVersusEnemy", "StepAccuracyBase", "StepAccuracyIncreased", "StepAccuracyMore"];
            let [total, versus_enemy, base, increased, more] = names.map(of_hand);
            accuracy([total?, versus_enemy?], base?, [increased?, more?])
        }
        "AccuracyHitChance" => {
            let evasion = format!("Enemy evasion: {}", general(of_hand("StepEnemyEvasion")?));
            let mut lines = vec![enemy_level(lists), evasion];
            let chance = of_hand("AccuracyHitChance")?;
            if lists.base.game == Game::Poe1 {
                lines.push(format!("Approximate hit chance: {}%", general(chance)));
                return Some(lines);
            }
            let own = of_hand("StepEnemyDistance")?;
            let mut chances = vec![(own, chance)];
            for (distance, name) in [(2.0, "StepHitChanceAt2m"), (5.0, "StepHitChanceAt5m"), (9.0, "StepHitChanceAt9m")] {
                if distance != own {
                    chances.push((distance, of_hand(name)?));
                }
            }
            chances.sort_by(|a, b| a.0.total_cmp(&b.0));
            lines.extend([String::new(), "Approximate hit chance at:".into()]);
            lines.extend(chances.into_iter().map(|(distance, chance)| {
                let note = if distance == own { " ^8(current config)" } else { "" };
                let [distance, chance] = [distance, chance].map(general);
                let indent = ["     ", "   ", "  "].get(distance.len() - 1).copied().unwrap_or_default();
                let gap = ["    ", "  "].get(chance.len() - 1).copied().unwrap_or_default();
                format!("{indent}{distance}m: {gap}{chance}%{note}")
            }));
            Some(lines)
        }
        "AverageHit" => {
            let [normal, crit, chance, total] = ["StepHitAverage", "StepCritAverage", "CritChance", "AverageHit"].map(of_hand);
            let (normal, crit, chance, total) = (normal?, crit?, chance? / 100.0, total?);
            ends_at(normal * (1.0 - chance) + crit * chance, total)?;
            let mut lines = luck_lines(lists, hand)?;
            lines.extend([
                format!("{normal:.1} x (1 - {chance:.4}) ^8(damage from non-crits)"),
                format!("+ {crit:.1} x {chance:.4} ^8(damage from crits)"),
                format!("= {total:.1}"),
            ]);
            Some(lines)
        }
        "Time" => attack_time(of_hand("Speed")?, lists),
        "TotalDPS" => dps(lists),
        _ if is_hit(name) => hit_steps(lists, hand, name),
        _ if name.contains("Leech") || name.ends_with("OnHitRate") => {
            leech_steps(lists, hand, name).or_else(|| hand.is_none().then(|| defence_steps(lists, name)).flatten())
        }
        _ => ailment_steps(lists, hand, name).or_else(|| status_steps(lists, hand, name)).or_else(|| {
            let of_character = || {
                skill_steps(lists, name)
                    .or_else(|| buildup_steps(lists, name))
                    .or_else(|| drain_steps(lists, name))
                    .or_else(|| recovery_steps(lists, name))
                    .or_else(|| recoup_steps(lists, name))
                    .or_else(|| defence_steps(lists, name))
            };
            hand.is_none().then(of_character).flatten()
        }),
    }
}

fn attack_time(speed: f64, lists: &Lists) -> Option<Vec<String>> {
    if speed <= 0.0 {
        return None;
    }
    let (time, longer) = (1.0 / speed, lists.actor.get("StepAttackTime")?);
    let mut lines = vec![format!("{:.2} ^8(base)", time / longer)];
    times(&mut lines, longer, "total modifier");
    lines.push(format!("= {time:.2} ^8seconds per attack"));
    Some(lines)
}

fn is_hit(name: &str) -> bool {
    DAMAGE_TYPES.contains(&name.strip_suffix("EffMult").unwrap_or(name))
}

/// The lines have to end at the engine's own number, or a part of the sum is missing.
pub(super) fn ends_at(found: f64, expected: f64) -> Option<()> {
    ((found - expected).abs() <= expected.abs().max(1.0) * 1e-6).then_some(())
}

pub(super) fn times(lines: &mut Vec<String>, multiplier: f64, text: &str) {
    if multiplier != 1.0 {
        lines.push(format!("x {multiplier:.2} ^8({text})"));
    }
}

fn pool(lists: &Lists, name: &str) -> Option<Vec<String>> {
    let [base, inc] = [lists.sum(name, ModType::Base)?, lists.sum(name, ModType::Inc)?];
    let more = lists.more(name)?;
    let total = lists.actor.get(name)?;
    ends_at((base * (1.0 + inc / 100.0) * more + 0.5).floor(), total)?;
    let mut lines = vec![format!("{} ^8(base)", general(base))];
    times(&mut lines, 1.0 + inc / 100.0, "increased/reduced");
    times(&mut lines, more, "more/less");
    lines.push(format!("= {}", general(total)));
    Some(lines)
}

fn dodge(lists: &Lists, name: &str) -> Option<Vec<String>> {
    let [chance, over] = ["", "OverCap"].map(|part| lists.actor.get(&format!("{name}{part}")));
    let total = chance? + over?;
    ends_at(lists.sum(name, ModType::Base)?, total)?;
    let max = if name == "SpellDodgeChance" { lists.sum("SpellDodgeChanceMax", ModType::Base)? } else { 75.0 };
    if chance? > max || lists.sum(&format!("{name}Max"), ModType::Override).unwrap_or(0.0) != 0.0 {
        return None;
    }
    let total = general(total);
    Some(vec![format!("Base: {total}%"), format!("Max: {}%", general(max)), format!("Total: {total}%")])
}

fn stun_threshold(lists: &Lists) -> Option<Vec<String>> {
    let [life, threshold] = [lists.actor.get("Life")?, lists.actor.get("StunThreshold")?];
    let increased = 1.0 + lists.sum("StunThreshold", ModType::Inc)? / 100.0;
    ends_at(life * increased, threshold)?;
    let mut lines = vec![format!("{} ^8(base from Life)", life.trunc())];
    if increased != 1.0 {
        lines.push(format!("* {increased:.2} ^8(increased threshold)"));
        lines.push(format!("= {}", threshold.trunc()));
    }
    Some(lines)
}

fn crit_chance(chance: f64, [base, added]: [f64; 2], [increased, more]: [f64; 2]) -> Option<Vec<String>> {
    let rolled = ((base + added) * increased.max(0.0) * more * 100.0).round() / 100.0;
    ends_at(rolled, chance)?;
    let mut lines = vec![if added == 0.0 {
        format!("{} ^8(base)", general(base))
    } else {
        format!("({} + {}) ^8(base)", general(base), general(added))
    }];
    times(&mut lines, increased, "increased/reduced");
    times(&mut lines, more, "more/less");
    lines.push(format!("= {chance:.2}% ^8(crit chance)"));
    Some(lines)
}

fn accuracy([total, versus_enemy]: [f64; 2], base: f64, [increased, more]: [f64; 2]) -> Option<Vec<String>> {
    if total != versus_enemy {
        return None;
    }
    ends_at((base * increased * more + 1e-9).floor(), total)?;
    let mut lines = vec![format!("{} ^8(base)", general(base))];
    times(&mut lines, increased, "increased/reduced");
    times(&mut lines, more, "more/less");
    lines.push(format!("= {}", general(total)));
    Some(lines)
}

fn use_speed(lists: &Lists, speed: f64, base: f64, [increased, more]: [f64; 2]) -> Option<Vec<String>> {
    let action = lists.actor.get("ActionSpeedMod")?;
    let cooldown = lists.base.skill.cooldown;
    if cooldown > 0.0 && speed * cooldown > 1.0 {
        return None;
    }
    let whole = |value: f64| (value * 100.0 + 0.5).floor() / 100.0;
    ends_at(base * whole(increased * more) * action, speed)?;
    let mut lines = vec![format!("{base:.2} ^8(base)")];
    times(&mut lines, increased, "increased/reduced");
    times(&mut lines, more, "more/less");
    times(&mut lines, action, "action speed modifier");
    lines.push(format!("= {speed:.2} ^8casts per second"));
    Some(lines)
}

fn attribute(lists: &Lists, name: &str) -> Option<Vec<String>> {
    let [base, inc] = [lists.sum(name, ModType::Base)?, lists.sum(name, ModType::Inc)?];
    let more = lists.more(name)?;
    if lists.sum(name, ModType::Override)? != 0.0 {
        return None;
    }
    let mut lines = vec![format!("{} ^8(base)", general(base))];
    if inc != 0.0 {
        lines.push(format!("x {:.2} ^8(increased/reduced)", 1.0 + inc / 100.0));
    }
    if more != 1.0 {
        lines.push(format!("x {more:.2} ^8(more/less)"));
    }
    lines.push(format!("= {}", general(lists.actor.get(name)?)));
    Some(lines)
}

fn resistance(lists: &Lists, name: &str) -> Option<Vec<String>> {
    let max = format!("{name}Max");
    if lists.sum(name, ModType::Override)? != 0.0 || lists.sum(&max, ModType::Override)? != 0.0 {
        return None;
    }
    let max = match lists.actor.get(&format!("Step{max}")) {
        Some(cap) => cap.trunc(),
        None => lists.sum(&max, ModType::Base)?.min(90.0).trunc(),
    };
    let [shown, over] = [lists.actor.get(name)?, lists.actor.get(&format!("{name}OverCap"))?];
    // Below the cap both numbers are the same; above it the shown one is the cap.
    if shown > max || (over > 0.0 && shown != max) || shown <= -200.0 {
        return None;
    }
    Some(vec!["Min: -200%".into(), format!("Max: {}%", general(max)), format!("Total: {}%", general(shown + over))])
}

fn block(lists: &Lists, name: &str) -> Option<[String; 2]> {
    let [chance, over] = ["", "OverCap"].map(|part| lists.actor.get(&format!("{name}{part}")));
    let max = lists.actor.get(&format!("{name}Max")).or_else(|| Some(lists.sum(&format!("{name}Max"), ModType::Base)?.min(90.0)))?;
    Some([format!("Max: {}%", general(max)), format!("Total: {}%", general(chance? + over?))])
}

fn movement(lists: &Lists) -> Option<Vec<String>> {
    let [speed, action, total] = ["MovementSpeedMod", "ActionSpeedMod", "EffectiveMovementSpeedMod"].map(|name| lists.actor.get(name));
    let (speed, action, total) = (speed?, action?, total?);
    let decimals = if lists.base.game == Game::Poe2 { 3 } else { 2 };
    let mut lines = Vec::new();
    if speed != 1.0 {
        lines.push(format!("x {speed:.decimals$} ^8(movement speed modifier)"));
    }
    if action != 1.0 {
        lines.push(format!("x {action:.2} ^8(action speed modifier)"));
    }
    lines.push(format!("= {total:.decimals$} ^8(effective movement speed modifier)"));
    Some(lines)
}

fn dps(lists: &Lists) -> Option<Vec<String>> {
    let [damage, dps] = [lists.actor.get("AverageDamage")?, lists.actor.get("TotalDPS")?];
    let speed = lists.actor.get("Speed")?;
    let skill = &lists.base.skill;
    // Another multiplier or a hit rate of its own takes part, and the engine does not name it.
    if dps == 0.0 || (damage * speed - dps).abs() > dps.abs() * 1e-9 || skill.ancestors_copy || (skill.is_triggered && !skill.is_attack) {
        return None;
    }
    let (first, second) = if skill.is_attack { ("average damage", "attack rate") } else { ("average hit", "cast rate") };
    Some(vec![format!("{damage:.1} ^8({first})"), format!("x {speed:.2} ^8({second})"), format!("= {dps:.1}")])
}

/// C's `%g`: six significant digits without trailing zeros.
pub(super) fn general(value: f64) -> String {
    significant(value, 6)
}

/// How Lua writes a number.
pub(super) fn lua_number(value: f64) -> String {
    significant(value, 14)
}

fn significant(value: f64, digits: usize) -> String {
    let most = i32::try_from(digits).unwrap_or(0);
    if value == 0.0 {
        return "0".into();
    }
    let whole_digits = value.abs().log10().floor() as i32 + 1;
    if !(-3..=most).contains(&whole_digits) {
        let text = format!("{value:.*e}", digits - 1);
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { digits };
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{digits}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let text = format!("{value:.*}", usize::try_from(most - whole_digits).unwrap_or(0));
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

pub(super) fn enemy_level(lists: &Lists) -> String {
    let from = if lists.is_configured("enemyLevel") { "overridden from the Configuration tab" } else { "can be overridden in the Configuration tab)" };
    format!("Enemy level: {} ^8({from}", lists.base.enemy.level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_general_numbers_like_c() {
        let cases = [(0.0, "0"), (75.0, "75"), (2.5, "2.5"), (1.0 / 3.0, "0.333333"), (123456.7, "123457"), (1234567.0, "1.23457e+06"), (-60.0, "-60")];
        for (value, text) in cases {
            assert_eq!(general(value), text);
        }
    }
}
