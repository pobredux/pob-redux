use redux_mods::Buildup;

use super::breakdown::Lists;
use super::steps::times;

const PRIMED_AT: i64 = 70;

pub(super) fn buildup_steps(lists: &Lists, key: &str) -> Option<Vec<String>> {
    let step = |name: &str| lists.actor.get(name);
    match key {
        "FreezeBuildup" => buildup(lists, Buildup::Freeze, "Freeze"),
        "HeavyStunBuildup" => buildup(lists, Buildup::HeavyStun, "HeavyStun"),
        "HitsToHeavyStun" => {
            let [per_hit, to_fill, hits] = [step("HeavyStunBuildupAvg")?, step("StepStunHitsToFill")?, step("HitsToHeavyStun")?];
            let mut lines = vec![
                format!("100% / {per_hit:.1}% ^8(Heavy Stun buildup per hit)"),
                format!("= {to_fill:.0} ^8(hits to fill the Heavy Stun bar)"),
            ];
            if let Some(to_prime) = step("StepStunHitsToPrime") {
                lines.extend([
                    format!("{PRIMED_AT}% / {per_hit:.1}% ^8(Unique enemies are Primed for Stun at {PRIMED_AT}% buildup)"),
                    format!("= {to_prime:.0} + 1 ^8(hits to Prime for Stun, then a Crushing Blow)"),
                    format!("= {hits:.0} ^8(the fewer of the two)"),
                ]);
            }
            Some(lines)
        }
        "HeavyStunDuration" => {
            let mut lines = vec![format!("{:.2}s ^8(base Heavy Stun duration)", step("StepStunSeconds")?)];
            times(&mut lines, step("StepStunDurationIncreased")?, "increased/reduced stun duration");
            times(&mut lines, step("StepStunDurationMore")?, "more/less stun duration");
            times(&mut lines, step("StepStunDurationDoubled")?, "chance to double stun duration");
            lines.push(format!("= {:.2}s", step("HeavyStunDuration")?));
            Some(lines)
        }
        "HeavyStunUptime" => {
            let [hits, rate, wait, duration, uptime] =
                ["HitsToHeavyStun", "StepStunHitsPerSecond", "TimeToHeavyStun", "HeavyStunDuration", "HeavyStunUptime"].map(step);
            let (wait, duration) = (wait?, duration?);
            Some(vec![
                format!("{:.0} ^8(hits to Heavy Stun)", hits?),
                format!("/ {:.2} ^8(hits per second)", rate?),
                format!("= {wait:.2}s ^8(time to Heavy Stun)"),
                format!("{duration:.2}s / ({duration:.2}s + {wait:.2}s) ^8(Heavy Stun duration / (Heavy Stun duration + time to Heavy Stun))"),
                format!("= {:.1}%", uptime?),
            ])
        }
        _ => None,
    }
}

fn buildup(lists: &Lists, kind: Buildup, name: &str) -> Option<Vec<String>> {
    let steps = lists.actor.buildup_steps(kind)?;
    let from = if lists.is_configured("enemyLevel") { "overridden from the Configuration tab" } else { "can be overridden in the Configuration tab)" };
    let mut lines = vec![
        format!("Enemy level: {} ^8({from}", lists.base.enemy.level),
        format!("Enemy poise: {:.0}", steps.poise),
        String::new(),
    ];
    for (hit, prefix, amounts) in [("Regular Hit", "", steps.hit), ("Crit", "Crit ", steps.crit)] {
        lines.push(format!("{hit} {name} buildup"));
        lines.extend(["Min", "Max", "Avg"].iter().zip(amounts).map(|(label, amount)| format!("{prefix}{label}: {amount:.1}%")));
        lines.push(String::new());
    }
    lines.push(format!("Average {name} buildup"));
    lines.push(format!("= {:.1}%", steps.average));
    Some(lines)
}
