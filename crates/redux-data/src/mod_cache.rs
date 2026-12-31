use std::path::Path;

use redux_core::Game;
use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CachedItemTest {
    pub slot: String,
    pub search: Option<String>,
    pub rarity: Option<String>,
    pub name: Option<String>,
    pub both_slots: bool,
    pub neg: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CachedTag {
    Condition { var: String, neg: bool },
    AnyCondition { vars: Vec<String>, neg: bool },
    SlotName { slots: Vec<String> },
    PerStat { stat: String, div: f64, limit: Option<f64> },
    PercentStat { stat: String, percent: f64 },
    TotalLimit(f64),
    SharedLimit { limit: f64, key: u32 },
    LimitVar(String),
    Ramp { from: (f32, f32), to: (f32, f32) },
    Multiplier { var: String, div: f64, limit: Option<f64> },
    MultiplierThreshold { var: String, threshold: f64, upper: bool },
    StatThreshold { stat: String, threshold: f64, upper: bool },
    StatCompare { stat: String, other: String, upper: bool },
    SkillType { skill_type: u32, neg: bool },
    SkillName { names: Vec<String>, neg: bool },
    Item(CachedItemTest),
    MinionSide,
    AllySide,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedMod {
    pub name: String,
    pub ty: String,
    #[serde(with = "crate::stored::endless")]
    pub value: f64,
    pub flags: u64,
    pub keyword_flags: u64,
    pub tags: Vec<CachedTag>,
    pub only_allies: bool,
}

pub const ALLY_LINE: &str = "ally: ";
pub const HIDDEN_MINION: &str = "HiddenMonster";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedModEntry {
    pub text: String,
    pub mods: Vec<CachedMod>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModCacheIndex {
    pub entries: Vec<CachedModEntry>,
    pub inert_lines: Vec<String>,
}

impl ModCacheIndex {
    pub fn load_from_lua_file(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let src = std::fs::read_to_string(path)?;
        Ok(Self::parse_lua(&src))
    }

    // PoB's cache only holds lines from the current game data and parses older ones live.
    pub fn with_older_lines(mut self, game: Game) -> Self {
        let older = Self::parse_lua(match game {
            Game::Poe1 => include_str!("../data/mod_cache_poe1.lua"),
            Game::Poe2 => include_str!("../data/mod_cache_poe2.lua"),
        });
        let known: rustc_hash::FxHashSet<&str> = older.entries.iter().map(|e| e.text.as_str()).collect();
        self.entries.retain(|e| !known.contains(e.text.as_str()));
        self.entries.extend(older.entries);
        self
    }

    pub fn parse_lua(src: &str) -> Self {
        let mut entries = Vec::new();
        let mut inert_lines = Vec::new();
        for raw_line in src.lines() {
            let line = raw_line.trim();
            let Some(after_prefix) = line.strip_prefix("c[\"") else {
                continue;
            };
            let mut p = LuaParser::new(after_prefix.as_bytes());
            let Some(key) = p.read_quoted_tail() else {
                continue;
            };
            if !after_prefix.ends_with(",nil}") {
                inert_lines.push(key);
                continue;
            }
            if !p.consume_str("]={") {
                continue;
            }
            let Some(LuaVal::Table(mods_tbl)) = p.parse_val() else {
                continue;
            };
            let mut mods = Vec::new();
            let in_presence = key.to_ascii_lowercase().contains("in your presence");
            for (_, v) in mods_tbl {
                if let LuaVal::Table(fields) = v {
                    mods.extend(unpack_table_mod(&fields));
                    mods.extend(minion_skill_copy(&fields));
                    if let Some(cm) = extract_cached_mod(&fields) {
                        mods.extend(player_copy(&cm));
                        let shared = ally_copy(&fields);
                        if in_presence {
                            mods.extend(shared.map(|mut m| {
                                m.tags.push(CachedTag::Condition { var: HIDDEN_MINION.into(), neg: true });
                                m.only_allies = false;
                                m
                            }));
                            if cm.only_allies {
                                continue;
                            }
                        } else {
                            mods.extend(shared);
                        }
                        match either_flag(&fields) {
                            0 => mods.push(cm),
                            either => mods.extend(
                                (0..u64::BITS)
                                    .map(|bit| 1u64 << bit)
                                    .filter(|bit| either & bit != 0)
                                    .map(|bit| CachedMod { flags: cm.flags | bit, ..cm.clone() }),
                            ),
                        }
                    }
                }
            }
            if mods.is_empty() {
                inert_lines.push(key);
            } else {
                let mut key = key;
                if mods.iter().any(|m| m.only_allies) {
                    let own: Vec<CachedMod> =
                        mods.iter().filter(|m| !m.only_allies && !m.name.starts_with("Minion:")).cloned().collect();
                    if !own.is_empty() {
                        entries.push(CachedModEntry { text: key.clone(), mods: own });
                    }
                    key.insert_str(0, ALLY_LINE);
                }
                if let Some(text) = nearby_wording(&key) {
                    entries.push(CachedModEntry { text, mods: mods.clone() });
                }
                entries.push(CachedModEntry { text: key, mods });
            }
        }
        Self {
            entries,
            inert_lines,
        }
    }
}

fn nearby_wording(line: &str) -> Option<String> {
    let (before, after) = line.split_once(" within ")?;
    let (distance, rest) = after.split_once(' ')?;
    distance.parse::<f64>().ok()?;
    let rest = rest.strip_prefix("metres").or_else(|| rest.strip_prefix("metre"))?;
    let start = before.rfind(' ').map_or(0, |i| i + 1);
    Some(format!("{}nearby {}{rest}", &before[..start], &before[start..]))
}

fn unpack_table_mod(fields: &[(Option<String>, LuaVal)]) -> Vec<CachedMod> {
    let text = |name: &str| {
        fields.iter().find_map(|(k, v)| match v {
            LuaVal::Str(s) if k.as_deref() == Some(name) => Some(s.as_str()),
            _ => None,
        })
    };
    let value = fields.iter().find(|(k, _)| k.as_deref() == Some("value")).map(|(_, v)| v);
    let rewritten = |name: String, ty: &str, number: f64| {
        let own = fields.iter().map(|(k, v)| match k.as_deref() {
            Some("name") => (k.clone(), LuaVal::Str(name.clone())),
            Some("type") => (k.clone(), LuaVal::Str(ty.to_string())),
            Some("value") => (k.clone(), LuaVal::Num(number)),
            _ => (k.clone(), v.clone()),
        });
        extract_cached_mod(&own.collect::<Vec<_>>())
    };
    let number = |table: &[(Option<String>, LuaVal)], name: &str| {
        table.iter().find_map(|(k, v)| match v {
            LuaVal::Num(n) if k.as_deref() == Some(name) => Some(*n),
            _ => None,
        })
    };
    match (text("name"), value) {
        (Some("Keystone"), Some(LuaVal::Str(keystone))) => {
            let granted = rewritten(format!("{KEYSTONE}{keystone}"), "FLAG", 1.0);
            granted.filter(|m| !m.tags.is_empty()).into_iter().collect()
        }
        (Some("ExtraSkillMod"), Some(LuaVal::Table(table))) => crit_triggered_skill(fields, table).into_iter().collect(),
        (Some("MovementSpeedFromEvasion"), Some(LuaVal::Table(table))) => {
            let (Some(base), Some(div), Some(limit)) = (number(table, "base"), number(table, "div"), number(table, "limit")) else {
                return Vec::new();
            };
            let stat = "MovementSpeedFromEvasion".to_string();
            let scaling = rewritten(stat.clone(), "INC", 1.0).map(|mut m| {
                m.tags.push(CachedTag::PerStat { stat: "Evasion".to_string(), div, limit: Some(limit - base) });
                m
            });
            rewritten(stat, "INC", base).into_iter().chain(scaling).collect()
        }
        (Some("ExplodeMod"), Some(LuaVal::Table(table))) => {
            let kind = table.iter().find_map(|(k, v)| match v {
                LuaVal::Str(s) if k.as_deref() == Some("type") => Some(s.as_str()),
                _ => None,
            });
            let percent = number(table, "chance").map(|chance| chance * 100.0).or_else(|| number(table, "value"));
            let (Some(kind), Some(amount), Some(percent)) = (kind, number(table, "amount"), percent) else {
                return Vec::new();
            };
            let amount = rewritten(format!("Explode{kind}"), "BASE", amount);
            amount.into_iter().chain(rewritten(format!("Explode{kind}Chance"), "BASE", percent)).collect()
        }
        (Some("SkillData"), Some(LuaVal::Table(table)))
            if table.iter().any(|(_, v)| matches!(v, LuaVal::Str(s) if s == "decay")) =>
        {
            number(table, "value").and_then(|dps| rewritten("SkillDecay".to_string(), "BASE", dps)).into_iter().collect()
        }
        (Some("SkillData"), Some(LuaVal::Table(table)))
            if table.iter().any(|(_, v)| matches!(v, LuaVal::Str(s) if s == "ManaReservationPercentForced")) =>
        {
            let forced = number(table, "value");
            forced.and_then(|pct| rewritten("ManaReservationPercentForced".to_string(), "BASE", pct)).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

pub const KEYSTONE: &str = "Keystone:";

fn crit_triggered_skill(fields: &[(Option<String>, LuaVal)], granted: &[(Option<String>, LuaVal)]) -> Option<CachedMod> {
    let table = |fields: &[(Option<String>, LuaVal)], name: &str| {
        fields.iter().find_map(|(k, v)| match v {
            LuaVal::Table(inner) if k.as_deref() == Some(name) => Some(inner.clone()),
            _ => None,
        })
    };
    let data = table(&table(granted, "mod")?, "value")?;
    let on_crit = data.iter().any(|(k, v)| k.as_deref() == Some("key") && matches!(v, LuaVal::Str(key) if key == "triggerOnCrit"));
    let skill = fields.iter().find_map(|(k, tag)| match (k, tag) {
        (None, LuaVal::Table(tag)) => tag.iter().find_map(|(k, v)| match v {
            LuaVal::Str(id) if k.as_deref() == Some("skillId") => Some(id.clone()),
            _ => None,
        }),
        _ => None,
    });
    skill.filter(|_| on_crit).map(|id| CachedMod {
        name: format!("TriggerOnCrit:{id}"),
        ty: "FLAG".to_string(),
        value: 1.0,
        flags: 0,
        keyword_flags: 0,
        tags: Vec::new(),
        only_allies: false,
    })
}

fn extract_cached_mod(fields: &[(Option<String>, LuaVal)]) -> Option<CachedMod> {
    let mut name = None;
    let mut ty = None;
    let mut value = None;
    let mut flags = 0u64;
    let mut keyword_flags = 0u64;
    let mut tags = Vec::new();
    let mut gem_property = None;
    let mut wrapped = None;

    for (k, v) in fields {
        match k.as_deref() {
            Some("name") => {
                if let LuaVal::Str(s) = v {
                    name = Some(s.clone());
                }
            }
            Some("type") => {
                if let LuaVal::Str(s) = v {
                    ty = Some(s.clone());
                }
            }
            Some("value") => match v {
                LuaVal::Num(n) => value = Some(*n),
                LuaVal::Bool(b) => value = Some(if *b { 1.0 } else { 0.0 }),
                LuaVal::Str(s) => {
                    if let Ok(n) = s.parse::<f64>() {
                        value = Some(n);
                    }
                }
                LuaVal::Table(t) => {
                    let field = |name: &str| t.iter().find(|(k, _)| k.as_deref() == Some(name)).map(|(_, v)| v);
                    match field("mod") {
                        Some(LuaVal::Table(inner)) => {
                            let mut inner = if fields.iter().any(|(_, v)| matches!(v, LuaVal::Str(s) if s == "MinionModifier")) {
                                minion_side(inner, field("type"))?
                            } else {
                                extract_cached_mod(inner)?
                            };
                            inner.only_allies |= field("onlyAllies").is_some();
                            if name.as_deref() == Some(ABYSSAL_GRANT) {
                                if field("applyToEnemy").is_some() {
                                    inner = enemy_side(inner, Vec::new(), 0, 0);
                                }
                                if field("unscalable").is_none() {
                                    inner.name = format!("AbyssalScaled:{}", inner.name);
                                }
                            }
                            wrapped = Some(inner);
                        }
                        _ if name.as_deref() == Some(ABYSSAL_CONDITION) => {
                            let Some(LuaVal::Str(condition)) = field("condition") else {
                                return None;
                            };
                            let var = condition.trim_start_matches("Condition:");
                            let side = if field("applyToEnemy").is_some() { "Enemy:" } else { "" };
                            let name = if condition == "NeverCrit" { format!("{side}{var}") } else { format!("{side}Condition:{var}") };
                            wrapped = Some(CachedMod {
                                name,
                                ty: "FLAG".to_string(),
                                value: 1.0,
                                flags: 0,
                                keyword_flags: 0,
                                tags: Vec::new(),
                                only_allies: false,
                            });
                        }
                        _ => gem_property = Some(extract_gem_property(t)?),
                    }
                }
                LuaVal::Nil => return None,
            },
            Some("flags") => {
                if let LuaVal::Num(n) = v {
                    flags = (*n).max(0.0) as u64;
                }
            }
            Some("keywordFlags") => {
                if let LuaVal::Num(n) = v {
                    keyword_flags = (*n).max(0.0) as u64;
                }
            }
            None => {
                if let LuaVal::Table(tag_fields) = v {
                    if is_named_type(tag_fields, "SocketedIn") && is_named(fields, "ExtraSkillMod") {
                        let keyword = tag_fields.iter().find_map(|(k, v)| match (k.as_deref(), v) {
                            (Some("keyword"), LuaVal::Str(word)) => Some(word.as_str()),
                            _ => None,
                        });
                        let var = format!("{SOCKETED_GEM}{}", keyword.unwrap_or_default());
                        tags.push(CachedTag::Condition { var, neg: false });
                        continue;
                    }
                    let tag = extract_tag(tag_fields);
                    let doubles = matches!(&tag, CachedTag::Multiplier { var, .. } if var.ends_with("Doubled"));
                    if !doubles && !is_named_type(tag_fields, "ModFlagOr") && !is_named_type(tag_fields, "SlotNumber") && !is_global_effect(tag_fields) && !only_requires_player(tag_fields) {
                        tags.push(tag);
                    }
                    tags.extend(total_limit(tag_fields));
                    tags.extend(tag_fields.iter().find_map(|(key, value)| match (key.as_deref(), value) {
                        (Some("limitVar"), LuaVal::Str(var)) => Some(CachedTag::LimitVar(var.clone())),
                        _ => None,
                    }));
                }
            }
            _ => {}
        }
    }

    let mut name = name?;
    if let Some(mut inner) = wrapped {
        if inner.name == "AbyssalWasted" {
            inner.name.insert_str(0, "Condition:");
            inner.tags.clear();
        }
        return match name.as_str() {
            "EnemyModifier" => Some(enemy_side(inner, tags, flags, keyword_flags)),
            "MinionModifier" => {
                inner.tags.splice(0..0, tags);
                Some(inner)
            }
            "MercenaryModifier" => {
                if inner.name.starts_with("Minion:") {
                    inner = player_copy(&inner)?;
                }
                inner.name.insert_str(0, "Mercenary:");
                tags.push(CachedTag::MinionSide);
                inner.tags.splice(0..0, tags);
                Some(inner)
            }
            "ArchonGrant" => {
                inner.name.insert_str(0, "ArchonGrant:");
                Some(inner)
            }
            "ExtraAura" => {
                inner.tags.extend(tags);
                Some(inner)
            }
            "ExtraSkillMod" if grants_global_effect(fields) => None,
            "ExtraSkillMod" if tags.is_empty() => Some(inner),
            "ExtraSkillMod" if matches!(&tags[0], CachedTag::Condition { var, .. } if var.starts_with(SOCKETED_GEM)) => {
                inner.tags.splice(0..0, tags);
                Some(inner)
            }
            ABYSSAL_GRANT | ABYSSAL_CONDITION => {
                inner.tags.push(CachedTag::Condition { var: "EnemyAbyssalWasted".to_string(), neg: false });
                inner.tags.extend(tags);
                Some(inner)
            }
            "ExtraAuraEffect" => {
                inner.name = format!("AuraGrant:{}", inner.name);
                tags.push(CachedTag::MinionSide);
                inner.tags.splice(0..0, tags);
                Some(inner)
            }
            "GrantReservedLifeAsAura" | "GrantReservedManaAsAura" => {
                let stat = if name.contains("Life") { "LifeReserved" } else { "ManaReserved" };
                let share = share_of(stat, &mut inner);
                inner.tags.push(share);
                inner.tags.extend(tags);
                Some(inner)
            }
            _ => None,
        };
    }
    let mut ty = ty?;
    if let Some((property, v)) = gem_property {
        if name != "GemProperty" {
            return None;
        }
        name = format!("{name}:{property}");
        ty = "BASE".to_string();
        value = Some(v);
    }
    let value = value?;
    if !matches!(ty.as_str(), "BASE" | "INC" | "MORE" | "FLAG" | "OVERRIDE" | "CHANCE" | "MAX" | "MIN") {
        return None;
    }
    Some(CachedMod {
        name,
        ty,
        value,
        flags,
        keyword_flags,
        tags,
        only_allies: false,
    })
}

pub const SOCKETED_GEM: &str = "SocketedGem:";
const ABYSSAL_GRANT: &str = "AbyssalWastingAlsoGrants";
const ABYSSAL_CONDITION: &str = "AbyssalWastingImpliesCondition";
const CREATES_COMPANION: u32 = 219;
const MINION_KIND: &str = "MinionType:";

// Tags that name the player inside a minion modifier describe the summoner.
fn minion_side(fields: &[(Option<String>, LuaVal)], kind: Option<&LuaVal>) -> Option<CachedMod> {
    let actor = |v: &LuaVal| match v {
        LuaVal::Table(tag) => tag.iter().any(|(k, v)| {
            k.as_deref() == Some("actor") && matches!(v, LuaVal::Str(s) if s == "parent" || s == "player")
        }),
        _ => false,
    };
    let (summoner, own): (Vec<_>, Vec<_>) = fields.iter().cloned().partition(|(k, v)| k.is_none() && actor(v));
    let mut inner = extract_cached_mod(&own)?;
    let mut tags: Vec<CachedTag> = Vec::new();
    for (_, tag) in summoner {
        if let LuaVal::Table(mut tag) = tag {
            tag.retain(|(k, _)| k.as_deref() != Some("actor"));
            tags.push(extract_tag(&tag));
            tags.extend(total_limit(&tag));
        }
    }
    tags.push(CachedTag::MinionSide);
    if let Some(LuaVal::Str(kind)) = kind {
        tags.push(CachedTag::Condition { var: format!("{MINION_KIND}{kind}"), neg: false });
    }
    tags.append(&mut inner.tags);
    Some(CachedMod { name: format!("Minion:{}", inner.name), tags, ..inner })
}

fn player_copy(m: &CachedMod) -> Option<CachedMod> {
    let companion = |t: &CachedTag| matches!(t, CachedTag::SkillType { skill_type: CREATES_COMPANION, neg: false });
    if m.name == "Minion:Damage" && m.tags.iter().any(companion) {
        let tags = m.tags.iter().filter(|t| !companion(t) && !matches!(t, CachedTag::MinionSide)).cloned().collect();
        return Some(CachedMod { name: "CompanionDamage".into(), tags, ..m.clone() });
    }
    let name = match m.name.as_str() {
        "Minion:Damage" => "MinionDamage",
        "Minion:Speed" => "MinionSpeed",
        _ => return None,
    };
    let tags = m.tags.iter().filter(|t| !matches!(t, CachedTag::MinionSide)).cloned().collect();
    Some(CachedMod { name: name.into(), tags, ..m.clone() })
}

// Counting whole units rounds the share down, as PoB does before it hands the aura out.
fn share_of(stat: &str, grant: &mut CachedMod) -> CachedTag {
    let share = std::mem::replace(&mut grant.value, 1.0);
    CachedTag::PerStat { stat: stat.into(), div: 1.0 / share, limit: None }
}

fn ally_copy(fields: &[(Option<String>, LuaVal)]) -> Option<CachedMod> {
    let reserved = ["Life", "Mana"].into_iter().find(|pool| is_named(fields, &format!("GrantReserved{pool}AsAura")));
    if reserved.is_none() && !is_named(fields, "ExtraAura") {
        return None;
    }
    let mut shared = as_minion_modifier(fields)?;
    if let Some(side) = shared.tags.iter_mut().find(|tag| matches!(tag, CachedTag::MinionSide)) {
        *side = CachedTag::AllySide;
    }
    if let Some(pool) = reserved {
        let share = share_of(&format!("{pool}Reserved"), &mut shared);
        shared.tags.insert(0, share);
    }
    Some(shared)
}

fn minion_skill_copy(fields: &[(Option<String>, LuaVal)]) -> Option<CachedMod> {
    let tagged = fields.iter().any(|(k, v)| k.is_none() && matches!(v, LuaVal::Table(_)));
    (is_named(fields, "ExtraSkillMod") && (!tagged || grants_global_effect(fields))).then(|| as_minion_modifier(fields))?
}

fn spaced_skill_name(id: &str) -> String {
    let mut name = String::new();
    for c in id.trim_end_matches("Player").chars() {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push(' ');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

fn is_named_type(fields: &[(Option<String>, LuaVal)], ty: &str) -> bool {
    fields.iter().any(|(k, v)| k.as_deref() == Some("type") && matches!(v, LuaVal::Str(s) if s == ty))
}

fn either_flag(fields: &[(Option<String>, LuaVal)]) -> u64 {
    fields
        .iter()
        .filter_map(|(k, v)| match (k, v) {
            (None, LuaVal::Table(tag)) if is_named_type(tag, "ModFlagOr") => Some(tag),
            _ => None,
        })
        .flatten()
        .find_map(|(k, v)| match (k.as_deref(), v) {
            (Some("modFlags"), LuaVal::Num(n)) => Some(n.max(0.0) as u64),
            _ => None,
        })
        .unwrap_or(0)
}

fn is_named(fields: &[(Option<String>, LuaVal)], name: &str) -> bool {
    fields.iter().any(|(k, v)| k.as_deref() == Some("name") && matches!(v, LuaVal::Str(s) if s == name))
}

fn as_minion_modifier(fields: &[(Option<String>, LuaVal)]) -> Option<CachedMod> {
    let shared: Vec<_> = fields
        .iter()
        .map(|(k, v)| match k.as_deref() {
            Some("name") => (k.clone(), LuaVal::Str("MinionModifier".into())),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    extract_cached_mod(&shared)
}

const PLAYER_CONDITION: &str = "Player:";

fn enemy_side(inner: CachedMod, outer_tags: Vec<CachedTag>, flags: u64, keyword_flags: u64) -> CachedMod {
    let crit = matches!(inner.name.as_str(), "CritChance" | "CritMultiplier");
    let enemy_var = |var: String| {
        // "While you are Chilled" and "while you have a Totem" ask about the player; the enemy holds the modifier.
        let own = var.strip_prefix("Enemy").unwrap_or(&var);
        if crit && matches!(own, "Chilled" | "HaveTotem") {
            own.to_string()
        } else if let Some(own) = var.strip_prefix(PLAYER_CONDITION) {
            own.to_string()
        } else if var.starts_with("Enemy") {
            var
        } else {
            format!("Enemy{var}")
        }
    };
    let own_tags = inner.tags.into_iter().map(|tag| match tag {
        CachedTag::Condition { var, neg } => CachedTag::Condition { var: enemy_var(var), neg },
        CachedTag::AnyCondition { vars, neg } => CachedTag::AnyCondition {
            vars: vars.into_iter().map(enemy_var).collect(),
            neg,
        },
        other => other,
    });
    CachedMod {
        name: format!("Enemy:{}", inner.name),
        tags: own_tags.chain(outer_tags).collect(),
        flags: inner.flags | flags,
        keyword_flags: inner.keyword_flags | keyword_flags,
        ..inner
    }
}

fn extract_gem_property(fields: &[(Option<String>, LuaVal)]) -> Option<(String, f64)> {
    let mut key = None;
    let mut keywords = Vec::new();
    let mut value = None;
    for (k, v) in fields {
        match (k.as_deref(), v) {
            (Some("key"), LuaVal::Str(s)) => key = Some(s.as_str()),
            (Some("keyword"), LuaVal::Str(s)) => keywords.push(s.as_str()),
            (Some("keywordList"), LuaVal::Table(list)) => {
                keywords.extend(list.iter().filter_map(|(_, v)| match v {
                    LuaVal::Str(s) => Some(s.as_str()),
                    _ => None,
                }));
            }
            (Some("value"), LuaVal::Num(n)) => value = Some(*n),
            (Some("gemRequirements"), LuaVal::Table(reqs)) => {
                keywords.extend(reqs.iter().filter_map(|(k, _)| k.as_deref()));
            }
            (Some("keyOfScaledMod"), _) => {}
            _ => return None,
        }
    }
    if keywords.is_empty() {
        return None;
    }
    Some((format!("{}:{}", key?, keywords.join("|")), value?))
}

fn extract_tag(fields: &[(Option<String>, LuaVal)]) -> CachedTag {
    let mut tag_type = None;
    let mut var = None;
    let mut stat = None;
    let mut slot = None;
    let mut neg = false;
    let mut div = 1.0;
    let mut percent = None;
    let mut floor = false;
    let mut ramp: Vec<(f32, f32)> = Vec::new();
    let mut closest: Option<f32> = None;
    let mut limit = None;
    let mut threshold = None;
    let mut threshold_stat = None;
    let mut upper = false;
    let mut skill_type: Option<u32> = None;
    let mut skill_types: Vec<String> = Vec::new();
    let mut var_list: Option<Vec<String>> = None;
    let mut skill_names: Vec<String> = Vec::new();
    let mut summon_skill = false;
    let mut actor: Option<&str> = None;
    let mut item = CachedItemTest::default();

    for (k, v) in fields {
        match (k.as_deref(), v) {
            (Some("type"), LuaVal::Str(s)) => tag_type = Some(s.as_str()),
            (Some("var"), LuaVal::Str(s)) => var = Some(s.clone()),
            (Some("varList"), LuaVal::Table(items)) => {
                var_list = Some(
                    items
                        .iter()
                        .filter_map(|(_, v)| match v {
                            LuaVal::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect(),
                );
            }
            (Some("skillName"), LuaVal::Str(s)) => skill_names.push(s.to_ascii_lowercase()),
            (Some("skillId"), LuaVal::Str(s)) => skill_names.push(spaced_skill_name(s)),
            (Some("skillNameList"), LuaVal::Table(items)) => {
                skill_names.extend(items.iter().filter_map(|(_, v)| match v {
                    LuaVal::Str(s) => Some(s.to_ascii_lowercase()),
                    _ => None,
                }));
            }
            (Some("summonSkill"), LuaVal::Bool(b)) => summon_skill = *b,
            (Some("actor"), LuaVal::Str(s)) => actor = Some(s.as_str()),
            (Some("stat"), LuaVal::Str(s)) => stat = Some(s.clone()),
            (Some("statList"), LuaVal::Table(items)) => {
                let lists = |name: &str| items.iter().any(|(_, v)| matches!(v, LuaVal::Str(s) if s == name));
                if ["Str", "Dex", "Int"].into_iter().all(lists) {
                    stat = Some("TotalAttr".to_string());
                    continue;
                }
                stat = items.iter().find_map(|(_, v)| match v {
                    LuaVal::Str(s) if s == "LifeCost" => Some("LifeCostOrPerSecond".to_string()),
                    LuaVal::Str(s) if s == "MissingFireResist" => Some("MissingElementalResist".to_string()),
                    _ => None,
                });
            }
            (Some("slotName"), LuaVal::Str(s)) => slot = Some(vec![s.clone()]),
            (Some("slotNameList"), LuaVal::Table(items)) => {
                slot = Some(
                    items
                        .iter()
                        .filter_map(|(_, v)| match v {
                            LuaVal::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect(),
                )
            }
            (Some("neg"), LuaVal::Bool(b)) => neg = *b,
            (Some("itemSlot"), LuaVal::Str(s)) => item.slot = title_case(s),
            (Some("searchCond"), LuaVal::Str(s)) => item.search = Some(s.to_ascii_lowercase()),
            (Some("rarityCond"), LuaVal::Str(s)) => item.rarity = Some(s.clone()),
            (Some("nameCond"), LuaVal::Str(s)) => item.name = Some(s.clone()),
            (Some("bothSlots"), LuaVal::Bool(b)) => item.both_slots = *b,
            (Some("div"), LuaVal::Num(n)) => div = *n,
            (Some("div"), LuaVal::Str(s)) => div = s.parse().unwrap_or(div),
            (Some("floor"), LuaVal::Bool(b)) => floor = *b,
            (Some("percent"), LuaVal::Num(n)) => percent = Some(*n),
            (Some("percent"), LuaVal::Str(n)) => percent = n.parse().ok(),
            (Some("limit"), LuaVal::Num(n)) => limit = Some(*n),
            (Some("limit"), LuaVal::Str(n)) => limit = n.parse().ok(),
            (Some("ramp"), LuaVal::Table(points)) if matches!(points.first(), Some((_, LuaVal::Num(_)))) => {
                closest = points.iter().find_map(|(_, p)| if let LuaVal::Num(share) = p { Some(*share as f32) } else { None });
            }
            (Some("ramp"), LuaVal::Table(points)) => ramp.extend(points.iter().filter_map(|(_, p)| match p {
                LuaVal::Table(xy) => match (&xy.first()?.1, &xy.get(1)?.1) {
                    (LuaVal::Num(x), LuaVal::Num(y)) => Some((*x as f32, *y as f32)),
                    _ => None,
                },
                _ => None,
            })),
            (Some("threshold"), LuaVal::Num(n)) => threshold = Some(*n),
            (Some("thresholdStat"), LuaVal::Str(s)) => threshold_stat = Some(s.clone()),
            (Some("upper"), LuaVal::Bool(b)) => upper = *b,
            (Some("skillTypeList"), LuaVal::Table(items)) => {
                skill_types.extend(items.iter().filter_map(|(_, v)| match v {
                    LuaVal::Num(n) => Some(format!("SkillType:{n}")),
                    _ => None,
                }));
            }
            (Some("skillType"), LuaVal::Num(n)) => skill_type = Some((*n).max(0.0) as u32),
            _ => {}
        }
    }

    let limit = limit.filter(|_| total_limit(fields).is_none());
    let is_enemy = actor == Some("enemy");
    if actor.is_some_and(|a| !matches!(a, "player" | "parent" | "enemy")) {
        return CachedTag::Unsupported;
    }
    if let Some(list) = var_list {
        if !matches!(tag_type, Some("Condition") | Some("ActorCondition")) {
            return CachedTag::Unsupported;
        }
        let vars = list
            .into_iter()
            .map(|v| if is_enemy && !v.starts_with("Enemy") { format!("Enemy{v}") } else { v })
            .collect();
        return CachedTag::AnyCondition { vars, neg };
    }

    match tag_type {
        Some("Condition") | Some("ActorCondition") => match var {
            Some(var) => {
                let norm_var = if is_enemy && !var.starts_with("Enemy") {
                    format!("Enemy{var}")
                } else if actor == Some("player") {
                    format!("{PLAYER_CONDITION}{var}")
                } else {
                    var
                };
                CachedTag::Condition { var: norm_var, neg }
            }
            None => CachedTag::Unsupported,
        },
        Some("MeleeProximity") => match closest {
            Some(share) => CachedTag::Ramp { from: (15.0, share), to: (40.0, 0.0) },
            None => CachedTag::Unsupported,
        },
        Some("DistanceRamp") => match ramp.as_slice() {
            [from, to] => CachedTag::Ramp { from: *from, to: *to },
            _ => CachedTag::Unsupported,
        },
        Some("SlotName") => match slot {
            Some(slots) => CachedTag::SlotName { slots },
            None => CachedTag::Unsupported,
        },
        Some("PerStat") if !is_enemy => match stat {
            Some(stat) if div > 0.0 => CachedTag::PerStat { stat, div, limit },
            _ => CachedTag::Unsupported,
        },
        Some("PercentStat") if !is_enemy && limit.is_none() => match (stat, percent) {
            (Some(stat), Some(percent)) if floor => CachedTag::PerStat { stat, div: 100.0 / percent, limit: None },
            (Some(stat), Some(percent)) => CachedTag::PercentStat { stat, percent },
            _ => CachedTag::Unsupported,
        },
        Some("Multiplier") => match var {
            Some(var) if div > 0.0 => CachedTag::Multiplier { var, div, limit },
            _ => CachedTag::Unsupported,
        },
        Some("MultiplierThreshold") => match (var, threshold) {
            (Some(var), Some(threshold)) => CachedTag::MultiplierThreshold {
                var,
                threshold,
                upper,
            },
            _ => CachedTag::Unsupported,
        },
        Some("StatThreshold") if !is_enemy => match (stat, threshold, threshold_stat) {
            (Some(stat), Some(threshold), _) => CachedTag::StatThreshold {
                stat,
                threshold,
                upper,
            },
            (Some(stat), None, Some(other)) => CachedTag::StatCompare { stat, other, upper },
            _ => CachedTag::Unsupported,
        },
        Some("ItemCondition") if !item.slot.is_empty() => {
            item.neg = neg;
            CachedTag::Item(item)
        }
        Some("SkillName" | "SkillId") if !summon_skill && !skill_names.is_empty() => CachedTag::SkillName {
            names: skill_names,
            neg,
        },
        Some("SkillType") if !skill_types.is_empty() => CachedTag::AnyCondition { vars: skill_types, neg },
        Some("SkillType") => CachedTag::SkillType {
            skill_type: skill_type.unwrap_or(0),
            neg,
        },
        _ => CachedTag::Unsupported,
    }
}

fn only_requires_player(fields: &[(Option<String>, LuaVal)]) -> bool {
    let is = |key: &str, text: &str| {
        fields.iter().any(|(k, v)| k.as_deref() == Some(key) && matches!(v, LuaVal::Str(s) if s == text))
    };
    fields.len() == 2 && is("type", "ActorCondition") && is("actor", "player")
}

fn is_global_effect(fields: &[(Option<String>, LuaVal)]) -> bool {
    fields
        .iter()
        .any(|(k, v)| matches!(k.as_deref(), Some("type")) && matches!(v, LuaVal::Str(s) if s == "Global" || s == "GlobalEffect"))
}

fn grants_global_effect(fields: &[(Option<String>, LuaVal)]) -> bool {
    let table = |v: &LuaVal| match v {
        LuaVal::Table(inner) => Some(inner.clone()),
        _ => None,
    };
    let named = |fields: &[(Option<String>, LuaVal)], name: &str| {
        fields.iter().find(|(k, _)| k.as_deref() == Some(name)).and_then(|(_, v)| table(v))
    };
    let Some(granted) = named(fields, "value").and_then(|value| named(&value, "mod")) else {
        return false;
    };
    granted.iter().filter(|(k, _)| k.is_none()).filter_map(|(_, v)| table(v)).any(|tag| {
        tag.iter().any(|(k, v)| k.as_deref() == Some("effectType") && matches!(v, LuaVal::Str(s) if s == "Global"))
    })
}

fn total_limit(fields: &[(Option<String>, LuaVal)]) -> Option<CachedTag> {
    let field = |name: &str| fields.iter().find(|(k, _)| k.as_deref() == Some(name)).map(|(_, v)| v);
    match (field("limitTotal"), field("limit")) {
        (Some(LuaVal::Bool(true)), Some(LuaVal::Num(limit))) => Some(CachedTag::TotalLimit(*limit)),
        (Some(LuaVal::Bool(true)), Some(LuaVal::Str(limit))) => limit.parse().ok().map(CachedTag::TotalLimit),
        _ => match (field("type"), field("globalLimit")) {
            (Some(LuaVal::Str(ty)), Some(LuaVal::Num(limit))) if ty == "PerStat" || ty == "Multiplier" => {
                let Some(LuaVal::Str(name)) = field("globalLimitKey") else { return None };
                let key = name.bytes().fold(0u32, |key, byte| key.wrapping_mul(31).wrapping_add(u32::from(byte)));
                Some(CachedTag::SharedLimit { limit: *limit, key })
            }
            _ => None,
        },
    }
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let (first, rest) = w.split_at(w.chars().next().map_or(0, char::len_utf8));
            first.to_uppercase() + &rest.to_lowercase()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
pub(crate) enum LuaVal {
    Table(Vec<(Option<String>, LuaVal)>),
    Str(String),
    Num(f64),
    Bool(bool),
    Nil,
}

/// Reads the export's tables, which hold the entries of a list under "1", "2" and so on.
impl From<&serde_json::Value> for LuaVal {
    fn from(value: &serde_json::Value) -> Self {
        use serde_json::Value;
        match value {
            Value::Null => Self::Nil,
            Value::Bool(on) => Self::Bool(*on),
            Value::Number(number) => number.as_f64().map_or(Self::Nil, Self::Num),
            Value::String(text) => Self::Str(text.clone()),
            Value::Array(items) => Self::Table(items.iter().map(|item| (None, item.into())).collect()),
            Value::Object(fields) => {
                let mut listed: Vec<(u64, Self)> = Vec::new();
                let mut out = Vec::new();
                for (key, value) in fields {
                    match key.parse() {
                        Ok(at) => listed.push((at, value.into())),
                        Err(_) => out.push((Some(key.clone()), value.into())),
                    }
                }
                listed.sort_by_key(|(at, _)| *at);
                out.extend(listed.into_iter().map(|(_, value)| (None, value)));
                Self::Table(out)
            }
        }
    }
}

pub(crate) struct LuaParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> LuaParser<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn consume_str(&mut self, s: &str) -> bool {
        if self.bytes[self.pos..].starts_with(s.as_bytes()) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn read_quoted_tail(&mut self) -> Option<String> {
        let mut out = String::new();
        while let Some(b) = self.peek() {
            self.pos += 1;
            if b == b'"' {
                return Some(out);
            }
            if b == b'\\' {
                let esc = self.peek()?;
                self.pos += 1;
                match esc {
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    other => out.push(other as char),
                }
            } else {
                out.push(b as char);
            }
        }
        None
    }

    pub(crate) fn parse_val(&mut self) -> Option<LuaVal> {
        self.skip_ws();
        let b = self.peek()?;
        match b {
            b'{' => self.parse_table(),
            b'"' => {
                self.pos += 1;
                self.read_quoted_tail().map(LuaVal::Str)
            }
            b't' if self.consume_str("true") => Some(LuaVal::Bool(true)),
            b'm' if self.consume_str("math.huge") => Some(LuaVal::Num(f64::INFINITY)),
            b'f' if self.consume_str("false") => Some(LuaVal::Bool(false)),
            b'n' if self.consume_str("nil") => Some(LuaVal::Nil),
            b'-' | b'0'..=b'9' => {
                let start = self.pos;
                if b == b'-' {
                    self.pos += 1;
                }
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || c == b'+' || c == b'-' {
                        if (c == b'+' || c == b'-') && self.pos > start {
                            let prev = self.bytes[self.pos - 1];
                            if prev != b'e' && prev != b'E' {
                                break;
                            }
                        }
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                s.parse::<f64>().ok().map(LuaVal::Num)
            }
            _ => None,
        }
    }

    fn parse_table(&mut self) -> Option<LuaVal> {
        if self.peek()? != b'{' {
            return None;
        }
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek()? == b'}' {
                self.pos += 1;
                return Some(LuaVal::Table(items));
            }
            let key = if self.peek()? == b'[' {
                self.pos += 1;
                let k_val = self.parse_val()?;
                self.skip_ws();
                if !self.consume_str("]") {
                    return None;
                }
                self.skip_ws();
                if !self.consume_str("=") {
                    return None;
                }
                match k_val {
                    LuaVal::Str(s) => Some(s),
                    _ => None,
                }
            } else {
                let save = self.pos;
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let end = self.pos;
                self.skip_ws();
                if end > save && self.peek() == Some(b'=') {
                    let ident = std::str::from_utf8(&self.bytes[save..end])
                        .ok()?
                        .to_string();
                    self.pos += 1;
                    Some(ident)
                } else {
                    self.pos = save;
                    None
                }
            };
            let val = self.parse_val()?;
            items.push((key, val));
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.pos += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_poe2_and_poe1_mod_caches_without_lua() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe2_cache = root.join("src-tauri/resources/pob/Data/ModCache.lua");
        if poe2_cache.is_file() {
            let idx = ModCacheIndex::load_from_lua_file(&poe2_cache).unwrap();
            assert!(
                idx.entries.len() > 7000,
                "expected >7000 PoE2 cached mods, got {}",
                idx.entries.len()
            );
        }
        let poe1_cache = root.join("src-tauri/resources/pob1/Data/ModCache.lua");
        if poe1_cache.is_file() {
            let idx = ModCacheIndex::load_from_lua_file(&poe1_cache).unwrap();
            assert!(
                idx.entries.len() > 12000,
                "expected >12000 PoE1 cached mods, got {}",
                idx.entries.len()
            );
        }
    }
}
