use std::path::Path;

use rustc_hash::FxHashMap;

use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConfigValueExpr {
    Fixed(f64),
    Input { max: Option<f64> },
    Offset { min: f64, max: f64, sign: f64, offset: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEffect {
    Condition { var: String, range: Option<(f64, f64)> },
    Multiplier { var: String, value: ConfigValueExpr },
}

#[derive(Clone, Debug, Default)]
pub struct ConfigOptionIndex {
    pub effects: FxHashMap<String, Vec<ConfigEffect>>,
    pub default_on: Vec<String>,
    pub default_values: Vec<(String, f64)>,
}

impl ConfigOptionIndex {
    pub fn load_from_lua_file(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        Ok(Self::parse_lua(&std::fs::read_to_string(path)?))
    }

    pub fn parse_lua(src: &str) -> Self {
        let mut out = Self::default();
        let normalized = src.replace("\r\n", "\n");
        for block in normalized.split("\n\t{ var = \"").skip(1) {
            let Some((var, rest)) = block.split_once('"') else {
                continue;
            };
            let header = rest.lines().next().unwrap_or_default();
            if header.contains("type = \"list\"") || header.contains("type = \"text\"") {
                continue;
            }
            let mut effects = Vec::new();
            let mut conditional_depth = 0usize;
            for line in rest.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("if ") && trimmed.ends_with(" then") {
                    conditional_depth += 1;
                } else if trimmed == "end" {
                    conditional_depth = conditional_depth.saturating_sub(1);
                }
                if conditional_depth > 0 {
                    continue;
                }
                if let Some(effect) = parse_effect(trimmed) {
                    effects.push(effect);
                }
            }
            if effects.is_empty() {
                continue;
            }
            if header.contains("defaultState = true") {
                out.default_on.push(var.to_string());
            }
            if let Some(value) = header.split_once("defaultPlaceholderState = ").and_then(|(_, n)| leading_number(n)) {
                if header.contains("type = \"count") {
                    out.default_values.push((var.to_string(), value));
                }
            }
            out.effects.insert(var.to_string(), effects);
        }
        out
    }
}

fn parse_effect(line: &str) -> Option<ConfigEffect> {
    let (is_enemy, args) = if let Some(rest) = line.strip_prefix("enemyModList:NewMod(\"") {
        (true, rest)
    } else {
        (false, line.strip_prefix("modList:NewMod(\"")?)
    };
    let (name, rest) = args.split_once('"')?;
    if let Some(cond) = name.strip_prefix("Condition:") {
        let var = if is_enemy {
            format!("Enemy{cond}")
        } else {
            cond.to_string()
        };
        let range = rest
            .strip_prefix(", \"FLAG\", val ")
            .and_then(|r| r.split_once(' '))
            .and_then(|(op, n)| {
                let n = leading_number(n)?;
                match op {
                    "==" => Some((n, n)),
                    "<=" => Some((f64::NEG_INFINITY, n)),
                    ">=" => Some((n, f64::INFINITY)),
                    _ => None,
                }
            });
        return Some(ConfigEffect::Condition { var, range });
    }
    let mult = name.strip_prefix("Multiplier:")?;
    let expr = rest.strip_prefix(", \"BASE\", ")?;
    let value = if let Some(offset) = parse_offset(expr) {
        offset
    } else if let Some(capped) = expr.strip_prefix("m_min(val, ") {
        ConfigValueExpr::Input {
            max: Some(leading_number(capped)?),
        }
    } else if let Some(capped) = expr.strip_prefix("m_max(m_min(val, ") {
        ConfigValueExpr::Input {
            max: Some(leading_number(capped)?),
        }
    } else if expr.starts_with("val,") || expr.starts_with("sanitizedValue,") || expr.contains("type = \"Multiplier\", var = \"") {
        ConfigValueExpr::Input { max: None }
    } else {
        ConfigValueExpr::Fixed(leading_number(expr)?)
    };
    Some(ConfigEffect::Multiplier {
        var: mult.to_string(),
        value,
    })
}

fn parse_offset(expr: &str) -> Option<ConfigValueExpr> {
    if let Some((offset, rest)) = expr.split_once(" - m_max(m_min(val, ") {
        let (max, rest) = rest.split_once("), ")?;
        return Some(ConfigValueExpr::Offset {
            min: leading_number(rest)?,
            max: leading_number(max)?,
            sign: -1.0,
            offset: offset.parse().ok()?,
        });
    }
    let (max, rest) = expr.strip_prefix("m_max(m_min(val, ")?.split_once(") - ")?;
    let offset = leading_number(rest)?;
    Some(ConfigValueExpr::Offset { min: offset, max: leading_number(max)?, sign: 1.0, offset: -offset })
}

fn leading_number(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    s[..end].parse().ok()
}

pub fn load_skill_type_ids(path: &Path) -> Result<FxHashMap<String, u32>> {
    let mut out = FxHashMap::default();
    if !path.is_file() {
        return Ok(out);
    }
    let src = std::fs::read_to_string(path)?;
    let Some((_, body)) = src.split_once("\nSkillType = {") else {
        return Ok(out);
    };
    for line in body.lines() {
        let line = line.trim();
        if line.starts_with('}') {
            break;
        }
        let code = line.split("--").next().unwrap_or_default();
        if let Some((name, id)) = code.split_once('=') {
            if let Ok(id) = id.trim().trim_end_matches(',').parse() {
                out.insert(name.trim().to_string(), id);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_conditions_multipliers_and_defaults() {
        let src = "configSettings = {\n\t{ var = \"conditionEnemyCursed\", type = \"check\", defaultState = true, apply = function(val, modList, enemyModList)\n\t\tenemyModList:NewMod(\"Condition:Cursed\", \"FLAG\", true, \"Config\")\n\tend },\n\t{ var = \"multiplierSeals\", type = \"count\", apply = function(val, modList, enemyModList)\n\t\tmodList:NewMod(\"Multiplier:Seals\", \"BASE\", m_min(val, 4), \"Config\")\n\t\tif val > 1 then\n\t\t\tmodList:NewMod(\"Condition:ManySeals\", \"FLAG\", true, \"Config\")\n\t\tend\n\tend },\n}";
        let idx = ConfigOptionIndex::parse_lua(src);
        assert_eq!(idx.default_on, ["conditionEnemyCursed"]);
        assert_eq!(
            idx.effects["conditionEnemyCursed"],
            [ConfigEffect::Condition { var: "EnemyCursed".into(), range: None }]
        );
        assert_eq!(
            idx.effects["multiplierSeals"],
            [ConfigEffect::Multiplier {
                var: "Seals".into(),
                value: ConfigValueExpr::Input { max: Some(4.0) },
            }]
        );
    }
}
