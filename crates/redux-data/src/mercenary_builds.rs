use std::path::Path;

use rustc_hash::FxHashMap;

pub type MercenaryStats = FxHashMap<String, [f64; 3]>;

pub(crate) fn load_mercenary_builds(data_dir: &Path) -> FxHashMap<String, MercenaryStats> {
    std::fs::read_to_string(data_dir.join("MercenaryBuilds.lua")).map(|src| parse(&src)).unwrap_or_default()
}

fn parse(src: &str) -> FxHashMap<String, MercenaryStats> {
    let mut builds: FxHashMap<String, MercenaryStats> = FxHashMap::default();
    let mut build = String::new();
    let mut in_stats = false;
    let mut stat = String::new();
    let mut values: Vec<f64> = Vec::new();
    for line in src.lines().map(|line| line.trim().trim_end_matches(',')) {
        if let Some(id) = line.strip_prefix("[\"id\"] = \"") {
            build = id.trim_end_matches('"').to_string();
            in_stats = false;
        } else if line.starts_with("[\"") {
            in_stats = line.starts_with("[\"stats\"]");
        } else if in_stats && line.starts_with('"') {
            stat = line.trim_matches('"').to_string();
            values.clear();
        } else if let (true, Ok(value)) = (in_stats, line.parse()) {
            values.push(value);
            if let [early, middle, late] = values[..] {
                builds.entry(build.clone()).or_default().insert(stat.clone(), [early, middle, late]);
            }
        }
    }
    builds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stats_of_each_build() {
        let src = "{\n[\"id\"] = \"Witch\",\n[\"skills\"] = {\n\"Arc\",\n},\n[\"stats\"] = {\n{\n\"base_strength\",\n6,\n21,\n42,\n},\n},\n},";
        let builds = parse(src);
        assert_eq!(builds["Witch"]["base_strength"], [6.0, 21.0, 42.0]);
        assert_eq!(builds["Witch"].len(), 1);
    }
}
