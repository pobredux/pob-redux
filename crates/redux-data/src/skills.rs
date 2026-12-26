use std::path::Path;

use redux_core::Game;
use rustc_hash::FxHashMap;

use crate::Result;

#[derive(Clone, Debug, Default)]
pub struct GemInfo {
    pub id: String,
    pub name: String,
    pub variant_id: Option<String>,
    pub granted_effect_id: String,
    pub secondary_granted_effect_id: Option<String>,
    pub additional_granted_effect_id: Option<String>,
    pub is_support: bool,
    pub is_vaal: bool,
}

#[derive(Clone, Debug)]
pub enum SkillModTag {
    Condition { var: String, neg: bool },
    Multiplier { var: String, div: f64, limit: Option<f64> },
    PerStat { stat: String, div: f64 },
    PercentStat { stat: String, percent: f64 },
    MultiplierThreshold { var: String, threshold: f64, upper: bool },
    StatThreshold { stat: String, threshold: f64, upper: bool },
    DistanceRamp { scale: f64 },
}

#[derive(Clone, Debug)]
pub enum SkillModMapping {
    Mod {
        name: String,
        ty: String,
        value: Option<f64>,
        flags: u64,
        keyword_flags: u64,
        global_effect: Option<String>,
        div: f64,
        mult: f64,
        tags: Vec<SkillModTag>,
    },
    Flag {
        name: String,
        global_effect: Option<String>,
    },
    SkillData {
        key: String,
        value: Option<f64>,
        div: f64,
    },
}

#[derive(Clone, Debug, Default)]
pub struct SkillLevelDef {
    pub values: Vec<f64>,
    pub stat_interpolation: Vec<u8>,
    pub level_requirement: u32,
    pub actor_level: Option<f64>,
    pub crit_chance: Option<f64>,
    pub damage_effectiveness: Option<f64>,
    pub base_multiplier: Option<f64>,
    pub attack_speed_multiplier: Option<f64>,
    pub attack_time: Option<f64>,
    pub additional_attack_time: Option<f64>,
    pub cooldown: Option<f64>,
    pub mana_reservation_percent: Option<f64>,
    pub mana_reservation_flat: Option<f64>,
    pub life_reservation_percent: Option<f64>,
    pub life_reservation_flat: Option<f64>,
    pub mana_multiplier: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct StatSetDef {
    pub label: String,
    pub base_effectiveness: f64,
    pub incremental_effectiveness: f64,
    pub damage_incremental_effectiveness: f64,
    pub base_flags: Vec<String>,
    pub stats: Vec<String>,
    pub constant_stats: Vec<(String, f64)>,
    pub levels: FxHashMap<u32, SkillLevelDef>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
}

#[derive(Clone, Debug, Default)]
pub struct MinionDef {
    pub id: String,
    pub name: String,
    pub damage: f64,
    pub damage_spread: f64,
    pub attack_time: f64,
    pub crit_chance: f64,
    pub damage_fixup: f64,
    pub limit: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GrantedEffectDef {
    pub id: String,
    pub name: String,
    pub support: bool,
    pub cast_time: f64,
    pub skill_types: Vec<String>,
    pub minion_list: Vec<String>,
    pub base_flags: Vec<String>,
    pub add_flags: Vec<String>,
    pub base_effectiveness: f64,
    pub incremental_effectiveness: f64,
    pub damage_incremental_effectiveness: f64,
    pub stats: Vec<String>,
    pub constant_stats: Vec<(String, f64)>,
    pub quality_stats: Vec<(String, f64)>,
    pub levels: FxHashMap<u32, SkillLevelDef>,
    pub stat_set_levels: FxHashMap<u32, SkillLevelDef>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub extra_stat_sets: Vec<StatSetDef>,
    pub first_part_area: Option<bool>,
    pub first_part_dps_mult: f64,
    pub parts_area: Vec<Option<bool>>,
    pub parts_dps_mult: Vec<f64>,
    pub base_mod_flags: Vec<String>,
}

impl GrantedEffectDef {
    pub fn has_skill_type(&self, ty: &str) -> bool {
        self.skill_types.iter().any(|t| t == ty)
    }

    pub fn has_base_flag(&self, f: &str) -> bool {
        self.base_flags.iter().any(|t| t == f)
    }

    pub fn is_attack(&self) -> bool {
        self.has_skill_type("Attack") || self.has_base_flag("attack")
    }

    pub fn is_spell(&self) -> bool {
        self.has_skill_type("Spell") || self.has_base_flag("spell")
    }

    pub fn is_aura(&self) -> bool {
        self.has_skill_type("Aura") || self.has_base_flag("aura")
    }

    pub fn is_curse(&self) -> bool {
        self.has_skill_type("Curse")
            || self.has_skill_type("Hex")
            || self.has_skill_type("AppliesCurse")
            || self.has_base_flag("curse")
    }

    pub fn is_mark(&self) -> bool {
        self.has_skill_type("Mark")
    }

    pub fn is_herald(&self) -> bool {
        self.has_skill_type("Herald")
    }

    pub fn is_minion(&self) -> bool {
        self.has_skill_type("Minion") || self.has_base_flag("minion")
    }
}

#[derive(Clone, Debug, Default)]
pub struct SkillDatabase {
    pub gems_by_id: FxHashMap<String, GemInfo>,
    pub gems_by_name: FxHashMap<String, String>,
    pub effects: FxHashMap<String, GrantedEffectDef>,
    pub global_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub minions: FxHashMap<String, MinionDef>,
}

impl SkillDatabase {
    pub fn load_from_data_dir(data_dir: &Path) -> Result<Self> {
        let mut db = Self::default();
        let gems_path = data_dir.join("Gems.lua");
        if gems_path.is_file() {
            let src = std::fs::read_to_string(&gems_path)?;
            for g in parse_gems_lua(&src) {
                db.gems_by_name
                    .entry(g.name.to_ascii_lowercase())
                    .or_insert_with(|| g.granted_effect_id.clone());
                if let Some(vid) = &g.variant_id {
                    db.gems_by_name
                        .entry(vid.to_ascii_lowercase())
                        .or_insert_with(|| g.granted_effect_id.clone());
                }
                db.gems_by_id.insert(g.id.clone(), g);
            }
        }

        let stat_map_path = data_dir.join("SkillStatMap.lua");
        if stat_map_path.is_file() {
            let src = std::fs::read_to_string(&stat_map_path)?;
            db.global_stat_map = parse_stat_map_block(&src, false);
        }

        let minions_path = data_dir.join("Minions.lua");
        if minions_path.is_file() {
            let src = std::fs::read_to_string(&minions_path)?;
            for m in parse_minions_lua(&src) {
                db.minions.insert(m.id.clone(), m);
            }
        }

        let skills_dir = data_dir.join("Skills");
        if skills_dir.is_dir() {
            for entry in std::fs::read_dir(&skills_dir)? {
                let path = entry?.path();
                if path.extension().and_then(|s| s.to_str()) != Some("lua") {
                    continue;
                }
                let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if fname.starts_with("spectre") || fname.starts_with("minion") {
                    continue;
                }
                let src = std::fs::read_to_string(&path)?;
                for eff in parse_skills_lua(&src) {
                    db.effects.insert(eff.id.clone(), eff);
                }
            }
        }
        Ok(db)
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn resolve_effect(
        &self,
        skill_id: &str,
        gem_id: &str,
        variant_id: Option<&str>,
        name_spec: &str,
    ) -> Option<&GrantedEffectDef> {
        if !skill_id.is_empty() {
            if let Some(eff) = self.effects.get(skill_id) {
                return Some(eff);
            }
        }
        if !gem_id.is_empty() {
            if let Some(g) = self.gems_by_id.get(gem_id) {
                if let Some(eff) = self.effects.get(&g.granted_effect_id) {
                    return Some(eff);
                }
            }
        }
        if let Some(vid) = variant_id {
            if let Some(eff) = self.effects.get(vid) {
                return Some(eff);
            }
            if let Some(gid) = self.gems_by_name.get(&vid.to_ascii_lowercase()) {
                if let Some(eff) = self.effects.get(gid) {
                    return Some(eff);
                }
            }
        }
        if !name_spec.is_empty() {
            if let Some(gid) = self.gems_by_name.get(&name_spec.to_ascii_lowercase()) {
                if let Some(eff) = self.effects.get(gid) {
                    return Some(eff);
                }
            }
        }
        None
    }

    pub fn resolve_non_vaal_effect(
        &self,
        skill_id: &str,
        gem_id: &str,
        variant_id: Option<&str>,
        name_spec: &str,
    ) -> Option<&GrantedEffectDef> {
        if !gem_id.is_empty() {
            if let Some(g) = self.gems_by_id.get(gem_id) {
                if g.is_vaal {
                    if let Some(sec) = &g.secondary_granted_effect_id {
                        if let Some(eff) = self.effects.get(sec) {
                            return Some(eff);
                        }
                    }
                }
            }
        }
        self.resolve_effect(skill_id, gem_id, variant_id, name_spec)
    }

    pub fn stat_mappings<'a>(
        &'a self,
        eff: &'a GrantedEffectDef,
        stat: &str,
    ) -> Option<&'a [SkillModMapping]> {
        eff.local_stat_map
            .get(stat)
            .or_else(|| self.global_stat_map.get(stat))
            .map(Vec::as_slice)
    }

    pub fn eval_skill_stats(
        &self,
        game: Game,
        eff: &GrantedEffectDef,
        level: u32,
        quality: u32,
        char_level: u32,
    ) -> (FxHashMap<String, f64>, Option<SkillLevelDef>) {
        let mut out: FxHashMap<String, f64> = FxHashMap::default();
        if quality > 0 {
            for (k, per_q) in &eff.quality_stats {
                let v = (per_q * quality as f64).trunc();
                if v != 0.0 {
                    *out.entry(k.clone()).or_insert(0.0) += v;
                }
            }
        }
        for (k, v) in &eff.constant_stats {
            *out.entry(k.clone()).or_insert(0.0) += *v;
        }

        let ge_lvl = closest_level(&eff.levels, level);
        let ss_lvl = if eff.stat_set_levels.is_empty() {
            ge_lvl
        } else {
            closest_level(&eff.stat_set_levels, level).or(ge_lvl)
        };

        let merged = match (ge_lvl, ss_lvl) {
            (Some(g), Some(s)) => Some(SkillLevelDef {
                values: if !s.values.is_empty() { s.values.clone() } else { g.values.clone() },
                stat_interpolation: if !s.stat_interpolation.is_empty() {
                    s.stat_interpolation.clone()
                } else {
                    g.stat_interpolation.clone()
                },
                level_requirement: if g.level_requirement > 0 { g.level_requirement } else { s.level_requirement },
                actor_level: s.actor_level.or(g.actor_level),
                crit_chance: s.crit_chance.or(g.crit_chance),
                damage_effectiveness: s.damage_effectiveness.or(g.damage_effectiveness),
                base_multiplier: s.base_multiplier.or(g.base_multiplier),
                attack_speed_multiplier: s.attack_speed_multiplier.or(g.attack_speed_multiplier),
                attack_time: s.attack_time.or(g.attack_time),
                additional_attack_time: s.additional_attack_time.or(g.additional_attack_time),
                cooldown: s.cooldown.or(g.cooldown),
                mana_reservation_percent: s.mana_reservation_percent.or(g.mana_reservation_percent),
                mana_reservation_flat: s.mana_reservation_flat.or(g.mana_reservation_flat),
                life_reservation_percent: s.life_reservation_percent.or(g.life_reservation_percent),
                life_reservation_flat: s.life_reservation_flat.or(g.life_reservation_flat),
                mana_multiplier: s.mana_multiplier.or(g.mana_multiplier),
            }),
            (Some(g), None) => Some(g.clone()),
            (None, Some(s)) => Some(s.clone()),
            (None, None) => None,
        };

        let Some(lvl_row) = ss_lvl else {
            return (out, merged);
        };

        let actor_level = lvl_row
            .actor_level
            .filter(|&l| l > 0.0)
            .or_else(|| ge_lvl.map(|g| g.level_requirement as f64).filter(|&l| l > 0.0))
            .unwrap_or(char_level.max(1) as f64);

        let mut avail_eff: Option<f64> = None;
        for (idx, stat_name) in eff.stats.iter().enumerate() {
            let raw = lvl_row.values.get(idx).copied().unwrap_or(1.0);
            let interp = lvl_row.stat_interpolation.get(idx).copied().unwrap_or(1);
            let val = if interp == 3 {
                let e = *avail_eff.get_or_insert_with(|| match game {
                    Game::Poe1 => {
                        let base = 3.885209 + 0.360246 * (actor_level - 1.0);
                        base * eff.base_effectiveness
                            * (1.0 + eff.incremental_effectiveness).powf(actor_level - 1.0)
                    }
                    Game::Poe2 => {
                        3.885209
                            * eff.base_effectiveness
                            * (1.0 + eff.incremental_effectiveness * (actor_level - 1.0))
                            * (1.0 + eff.damage_incremental_effectiveness).powf(actor_level - 1.0)
                    }
                });
                (e * raw).round()
            } else {
                raw
            };
            *out.entry(stat_name.clone()).or_insert(0.0) += val;
        }

        (out, merged)
    }

    pub fn eval_stat_set_stats(
        &self,
        game: Game,
        eff: &GrantedEffectDef,
        stat_set_index: u32,
        level: u32,
        quality: u32,
        char_level: u32,
    ) -> (FxHashMap<String, f64>, Option<SkillLevelDef>) {
        if stat_set_index <= 1 {
            return self.eval_skill_stats(game, eff, level, quality, char_level);
        }
        let Some(ss) = eff.extra_stat_sets.get((stat_set_index - 2) as usize) else {
            return self.eval_skill_stats(game, eff, level, quality, char_level);
        };
        let mut out: FxHashMap<String, f64> = FxHashMap::default();
        if quality > 0 {
            for (k, per_q) in &eff.quality_stats {
                let v = (per_q * quality as f64).trunc();
                if v != 0.0 {
                    *out.entry(k.clone()).or_insert(0.0) += v;
                }
            }
        }
        for (k, v) in &ss.constant_stats {
            *out.entry(k.clone()).or_insert(0.0) += *v;
        }
        let ge_lvl = closest_level(&eff.levels, level);
        let ss_lvl = closest_level(&ss.levels, level).or(ge_lvl);
        let merged = match (ge_lvl, ss_lvl) {
            (Some(g), Some(s)) => Some(SkillLevelDef {
                values: if !s.values.is_empty() { s.values.clone() } else { g.values.clone() },
                stat_interpolation: if !s.stat_interpolation.is_empty() {
                    s.stat_interpolation.clone()
                } else {
                    g.stat_interpolation.clone()
                },
                level_requirement: if g.level_requirement > 0 { g.level_requirement } else { s.level_requirement },
                actor_level: s.actor_level.or(g.actor_level),
                crit_chance: s.crit_chance.or(g.crit_chance),
                damage_effectiveness: s.damage_effectiveness.or(g.damage_effectiveness),
                base_multiplier: s.base_multiplier.or(g.base_multiplier),
                attack_speed_multiplier: s.attack_speed_multiplier.or(g.attack_speed_multiplier),
                attack_time: s.attack_time.or(g.attack_time),
                additional_attack_time: s.additional_attack_time.or(g.additional_attack_time),
                cooldown: s.cooldown.or(g.cooldown),
                mana_reservation_percent: s.mana_reservation_percent.or(g.mana_reservation_percent),
                mana_reservation_flat: s.mana_reservation_flat.or(g.mana_reservation_flat),
                life_reservation_percent: s.life_reservation_percent.or(g.life_reservation_percent),
                life_reservation_flat: s.life_reservation_flat.or(g.life_reservation_flat),
                mana_multiplier: s.mana_multiplier.or(g.mana_multiplier),
            }),
            (Some(g), None) => Some(g.clone()),
            (None, Some(s)) => Some(s.clone()),
            (None, None) => None,
        };
        let Some(lvl_row) = ss_lvl else {
            return (out, merged);
        };
        let actor_level = lvl_row
            .actor_level
            .filter(|&l| l > 0.0)
            .or_else(|| ge_lvl.map(|g| g.level_requirement as f64).filter(|&l| l > 0.0))
            .unwrap_or(char_level.max(1) as f64);
        let mut avail_eff: Option<f64> = None;
        for (idx, stat_name) in ss.stats.iter().enumerate() {
            let raw = lvl_row.values.get(idx).copied().unwrap_or(1.0);
            let interp = lvl_row.stat_interpolation.get(idx).copied().unwrap_or(1);
            let val = if interp == 3 {
                let e = *avail_eff.get_or_insert_with(|| match game {
                    Game::Poe1 => {
                        let base = 3.885209 + 0.360246 * (actor_level - 1.0);
                        base * ss.base_effectiveness
                            * (1.0 + ss.incremental_effectiveness).powf(actor_level - 1.0)
                    }
                    Game::Poe2 => {
                        3.885209
                            * ss.base_effectiveness
                            * (1.0 + ss.incremental_effectiveness * (actor_level - 1.0))
                            * (1.0 + ss.damage_incremental_effectiveness).powf(actor_level - 1.0)
                    }
                });
                (e * raw).round()
            } else {
                raw
            };
            *out.entry(stat_name.clone()).or_insert(0.0) += val;
        }
        (out, merged)
    }
}

fn closest_level(map: &FxHashMap<u32, SkillLevelDef>, level: u32) -> Option<&SkillLevelDef> {
    if let Some(exact) = map.get(&level) {
        return Some(exact);
    }
    let mut best_below: Option<(u32, &SkillLevelDef)> = None;
    let mut smallest: Option<(u32, &SkillLevelDef)> = None;
    for (&k, v) in map {
        if k <= level && best_below.is_none_or(|(bk, _)| k > bk) {
            best_below = Some((k, v));
        }
        if smallest.is_none_or(|(sk, _)| k < sk) {
            smallest = Some((k, v));
        }
    }
    best_below.or(smallest).map(|(_, v)| v)
}

fn parse_gems_lua(src: &str) -> Vec<GemInfo> {
    let mut out = Vec::new();
    let mut cur: Option<GemInfo> = None;

    for raw in src.lines() {
        let line = raw.trim();
        if line.starts_with("[\"") && line.ends_with("] = {") {
            if let Some(prev) = cur.take() {
                if !prev.granted_effect_id.is_empty() {
                    out.push(prev);
                }
            }
            if let Some(id) = extract_between(line, "[\"", "\"]") {
                cur = Some(GemInfo {
                    id: id.to_string(),
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(g) = cur.as_mut() else {
            continue;
        };
        if let Some(v) = extract_str_field(line, "name = \"") {
            g.name = v;
        } else if let Some(v) = extract_str_field(line, "variantId = \"") {
            g.variant_id = Some(v);
        } else if let Some(v) = extract_str_field(line, "grantedEffectId = \"") {
            g.granted_effect_id = v;
        } else if let Some(v) = extract_str_field(line, "secondaryGrantedEffectId = \"") {
            g.secondary_granted_effect_id = Some(v);
        } else if let Some(v) = extract_str_field(line, "additionalGrantedEffectId1 = \"") {
            g.additional_granted_effect_id = Some(v);
        } else if line.starts_with("vaalGem = true") {
            g.is_vaal = true;
        } else if line.starts_with("support = true") {
            g.is_support = true;
        }
    }
    if let Some(prev) = cur {
        if !prev.granted_effect_id.is_empty() {
            out.push(prev);
        }
    }
    out
}

fn parse_skills_lua(src: &str) -> Vec<GrantedEffectDef> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut starts: Vec<(usize, String)> = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = src[pos..].find("skills[\"") {
        let abs = pos + rel;
        let after = &src[abs + 8..];
        if let Some(end_q) = after.find("\"] = {") {
            let id = after[..end_q].to_string();
            starts.push((abs, id));
            pos = abs + 8 + end_q + 6;
        } else {
            pos = abs + 8;
        }
    }

    for i in 0..starts.len() {
        let (start, ref id) = starts[i];
        let end = if i + 1 < starts.len() {
            starts[i + 1].0
        } else {
            bytes.len()
        };
        let chunk = &src[start..end];
        out.push(parse_single_skill(id, chunk));
    }
    out
}

fn parse_single_skill(id: &str, chunk: &str) -> GrantedEffectDef {
    let mut eff = GrantedEffectDef {
        id: id.to_string(),
        cast_time: 1.0,
        base_effectiveness: 1.0,
        first_part_dps_mult: 1.0,
        ..Default::default()
    };

    let mut in_stat_sets = false;
    let mut stat_sets_depth = 0i32;
    let mut cur_stat_set_idx: u32 = 0;
    let mut cur_stat_set_depth = 0i32;
    let mut cur_extra_ss: Option<StatSetDef> = None;
    let mut in_stats = false;
    let mut in_const_stats = false;
    let mut in_qual_stats = false;
    let mut in_base_flags = false;
    let mut in_add_flags = false;
    let mut in_minion_list = false;
    let mut in_levels = false;
    let mut in_parts = false;
    let mut parts_seen = 0u32;
    let mut in_base_mods = false;
    let mut base_mods_depth = 0i32;
    let mut in_stat_map = false;
    let mut stat_map_buf = String::new();
    let mut brace_depth = 0i32;
    let mut stat_map_depth = 0i32;

    for raw in chunk.lines() {
        let line = raw.trim();
        let opens = line.bytes().filter(|&b| b == b'{').count() as i32;
        let closes = line.bytes().filter(|&b| b == b'}').count() as i32;
        let prev_depth = brace_depth;
        brace_depth += opens - closes;

        if in_stat_map {
            stat_map_buf.push_str(line);
            stat_map_buf.push('\n');
            if brace_depth <= stat_map_depth {
                in_stat_map = false;
                let parsed = parse_stat_map_block(&stat_map_buf, true);
                if let Some(ss) = cur_extra_ss.as_mut() {
                    for (k, v) in parsed {
                        ss.local_stat_map.entry(k).or_insert(v);
                    }
                } else {
                    for (k, v) in parsed {
                        eff.local_stat_map.entry(k).or_insert(v);
                    }
                }
                stat_map_buf.clear();
            }
            continue;
        }

        if in_stat_sets && cur_stat_set_idx > 0 && brace_depth <= cur_stat_set_depth {
            if let Some(ss) = cur_extra_ss.take() {
                eff.extra_stat_sets.push(ss);
            }
            cur_stat_set_idx = 0;
            in_stats = false;
            in_const_stats = false;
            in_base_flags = false;
            in_levels = false;
        }
        if in_stat_sets && brace_depth <= stat_sets_depth {
            in_stat_sets = false;
            continue;
        }

        if line == "statSets = {" {
            in_stat_sets = true;
            stat_sets_depth = prev_depth;
            continue;
        }
        if in_stat_sets && cur_stat_set_idx == 0 && line.starts_with('[') && line.ends_with("] = {") {
            if let Ok(idx) = line[1..line.len() - 5].trim().parse::<u32>() {
                cur_stat_set_idx = idx;
                cur_stat_set_depth = prev_depth;
                if idx >= 2 {
                    cur_extra_ss = Some(StatSetDef {
                        base_effectiveness: 1.0,
                        ..Default::default()
                    });
                }
                continue;
            }
        }

        if line == "statMap = {" {
            in_stat_map = true;
            stat_map_depth = prev_depth;
            stat_map_buf.clear();
            continue;
        }
        if line == "stats = {" {
            in_stats = true;
            continue;
        }
        if line == "constantStats = {" {
            in_const_stats = true;
            continue;
        }
        if line == "qualityStats = {" {
            in_qual_stats = true;
            continue;
        }
        if line == "baseFlags = {" {
            in_base_flags = true;
            continue;
        }
        if line == "addFlags = {" {
            in_add_flags = true;
            continue;
        }
        if line == "minionList = {" {
            in_minion_list = true;
            continue;
        }
        if line == "levels = {" {
            in_levels = true;
            continue;
        }
        if in_base_mods {
            if let Some(rest) = line.strip_prefix("skill(\"dpsMultiplier\",") {
                let tok = rest.trim().split(',').next().unwrap_or("").trim().trim_end_matches(')');
                if let Ok(v) = tok.parse::<f64>() {
                    if v > 0.0 {
                        if let Some(sp_idx) = rest.find("skillPart = ") {
                            let num_s: String = rest[sp_idx + 12..]
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            if let Ok(part_no) = num_s.parse::<usize>() {
                                if part_no >= 1 {
                                    if eff.parts_dps_mult.len() < part_no {
                                        eff.parts_dps_mult.resize(part_no, 1.0);
                                    }
                                    eff.parts_dps_mult[part_no - 1] = v;
                                    if part_no == 1 {
                                        eff.first_part_dps_mult = v;
                                    }
                                }
                            }
                        } else {
                            eff.first_part_dps_mult = v;
                        }
                    }
                }
            } else if let Some(inner) = line.strip_prefix("flag(") {
                if !inner.contains("GlobalEffect") && !has_unhandled_skill_tag(inner) {
                    if let Some(fname) = extract_between(inner, "\"", "\"") {
                        eff.base_mod_flags.push(fname.to_string());
                    }
                }
            }
            if brace_depth <= base_mods_depth {
                in_base_mods = false;
            }
            continue;
        }
        if line == "baseMods = {" {
            in_base_mods = true;
            base_mods_depth = prev_depth;
            continue;
        }
        if line == "parts = {" && !in_stat_sets {
            in_parts = true;
            parts_seen = 0;
            continue;
        }
        if in_parts {
            if line == "{" {
                parts_seen += 1;
                eff.parts_area.push(None);
            } else if parts_seen >= 1 {
                if line.starts_with("area = false") {
                    if let Some(slot) = eff.parts_area.last_mut() {
                        *slot = Some(false);
                    }
                    if parts_seen == 1 {
                        eff.first_part_area = Some(false);
                    }
                } else if line.starts_with("area = true") {
                    if let Some(slot) = eff.parts_area.last_mut() {
                        *slot = Some(true);
                    }
                    if parts_seen == 1 {
                        eff.first_part_area = Some(true);
                    }
                }
            }
            if brace_depth <= 1 {
                in_parts = false;
            }
            continue;
        }
        if line == "}," || line == "}" {
            in_stats = false;
            in_const_stats = false;
            in_qual_stats = false;
            in_base_flags = false;
            in_add_flags = false;
            in_minion_list = false;
            in_levels = false;
            continue;
        }

        if in_stats {
            if let Some(s) = extract_between(line, "\"", "\"") {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.stats.push(s.to_string());
                } else {
                    eff.stats.push(s.to_string());
                }
            }
            continue;
        }
        if in_const_stats {
            if let Some((k, v)) = parse_stat_pair_line(line) {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.constant_stats.push((k, v));
                } else {
                    eff.constant_stats.push((k, v));
                }
            }
            continue;
        }
        if in_qual_stats {
            if let Some((k, v)) = parse_stat_pair_line(line) {
                eff.quality_stats.push((k, v));
            }
            continue;
        }
        if in_base_flags {
            if let Some((k, _)) = line.split_once(" = true") {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.base_flags.push(k.trim().to_string());
                } else {
                    eff.base_flags.push(k.trim().to_string());
                }
            }
            continue;
        }
        if in_add_flags {
            if let Some((k, _)) = line.split_once(" = true") {
                eff.add_flags.push(k.trim().to_string());
            }
            continue;
        }
        if in_minion_list {
            if let Some(m) = extract_between(line, "\"", "\"") {
                eff.minion_list.push(m.to_string());
            }
            continue;
        }
        if in_levels {
            if let Some((lvl, row)) = parse_level_line(line) {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.levels.insert(lvl, row);
                } else if cur_stat_set_idx == 1 {
                    eff.stat_set_levels.insert(lvl, row);
                } else {
                    eff.levels.insert(lvl, row);
                }
            }
            continue;
        }

        if let Some(ss) = cur_extra_ss.as_mut() {
            if let Some(v) = extract_str_field(line, "label = \"") {
                ss.label = v;
            } else if let Some(v) = extract_num_field(line, "baseEffectiveness = ") {
                ss.base_effectiveness = v;
            } else if let Some(v) = extract_num_field(line, "incrementalEffectiveness = ") {
                ss.incremental_effectiveness = v;
            } else if let Some(v) = extract_num_field(line, "damageIncrementalEffectiveness = ") {
                ss.damage_incremental_effectiveness = v;
            }
            continue;
        }

        if !in_stat_sets {
            if let Some(v) = extract_str_field(line, "name = \"") {
                eff.name = v;
            } else if line == "support = true," {
                eff.support = true;
            } else if let Some(v) = extract_num_field(line, "castTime = ") {
                eff.cast_time = v;
            } else if line.starts_with("skillTypes = {") {
                let mut rest = line;
                while let Some(idx) = rest.find("SkillType.") {
                    let after = &rest[idx + 10..];
                    let name: String = after
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        eff.skill_types.push(name);
                    }
                    rest = after;
                }
            }
        }
        if let Some(v) = extract_num_field(line, "baseEffectiveness = ") {
            eff.base_effectiveness = v;
        } else if let Some(v) = extract_num_field(line, "incrementalEffectiveness = ") {
            eff.incremental_effectiveness = v;
        } else if let Some(v) = extract_num_field(line, "damageIncrementalEffectiveness = ") {
            eff.damage_incremental_effectiveness = v;
        }
    }

    eff
}

fn parse_stat_pair_line(line: &str) -> Option<(String, f64)> {
    let key = extract_between(line, "\"", "\"")?.to_string();
    let after_key = line.split_once(&format!("\"{key}\""))?.1;
    let after_comma = after_key.split_once(',')?.1.trim();
    let num_tok: String = after_comma
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == 'E')
        .collect();
    let val = num_tok.parse::<f64>().ok()?;
    Some((key, val))
}

fn parse_level_line(line: &str) -> Option<(u32, SkillLevelDef)> {
    if !line.starts_with('[') {
        return None;
    }
    let close_br = line.find("] = {")?;
    let lvl: u32 = line[1..close_br].trim().parse().ok()?;
    let body = line[close_br + 5..].trim_end_matches("},").trim_end_matches('}');
    let mut row = SkillLevelDef::default();

    let mut pos = 0usize;
    while pos < body.len() {
        let rest = body[pos..].trim_start();
        if rest.is_empty() {
            break;
        }
        let first = rest.as_bytes()[0];
        if first.is_ascii_digit() || first == b'-' {
            let end = rest.find(',').unwrap_or(rest.len());
            if let Ok(n) = rest[..end].trim().parse::<f64>() {
                row.values.push(n);
            }
            pos = body.len() - rest.len() + end + if end < rest.len() { 1 } else { 0 };
        } else {
            break;
        }
    }

    row.level_requirement = extract_num_field(body, "levelRequirement = ")
        .map(|v| v.max(0.0) as u32)
        .unwrap_or(0);
    row.actor_level = extract_num_field(body, "actorLevel = ").filter(|&v| v > 0.0);
    row.crit_chance = extract_num_field(body, "critChance = ");
    row.damage_effectiveness = extract_num_field(body, "damageEffectiveness = ");
    row.base_multiplier = extract_num_field(body, "baseMultiplier = ");
    row.attack_speed_multiplier = extract_num_field(body, "attackSpeedMultiplier = ");
    row.attack_time = extract_num_field(body, "attackTime = ");
    row.additional_attack_time = extract_num_field(body, "additionalAttackTime = ");
    row.cooldown = extract_num_field(body, "cooldown = ");
    row.mana_reservation_percent = extract_num_field(body, "manaReservationPercent = ");
    row.mana_reservation_flat = extract_num_field(body, "manaReservationFlat = ");
    row.life_reservation_percent = extract_num_field(body, "lifeReservationPercent = ");
    row.life_reservation_flat = extract_num_field(body, "lifeReservationFlat = ");
    row.mana_multiplier = extract_num_field(body, "manaMultiplier = ");

    if let Some(si_idx) = body.find("statInterpolation = {") {
        let after = &body[si_idx + 21..];
        if let Some(end) = after.find('}') {
            for tok in after[..end].split(',') {
                if let Ok(n) = tok.trim().parse::<u8>() {
                    row.stat_interpolation.push(n);
                }
            }
        }
    }
    Some((lvl, row))
}

fn parse_stat_map_block(src: &str, keep_empty: bool) -> FxHashMap<String, Vec<SkillModMapping>> {
    let mut map: FxHashMap<String, Vec<SkillModMapping>> = FxHashMap::default();
    let mut current_key: Option<String> = None;
    let mut current_items: Vec<SkillModMapping> = Vec::new();
    let mut cur_div = 1.0f64;
    let mut cur_mult = 1.0f64;
    let mut cur_val: Option<f64> = None;

    for raw in src.lines() {
        let line = raw.trim();
        if line.starts_with("[\"") && line.contains("\"] = {") {
            if let Some(k) = current_key.take() {
                finish_stat_map_entry(&mut map, k, &mut current_items, cur_div, cur_mult, cur_val, keep_empty);
            }
            current_key = extract_between(line, "[\"", "\"]").map(str::to_string);
            current_items.clear();
            cur_div = 1.0;
            cur_mult = 1.0;
            cur_val = None;
            continue;
        }
        if current_key.is_none() {
            continue;
        }
        if line == "}," || line == "}" {
            if let Some(k) = current_key.take() {
                finish_stat_map_entry(&mut map, k, &mut current_items, cur_div, cur_mult, cur_val, keep_empty);
            }
            continue;
        }
        if let Some(inner) = line.strip_prefix("mod(") {
            if let Some(m) = parse_mod_call(inner) {
                current_items.push(m);
            }
        } else if let Some(inner) = line.strip_prefix("flag(") {
            if let Some(name) = extract_between(inner, "\"", "\"") {
                let ge = extract_global_effect(inner);
                if !has_unhandled_skill_tag(inner) {
                    current_items.push(SkillModMapping::Flag {
                        name: name.to_string(),
                        global_effect: ge,
                    });
                }
            }
        } else if let Some(inner) = line.strip_prefix("skill(") {
            if let Some(key) = extract_between(inner, "\"", "\"") {
                let after = inner
                    .split_once(&format!("\"{key}\""))
                    .map(|(_, r)| r)
                    .unwrap_or("");
                let val = after
                    .split_once(',')
                    .and_then(|(_, r)| {
                        let tok = r.trim().trim_end_matches("),").trim_end_matches(')');
                        if tok == "nil" {
                            None
                        } else {
                            tok.parse::<f64>().ok()
                        }
                    });
                current_items.push(SkillModMapping::SkillData {
                    key: key.to_string(),
                    value: val,
                    div: 1.0,
                });
            }
        } else if let Some(d) = extract_num_field(line, "div = ") {
            cur_div = d;
        } else if let Some(m) = extract_num_field(line, "mult = ") {
            cur_mult = m;
        } else if let Some(v) = extract_num_field(line, "value = ") {
            cur_val = Some(v);
        }
    }
    if let Some(k) = current_key.take() {
        finish_stat_map_entry(&mut map, k, &mut current_items, cur_div, cur_mult, cur_val, keep_empty);
    }
    map
}

fn finish_stat_map_entry(
    map: &mut FxHashMap<String, Vec<SkillModMapping>>,
    key: String,
    items: &mut Vec<SkillModMapping>,
    div: f64,
    mult: f64,
    override_val: Option<f64>,
    keep_empty: bool,
) {
    if items.is_empty() {
        if keep_empty {
            map.insert(key, Vec::new());
        }
        return;
    }
    for item in items.iter_mut() {
        match item {
            SkillModMapping::Mod {
                value,
                div: d,
                mult: m,
                ..
            } => {
                *d = div;
                *m = mult;
                if value.is_none() && override_val.is_some() {
                    *value = override_val;
                }
            }
            SkillModMapping::SkillData { value, div: d, .. } => {
                *d = div;
                if value.is_none() && override_val.is_some() {
                    *value = override_val;
                }
            }
            SkillModMapping::Flag { .. } => {}
        }
    }
    map.insert(key, std::mem::take(items));
}

fn parse_mod_call(inner: &str) -> Option<SkillModMapping> {
    if inner.contains("effectType = \"Guard\"")
        || inner.contains("type = \"SkillName\"")
        || inner.contains("type = \"SkillId\"")
        || inner.contains("SkillType.RequiresShield")
    {
        return None;
    }
    let args = split_top_level_args(inner.trim_end_matches("),").trim_end_matches(')'));
    let name = args.first()?.trim().trim_matches('"').to_string();
    let ty = args.get(1)?.trim().trim_matches('"').to_string();
    if !matches!(ty.as_str(), "BASE" | "INC" | "MORE" | "FLAG" | "OVERRIDE" | "MAX" | "CHANCE") {
        return None;
    }
    let val_tok = args.get(2).map(|s| s.trim()).unwrap_or("nil");
    let value = if val_tok == "nil" {
        None
    } else if val_tok == "true" {
        Some(1.0)
    } else {
        val_tok.parse::<f64>().ok()
    };
    let flags = args.get(3).map(|s| eval_flag_expr(s, false)).unwrap_or(0);
    let keyword_flags = args.get(4).map(|s| eval_flag_expr(s, true)).unwrap_or(0);
    let global_effect = extract_global_effect(inner);

    let mut tags = Vec::new();
    for raw_arg in args.iter().skip(5) {
        let arg = raw_arg.trim();
        if !arg.starts_with('{') {
            continue;
        }
        let Some(tag_ty) = extract_str_field(arg, "type = \"") else {
            continue;
        };
        match tag_ty.as_str() {
            "GlobalEffect" | "SkillType" | "ModFlagOr" => {}
            "Condition" | "ActorCondition" => {
                if arg.contains("AffectedByVaal") {
                    continue;
                }
                if arg.contains("varList") {
                    if arg.contains("averageRepeat") {
                        tags.push(SkillModTag::Condition {
                            var: "averageRepeat".to_string(),
                            neg: false,
                        });
                        continue;
                    }
                    return None;
                }
                let var = extract_str_field(arg, "var = \"")?;
                let actor = extract_str_field(arg, "actor = \"");
                let is_enemy = actor.as_deref() == Some("enemy");
                if actor.is_some() && actor.as_deref() != Some("player") && !is_enemy {
                    return None;
                }
                let neg = arg.contains("neg = true");
                let norm_var = if is_enemy && !var.starts_with("Enemy") {
                    format!("Enemy{var}")
                } else {
                    var
                };
                tags.push(SkillModTag::Condition { var: norm_var, neg });
            }
            "Multiplier" => {
                let var = extract_str_field(arg, "var = \"")?;
                let div = extract_num_field(arg, "div = ").unwrap_or(1.0).max(1e-9);
                let limit = extract_num_field(arg, "limit = ");
                tags.push(SkillModTag::Multiplier { var, div, limit });
            }
            "PerStat" => {
                let div = extract_num_field(arg, "div = ").unwrap_or(1.0).max(1e-9);
                if let Some(stat) = extract_str_field(arg, "stat = \"") {
                    tags.push(SkillModTag::PerStat { stat, div });
                } else if arg.contains("ArmourOnWeapon 2") && arg.contains("EvasionOnWeapon 2") {
                    tags.push(SkillModTag::PerStat {
                        stat: "ArmourPlusEvasionOnShield".to_string(),
                        div,
                    });
                } else {
                    return None;
                }
            }
            "PercentStat" => {
                let stat = extract_str_field(arg, "stat = \"")?;
                let percent = extract_num_field(arg, "percent = ")?;
                tags.push(SkillModTag::PercentStat { stat, percent });
            }
            "MultiplierThreshold" => {
                let var = extract_str_field(arg, "var = \"")?;
                let threshold = extract_num_field(arg, "threshold = ")?;
                let upper = arg.contains("upper = true");
                tags.push(SkillModTag::MultiplierThreshold {
                    var,
                    threshold,
                    upper,
                });
            }
            "StatThreshold" => {
                let stat = extract_str_field(arg, "stat = \"")?;
                let threshold = extract_num_field(arg, "threshold = ")?;
                let upper = arg.contains("upper = true");
                tags.push(SkillModTag::StatThreshold {
                    stat,
                    threshold,
                    upper,
                });
            }
            "DistanceRamp" => {
                tags.push(SkillModTag::DistanceRamp {
                    scale: eval_distance_ramp(arg, 10.0),
                });
            }
            "MeleeProximity" => {}
            _ => return None,
        }
    }

    Some(SkillModMapping::Mod {
        name,
        ty,
        value,
        flags,
        keyword_flags,
        global_effect,
        div: 1.0,
        mult: 1.0,
        tags,
    })
}

fn eval_distance_ramp(arg: &str, dist: f64) -> f64 {
    let Some(idx) = arg.find("ramp = {") else {
        return 1.0;
    };
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut rest = &arg[idx + 8..];
    while let Some(o) = rest.find('{') {
        let after = &rest[o + 1..];
        let Some(c) = after.find('}') else {
            break;
        };
        let mut it = after[..c].split(',');
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            if let (Ok(x), Ok(y)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                pts.push((x, y));
            }
        }
        rest = &after[c + 1..];
    }
    if pts.len() < 2 {
        return 1.0;
    }
    if dist <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        if dist <= w[1].0 {
            let t = (dist - w[0].0) / (w[1].0 - w[0].0).max(1e-9);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    pts.last().map(|p| p.1).unwrap_or(1.0)
}

fn has_unhandled_skill_tag(s: &str) -> bool {
    let has_cond = s.contains("type = \"Condition\"") && !s.contains("AffectedByVaal");
    has_cond
        || s.contains("type = \"ActorCondition\"")
        || s.contains("type = \"PerStat\"")
        || s.contains("type = \"Multiplier\"")
        || s.contains("type = \"SkillName\"")
        || s.contains("type = \"SkillId\"")
        || s.contains("type = \"StatThreshold\"")
        || s.contains("effectType = \"Guard\"")
}

fn extract_global_effect(s: &str) -> Option<String> {
    if !s.contains("GlobalEffect") {
        return None;
    }
    extract_str_field(s, "effectType = \"")
}

fn eval_flag_expr(expr: &str, is_kw: bool) -> u64 {
    let is_and = expr.contains("bit.band(") && !expr.contains("bit.bor(");
    let mut acc = if is_and { u64::MAX } else { 0u64 };
    let mut found = false;
    let prefix = if is_kw { "KeywordFlag." } else { "ModFlag." };
    let mut rest = expr;
    while let Some(idx) = rest.find(prefix) {
        let after = &rest[idx + prefix.len()..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let bit = if is_kw {
            kw_flag_bit(&name)
        } else {
            mod_flag_bit(&name)
        };
        if is_and {
            acc &= bit;
        } else {
            acc |= bit;
        }
        found = true;
        rest = after;
    }
    if found { acc } else { 0 }
}

fn mod_flag_bit(name: &str) -> u64 {
    match name {
        "Attack" => 0x0001,
        "Spell" => 0x0002,
        "Hit" => 0x0004,
        "Dot" => 0x0008,
        "Cast" => 0x0010,
        "Thorns" => 0x0020,
        "Melee" => 0x0100,
        "Area" => 0x0200,
        "Projectile" => 0x0400,
        "Ailment" => 0x0800,
        "MeleeHit" => 0x1000,
        "Weapon" => 0x2000,
        "Axe" => 0x1_0000,
        "Bow" => 0x2_0000,
        "Claw" => 0x4_0000,
        "Dagger" => 0x8_0000,
        "Mace" => 0x10_0000,
        "Staff" => 0x20_0000,
        "Sword" => 0x40_0000,
        "Wand" => 0x80_0000,
        "Unarmed" => 0x100_0000,
        "Crossbow" => 0x400_0000,
        "Flail" => 0x800_0000,
        "Spear" => 0x1000_0000,
        "Quarterstaff" => 0x2000_0000,
        "Talisman" => 0x4000_0000,
        "WeaponMelee" => 0x1_0000_0000,
        "WeaponRanged" => 0x2_0000_0000,
        "Weapon1H" => 0x4_0000_0000,
        "Weapon2H" => 0x8_0000_0000,
        _ => 0,
    }
}

fn kw_flag_bit(name: &str) -> u64 {
    match name {
        "Aura" => 0x0001,
        "Curse" => 0x0002,
        "Warcry" => 0x0004,
        "Movement" => 0x0008,
        "Physical" => 0x0010,
        "Fire" => 0x0020,
        "Cold" => 0x0040,
        "Lightning" => 0x0080,
        "Chaos" => 0x0100,
        "Vaal" => 0x0200,
        "Bow" => 0x0400,
        "Arrow" => 0x0800,
        "Trap" => 0x1000,
        "Mine" => 0x2000,
        "Totem" => 0x4000,
        "Minion" => 0x8000,
        "Attack" => 0x1_0000,
        "Spell" => 0x2_0000,
        "Hit" => 0x4_0000,
        "Ailment" => 0x8_0000,
        "Brand" => 0x10_0000,
        "Poison" => 0x20_0000,
        "Bleed" => 0x40_0000,
        "Ignite" => 0x80_0000,
        "PhysicalDot" => 0x0100_0000,
        "LightningDot" => 0x0200_0000,
        "ColdDot" => 0x0400_0000,
        "FireDot" => 0x0800_0000,
        "ChaosDot" => 0x1000_0000,
        "MatchAll" => 0x4000_0000,
        _ => 0,
    }
}

fn split_top_level_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut start = 0usize;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_str = !in_str;
        } else if !in_str {
            match b {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn extract_between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let i = s.find(open)?;
    let rest = &s[i + open.len()..];
    let j = rest.find(close)?;
    Some(&rest[..j])
}

fn extract_str_field(line: &str, prefix: &str) -> Option<String> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_num_field(line: &str, prefix: &str) -> Option<f64> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let tok: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == 'E')
        .collect();
    tok.parse().ok()
}

fn parse_minions_lua(src: &str) -> Vec<MinionDef> {
    let mut out = Vec::new();
    let mut cur: Option<MinionDef> = None;
    for raw in src.lines() {
        let line = raw.trim();
        if let Some(after) = line.strip_prefix("minions[\"") {
            if let Some(prev) = cur.take() {
                if !prev.id.is_empty() {
                    out.push(prev);
                }
            }
            if let Some((id, _)) = after.split_once("\"]") {
                cur = Some(MinionDef {
                    id: id.to_string(),
                    damage: 1.0,
                    damage_spread: 0.2,
                    attack_time: 1.0,
                    crit_chance: 5.0,
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(m) = cur.as_mut() else {
            continue;
        };
        if let Some(v) = extract_str_field(line, "name = \"") {
            m.name = v;
        } else if let Some(v) = extract_num_field(line, "damage = ") {
            m.damage = v;
        } else if let Some(v) = extract_num_field(line, "damageSpread = ") {
            m.damage_spread = v;
        } else if let Some(v) = extract_num_field(line, "attackTime = ") {
            m.attack_time = v;
        } else if let Some(v) = extract_num_field(line, "critChance = ") {
            m.crit_chance = v;
        } else if let Some(v) = extract_num_field(line, "damageFixup = ") {
            m.damage_fixup = v;
        } else if let Some(v) = extract_str_field(line, "limit = \"") {
            m.limit = Some(v);
        }
    }
    if let Some(prev) = cur {
        if !prev.id.is_empty() {
            out.push(prev);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_real_poe1_and_poe2_skill_databases_without_lua() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe1_data = root.join("src-tauri/resources/pob1/Data");
        if poe1_data.is_dir() {
            let db = SkillDatabase::load_from_data_dir(&poe1_data).unwrap();
            assert!(db.gems_by_id.len() > 600);
            assert!(db.effects.len() > 600);
            assert!(db.global_stat_map.len() > 400);

            let det = db.effects.get("Determination").unwrap();
            assert!(det.is_aura());
            let (stats, _) = db.eval_skill_stats(Game::Poe1, det, 20, 0, 90);
            assert_eq!(stats.get("base_physical_damage_reduction_rating").copied(), Some(1026.0));

            let arc = db.effects.get("Arc").unwrap();
            assert!(arc.is_spell());
            let (arc_stats, lvl) = db.eval_skill_stats(Game::Poe1, arc, 20, 0, 90);
            let lo = arc_stats.get("spell_minimum_base_lightning_damage").copied().unwrap_or(0.0);
            let hi = arc_stats.get("spell_maximum_base_lightning_damage").copied().unwrap_or(0.0);
            assert!(lo > 100.0 && hi > 500.0, "Arc lv20 dmg {lo}-{hi}");
            assert_eq!(lvl.and_then(|l| l.crit_chance), Some(6.0));
        }

        let poe2_data = root.join("src-tauri/resources/pob/Data");
        if poe2_data.is_dir() {
            let db = SkillDatabase::load_from_data_dir(&poe2_data).unwrap();
            assert!(db.gems_by_id.len() > 500);
            assert!(db.effects.len() > 500);
            assert!(db.global_stat_map.len() > 400);

            let la = db.effects.get("LightningArrowPlayer").unwrap();
            assert!(la.is_attack());
            let (_, lvl) = db.eval_skill_stats(Game::Poe2, la, 20, 0, 90);
            assert!((lvl.and_then(|l| l.base_multiplier).unwrap_or(0.0) - 2.5).abs() < 1e-6);
        }
    }
}
