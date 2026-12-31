//! Our own data files: `game/` holds what the game files say, `rules/` what we write by hand.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use redux_core::{Error, Game, Result};
use redux_data::stored::{lean, read};
use redux_data::{
    AffixTags, BaseParts, CalcSections, ConfigOptionIndex, GrantedEffectDef, MinionDef, MinionRules, ModCacheIndex, SeededConquest,
    SkillLevelDef, SkillParts, SkillRules, StatSetDef, StatSetRules, TimelessData,
};
use redux_mods::LineNumbers;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub game: Game,
    pub source: String,
    pub files: BTreeMap<String, u64>,
}

#[derive(Clone, Debug)]
pub enum CalcsTabSource {
    Pob(PathBuf),
    File(PathBuf),
}

impl CalcsTabSource {
    pub fn read(&self) -> redux_data::Result<CalcSections> {
        match self {
            Self::Pob(root) => CalcSections::load(root),
            Self::File(path) => read(path),
        }
    }
}

/// Everything the engine reads when it starts.
#[derive(Debug)]
pub struct EngineData {
    pub game: Game,
    pub bases: BaseParts,
    pub skills: SkillParts,
    pub lines: ModCacheIndex,
    pub line_numbers: Vec<LineNumbers>,
    pub config: ConfigOptionIndex,
    pub calcs_tab: Option<CalcsTabSource>,
    pub trees: Vec<(String, PathBuf)>,
}

fn invalid(error: redux_data::Error) -> Error {
    Error::InvalidData(error.to_string())
}

fn trees_in(folder: &Path) -> Vec<(String, PathBuf)> {
    let versions = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut trees: Vec<_> = versions.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path().join("tree.json"))).collect();
    trees.retain(|(_, path)| path.is_file());
    trees.sort();
    trees
}

impl EngineData {
    pub fn empty(game: Game) -> Self {
        Self {
            game,
            bases: BaseParts::default(),
            skills: SkillParts::default(),
            lines: ModCacheIndex::default(),
            line_numbers: Vec::new(),
            config: ConfigOptionIndex::default(),
            calcs_tab: None,
            trees: Vec::new(),
        }
    }

    pub fn read_pob(game: Game, root: &Path) -> Result<Self> {
        let data = root.join("Data");
        let scaling = std::fs::read_to_string(data.join("ModScalability.lua")).unwrap_or_default();
        Ok(Self {
            game,
            bases: BaseParts::read_pob(&data.join("Bases")).map_err(invalid)?,
            skills: SkillParts::read_pob(&data).map_err(invalid)?,
            lines: ModCacheIndex::load_from_lua_file(&data.join("ModCache.lua")).map_err(invalid)?.with_older_lines(game),
            line_numbers: LineNumbers::read_pob(&scaling),
            config: ConfigOptionIndex::load_from_lua_file(&root.join("Modules/ConfigOptions.lua")).map_err(invalid)?,
            calcs_tab: Some(CalcsTabSource::Pob(root.to_path_buf())),
            trees: trees_in(&root.join("TreeData")),
        })
    }

    pub fn read_files(game: Game, root: &Path) -> Result<Self> {
        let manifest: Manifest = read(&root.join(MANIFEST)).map_err(invalid)?;
        if manifest.format != FORMAT || manifest.game != game {
            return Err(Error::InvalidData(format!(
                "{} holds {} data in format {}, not {} data in format {FORMAT}",
                root.display(),
                manifest.game.id(),
                manifest.format,
                game.id()
            )));
        }
        let folder = Folder(root);
        let trees = trees_in(&root.join("trees"));
        let seeds = trees.iter().map(|(version, tree)| (version.clone(), tree.with_file_name("timeless.json")));
        let timeless = TimelessData::from_parts(
            folder.read("game/timeless_passives")?,
            folder.read("rules/timeless_archives")?,
            SeededConquest::from_files(seeds, None),
            vec![root.join("timeless")],
        );
        let (skills, minions) = std::thread::scope(|scope| {
            let minions = scope.spawn(|| folder.with_rules("game/minions", "rules/minions", |minion: &MinionDef| &minion.id, MinionRules::give_to));
            let skills = folder.skills();
            (skills, minions.join())
        });
        Ok(Self {
            game,
            bases: BaseParts {
                bases: folder.read("game/bases")?,
                renamed: folder.read("rules/renamed_bases")?,
                cluster_notable_order: folder.read("game/cluster_notables")?,
                charm_empowerments: folder.read("game/charm_empowerments")?,
                boss_skills: folder.read("rules/boss_skills")?,
                runes: folder.read("game/runes")?,
                affix_tags: AffixTags::from_files(folder.path("game/equipment_affixes"), folder.path("game/other_affixes")),
                timeless,
            },
            skills: SkillParts {
                gems: folder.read("game/gems")?,
                skills: skills?,
                mercenary_skills: folder.read("game/mercenary_skills")?,
                minions: minions.map_err(|_| Error::InvalidData("the minion files could not be read".into()))??,
                stat_map: folder.read("rules/skill_stats")?,
                monster_levels: folder.read("game/monster_levels")?,
                mercenary_builds: folder.read("game/mercenary_builds")?,
                mercenary_stat_map: folder.read("rules/mercenary_stats")?,
                skill_type_ids: folder.read("rules/skill_types")?,
            },
            lines: folder.read("rules/modifier_lines")?,
            line_numbers: folder.read("game/line_numbers")?,
            config: folder.read("rules/config_options")?,
            calcs_tab: Some(CalcsTabSource::File(folder.path("rules/calcs_tab"))),
            trees,
        })
    }

    /// Writes these data as our own files and copies the trees, and the large timeless jewel archives when asked to.
    pub fn write_files(mut self, root: &Path, source: String, with_archives: bool) -> Result<Manifest> {
        let mut out = Writer { root, files: BTreeMap::new() };
        let bases = &self.bases;
        out.table("game/bases", &bases.bases.iter().map(lean).collect::<redux_data::Result<Vec<_>>>().map_err(invalid)?)?;
        out.table("rules/renamed_bases", &bases.renamed)?;
        out.table("game/cluster_notables", &bases.cluster_notable_order)?;
        out.table("game/charm_empowerments", &bases.charm_empowerments)?;
        out.table("rules/boss_skills", &bases.boss_skills)?;
        out.table("game/runes", &bases.runes)?;
        out.table("game/equipment_affixes", &bases.affix_tags.equipment())?;
        out.table("game/other_affixes", &bases.affix_tags.other())?;
        out.table("game/timeless_passives", bases.timeless.passives())?;
        out.table("rules/timeless_archives", bases.timeless.seed_index())?;

        keep_last(&mut self.skills.skills, |skill| &skill.id);
        keep_last(&mut self.skills.minions, |minion| &minion.id);
        let rules: BTreeMap<String, Value> = self.skills.skills.iter_mut().map(|skill| rules_row(skill.id.clone(), SkillRules::take_from(skill))).collect::<Result<_>>()?;
        out.table("rules/skills", &rules.into_iter().filter(|(_, rules)| *rules != json!({})).collect::<BTreeMap<_, _>>())?;
        out.table("game/skills", &self.skills.skills.iter().map(skill_row).collect::<Result<Vec<_>>>()?)?;
        let mercenary: Vec<Value> = self.skills.mercenary_skills.iter().map(skill_row).collect::<Result<_>>()?;
        out.table("game/mercenary_skills", &mercenary)?;
        let minions = &mut self.skills.minions;
        let rules = minions.iter_mut().map(|minion| Ok((minion.id.clone(), lean(&MinionRules::take_from(minion)).map_err(invalid)?)));
        let rules = rules.collect::<Result<BTreeMap<String, Value>>>()?;
        out.table("rules/minions", &rules.into_iter().filter(|(_, rules)| *rules != json!({})).collect::<BTreeMap<_, _>>())?;
        out.table("game/minions", &minions.iter().map(lean).collect::<redux_data::Result<Vec<_>>>().map_err(invalid)?)?;
        let skills = &self.skills;
        out.table("game/gems", &skills.gems.iter().map(lean).collect::<redux_data::Result<Vec<_>>>().map_err(invalid)?)?;
        out.table("rules/skill_stats", &skills.stat_map)?;
        out.table("game/monster_levels", &skills.monster_levels)?;
        out.table("game/mercenary_builds", &skills.mercenary_builds)?;
        out.table("rules/mercenary_stats", &skills.mercenary_stat_map)?;
        out.table("rules/skill_types", &skills.skill_type_ids)?;

        out.table("rules/modifier_lines", &self.lines)?;
        out.table("game/line_numbers", &self.line_numbers)?;
        out.table("rules/config_options", &self.config)?;
        if let Some(calcs_tab) = &self.calcs_tab {
            out.table("rules/calcs_tab", &calcs_tab.read().map_err(invalid)?)?;
        }
        for (version, tree) in &self.trees {
            out.copy(tree, &format!("trees/{version}/tree.json"))?;
        }
        for (version, seeds) in bases.timeless.seeded.trees() {
            out.table(&format!("trees/{version}/timeless"), seeds)?;
        }
        for name in TimelessData::archive_names().filter(|_| with_archives) {
            for folder in bases.timeless.archive_folders() {
                let parts = (0..).map(|n| format!("{name}.zip.part{n}")).take_while(|part| folder.join(part).is_file());
                let files: Vec<String> = std::iter::once(format!("{name}.zip")).filter(|zip| folder.join(zip).is_file()).chain(parts).collect();
                for file in &files {
                    out.copy(&folder.join(file), &format!("timeless/{file}"))?;
                }
                if !files.is_empty() {
                    break;
                }
            }
        }
        let manifest = Manifest { format: FORMAT, game: self.game, source, files: out.files };
        std::fs::write(root.join(MANIFEST), serde_json::to_string_pretty(&manifest)?)?;
        Ok(manifest)
    }
}

/// PoB defines some ids twice, and the later one counts.
fn keep_last<T>(rows: &mut Vec<T>, id: impl Fn(&T) -> &String) {
    let last: BTreeMap<String, usize> = rows.iter().enumerate().map(|(at, row)| (id(row).clone(), at)).collect();
    let mut at = 0..;
    rows.retain(|row| at.next() == last.get(id(row)).copied());
}

fn rules_row(id: String, mut rules: SkillRules) -> Result<(String, Value)> {
    let sets = std::mem::take(&mut rules.stat_sets);
    let mut row = lean(&rules).map_err(invalid)?;
    if !sets.is_empty() {
        row["stat_sets"] = sets.iter().map(lean::<StatSetRules>).collect::<redux_data::Result<Value>>().map_err(invalid)?;
    }
    Ok((id, row))
}

fn level_rows<'a>(levels: impl IntoIterator<Item = (&'a u32, &'a SkillLevelDef)>) -> Result<Value> {
    levels.into_iter().map(|(level, row)| Ok((level.to_string(), lean(row).map_err(invalid)?))).collect()
}

fn skill_row(skill: &GrantedEffectDef) -> Result<Value> {
    let mut row = lean(skill).map_err(invalid)?;
    let sets = skill.extra_stat_sets.iter().map(|set: &StatSetDef| -> Result<Value> {
        let mut row = lean(set).map_err(invalid)?;
        row["levels"] = level_rows(&set.levels)?;
        Ok(row)
    });
    for (field, rows) in [
        ("levels", level_rows(&skill.levels)?),
        ("stat_set_levels", level_rows(&skill.stat_set_levels)?),
        ("extra_stat_sets", sets.collect::<Result<Value>>()?),
    ] {
        if row.get(field).is_some() {
            row[field] = rows;
        }
    }
    Ok(row)
}

struct Folder<'a>(&'a Path);

impl Folder<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.json"))
    }

    fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<T> {
        read(&self.path(name)).map_err(invalid)
    }

    fn with_rules<T: serde::de::DeserializeOwned, R: serde::de::DeserializeOwned>(
        &self,
        facts: &str,
        rules: &str,
        id: impl Fn(&T) -> &String,
        give: impl Fn(R, &mut T),
    ) -> Result<Vec<T>> {
        let mut rows: Vec<T> = self.read(facts)?;
        let mut rules: BTreeMap<String, R> = self.read(rules)?;
        for row in &mut rows {
            if let Some(rules) = rules.remove(id(row)) {
                give(rules, row);
            }
        }
        Ok(rows)
    }

    fn skills(&self) -> Result<Vec<GrantedEffectDef>> {
        let mut skills = self.with_rules("game/skills", "rules/skills", |skill: &GrantedEffectDef| &skill.id, SkillRules::give_to)?;
        for skill in &mut skills {
            if skill.first_part_dps_mult == 0.0 {
                skill.first_part_dps_mult = 1.0;
            }
        }
        Ok(skills)
    }
}

struct Writer<'a> {
    root: &'a Path,
    files: BTreeMap<String, u64>,
}

fn in_key_order(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<String, Value> = fields.into_iter().map(|(key, value)| (key, in_key_order(value))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => items.into_iter().map(in_key_order).collect(),
        other => other,
    }
}

/// One entry per line, so a change shows as a changed line; long entries of the first level are split once more.
fn laid_out(value: &Value, depth: usize) -> String {
    let whole = value.to_string();
    if depth > 1 || depth == 1 && whole.len() < 2000 {
        return whole;
    }
    let inside = |value: &Value| laid_out(value, depth + 1);
    match value {
        Value::Object(fields) => {
            let lines: Vec<String> = fields.iter().map(|(key, value)| format!("{}: {}", Value::from(key.as_str()), inside(value))).collect();
            format!("{{\n{}\n}}", lines.join(",\n"))
        }
        Value::Array(items) => format!("[\n{}\n]", items.iter().map(inside).collect::<Vec<_>>().join(",\n")),
        _ => whole,
    }
}

impl Writer<'_> {
    fn write(&mut self, name: &str, text: String) -> Result<()> {
        let name = format!("{name}.json");
        let path = self.root.join(&name);
        std::fs::create_dir_all(path.parent().unwrap_or(self.root))?;
        self.files.insert(name, text.len() as u64);
        Ok(std::fs::write(path, text)?)
    }

    fn table(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        self.write(name, laid_out(&in_key_order(serde_json::to_value(value)?), 0) + "\n")
    }


    fn copy(&mut self, from: &Path, name: &str) -> Result<()> {
        let to = self.root.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(self.root))?;
        self.files.insert(name.to_string(), std::fs::copy(from, to)?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_files_hold_what_was_read_from_pob() {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources");
        for (game, name) in [(Game::Poe1, "pob1"), (Game::Poe2, "pob")] {
            let pob = resources.join(name);
            if !pob.join("Data/ModCache.lua").is_file() {
                continue;
            }
            let folder = std::env::temp_dir().join(format!("redux-data-files-{}-{name}", std::process::id()));
            let mut data = EngineData::read_pob(game, &pob).unwrap();
            data.trees.drain(..data.trees.len() - 1);
            data.write_files(&folder, "a test".into(), false).unwrap();
            let (pob, files) = (EngineData::read_pob(game, &pob).unwrap(), EngineData::read_files(game, &folder).unwrap());
            assert!(files.bases.bases == pob.bases.bases && files.bases.runes == pob.bases.runes);
            assert!(files.bases.affix_tags.equipment() == pob.bases.affix_tags.equipment());
            assert!(files.bases.affix_tags.other() == pob.bases.affix_tags.other());
            assert!(files.bases.timeless.passives() == pob.bases.timeless.passives());
            assert!(files.bases.timeless.seed_index() == pob.bases.timeless.seed_index());
            assert!(files.skills.gems == pob.skills.gems && files.skills.stat_map == pob.skills.stat_map);
            assert!(files.lines == pob.lines && files.line_numbers == pob.line_numbers && files.config == pob.config);
            assert!(files.calcs_tab.unwrap().read().unwrap() == pob.calcs_tab.unwrap().read().unwrap());
            let (skills, own) = (redux_data::SkillDatabase::from_parts(pob.skills), redux_data::SkillDatabase::from_parts(files.skills));
            assert!(skills.effects == own.effects && skills.minions == own.minions && skills.mercenary_stat_map == own.mercenary_stat_map);
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }

    #[test]
    fn a_folder_for_the_other_game_is_refused() {
        let folder = std::env::temp_dir().join(format!("redux-data-files-{}-other", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = Manifest { format: FORMAT, game: Game::Poe1, source: String::new(), files: BTreeMap::new() };
        std::fs::write(folder.join(MANIFEST), serde_json::to_string(&manifest).unwrap()).unwrap();
        assert!(EngineData::read_files(Game::Poe2, &folder).unwrap_err().to_string().contains("not poe2 data"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
