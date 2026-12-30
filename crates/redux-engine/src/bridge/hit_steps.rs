use redux_core::Game;
use redux_mods::{EnemySteps, HitSteps, TypeSteps};
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::defence_steps::{whole, DAMAGE_TYPES};
use super::steps::{ends_at, general, lua_number, times};

const PHYSICAL: usize = 0;
const CHAOS: usize = 4;

struct Hit<'a> {
    game: Game,
    parts: &'a HitSteps,
}

/// A damage type's hit on its way to the enemy, as its lowest and highest roll.
struct Rolled {
    rows: Vec<Value>,
    total: [f64; 2],
}

fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn is_elemental(ty: usize) -> bool {
    ty != PHYSICAL && ty != CHAOS
}

fn is_nothing(range: [f64; 2]) -> bool {
    range == [0.0; 2]
}

fn range(ends: [f64; 2]) -> String {
    format!("{} to {}", whole(ends[0]), whole(ends[1]))
}

fn precise(ends: [f64; 2]) -> String {
    format!("{} to {}", lua_number(ends[0]), lua_number(ends[1]))
}

fn scaled_text(multiplier: f64) -> Option<String> {
    (multiplier != 1.0).then(|| format!("x {}", lua_number(multiplier)))
}

fn type_index(name: &str) -> Option<usize> {
    DAMAGE_TYPES.iter().position(|ty| *ty == name)
}

fn hit<'a>(lists: &'a Lists, hand: Option<&str>) -> Option<Hit<'a>> {
    let parts = lists.actor.hit_steps(hand)?;
    Some(Hit { game: lists.base.game, parts })
}

pub(super) fn hit_steps(lists: &Lists, hand: Option<&str>, name: &str) -> Option<Vec<String>> {
    let hit = hit(lists, hand)?;
    if lists.of_minion && hit.is_poe2() && hit.parts.from_weapon && [hit.parts.base_multiplier, hit.parts.added_multiplier] != [1.0; 2] {
        return None;
    }
    let of_hand = |name: String| lists.actor.get(&hand.map_or_else(|| name.clone(), |hand| format!("{hand}.{name}")));
    match name.strip_suffix("EffMult") {
        Some(ty) => {
            let at = type_index(ty)?;
            hit.effect_lines(at, of_hand(format!("{ty}EffMult"))?)
        }
        None => {
            let at = type_index(name)?;
            hit.damage_lines(at, [of_hand(format!("{name}Min"))?, of_hand(format!("{name}Max"))?])
        }
    }
}

pub(super) fn hit_rows(lists: &Lists, hand: Option<&str>, name: &str) -> Option<Vec<Value>> {
    hit_steps(lists, hand, name)?;
    let hit = hit(lists, hand)?;
    let at = type_index(name)?;
    (hit.parts.types[at].dealt && !hit.parts.unscalable).then(|| hit.rolled(at).rows)
}

/// How lucky and unlucky damage rolls lead to the average hit.
pub(super) fn luck_lines(lists: &Lists, hand: Option<&str>) -> Option<Vec<String>> {
    let hit = hit(lists, hand)?;
    let of_hand = |name: &str| lists.actor.get(&hand.map_or_else(|| name.to_string(), |hand| format!("{hand}.{name}")));
    let [normal, crits] = [["TotalMin", "TotalMax", "StepHitAverage"], ["StepCritMin", "StepCritMax", "StepCritAverage"]].map(|names| names.map(of_hand));
    let line = |[low, high, average]: [Option<f64>; 3], extra: f64, kind: &str| {
        let (low, high, average) = (whole(low?), whole(high?), average?);
        let rolls = extra.abs() + 2.0;
        let (all, others) = (whole(rolls), whole(rolls - 1.0));
        Some(if extra < 0.0 {
            format!("({others}/{all}) x {low} + (1/{all}) x {high} = {average:.1} ^8(average from {kind})")
        } else {
            format!("(1/{all}) x {low} + ({others}/{all}) x {high} = {average:.1} ^8(average from {kind})")
        })
    };
    let (parts, mut lines) = (hit.parts, Vec::new());
    let [of_normal, of_crits] = if hit.is_poe2() { [1.0; 2] } else { parts.extra_rolls };
    let (normal_shown, crits_shown) = if hit.is_poe2() {
        (parts.lucky_hits, parts.lucky_hits || parts.lucky_crits)
    } else {
        (of_normal != 0.0, of_normal > 0.0 || of_crits > 0.0 || parts.lucky_crits)
    };
    if normal_shown {
        lines.push(line(normal, of_normal, "non-crits")?);
    }
    if crits_shown {
        lines.extend([line(crits, of_crits.abs(), "crits")?, String::new()]);
    } else if of_normal < 0.0 && !parts.lucky_crits {
        lines.extend([line(crits, of_normal, "crits")?, String::new()]);
    }
    Some(lines)
}

impl Hit<'_> {
    fn of(&self, at: usize) -> &TypeSteps {
        &self.parts.types[at]
    }

    fn is_poe2(&self) -> bool {
        self.game == Game::Poe2
    }

    fn base(&self, at: usize) -> [f64; 2] {
        let own = self.of(at);
        [0, 1].map(|end| own.source[end] * self.parts.base_multiplier + own.added[end] * self.parts.added_multiplier + own.unlisted)
    }

    fn arriving(&self, at: usize, shares: &[[f64; 5]; 5], from: impl Fn(usize) -> [f64; 2]) -> [f64; 2] {
        let mut sum = [0.0; 2];
        for (source, row) in shares.iter().enumerate() {
            let ends = from(source);
            [0, 1].into_iter().for_each(|end| sum[end] += ends[end] * row[at]);
        }
        sum
    }

    fn converted(&self, at: usize) -> [f64; 2] {
        self.arriving(at, &self.parts.convert, |from| self.base(from))
    }

    fn after_conversion(&self, at: usize) -> [f64; 2] {
        let (own, converted) = (self.base(at), self.converted(at));
        [0, 1].map(|end| own[end] * self.parts.keep[at] + converted[end])
    }

    fn gained(&self, at: usize) -> [f64; 2] {
        self.arriving(at, &self.parts.gain, |from| self.after_conversion(from))
    }

    fn summed(&self, at: usize) -> [f64; 2] {
        let (own, gained) = (self.after_conversion(at), self.gained(at));
        [0, 1].map(|end| own[end] + gained[end])
    }

    /// What applies to damage that has been each of the marked types.
    fn scaling(&self, tags: [bool; 5]) -> (f64, f64) {
        let (mut increased, mut more) = self.parts.general;
        if (0..5).any(|at| tags[at] && is_elemental(at)) {
            increased += self.parts.elemental.0;
            more *= self.parts.elemental.1;
        }
        for at in (0..5).filter(|at| tags[*at]) {
            increased += self.of(at).increased;
            more *= self.of(at).more;
        }
        (1.0 + increased / 100.0, more)
    }

    fn rolled(&self, at: usize) -> Rolled {
        let mut rows = Vec::new();
        let total = if self.is_poe2() { self.mixed(at, &mut rows) } else { self.followed(at, [false; 5], None, &mut rows) };
        Rolled { rows, total }
    }

    fn mixed(&self, at: usize, rows: &mut Vec<Value>) -> [f64; 2] {
        let summed = self.summed(at);
        if is_nothing(summed) {
            return [0.0; 2];
        }
        let mut tags = [false; 5];
        tags[at] = true;
        let (increased, more) = self.scaling(tags);
        let more = more.max(0.0);
        let mut row = json!({
            "source": DAMAGE_TYPES[at],
            "base": precise(summed),
            "total": precise(summed.map(|end| round(end * increased * more))),
            "convSrc": "false",
        });
        row["inc"] = json!(scaled_text(increased).unwrap_or_else(|| "false".into()));
        row["more"] = json!(scaled_text(more).unwrap_or_else(|| "false".into()));
        rows.push(row);
        [0, 1].map(|end| round(summed[end] * increased * more * self.of(at).own_more[end]))
    }

    /// PoE1 damage keeps the modifiers of every type it was on its way to `at`.
    fn followed(&self, at: usize, tags: [bool; 5], to: Option<usize>, rows: &mut Vec<Value>) -> [f64; 2] {
        let mut tags = tags;
        tags[at] = true;
        let mut added = [0.0; 2];
        for from in 0..at {
            let share = self.parts.convert[from][at] + self.parts.gain[from][at];
            if share > 0.0 {
                let ends = self.followed(from, tags, Some(at), rows);
                [0, 1].into_iter().for_each(|end| added[end] += ends[end] * share);
            }
        }
        let base = self.base(at);
        let from_others = (!is_nothing(added)).then(|| precise(added.map(round)));
        let share = |shares: &[[f64; 5]; 5]| to.map(|to| (shares[at][to] * 100.0, DAMAGE_TYPES[to]));
        let bare = is_nothing(base);
        let text = |shown: Option<(f64, &str)>, joined: &str| {
            shown.filter(|(percent, _)| bare || *percent > 0.0).map(|(percent, to)| format!("{}% {joined} {to}", whole(percent)))
        };
        let (converts, gains) = (text(share(&self.parts.convert), "to"), text(share(&self.parts.gain), "gained as"));
        let finish = |ends: [f64; 2]| if to.is_some() { ends } else { ends.map(round) };
        if bare {
            if let Some(from_others) = from_others {
                let row = [("convSrc", Some(from_others.clone())), ("total", Some(from_others)), ("convDst", converts), ("gainDst", gains)];
                rows.push(shown_row(at, row));
            }
            return finish(added);
        }
        let (increased, more) = self.scaling(tags);
        let own = base.map(|end| end * increased * more);
        let optional = |text: Option<String>| Some(text.unwrap_or_else(|| "false".into()));
        rows.push(shown_row(at, [
            ("base", Some(precise(base))),
            ("inc", optional(scaled_text(increased))),
            ("more", optional(scaled_text(more))),
            ("convSrc", optional(from_others)),
            ("total", Some(precise([0, 1].map(|end| round(own[end] + added[end]))))),
            ("convDst", if to.is_some() { optional(converts) } else { None }),
            ("gainDst", if to.is_some() { optional(gains) } else { None }),
        ]));
        finish([0, 1].map(|end| (own[end] * self.parts.any_more[end] + added[end]) * self.of(at).own_more[end]))
    }

    fn base_lines(&self, at: usize) -> Vec<String> {
        let (own, base, parts) = (self.of(at), self.base(at), self.parts);
        let keep = parts.keep[at];
        let origin = if parts.from_weapon { "weapon" } else { "skill" };
        let mut lines = Vec::new();
        let [has_source, has_added] = [own.source, own.added].map(|ends| !is_nothing(ends));
        if !self.is_poe2() {
            if base[0] == 0.0 || base[1] == 0.0 {
                return lines;
            }
            lines.push("Base damage:".into());
            if has_source {
                lines.push(format!("{} ^8(base damage from {origin})", range(own.source)));
                times(&mut lines, parts.base_multiplier, "base damage multiplier");
            }
            if has_added {
                lines.push(format!("{}{} ^8(added damage)", if has_source { "+ " } else { "" }, range(own.added)));
                times(&mut lines, parts.added_multiplier, "damage effectiveness");
            }
            lines.push(format!("= {:.1} to {:.1}", base[0], base[1]));
            return lines;
        }
        lines.push("Base damage:".into());
        if !is_nothing(base) {
            if has_source {
                lines.push(format!("{} ^8(damage from {origin})", range(own.source)));
            }
            if has_added {
                lines.push(format!("{} ^8(added damage)", range(own.added)));
            }
            times(&mut lines, parts.base_multiplier, "base damage multiplier");
            lines.extend(self.converted_away(keep));
        }
        for (ends, from) in [(self.converted(at), "converted"), (self.gained(at), "gained")] {
            if !is_nothing(ends) {
                lines.push(format!("+ {} ^8(damage {from} from other damage types)", range(ends.map(round))));
            }
        }
        let summed = self.summed(at);
        lines.push(format!("= {:.1} to {:.1}", summed[0], summed[1]));
        lines
    }

    fn converted_away(&self, keep: f64) -> Option<String> {
        (keep != 1.0).then(|| format!("x {} ^8({}% converted to other damage types)", general(keep), general((1.0 - keep) * 100.0)))
    }

    /// The lines for lucky damage rolls, and the multiplier they add up to.
    fn doubled(&self, lines: &mut Vec<String>) -> f64 {
        let (double, triple) = (self.parts.double_chance, self.parts.triple_chance);
        let [twice, thrice] = [double / 100.0, 2.0 * triple / 100.0];
        let total = 1.0 + twice + thrice;
        let reason = match (double != 0.0, triple != 0.0) {
            (true, true) => format!(
                "1 + {twice:.2} + {thrice:.2} multiplier from {double:.1}% chance to deal double damage and {}% chance to deal triple damage",
                whole(triple)
            ),
            (true, false) => format!("multiplier from {}% chance to deal double damage", whole(double)),
            (false, true) => format!("multiplier from {}% chance to deal triple damage", whole(triple)),
            (false, false) => return 1.0,
        };
        lines.push(format!("x {total:.2} ^8({reason})"));
        total
    }

    fn damage_lines(&self, at: usize, expected: [f64; 2]) -> Option<Vec<String>> {
        let (own, parts) = (self.of(at), self.parts);
        if !own.dealt {
            return Some(vec![format!("You can't deal {} damage", DAMAGE_TYPES[at])]);
        }
        let mut lines = Vec::new();
        let mut ends = expected;
        if parts.unscalable {
            let effect = self.effect(at);
            ends = expected.map(|end| end / effect);
            lines.push(format!("{} to {} ^8(unscalable hit damage)", general(ends[0]), general(ends[1])));
        } else {
            lines = self.base_lines(at);
            let rolled = self.rolled(at).total;
            lines.push("Hit damage:".into());
            lines.push(format!("{} ^8(total damage)", range(rolled)));
            let mut multiplier = 1.0;
            if !self.is_poe2() {
                lines.extend(self.converted_away(parts.keep[at]));
                multiplier *= parts.keep[at];
            }
            multiplier *= self.doubled(&mut lines);
            let effects = [
                (parts.ruthless, "ruthless blow"),
                (parts.fist_of_war, "fist of war"),
                (parts.ancestral_boost, parts.ancestral_boost_source),
                (parts.warcry, "aggregated warcry exerted"),
            ];
            for (effect, reason) in effects {
                times(&mut lines, effect, &format!("{reason} effect modifier"));
                multiplier *= effect;
            }
            for end in [0, 1] {
                ends[end] = rolled[end] * multiplier;
            }
        }
        if !is_nothing(ends) {
            let effect = self.effect(at);
            [0, 1].into_iter().try_for_each(|end| ends_at(ends[end] * effect, expected[end]))?;
            if self.shows_effect(at, effect) {
                lines.push(format!("x {effect:.3} ^8(effective DPS modifier)"));
            }
        }
        lines.push(format!("= {}", range(expected)));
        if own.average > 0.0 {
            let all: f64 = parts.types.iter().map(|ty| ty.average).sum();
            lines.push(format!("Portion of total damage: {}%", whole(own.average / all * 100.0)));
        }
        Some(lines)
    }

    fn effect(&self, at: usize) -> f64 {
        let enemy = &self.of(at).enemy;
        let met = if self.resists(at) { 1.0 - self.effective_resist(at) / 100.0 } else { 1.0 };
        (1.0 + enemy.taken_increased / 100.0) * enemy.taken_more * met
    }

    fn resists(&self, at: usize) -> bool {
        let enemy = &self.of(at).enemy;
        enemy.cannot_penetrate || enemy.counted > 0.0
    }

    fn met_resist(&self, enemy: &EnemySteps, resist: f64) -> f64 {
        if enemy.cannot_penetrate {
            resist
        } else if !self.is_poe2() {
            resist - enemy.penetration
        } else if enemy.ignores_positive && resist >= 0.0 {
            0.0
        } else if resist > enemy.least_penetrated {
            (resist - enemy.penetration).max(enemy.least_penetrated)
        } else {
            resist
        }
    }

    fn effective_resist(&self, at: usize) -> f64 {
        let enemy = &self.of(at).enemy;
        if at == PHYSICAL {
            return enemy.resist;
        }
        let (normal, inverted) = (self.met_resist(enemy, enemy.resist), self.met_resist(enemy, -enemy.resist));
        let counted = if enemy.cannot_penetrate { 1.0 } else { enemy.counted };
        (normal * (1.0 - enemy.inverted) + inverted * enemy.inverted) * counted
    }

    fn shows_effect(&self, at: usize, effect: f64) -> bool {
        let enemy = &self.of(at).enemy;
        let is_poe2 = self.is_poe2();
        effect != 1.0
            || enemy.resisted_as != at
            || self.of(enemy.resisted_as).enemy.equals_yours
            || enemy.inverted > 0.0
            || (is_poe2 && at != PHYSICAL && (enemy.penetration != 0.0 || self.met_resist(enemy, enemy.resist) != enemy.resist))
    }

    fn effect_lines(&self, at: usize, expected: f64) -> Option<Vec<String>> {
        let enemy = &self.of(at).enemy;
        let effect = self.effect(at);
        ends_at(effect, expected)?;
        if !self.shows_effect(at, effect) {
            return None;
        }
        let ignored = self.is_poe2() && !enemy.cannot_penetrate && enemy.ignores_positive && enemy.resist >= 0.0 && enemy.inverted == 0.0;
        let penetration = if enemy.cannot_penetrate || ignored || at == PHYSICAL { 0.0 } else { enemy.penetration };
        let counts = self.resists(at) && !ignored;
        let form = if at == PHYSICAL { "physical damage reduction" } else { "resistance" };
        let resist = enemy.resist;
        let mut lines = Vec::new();
        if self.of(enemy.resisted_as).enemy.equals_yours {
            lines.push(format!("Enemy {form}: {}% ^8(Your {} Resistance)", whole(resist), DAMAGE_TYPES[enemy.resisted_as]));
        } else if enemy.resisted_as != at {
            lines.push(format!("Enemy {form}: {}% ^8({})", whole(resist), DAMAGE_TYPES[enemy.resisted_as]));
        } else if resist != 0.0 {
            lines.push(format!("Enemy {form}: {}%", whole(resist)));
        }
        if enemy.inverted > 0.0 && counts {
            let (normal, inverted) = (self.met_resist(enemy, resist), self.met_resist(enemy, -resist));
            lines.push("Effective resistance:".into());
            lines.push(format!("{}% ^8(non-inverted hit after penetration)", general(normal)));
            lines.push(format!("{}% ^8(inverted hit after penetration)", general(inverted)));
            lines.push(format!(
                "= {}% ^8(weighted average from {:.0}% inversion chance)",
                general(self.effective_resist(at)),
                enemy.inverted * 100.0
            ));
        } else if penetration != 0.0 || !counts {
            lines.push("Effective resistance:".into());
            lines.push(format!("{}% ^8(resistance)", whole(resist)));
            if penetration < 0.0 {
                lines.push(format!("+ {}% ^8(penetration)", whole(-penetration)));
            } else if penetration == f64::INFINITY {
                lines.push("- infinite ^8(penetration)".into());
            } else if penetration > 0.0 {
                lines.push(format!("- {}% ^8(penetration)", whole(penetration)));
            }
            let least = enemy.least_penetrated;
            if !counts {
                lines.push("x 0% ^8(resistance ignored)".into());
            }
            lines.push(if !counts {
                "= 0%".into()
            } else if self.is_poe2() && resist <= least {
                format!("= {}% ^8(negative resistance unaffected by penetration)", whole(resist))
            } else if self.is_poe2() && resist - penetration < least {
                format!("= {}% ^8(penetration cannot bring resistances below {}%)", whole(least), whole(least))
            } else {
                format!("= {}%", whole(resist - penetration))
            });
        }
        lines.push("Effective DPS modifier:".into());
        if counts {
            times(&mut lines, 1.0 - self.effective_resist(at) / 100.0, form);
            times(&mut lines, 1.0 + enemy.taken_increased / 100.0, "increased/reduced damage taken");
            times(&mut lines, enemy.taken_more, "more/less damage taken");
            lines.push(format!("= {effect:.3}"));
        } else {
            lines.push(format!("= {effect:.3} ^8(increased/reduced damage taken)"));
        }
        Some(lines)
    }
}

fn shown_row<const N: usize>(at: usize, texts: [(&str, Option<String>); N]) -> Value {
    let mut row = json!({ "source": DAMAGE_TYPES[at] });
    for (column, text) in texts {
        if let Some(text) = text {
            row[column] = json!(text);
        }
    }
    row
}
