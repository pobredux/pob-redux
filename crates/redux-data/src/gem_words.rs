//! What the skill lists show about a gem and a skill, which no calculation needs.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::lua_literal::{LuaLiteral, LuaTable};
use crate::{Error, Result};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GemRow {
    pub name: String,
    pub base_name: Option<String>,
    pub kind: Option<String>,
    pub tag_text: Option<String>,
    pub weapons: Option<String>,
    pub family: Option<String>,
    pub tier: Option<i64>,
    pub max_level: Option<u32>,
    pub shares: [f64; 3],
    pub is_vaal: bool,
    pub game_id: String,
    pub variant: Option<String>,
    pub effect: String,
    pub second_effect: Option<String>,
    pub second_name: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillRow {
    pub base_name: Option<String>,
    pub description: Option<String>,
    pub parts: Vec<PartRow>,
    pub stat_sets: Vec<String>,
    pub plus_version_of: Option<String>,
    pub is_lineage: bool,
    pub is_legacy: bool,
    pub is_unlisted: bool,
    pub grants_thorns: bool,
    pub has_global_effect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartRow {
    pub name: String,
    pub stages: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GemWords {
    pub gems: BTreeMap<String, GemRow>,
    pub skills: BTreeMap<String, SkillRow>,
}

/// A name in plain letters, without the marks the game puts around parts of it.
pub fn plain_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut depth = 0;
    for letter in name.chars() {
        match letter {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
            '\u{2022}' => {}
            'ä' => out.push('a'),
            'ö' | 'ó' => out.push('o'),
            'í' => out.push('i'),
            letter => out.push(letter),
        }
    }
    out
}

impl GemWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let text_of = |path: &Path| std::fs::read_to_string(path).map(|text| text.replace("\r\n", "\n")).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())));
        let source = text_of(&root.join("Data/Gems.lua"))?;
        let table = LuaLiteral::table_after(&source, "\nreturn ").ok_or_else(|| Error::InvalidPack("no gems in Gems.lua".into()))?;
        let gems = table.fields.iter().filter_map(|(id, gem)| Some((id.clone(), gem_row(gem.as_table()?)))).collect();
        let mut skills = BTreeMap::new();
        let folder = root.join("Data/Skills");
        let files = std::fs::read_dir(&folder).map_err(|e| Error::InvalidPack(format!("{}: {e}", folder.display())))?;
        for file in files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|kind| kind == "lua")) {
            let source = text_of(&file)?;
            for chunk in source.split("\nskills[\"").skip(1) {
                let Some((id, body)) = chunk.split_once("\"] = {") else { continue };
                let Some(skill) = LuaLiteral::table_after(&format!("{{{body}"), "") else { continue };
                let has_global_effect = body.lines().any(|line| !line.trim_start().starts_with("--") && line.contains("type = \"GlobalEffect\""));
                skills.insert(id.to_string(), SkillRow { has_global_effect, ..skill_row(&skill) });
            }
        }
        Ok(Self { gems, skills })
    }
}

fn gem_row(gem: &LuaTable) -> GemRow {
    let own = |name: &str| gem.text(name).map(str::to_string);
    let tags = gem.table("tags").into_iter().flat_map(|tags| &tags.fields).filter(|(_, on)| *on == LuaLiteral::Bool(true));
    GemRow {
        name: plain_name(gem.text("name").unwrap_or_default()),
        base_name: own("baseTypeName"),
        kind: own("gemType"),
        tag_text: own("tagString"),
        weapons: own("weaponRequirements"),
        family: own("gemFamily"),
        tier: gem.number("Tier").map(|tier| tier as i64),
        max_level: gem.number("naturalMaxLevel").map(|level| level as u32),
        shares: ["reqStr", "reqDex", "reqInt"].map(|name| gem.number(name).unwrap_or(0.0)),
        is_vaal: gem.is_true("vaalGem"),
        game_id: own("gameId").unwrap_or_default(),
        variant: own("variantId"),
        effect: own("grantedEffectId").unwrap_or_default(),
        second_effect: own("secondaryGrantedEffectId"),
        second_name: own("secondaryEffectName"),
        tags: tags.map(|(name, _)| name.clone()).collect(),
    }
}

fn skill_row(skill: &LuaTable) -> SkillRow {
    let own = |name: &str| skill.text(name).map(str::to_string);
    let rows = |name: &str| skill.table(name).into_iter().flat_map(|own| &own.list).filter_map(LuaLiteral::as_table).collect::<Vec<_>>();
    let is_on = |part: &LuaTable, name: &str| !matches!(part.get(name), None | Some(LuaLiteral::Nil | LuaLiteral::Bool(false)));
    SkillRow {
        base_name: own("baseTypeName"),
        description: own("description"),
        parts: rows("parts").into_iter().map(|part| PartRow { name: part.text("name").unwrap_or_default().into(), stages: is_on(part, "stages") }).collect(),
        stat_sets: rows("statSets").into_iter().map(|set| set.text("label").unwrap_or("nil").to_string()).collect(),
        plus_version_of: own("plusVersionOf"),
        is_lineage: skill.is_true("isLineage"),
        is_legacy: skill.is_true("legacy"),
        is_unlisted: skill.is_true("hideFromGemList"),
        grants_thorns: skill.is_true("grantsThornsDamage"),
        has_global_effect: false,
    }
}
