use std::path::Path;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::mod_cache::{LuaParser, LuaVal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AugmentKind {
    Rune,
    SoulCore,
    Idol,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AugmentMods {
    pub slot: String,
    pub kind: AugmentKind,
    pub lines: Vec<(u32, String)>,
    pub bonded: Vec<(u32, String)>,
    pub fits_body: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuneIndex {
    by_name: FxHashMap<String, Vec<AugmentMods>>,
}

impl RuneIndex {
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read_to_string(data_dir.join("ModRunes.lua"))
            .map(|src| Self::parse_lua(&src))
            .unwrap_or_default()
    }

    pub fn parse_lua(src: &str) -> Self {
        let table = src
            .split_once("return ")
            .and_then(|(_, body)| LuaParser::new(body.as_bytes()).parse_val());
        table.map(Self::from_table).unwrap_or_default()
    }

    pub(crate) fn from_table(table: LuaVal) -> Self {
        let LuaVal::Table(runes) = table else {
            return Self::default();
        };
        let by_name = runes
            .into_iter()
            .filter_map(|(name, slots)| match slots {
                LuaVal::Table(slots) => Some((name?, slots.into_iter().filter_map(augment_mods).collect())),
                _ => None,
            })
            .collect();
        Self { by_name }
    }

    pub fn get(&self, name: &str) -> Option<&[AugmentMods]> {
        self.by_name.get(name).map(Vec::as_slice)
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

fn augment_mods((slot, mods): (Option<String>, LuaVal)) -> Option<AugmentMods> {
    let LuaVal::Table(fields) = mods else {
        return None;
    };
    let field = |name: &str| fields.iter().find(|(k, _)| k.as_deref() == Some(name)).map(|(_, v)| v);
    let kind = match field("type") {
        Some(LuaVal::Str(s)) if s == "Rune" => AugmentKind::Rune,
        Some(LuaVal::Str(s)) if s == "SoulCore" => AugmentKind::SoulCore,
        Some(LuaVal::Str(s)) if s == "Idol" => AugmentKind::Idol,
        _ => AugmentKind::Other,
    };
    let flag = |name: &str| matches!(field(name), Some(LuaVal::Bool(true)));
    let fits_body = flag("canSocketInChakraSlots") && !flag("isSocketBound");
    let bonded = match field("bonded") {
        Some(LuaVal::Table(bonded)) => ordered_lines(bonded),
        _ => Vec::new(),
    };
    Some(AugmentMods { slot: slot?, kind, lines: ordered_lines(&fields), bonded, fits_body })
}

fn ordered_lines(fields: &[(Option<String>, LuaVal)]) -> Vec<(u32, String)> {
    let orders: Vec<u32> = fields
        .iter()
        .find_map(|(k, v)| match v {
            LuaVal::Table(t) if k.as_deref() == Some("statOrder") => Some(t),
            _ => None,
        })
        .into_iter()
        .flatten()
        .filter_map(|(_, v)| match v {
            LuaVal::Num(n) => Some((n * 1000.0).round() as u32),
            _ => None,
        })
        .collect();
    fields
        .iter()
        .filter_map(|(k, v)| match v {
            LuaVal::Str(line) if k.is_none() => Some(line.clone()),
            _ => None,
        })
        .enumerate()
        .map(|(i, line)| (orders.get(i).copied().unwrap_or(0), line))
        .collect()
}
