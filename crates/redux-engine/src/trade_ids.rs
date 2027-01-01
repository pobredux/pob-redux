//! Finds the stats of the trade site that a modifier line stands for.

use std::collections::BTreeMap;

use redux_core::Game;
use redux_data::trade_words::{OptionId, StatLine, TradeWords};
use redux_items::data::ItemData;
use redux_items::pattern::{escape, find, gmatch, gsub};

const STAT_SEED: u32 = 0xC58F_1A7B;
const TRADE_SEED: u32 = 0x0231_2233;
const NUMBER: &str = "%d+%.?%d*";
const TIMELESS_LINES: [&str; 8] = [
    "bathed in the blood of (%d+) sacrificed in the name of (.+)",
    "carved to glorify (%d+) new faithful converted by high templar (.+)",
    "commanded leadership over (%d+) warriors under (.+)",
    "commissioned (%d+) coins to commemorate (.+)",
    "denoted service of (%d+) dekhara in the akhara of (.+)",
    "remembrancing (%d+) songworthy deeds by the line of (.+)",
    "subjugating (%d+) souls in the thrall of (.+)",
    "binding (%d+) souls to phylacteries to sustain (.+)",
];
const TIME_LOST_LINES: [(&str, &str); 2] = [
    ("notable passive skills in radius also grant ", "local_jewel_mod_stats_added_to_notable_passives"),
    ("small passive skills in radius also grant ", "local_jewel_mod_stats_added_to_small_passives"),
];

fn murmur(key: &[u8], seed: u32) -> u32 {
    let mix = |own: u32| own.wrapping_mul(0x5bd1_e995);
    let word = |bytes: &[u8]| bytes.iter().rev().fold(0u32, |own, &byte| own << 8 | u32::from(byte));
    let mut hash = seed ^ key.len() as u32;
    for part in key.chunks(4) {
        if part.len() == 4 {
            let own = mix(word(part));
            hash = mix(hash) ^ mix(own ^ own >> 24);
        } else {
            hash = mix(hash ^ word(part));
        }
    }
    hash = mix(hash ^ hash >> 13);
    hash ^ hash >> 15
}

/// The number the site knows a set of the game's stats by.
pub(crate) fn stat_hash<'a>(stats: impl IntoIterator<Item = &'a str>) -> u32 {
    let own: Vec<u8> = stats.into_iter().flat_map(|stat| murmur(stat.as_bytes(), STAT_SEED).to_le_bytes()).collect();
    murmur(&own, TRADE_SEED)
}

#[derive(Debug)]
struct Form {
    text: String,
    pattern: String,
    /// The part of the text before its first number, which a line has to start with.
    start: String,
    values: Vec<usize>,
    least: Vec<Option<f64>>,
    negates: bool,
}

#[derive(Debug)]
struct Line {
    stats: Vec<String>,
    forms: Vec<Form>,
    counted_stat: Option<usize>,
    counts_negated: bool,
}

#[derive(Debug)]
enum Choice {
    /// A line that is the text of the choice.
    Whole { id: String, value: Option<OptionId> },
    /// A line with a number in it, which goes with the choice.
    Counted { id: String, pattern: String },
    /// A line with the name of the choice in it.
    Named { id: String, pattern: String, names: Vec<(OptionId, String)> },
}

/// The stats of the site for lines of modifiers.
#[derive(Debug)]
pub(crate) struct SiteIds {
    game: Game,
    lines: Vec<Line>,
    choices: BTreeMap<String, (BTreeMap<String, Choice>, Vec<Choice>)>,
    /// The text of each stat the site has.
    texts: BTreeMap<String, String>,
}

/// What a line is on the site.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SiteStats {
    /// More than one where the line could be any of them.
    pub ids: Vec<String>,
    pub value: Option<OptionId>,
    pub is_option: bool,
    pub inverted: bool,
}

/// The first number of a line, or the middle of the first "# to #".
fn line_value(line: &str) -> Option<f64> {
    if let Some(own) = find(line, "(%-?%d+%.?%d*) to (%-?%d+%.?%d*)") {
        return Some((own.cap(0).parse::<f64>().ok()? + own.cap(1).parse::<f64>().ok()?) / 2.0);
    }
    find(line, "(%-?[%d]+%.?[%d]*)")?.cap(0).parse().ok()
}

impl Form {
    fn new(text: &str) -> Self {
        let text = text.replace("\nPassage", "");
        let numbers = gmatch(&text, "{(.-)}");
        let place = |(at, own): (usize, &str)| own.split(':').next().and_then(|own| own.parse::<usize>().ok()).unwrap_or(at) + 1;
        let values = numbers.iter().map(|own| own.cap(0)).enumerate().map(place).collect();
        let lower = text.to_lowercase();
        // The numbers stand as control characters until the rest of the text is escaped.
        let plain = lower.replace("-{", "{").replace("+{", "{");
        let plain = gsub(&plain, "{.-} to {.-}", "\u{1}");
        let pattern = escape(&gsub(&plain, "{.-}", "\u{2}")).replace('\u{1}', &format!("({NUMBER} to {NUMBER})")).replace('\u{2}', &format!("%+?(%-?{NUMBER})"));
        let start = lower.split('{').next().unwrap_or_default().trim_end_matches(['+', '-']).to_string();
        Self { pattern: format!("^{pattern}$"), start, text: lower, values, least: Vec::new(), negates: false }
    }
}

impl Line {
    fn new(own: &StatLine) -> Self {
        let forms: Vec<Form> = own.forms.iter().map(|form| Form { least: form.least.clone(), negates: form.negates, ..Form::new(&form.text) }).collect();
        let first = own.forms.first().is_some_and(|form| form.negates);
        Self {
            stats: own.stats.clone(),
            forms,
            counted_stat: own.forms.iter().rev().find_map(|form| form.canonical_stat),
            counts_negated: own.forms.iter().rev().find_map(|form| form.counts_negated).unwrap_or(first),
        }
    }

    /// The number of a line this descriptor writes, and whether the site counts it the other way round.
    fn read(&self, line: &str) -> Option<(Option<f64>, bool)> {
        let mut found = None;
        for form in &self.forms {
            let implied = || form.least.get(self.counted_stat.unwrap_or(1) - 1).copied().flatten();
            if line == form.text {
                return Some((implied(), false));
            }
            if !line.starts_with(form.start.as_str()) {
                continue;
            }
            let Some(own) = find(line, &form.pattern) else { continue };
            let counted = match self.counted_stat {
                None => (!form.values.is_empty()).then_some(0),
                Some(stat) => form.values.iter().position(|&own| own == stat),
            };
            let value = counted.map(|at| own.cap(at)).filter(|own| !own.is_empty()).and_then(|own| own.parse().ok().or_else(|| line_value(own)));
            if let Some(value) = value.or_else(|| self.counted_stat.and_then(|_| implied())) {
                found = Some((Some(value), form.negates != self.counts_negated));
            }
        }
        found
    }
}

impl SiteIds {
    pub(crate) fn new(game: Game, words: &TradeWords) -> Self {
        let mut choices: BTreeMap<String, (BTreeMap<String, Choice>, Vec<Choice>)> = BTreeMap::new();
        for group in words.groups.iter().filter(|own| matches!(own.id.as_str(), "enchant" | "explicit" | "implicit")) {
            let (whole, in_part) = choices.entry(group.id.clone()).or_default();
            for own in &group.entries {
                let lower = |text: &str| text.to_lowercase();
                match (own.id.split_once('|'), game) {
                    (Some(_), Game::Poe2) if own.text.contains('#') => {
                        let first = own.text.split('\n').next().unwrap_or_default().replace('+', "%+").replace('#', "(%d+)");
                        in_part.push(Choice::Counted { id: own.id.clone(), pattern: lower(&first) });
                    }
                    (Some(_), Game::Poe2) => {
                        whole.entry(lower(&own.text)).or_insert(Choice::Whole { id: own.id.clone(), value: None });
                    }
                    (Some((id, option)), Game::Poe1) => {
                        let value = option.parse().map_or_else(|_| OptionId::Text(option.into()), OptionId::Number);
                        whole.insert(lower(&own.text.replace(" Passage", "")), Choice::Whole { id: id.into(), value: Some(value) });
                    }
                    (None, Game::Poe1) if !own.options.is_empty() && own.text.contains('#') => {
                        let names = own.options.iter().map(|(id, name)| (id.clone(), lower(name))).collect();
                        in_part.push(Choice::Named { id: own.id.clone(), pattern: lower(&own.text.replace('#', "(.*)").replace(" Passage", "")), names });
                    }
                    _ => {}
                }
            }
        }
        let texts = words.groups.iter().flat_map(|own| &own.entries).map(|own| (own.id.clone(), own.text.to_lowercase())).collect();
        Self { game, lines: words.lines.iter().map(Line::new).collect(), choices, texts }
    }

    fn option(&self, line: &str, kind: &str) -> Option<(String, Option<OptionId>)> {
        let mut line = line.replace('\n', " ").to_lowercase();
        if self.game == Game::Poe1 {
            if let Some(own) = TIMELESS_LINES.iter().find_map(|pattern| find(&line, pattern)) {
                // The site kept the id of the conqueror that 3.30 renamed.
                let name = if own.cap(1) == "mazcotl" { "ahuana" } else { own.cap(1) };
                return Some((format!("explicit.pseudo_timeless_jewel_{name}"), own.cap(0).parse().ok().map(OptionId::Number)));
            }
            line = gsub(&line, ".added small passive skills grant: ", " ").into_owned();
        }
        let (whole, in_part) = self.choices.get(kind)?;
        if let Some(Choice::Whole { id, value }) = whole.get(&line) {
            return Some((id.clone(), value.clone()));
        }
        in_part.iter().find_map(|own| match own {
            Choice::Counted { id, pattern } => Some((id.clone(), find(&line, pattern)?.cap(0).parse().ok().map(OptionId::Number))),
            Choice::Named { id, pattern, names } => {
                let found = find(&line, pattern)?;
                let (value, _) = names.iter().find(|(_, name)| name == found.cap(0))?;
                Some((id.clone(), Some(value.clone())))
            }
            Choice::Whole { .. } => None,
        })
    }

    /// The hashes of the skills that a line grants, with their level.
    fn granted(&self, data: &ItemData, line: &str, is_skill: impl Fn(&str) -> bool) -> Option<(Vec<u32>, Option<f64>)> {
        let parsed = data.parse(line);
        if self.game == Game::Poe2 || parsed.extra.is_some() {
            return None;
        }
        let (mut hashes, mut level) = (Vec::new(), None);
        for own in parsed.mods.iter().flatten().filter(|own| &*own.name == "ExtraSkill") {
            let Some(skill) = own.value.get("skillId").as_str().filter(|id| is_skill(id)) else { continue };
            let hash = murmur(skill.as_bytes(), STAT_SEED);
            if !hashes.contains(&hash) {
                hashes.push(hash);
            }
            level = own.value.get("level").as_num();
        }
        (!hashes.is_empty()).then_some((hashes, level))
    }

    /// `kind` is the group of the site that the line belongs to, such as `explicit`.
    pub(crate) fn find(&self, data: &ItemData, line: &str, kind: &str, is_skill: impl Fn(&str) -> bool) -> SiteStats {
        if let Some((id, value)) = self.option(line, kind) {
            return SiteStats { ids: vec![id], value, is_option: true, inverted: false };
        }
        if let Some((hashes, level)) = self.granted(data, line, is_skill) {
            let ids = hashes.iter().map(|hash| format!("{kind}.effect_{hash}")).filter(|id| self.texts.contains_key(id)).collect();
            return SiteStats { ids, value: level.map(OptionId::Number), ..SiteStats::default() };
        }
        let mut lower = line.to_lowercase();
        let mut added = None;
        if let Some((start, stat)) = TIME_LOST_LINES.iter().find(|(start, _)| lower.starts_with(start)) {
            lower = lower[start.len()..].to_string();
            added = Some(*stat);
        }
        let mut out = SiteStats::default();
        let mut hashes = Vec::new();
        for own in &self.lines {
            let Some((value, inverted)) = own.read(&lower) else { continue };
            out.value = value.map(OptionId::Number);
            out.inverted = inverted;
            let hash = stat_hash(own.stats.iter().map(String::as_str).chain(added));
            if !hashes.contains(&hash) {
                hashes.push(hash);
            }
        }
        out.ids = hashes.iter().map(|hash| format!("{kind}.stat_{hash}")).filter(|id| self.texts.contains_key(id)).collect();
        if self.game == Game::Poe2 {
            // The site's own words come before a form with a number, such as those of instant recovery.
            let line = line.replace('\n', " ").to_lowercase();
            let same: Vec<String> = out.ids.iter().filter(|id| self.texts.get(*id) == Some(&line)).cloned().collect();
            if !same.is_empty() {
                return SiteStats { ids: same, ..SiteStats::default() };
            }
        }
        out
    }
}
