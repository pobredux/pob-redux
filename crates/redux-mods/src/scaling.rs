use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

const PER_SECOND: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ValueScale {
    scalable: bool,
    precision: f64,
    decimals: i32,
}

#[derive(Clone, Debug, Default)]
pub struct LineScaler {
    lines: FxHashMap<Box<str>, SmallVec<[ValueScale; 2]>>,
}

/// How the game rolls and shows each number of a modifier line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LineNumbers {
    pub line: String,
    pub numbers: Vec<(bool, Vec<String>)>,
}

impl LineNumbers {
    pub fn read_pob(src: &str) -> Vec<Self> {
        let number = |entry: &str| {
            let formats = entry.split('"').skip(1).step_by(2).map(str::to_string).collect();
            (entry.starts_with("true"), formats)
        };
        let rows = src.lines().filter_map(|line| {
            let (key, values) = line.trim().strip_prefix("[\"")?.split_once("\"] = ")?;
            Some(Self { line: key.replace("\\n", " "), numbers: values.split("isScalable = ").skip(1).map(number).collect() })
        });
        rows.collect()
    }
}

impl LineScaler {
    pub fn from_lua(src: &str) -> Self {
        Self::new(&LineNumbers::read_pob(src))
    }

    pub fn new(rows: &[LineNumbers]) -> Self {
        let scales = |row: &LineNumbers| row.numbers.iter().map(|(scalable, formats)| value_scale(*scalable, formats)).collect();
        Self { lines: rows.iter().map(|row| (row.line.as_str().into(), scales(row))).collect() }
    }

    pub fn scale(&self, line: &str, scalar: f64) -> String {
        self.scale_rolled(line, 1.0, scalar)
    }

    pub fn scale_rolled(&self, line: &str, roll: f64, scalar: f64) -> String {
        if let Some(scaled) = self.listed(line, |scale, value| scale.scalable.then(|| scale.apply(value, roll, scalar))) {
            return scaled;
        }
        let precision = if line.contains('.') { 10.0 } else { 1.0 };
        rewrite(line, &number_spans(line), |i, value| {
            (i == 0).then(|| {
                let value = if roll == 1.0 { value } else { (value * roll * precision).round() / precision };
                ((value * scalar * precision + 0.001).floor() / precision).to_string()
            })
        })
    }

    pub fn round_roll(&self, line: &str) -> Option<String> {
        self.listed(line, |scale, value| Some(scale.apply(value, 1.0, 1.0)))
    }

    fn listed(&self, line: &str, new_value: impl Fn(&ValueScale, f64) -> Option<String>) -> Option<String> {
        let numbers = number_spans(line);
        let count = numbers.len().min(6);
        let mut masks: Vec<u32> = (0..1u32 << count).collect();
        masks.sort_by_key(|mask| std::cmp::Reverse(mask.count_ones()));
        for literal in masks {
            let open = |i: usize| i >= count || literal & (1 << i) == 0;
            let key = rewrite(line, &numbers, |i, _| open(i).then(|| "#".to_string())).replace("+#", "#");
            let Some(scales) = self.lines.get(key.as_str()) else {
                continue;
            };
            let mut scales = scales.iter();
            return Some(rewrite(line, &numbers, |i, value| new_value(scales.next_if_open(open(i))?, value)));
        }
        None
    }
}

trait NextIfOpen<'a> {
    fn next_if_open(&mut self, open: bool) -> Option<&'a ValueScale>;
}

impl<'a, I: Iterator<Item = &'a ValueScale>> NextIfOpen<'a> for I {
    fn next_if_open(&mut self, open: bool) -> Option<&'a ValueScale> {
        if open { self.next() } else { None }
    }
}

impl ValueScale {
    fn apply(self, value: f64, roll: f64, scalar: f64) -> String {
        let steps = (value * self.precision).round();
        let steps = if roll == 1.0 { steps } else { (steps * roll).round() };
        let scaled = (steps * scalar).trunc() / self.precision;
        let power = 10f64.powi(self.decimals);
        ((scaled * power).round() / power).to_string()
    }
}

fn value_scale(scalable: bool, formats: &[String]) -> ValueScale {
    let mut precision = 1.0;
    let mut shown = None;
    for format in formats.iter().map(String::as_str) {
        let base = match format {
            f if f.starts_with("per_minute_to_per_second") => PER_SECOND,
            f if f.starts_with("milliseconds_to_seconds") || f == "divide_by_one_thousand" => 1000.0,
            f if f.starts_with("divide_by_one_hundred") => 100.0,
            f if f.starts_with("divide_by_ten_thousand") => 10_000.0,
            f if f.starts_with("divide_by_ten") => 10.0,
            "locations_to_metres" | "deciseconds_to_seconds" | "divide_by_twenty_then_double_0dp" => 10.0,
            "divide_by_two_0dp" => 2.0,
            "divide_by_three" => 3.0,
            "divide_by_four" => 4.0,
            "divide_by_five" => 5.0,
            "divide_by_six" => 6.0,
            "divide_by_twelve" => 12.0,
            "divide_by_fifteen_0dp" => 15.0,
            "divide_by_twenty" => 20.0,
            _ => continue,
        };
        precision = base;
        shown = ["_0dp", "_1dp", "_2dp"].iter().position(|dp| format.contains(dp)).map(|dp| dp as i32);
        if format == "locations_to_metres" {
            shown = Some(1);
        }
    }
    let decimals = shown.unwrap_or_else(|| ((precision.log10() + 0.001).floor() as i32).min(2));
    ValueScale { scalable, precision, decimals }
}

fn number_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut spans = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let start = at + usize::from(bytes[at] == b'-');
        let mut end = digits(start);
        if end == start {
            at += 1;
            continue;
        }
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        spans.push((at, end));
        at = end;
    }
    spans
}

fn rewrite(line: &str, spans: &[(usize, usize)], mut with: impl FnMut(usize, f64) -> Option<String>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut done = 0;
    for (i, &(start, end)) in spans.iter().enumerate() {
        out.push_str(&line[done..start]);
        let number = &line[start..end];
        match with(i, number.parse().unwrap_or(0.0)) {
            Some(new) => out.push_str(&new),
            None => out.push_str(number),
        }
        done = end;
    }
    out.push_str(&line[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::LineScaler;

    #[test]
    fn scales_only_what_the_game_scales() {
        let scaler = LineScaler::from_lua(
            "\t[\"# to Level of all Minion Skills\"] = { { isScalable = true } },\n\
             \t[\"#% increased Damage per 10 Strength\"] = { { isScalable = true } },\n\
             \t[\"#% increased Damage while on Low Life\"] = { { isScalable = false } },\n\
             \t[\"Regenerate # Life per second\"] = { { isScalable = true, formats = { \"per_minute_to_per_second\" } } },",
        );
        assert_eq!(scaler.scale("+3 to Level of all Minion Skills", 1.34), "+4 to Level of all Minion Skills");
        assert_eq!(scaler.scale("7% increased Damage per 10 Strength", 1.2), "8% increased Damage per 10 Strength");
        assert_eq!(scaler.scale("7% increased Damage while on Low Life", 1.2), "7% increased Damage while on Low Life");
        assert_eq!(scaler.scale("Regenerate 10.5 Life per second", 1.2), "Regenerate 12.6 Life per second");
        assert_eq!(scaler.scale_rolled("7% increased Damage per 10 Strength", 1.22, 1.2), "10% increased Damage per 10 Strength");
        assert_eq!(scaler.scale_rolled("7% increased Damage while on Low Life", 0.78, 1.0), "7% increased Damage while on Low Life");
        assert_eq!(scaler.scale("+11 to Something Unlisted", 1.2), "+13 to Something Unlisted");
    }
}
