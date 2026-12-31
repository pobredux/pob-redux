//! What the game says a stat does, and what it says about a skill and its levels.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::gem_words::plain_name;
use crate::lua_literal::{LuaLiteral, LuaTable};
use crate::{Error, Result};

const FOLDERS: [&str; 2] = ["Data/StatDescriptions/Specific_Skill_Stat_Descriptions", "Data/StatDescriptions"];
const OWN_PREFIX: &str = "specific_skill_stat_descriptions/";

/// One way to say what a descriptor says, for values within its limits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wording {
    pub limits: Vec<Limit>,
    pub text: String,
    /// What is done to a value before it is shown, with the place of that value.
    pub changes: Vec<(String, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Limit {
    Not(f64),
    Within(Option<f64>, Option<f64>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Descriptor {
    pub stats: Vec<String>,
    pub wordings: Vec<Wording>,
}

/// The descriptors of one file, which come before those of its parent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scope {
    pub parent: Option<String>,
    pub places: BTreeMap<String, usize>,
    pub descriptors: BTreeMap<usize, Descriptor>,
}

/// A line about stats, with the stat that a calculation has to know for the line to count.
#[derive(Clone, Debug, PartialEq)]
pub struct Described {
    pub line: String,
    pub stat: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatWords {
    pub is_poe1: bool,
    pub scopes: BTreeMap<String, Scope>,
}

/// The numbers of each level under the names of the game's table, from level 1.
pub type LevelNumbers = BTreeMap<String, Vec<Option<f64>>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillText {
    pub name: String,
    pub description: Option<String>,
    pub flavour: Vec<String>,
    pub cast_time: Option<f64>,
    pub levels: LevelNumbers,
    pub parts: Vec<SkillPartText>,
}

/// A stat set of a skill. A skill without stat sets is one part.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillPartText {
    pub label: String,
    pub scope: String,
    pub levels: LevelNumbers,
    /// The stats that only this part has a rule for.
    pub known_stats: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Resource {
    pub name: String,
    pub text: String,
    pub divisor: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillTexts {
    pub skills: BTreeMap<String, SkillText>,
    pub resources: Vec<Resource>,
    pub known_stats: BTreeSet<String>,
    pub words: StatWords,
}

/// A value on its way into a text.
#[derive(Clone, Debug)]
struct Shown {
    value: f64,
    form: Form,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Whole,
    General,
    Hundredths,
}

fn round_to(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale + 0.5).floor() / scale
}

/// A number with up to six digits, the way `%g` writes it.
pub fn six_digits(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let whole = value.abs().log10().floor() as i32 + 1;
    if !(-3..=6).contains(&whole) {
        let text = format!("{value:.5e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{}e{}{:02}", digits.trim_end_matches('0').trim_end_matches('.'), if power < 0 { '-' } else { '+' }, power.abs());
    }
    let text = format!("{value:.*}", (6 - whole).max(0) as usize);
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').into() } else { text }
}

impl Shown {
    fn text(&self, plus: bool) -> String {
        let text = match self.form {
            Form::Whole => format!("{}", self.value.trunc() as i64),
            Form::General => six_digits(self.value),
            Form::Hundredths => format!("{:.2}", self.value),
        };
        if plus && self.value >= 0.0 { format!("+{text}") } else { text }
    }

    fn change(&mut self, name: &str, is_poe1: bool) {
        let own = self.value;
        // PoE1's tables leave the rounding of whole numbers to the way they are shown.
        let whole = |value: f64| if is_poe1 { value } else { round_to(value, 0) };
        let tenth_in_poe1 = |value: f64| if is_poe1 { round_to(value, 1) } else { value };
        let (value, form) = match name {
            "negate" => (-own, None),
            "invert_chance" => (100.0 - own, None),
            "negate_and_double" => (-2.0 * own, None),
            "divide_by_two_0dp" => (whole(own / 2.0), None),
            "divide_by_three" => (own / 3.0, Some(Form::General)),
            "divide_by_four" => (own / 4.0, Some(Form::General)),
            "divide_by_five" => (own / 5.0, Some(Form::General)),
            "divide_by_six" => (own / 6.0, Some(Form::General)),
            "divide_by_ten_0dp" => (whole(own / 10.0), None),
            "divide_by_ten_1dp" | "divide_by_ten_1dp_if_required" => (round_to(own / 10.0, 1), Some(Form::General)),
            "divide_by_twelve" => (own / 12.0, Some(Form::General)),
            "divide_by_fifteen_0dp" => (whole(own / 15.0), None),
            "divide_by_twenty" => (own / 20.0, Some(Form::General)),
            "divide_by_twenty_then_double_0dp" => (round_to(own / 20.0, 0) * 2.0, None),
            "divide_by_fifty" => (own / 50.0, Some(Form::General)),
            "divide_by_one_hundred" => (own / 100.0, Some(Form::General)),
            "divide_by_one_hundred_0dp" => (round_to(own / 100.0, 0), Some(Form::General)),
            "divide_by_one_hundred_1dp" => (round_to(own / 100.0, 1), Some(Form::General)),
            "divide_by_one_hundred_2dp" | "divide_by_one_hundred_2dp_if_required" => (round_to(own / 100.0, 2), Some(Form::General)),
            "divide_by_one_hundred_and_negate" => (-tenth_in_poe1(own / 100.0), Some(Form::General)),
            "divide_by_one_thousand" => (own / 1000.0, Some(Form::General)),
            "divide_by_ten_thousand_1dp" => (round_to(own / 10_000.0, 1), Some(Form::General)),
            "per_minute_to_per_second" if is_poe1 => (round_to(own / 60.0, 1), Some(Form::General)),
            "per_minute_to_per_second" => ((own / 60.0 * 10.0).floor() / 10.0, Some(Form::General)),
            "permyriad_per_minute_to_%_per_second" => (round_to(own / 60.0 / 100.0, 1), Some(Form::General)),
            "per_minute_to_per_second_0dp" => (whole(own / 60.0), None),
            "per_minute_to_per_second_1dp" => (round_to(own / 60.0, 1), Some(Form::General)),
            "per_minute_to_per_second_2dp" | "per_minute_to_per_second_2dp_if_required" => (round_to(own / 60.0, 2), Some(Form::General)),
            "milliseconds_to_seconds" => (own / 1000.0, Some(Form::General)),
            "milliseconds_to_seconds_halved" => (own / 2000.0, Some(Form::General)),
            "milliseconds_to_seconds_0dp" => (whole(own / 1000.0), None),
            "milliseconds_to_seconds_1dp" => (round_to(own / 1000.0, 1), Some(Form::General)),
            "milliseconds_to_seconds_2dp" | "milliseconds_to_seconds_2dp_if_required" => (round_to(own / 1000.0, 2), Some(Form::General)),
            "deciseconds_to_seconds" => (own / 10.0, Some(if is_poe1 { Form::General } else { Form::Hundredths })),
            "locations_to_metres" => (own / 10.0, Some(Form::General)),
            "30%_of_value" => (own * 0.3, None),
            "60%_of_value" => (own * 0.6, None),
            "one_hundred_divide_by_value" => (round_to(100.0 / own, 2), Some(Form::General)),
            "multiplicative_damage_modifier" => (100.0 + own, None),
            "multiplicative_permyriad_damage_modifier" => (100.0 + tenth_in_poe1(own / 100.0), Some(Form::General)),
            "times_one_point_five" => (own * 1.5, None),
            "double" => (own * 2.0, None),
            "multiply_by_four" => (own * 4.0, None),
            "multiply_by_four_and_negate" => (-own * 4.0, None),
            "multiply_by_ten" => (own * 10.0, None),
            "times_twenty" => (own * 20.0, None),
            "multiply_by_one_hundred" => (own * 100.0, None),
            "plus_two_hundred" => (own + 200.0, None),
            "subtract_one" => (own - 1.0, None),
            "add_one" => (own + 1.0, None),
            _ => (own, None),
        };
        self.value = value;
        self.form = form.unwrap_or(self.form);
    }
}

impl Wording {
    fn fits(&self, values: &[f64]) -> bool {
        self.limits.iter().zip(values).all(|(limit, &value)| match *limit {
            Limit::Not(own) => value != own,
            Limit::Within(least, most) => least.is_none_or(|least| value >= least) && most.is_none_or(|most| value <= most),
        })
    }

    fn lines(&self, values: &[f64], is_poe1: bool) -> Vec<String> {
        let mut shown: Vec<Shown> = values.iter().map(|&value| Shown { value, form: Form::Whole }).collect();
        for (name, place) in &self.changes {
            if let Some(own) = shown.get_mut(*place) {
                own.change(name, is_poe1);
            }
        }
        let mut out = String::new();
        let mut rest = self.text.as_str();
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let own = &rest[open..];
            let Some((inner, after)) = own[1..].split_once('}') else {
                rest = own;
                break;
            };
            let (place, form) = inner.split_once(':').unwrap_or((inner, ""));
            let value = if place.is_empty() { shown.first() } else { place.parse().ok().and_then(|place: usize| shown.get(place)) };
            match value.filter(|_| matches!(form, "" | "d" | "+d" | "-d")) {
                Some(value) => out.push_str(&value.text(form == "+d" && !place.is_empty())),
                None => out.push_str(&own[..inner.len() + 2]),
            }
            rest = after;
        }
        out.push_str(rest);
        out.replace("%%", "%").split("\\n").filter(|line| !line.is_empty()).map(str::to_string).collect()
    }
}

pub const ITEM_STATS: &str = "stat_descriptions";

impl StatWords {
    /// What the stats of PoE2 item modifiers say. Characters in PoE1 come with the text of theirs.
    pub fn read_pob_items(root: &Path) -> Result<Self> {
        let is_poe1 = !root.join(FOLDERS[0]).is_dir();
        let mut out = Self { is_poe1, ..Self::default() };
        if !is_poe1 {
            let path = root.join(FOLDERS[1]).join(format!("{ITEM_STATS}.lua"));
            out.scopes.insert(ITEM_STATS.into(), scope_of(&text_of(&path)?, |_| true));
        }
        Ok(out)
    }

    /// The scopes that describe a stat of a scope, the nearest first.
    fn chain<'a>(&'a self, name: &str) -> Vec<&'a Scope> {
        let mut out: Vec<&Scope> = Vec::new();
        let mut next = self.scopes.get(name);
        while let Some(own) = next.filter(|own| !out.iter().any(|known| std::ptr::eq(*known, *own))) {
            out.push(own);
            next = own.parent.as_ref().and_then(|parent| self.scopes.get(parent));
        }
        out
    }

    pub fn describe(&self, stats: &BTreeMap<String, f64>, scope: &str) -> Vec<Described> {
        let chain = self.chain(scope);
        let mut found = BTreeSet::new();
        for (stat, _) in stats.iter().filter(|(_, value)| **value != 0.0) {
            let place = chain.iter().enumerate().find_map(|(depth, own)| own.places.get(stat).map(|&place| (depth, place)));
            found.extend(place.map(|(depth, place)| (std::cmp::Reverse(depth), place)));
        }
        let mut out: Vec<Described> = Vec::new();
        for (depth, place) in found {
            let Some(own) = chain[depth.0].descriptors.get(&place) else { continue };
            let values: Vec<f64> = own.stats.iter().map(|stat| stats.get(stat).copied().unwrap_or(0.0)).collect();
            let Some(stat) = own.stats.iter().rev().find(|stat| stats.contains_key(*stat)) else { continue };
            let Some(wording) = own.wordings.iter().find(|wording| wording.fits(&values)) else { continue };
            for line in wording.lines(&values, self.is_poe1) {
                out.iter_mut().filter(|known| known.line == line).for_each(|known| known.stat.clone_from(stat));
                out.push(Described { line, stat: stat.clone() });
            }
        }
        out
    }
}

fn text_of(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map(|text| text.replace("\r\n", "\n")).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))
}

fn tables(own: &LuaTable) -> impl Iterator<Item = &LuaTable> {
    own.list.iter().filter_map(LuaLiteral::as_table)
}

fn texts(own: Option<&LuaTable>) -> Vec<String> {
    own.into_iter().flat_map(|own| &own.list).filter_map(LuaLiteral::as_text).map(str::to_string).collect()
}

fn wording_of(own: &LuaTable) -> Option<Wording> {
    if own.is_true("gem_quality") {
        return None;
    }
    let end = |value: Option<&LuaLiteral>| match value {
        Some(LuaLiteral::Number(own)) => Some(*own),
        _ => None,
    };
    let limits = own.table("limit").into_iter().flat_map(tables).map(|limit| match limit.list.first() {
        Some(LuaLiteral::Text(sign)) if sign == "!" => Limit::Not(end(limit.list.get(1)).unwrap_or(0.0)),
        first => Limit::Within(end(first), end(limit.list.get(1))),
    });
    let changes = tables(own).filter_map(|change| Some((change.text("k")?.to_string(), change.number("v")? as usize - 1)));
    Some(Wording { limits: limits.collect(), text: own.text("text")?.to_string(), changes: changes.collect() })
}

/// A file of descriptors, with the descriptors about known stats only.
fn scope_of(source: &str, wanted: impl Fn(&str) -> bool) -> Scope {
    let Some(table) = LuaLiteral::table_after(source, "\nreturn ") else { return Scope::default() };
    let mut out = Scope { parent: table.text("parent").map(str::to_string), ..Scope::default() };
    for (stat, place) in table.fields.iter().filter(|(stat, _)| wanted(stat)) {
        let LuaLiteral::Number(place) = place else { continue };
        let Some(own) = table.list.get(*place as usize - 1).and_then(LuaLiteral::as_table) else { continue };
        let Some(wordings) = own.list.first().and_then(LuaLiteral::as_table) else {
            out.places.insert(stat.clone(), *place as usize);
            continue;
        };
        out.places.insert(stat.clone(), *place as usize);
        out.descriptors.entry(*place as usize).or_insert_with(|| Descriptor { stats: texts(own.table("stats")), wordings: tables(wordings).filter_map(wording_of).collect() });
    }
    out
}

fn level_numbers(rows: Option<&LuaTable>) -> LevelNumbers {
    let mut out = LevelNumbers::new();
    let Some(rows) = rows else { return out };
    for (at, row) in rows.list.iter().enumerate().filter_map(|(at, row)| Some((at, row.as_table()?))) {
        let own = row.fields.iter().map(|(name, value)| (name.clone(), value));
        let costs = row.table("cost").into_iter().flat_map(|own| &own.fields).map(|(name, value)| (format!("cost.{name}"), value));
        for (name, value) in own.chain(costs) {
            if let LuaLiteral::Number(value) = value {
                let column = out.entry(name).or_default();
                column.resize(at, None);
                column.push(Some(*value));
            }
        }
    }
    out.remove("actorLevel");
    out
}

fn known_stats(own: Option<&LuaTable>) -> BTreeSet<String> {
    own.into_iter().flat_map(|own| &own.fields).map(|(name, _)| name.clone()).collect()
}

/// The stats a table of a skill or of a stat set gives.
fn given_stats(own: &LuaTable) -> Vec<String> {
    let mut out = texts(own.table("stats"));
    for name in ["constantStats", "qualityStats", "altQualityStats"] {
        out.extend(own.table(name).into_iter().flat_map(tables).filter_map(|pair| pair.list.first()?.as_text()).map(str::to_string));
    }
    out
}

fn part_of(own: &LuaTable, label: &str) -> SkillPartText {
    let scope = own.text("statDescriptionScope").unwrap_or("skill_stat_descriptions");
    SkillPartText {
        label: label.to_string(),
        scope: scope.strip_prefix(OWN_PREFIX).unwrap_or(scope).to_string(),
        levels: LevelNumbers::new(),
        known_stats: known_stats(own.table("statMap")),
    }
}

fn skill_text(own: &LuaTable) -> SkillText {
    let name = own.text("name").unwrap_or_default();
    let name = match name.split_once("(<<support_context_").map_or(name, |(name, _)| name.trim_end()) {
        "Command: {0} " => "Command".to_string(),
        name => plain_name(name),
    };
    let parts = match own.table("statSets") {
        Some(sets) => tables(sets)
            .map(|set| SkillPartText { levels: level_numbers(set.table("levels")), ..part_of(set, set.text("label").unwrap_or_default()) })
            .collect(),
        None => vec![part_of(own, &name)],
    };
    SkillText {
        description: own.text("description").map(str::to_string),
        flavour: texts(own.table("flavourText")),
        cast_time: own.number("castTime"),
        levels: level_numbers(own.table("levels")),
        parts,
        name,
    }
}

impl SkillTexts {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let mut out = Self::default();
        let mut wanted = BTreeSet::new();
        let mut shared: Vec<(String, String)> = Vec::new();
        let folder = root.join("Data/Skills");
        let files = std::fs::read_dir(&folder).map_err(|e| Error::InvalidPack(format!("{}: {e}", folder.display())))?;
        for file in files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|kind| kind == "lua")) {
            for chunk in text_of(&file)?.split("\nskills[\"").skip(1) {
                let Some((id, body)) = chunk.split_once("\"] = {") else { continue };
                let Some(skill) = LuaLiteral::table_after(&format!("{{{body}"), "") else { continue };
                wanted.extend(given_stats(&skill));
                wanted.extend(skill.table("statSets").into_iter().flat_map(tables).flat_map(given_stats));
                if let Some(LuaLiteral::Code(code)) = skill.get("statMap") {
                    shared.extend(code.strip_prefix("skills.").and_then(|own| own.strip_suffix(".statMap")).map(|from| (id.to_string(), from.to_string())));
                }
                out.skills.insert(id.to_string(), skill_text(&skill));
            }
        }
        let mercenary = folder.join("mercenary.lua");
        if mercenary.is_file() {
            let table = LuaLiteral::table_after(&text_of(&mercenary)?, "\nreturn ").unwrap_or_default();
            for (id, skill) in table.fields.iter().filter_map(|(id, skill)| Some((id, skill.as_table()?))) {
                wanted.extend(given_stats(skill));
                if let Some(base) = skill.text("baseSkillId").filter(|_| skill.table("statMap").is_none()) {
                    shared.push((id.clone(), base.to_string()));
                }
                let mut own = skill_text(skill);
                let given = given_stats(skill);
                let by_players = out.skills.values().flat_map(|own| &own.parts).flat_map(|part| &part.known_stats).filter(|stat| given.contains(stat)).cloned();
                let by_players: BTreeSet<String> = by_players.collect();
                own.parts.iter_mut().for_each(|part| part.known_stats.extend(by_players.clone()));
                out.skills.insert(id.clone(), own);
            }
        }
        for (id, from) in shared {
            let known: BTreeSet<String> = out.skills.get(&from).into_iter().flat_map(|own| &own.parts).flat_map(|part| part.known_stats.clone()).collect();
            out.skills.get_mut(&id).into_iter().flat_map(|own| &mut own.parts).for_each(|part| part.known_stats.extend(known.clone()));
        }
        let costs = LuaLiteral::table_after(&text_of(&root.join("Data/Costs.lua"))?, "\nreturn ").unwrap_or_default();
        out.resources = tables(&costs)
            .map(|own| Resource {
                name: own.text("Resource").unwrap_or_default().into(),
                text: own.text("ResourceString").unwrap_or_default().into(),
                divisor: own.number("Divisor").unwrap_or(1.0),
            })
            .collect();
        let map = text_of(&root.join("Data/SkillStatMap.lua"))?;
        out.known_stats = known_stats(LuaLiteral::table_after(map.split_once("\nreturn function").map_or(&map, |(_, own)| own), "return ").as_ref());
        out.words.is_poe1 = !root.join(FOLDERS[0]).is_dir();
        let mut open: Vec<String> = out.skills.values().flat_map(|skill| &skill.parts).map(|part| part.scope.clone()).collect();
        while let Some(name) = open.pop() {
            if out.words.scopes.contains_key(&name) {
                continue;
            }
            let Some(path) = FOLDERS.iter().map(|folder| root.join(folder).join(format!("{name}.lua"))).find(|path| path.is_file()) else { continue };
            let scope = scope_of(&text_of(&path)?, |stat| wanted.contains(stat));
            open.extend(scope.parent.clone());
            out.words.scopes.insert(name, scope);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCOPE: &str = r##"
return {
	[1]={
		[1]={
			[1]={
				[1]={
					k="negate",
					v=1
				},
				limit={
					[1]={
						[1]="#",
						[2]=-1
					}
				},
				text="{0}%% reduced Speed"
			},
			[2]={
				limit={
					[1]={
						[1]=1,
						[2]="#"
					}
				},
				text="{0:+d}%% Speed\\nfor {1} seconds"
			}
		},
		stats={
			[1]="speed",
			[2]="time"
		}
	},
	["speed"]=1,
	["time"]=1
}"##;

    fn words() -> StatWords {
        let wanted = ["speed", "time"];
        StatWords { is_poe1: false, scopes: [("own".to_string(), scope_of(SCOPE, |stat| wanted.contains(&stat)))].into() }
    }

    fn told(stats: &[(&str, f64)]) -> Vec<String> {
        let stats = stats.iter().map(|&(name, value)| (name.to_string(), value)).collect();
        words().describe(&stats, "own").into_iter().map(|own| own.line).collect()
    }

    #[test]
    fn a_wording_is_chosen_by_its_limits() {
        assert_eq!(told(&[("speed", -20.0)]), ["20% reduced Speed"]);
        assert_eq!(told(&[("speed", 20.0), ("time", 4.0)]), ["+20% Speed", "for 4 seconds"]);
        assert_eq!(told(&[("speed", 0.0)]), Vec::<String>::new());
    }

    #[test]
    fn a_value_is_changed_before_it_is_shown() {
        let shown = |name: &str, value: f64, is_poe1: bool| {
            let mut own = Shown { value, form: Form::Whole };
            own.change(name, is_poe1);
            own.text(false)
        };
        assert_eq!(shown("per_minute_to_per_second", 119.0, false), "1.9");
        assert_eq!(shown("per_minute_to_per_second", 119.0, true), "2");
        assert_eq!(shown("milliseconds_to_seconds_2dp", 1250.0, false), "1.25");
        assert_eq!(shown("divide_by_ten_0dp", 19.0, false), "2");
        assert_eq!(shown("divide_by_ten_0dp", 19.0, true), "1");
    }
}
