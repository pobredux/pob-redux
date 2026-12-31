use std::path::Path;

use rustc_hash::FxHashMap;

use crate::{ItemBaseDef, Result, RuneIndex, TimelessData};

// PoE 2 1.0 renamed these bases and kept their ids; older builds still name them the old way.
const RENAMED_BASES: &str = include_str!("../data/renamed_bases_poe2.txt");

#[derive(Clone, Debug, Default)]
pub struct ItemBaseIndex {
    by_name: FxHashMap<String, Vec<ItemBaseDef>>,
    names_desc: Vec<String>,
    names_by_start: FxHashMap<[u8; 3], Vec<usize>>,
    cluster_notable_order: FxHashMap<String, u32>,
    pub timeless: std::sync::Arc<TimelessData>,
    pub runes: std::sync::Arc<RuneIndex>,
    pub affix_tags: std::sync::Arc<crate::AffixTags>,
    pub charm_empowerments: std::sync::Arc<FxHashMap<String, Vec<String>>>,
    pub boss_skills: std::sync::Arc<FxHashMap<String, crate::BossSkill>>,
}

fn names_by_start(names: &[String]) -> FxHashMap<[u8; 3], Vec<usize>> {
    let mut out: FxHashMap<[u8; 3], Vec<usize>> = FxHashMap::default();
    for (index, name) in names.iter().enumerate() {
        if let Some(start) = name.as_bytes().first_chunk::<3>() {
            out.entry(*start).or_default().push(index);
        }
    }
    out
}

fn load_charm_empowerments(bases_dir: &Path) -> FxHashMap<String, Vec<String>> {
    let file = bases_dir.parent().map(|data| data.join("CharmEmpowerments.lua"));
    let source = file.and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    let mut out: FxHashMap<String, Vec<String>> = FxHashMap::default();
    let mut charm = String::new();
    for line in source.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("[\"").and_then(|rest| rest.strip_suffix("\"] = {")) {
            charm = name.to_string();
        } else if let Some(bonus) = line.strip_prefix('"').and_then(|rest| rest.strip_suffix("\",")) {
            out.entry(charm.clone()).or_default().push(bonus.to_string());
        }
    }
    out
}

/// Everything an `ItemBaseIndex` is built from.
#[derive(Debug, Default)]
pub struct BaseParts {
    pub bases: Vec<ItemBaseDef>,
    pub renamed: Vec<(String, String)>,
    pub cluster_notable_order: FxHashMap<String, u32>,
    pub charm_empowerments: FxHashMap<String, Vec<String>>,
    pub boss_skills: FxHashMap<String, crate::BossSkill>,
    pub runes: RuneIndex,
    pub affix_tags: crate::AffixTags,
    pub timeless: TimelessData,
}

impl BaseParts {
    pub fn read_pob(dir: &Path) -> Result<Self> {
        let renamed = RENAMED_BASES.lines().filter_map(|line| line.split_once('\t'));
        let mut parts = Self {
            renamed: renamed.map(|(old_name, id)| (old_name.to_string(), id.to_string())).collect(),
            charm_empowerments: load_charm_empowerments(dir),
            ..Self::default()
        };
        let mut files: Vec<_> = std::fs::read_dir(dir)?.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
        files.retain(|path| path.extension().is_some_and(|ext| ext == "lua"));
        files.sort();
        for path in files {
            parts.bases.extend(parse_bases_lua(&std::fs::read_to_string(&path)?));
        }
        if let Some(data) = dir.parent() {
            let clusters = std::fs::read_to_string(data.join("ClusterJewels.lua")).unwrap_or_default();
            parts.cluster_notable_order = parse_cluster_notable_order(&clusters);
            parts.boss_skills = crate::boss_skills::load_boss_skills(data);
            parts.runes = RuneIndex::load(data);
            parts.affix_tags = crate::AffixTags::new(data);
            parts.timeless = TimelessData::load(data);
        }
        Ok(parts)
    }
}

impl ItemBaseIndex {
    pub fn load_from_bases_dir(dir: &Path) -> Result<Self> {
        if !dir.is_dir() {
            return Ok(Self::default());
        }
        Ok(Self::from_parts(BaseParts::read_pob(dir)?))
    }

    pub fn from_parts(parts: BaseParts) -> Self {
        let mut by_name: FxHashMap<String, Vec<ItemBaseDef>> = FxHashMap::default();
        for def in parts.bases {
            by_name.entry(def.name.to_ascii_lowercase()).or_default().push(def);
        }
        for same_name in by_name.values_mut() {
            same_name.sort_by(|a, b| (a.hidden, a.req_level, &a.id).cmp(&(b.hidden, b.req_level, &b.id)));
        }
        for (old_name, id) in &parts.renamed {
            let old_name = old_name.to_ascii_lowercase();
            if by_name.contains_key(&old_name) {
                continue;
            }
            if let Some(base) = by_name.values().flatten().find(|base| base.id == *id).cloned() {
                by_name.insert(old_name, vec![base]);
            }
        }
        let mut names_desc: Vec<String> = by_name.keys().cloned().collect();
        names_desc.sort_by_key(|k| std::cmp::Reverse(k.len()));
        Self {
            by_name,
            names_by_start: names_by_start(&names_desc),
            names_desc,
            cluster_notable_order: parts.cluster_notable_order,
            timeless: parts.timeless.into(),
            boss_skills: parts.boss_skills.into(),
            runes: parts.runes.into(),
            affix_tags: parts.affix_tags.into(),
            charm_empowerments: parts.charm_empowerments.into(),
        }
    }

    pub fn cluster_notable_order(&self, notable: &str) -> Option<u32> {
        self.cluster_notable_order.get(&notable.to_ascii_lowercase()).copied()
    }

    pub fn get(&self, base_name: &str) -> Option<&ItemBaseDef> {
        self.same_name(base_name)?.first()
    }

    pub fn for_item(&self, item: &redux_core::Item) -> Option<&ItemBaseDef> {
        let candidates = self.same_name(&item.base_name)?;
        if candidates.len() < 2 {
            return candidates.first();
        }
        let saved_id = item.raw.lines().find_map(|line| line.trim().strip_prefix("Base Type Id: "));
        if let Some(saved) = candidates.iter().find(|base| Some(base.id.as_str()) == saved_id) {
            return Some(saved);
        }
        let lines: Vec<String> = item.raw.lines().map(implicit_match_key).collect();
        let score = |base: &ItemBaseDef| {
            let implicits: i32 = base
                .implicits
                .iter()
                .map(|line| if lines.contains(&implicit_match_key(line)) { 1 } else { -1 })
                .sum();
            let level = match item.level_req.cmp(&base.req_level.max(1)) {
                _ if item.level_req == 0 => 0,
                std::cmp::Ordering::Equal => 1,
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Greater => 0,
            };
            implicits + level
        };
        candidates.iter().rev().max_by_key(|base| score(base))
    }

    fn same_name(&self, base_name: &str) -> Option<&[ItemBaseDef]> {
        let lower = base_name.to_ascii_lowercase();
        if let Some(exact) = self.by_name.get(&lower) {
            return Some(exact.as_slice());
        }
        // Magic items carry prefix/suffix words around the base name (e.g. "Alchemist's Quicksilver Flask of the Cheetah").
        let starting_at = |at: usize| {
            let rest = &lower.as_bytes()[at..];
            let known = rest.first_chunk::<3>().and_then(|start| self.names_by_start.get(start)).map_or(&[][..], Vec::as_slice);
            let is_word = |index: &usize| {
                let end = rest.get(self.names_desc[*index].len());
                (at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric()) && end.is_none_or(|next| !next.is_ascii_alphanumeric())
            };
            known.iter().copied().find(|index| rest.starts_with(self.names_desc[*index].as_bytes()) && is_word(index))
        };
        let longest = (0..lower.len()).filter_map(starting_at).min()?;
        self.by_name.get(&self.names_desc[longest]).map(Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

pub fn parse_bases_lua(src: &str) -> Vec<ItemBaseDef> {
    let mut out = Vec::new();
    let mut current: Option<ItemBaseDef> = None;

    for raw_line in src.lines() {
        let line = raw_line.trim();
        if let Some(after) = line.strip_prefix("itemBases[\"") {
            if let Some(prev) = current.take() {
                if !prev.name.is_empty() {
                    out.push(prev);
                }
            }
            if let Some((key, _)) = after.split_once("\"]") {
                current = Some(ItemBaseDef {
                    id: key.to_string(),
                    name: key.to_string(),
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(def) = current.as_mut() else {
            continue;
        };
        if line == "}" {
            if let Some(prev) = current.take() {
                if !prev.name.is_empty() {
                    out.push(prev);
                }
            }
            continue;
        }
        if let Some(v) = extract_str(line, "name = \"") {
            def.name = v;
        } else if let Some(v) = extract_str(line, "type = \"") {
            def.item_class = v;
        } else if line.starts_with("subType = \"") {
            def.sub_type = extract_str(line, "subType = \"");
        } else if let Some(tags) = line.strip_prefix("tags = {") {
            def.tags = tags.split(',').filter_map(|tag| tag.trim().strip_suffix(" = true")).map(str::to_string).collect();
        } else if line.starts_with("req = {") {
            def.req_str = extract_num(line, " str = ").map_or(0, |v| v as u32);
            def.req_level = extract_num(line, " level = ").map_or(0, |v| v as u32);
        } else if line == "hidden = true," {
            def.hidden = true;
        } else if let Some(implicit) = line.strip_prefix("implicit = \"").and_then(|rest| rest.strip_suffix("\",")) {
            def.implicits = implicit.split("\\n").map(str::to_string).collect();
        } else if line.starts_with("armour = {") {
            if let Some(a) = extract_num(line, "Armour = ") {
                let u = a.round() as u32;
                def.armour = Some((u, u));
            } else if let (Some(lo), Some(hi)) = (
                extract_num(line, "ArmourBaseMin = "),
                extract_num(line, "ArmourBaseMax = "),
            ) {
                def.armour = Some((lo.round() as u32, hi.round() as u32));
            }
            if let Some(e) = extract_num(line, "Evasion = ") {
                let u = e.round() as u32;
                def.evasion = Some((u, u));
            } else if let (Some(lo), Some(hi)) = (
                extract_num(line, "EvasionBaseMin = "),
                extract_num(line, "EvasionBaseMax = "),
            ) {
                def.evasion = Some((lo.round() as u32, hi.round() as u32));
            }
            if let Some(es) = extract_num(line, "EnergyShield = ") {
                let u = es.round() as u32;
                def.energy_shield = Some((u, u));
            } else if let (Some(lo), Some(hi)) = (
                extract_num(line, "EnergyShieldBaseMin = "),
                extract_num(line, "EnergyShieldBaseMax = "),
            ) {
                def.energy_shield = Some((lo.round() as u32, hi.round() as u32));
            }
            def.ward = extract_num(line, "Ward = ");
            if let Some(blk) = extract_num(line, "BlockChance = ") {
                def.block = Some(blk.round() as u32);
            }
            if let Some(mp) = extract_num(line, "MovementPenalty = ") {
                // PoE2 stores fractional penalty (0.05 = 5%), PoE1 stores whole percent (5 = 5%).
                def.movement_penalty = if mp > 0.0 && mp < 1.0 { mp * 100.0 } else { mp };
            }
        } else if line.starts_with("weapon = {") {
            let last_num = |prefix: &str| extract_num(&line[line.rfind(prefix)?..], prefix);
            def.phys_min = extract_num(line, "PhysicalMin = ");
            def.phys_max = extract_num(line, "PhysicalMax = ");
            def.innate_damage = ["Fire", "Cold", "Lightning", "Chaos"]
                .map(|ty| ["Min", "Max"].map(|end| last_num(&format!("{ty}{end} = ")).unwrap_or(0.0)));
            def.crit_chance = extract_num(line, "CritChanceBase = ");
            def.attack_rate = extract_num(line, "AttackRateBase = ");
            def.reload_time = extract_num(line, "ReloadTimeBase = ");
        } else if line.starts_with("flask = {") {
            def.flask_life = extract_num(line, " life = ").unwrap_or(0.0);
            def.flask_mana = extract_num(line, " mana = ").unwrap_or(0.0);
            def.flask_charges = extract_num(line, "chargesMax = ").unwrap_or(0.0);
            def.flask_duration = extract_num(line, "duration = ").unwrap_or(0.0);
            if let Some(buffs) = extract_str_list(line, "buff = {") {
                def.flask_buffs = buffs;
            }
        } else if line.starts_with("charm = {") {
            if let Some(buffs) = extract_str_list(line, "buff = {") {
                def.charm_buffs = buffs;
            }
        } else if line.starts_with("spirit = ") {
            def.spirit = extract_num(line, "spirit = ");
        } else if line.starts_with("grantedSkillsHaveNoReservation = true") {
            def.grants_without_reservation = true;
        }
    }
    if let Some(prev) = current {
        if !prev.name.is_empty() {
            out.push(prev);
        }
    }
    out
}

fn implicit_match_key(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0;
    for c in line.trim().chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth > 0 => {}
            '0'..='9' | '.' if out.ends_with('#') => {}
            '0'..='9' => out.push('#'),
            _ => out.push(c.to_ascii_lowercase()),
        }
    }
    out.replace("(#-#)", "#")
}

fn extract_str(line: &str, prefix: &str) -> Option<String> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_num(line: &str, prefix: &str) -> Option<f64> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let tok: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    tok.parse().ok()
}

fn extract_str_list(line: &str, prefix: &str) -> Option<Vec<String>> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let end = rest.find('}')?;
    let mut inner = &rest[..end];
    let mut out = Vec::new();
    while let Some(q1) = inner.find('"') {
        let after = &inner[q1 + 1..];
        let Some(q2) = after.find('"') else {
            break;
        };
        out.push(after[..q2].to_string());
        inner = &after[q2 + 1..];
    }
    Some(out)
}

fn parse_cluster_notable_order(src: &str) -> FxHashMap<String, u32> {
    src.lines()
        .skip_while(|l| l.trim() != "notableSortOrder = {")
        .skip(1)
        .take_while(|l| l.trim() != "},")
        .filter_map(|l| {
            let (name, order) = l.trim().strip_prefix("[\"")?.split_once("\"] = ")?;
            Some((name.to_ascii_lowercase(), order.trim_end_matches(',').parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damage_listed_twice_counts_as_the_last_one() {
        let src = "itemBases[\"Crossbow\"] = {\n\ttype = \"Crossbow\",\n\tweapon = { LightningMin = 1, LightningMax = 230, LightningMin = 4, LightningMax = 67, },\n}\n";
        assert_eq!(parse_bases_lua(src)[0].innate_damage[2], [4.0, 67.0]);
    }

    #[test]
    fn loads_real_poe2_and_poe1_item_bases_without_lua() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe2_bases = root.join("src-tauri/resources/pob/Data/Bases");
        if poe2_bases.is_dir() {
            let idx = ItemBaseIndex::load_from_bases_dir(&poe2_bases).unwrap();
            assert!(idx.len() > 1000, "expected >1000 PoE2 bases, got {}", idx.len());
            let cuirass = idx.get("Rusted Cuirass").unwrap();
            assert_eq!(cuirass.armour, Some((45, 45)));
            assert!((cuirass.movement_penalty - 5.0).abs() < 1e-6);
        }
        let poe1_bases = root.join("src-tauri/resources/pob1/Data/Bases");
        if poe1_bases.is_dir() {
            let idx = ItemBaseIndex::load_from_bases_dir(&poe1_bases).unwrap();
            assert!(idx.len() > 800, "expected >800 PoE1 bases, got {}", idx.len());
            let vest = idx.get("Plate Vest").unwrap();
            assert_eq!(vest.armour, Some((19, 27)));
            assert!((vest.movement_penalty - 3.0).abs() < 1e-6);
        }
    }
}
