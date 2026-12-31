//! What the interface shows and no calculation needs: labels, tooltips and which lines have no meaning.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::lua_literal::{Expression, LuaLiteral, LuaTable};
use crate::{Error, Result};

pub(crate) fn text_of(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))
}

/// A type of Mercenary with the skills it can use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MercenaryKind {
    pub id: String,
    pub name: String,
    pub skills: Vec<String>,
    pub primary_skills: Vec<String>,
}

fn mercenary_rows(root: &Path) -> Result<Vec<LuaTable>> {
    let file = root.join("Data/MercenaryBuilds.lua");
    let builds = if file.is_file() { LuaLiteral::table_after(&text_of(&file)?, "\nreturn ").unwrap_or_default() } else { LuaTable::default() };
    Ok(builds.list.iter().filter_map(LuaLiteral::as_table).cloned().collect())
}

impl MercenaryKind {
    pub fn read_pob(root: &Path) -> Result<Vec<Self>> {
        let texts = |own: &LuaTable, name: &str| own.table(name).into_iter().flat_map(|own| own.texts()).map(str::to_string).collect();
        let text = |own: &LuaTable, name: &str| own.text(name).unwrap_or_default().to_string();
        let kind = |own: LuaTable| Self { id: text(&own, "id"), name: text(&own, "name"), skills: texts(&own, "skills"), primary_skills: texts(&own, "primarySkills") };
        Ok(mercenary_rows(root)?.into_iter().map(kind).collect())
    }
}

/// Modifier lines that calculations read in part or not at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnreadLines {
    pub partly: BTreeSet<String>,
    pub unread: BTreeSet<String>,
    /// Lines that are read in full together, though the first of them is not on its own.
    #[serde(default)]
    pub joined: BTreeSet<String>,
}

impl UnreadLines {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let mut out = Self::of_mod_cache(&text_of(&root.join("Data/ModCache.lua"))?);
        out.joined.extend(live_rows(root, "j[\"").filter_map(|row| Some(line_in(row)?.0)));
        Ok(out)
    }

    fn of_mod_cache(source: &str) -> Self {
        let mut out = Self::default();
        let mut read = Vec::new();
        for row in source.lines().filter_map(|row| row.strip_prefix("c[\"")) {
            let Some((line, entry)) = row.split_once("\"]={") else { continue };
            let line = line.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\");
            if entry.starts_with("nil,") {
                out.unread.insert(line);
            } else if !entry.trim_end().ends_with(",nil}") {
                out.partly.insert(line);
            } else {
                read.push(line);
            }
        }
        let starts_unread = |line: &String| line.match_indices(' ').any(|(at, _)| out.holds(&line[..at]));
        out.joined = read.into_iter().filter(starts_unread).collect();
        out
    }

    pub fn holds(&self, line: &str) -> bool {
        self.partly.contains(line) || self.unread.contains(line)
    }

    /// The lines of one passive that calculations do not read in full.
    pub fn among<'a>(&self, lines: &'a [String], unread: impl Fn(&str) -> bool) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(line) = lines.get(at) {
            at += 1;
            if !unread(line) {
                continue;
            }
            let mut whole = line.clone();
            let end = (at..lines.len()).find(|&next| {
                whole.push(' ');
                whole.push_str(&lines[next]);
                self.joined.contains(&whole)
            });
            match end {
                Some(last) => at = last + 1,
                None => out.push(line.as_str()),
            }
        }
        out
    }
}

fn is_poe1(root: &Path) -> bool {
    root.join("Data/TattooPassives.lua").is_file()
}

/// Lines of passives and of the Pantheon that PoB's cache does not hold, because it reads them live. `j` marks those it joins with the next line.
pub(crate) fn live_lines(root: &Path) -> &'static str {
    if is_poe1(root) { include_str!("../data/passive_lines_poe1.lua") } else { include_str!("../data/passive_lines_poe2.lua") }
}

fn live_rows(root: &Path, mark: &'static str) -> impl Iterator<Item = &'static str> {
    live_lines(root).lines().filter_map(move |row| row.strip_prefix(mark))
}

/// A line of a cache row and what it is read as, when all of it is read.
fn line_in(row: &str) -> Option<(String, &str)> {
    let (line, entry) = row.split_once("\"]={").filter(|(_, entry)| entry.trim_end().ends_with(",nil}"))?;
    Some((line.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\"), entry))
}

/// The modifiers of every passive line, as PoB names them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PassiveMods(pub BTreeMap<String, Vec<Value>>);

impl PassiveMods {
    /// The modifiers of one passive, where a line can need the ones after it.
    pub fn of_lines(&self, lines: &[String]) -> Vec<Value> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(line) = lines.get(at) {
            at += 1;
            if let Some(mods) = self.0.get(line).cloned().or_else(|| self.with_other_numbers(line)) {
                out.extend(mods);
                continue;
            }
            let mut whole = line.clone();
            for (next, more) in lines.iter().enumerate().skip(at) {
                whole = format!("{whole} {more}");
                if let Some(mods) = self.0.get(&whole) {
                    out.extend(mods.iter().cloned());
                    at = next + 1;
                    break;
                }
            }
        }
        out
    }

    /// A line that is known with another number has the same modifiers with its own.
    fn with_other_numbers(&self, line: &str) -> Option<Vec<Value>> {
        let (start, number, end) = around_number(line)?;
        let alike = self.0.iter().find_map(|(other, mods)| {
            let (own_start, own, own_end) = around_number(other)?;
            let same = own_start == start && own_end == end && mods.iter().all(|row| row["value"].as_f64().map(f64::abs) == Some(own));
            same.then_some(mods)
        })?;
        let sign = |row: &Value| row["value"].as_f64().map_or(1.0, f64::signum);
        Some(alike.iter().map(|row| json!({ "name": row["name"], "type": row["type"], "value": number * sign(row) })).collect())
    }

    pub fn read_pob(root: &Path) -> Result<Self> {
        let mut lines = BTreeSet::new();
        for tree in std::fs::read_dir(root.join("TreeData")).into_iter().flatten().flatten() {
            let Ok(source) = std::fs::read(tree.path().join("tree.json")) else { continue };
            let tree: Value = serde_json::from_slice(&source).map_err(|e| Error::InvalidPack(e.to_string()))?;
            collect_stats(&tree, &mut lines);
        }
        let changed = ChangedPassives::read_pob(root)?;
        lines.extend(changed.conquered.into_values().chain(changed.tattoos.into_values()).flat_map(|own| own.lines));
        lines.extend(ClusterWords::read_pob(root)?.skills.into_iter().flat_map(|own| own.lines));
        let cache = text_of(&root.join("Data/ModCache.lua"))?;
        let poe1 = is_poe1(root);
        let older = if poe1 { include_str!("../data/mod_cache_poe1.lua") } else { include_str!("../data/mod_cache_poe2.lua") };
        for stat in ["Strength", "Dexterity"] {
            lines.extend([2, 4].map(|by| format!("+{by} to {stat}")));
        }
        lines.extend(["+5 to Devotion", "1% increased Ward", "2% increased Ward"].map(str::to_string));
        lines.extend(cache.split("Added Small Passive Skills also grant: ").skip(1).filter_map(|own| own.split_once('"')).map(|(line, _)| line.to_string()));
        lines.extend(UnreadLines::read_pob(root)?.joined);
        let live = || live_rows(root, "c[\"").chain(live_rows(root, "j[\"")).filter_map(line_in);
        lines.extend(live().map(|(line, _)| line));
        let mut out = BTreeMap::new();
        for (line, entry) in live().map(|(line, entry)| -> (String, &str) { (line, entry) }).chain(cache.lines().chain(older.lines()).filter_map(|row| line_in(row.strip_prefix("c[\"")?))) {
            if !lines.contains(&line) {
                continue;
            }
            let mods = LuaLiteral::parse(entry).and_then(|mods| Some(mods.as_table()?.list.iter().filter_map(LuaLiteral::as_table).map(mod_of).collect::<Vec<_>>()));
            out.extend(mods.map(|own| (line, own)));
        }
        Ok(Self(out))
    }
}

fn around_number(line: &str) -> Option<(&str, f64, &str)> {
    let start = line.find(|c: char| c.is_ascii_digit())?;
    let end = line[start..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(line.len(), |at| start + at);
    Some((&line[..start], line[start..end].parse().ok()?, &line[end..]))
}

fn mod_of(row: &LuaTable) -> Value {
    let value = row.get("value").map(|value| if value.as_table().is_some() { json!("table") } else { json_of(value).unwrap_or_default() });
    json!({ "name": row.text("name"), "type": row.text("type"), "value": value })
}

fn collect_stats(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(own) => {
            let stats = own.get("stats").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            out.extend(stats.flat_map(str::lines).map(str::to_string));
            own.values().for_each(|own| collect_stats(own, out));
        }
        Value::Array(own) => own.iter().for_each(|own| collect_stats(own, out)),
        _ => {}
    }
}

/// How a passive looks that something puts in the place of another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PassiveWords {
    pub name: String,
    pub icon: Option<String>,
    pub effect: Option<String>,
    pub lines: Vec<String>,
    pub reminder: Vec<String>,
    /// The kind of tattoo or runegraft.
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<TattooTarget>,
}

/// Which passives a tattoo can take the place of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TattooTarget {
    pub kind: String,
    pub value: String,
    pub least_linked: u32,
    pub legacy: bool,
}

/// The passives of timeless jewels by id or name, and tattoos and runegrafts by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangedPassives {
    pub conquered: BTreeMap<String, PassiveWords>,
    pub tattoos: BTreeMap<String, PassiveWords>,
}

impl ChangedPassives {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let named = |rows: Option<&LuaTable>, by: &str| {
            let rows = rows.into_iter().flat_map(|rows| rows.list.iter().chain(rows.fields.iter().map(|(_, row)| row)));
            rows.filter_map(|row| Some((row.as_table()?.text(by)?.to_string(), passive_of(row.as_table()?)))).collect::<BTreeMap<_, _>>()
        };
        let table = |file: &str| Ok::<_, Error>(LuaLiteral::table_after(&text_of(&root.join(file))?, "\nreturn ").unwrap_or_default());
        let mut conquered = named(table("Data/TimelessJewelData/LegionPassives.lua")?.table("nodes"), "id");
        for tree in std::fs::read_dir(root.join("TreeData")).into_iter().flatten().flatten() {
            let Ok(source) = text_of(&tree.path().join("timeless.lua")) else { continue };
            conquered.extend(named(LuaLiteral::table_after(&source, "overrides = ").as_ref(), "dn"));
        }
        let tattoos = root.join("Data/TattooPassives.lua").is_file().then(|| table("Data/TattooPassives.lua")).transpose()?;
        Ok(Self { conquered, tattoos: named(tattoos.as_ref().and_then(|own| own.table("nodes")), "dn") })
    }
}

/// What the passives of a cluster jewel or a Putrid Seed look like.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClusterWords {
    pub skills: Vec<ClusterSkill>,
    /// The first place on the ring for each socket and size of jewel.
    pub offsets: BTreeMap<u32, [u32; 3]>,
    /// Which of the anointed passives each growth becomes.
    pub growths: BTreeMap<u32, usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClusterSkill {
    pub size: u32,
    pub name: String,
    pub icon: Option<String>,
    pub mastery_icon: Option<String>,
    pub lines: Vec<String>,
}

impl ClusterWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let file = root.join("Data/ClusterJewels.lua");
        if !file.is_file() {
            return Ok(Self::default());
        }
        let source = text_of(&file)?;
        let table = LuaLiteral::table_after(&source, "\nreturn ").ok_or_else(|| Error::InvalidPack("no cluster jewels".into()))?;
        let mut out = Self::default();
        for (_, jewel) in table.table("jewels").into_iter().flat_map(|own| &own.fields) {
            let Some(jewel) = jewel.as_table() else { continue };
            let size = jewel.number("sizeIndex").unwrap_or(0.0) as u32;
            for skill in jewel.table("skills").into_iter().flat_map(|own| &own.fields).filter_map(|(_, skill)| skill.as_table()) {
                let words = passive_of(skill);
                let lines = skill.table("stats").into_iter().flat_map(|own| &own.list).filter_map(LuaLiteral::as_text).map(str::to_string).collect();
                let name = skill.text("name").unwrap_or_default().to_string();
                out.skills.push(ClusterSkill { size, name, icon: words.icon, mastery_icon: skill.text("masteryIcon").map(str::to_string), lines });
            }
        }
        let numbered = |marker: &str| {
            let from = source.find(marker).map_or("", |at| &source[at..]);
            from[..from.find("\n\t},").unwrap_or(from.len())].lines().skip(1).filter_map(|line| {
                let (key, value) = line.trim().strip_prefix('[')?.split_once("] = ")?;
                Some((key.parse::<u32>().ok()?, value.trim_end_matches(',').to_string()))
            })
        };
        let mut socket = None;
        for (key, value) in numbered("orbitOffsets = {") {
            match (value.parse::<u32>(), socket) {
                (Ok(first), Some(own)) => {
                    let sizes: &mut [u32; 3] = out.offsets.entry(own).or_default();
                    if let Some(place) = sizes.get_mut(key as usize) {
                        *place = first;
                    }
                }
                _ => socket = Some(key),
            }
        }
        out.growths = numbered("blightcoreNotableIndex = {").filter_map(|(id, value)| Some((id, value.parse().ok()?))).collect();
        Ok(out)
    }
}

fn passive_of(row: &LuaTable) -> PassiveWords {
    let own = |name: &str| row.text(name).map(str::to_string);
    let lines = |name: &str| {
        let lines = row.table(name).into_iter().flat_map(|lines| &lines.list).filter_map(LuaLiteral::as_text);
        lines.flat_map(str::lines).map(str::to_string).collect()
    };
    PassiveWords {
        name: own("dn").unwrap_or_default(),
        icon: own("icon"),
        effect: own("activeEffectImage"),
        lines: lines("sd"),
        reminder: lines("reminderText"),
        family: own("overrideType"),
        replaces: own("targetType").map(|kind| TattooTarget {
            kind,
            value: own("targetValue").unwrap_or_default(),
            least_linked: row.number("MinimumConnected").unwrap_or(0.0) as u32,
            legacy: row.is_true("legacy"),
        }),
    }
}

/// The rows of the Config tab in order: section titles, group labels and options, with everything about them that is not code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConfigWords(pub Vec<Map<String, Value>>);

impl ConfigWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let source = text_of(&root.join("Modules/ConfigOptions.lua"))?.replace("\r\n", "\n");
        let table = ["\nlocal configSettings = ", "\nreturn "].into_iter().find_map(|marker| LuaLiteral::table_after(&source, marker));
        let table = table.ok_or_else(|| Error::InvalidPack("no options in ConfigOptions.lua".into()))?;
        let mut facts = Facts::read_pob(root)?;
        table.list.iter().filter_map(LuaLiteral::as_table).map(|row| facts.row(row)).collect::<Result<_>>().map(Self)
    }
}

/// What an option holds until somebody changes it.
pub fn default_in(row: &Map<String, Value>) -> Option<&Value> {
    let listed = row.get("defaultIndex").and_then(Value::as_f64).and_then(|place| row.get("list")?.get((place as usize).checked_sub(1)?)?.get("val"));
    listed.or_else(|| row.get("defaultState"))
}

impl ConfigWords {
    pub fn defaults(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().filter_map(|row| Some((row.get("var")?.as_str()?, default_in(row)?)))
    }

    pub fn default_placeholders(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().filter_map(|row| Some((row.get("var")?.as_str()?, row.get("defaultPlaceholderState")?)))
    }

    /// The choice that a list shows when it names no default.
    pub fn first_choice(&self, name: &str) -> Option<&Value> {
        let row = self.0.iter().find(|row| row.get("var").and_then(Value::as_str) == Some(name))?;
        row.get("list")?.get(0)?.get("val")
    }

    pub fn default_of(&self, name: &str) -> Option<&Value> {
        self.defaults().find(|(own, _)| *own == name).map(|(_, value)| value)
    }
}

fn json_of(value: &LuaLiteral) -> Option<Value> {
    Some(match value {
        LuaLiteral::Bool(own) => json!(own),
        LuaLiteral::Number(own) => json!(own),
        LuaLiteral::Text(own) => json!(own),
        LuaLiteral::Code(own) if own.starts_with("SkillType.") => json!(own.trim_start_matches("SkillType.").trim()),
        LuaLiteral::Table(own) if own.fields.is_empty() => own.list.iter().filter_map(json_of).collect(),
        LuaLiteral::Table(own) => own.fields.iter().filter_map(|(name, value)| Some((name.clone(), json_of(value)?))).collect::<Map<_, _>>().into(),
        LuaLiteral::Nil | LuaLiteral::Code(_) => return None,
    })
}

/// The numbers and lists that PoB's words take from other files.
struct Facts<'a> {
    root: &'a Path,
    modules: String,
    numbers: FxHashMap<String, f64>,
}

impl<'a> Facts<'a> {
    fn read_pob(root: &'a Path) -> Result<Self> {
        let mut numbers = FxHashMap::default();
        let misc = text_of(&root.join("Data/Misc.lua"))?;
        let modules = text_of(&root.join("Modules/Data.lua"))?.replace("\r\n", "\n");
        for (name, value) in LuaLiteral::table_after(&misc, "data.gameConstants =").unwrap_or_default().fields {
            if let LuaLiteral::Number(value) = value {
                numbers.insert(format!("data.gameConstants.{name}"), value);
            }
        }
        for (name, value) in LuaLiteral::table_after(&misc, "data.monsterConstants =").unwrap_or_default().fields {
            if let LuaLiteral::Number(value) = value {
                numbers.insert(format!("data.monsterConstants[\"{name}\"]"), value);
            }
        }
        for (value, level) in LuaLiteral::table_after(&misc, "data.monsterLifeTable =").unwrap_or_default().list.into_iter().zip(1..) {
            if let LuaLiteral::Number(value) = value {
                numbers.insert(format!("data.monsterLifeTable[{level}]"), value);
            }
        }
        for (name, value) in LuaLiteral::table_after(&modules, "\ndata.misc =").unwrap_or_default().fields {
            let value = match value {
                LuaLiteral::Number(value) => Some(value),
                LuaLiteral::Code(code) => Expression::value(&code, &numbers).and_then(|value| value.number()),
                _ => None,
            };
            numbers.extend(value.map(|value| (format!("data.misc.{name}"), value)));
        }
        let bosses = text_of(&root.join("Data/Bosses.lua"))?;
        let bosses: Vec<_> = bosses.split("\nbosses[").skip(1).filter_map(|boss| LuaLiteral::table_after(boss, "] =")).collect();
        for (kind, uber) in [("Pinnacle", false), ("Uber", true)] {
            for (name, field) in [("Armour", "armourMult"), ("Evasion", "evasionMult")] {
                let own: Vec<f64> = bosses.iter().filter(|boss| !uber || boss.is_true("isUber")).filter_map(|boss| boss.number(field)).collect();
                numbers.insert(format!("data.bossStats.{kind}{name}Mean"), 100.0 + own.iter().sum::<f64>() / own.len() as f64);
            }
        }
        Ok(Self { root, modules, numbers })
    }

    fn row(&mut self, row: &LuaTable) -> Result<Map<String, Value>> {
        let mut out = Map::new();
        for (name, value) in &row.fields {
            let value = match value {
                LuaLiteral::Code(code) if code.starts_with("function") || name == "apply" || name == "tooltipFunc" => continue,
                // These tooltips are functions, which PoB's bridge leaves out as well.
                LuaLiteral::Code(code) if name == "tooltip" && !code.contains(['.', '(']) => continue,
                LuaLiteral::Code(code) => Some(self.value(code)?.ok_or_else(|| Error::InvalidPack(format!("cannot read {name} = {code}")))?),
                value => json_of(value),
            };
            out.extend(value.map(|value| (name.clone(), value)));
        }
        Ok(out)
    }

    fn list(&self, file: &str, marker: &str) -> Result<Option<Value>> {
        Ok(LuaLiteral::table_after(&text_of(&self.root.join(file))?, marker).and_then(|table| json_of(&LuaLiteral::Table(table))))
    }

    fn value(&self, code: &str) -> Result<Option<Value>> {
        match code {
            "data.bossSkillsList" => self.list("Data/BossSkills.lua", "bossSkillsList ="),
            "data.mapMods.Prefix" => self.list("Data/ModMap.lua", "\tPrefix ="),
            "data.mapMods.Suffix" => self.list("Data/ModMap.lua", "\tSuffix ="),
            "mercenaryBuildList" => {
                let rows = mercenary_rows(&self.root)?.into_iter().map(|own| json!({ "val": own.text("id"), "label": own.text("name") }));
                Ok(Some(std::iter::once(json!({ "val": "NONE", "label": "None" })).chain(rows).collect()))
            }
            "data.enemyIsBossTooltip" => {
                let words = self.modules.split_once("data.enemyIsBossTooltip = ").and_then(|(_, rest)| Expression::value(rest, &self.numbers));
                Ok(words.map(|own| json!(own.text())))
            }
            _ => Ok(match (code.strip_prefix("SkillType."), Expression::value(code, &self.numbers)) {
                (Some(kind), _) => Some(json!(kind)),
                (None, Some(Expression::Number(own))) => Some(json!(own)),
                (None, own) => own.map(|own| json!(own.text())),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_lines_by_how_much_is_read() {
        let source = "local c=...\nc[\"+1 to \\\"A\\\"\"]={{[1]={name=\"A\"}},nil}\nc[\"half\"]={{[1]={name=\"B\"}},\" rest \"}\nc[\"none\"]={nil,\"none\"}\n";
        let lines = UnreadLines::of_mod_cache(source);
        assert_eq!((lines.partly.iter().map(String::as_str).collect::<Vec<_>>(), lines.unread.iter().map(String::as_str).collect::<Vec<_>>()), (vec!["half"], vec!["none"]));
    }
}
