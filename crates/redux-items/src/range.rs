use crate::data::ItemData;
use crate::number::{always_positive_round, floor_symmetric, round, round_symmetric, round_to, text, to_number};
use crate::pattern::{self, Match};
use crate::val::Val;

pub const NUMBER_RANGE: &str = "%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)";
pub const RANGE: &str = "%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)";

#[derive(Clone, Debug, PartialEq)]
pub enum Range {
    One(f64),
    Many(Vec<f64>),
}

impl Range {
    fn at(&self, index: usize) -> f64 {
        match self {
            Range::One(value) => *value,
            Range::Many(values) => values.get(index).copied().unwrap_or(0.5),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Range::One(value) => text(round_to(*value, 3)),
            Range::Many(values) => values.iter().map(|v| text(*v)).collect::<Vec<_>>().join(","),
        }
    }
}

fn num(text: &str) -> f64 {
    to_number(text).unwrap_or(0.0)
}

fn antonym(found: &Match) -> Option<String> {
    let (number, word) = (found.cap(0), found.cap(1));
    let other = match word {
        "increased" => "reduced",
        "reduced" => "increased",
        "more" => "less",
        "less" => "more",
        _ => return Some(format!("-{number} {word}")),
    };
    Some(format!("{number} {other}"))
}

fn scalar_applies(value: Option<f64>) -> bool {
    value.is_some_and(|v| v != 1.0)
}

fn format_value(value: f64, base_scalar: Option<f64>, value_scalar: Option<f64>, precision: f64, display: Option<i32>, if_required: bool) -> String {
    let mut value = round_symmetric(value * precision, 0);
    if let Some(scalar) = base_scalar.filter(|s| *s != 1.0) {
        value = always_positive_round(value * scalar, 0);
    }
    if let Some(scalar) = value_scalar.filter(|s| *s != 1.0) {
        value = floor_symmetric(value * scalar, 0);
    }
    value /= precision;
    match display {
        Some(places) => {
            let value = round_symmetric(value, places);
            if if_required {
                text(value)
            } else {
                format!("{value:.*}", places.max(0) as usize)
            }
        }
        None => text(round_symmetric(value, ((precision.log10() + 0.001).floor() as i32).min(2))),
    }
}

pub fn is_zero_value_line(line: &str) -> bool {
    pattern::is_match(line, "^%+?0%%? ")
        || (pattern::is_match(line, " %+?0%%? ") && !pattern::is_match(line, "0 to [1-9]") && !pattern::is_match(line, "0%% to %d+%%"))
        || pattern::is_match(line, " 0%-0 ")
        || pattern::is_match(line, " 0 to 0 ")
}

pub fn is_zero_display_line(data: &ItemData, line: &str) -> bool {
    if data.is_poe2() {
        return is_zero_value_line(line);
    }
    pattern::is_match(line, "^%+?0%%? ")
        || (pattern::is_match(line, " %+?0%%? ") && !pattern::is_match(line, "0 to [1-9]"))
        || pattern::is_match(line, " 0%-0 ")
        || pattern::is_match(line, " 0 to 0 ")
}

fn fill(line: &str, values: &[String], chosen: &[usize]) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut index = 0;
    for piece in line.split_inclusive('#') {
        let Some(head) = piece.strip_suffix('#') else {
            out.push_str(piece);
            break;
        };
        out.push_str(head);
        match values.get(index).filter(|_| chosen.contains(&index)) {
            Some(value) => out.push_str(value),
            None => out.push('#'),
        }
        index += 1;
    }
    out
}

fn combinations(data: &ItemData, start: usize, size: usize, chosen: &mut Vec<usize>, line: &str, values: &[String]) -> Option<String> {
    if chosen.len() == size {
        let filled = fill(line, values, chosen);
        return data.scaling.contains_key(&filled.replace("+#", "#")).then_some(filled);
    }
    for index in start..values.len() {
        chosen.push(index);
        if let Some(found) = combinations(data, index + 1, size, chosen, line, values) {
            return Some(found);
        }
        chosen.pop();
    }
    None
}

fn scalable_line(data: &ItemData, line: &str, values: &[String]) -> Option<(String, Vec<String>)> {
    for size in (0..=values.len()).rev() {
        let mut chosen = Vec::new();
        if let Some(found) = combinations(data, 0, size, &mut chosen, line, values) {
            let left = values.iter().enumerate().filter(|(i, _)| !chosen.contains(i)).map(|(_, v)| v.clone()).collect();
            return Some((found, left));
        }
    }
    None
}

pub fn apply_range(data: &ItemData, line: &str, range: &Range, value_scalar: Option<f64>, base_scalar: Option<f64>) -> String {
    let mut index = 0;
    let ranged = pattern::gsub_with(line, "([%+-]?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", |m| {
        let (sign, min, max) = (m.cap(0), num(m.cap(1)), num(m.cap(2)));
        let mut value = min + range.at(index) * (max - min);
        index += 1;
        if sign == "-" {
            value = -value;
        }
        let shown = text(value);
        Some(if sign == "+" && value > 0.0 { format!("+{shown}") } else { shown })
    });
    let ranged = pattern::gsub_with(&ranged, "%-(%d+%.?%d*%%) (%a+)", antonym);
    let mut values = Vec::new();
    let stripped = pattern::gsub_with(&ranged, "(%-?%d+%.?%d*)", |m| {
        values.push(m.cap(0).to_string());
        Some("#".into())
    });
    if let Some((mut found, mut left)) = scalable_line(data, &stripped, &values) {
        let scales = data.scaling.get(&found.replace("+#", "#"));
        for (scale, value) in scales.into_iter().flatten().zip(left.iter_mut()) {
            let precision = scale.precision.unwrap_or(1.0);
            let scaled = scale.scalable && (scalar_applies(base_scalar) || scalar_applies(value_scalar));
            let (base, by) = if scaled { (base_scalar, value_scalar) } else { (None, None) };
            *value = format_value(num(value), base, by, precision, scale.display, scale.if_required);
        }
        for value in &left {
            found = found.replacen('#', value, 1);
        }
        return found;
    }
    fallback_range(data, line, range, value_scalar, base_scalar)
}

fn fallback_range(data: &ItemData, line: &str, range: &Range, value_scalar: Option<f64>, base_scalar: Option<f64>) -> String {
    let mut same = true;
    let test = if line.contains('-') {
        let mut index = 0;
        let filled = pattern::gsub_with(line, "(%+?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", |m| {
            let (min, max) = (num(m.cap(1)), num(m.cap(2)));
            let exact = min + range.at(index) * (max - min);
            index += 1;
            let whole = (exact + 0.5).floor();
            same &= whole == exact;
            Some(format!("{}{}", if whole < 0.0 { "" } else { m.cap(0) }, text(whole)))
        });
        pattern::gsub_with(&filled, "%-(%d+%%) (%a+)", antonym).into_owned()
    } else {
        line.to_string()
    };
    if same && !scalar_applies(value_scalar) && !scalar_applies(base_scalar) {
        return test;
    }
    let mut precision = None;
    let parsed = data.parse(&test);
    if parsed.understood() {
        for m in parsed.mods.iter().flatten() {
            let inner = m.value.get("mod");
            let (name, kind, value) = match inner {
                Val::Table(_) => (inner.get("name").as_str().unwrap_or(""), inner.get("type").as_str().unwrap_or(""), inner.get("value")),
                _ => (&*m.name, &*m.kind, &m.value),
            };
            if matches!(value, Val::Num(_)) {
                precision = data.rest.get("highPrecisionMods").get(name).get(kind).as_num().or(precision);
            }
        }
    }
    if precision.is_none() && pattern::is_match(line, "(%d+%.%d*)") {
        precision = data.rest.get("defaultHighPrecision").as_num();
    }
    let power = 10f64.powf(precision.unwrap_or(0.0));
    let (mut count, mut index) = (0, 0);
    let filled = pattern::gsub_with(line, "(%+?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", |m| {
        let (min, max) = (num(m.cap(1)), num(m.cap(2)));
        let value = ((min + range.at(index) * (max - min)) * power + 0.5).floor() / power;
        index += 1;
        count += 1;
        Some(format!("{}{}", if value < 0.0 { "" } else { m.cap(0) }, text(value)))
    });
    let filled = pattern::gsub_with(&filled, "%-(%d+%%) (%a+)", antonym);
    if count == 0 && pattern::is_match(&filled, "(%d+%.?%d*)%%? ") {
        count = 1;
    }
    scale_first(&filled, value_scalar, base_scalar, count, precision)
}

fn scale_first(line: &str, value_scalar: Option<f64>, base_scalar: Option<f64>, count: usize, precision: Option<f64>) -> String {
    if !scalar_applies(value_scalar) && !scalar_applies(base_scalar) {
        return line.to_string();
    }
    let by = value_scalar.unwrap_or(1.0);
    let power = 10f64.powf(precision.unwrap_or(0.0));
    let scale = |found: &str| {
        let mut value = num(found);
        if let Some(base) = base_scalar {
            value = round(value * base * power) / power;
        }
        let nudge = if precision.is_some() { 0.0 } else { 0.001 };
        text((value * by * power + nudge).floor() / power)
    };
    let mut done = 0;
    let pattern = if precision.is_some() { "(%d+%.?%d*)" } else { "(%d+)([^%.])" };
    pattern::gsub_with(line, pattern, |m| {
        done += 1;
        (done <= count).then(|| format!("{}{}", scale(m.cap(0)), m.cap(1)))
    })
    .into_owned()
}

pub fn roll_range(value: f64, min: f64, max: f64) -> f64 {
    if max > min {
        round_to((value - min) / (max - min), 6)
    } else {
        0.5
    }
}

pub fn count_ranges(line: &str) -> usize {
    pattern::gmatch(line, RANGE).len()
}

pub fn line_ranges(lines: &[String], range: &Range) -> Vec<Range> {
    let mut at = 0;
    lines
        .iter()
        .map(|line| {
            let count = count_ranges(line);
            let out = match range {
                Range::One(_) => range.clone(),
                Range::Many(values) => Range::Many(values.iter().skip(at).take(count).copied().collect()),
            };
            at += count;
            out
        })
        .collect()
}

pub fn shown_line(data: &ItemData, line: &str) -> Option<()> {
    (!is_zero_display_line(data, line)).then_some(())
}
