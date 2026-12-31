use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The monsters that a build can raise or tame, by id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MonsterWords(pub BTreeMap<String, Monster>);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Monster {
    pub name: String,
    pub category: Option<String>,
    pub recommended: bool,
    pub is_spectre: bool,
}

impl MonsterWords {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let mut out = BTreeMap::new();
        for (file, is_spectre) in [("Data/Minions.lua", false), ("Data/Spectres.lua", true)] {
            let path = root.join(file);
            let source = std::fs::read_to_string(&path).map_err(|e| Error::InvalidPack(format!("{}: {e}", path.display())))?;
            out.extend(monsters_in(&source, is_spectre));
        }
        Ok(Self(out))
    }
}

fn monsters_in(source: &str, is_spectre: bool) -> impl Iterator<Item = (String, Monster)> + '_ {
    source.split("\nminions[\"").skip(1).filter_map(move |row| {
        let (id, body) = row.split_once("\"]")?;
        let text = |name: &str| {
            let own = body.lines().find_map(|line| line.trim().strip_prefix(name)?.trim_start().strip_prefix('=')?.trim().strip_prefix('"'))?;
            own.rsplit_once('"').map(|(own, _)| own.to_string())
        };
        let recommended = ["recommendedSpectre = true", "recommendedBeast = true"].iter().any(|flag| body.contains(flag));
        Some((id.to_string(), Monster { name: text("name")?, category: text("monsterCategory"), recommended, is_spectre }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_library_shows_about_a_monster() {
        let source = "local minions = {}\nminions[\"A/B\"] = {\n\tname = \"Ape\",\n\textraFlags = {\n\t\trecommendedBeast = true,\n\t},\n\tmonsterCategory = \"Beast\",\n}\nminions[\"C\"] = {\n\tname = \"Bone\",\n}\n";
        let own: Vec<_> = monsters_in(source, true).collect();
        assert_eq!(own[0], ("A/B".into(), Monster { name: "Ape".into(), category: Some("Beast".into()), recommended: true, is_spectre: true }));
        assert_eq!(own[1].1, Monster { name: "Bone".into(), is_spectre: true, ..Monster::default() });
    }
}
