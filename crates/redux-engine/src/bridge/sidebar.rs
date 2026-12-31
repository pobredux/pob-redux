use redux_core::{Game, Result};
use serde_json::{json, Value};

use super::number_text::{push_grouped, Separators, SEPARATORS};
use super::reservation_rows::reserved_spirit;
use super::Handler;
use crate::derived::Shown;
use crate::{Outputs, ReduxEngine};

pub const METHODS: &[(&str, Handler)] = &[("get_sidebar", Handler::Overlay(get_sidebar)), ("get_stats", Handler::Overlay(get_stats))];

const NEGATIVE: &str = "^xDD0022";

fn get_stats(engine: &ReduxEngine, _params: &Value, mut answer: Value) -> Result<Value> {
    let numbers = Numbers::of(engine)?;
    if let Some(stats) = answer["stats"].as_object_mut() {
        for (name, value) in stats.iter_mut().filter(|(_, value)| value.is_number()) {
            let native = match name.strip_prefix("Minion.") {
                Some(name) => numbers.get(true, name),
                None => numbers.get(false, name),
            };
            if let Some(native) = native {
                *value = json!(native);
            }
        }
    }
    Ok(answer)
}

fn get_sidebar(engine: &ReduxEngine, _params: &Value, mut answer: Value) -> Result<Value> {
    let numbers = Numbers::of(engine)?;
    if let Some(rows) = answer["rows"].as_array_mut() {
        overlay_rows(rows, &numbers);
    }
    Ok(answer)
}

struct Numbers {
    outputs: Outputs,
    shown: Option<Shown>,
}

impl Numbers {
    fn of(engine: &ReduxEngine) -> Result<Self> {
        let mut shown = engine.sidebar_numbers().ok();
        if let Some(shown) = shown.as_mut().filter(|_| engine.game() == Game::Poe2) {
            let (build, view) = (engine.current_build()?, engine.sidebar_view()?);
            if let Some(reserved) = reserved_spirit(engine, &build, &view) {
                shown.add_spirit(view.out.spirit, reserved);
            }
        }
        Ok(Self { outputs: engine.outputs()?, shown })
    }

    fn get(&self, of_minion: bool, name: &str) -> Option<f64> {
        let actor = if of_minion { self.outputs.minion.as_ref() } else { Some(&self.outputs.player) };
        let own = actor.and_then(|actor| actor.get(name));
        own.or_else(|| self.shown.as_ref()?.number(of_minion, name)).filter(|value| value.is_finite())
    }
}

fn overlay_rows(rows: &mut [Value], numbers: &Numbers) {
    let style = rows
        .iter()
        .filter_map(|row| {
            let (text, value) = (row["rhs"].as_str()?, row["value"].as_f64()?);
            (value.abs() >= 1000.0).then(|| Shape::of(text, value))?
        })
        .map(|shape| shape.separators)
        .next();
    for row in rows {
        let (Some(stat), Some(text), Some(value)) = (row["stat"].as_str(), row["rhs"].as_str(), row["value"].as_f64()) else { continue };
        let Some(native) = numbers.get(row["actor"] == "minion", stat) else { continue };
        let Some(mut shape) = Shape::of(text, value) else { continue };
        shape.separators = style.unwrap_or(shape.separators);
        let text = shape.write(native);
        row["rhs"] = json!(text);
        row["value"] = json!(native);
        row["native"] = json!(true);
    }
}

const SCALES: &[(f64, f64)] = &[(1.0, 0.0), (100.0, 0.0), (100.0, -100.0)];

/// How PoB wrote a number, found by writing the same number until the text matches.
#[derive(Debug)]
struct Shape<'a> {
    colour: &'a str,
    plus: bool,
    decimals: usize,
    /// "%d" drops the fraction, "%.0f" rounds it.
    drops_fraction: bool,
    scale: (f64, f64),
    separators: Separators,
    suffix: &'a str,
}

impl<'a> Shape<'a> {
    fn of(text: &'a str, value: f64) -> Option<Self> {
        let colour_len = match text.as_bytes() {
            [b'^', b'x', ..] => 8,
            [b'^', _, ..] => 2,
            _ => 0,
        };
        let (colour, rest) = text.split_at_checked(colour_len)?;
        let first = rest.find(|c: char| c.is_ascii_digit())?;
        let number_end = rest
            .char_indices()
            .skip_while(|&(at, _)| at < first)
            .find(|&(at, c)| !c.is_ascii_digit() && !rest[at + c.len_utf8()..].starts_with(|next: char| next.is_ascii_digit()))
            .map_or(rest.len(), |(at, _)| at);
        let (number, suffix) = rest.split_at(number_end);
        for &separators in SEPARATORS {
            let decimals = number.rsplit_once(separators.1).map_or(0, |(_, fraction)| fraction.len());
            for (&scale, drops_fraction) in SCALES.iter().flat_map(|scale| [(scale, decimals == 0), (scale, false)]) {
                let shape = Shape { colour, plus: number.starts_with('+'), decimals, drops_fraction, scale, separators, suffix };
                if shape.number(value) == number {
                    return Some(shape);
                }
            }
        }
        None
    }

    fn number(&self, value: f64) -> String {
        let shown = value * self.scale.0 + self.scale.1;
        let shown = if self.drops_fraction { shown.trunc() } else { shown };
        let digits = format!("{:.*}", self.decimals, shown.abs());
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let mut out = String::new();
        if shown < 0.0 {
            out.push('-');
        } else if self.plus {
            out.push('+');
        }
        push_grouped(&mut out, whole, self.separators.0);
        if !fraction.is_empty() {
            out.push_str(self.separators.1);
            out.push_str(fraction);
        }
        out
    }

    fn write(&self, value: f64) -> String {
        let colour = match (value < 0.0, self.colour == NEGATIVE) {
            (true, false) => NEGATIVE,
            (false, true) if value > 0.0 => "^7",
            _ => self.colour,
        };
        format!("{colour}{}{}", self.number(value), self.suffix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite(text: &str, from: f64, to: f64) -> Option<String> {
        Some(Shape::of(text, from)?.write(to))
    }

    #[test]
    fn keeps_the_way_pob_wrote_a_number() {
        assert_eq!(rewrite("^712,345.6", 12345.6, 987.04).as_deref(), Some("^7987.0"));
        assert_eq!(rewrite("^775%^x808080 (+12%)", 75.0, 76.0).as_deref(), Some("^776%^x808080 (+12%)"));
        assert_eq!(rewrite("^712.50%", 0.125, 0.2).as_deref(), Some("^720.00%"));
        assert_eq!(rewrite("^7+25%", 1.25, 1.5).as_deref(), Some("^7+50%"));
        assert_eq!(rewrite("^7-5%", -5.0, 5.0).as_deref(), Some("^75%"));
        assert_eq!(rewrite("^70.35s", 0.35, 1.0).as_deref(), Some("^71.00s"));
        assert_eq!(rewrite("^71,679", 1678.68, 987.6).as_deref(), Some("^7988"));
        assert_eq!(rewrite("^712.345,6", 12345.6, 23456.7).as_deref(), Some("^723.456,7"));
    }

    #[test]
    fn leaves_text_it_cannot_place() {
        assert_eq!(rewrite("^7Immune", 12.0, 13.0), None);
        assert_eq!(rewrite("^7999", 12.0, 13.0), None);
    }
}
