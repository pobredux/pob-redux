use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::calc_sections::colour_texts;
use crate::display_stats::{display_stats, DisplayStat};
use crate::lua_literal::LuaLiteral;
use crate::{Error, Result};

/// The numbers a player can put in the sidebar or the overview.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarWords {
    pub player: Vec<SidebarStat>,
    pub minion: Vec<SidebarStat>,
    pub player_rows: Vec<DisplayStat>,
    pub minion_rows: Vec<DisplayStat>,
    /// The colour codes by name.
    pub colours: BTreeMap<String, String>,
    /// The lowest area level of each act.
    pub act_starts: BTreeMap<i64, i64>,
    pub last_story_level: i64,
    /// The gold for a refunded passive at each character level.
    pub refund_prices: Vec<f64>,
    /// The stats that passives can be scored by.
    pub power_stats: Vec<PowerStat>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerStat {
    pub stat: Option<String>,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarStat {
    pub stat: String,
    pub label: String,
    pub format: Option<String>,
    pub is_percent: bool,
    pub is_multiplier: bool,
}

impl SidebarWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let path = root.join("Modules/BuildDisplayStats.lua");
        let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
        let source = without_block_comments(&source);
        let globals = root.join("Data/Global.lua");
        let globals = std::fs::read_to_string(&globals).map_err(|e| Error::InvalidPack(format!("{}: {e}", globals.display())))?;
        let own = Self {
            player: stats_in(&source, "local displayStats = {"),
            minion: stats_in(&source, "local minionDisplayStats = {"),
            player_rows: display_stats(&source, "local displayStats = {"),
            minion_rows: display_stats(&source, "local minionDisplayStats = {"),
            colours: colour_texts(&globals),
            refund_prices: refund_prices(root)?,
            power_stats: power_stats(root)?,
            ..story_levels(root)?
        };
        if own.player.is_empty() || own.minion.is_empty() || own.player_rows.is_empty() || own.minion_rows.is_empty() {
            return Err(Error::InvalidPack(format!("{}: no sidebar stats", path.display())));
        }
        Ok(own)
    }
}

/// Numbers PoB calculates but leaves out of its own list, each with the stat it follows.
const MORE_POWER_STATS_POE2: &[(&str, &str, &str)] = &[
    ("Speed", "AreaOfEffectMod", "Area of Effect"),
    ("ShockChance", "HeavyStunBuildupAvg", "Stun Buildup"),
    ("HeavyStunBuildupAvg", "FreezeBuildupAvg", "Freeze Buildup"),
    ("FreezeBuildupAvg", "ElectrocuteBuildupAvg", "Electrocute Buildup"),
    ("ElectrocuteBuildupAvg", "PinBuildupAvg", "Pin Buildup"),
    ("Spirit", "StunThreshold", "Stun Threshold"),
    ("StunThreshold", "AilmentThreshold", "Ailment Threshold"),
];
const MORE_POWER_STATS_POE1: &[(&str, &str, &str)] =
    &[("Speed", "AreaOfEffectMod", "Area of Effect"), ("ShockChance", "EnemyStunDuration", "Enemy Stun Duration")];

fn power_stats(root: &Path) -> Result<Vec<PowerStat>> {
    let path = root.join("Modules/Data.lua");
    let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
    let list = LuaLiteral::table_after(&source, "data.powerStatList =").unwrap_or_default().list;
    let rows = list.iter().filter_map(LuaLiteral::as_table).filter(|own| !own.is_true("ignoreForNodes"));
    let mut out: Vec<_> = rows.filter_map(|own| Some(PowerStat { stat: own.text("stat").map(str::to_string), label: own.text("label")?.into() })).collect();
    let of_player = LuaLiteral::table_after(&source, "minionNonApplicableStats =").unwrap_or_default();
    let of_minion: Vec<_> = out
        .iter()
        .filter_map(|own| {
            let stat = own.stat.as_deref().filter(|stat| !stat.contains("DPS") && !of_player.is_true(stat))?;
            Some(PowerStat { stat: Some(format!("Minion{stat}")), label: format!("Minion {}", own.label) })
        })
        .collect();
    out.extend(of_minion);
    let more = if out.iter().any(|own| own.stat.as_deref() == Some("Spirit")) { MORE_POWER_STATS_POE2 } else { MORE_POWER_STATS_POE1 };
    for (after, stat, label) in more {
        let at = out.iter().rposition(|own| own.stat.as_deref() == Some(*after)).map_or(out.len(), |at| at + 1);
        if !out.iter().any(|own| own.stat.as_deref() == Some(*stat)) {
            out.insert(at, PowerStat { stat: Some((*stat).into()), label: (*label).into() });
        }
    }
    if out.is_empty() {
        return Err(Error::InvalidPack(format!("{}: no stats to score passives by", path.display())));
    }
    Ok(out)
}

fn refund_prices(root: &Path) -> Result<Vec<f64>> {
    let path = root.join("Data/Misc.lua");
    let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
    let list = source.split_once("data.goldRespecPrices = {").and_then(|(_, rest)| rest.split_once('}')).map_or("", |(list, _)| list);
    Ok(list.split(',').filter_map(|own| own.trim().parse().ok()).collect())
}

/// Story areas are named after their act: PoE2 `G<act>_`, PoE1 `<part>_<act>_`.
fn is_story_area(id: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let mut parts = id.split('_');
    let (first, second) = (parts.next().unwrap_or_default(), parts.next());
    let of_poe2 = first.strip_prefix('G').is_some_and(digits) && second.is_some();
    (of_poe2 || digits(first) && second.is_some_and(digits) && parts.next().is_some()) && !id.contains("town")
}

fn story_levels(root: &Path) -> Result<SidebarWords> {
    let path = root.join("Data/WorldAreas.lua");
    let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
    let mut out = SidebarWords::default();
    for area in source.split("\nworldAreas[\"").skip(1) {
        let number = |name: &str| area.split_once(&format!("\n\t{name} = "))?.1.split(',').next()?.trim().parse::<i64>().ok();
        let (Some(act), Some(level)) = (number("act"), number("level")) else { continue };
        if act <= 10 && level > 1 && area.split_once('"').is_some_and(|(id, _)| is_story_area(id)) {
            let start = out.act_starts.entry(act).or_insert(level);
            *start = level.min(*start);
            out.last_story_level = out.last_story_level.max(level);
        }
    }
    Ok(out)
}

fn without_block_comments(source: &str) -> String {
    let mut parts = source.split("--[[");
    let mut out = parts.next().unwrap_or_default().to_string();
    parts.filter_map(|part| part.split_once("]]")).for_each(|(_, rest)| out.push_str(rest));
    out
}

/// The rows with one whole number and a label; a row for a part of a stat, or without its number, cannot be picked.
fn stats_in(source: &str, start: &str) -> Vec<SidebarStat> {
    let rows = source.lines().skip_while(|line| line.trim() != start).skip(1).take_while(|line| line.trim_end() != "}");
    let row = |line: &str| {
        let value = |name: &str| line.split_once(&format!(" {name} = ")).map(|(_, rest)| rest);
        let text = |name: &str| value(name)?.strip_prefix('"')?.split('"').next().map(str::to_string);
        let is_on = |name: &str| value(name).is_some_and(|rest| rest.starts_with("true"));
        if value("childStat").is_some() || is_on("hideStat") {
            return None;
        }
        Some(SidebarStat { stat: text("stat")?, label: text("label")?, format: text("fmt"), is_percent: is_on("pc"), is_multiplier: is_on("mod") })
    };
    rows.filter(|line| line.trim_start().starts_with('{')).filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_block_comments() {
        assert_eq!(without_block_comments("a --[[ b\n--]] c --[[ d ]]e"), "a  c e");
    }

    #[test]
    fn reads_the_rows_that_can_be_picked() {
        let source = "local displayStats = {\n\t{ stat = \"Speed\", label = \"Rate\", fmt = \".2f\", pc = true, condFunc = function(v,o) return v end },\n\t{ },\n\t{ stat = \"MainHand\", childStat = \"Accuracy\", label = \"MH\" },\n\t{ stat = \"X\", hideStat = true, label = \"X\" },\n}\nlocal other = {\n\t{ stat = \"Y\", label = \"Y\" },\n}\n";
        let own = stats_in(source, "local displayStats = {");
        assert_eq!(own, [SidebarStat { stat: "Speed".into(), label: "Rate".into(), format: Some(".2f".into()), is_percent: true, is_multiplier: false }]);
    }
}
