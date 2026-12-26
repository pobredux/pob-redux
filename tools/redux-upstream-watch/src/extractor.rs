use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PatternInventory {
    pub mod_patterns: Vec<String>,
    pub skill_stat_keys: Vec<String>,
}

pub fn extract_mod_parser_patterns(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if let Some(after) = t.strip_prefix("[\"") {
            if let Some((pat, rhs)) = after.split_once("\"]") {
                if rhs.trim_start().starts_with('=') && !pat.is_empty() {
                    out.push(pat.to_string());
                }
            }
        }
    }
    out
}

pub fn extract_skill_stat_map_keys(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if let Some(after) = t.strip_prefix("[\"") {
            if let Some((key, rhs)) = after.split_once("\"]") {
                if rhs.trim_start().starts_with('=') && !key.is_empty() {
                    out.push(key.to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn extracts_inventories_from_real_poe2_and_poe1_sources() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for rel in ["src-tauri/resources/pob", "src-tauri/resources/pob1"] {
            let dir = root.join(rel);
            let mp = dir.join("Modules/ModParser.lua");
            let ssm = dir.join("Data/SkillStatMap.lua");
            if mp.is_file() && ssm.is_file() {
                let pats = extract_mod_parser_patterns(&std::fs::read_to_string(&mp).unwrap());
                let keys = extract_skill_stat_map_keys(&std::fs::read_to_string(&ssm).unwrap());
                assert!(pats.len() > 2000, "{rel} expected >2000 patterns, got {}", pats.len());
                assert!(keys.len() > 500, "{rel} expected >500 stat map keys, got {}", keys.len());
            }
        }
    }
}
