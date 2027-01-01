//! Our own data files: `game/` holds what the game files say, `rules/` what we write by hand.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use redux_core::{Error, Game, Result};
use redux_data::stored::{lean, read};
use redux_data::{
    Affix, AffixTags, BaseParts, CalcSections, ConfigOptionIndex, GemInfo, GrantedEffectDef, ItemBaseDef, LineNumbers, MinionDef, MinionRules, ModCacheIndex, RuneIndex,
    SeededConquest,
    SkillLevelDef, SkillParts, SkillRules, StatSetDef, StatSetRules, TimelessData, TimelessPassives,
};
use redux_data::describe::{SkillTexts, StatWords};
use redux_data::gem_words::GemWords;
use redux_data::line_uses::LineUses;
use redux_data::monster_words::MonsterWords;
use redux_data::sidebar_words::SidebarWords;
use redux_data::trade_words::TradeWords;
use redux_data::words::{ChangedPassives, ClusterWords, ConfigWords, MercenaryKind, PassiveMods, UnreadLines};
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

/// Where the words to show are, which are read when a command first needs them.
#[derive(Clone, Debug)]
pub enum WordsSource {
    Pob(PathBuf),
    Files(PathBuf),
}

impl WordsSource {
    fn read<T: serde::de::DeserializeOwned>(&self, name: &str, from_pob: fn(&Path) -> redux_data::Result<T>) -> Result<T> {
        match self {
            Self::Pob(root) => from_pob(root),
            Self::Files(root) => read(&root.join(format!("words/{name}.json"))),
        }
        .map_err(invalid)
    }

    pub fn unread_lines(&self) -> Result<UnreadLines> {
        self.read("unread_lines", UnreadLines::read_pob)
    }

    pub fn changed_passives(&self) -> Result<ChangedPassives> {
        self.read("changed_passives", ChangedPassives::read_pob)
    }

    pub fn line_uses(&self) -> Result<LineUses> {
        self.read("line_uses", LineUses::read_pob)
    }

    pub fn skill_texts(&self) -> Result<SkillTexts> {
        self.read("skill_texts", SkillTexts::read_pob)
    }

    pub fn item_stats(&self) -> Result<StatWords> {
        self.read("item_stats", StatWords::read_pob_items)
    }

    pub fn trade(&self) -> Result<TradeWords> {
        self.read("trade", TradeWords::read_pob)
    }

    pub fn sidebar(&self) -> Result<SidebarWords> {
        self.read("sidebar", SidebarWords::read_pob)
    }

    pub fn monsters(&self) -> Result<MonsterWords> {
        self.read("monsters", MonsterWords::read_pob)
    }

    pub fn gems(&self) -> Result<GemWords> {
        self.read("gems", GemWords::read_pob)
    }

    pub fn mercenaries(&self) -> Result<Vec<MercenaryKind>> {
        self.read("mercenaries", MercenaryKind::read_pob)
    }

    pub fn clusters(&self) -> Result<ClusterWords> {
        self.read("clusters", ClusterWords::read_pob)
    }

    pub fn passive_mods(&self) -> Result<PassiveMods> {
        self.read("passive_mods", PassiveMods::read_pob)
    }

    pub fn config(&self) -> Result<ConfigWords> {
        self.read("config", ConfigWords::read_pob)
    }
}

/// What the game export says, by file and row key, before our own changes.
pub type GameRows = BTreeMap<String, BTreeMap<String, Value>>;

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
    pub words: Option<WordsSource>,
    pub trees: Vec<(String, PathBuf)>,
    /// Empty while every fact still comes from PoB.
    pub game_rows: GameRows,
    /// Skills in a minion's list that nobody has written rules for.
    pub unlisted_skills: BTreeSet<String>,
}

fn invalid(error: redux_data::Error) -> Error {
    Error::InvalidData(error.to_string())
}

pub(crate) fn read_manifest(root: &Path) -> Result<Manifest> {
    read(&root.join(MANIFEST)).map_err(invalid)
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
            words: None,
            trees: Vec::new(),
            game_rows: GameRows::new(),
            unlisted_skills: BTreeSet::new(),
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
            line_numbers: redux_mods::read_line_numbers(&scaling).into_iter().map(|(line, numbers)| LineNumbers { line, numbers }).collect(),
            config: ConfigOptionIndex::load_from_lua_file(&root.join("Modules/ConfigOptions.lua")).map_err(invalid)?,
            calcs_tab: Some(CalcsTabSource::Pob(root.to_path_buf())),
            words: Some(WordsSource::Pob(root.to_path_buf())),
            trees: trees_in(&root.join("TreeData")),
            game_rows: GameRows::new(),
            unlisted_skills: BTreeSet::new(),
        })
    }

    pub fn read_files(game: Game, root: &Path) -> Result<Self> {
        let manifest = read_manifest(root)?;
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
            folder.timeless_passives()?,
            folder.read("rules/timeless_archives")?,
            SeededConquest::from_files(seeds, None),
            vec![root.join("timeless")],
        );
        let (skills, minions) = std::thread::scope(|scope| {
            let minions = scope.spawn(|| folder.with_rules("minions", minion_key, MinionRules::give_to));
            let skills = folder.skills();
            (skills, minions.join())
        });
        Ok(Self {
            game,
            bases: BaseParts {
                bases: folder.rows("bases", base_key)?,
                renamed: folder.read("rules/renamed_bases")?,
                cluster_notable_order: folder.read("game/cluster_notables")?,
                charm_empowerments: folder.read("game/charm_empowerments")?,
                boss_skills: folder.read("rules/boss_skills")?,
                runes: folder.runes()?,
                affix_tags: AffixTags::from_files(folder.affix_files("equipment_affixes"), folder.affix_files("other_affixes")),
                timeless,
            },
            skills: SkillParts {
                gems: folder.rows("gems", gem_key)?,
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
            line_numbers: folder.rows("line_numbers", line_key)?,
            config: folder.read("rules/config_options")?,
            calcs_tab: Some(CalcsTabSource::File(folder.path("rules/calcs_tab"))),
            words: Some(WordsSource::Files(root.to_path_buf())),
            trees,
            game_rows: GameRows::new(),
            unlisted_skills: BTreeSet::new(),
        })
    }

    /// Writes these data as our own files and copies the trees, and the large timeless jewel archives when asked to.
    pub fn write_files(mut self, root: &Path, source: String, with_archives: bool) -> Result<Manifest> {
        let mut out = Writer { root, game: self.game, files: BTreeMap::new() };
        let (bases, game) = (&self.bases, &self.game_rows);
        out.rows("bases", game, &bases.bases, base_key, lean_row)?;
        out.table("rules/renamed_bases", &bases.renamed)?;
        out.table("game/cluster_notables", &bases.cluster_notable_order)?;
        out.table("game/charm_empowerments", &bases.charm_empowerments)?;
        out.table("rules/boss_skills", &bases.boss_skills)?;
        out.own("unlisted_skills", game.is_empty() || self.unlisted_skills.is_empty(), &self.unlisted_skills)?;
        out.runes(game.get("runes"), &bases.runes)?;
        out.rows("equipment_affixes", game, &bases.affix_tags.equipment(), affix_key, |affix| Ok(serde_json::to_value(affix)?))?;
        out.rows("other_affixes", game, &bases.affix_tags.other(), affix_key, |affix| Ok(serde_json::to_value(affix)?))?;
        let mut passives = bases.timeless.passives().clone();
        let mut own_words = BTreeMap::new();
        for node in passives.nodes.iter_mut().filter(|node| game.get(NO_WORDS).is_some_and(|rows| rows.contains_key(&node.id))) {
            own_words.insert(node.id.clone(), std::mem::take(&mut node.lines));
        }
        out.table("game/timeless_passives", &passives)?;
        out.own("changed_timeless_passives", own_words.is_empty(), &own_words)?;
        out.table("rules/timeless_archives", bases.timeless.seed_index())?;

        keep_last(&mut self.skills.skills, |skill| &skill.id);
        keep_last(&mut self.skills.minions, |minion| &minion.id);
        let rules: BTreeMap<String, Value> = self.skills.skills.iter_mut().map(|skill| rules_row(skill.id.clone(), SkillRules::take_from(skill))).collect::<Result<_>>()?;
        out.table("rules/skills", &rules.into_iter().filter(|(_, rules)| *rules != json!({})).collect::<BTreeMap<_, _>>())?;
        out.rows("skills", game, &self.skills.skills, skill_key, skill_row)?;
        let mercenary: Vec<Value> = self.skills.mercenary_skills.iter().map(skill_row).collect::<Result<_>>()?;
        out.table("game/mercenary_skills", &mercenary)?;
        let minions = &mut self.skills.minions;
        let rules = minions.iter_mut().map(|minion| Ok((minion.id.clone(), lean(&MinionRules::take_from(minion)).map_err(invalid)?)));
        let rules = rules.collect::<Result<BTreeMap<String, Value>>>()?;
        out.table("rules/minions", &rules.into_iter().filter(|(_, rules)| *rules != json!({})).collect::<BTreeMap<_, _>>())?;
        out.rows("minions", game, minions, minion_key, lean_row)?;
        let skills = &self.skills;
        out.rows("gems", game, &skills.gems, gem_key, lean_row)?;
        out.table("rules/skill_stats", &skills.stat_map)?;
        out.table("game/monster_levels", &skills.monster_levels)?;
        out.table("game/mercenary_builds", &skills.mercenary_builds)?;
        out.table("rules/mercenary_stats", &skills.mercenary_stat_map)?;
        out.table("rules/skill_types", &skills.skill_type_ids)?;

        out.table("rules/modifier_lines", &self.lines)?;
        out.rows("line_numbers", game, &self.line_numbers, line_key, |row| Ok(serde_json::to_value(row)?))?;
        out.table("rules/config_options", &self.config)?;
        if let Some(calcs_tab) = &self.calcs_tab {
            out.table("rules/calcs_tab", &calcs_tab.read().map_err(invalid)?)?;
        }
        if let Some(words) = &self.words {
            out.table("words/unread_lines", &words.unread_lines()?)?;
            out.table("words/config", &words.config()?)?;
            out.table("words/passive_mods", &words.passive_mods()?)?;
            out.table("words/line_uses", &words.line_uses()?)?;
            out.table("words/monsters", &words.monsters()?)?;
            out.table("words/sidebar", &words.sidebar()?)?;
            out.table("words/gems", &words.gems()?)?;
            out.table("words/skill_texts", &words.skill_texts()?)?;
            out.table("words/mercenaries", &words.mercenaries()?)?;
            out.table("words/item_stats", &words.item_stats()?)?;
            out.table("words/trade", &words.trade()?)?;
            out.table("words/clusters", &words.clusters()?)?;
            out.table("words/changed_passives", &words.changed_passives()?)?;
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
        out.finish(source)
    }
}

/// PoB defines some ids twice, and the later one counts.
pub(crate) fn keep_last<T>(rows: &mut Vec<T>, id: impl Fn(&T) -> &String) {
    let last: BTreeMap<String, usize> = rows.iter().enumerate().map(|(at, row)| (id(row).clone(), at)).collect();
    let mut at = 0..;
    rows.retain(|row| at.next() == last.get(id(row)).copied());
}

pub(crate) const NO_WORDS: &str = "timeless_passives_without_words";

pub(crate) fn lean_row<T: Serialize + Default>(row: &T) -> Result<Value> {
    lean(row).map_err(invalid)
}

pub(crate) fn base_key(base: &ItemBaseDef) -> String {
    base.id.clone()
}

/// Several PoE 2 gems share an id and differ in the game's own one.
pub(crate) fn gem_key(gem: &GemInfo) -> String {
    format!("{} {}", gem.id, gem.game_id)
}

pub(crate) fn skill_key(skill: &GrantedEffectDef) -> String {
    skill.id.clone()
}

pub(crate) fn minion_key(minion: &MinionDef) -> String {
    minion.id.clone()
}

pub(crate) fn affix_key(affix: &Affix) -> String {
    affix.id.clone()
}

pub(crate) fn line_key(row: &LineNumbers) -> String {
    row.line.clone()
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

pub(crate) fn skill_row(skill: &GrantedEffectDef) -> Result<Value> {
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

pub(crate) struct Folder<'a>(pub(crate) &'a Path);

impl Folder<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.json"))
    }

    fn affix_files(&self, name: &str) -> Vec<PathBuf> {
        vec![self.path(&format!("game/{name}")), self.path(&format!("rules/added_{name}"))]
    }

    fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<T> {
        read(&self.path(name)).map_err(invalid)
    }

    /// Reads our own additions or changes, which are only there when the game export needed any.
    pub(crate) fn own<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        let name = format!("rules/{name}");
        if self.path(&name).is_file() { self.read(&name) } else { Ok(T::default()) }
    }

    fn rows<T: serde::de::DeserializeOwned + Serialize>(&self, name: &str, key: impl Fn(&T) -> String) -> Result<Vec<T>> {
        let mut rows: Vec<T> = self.read(&format!("game/{name}"))?;
        let changes: BTreeMap<String, BTreeMap<String, Value>> = self.own(&format!("changed_{name}"))?;
        for row in &mut rows {
            if let Some(fields) = Some(&changes).filter(|changes| !changes.is_empty()).and_then(|changes| changes.get(&key(row))) {
                let mut changed = serde_json::to_value(&*row)?;
                for (field, value) in fields {
                    changed[field] = value.clone();
                }
                *row = serde_json::from_value(changed)?;
            }
        }
        rows.extend(self.own::<Vec<T>>(&format!("added_{name}"))?);
        Ok(rows)
    }

    fn runes(&self) -> Result<RuneIndex> {
        let mut runes: BTreeMap<String, Value> = self.read("game/runes")?;
        runes.extend(self.own::<BTreeMap<String, Value>>("changed_runes")?);
        Ok(serde_json::from_value(serde_json::to_value(runes)?)?)
    }

    fn timeless_passives(&self) -> Result<TimelessPassives> {
        let mut passives: TimelessPassives = self.read("game/timeless_passives")?;
        let own: BTreeMap<String, Vec<String>> = self.own("changed_timeless_passives")?;
        for node in &mut passives.nodes {
            if let Some(lines) = own.get(&node.id) {
                node.lines.clone_from(lines);
            }
        }
        Ok(passives)
    }

    fn with_rules<T: serde::de::DeserializeOwned + Serialize, R: serde::de::DeserializeOwned>(
        &self,
        name: &str,
        key: impl Fn(&T) -> String,
        give: impl Fn(R, &mut T),
    ) -> Result<Vec<T>> {
        let mut rows: Vec<T> = self.rows(name, &key)?;
        let mut rules: BTreeMap<String, R> = self.read(&format!("rules/{name}"))?;
        for row in &mut rows {
            if let Some(rules) = rules.remove(&key(row)) {
                give(rules, row);
            }
        }
        Ok(rows)
    }

    fn skills(&self) -> Result<Vec<GrantedEffectDef>> {
        let mut skills = self.with_rules("skills", skill_key, SkillRules::give_to)?;
        for skill in &mut skills {
            if skill.first_part_dps_mult == 0.0 {
                skill.first_part_dps_mult = 1.0;
            }
        }
        Ok(skills)
    }
}

pub(crate) struct Writer<'a> {
    pub(crate) root: &'a Path,
    pub(crate) game: Game,
    pub(crate) files: BTreeMap<String, u64>,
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

    pub(crate) fn table(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        self.write(name, laid_out(&in_key_order(serde_json::to_value(value)?), 0) + "\n")
    }

    pub(crate) fn finish(self, source: String) -> Result<Manifest> {
        let manifest = Manifest { format: FORMAT, game: self.game, source, files: self.files };
        std::fs::write(self.root.join(MANIFEST), serde_json::to_string_pretty(&manifest)?)?;
        Ok(manifest)
    }

    fn own(&mut self, name: &str, is_empty: bool, value: &impl Serialize) -> Result<()> {
        let name = format!("rules/{name}");
        let stale = self.root.join(format!("{name}.json"));
        if !is_empty {
            self.table(&name, value)?;
        } else if stale.is_file() {
            std::fs::remove_file(stale)?;
        }
        Ok(())
    }

    /// Writes what the game export says, and beside it the rows we add and the fields we change.
    fn rows<T>(&mut self, name: &str, game: &GameRows, rows: &[T], key: impl Fn(&T) -> String, to_value: impl Fn(&T) -> Result<Value>) -> Result<()> {
        let Some(game) = game.get(name) else {
            self.own(&format!("added_{name}"), true, &())?;
            self.own(&format!("changed_{name}"), true, &())?;
            return self.table(&format!("game/{name}"), &rows.iter().map(to_value).collect::<Result<Vec<_>>>()?);
        };
        let mut added = Vec::new();
        let mut changed: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
        for row in rows {
            let value = to_value(row)?;
            let Some(own) = game.get(&key(row)) else {
                added.push(value);
                continue;
            };
            let (Some(value), Some(own)) = (value.as_object(), own.as_object()) else {
                continue;
            };
            let differs = |field: &&String| value.get(*field) != own.get(*field);
            let fields: BTreeSet<&String> = value.keys().chain(own.keys()).filter(differs).collect();
            if !fields.is_empty() {
                let blank = self.blank_of(name)?;
                let field_value = |field: &String| value.get(field).or_else(|| blank.get(field)).cloned().unwrap_or(Value::Null);
                changed.insert(key(row), fields.into_iter().map(|field| (field.clone(), field_value(field))).collect());
            }
        }
        self.table(&format!("game/{name}"), &game.values().collect::<Vec<_>>())?;
        self.own(&format!("added_{name}"), added.is_empty(), &added)?;
        self.own(&format!("changed_{name}"), changed.is_empty(), &changed)
    }

    /// The values of the fields that a row leaves out.
    fn blank_of(&self, name: &str) -> Result<Value> {
        Ok(match name {
            "skills" => serde_json::to_value(GrantedEffectDef::default())?,
            "minions" => serde_json::to_value(MinionDef::default())?,
            "gems" => serde_json::to_value(GemInfo::default())?,
            _ => serde_json::to_value(ItemBaseDef::default())?,
        })
    }

    fn runes(&mut self, game: Option<&BTreeMap<String, Value>>, runes: &RuneIndex) -> Result<()> {
        let Some(game) = game else {
            self.own("changed_runes", true, &())?;
            return self.table("game/runes", runes);
        };
        let mut own: BTreeMap<String, Value> = serde_json::from_value(serde_json::to_value(runes)?)?;
        own.retain(|name, slots| game.get(name) != Some(slots));
        self.table("game/runes", game)?;
        self.own("changed_runes", own.is_empty(), &own)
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
