use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpstreamBucket {
    DataExport,
    Uniques,
    ModParser,
    SkillStatMap,
    ConfigOptions,
    CalcMechanics,
    PassiveTree,
    ItemOrSpec,
    UiOrOther,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommitReport {
    pub hash: String,
    pub subject: String,
    pub buckets: Vec<UpstreamBucket>,
    pub files: Vec<String>,
}

pub fn classify_path(path: &str) -> UpstreamBucket {
    let p = path.replace('\\', "/");
    let rel = p.strip_prefix("src/").unwrap_or(&p);
    if rel.starts_with("TreeData/") {
        return UpstreamBucket::PassiveTree;
    }
    if rel.starts_with("Data/Uniques/") || rel.starts_with("Export/Uniques/") {
        return UpstreamBucket::Uniques;
    }
    if rel == "Data/SkillStatMap.lua" || rel.ends_with("StatMap.lua") {
        return UpstreamBucket::SkillStatMap;
    }
    if rel == "Modules/ModParser.lua" || rel == "Data/ModCache.lua" {
        return UpstreamBucket::ModParser;
    }
    if rel == "Modules/ConfigOptions.lua" {
        return UpstreamBucket::ConfigOptions;
    }
    if rel.starts_with("Modules/Calc") || rel == "Modules/BuildDisplayStats.lua" {
        return UpstreamBucket::CalcMechanics;
    }
    if rel == "Classes/Item.lua"
        || rel == "Classes/PassiveSpec.lua"
        || rel == "Classes/ModStore.lua"
        || rel == "Classes/ModDB.lua"
        || rel == "Classes/ModList.lua"
    {
        return UpstreamBucket::ItemOrSpec;
    }
    if rel.starts_with("Data/") || rel.starts_with("Export/") {
        return UpstreamBucket::DataExport;
    }
    UpstreamBucket::UiOrOther
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_upstream_pob_paths_into_actionable_buckets() {
        assert_eq!(classify_path("src/Modules/CalcOffence.lua"), UpstreamBucket::CalcMechanics);
        assert_eq!(classify_path("src/Modules/ModParser.lua"), UpstreamBucket::ModParser);
        assert_eq!(classify_path("src/Data/SkillStatMap.lua"), UpstreamBucket::SkillStatMap);
        assert_eq!(classify_path("src/Data/Uniques/ring.lua"), UpstreamBucket::Uniques);
        assert_eq!(classify_path("src/Data/Skills/act_str.lua"), UpstreamBucket::DataExport);
        assert_eq!(classify_path("src/Classes/PassiveSpec.lua"), UpstreamBucket::ItemOrSpec);
        assert_eq!(classify_path("src/Classes/TreeTab.lua"), UpstreamBucket::UiOrOther);
    }
}
