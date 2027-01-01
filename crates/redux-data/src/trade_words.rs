//! What the trade site can search for, and how its stats read as modifier lines.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::lua_literal::{LuaLiteral, LuaTable};
use crate::{Error, Result};

/// The rolls of a modifier on one category of item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rolls {
    pub min: f64,
    pub max: f64,
    pub sub_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeMod {
    pub key: String,
    pub id: String,
    pub text: String,
    pub on: BTreeMap<String, Rolls>,
    /// The modifier line, where the site words it in another way.
    pub line: Option<String>,
    pub line_for_one: Option<String>,
    pub line_for_more: Option<String>,
    pub sign: Option<String>,
    pub shows_plus: bool,
    pub inverts: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionId {
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteStat {
    pub id: String,
    pub text: String,
    pub options: Vec<(OptionId, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatGroup {
    pub id: String,
    pub entries: Vec<SiteStat>,
}

/// One way the game writes a stat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatForm {
    pub text: String,
    /// The lowest value of each stat, where it is a number.
    pub least: Vec<Option<f64>>,
    pub negates: bool,
    pub canonical_stat: Option<usize>,
    /// Set on the form that the site counts by, with whether that one is negated.
    pub counts_negated: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatLine {
    pub stats: Vec<String>,
    pub forms: Vec<StatForm>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeWords {
    pub mods: BTreeMap<String, Vec<TradeMod>>,
    pub groups: Vec<StatGroup>,
    pub lines: Vec<StatLine>,
    /// The name of each currency by its item type.
    pub currencies: BTreeMap<String, String>,
    /// The supports that Pearl of Tsoatha can grant, in the order of the game's index.
    pub pearl_supports: Vec<String>,
}

const NOT_CATEGORIES: [&str; 5] = ["specialCaseData", "tradeMod", "sign", "usePositiveSign", "invertOnNegative"];

fn table_in(root: &Path, file: &str) -> Result<LuaTable> {
    let path = root.join("Data").join(file);
    let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
    LuaLiteral::table_after(&source.replace("\r\n", "\n"), "\nreturn ").ok_or_else(|| Error::InvalidPack(format!("{}: no table", path.display())))
}

fn tables(own: &LuaTable) -> impl Iterator<Item = &LuaTable> {
    own.list.iter().filter_map(LuaLiteral::as_table)
}

fn trade_mod(key: &str, own: &LuaTable) -> Option<TradeMod> {
    let site = own.table("tradeMod")?;
    let special = own.table("specialCaseData");
    let line = |name: &str| special.and_then(|own| own.text(name)).map(str::to_string);
    let rolls = own.fields.iter().filter(|(name, _)| !NOT_CATEGORIES.contains(&name.as_str())).filter_map(|(name, rolls)| {
        let rolls = rolls.as_table()?;
        Some((name.clone(), Rolls { min: rolls.number("min")?, max: rolls.number("max")?, sub_type: rolls.text("subType").map(str::to_string) }))
    });
    Some(TradeMod {
        key: key.into(),
        id: site.text("id")?.into(),
        text: site.text("text")?.into(),
        on: rolls.collect(),
        line: line("overrideModLine"),
        line_for_one: line("overrideModLineSingular"),
        line_for_more: line("overrideModLinePlural"),
        sign: own.text("sign").map(str::to_string),
        shows_plus: own.is_true("usePositiveSign"),
        inverts: own.is_true("invertOnNegative"),
    })
}

fn stat_group(own: &LuaTable) -> Option<StatGroup> {
    let entry = |own: &LuaTable| {
        let options = own.table("option").and_then(|own| own.table("options")).into_iter().flat_map(tables).filter_map(|option| {
            let id = match option.get("id")? {
                LuaLiteral::Number(own) => OptionId::Number(*own),
                own => OptionId::Text(own.as_text()?.into()),
            };
            Some((id, option.text("text")?.to_string()))
        });
        Some(SiteStat { id: own.text("id")?.into(), text: own.text("text")?.into(), options: options.collect() })
    };
    Some(StatGroup { id: own.text("id")?.into(), entries: own.table("entries").into_iter().flat_map(tables).filter_map(entry).collect() })
}

fn stat_line(own: &LuaTable) -> Option<StatLine> {
    let stats: Vec<String> = own.table("stats")?.list.iter().filter_map(LuaLiteral::as_text).map(str::to_string).collect();
    let form = |own: &LuaTable| {
        let mut out = StatForm { text: own.text("text")?.into(), ..StatForm::default() };
        for change in tables(own).filter(|own| own.text("k").is_some()) {
            match (change.text("k")?, change.get("v")) {
                ("negate" | "negate_and_double", Some(LuaLiteral::Number(own))) if *own == 1.0 => out.negates = true,
                ("canonical_stat", Some(LuaLiteral::Number(own))) => out.canonical_stat = Some(*own as usize),
                ("canonical_line", Some(own)) if *own != LuaLiteral::Bool(false) => out.counts_negated = Some(out.negates),
                _ => {}
            }
        }
        let least = |limit: &LuaTable| match limit.list.first() {
            Some(LuaLiteral::Number(own)) => Some(*own),
            _ => None,
        };
        out.least = own.table("limit").into_iter().flat_map(tables).map(least).collect();
        Some(out)
    };
    let forms = own.list.first().and_then(LuaLiteral::as_table).into_iter().flat_map(tables).filter_map(form).collect();
    Some(StatLine { stats, forms })
}

impl TradeWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let mut out = Self::default();
        for (kind, own) in &table_in(root, "QueryMods.lua")?.fields {
            let mods = own.as_table().into_iter().flat_map(|own| &own.fields).filter_map(|(key, own)| trade_mod(key, own.as_table()?));
            let mut mods: Vec<TradeMod> = mods.collect();
            mods.sort_by(|a, b| a.key.cmp(&b.key));
            out.mods.insert(kind.clone(), mods);
        }
        out.groups = tables(&table_in(root, "TradeSiteStats.lua")?).filter_map(stat_group).collect();
        out.lines = tables(&table_in(root, "StatDescriptions/stat_descriptions.lua")?).filter_map(stat_line).filter(|own| !own.forms.is_empty()).collect();
        for (id, name) in &table_in(root, "CurrencyNames.lua")?.fields {
            out.currencies.extend(name.as_text().map(|name| (id.clone(), name.to_string())));
        }
        if root.join("Data/PearlSupports.lua").is_file() {
            out.pearl_supports = tables(&table_in(root, "PearlSupports.lua")?).map(|own| own.text("baseItemName").unwrap_or_default().into()).collect();
        }
        if out.mods.is_empty() || out.groups.is_empty() || out.lines.is_empty() || out.currencies.is_empty() {
            return Err(Error::InvalidPack(format!("{}: no trade data", root.display())));
        }
        Ok(out)
    }
}
