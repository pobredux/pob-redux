use serde_json::{json, Value};

use super::breakdown::Lists;
use super::defence_steps::whole;
use super::steps::times;
use crate::leech::poe2::{Hand, OfHand, Recovered, Roll, Weapons, BASE_DURATION, DAMAGE_CAP};
use crate::leech::{poe1, poe2, Leech, LIFE, MANA, SHIELD};

type Lines = Option<Vec<String>>;

const COLOURED_TYPES: [&str; 5] =
    ["^xC8C8C8Physical^7", "^xADAA47Lightning^7", "^x3F6DB3Cold^7", "^xB97123Fire^7", "^xD02090Chaos^7"];

fn split(key: &str) -> Option<(usize, &str)> {
    let resources = [("Life", LIFE), ("Mana", MANA), ("EnergyShield", SHIELD)];
    resources.into_iter().find_map(|(name, at)| Some((at, key.strip_prefix(name)?)))
}

pub(super) fn leech_steps(lists: &Lists, hand: Option<&str>, key: &str) -> Lines {
    let lines = match lists.actor.leech()? {
        Leech::Poe1(leech) if hand.is_none() => match key {
            "MaxManaLeechRate" => most_each_second(leech, MANA, "mana"),
            "MaxEnergyShieldLeechRate" => most_each_second(leech, SHIELD, "energy shield"),
            _ => match split(key)? {
                (at, "Leech") => leech_poe1(lists, leech, at, key),
                _ => return None,
            },
        },
        Leech::Poe1(_) => return None,
        Leech::Poe2(leech) => match split(key)? {
            (at, "LeechBase") => base(leech, hand_of(leech, hand)?, at),
            _ if hand.is_some() => return None,
            (at, "LeechDuration") => duration(&leech.resources[at]),
            (at, "LeechAmount") => amount(lists, leech, at),
            (at, "Leech") => rate(leech, at),
            (at, "OnHitRate") => on_hit(leech, at),
            (at, "LeechGain") => gain(leech, at),
            _ => return None,
        },
    };
    (!lines.is_empty()).then_some(lines)
}

/// The damage types behind a base leech.
pub(super) fn leech_rows(lists: &Lists, hand: Option<&str>, key: &str) -> Option<Vec<Value>> {
    let Leech::Poe2(leech) = lists.actor.leech()? else { return None };
    let hand = hand_of(leech, hand)?;
    let (at, part) = split(key)?;
    let pass = match part {
        "LeechBase" => usize::from(hand.crit_chance >= 1.0),
        "LeechBaseCrit" => 1,
        _ => return None,
    };
    let rows = COLOURED_TYPES.iter().zip(&hand.types[pass]).filter(|(_, counted)| counted.damage[1] > 0.0).map(|(name, counted)| {
        let percent = counted.percent[at];
        let if_leeched = |text: String, otherwise: &str| if percent > 0.0 { text } else { otherwise.to_string() };
        let [low, high] = counted.share.map(|share| share * 100.0);
        json!({
            "type": name,
            "hitDmg": range(counted.damage),
            "share": if (high - low).abs() > 0.05 { format!("{low:.1}% - {high:.1}%") } else { format!("{high:.1}%") },
            "dmg": if_leeched(range(counted.leechable), "0"),
            "pct": if_leeched(format!("{percent:.2}%"), "0%"),
            "baseLeech": if_leeched(range(counted.leechable.map(|amount| amount * percent / 100.0)), "0"),
            "links": [],
        })
    });
    Some(rows.collect())
}

fn hand_of<'a>(leech: &'a poe2::Leech, hand: Option<&str>) -> Option<&'a Hand> {
    match hand {
        None | Some("MainHand") => Some(&leech.main),
        Some("OffHand") => leech.off.as_ref(),
        Some(_) => None,
    }
}

fn round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

fn range([low, high]: [f64; 2]) -> String {
    let [low, high] = [low, high].map(round);
    if low == high { high.to_string() } else { format!("{low} - {high}") }
}

fn most_each_second(leech: &poe1::Leech, at: usize, label: &str) -> Vec<String> {
    vec![
        format!("{} ^8(maximum {label})", whole(leech.pools.size[at])),
        format!("x {}% ^8(percentage of {label} to maximum leech rate)", whole(leech.max_rate_percent[at])),
        format!("= {:.1}", leech.max_rate[at]),
    ]
}

fn leech_poe1(lists: &Lists, leech: &poe1::Leech, at: usize, key: &str) -> Vec<String> {
    let rate = format!("{key}Rate");
    let scale = match (lists.sum(&rate, redux_mods::ModType::Inc), lists.more(&rate)) {
        (Some(increased), Some(more)) => (1.0 + increased / 100.0) * more,
        _ => leech.rate_scale[at],
    };
    let (pool, share, duration, instances) = (leech.pools.size[at], leech.instant_share[at], leech.duration[at], leech.instances[at]);
    let each_second = pool * poe1::BASE_RATE;
    let mut lines = Vec::new();
    let instant = leech.instant[at];
    if (if leech.shows_average { instant } else { leech.instant_rate[at] }) > 0.0 {
        lines.push(if share == 1.0 {
            format!("Instant Leech: {instant:.1}")
        } else {
            format!("Instant Leech: {instant:.1} ^8({}% x {:.1})", whole(share * 100.0), duration * each_second / (1.0 - share))
        });
        if !leech.shows_average {
            lines.push(format!("Instant Leech per second: {:.1} ^8({instant:.1} x {:.2})", leech.instant_rate[at], leech.hits_per_second));
        }
    }
    if instances <= 0.0 {
        return lines;
    }
    lines.push(if leech.shows_average { "Total leeched per instance:" } else { "Rate per instance:" }.into());
    lines.push(format!("{} ^8(size of leech destination pool)", whole(pool)));
    lines.push("x 0.02 ^8(base leech rate is 2% per second)".into());
    times(&mut lines, scale, "leech rate modifier");
    let own = each_second * scale;
    if leech.shows_average {
        lines.push(format!("x {duration:.2}s ^8(instance duration)"));
        lines.push(format!("= {:.1}", own * duration));
        return lines;
    }
    let (total, most) = (own * instances, leech.max_rate[at]);
    lines.extend([
        format!("= {own:.1} ^8per second"),
        "Maximum leech rate against one target:".into(),
        format!("{own:.1}"),
        format!("x {instances:.2} ^8(average instances)"),
        format!("= {total:.1} ^8per second"),
    ]);
    if total <= most {
        lines.push(format!("Time to reach max: {duration:.1}s"));
    }
    lines.push(format!("Leech rate cap: {most:.1}"));
    if total > most {
        lines.push(format!("Time to reach cap: {:.1}s", duration / total * most));
    }
    lines
}

/// Writes how the best roll comes about.
fn best_roll(lines: &mut Vec<String>, header: &str, count: Option<String>, ends: [f64; 2], roll: &Roll, single: &str) {
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(header.into());
    lines.extend(count);
    let [low, high] = ends.map(round);
    if low != high {
        let place = roll.place * 100.0;
        lines.push(if roll.count > 1.0 {
            format!("{0:.2} / ({0:.2} + 1) = {place:.1}% ^8(expected roll)", roll.count)
        } else {
            format!("50.0% ^8(expected roll; {single})")
        });
        lines.push(format!("{low} + ({high} - {low}) x {place:.1}% ^8(min + (max - min) x expected roll)"));
    }
    lines.push(format!("= {}", round(roll.amount)));
}

/// Whether normal and critical hits leech amounts PoB shows apart.
fn differs(hand: &Hand, own: &OfHand) -> bool {
    let [normal, crit] = own.amounts.map(|amount| [amount.average, amount.least, amount.most].map(round));
    hand.crit_chance > 0.0 && hand.crit_chance < 1.0 && normal != crit
}

fn base(leech: &poe2::Leech, hand: &Hand, at: usize) -> Vec<String> {
    let own = &hand.resources[at];
    let (active, crit_chance, single_use) = (own.strongest.active, hand.crit_chance, leech.shows_average);
    if own.range[1] <= 0.0 {
        return Vec::new();
    }
    let differs = differs(hand, own);
    let mut lines = Vec::new();
    if hand.hardest_hit > DAMAGE_CAP {
        lines.push(format!("^8Hit damage is capped at {DAMAGE_CAP} for leech"));
        if crit_chance > 0.0 && crit_chance < 1.0 && !differs {
            lines.push("^8Critical hits have no added effect due to damage cap".into());
        }
        lines.push(String::new());
    }
    if active > 0.0 && !single_use {
        lines.push(if active > 1.0 { "Overlapping Instances:" } else { "Active Instances:" }.into());
        lines.push(format!("{:.2}s ^8(leech duration)", own.duration));
        lines.push(format!("x {:.2} ^8(hits per second)", hand.hits_per_second));
        lines.push(format!("= {active:.2}"));
        if active < 1.0 {
            lines.push(format!("^8({:.1}% leech uptime; non-overlapping instances use average roll)", active * 100.0));
        }
    }
    let [normal, crit] = [&own.strongest.normal, &own.strongest.crit];
    if own.instant_share >= 1.0 {
        lines.push("Effective Base Leech (average hit; 100% instant):".into());
        lines.push(format!("= {}", round(own.effective)));
    } else if differs {
        let [normal_ends, crit_ends] = own.amounts.map(|amount| [amount.least, amount.most]);
        let count = |text: String| (!single_use).then_some(text);
        let single = |other: &'static str| if single_use { "single use" } else { other };
        let of_normal = count(format!("{:.2} ^8(active instances when no hit crits)", normal.count));
        best_roll(&mut lines, "Non-Crit Base Leech:", of_normal, normal_ends, normal, single("<= 1 active instance"));
        let of_crit = count(format!("{:.2} x {:.1}% = {:.2} ^8(crit instances)", own.instances, crit_chance * 100.0, crit.count));
        best_roll(&mut lines, "Crit Base Leech:", of_crit, crit_ends, crit, single("<= 1 crit instance"));
        let from_crit = own.strongest.from_crit;
        let chance = if single_use { "crit chance".into() } else { format!("chance of >= 1 crit in {:.2} instances", active.max(1.0)) };
        lines.extend([
            String::new(),
            "Effective Base Leech:".into(),
            format!("{} x {:.1}% ^8(non-crit portion)", round(normal.amount), (1.0 - from_crit) * 100.0),
            format!("+ {} x {:.1}% ^8({chance})", round(crit.amount), from_crit * 100.0),
            format!("= {}", round(own.effective)),
        ]);
    } else {
        let only_crits = crit_chance >= 1.0 || (own.amounts[0].most <= 0.0 && own.amounts[1].most > 0.0);
        let roll = Roll { amount: own.effective, ..*if only_crits { crit } else { normal } };
        let single = if single_use { "single use" } else { "<= 1 active instance" };
        best_roll(&mut lines, "Effective Base Leech:", None, own.range, &roll, single);
    }
    lines
}

fn duration(own: &Recovered) -> Vec<String> {
    if own.instant_share >= 1.0 {
        return vec!["0.00s ^8(100% of leech is instant)".into()];
    }
    let mut lines = vec![format!("{BASE_DURATION:.2}s ^8(base leech duration)")];
    let scale = own.rate_scale.max(0.01);
    if scale != 1.0 {
        let note = if own.rate_scale < 0.01 { ", clamped at 99% slower" } else { "" };
        lines.push(format!("/ {scale:.2} ^8(leech speed modifier{note})"));
    }
    lines.push(format!("= {:.2}s", own.duration));
    lines
}

/// Adds the modifiers of a leeched amount, and says whether there were any.
fn scaled(lists: &Lists, leech: &poe2::Leech, own: &Recovered, lines: &mut Vec<String>) -> bool {
    let before = lines.len();
    times(lines, own.amount_scale, "leech amount modifier");
    let gets_through = (1.0 - leech.enemy_resistance / 100.0).max(0.0);
    if gets_through != 1.0 {
        let level = lists.base.enemy.level;
        lines.push(format!("x {gets_through:.4} ^8(level {level} enemy leech resistance: {:.2}%)", leech.enemy_resistance));
    }
    lines.len() > before
}

fn amount(lists: &Lists, leech: &poe2::Leech, at: usize) -> Vec<String> {
    let own = &leech.resources[at];
    let later = (own.total - own.instant).max(0.0);
    let has_instant = own.instant_share > 0.0 && own.instant > 0.0;
    let weapons = leech.weapons[at];
    let has_both = weapons != Weapons::One;
    let mut lines = Vec::new();
    if later > 0.0 && own.over_time > 0.0 {
        let [main, off] = own.hands.map(round);
        let combined = round(own.strongest);
        match weapons {
            Weapons::One => {}
            Weapons::Apart => {
                let active = own.active[0] + own.active[1];
                let [main_share, off_share] = own.active.map(|share| if active > 0.0 { share / active * 100.0 } else { 50.0 });
                lines.extend([
                    "Combined Base Leech (alternating, non-overlapping):".into(),
                    format!("{main} x {main_share:.1}% ^8(Main Hand)"),
                    format!("+ {off} x {off_share:.1}% ^8(Off Hand)"),
                    format!("= {combined}"),
                    String::new(),
                ]);
            }
            Weapons::Both | Weapons::Alternating => {
                let (how, note) = if weapons == Weapons::Both {
                    ("both weapons hit separately", "expected strongest simultaneous hit")
                } else {
                    ("alternating weapons", "strongest active instance applies")
                };
                lines.extend([
                    format!("Combined Base Leech ({how}):"),
                    format!("{main} ^8(Main Hand)"),
                    format!("{off} ^8(Off Hand)"),
                    format!("= {combined} ^8({note})"),
                    String::new(),
                ]);
            }
        }
        if has_instant {
            lines.push("Over-Time Leech Amount:".into());
        } else if has_both {
            lines.push("Final Leech Amount:".into());
        }
        lines.push(format!("{combined} ^8({} base leech)", if has_both { "combined" } else { "effective" }));
        let is_scaled = scaled(lists, leech, own, &mut lines);
        if has_instant {
            if is_scaled {
                lines.push(format!("= {:.1}", own.over_time_whole));
            }
            lines.push(format!("x {:.2} ^8(non-instant portion)", 1.0 - own.instant_share));
        }
        lines.push(format!("= {:.1}", own.over_time));
    }
    if !has_instant {
        return lines;
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    let sums_hands = leech.shows_average && weapons == Weapons::Both;
    if sums_hands {
        let [main, off] = own.hand_averages.map(round);
        lines.extend([
            "Instant Leech Amount (both weapons hit):".into(),
            format!("{main} ^8(Main Hand average)"),
            format!("+ {off} ^8(Off Hand average)"),
            format!("= {}", round(own.average)),
            String::new(),
        ]);
    } else {
        lines.push("Instant Leech Amount (average instance):".into());
        if !leech.shows_average {
            lines.push("^8(uses average instance, not strongest active instance)".into());
        }
    }
    lines.push(format!("{} ^8({} base leech)", round(own.average), if sums_hands { "combined average" } else { "average" }));
    let is_scaled = scaled(lists, leech, own, &mut lines);
    if own.instant_share < 1.0 {
        if is_scaled {
            lines.push(format!("= {:.1}", own.instant / own.instant_share));
        }
        lines.push(format!("x {:.2} ^8(instant portion)", own.instant_share));
    }
    lines.push(format!("= {:.1}", own.instant));
    if later > 0.0 {
        lines.extend([
            String::new(),
            "Total:".into(),
            format!("{later:.1} ^8(over-time)"),
            format!("+ {:.1} ^8(instant)", own.instant),
            format!("= {:.1}", own.total),
        ]);
    }
    lines
}

fn rate(leech: &poe2::Leech, at: usize) -> Vec<String> {
    let own = &leech.resources[at];
    let single_use = leech.shows_average;
    let mut lines = Vec::new();
    if own.instant_rate > 0.0 {
        lines.push("Instant Leech Rate:".into());
        lines.push(format!("{:.1} ^8(instant leech per instance; {}% instant)", own.instant, round(own.instant_share * 100.0)));
        times(&mut lines, leech.hits_per_second, "hits per second");
        lines.push(format!("= {:.1} ^8per second", own.instant_rate));
    }
    if own.over_time_rate > 0.0 {
        if own.instant_rate > 0.0 {
            lines.push(String::new());
        }
        lines.push("Over-Time Leech Rate:".into());
        let what = if single_use { "over-time leech amount" } else { "active instance over-time amount" };
        lines.push(format!("{:.1} ^8({what})", own.over_time));
        lines.push(format!("/ {:.2}s ^8(leech duration)", own.duration));
        times(&mut lines, own.recovery, "recovery rate modifier");
        let active = own.instances;
        let uptime = if single_use { "chance to apply leech on use".into() } else { format!("uptime with {active:.2} active instances") };
        times(&mut lines, active.min(1.0), &uptime);
        lines.push(format!("= {:.1} ^8per second", own.over_time_rate));
    }
    if single_use && own.instant > 0.0 {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("^8({:.1} instant leech per use is not included in per-second rate)", own.instant));
    }
    if own.instant_rate > 0.0 && own.over_time_rate > 0.0 {
        lines.extend([
            String::new(),
            "Total Leech Rate:".into(),
            format!("{:.1} ^8(instant)", own.instant_rate),
            format!("+ {:.1} ^8(over-time)", own.over_time_rate),
            format!("= {:.1} ^8per second", own.rate),
        ]);
    }
    lines
}

fn on_hit(leech: &poe2::Leech, at: usize) -> Vec<String> {
    let own = &leech.resources[at];
    if own.on_hit_rate <= 0.0 {
        return Vec::new();
    }
    vec![
        format!("{:.1} ^8(gain per hit)", own.on_hit),
        format!("x {:.2} ^8(hits per second)", leech.hits_per_second),
        format!("= {:.1} ^8per second", own.on_hit_rate),
    ]
}

/// The leech and the gain on hit together.
fn gain(leech: &poe2::Leech, at: usize) -> Vec<String> {
    let own = &leech.resources[at];
    let mut lines = Vec::new();
    if leech.shows_average {
        let instant = own.instant.min(own.per_hit);
        let later = (own.per_hit - instant).max(0.0);
        let parts = [(instant, "instant leech"), (later, "over-time leech"), (own.on_hit, "gain on hit")];
        let parts: Vec<_> = parts.into_iter().filter(|(amount, _)| *amount > 0.0).collect();
        for &(amount, name) in &parts {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            match name {
                "instant leech" => lines.extend(["Instant Leech:".into(), format!("= {amount:.1}")]),
                "gain on hit" => lines.extend(["Gain on Hit:".into(), format!("= {amount:.1}")]),
                _ => {
                    let recovery = if own.recovery > 0.0 { own.recovery } else { 1.0 };
                    lines.extend(["Over-Time Leech:".into(), format!("{:.1} ^8(over-time leech amount)", amount / recovery)]);
                    times(&mut lines, own.recovery, "recovery rate modifier");
                    lines.push(format!("= {amount:.1}{}", if parts.len() == 1 { " ^8per hit" } else { "" }));
                }
            }
        }
        if parts.len() > 1 {
            lines.extend([String::new(), "Total Recovery per Hit:".into()]);
            lines.extend(parts.iter().enumerate().map(|(at, (amount, name))| {
                let sign = if at == 0 { "" } else { "+ " };
                format!("{sign}{amount:.1} ^8({name})")
            }));
            lines.push(format!("= {:.1} ^8per hit", own.per_hit + own.on_hit));
        }
        return lines;
    }
    if own.on_hit_rate <= 0.0 {
        return rate(leech, at);
    }
    if own.rate > 0.0 {
        lines.push("Leech Rate:".into());
        if own.instant_rate > 0.0 && own.over_time_rate > 0.0 {
            lines.push(format!("{:.1} ^8(instant leech)", own.instant_rate));
            lines.push(format!("+ {:.1} ^8(over-time leech)", own.over_time_rate));
        }
        lines.extend([format!("= {:.1} ^8per second", own.rate), String::new()]);
    }
    lines.push("Gain on Hit Rate:".into());
    lines.push(format!("{:.1} ^8(gain per hit)", own.on_hit));
    times(&mut lines, leech.hits_per_second, "hits per second");
    lines.push(format!("= {:.1} ^8per second", own.on_hit_rate));
    if own.rate > 0.0 {
        lines.extend([
            String::new(),
            "Total Recovery on Hit:".into(),
            format!("{:.1} ^8(leech)", own.rate),
            format!("+ {:.1} ^8(gain on hit)", own.on_hit_rate),
            format!("= {:.1} ^8per second", own.rate + own.on_hit_rate),
        ]);
    }
    lines
}
