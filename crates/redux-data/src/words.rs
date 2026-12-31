//! What the interface shows and no calculation needs: labels, tooltips and which lines have no meaning.

use std::collections::BTreeSet;
use std::path::Path;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::lua_literal::{Expression, LuaLiteral, LuaTable};
use crate::{Error, Result};

fn text_of(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))
}

/// Modifier lines that calculations read in part or not at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnreadLines {
    pub partly: BTreeSet<String>,
    pub unread: BTreeSet<String>,
}

impl UnreadLines {
    pub fn read_pob(root: &Path) -> Result<Self> {
        Ok(Self::of_mod_cache(&text_of(&root.join("Data/ModCache.lua"))?))
    }

    fn of_mod_cache(source: &str) -> Self {
        let mut out = Self::default();
        for row in source.lines().filter_map(|row| row.strip_prefix("c[\"")) {
            let Some((line, entry)) = row.split_once("\"]={") else { continue };
            let line = line.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\");
            if entry.starts_with("nil,") {
                out.unread.insert(line);
            } else if !entry.trim_end().ends_with(",nil}") {
                out.partly.insert(line);
            }
        }
        out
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
fn default_in(row: &Map<String, Value>) -> Option<&Value> {
    let listed = row.get("defaultIndex").and_then(Value::as_f64).and_then(|place| row.get("list")?.get((place as usize).checked_sub(1)?)?.get("val"));
    listed.or_else(|| row.get("defaultState"))
}

impl ConfigWords {
    pub fn defaults(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().filter_map(|row| Some((row.get("var")?.as_str()?, default_in(row)?)))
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
                let builds = LuaLiteral::table_after(&text_of(&self.root.join("Data/MercenaryBuilds.lua"))?, "\nreturn ").unwrap_or_default();
                let rows = builds.list.iter().filter_map(LuaLiteral::as_table).map(|own| json!({ "val": own.text("id"), "label": own.text("name") }));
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
