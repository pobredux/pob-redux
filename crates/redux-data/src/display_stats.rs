use std::iter::Peekable;
use std::vec::IntoIter;

use serde::{Deserialize, Serialize};

use crate::lua_literal::{LuaLiteral, LuaTable};

/// One row of the sidebar, which also says how two builds are compared; a row without a stat and a label is a gap.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayStat {
    pub stat: Option<String>,
    pub child: Option<String>,
    pub label: String,
    pub format: String,
    pub is_percent: bool,
    pub is_multiplier: bool,
    pub is_hidden: bool,
    pub lower_is_better: bool,
    pub compares_percent: bool,
    pub fades_when_negative: bool,
    /// The name of a colour, not its code.
    pub colour: Option<String>,
    pub flag: Option<String>,
    pub not_flag: Option<String>,
    pub shown_if: Option<Rule>,
    pub warning: Option<Rule>,
    pub colours_warning: bool,
    pub over_cap: Option<String>,
    pub over_cap_if: Option<Rule>,
    pub suffix: Option<Rule>,
    pub suffix_if: Option<Rule>,
    pub breakdown: Option<String>,
    pub mod_names: Option<Vec<String>>,
    pub ignored_sections: Vec<String>,
    /// What a row without a number of its own says, after the number of `value_of`.
    pub fixed: Option<String>,
    pub value_of: Option<String>,
}

pub fn display_stats(source: &str, start: &str) -> Vec<DisplayStat> {
    let Some(table) = LuaLiteral::table_after(source, start.trim_end_matches('{')) else { return Vec::new() };
    table.list.iter().filter_map(LuaLiteral::as_table).map(row).collect()
}

fn row(own: &LuaTable) -> DisplayStat {
    let text = |name: &str| own.text(name).map(str::to_string);
    let rule = |name: &str| match own.get(name) {
        Some(LuaLiteral::Code(code)) => Rule::read(code),
        Some(LuaLiteral::Text(text)) => Some(Rule::Text(text.clone())),
        _ => None,
    };
    let texts = |name: &str| match own.get(name)? {
        LuaLiteral::Table(own) => Some(own.list.iter().filter_map(|one| if let LuaLiteral::Text(text) = one { Some(text.clone()) } else { None }).collect()),
        LuaLiteral::Code(name) if name == "defenseIgnoredSections" => Some(["Base from Gear", "Inc. from Tree"].map(str::to_string).to_vec()),
        _ => None,
    };
    let colour = match own.get("color") {
        Some(LuaLiteral::Code(code)) => code.strip_prefix("colorCodes.").map(str::to_string),
        _ => None,
    };
    DisplayStat {
        stat: text("stat"),
        child: text("childStat"),
        label: text("label").unwrap_or_default(),
        format: text("fmt").unwrap_or_else(|| "d".into()),
        is_percent: own.is_true("pc"),
        is_multiplier: own.is_true("mod"),
        is_hidden: own.is_true("hideStat"),
        lower_is_better: own.is_true("lowerIsBetter"),
        compares_percent: own.is_true("compPercent"),
        fades_when_negative: own.is_true("chaosInoc"),
        colour,
        flag: text("flag"),
        not_flag: text("notFlag"),
        shown_if: rule("condFunc"),
        warning: rule("warnFunc"),
        colours_warning: own.is_true("warnColor"),
        over_cap: text("overCapStat"),
        over_cap_if: rule("overCapStatCondFunc"),
        suffix: rule("suffix"),
        suffix_if: rule("suffixCondFunc"),
        breakdown: text("breakdown"),
        mod_names: texts("modNames"),
        ignored_sections: texts("ignoredSections").unwrap_or_default(),
        fixed: text("val"),
        value_of: text("labelStat"),
    }
}

/// What a row asks of its own number and of the other numbers of the character.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Rule {
    /// The number of the row.
    Own,
    Stat(String),
    Number(f64),
    Text(String),
    True,
    DotCap,
    Infinite,
    Not(Box<Rule>),
    Is(Sign, Box<Rule>, Box<Rule>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sign {
    Or,
    And,
    Equal,
    Unequal,
    More,
    Less,
    AtLeast,
    AtMost,
    Plus,
    Joined,
}

const LEVELS: &[&[(&str, Sign)]] = &[
    &[("or", Sign::Or)],
    &[("and", Sign::And)],
    &[("==", Sign::Equal), ("~=", Sign::Unequal), (">=", Sign::AtLeast), ("<=", Sign::AtMost), (">", Sign::More), ("<", Sign::Less)],
    &[("..", Sign::Joined)],
    &[("+", Sign::Plus)],
];

#[derive(Clone, Debug, PartialEq)]
pub enum Answered {
    Nothing,
    Is(bool),
    Number(f64),
    Text(String),
}

impl Answered {
    pub fn holds(&self) -> bool {
        !matches!(self, Self::Nothing | Self::Is(false))
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(own) => Some(*own),
            _ => None,
        }
    }
}

type Words = Peekable<IntoIter<String>>;

impl Rule {
    fn read(code: &str) -> Option<Self> {
        if code == "maxHitSuffix" {
            return Self::read("function(v,o) return v == math.huge and \"Immune\" or o.GuardSkillActive and \"Guard\" end");
        }
        let (head, body) = code.strip_prefix("function")?.split_once(')')?;
        let mut names = head.trim().trim_start_matches('(').split(',').map(str::trim);
        let first = names.next().unwrap_or_default();
        let own = if first == "o" { "" } else { first };
        let body = body.trim().strip_suffix("end")?.trim();
        let (condition, body) = match body.strip_prefix("if ").and_then(|body| body.strip_suffix("end")).and_then(|body| body.split_once(" then ")) {
            Some((condition, body)) => (Some(condition), body.trim()),
            None => (None, body),
        };
        let parse = |text: &str| {
            let mut words = words(text)?.into_iter().peekable();
            let rule = Self::level(&mut words, 0, own)?;
            words.next().is_none().then_some(rule)
        };
        let rule = parse(body.strip_prefix("return")?)?;
        match condition {
            Some(condition) => Some(Self::Is(Sign::And, Box::new(parse(condition)?), Box::new(rule))),
            None => Some(rule),
        }
    }

    fn level(words: &mut Words, level: usize, own: &str) -> Option<Self> {
        let Some(signs) = LEVELS.get(level) else { return Self::atom(words, own) };
        let mut left = Self::level(words, level + 1, own)?;
        while let Some(&(_, sign)) = words.peek().and_then(|word| signs.iter().find(|(text, _)| text == word)) {
            words.next();
            left = Self::Is(sign, Box::new(left), Box::new(Self::level(words, level + 1, own)?));
        }
        Some(left)
    }

    fn atom(words: &mut Words, own: &str) -> Option<Self> {
        let word = words.next()?;
        Some(match word.as_str() {
            "not" => Self::Not(Box::new(Self::atom(words, own)?)),
            "(" => {
                let inner = Self::level(words, 0, own)?;
                (words.next()? == ")").then_some(inner)?
            }
            "true" => Self::True,
            "math.huge" => Self::Infinite,
            "data.misc.DotDpsCap" => Self::DotCap,
            word if word == own => Self::Own,
            word => match (word.strip_prefix("o."), word.strip_prefix('"')) {
                (Some(stat), _) => Self::Stat(stat.to_string()),
                (_, Some(text)) => Self::Text(text.to_string()),
                _ => Self::Number(word.parse().ok()?),
            },
        })
    }

    pub fn answer(&self, own: Option<f64>, stat: &dyn Fn(&str) -> Answered) -> Answered {
        let of = |rule: &Self| rule.answer(own, stat);
        match self {
            Self::Own => own.map_or(Answered::Nothing, Answered::Number),
            Self::Stat(name) => stat(name),
            Self::Number(number) => Answered::Number(*number),
            Self::Text(text) => Answered::Text(text.clone()),
            Self::True => Answered::Is(true),
            Self::DotCap => stat("DotDpsCap"),
            Self::Infinite => Answered::Number(f64::INFINITY),
            Self::Not(rule) => Answered::Is(!of(rule).holds()),
            Self::Is(sign, left, right) => {
                let left = of(left);
                match sign {
                    Sign::Or if left.holds() => left,
                    Sign::And if !left.holds() => left,
                    Sign::Or | Sign::And => of(right),
                    Sign::Equal => Answered::Is(left == of(right)),
                    Sign::Unequal => Answered::Is(left != of(right)),
                    Sign::Joined => match (left, of(right)) {
                        (Answered::Text(left), Answered::Text(right)) => Answered::Text(left + &right),
                        _ => Answered::Nothing,
                    },
                    Sign::Plus => match left.number().zip(of(right).number()) {
                        Some((left, right)) => Answered::Number(left + right),
                        None => Answered::Nothing,
                    },
                    _ => Answered::Is(left.number().zip(of(right).number()).is_some_and(|(left, right)| match sign {
                        Sign::More => left > right,
                        Sign::Less => left < right,
                        Sign::AtLeast => left >= right,
                        _ => left <= right,
                    })),
                }
            }
        }
    }
}

/// A text keeps its opening quote, so that it cannot be taken for a name.
fn words(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let length = match first {
            '"' => {
                let end = rest[1..].find('"')? + 1;
                out.push(rest[..end].to_string());
                rest = rest[end + 1..].trim_start();
                continue;
            }
            '(' | ')' | '+' => 1,
            '.' if rest.starts_with("..") => 2,
            '=' | '~' | '<' | '>' if rest[1..].starts_with('=') => 2,
            '<' | '>' => 1,
            letter if letter.is_ascii_alphanumeric() => rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':'))).unwrap_or(rest.len()),
            _ => return None,
        };
        out.push(rest[..length].to_string());
        rest = rest[length..].trim_start();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(code: &str, own: f64, stats: &[(&str, f64)]) -> bool {
        let stat = |name: &str| stats.iter().find(|(own, _)| *own == name).map_or(Answered::Nothing, |&(_, value)| Answered::Number(value));
        Rule::read(code).is_some_and(|rule| rule.answer(Some(own), &stat).holds())
    }

    #[test]
    fn answers_the_condition_of_a_row() {
        let code = "function(v,o) return v ~= o.TotalDPS and (o.TotalDot or 0) == 0 end";
        assert!(holds(code, 5.0, &[("TotalDPS", 4.0)]));
        assert!(!holds(code, 4.0, &[("TotalDPS", 4.0)]));
        assert!(!holds(code, 5.0, &[("TotalDPS", 4.0), ("TotalDot", 1.0)]));
        assert!(holds("function(v,o) if o.A then return o.A > 100 end end", 0.0, &[("A", 101.0)]));
        assert!(!holds("function(v,o) if o.A then return o.A > 100 end end", 0.0, &[]));
        assert!(holds("function(o) return o.A end", 0.0, &[("A", 1.0)]));
    }

    #[test]
    fn a_warning_gives_its_text() {
        let rule = Rule::read("function(v) return v <= 0 and \"Too low\" end").map(|rule| rule.answer(Some(0.0), &|_| Answered::Nothing));
        assert_eq!(rule, Some(Answered::Text("Too low".into())));
    }

    #[test]
    fn reads_rows_and_gaps() {
        let rows = display_stats("local a = {\n\t{ stat = \"X\", label = \"Y\", fmt = \".1f\", color = colorCodes.LIFE, condFunc = function(v,o) return v > 0 end },\n\t{ },\n}", "local a = {");
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].colour.as_deref(), rows[0].shown_if.is_some()), (Some("LIFE"), true));
        assert_eq!(rows[1].stat, None);
    }
}
