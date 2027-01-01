//! Replaces what PoB says about the game with what the game files say.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use redux_core::{Error, Result};
use redux_data::game_export::GameExport;
use redux_data::stored::lean;
use redux_data::{AffixTags, GrantedEffectDef, MinionDef, MinionRules, SkillLevelDef, SkillRules};
use rustc_hash::FxHashMap;
use serde::Serialize;
use serde_json::{json, Value};

use crate::data_files::{read_manifest, affix_key, base_key, gem_key, keep_last, lean_row, line_key, minion_key, skill_key, skill_row, EngineData, Folder, GameRows, Manifest, Writer, NO_WORDS};

/// The files the game export can fill, largest first.
pub const PARTS: [&str; 10] =
    ["skills", "line_numbers", "other_affixes", "gems", "bases", "equipment_affixes", "minions", "runes", "timeless_passives", "monster_levels"];

/// Fields where PoB's value stays when the two differ, and why.
pub const KEPT_FROM_POB: [(&str, &str, &str); 14] = [
    ("gems", "granted_effect_display_order", "the order in which a gem lists its skills is our choice"),
    ("skills", "extra_stat_sets", "the export lists every stat set and PoB the ones worth showing; three have other values"),
    ("skills", "weapon_types", "the export lacks trap tools, bucklers and targes, and calls a quarterstaff a staff"),
    ("skills", "levels", "the export lacks the additional attack time and leaves zeros at the end out; PoB writes five itself"),
    ("skills", "stat_set_levels", "the export leaves zeros at the end out, and has no stat sets for command skills"),
    ("skills", "stats", "the export has no stat sets for command skills"),
    ("skills", "skill_types", "PoB adds types by hand"),
    ("skills", "name", "the game has no name for these"),
    ("skills", "hidden", "what to list is our choice"),
    ("skills", "from_item", "PoB places these by hand"),
    ("skills", "from_tree", "PoB places these by hand"),
    ("bases", "implicits", "the export lacks the granted skill of shields and trap tools and the charm slots of belts"),
    ("minions", "skills", "PoB adds skills by hand"),
    ("minions", "limit", "the names of the limits are PoB's"),
];

/// Every way the game files differ from PoB, by file and field.
#[derive(Debug, Default, Serialize)]
pub struct Differences {
    pub only_in_pob: BTreeMap<String, Vec<String>>,
    pub only_in_game: BTreeMap<String, Vec<String>>,
    pub changed: BTreeMap<String, BTreeMap<String, Value>>,
    /// Skills PoB leaves out of its minions' lists; with them a minion would open on another skill.
    pub left_out: Vec<String>,
    #[serde(skip)]
    pub rows: BTreeMap<String, usize>,
}

fn invalid(error: redux_data::Error) -> Error {
    Error::InvalidData(error.to_string())
}

fn comparable<T: Serialize + Default>(row: &T) -> Result<BTreeMap<String, Value>> {
    let Value::Object(fields) = lean(row).map_err(invalid)? else {
        return Ok(BTreeMap::new());
    };
    let sorted = |(name, mut value): (String, Value)| {
        if let (true, Some(items)) = (name.ends_with("_types") && !name.contains("require"), value.as_array_mut()) {
            items.sort_by_key(Value::to_string);
        }
        (name, value)
    };
    Ok(fields.into_iter().map(sorted).collect())
}

fn changed_level_fields(own: &Value, game: &Value) -> Value {
    let (Value::Object(own), Value::Object(game)) = (own, game) else {
        return json!([own, game]);
    };
    let levels: BTreeSet<&String> = own.keys().chain(game.keys()).collect();
    let first = levels.into_iter().find(|level| own.get(*level) != game.get(*level));
    let blank = serde_json::to_value(SkillLevelDef::default()).unwrap_or_default();
    let shown = |rows: &serde_json::Map<String, Value>| {
        let mut row = rows.get(first?)?.clone();
        row.as_object_mut()?.retain(|field, value| blank.get(field) != Some(value));
        Some(row)
    };
    json!([format!("level {}", first.map_or("", String::as_str)), shown(own), shown(game)])
}

impl Differences {
    fn compare<T: Serialize + Default>(&mut self, file: &str, id: &str, own: &T, game: &T) -> Result<()> {
        *self.rows.entry(file.into()).or_default() += 1;
        let (own, game) = (comparable(own)?, comparable(game)?);
        for field in own.keys().chain(game.keys()).collect::<BTreeSet<_>>() {
            let (before, after) = (own.get(field).unwrap_or(&Value::Null), game.get(field).unwrap_or(&Value::Null));
            if before != after {
                let shown = if field.ends_with("levels") { changed_level_fields(before, after) } else { json!([before, after]) };
                let rows = self.changed.entry(file.into()).or_default().entry(field.clone()).or_insert_with(|| json!({}));
                rows[id] = shown;
            }
        }
        Ok(())
    }

    /// Puts the game's rows in place of the ones in `own`; a row the game lacks stays, and one that is new to `own` goes last.
    fn take<T: Serialize + Default>(&mut self, file: &str, own: &mut Vec<T>, game: Vec<T>, id: impl Fn(&T) -> String, keep_rules: impl Fn(T, &mut T)) -> Result<()> {
        let mut left: Vec<Option<T>> = game.into_iter().map(Some).collect();
        let place: BTreeMap<String, usize> = left.iter().enumerate().filter_map(|(at, row)| Some((id(row.as_ref()?), at))).collect();
        let mut kept = Vec::new();
        for row in own.iter_mut() {
            let Some(mut new) = place.get(&id(row)).and_then(|at| left[*at].take()) else {
                kept.push(id(row));
                continue;
            };
            keep_rules(std::mem::take(row), &mut new);
            *row = new;
        }
        self.only_in_pob.insert(file.into(), kept);
        self.only_in_game.insert(file.into(), left.iter().flatten().map(&id).collect());
        own.extend(left.into_iter().flatten());
        Ok(())
    }

    fn compare_all<T: Serialize + Default>(&mut self, file: &str, own: &[T], game: &[T], id: impl Fn(&T) -> String) -> Result<()> {
        let own: BTreeMap<String, &T> = own.iter().map(|row| (id(row), row)).collect();
        for row in game {
            if let Some(own) = own.get(&id(row)) {
                self.compare(file, &id(row), *own, row)?;
            }
        }
        Ok(())
    }
}

fn facts_of(skill: &GrantedEffectDef) -> GrantedEffectDef {
    let mut skill = skill.clone();
    SkillRules::take_from(&mut skill);
    skill
}

const QUARTERSTAFF: &str = "Quarterstaff";

/// PoE 1 spectre skills whose levels PoB writes itself, because the game hides what they do.
const HAND_WRITTEN_LEVELS: [&str; 5] =
    ["DTTHellscapeStabWeb", "EmptyActionSpellWarlordGrandmaster", "GAHarvestCrabDashSlam", "GAHarvestRhexDashSlash", "GSHarvestRhexScreech"];

/// Whether `ours` holds all of `game` and more.
fn adds_to(ours: &[String], game: &[String]) -> bool {
    game.iter().all(|name| ours.contains(name)) && ours.iter().any(|name| !game.contains(name))
}

fn keep_level(pob: &SkillLevelDef, game: &mut SkillLevelDef) {
    game.additional_attack_time = pob.additional_attack_time;
    let shared = game.values.len();
    if pob.values.len() > shared && pob.values[..shared] == game.values && pob.values[shared..].iter().all(|value| *value == 0.0) {
        game.values.clone_from(&pob.values);
        game.stat_interpolation.clone_from(&pob.stat_interpolation);
    }
}

fn keep_levels(pob: &FxHashMap<u32, SkillLevelDef>, game: &mut FxHashMap<u32, SkillLevelDef>) {
    for (level, row) in game {
        if let Some(own) = pob.get(level) {
            keep_level(own, row);
        }
    }
}

/// A name the game leaves open for the kind of skill that triggers it, with that kind filled in.
fn with_context(name: &str) -> String {
    name.replace("(<<support_context_attack>>)", "(Attack)").replace("(<<support_context_spell>>)", "(Spell)")
}

fn keep_skill_rules(mut pob: GrantedEffectDef, game: &mut GrantedEffectDef) {
    let rules = SkillRules::take_from(&mut pob);
    keep_levels(&pob.levels, &mut game.levels);
    keep_levels(&pob.stat_set_levels, &mut game.stat_set_levels);
    if HAND_WRITTEN_LEVELS.contains(&game.id.as_str()) {
        game.levels = pob.levels;
        game.stats = pob.stats;
        game.constant_stats = pob.constant_stats;
    } else if game.stat_set_levels.is_empty() && !pob.stat_set_levels.is_empty() {
        game.stat_set_levels = pob.stat_set_levels;
        game.stats = pob.stats;
        game.constant_stats = pob.constant_stats;
        game.base_effectiveness = pob.base_effectiveness;
        game.incremental_effectiveness = pob.incremental_effectiveness;
        game.damage_incremental_effectiveness = pob.damage_incremental_effectiveness;
    }
    if game.name.is_empty() || game.name == game.id || with_context(&game.name) == pob.name {
        game.name = pob.name;
    }
    if adds_to(&pob.skill_types, &game.skill_types) {
        game.skill_types = pob.skill_types;
    }
    if adds_to(&pob.weapon_types, &game.weapon_types) || adds_to(&game.weapon_types, &pob.weapon_types) || pob.weapon_types.contains(&QUARTERSTAFF.to_string()) {
        game.weapon_types = pob.weapon_types;
    }
    game.extra_stat_sets = pob.extra_stat_sets;
    game.hidden = pob.hidden;
    game.from_item = pob.from_item;
    game.from_tree = pob.from_tree;
    rules.give_to(game);
}

fn keep_minion_rules(mut pob: MinionDef, game: &mut MinionDef) {
    MinionRules::take_from(&mut pob).give_to(game);
    game.limit = pob.limit;
    if adds_to(&pob.skills, &game.skills) {
        game.skills = pob.skills;
    }
}

/// The rows of `parts` as the export has them, without the skills we leave out of minion lists.
fn rows_of(export: &GameExport, parts: &[String], unlisted: &BTreeSet<String>) -> Result<GameRows> {
    let mut out = GameRows::new();
    for part in parts {
        let rows = match part.as_str() {
            "bases" => keyed(&export.bases, base_key, lean_row)?,
            "gems" => keyed(&export.gems, gem_key, lean_row)?,
            "skills" => keyed(&export.skills, skill_key, skill_row)?.into_iter().filter(|(id, _)| !unlisted.contains(id)).collect(),
            "minions" => keyed(&export.minions, minion_key, lean_row)?,
            "line_numbers" => keyed(&export.line_numbers, line_key, to_value)?,
            "equipment_affixes" => keyed(&export.equipment_affixes, affix_key, to_value)?,
            "other_affixes" => keyed(&export.other_affixes, affix_key, to_value)?,
            "runes" => serde_json::from_value(serde_json::to_value(&export.runes)?)?,
            "timeless_passives" | "monster_levels" => continue,
            other => return Err(Error::InvalidData(format!("the game export does not fill {other}; it fills {}", PARTS.join(", ")))),
        };
        if !rows.is_empty() {
            out.insert(part.clone(), rows);
        }
    }
    Ok(out)
}

/// Writes the game's files again from a new export and leaves our own files as they are.
pub fn refresh(root: &Path, export: &GameExport, source: String) -> Result<Manifest> {
    let unlisted: BTreeSet<String> = Folder(root).own("unlisted_skills")?;
    let old = read_manifest(root)?;
    let mut out = Writer { root, game: old.game, files: old.files };
    for (name, rows) in rows_of(export, &PARTS.map(str::to_string), &unlisted)? {
        if name == "runes" {
            out.table("game/runes", &rows)?;
        } else {
            out.table(&format!("game/{name}"), &rows.values().collect::<Vec<_>>())?;
        }
    }
    out.table("game/timeless_passives", &export.passives)?;
    out.table("game/monster_levels", &export.monster_levels)?;
    if !export.cluster_notable_order.is_empty() {
        out.table("game/cluster_notables", &export.cluster_notable_order)?;
    }
    out.finish(source)
}

fn keyed<T>(rows: &[T], key: impl Fn(&T) -> String, value: impl Fn(&T) -> Result<Value>) -> Result<BTreeMap<String, Value>> {
    rows.iter().map(|row| Ok((key(row), value(row)?))).collect()
}

fn to_value<T: Serialize>(row: &T) -> Result<Value> {
    Ok(serde_json::to_value(row)?)
}

impl EngineData {
    /// Fills `parts` from the game export and reports how they differ from what was there.
    pub fn take_game_facts(&mut self, export: GameExport, parts: &[String]) -> Result<Differences> {
        let mut found = Differences::default();
        let known: BTreeSet<&String> = self.skills.skills.iter().map(|skill| &skill.id).collect();
        let unlisted = self.skills.minions.iter().flat_map(|minion| &minion.skills).filter(|id| !known.contains(id));
        let unlisted: BTreeSet<String> = unlisted.cloned().collect();
        self.game_rows = rows_of(&export, parts, &unlisted)?;
        for part in parts {
            match part.as_str() {
                "bases" => {
                    found.compare_all(part, &self.bases.bases, &export.bases, base_key)?;
                    found.take(part, &mut self.bases.bases, export.bases.clone(), base_key, |pob, game| game.implicits = pob.implicits)?;
                }
                "gems" => {
                    found.compare_all(part, &self.skills.gems, &export.gems, gem_key)?;
                    found.take(part, &mut self.skills.gems, export.gems.clone(), gem_key, |pob, game| game.granted_effect_display_order = pob.granted_effect_display_order)?;
                }
                "skills" => {
                    keep_last(&mut self.skills.skills, |skill| &skill.id);
                    let own: Vec<GrantedEffectDef> = self.skills.skills.iter().map(facts_of).collect();
                    found.compare_all(part, &own, &export.skills, skill_key)?;
                    let mut game = export.skills.clone();
                    game.retain(|skill| !unlisted.contains(&skill.id));
                    found.left_out = export.skills.iter().map(skill_key).filter(|id| unlisted.contains(id)).collect();
                    game.iter_mut().for_each(|skill| skill.first_part_dps_mult = 1.0);
                    found.take(part, &mut self.skills.skills, game, skill_key, keep_skill_rules)?;
                }
                "minions" => {
                    keep_last(&mut self.skills.minions, |minion| &minion.id);
                    let mut own = self.skills.minions.clone();
                    own.iter_mut().for_each(|minion| drop(MinionRules::take_from(minion)));
                    found.compare_all(part, &own, &export.minions, minion_key)?;
                    found.take(part, &mut self.skills.minions, export.minions.clone(), minion_key, keep_minion_rules)?;
                }
                "monster_levels" => {
                    found.compare(part, "all", &self.skills.monster_levels, &export.monster_levels)?;
                    self.skills.monster_levels = export.monster_levels.clone();
                }
                "line_numbers" => {
                    let game = export.line_numbers.clone();
                    found.compare_all(part, &self.line_numbers, &game, line_key)?;
                    found.take(part, &mut self.line_numbers, game, line_key, |_, _| {})?;
                }
                "equipment_affixes" | "other_affixes" => {
                    let (mut equipment, mut other) = (self.bases.affix_tags.equipment(), self.bases.affix_tags.other());
                    let (own, game) = if part == "other_affixes" { (&mut other, &export.other_affixes) } else { (&mut equipment, &export.equipment_affixes) };
                    if !game.is_empty() {
                        found.compare_all(part, own, game, affix_key)?;
                        found.take(part, own, game.clone(), affix_key, |_, _| {})?;
                    }
                    self.bases.affix_tags = AffixTags::from_rows(equipment, other);
                }
                "runes" => {
                    let table = |runes| -> Result<BTreeMap<String, Value>> { Ok(serde_json::from_value(serde_json::to_value(runes)?)?) };
                    let (own, game) = (table(&self.bases.runes)?, table(&export.runes)?);
                    found.rows.insert(part.clone(), own.keys().filter(|name| game.contains_key(*name)).count());
                    let missing = |from: &BTreeMap<String, Value>, to: &BTreeMap<String, Value>| from.keys().filter(|name| !to.contains_key(*name)).cloned().collect();
                    found.only_in_pob.insert(part.clone(), missing(&own, &game));
                    found.only_in_game.insert(part.clone(), missing(&game, &own));
                    let by_slot = |value: &Value| {
                        let mut slots = value.as_array().cloned().unwrap_or_default();
                        slots.sort_by_key(|slot| slot["slot"].to_string());
                        slots
                    };
                    for (name, before) in &own {
                        let Some(after) = game.get(name) else { continue };
                        for (before, after) in by_slot(before).iter().zip(&by_slot(after)).filter(|(before, after)| before != after) {
                            let rows = found.changed.entry(part.clone()).or_default().entry("slots".into()).or_insert_with(|| json!({}));
                            rows[format!("{name} / {}", before["slot"])] = json!([before, after]);
                        }
                    }
                    if !game.is_empty() {
                        let mut runes = game.clone();
                        runes.extend(own.into_iter().filter(|(name, own)| game.get(name).is_none_or(|game| by_slot(own) != by_slot(game))));
                        self.bases.runes = serde_json::from_value(serde_json::to_value(runes)?)?;
                    }
                }
                "timeless_passives" => {
                    let (own, game) = (self.bases.timeless.passives().clone(), &export.passives);
                    for (own, game) in [(own.additions, &game.additions), (own.nodes, &game.nodes)] {
                        for (at, (own, game)) in own.iter().zip(game).enumerate() {
                            found.compare(part, &format!("{at} {}", own.id), own, game)?;
                        }
                        if own.len() != game.len() {
                            found.only_in_game.entry(part.clone()).or_default().push(format!("{} rows, PoB {}", game.len(), own.len()));
                        }
                    }
                    let mut passives = export.passives.clone();
                    let own = self.bases.timeless.passives().nodes.iter();
                    for (node, own) in passives.nodes.iter_mut().zip(own).filter(|(node, _)| node.lines.is_empty()) {
                        node.lines.clone_from(&own.lines);
                        self.game_rows.entry(NO_WORDS.into()).or_default().insert(node.id.clone(), Value::Null);
                    }
                    self.bases.timeless = std::mem::take(&mut self.bases.timeless).with_passives(passives);
                }
                other => return Err(Error::InvalidData(format!("the game export does not fill {other}; it fills {}", PARTS.join(", ")))),
            }
        }
        if let Some(cluster) = Some(&export.cluster_notable_order).filter(|order| !order.is_empty() && parts.iter().any(|part| part == "bases")) {
            if *cluster != self.bases.cluster_notable_order {
                found.changed.entry("cluster_notables".into()).or_default().insert("order".into(), json!([self.bases.cluster_notable_order.len(), cluster.len()]));
            }
            self.bases.cluster_notable_order = cluster.clone();
        }
        self.unlisted_skills = unlisted;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redux_core::Game;

    fn read_pob() -> Option<EngineData> {
        let pob = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob");
        let mut data = pob.join("Data/ModCache.lua").is_file().then(|| EngineData::read_pob(Game::Poe2, &pob).unwrap())?;
        data.trees.clear();
        Some(data)
    }

    fn export_of(data: &EngineData) -> GameExport {
        let mut skills: Vec<GrantedEffectDef> = data.skills.skills.iter().map(facts_of).collect();
        keep_last(&mut skills, |skill| &skill.id);
        let mut minions = data.skills.minions.clone();
        minions.iter_mut().for_each(|minion| drop(MinionRules::take_from(minion)));
        GameExport {
            bases: data.bases.bases.clone(),
            cluster_notable_order: data.bases.cluster_notable_order.clone(),
            runes: data.bases.runes.clone(),
            equipment_affixes: data.bases.affix_tags.equipment(),
            other_affixes: data.bases.affix_tags.other(),
            passives: data.bases.timeless.passives().clone(),
            gems: data.skills.gems.clone(),
            skills,
            minions,
            monster_levels: data.skills.monster_levels.clone(),
            line_numbers: data.line_numbers.clone(),
        }
    }

    #[test]
    fn game_facts_and_our_own_rows_come_back_from_the_files() {
        let Some(mut data) = read_pob() else {
            return;
        };
        let mut export = export_of(&data);
        let missing = export.minions.pop().unwrap().id;
        let (minion, base) = (export.minions[0].id.clone(), export.bases[0].id.clone());
        export.minions[0].life = 7.5;
        export.bases[0].implicits.clear();
        let implicits = data.bases.bases[0].implicits.clone();

        let parts = PARTS.map(str::to_string);
        let found = data.take_game_facts(export, &parts).unwrap();
        assert_eq!(found.only_in_pob["minions"], std::slice::from_ref(&missing));
        let gems = data.skills.gems.clone();

        let folder = std::env::temp_dir().join(format!("redux-game-facts-{}", std::process::id()));
        data.write_files(&folder, "a test".into(), false).unwrap();
        let files = EngineData::read_files(Game::Poe2, &folder).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();

        assert_eq!(files.skills.minions.iter().find(|own| own.id == minion).unwrap().life, 7.5);
        assert!(files.skills.minions.iter().any(|own| own.id == missing));
        assert_eq!(files.bases.bases.iter().find(|own| own.id == base).unwrap().implicits, implicits);
        assert_eq!(files.skills.gems.len(), gems.len());
        assert!(files.skills.gems.iter().all(|gem| gems.contains(gem)));
    }

    #[test]
    fn an_unknown_part_is_an_error() {
        let Some(mut data) = read_pob() else {
            return;
        };
        let export = export_of(&data);
        assert!(data.take_game_facts(export, &["config_options".into()]).unwrap_err().to_string().contains("does not fill"));
    }
}
