use std::path::Path;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BossSkill {
    fields: FxHashMap<String, String>,
}

impl BossSkill {
    pub fn text(&self, field: &str) -> Option<&str> {
        self.fields.get(field).map(String::as_str)
    }

    pub fn has_group(&self, group: &str) -> bool {
        self.fields.keys().any(|field| field.strip_prefix(group).is_some_and(|rest| rest.starts_with('.')))
    }

    pub fn number(&self, field: &str) -> Option<f64> {
        self.text(field)?.parse().ok()
    }

    pub fn pair(&self, field: &str) -> Option<(f64, f64)> {
        let (low, per_roll) = self.text(field)?.split_once(',')?;
        Some((low.trim().parse().ok()?, per_roll.trim().parse().ok()?))
    }
}

pub(crate) fn load_boss_skills(data_dir: &Path) -> FxHashMap<String, BossSkill> {
    std::fs::read_to_string(data_dir.join("BossSkills.lua")).map(|src| parse(&src)).unwrap_or_default()
}

fn parse(src: &str) -> FxHashMap<String, BossSkill> {
    let mut skills: FxHashMap<String, BossSkill> = FxHashMap::default();
    let mut path: Vec<String> = Vec::new();
    for line in src.lines().map(|line| line.trim().trim_end_matches(',')) {
        if line.starts_with('}') {
            path.pop();
            continue;
        }
        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let key = key.trim_start_matches("[\"").trim_end_matches("\"]");
        if value == "{" {
            path.push(key.to_string());
            continue;
        }
        let Some((name, nested)) = path.strip_prefix(&["bossSkills".to_string()]).and_then(<[String]>::split_first) else {
            continue;
        };
        let field = nested.iter().map(String::as_str).chain([key]).collect::<Vec<_>>().join(".");
        let value = value.trim_matches(|c| matches!(c, '{' | '}' | '"' | ' '));
        skills.entry(name.clone()).or_default().fields.insert(field, value.to_string());
    }
    skills
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_boss_skill_fields() {
        let src = "return {\n\tbossSkills = {\n\t[\"Slam\"] = {\n\t\tDamageType = \"Melee\",\n\t\tDamageMultipliers = {\n\t\t\tPhysical = { 12.5, 0.25 }\n\t\t},\n\t\tadditionalStats = {\n\t\t\tuber = {\n\t\t\t\tCannotBeBlocked = \"flag\"\n\t\t\t}\n\t\t},\n\t\tcritChance = 0,\n\t},\n\t},\n}\n";
        let skills = parse(src);
        let slam = &skills["Slam"];
        assert_eq!(slam.text("DamageType"), Some("Melee"));
        assert_eq!(slam.pair("DamageMultipliers.Physical"), Some((12.5, 0.25)));
        assert_eq!(slam.text("additionalStats.uber.CannotBeBlocked"), Some("flag"));
        assert_eq!(slam.number("critChance"), Some(0.0));
    }
}
