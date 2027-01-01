use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use rayon::prelude::*;
use redux_calc::{
    calculate, engulfs_in_darkness, ingest_config_options, ingest_mod_cache, register_multiplier_caps, register_skill_vars, CalcOutput,
    CalcedBase, ItemChange, SkillInput, SwapBase,
};
use redux_core::{
    calcs_tab, parse_build_xml, share_code, write_build_xml, BackendMode, Build, CalcsTab, EngineBackend, Error, Game,
    PassiveSpec, PassiveTree, Result, Routes, SavedNumbers,
};
use redux_data::{CalcSections, ClassDef, GameDataPack, ItemBaseIndex, SkillDatabase};
use redux_mods::{LineScaler, ModParser, NoopBreakdown, RecordingBreakdown, StatInterner};
use redux_opt::run_sanity_check;
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

use crate::bridge::power::ScoredChanges;
use crate::data_files::{CalcsTabSource, EngineData};
use crate::derived::{shown_stats, Shown};
use crate::outputs::{ActorOutputs, CalcedView, Chosen, Outputs};
use crate::reads::Words;
use crate::saved_numbers::saved_numbers;

struct EngineState {
    build: Build,
    base: Option<Arc<CalcedBase>>,
    output: Option<CalcOutput>,
    numbers: Option<SavedNumbers>,
    generation: u64,
    swaps: Option<Arc<SwapBase>>,
    sidebar: Option<Arc<CalcedView>>,
    calcs_tab: Option<Arc<CalcedView>>,
    shown: Option<Arc<Shown>>,
}

impl EngineState {
    fn new(build: Build) -> Self {
        Self { build, base: None, output: None, numbers: None, generation: 0, swaps: None, sidebar: None, calcs_tab: None, shown: None }
    }

    fn build_changed(&mut self) {
        self.base = None;
        self.output = None;
        self.numbers = None;
        self.generation += 1;
        self.swaps = None;
        self.sidebar = None;
        self.calcs_tab = None;
        self.shown = None;
    }
}

#[derive(Debug)]
struct VersionedTree {
    path: PathBuf,
    tree: OnceLock<Option<PassiveTree>>,
}

impl VersionedTree {
    fn get(&self) -> Option<&PassiveTree> {
        self.tree.get_or_init(|| PassiveTree::from_json_file(&self.path).ok()).as_ref()
    }
}

/// What every build of a game shares.
pub struct EngineCore {
    game: Game,
    tree: PassiveTree,
    alt_trees: FxHashMap<String, VersionedTree>,
    classes: Vec<ClassDef>,
    bases: ItemBaseIndex,
    skills: SkillDatabase,
    interner: StatInterner,
    parser: ModParser,
    calcs_tab_source: Option<CalcsTabSource>,
    calc_grid: OnceLock<Option<CalcSections>>,
    calc_threads: OnceLock<Option<rayon::ThreadPool>>,
    newest_tree: String,
    words: Words,
    started: Instant,
    pub boot_ms: u128,
}

/// The game's data with one open build.
pub struct ReduxEngine {
    core: Arc<EngineCore>,
    state: Mutex<EngineState>,
    scored_changes: Mutex<ScoredChanges>,
}

impl std::ops::Deref for ReduxEngine {
    type Target = EngineCore;

    fn deref(&self) -> &EngineCore {
        &self.core
    }
}

fn build_calc_threads() -> Option<rayon::ThreadPool> {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let asked = std::env::var("RAYON_NUM_THREADS").ok().and_then(|n| n.parse::<usize>().ok()).filter(|&n| n > 0);
    // Calculations recurse; the default 2 MB stack is too small for the largest builds.
    rayon::ThreadPoolBuilder::new()
        .num_threads(asked.unwrap_or(cores.saturating_sub(2).max(1)))
        .stack_size(16 * 1024 * 1024)
        .thread_name(|n| format!("redux-calc-{n}"))
        .build()
        .ok()
}

impl ReduxEngine {
    fn of(core: Arc<EngineCore>) -> Self {
        let build = default_build(core.game, &core.tree);
        Self { core, state: Mutex::new(EngineState::new(build)), scored_changes: Mutex::default() }
    }

    /// An engine for a second build, which shares the game's data with this one.
    pub fn beside(&self) -> Self {
        Self::of(self.core.clone())
    }

    /// Runs parallel calculations on the engine's own threads.
    pub fn with_calc_threads<R: Send>(&self, run: impl FnOnce() -> R + Send) -> Result<R> {
        let threads = self.calc_threads.get_or_init(build_calc_threads).as_ref();
        threads.map(|threads| threads.install(run)).ok_or_else(|| Error::Backend("no calculation threads".into()))
    }

    pub(crate) fn thread_count(&self) -> Result<usize> {
        self.with_calc_threads(rayon::current_num_threads)
    }

    pub fn calculate_build(&self, build: &Build) -> CalcOutput {
        calculate(&self.compile(build, self.tree_for_build(build), self.base_attrs_for(build)), &[], &mut NoopBreakdown)
    }

    pub fn boot_from_tree_json(game: Game, tree_json_path: &Path) -> Result<Self> {
        Self::boot_from_tree_and_bases(game, tree_json_path, None)
    }

    pub fn boot_from_tree_and_bases(
        game: Game,
        tree_json_path: &Path,
        bases_dir: Option<&Path>,
    ) -> Result<Self> {
        let started = Instant::now();
        let root = bases_dir.and_then(|dir| dir.parent()).and_then(|dir| dir.parent());
        let data = root.map(|root| EngineData::read_pob(game, root)).transpose()?.unwrap_or_else(|| EngineData::empty(game));
        Self::boot_from_data(data, tree_json_path, started)
    }

    /// Boots on a vendored PoB folder, with the newest standard tree it holds.
    pub fn boot_from_pob_root(game: Game, pob_root: &Path) -> Result<Self> {
        let started = Instant::now();
        Self::boot_on_newest_tree(EngineData::read_pob(game, pob_root)?, pob_root, started)
    }

    /// Boots on a folder of our own data files.
    pub fn boot_from_data_files(game: Game, root: &Path) -> Result<Self> {
        let started = Instant::now();
        Self::boot_on_newest_tree(EngineData::read_files(game, root)?, root, started)
    }

    fn boot_on_newest_tree(data: EngineData, root: &Path, started: Instant) -> Result<Self> {
        let number = |version: &str| version.split('_').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>();
        let newest = data.trees.iter().filter_map(|(version, path)| Some((number(version)?, path))).max();
        let tree = newest.map(|(_, path)| path.clone()).ok_or_else(|| Error::InvalidData(format!("no passive tree in {}", root.display())))?;
        // An engine without these would calculate wrong numbers without an error.
        let missing = [
            ("item bases", data.bases.bases.is_empty()),
            ("skills", data.skills.skills.is_empty()),
            ("gems", data.skills.gems.is_empty()),
            ("skill stat rules", data.skills.stat_map.is_empty()),
            ("monster levels", data.skills.monster_levels.damage.is_empty()),
            ("modifier lines", data.lines.entries.is_empty()),
            ("line numbers", data.line_numbers.is_empty()),
            ("config options", data.config.effects.is_empty()),
        ];
        if let Some((name, _)) = missing.iter().find(|(_, empty)| *empty) {
            return Err(Error::InvalidData(format!("no {name} in {}", root.display())));
        }
        Self::boot_from_data(data, &tree, started)
    }

    fn boot_from_data(data: EngineData, tree_json_path: &Path, started: Instant) -> Result<Self> {
        let game = data.game;
        let tree = PassiveTree::from_json_file(tree_json_path)?;
        let newest_tree = data.trees.iter().find(|(_, path)| path.as_path() == tree_json_path).map(|(version, _)| version.clone()).unwrap_or_default();
        let alt_trees = data.trees.into_iter().map(|(version, path)| (version, VersionedTree { path, tree: OnceLock::new() })).collect();
        let mut pack = GameDataPack::empty(game);
        let _ = redux_data::compiler::compile_tree_into_pack(&mut pack, "local", tree_json_path);
        let bases = ItemBaseIndex::from_parts(data.bases);
        let skills = SkillDatabase::from_parts(data.skills);
        let mut interner = StatInterner::new();
        let mut parser = ModParser::new(&mut interner);
        register_multiplier_caps(&mut parser, &mut interner, &skills);
        parser.keep_stats(&mut interner, shown_stats());
        ingest_mod_cache(&mut parser, &mut interner, game, &data.lines);
        parser.line_scaler = LineScaler::new(data.line_numbers.iter().map(|row| (row.line.as_str(), row.numbers.as_slice())));
        register_skill_vars(&mut parser, &mut interner, &skills);
        ingest_config_options(&mut parser, &data.config);
        let for_reads = crate::reads::STATS.iter().chain(crate::reads::ITEM_STATS).chain(crate::reads::KEYSTONE_STATS).copied();
        redux_calc::keep_for_display(&mut parser, &mut interner, game, &data.lines, for_reads);
        parser.finish();
        Ok(Self::of(Arc::new(EngineCore {
            game,
            tree,
            alt_trees,
            classes: pack.classes,
            bases,
            skills,
            interner,
            parser,
            calcs_tab_source: data.calcs_tab,
            calc_grid: OnceLock::new(),
            calc_threads: OnceLock::new(),
            newest_tree,
            words: Words::new(data.words),
            started,
            boot_ms: started.elapsed().as_millis(),
        })))
    }

    pub fn with_data_dir(mut self, data_dir: &Path) -> Self {
        if let Some(timeless) = Arc::get_mut(&mut self.core).and_then(|core| Arc::get_mut(&mut core.bases.timeless)) {
            timeless.also_read_from(data_dir);
        }
        self
    }

    pub fn look_for_data_again(&self) {
        self.bases.timeless.look_again();
    }

    /// Makes the engine usable after a panic, which can leave a calculation half done.
    pub fn recover(&self) {
        self.state.clear_poison();
        self.state.lock().unwrap_or_else(|e| e.into_inner()).build_changed();
        self.scored_changes.clear_poison();
        *self.scored_changes.lock().unwrap_or_else(|e| e.into_inner()) = ScoredChanges::default();
    }

    pub fn boot_from_pack(pack: GameDataPack) -> Result<Self> {
        let t0 = Instant::now();
        let tree_json = pack_nodes_to_tree_json(&pack);
        let tree = PassiveTree::from_json_str(&tree_json)?;
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);
        let boot_ms = t0.elapsed().as_millis();
        Ok(Self::of(Arc::new(EngineCore {
            game: pack.game,
            tree,
            alt_trees: FxHashMap::default(),
            classes: pack.classes,
            bases: ItemBaseIndex::default(),
            skills: SkillDatabase::default(),
            interner,
            parser,
            calcs_tab_source: None,
            calc_grid: OnceLock::new(),
            calc_threads: OnceLock::new(),
            newest_tree: String::new(),
            words: Words::default(),
            started: t0,
            boot_ms,
        })))
    }

    pub fn tree(&self) -> &PassiveTree {
        &self.tree
    }

    /// The routes from the passives of the build to every other passive.
    pub fn routes(&self, build: &Build) -> Option<Routes<'_>> {
        let tree = self.tree_for_build(build);
        Some(Routes::new(tree, &redux_calc::allocation(build, tree, Some(&self.bases))?))
    }

    pub fn tree_for_build(&self, build: &Build) -> &PassiveTree {
        self.tree_of_version(build.active_spec_ref().and_then(|s| s.tree_version.as_deref()))
    }

    pub(crate) fn tree_of_version(&self, version: Option<&str>) -> &PassiveTree {
        version.and_then(|version| self.alt_trees.get(version)?.get()).unwrap_or(&self.tree)
    }

    pub(crate) fn has_tree_version(&self, version: &str) -> bool {
        self.alt_trees.contains_key(version)
    }

    /// The name of the newest standard tree.
    pub(crate) fn latest_tree_version(&self) -> Option<&str> {
        let numbers = |version: &str| version.split('_').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>();
        self.alt_trees.keys().filter_map(|version| Some((numbers(version)?, version))).max().map(|(_, version)| version.as_str())
    }

    pub(crate) fn tree_versions(&self) -> impl Iterator<Item = &str> {
        self.alt_trees.keys().map(String::as_str)
    }

    pub fn group_with_skill(&self, build: &Build, name: &str) -> Option<u32> {
        let groups = &build.active_skill_set_ref()?.groups;
        let named = |gem: &redux_core::Gem| {
            let effect = self.skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
            let info = self.skills.gem_for_effect(&gem.gem_id, &effect.id)?;
            Some((effect.support, info.name.eq_ignore_ascii_case(name)))
        };
        let first_active = |group: &redux_core::SocketGroup| {
            group.gems.iter().filter_map(named).find(|&(support, _)| !support).is_some_and(|(_, matches)| matches)
        };
        groups
            .iter()
            .position(first_active)
            .or_else(|| groups.iter().position(|group| group.gems.iter().filter_map(named).any(|(_, matches)| matches)))
            .map(|index| index as u32 + 1)
    }

    pub fn bases(&self) -> &ItemBaseIndex {
        &self.bases
    }

    pub fn skills(&self) -> &SkillDatabase {
        &self.skills
    }

    pub fn parser(&self) -> &ModParser {
        &self.parser
    }

    pub fn stat_name(&self, id: redux_mods::StatId) -> &str {
        self.interner.name(id).unwrap_or_default()
    }

    pub fn stat_id(&self, name: &str) -> Option<redux_mods::StatId> {
        self.interner.get(name)
    }

    /// A PoB name for several stats, such as all elemental resistances, gives each of them.
    pub(crate) fn stats_named(&self, name: &str) -> Vec<redux_mods::StatId> {
        self.parser.resolve_pob_stat(name, None).to_vec()
    }

    /// The layout of the Calcs tab, read when it is first asked for.
    pub fn calc_grid(&self) -> Option<&CalcSections> {
        self.calc_grid.get_or_init(|| self.calcs_tab_source.as_ref()?.read().ok()).as_ref()
    }

    pub fn stat_count(&self) -> usize {
        self.interner.len()
    }

    pub fn base_attrs(&self, build: &Build) -> (u32, u32, u32) {
        self.base_attrs_for(build)
    }

    fn base_attrs_for(&self, build: &Build) -> (u32, u32, u32) {
        if let Some(cls) = self
            .classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(&build.class_name))
        {
            return (cls.base_str, cls.base_dex, cls.base_int);
        }
        if let Some(spec) = build.active_spec_ref() {
            if let Some(cls) = self.classes.iter().find(|c| c.index == spec.class_id) {
                return (cls.base_str, cls.base_dex, cls.base_int);
            }
        }
        (20, 20, 20)
    }

    fn compile(&self, build: &Build, tree: &PassiveTree, attrs: (u32, u32, u32)) -> CalcedBase {
        CalcedBase::compile_full(
            build,
            Some(tree),
            if self.bases.is_empty() { None } else { Some(&self.bases) },
            if self.skills.is_empty() { None } else { Some(&self.skills) },
            &self.parser,
            self.interner.len(),
            attrs,
            SkillInput::default(),
        )
    }

    /// What a build that is not the open one is calculated from.
    pub(crate) fn base_of(&self, build: &Build) -> CalcedBase {
        self.compile(build, self.tree_for_build(build), self.base_attrs_for(build))
    }

    pub fn full_dps(&self, build: &Build) -> Option<redux_calc::FullDps> {
        let (tree, attrs) = (self.tree_for_build(build), self.base_attrs_for(build));
        let bases = (!self.bases.is_empty()).then_some(&self.bases);
        let settled = redux_calc::gear_state::with_settled_weapon_sets(build, Some(tree), bases, &self.skills);
        redux_calc::full_dps(&settled, &self.skills, |chosen| self.compile(chosen, tree, attrs))
    }

    fn ensure_calced<'a>(&self, st: &'a mut EngineState) -> (&'a CalcedBase, &'a CalcOutput) {
        if st.base.is_none() || st.output.is_none() {
            let attrs = self.base_attrs_for(&st.build);
            let active_tree = self.tree_for_build(&st.build);
            let base = self.compile(&st.build, active_tree, attrs);
            let out = calculate(&base, &[], &mut NoopBreakdown);
            st.base = Some(Arc::new(base));
            st.output = Some(out);
        }
        (
            st.base.as_deref().expect("compiled base"),
            st.output.as_ref().expect("calculated output"),
        )
    }

    pub fn load_xml(&self, xml: &str) -> Result<CalcOutput> {
        let build = parse_build_xml(xml)?;
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        st.build = build;
        st.build_changed();
        let (_, out) = self.ensure_calced(&mut st);
        Ok(out.clone())
    }

    fn saved_xml(&self) -> Result<String> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let numbers = self.ensure_numbers(&mut st);
        write_build_xml(&st.build, &numbers)
    }

    fn ensure_numbers(&self, st: &mut EngineState) -> SavedNumbers {
        if let Some(numbers) = &st.numbers {
            return numbers.clone();
        }
        let full_dps = self.full_dps(&st.build);
        let (_, out) = self.ensure_calced(st);
        let numbers = saved_numbers(self.game, out, full_dps.as_ref());
        st.numbers = Some(numbers.clone());
        numbers
    }

    /// The calculated stats under PoB's output names.
    pub fn numbers(&self) -> Result<SavedNumbers> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        self.calculates_mercenary(&st.build)?;
        Ok(self.ensure_numbers(&mut st))
    }

    pub(crate) fn calculates_mercenary(&self, build: &Build) -> Result<()> {
        redux_calc::uncalculated_mercenary(build, &self.skills).map_or(Ok(()), |reason| Err(Error::Backend(reason.into())))
    }

    fn swap_base(&self) -> Result<Arc<SwapBase>> {
        let mut st = self.state.lock().map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        if let Some(swaps) = &st.swaps {
            return Ok(swaps.clone());
        }
        self.calculates_mercenary(&st.build)?;
        let bases = (!self.bases.is_empty()).then_some(&self.bases);
        let swaps = Arc::new(SwapBase::new(&st.build, Some(self.tree_for_build(&st.build)), bases, &self.skills));
        st.swaps = Some(swaps.clone());
        Ok(swaps)
    }

    /// The stats of the open build after each change, calculated in parallel. The open build stays as it is.
    pub fn charm_slots(&self) -> Result<usize> {
        let mut st = self.state.lock().map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        Ok(self.ensure_calced(&mut st).0.charm_slots())
    }

    pub fn deals_thorns(&self) -> Result<bool> {
        let mut st = self.state.lock().map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        Ok(self.ensure_calced(&mut st).0.deals_thorns())
    }

    /// How many items and passives make killed enemies explode.
    pub fn explosion_sources(&self, build: &Build) -> usize {
        let explodes = |line: &str| {
            line.to_ascii_lowercase().contains("explode") && self.parser.parse_line(line, 0).mods.iter().any(|own| self.parser.stats.explode.contains(&own.stat))
        };
        let tree = self.tree_for_build(build);
        let lines = build.active_spec_ref().map(|spec| spec.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name));
        let mut of_passives: std::collections::BTreeMap<_, Vec<String>> = Default::default();
        lines.into_iter().flatten().for_each(|(node, line)| of_passives.entry(node).or_default().push(line));
        // The tree and an old item can split one stat over two lines.
        let any_explodes = |lines: &[String]| lines.iter().any(|line| explodes(line)) || lines.windows(2).any(|pair| explodes(&pair.join(" ")));
        let passives = of_passives.values().filter(|lines| any_explodes(lines)).count();
        let worn = build.active_item_set_ref().into_iter().flat_map(|set| set.slots.values()).filter_map(|id| build.items.get(id));
        let gear = worn.chain(build.socketed_jewels().into_iter().map(|(_, jewel)| jewel));
        let clusters = redux_calc::cluster_passives(build, tree, (!self.bases.is_empty()).then_some(&self.bases));
        let in_clusters = clusters.iter().filter(|(_, node)| node.stats.iter().any(|line| explodes(line))).count();
        passives + in_clusters + gear.filter(|item| any_explodes(&item.all_mod_lines().map(|line| line.text.clone()).collect::<Vec<_>>())).count()
    }

    pub fn numbers_with(&self, changes: &[ItemChange], full_dps: bool) -> Result<Vec<Result<SavedNumbers>>> {
        Ok(self.outputs_with(changes, full_dps)?.into_iter().map(|result| result.map(|(numbers, _)| numbers)).collect())
    }

    /// As `numbers_with`, with the whole output beside the saved stats.
    pub fn outputs_with(&self, changes: &[ItemChange], full_dps: bool) -> Result<Vec<Result<(SavedNumbers, CalcOutput)>>> {
        let swaps = self.swap_base()?;
        let tree = self.tree_for_build(swaps.build());
        let attrs = self.base_attrs_for(swaps.build());
        let bases = (!self.bases.is_empty()).then_some(&self.bases);
        let charm_slots = std::sync::OnceLock::new();
        let slots_before = || *charm_slots.get_or_init(|| self.compile(swaps.build(), tree, attrs).charm_slots());
        let calculated = |change: &ItemChange| {
            let mut build = swaps.with(*change, Some(tree), bases, &self.skills)?;
            let mut base = self.compile(&build, tree, attrs);
            if self.game == Game::Poe2 && matches!(change, ItemChange::Replace { .. }) {
                if let Some(fewer) = swaps.without_lost_charms(&build, slots_before(), base.charm_slots()) {
                    base = self.compile(&fewer, tree, attrs);
                    build = fewer;
                }
            }
            let out = calculate(&base, &[], &mut NoopBreakdown);
            let full = full_dps.then(|| self.full_dps(&build)).flatten();
            Ok((saved_numbers(self.game, &out, full.as_ref()), out))
        };
        self.with_calc_threads(|| changes.par_iter().map(calculated).collect())
    }

    /// The open build after a change of gear.
    pub(crate) fn changed(&self, change: ItemChange) -> Result<Build> {
        self.changed_from(&*self.swap_base()?, change)
    }

    pub(crate) fn swaps_of(&self, build: &Build) -> SwapBase {
        SwapBase::new(build, Some(self.tree_for_build(build)), (!self.bases.is_empty()).then_some(&self.bases), &self.skills)
    }

    /// Strength, dexterity and intelligence of the class.
    pub(crate) fn base_attributes(&self, build: &Build) -> [u32; 3] {
        self.base_attrs_for(build).into()
    }

    pub(crate) fn changed_from(&self, swaps: &SwapBase, change: ItemChange) -> Result<Build> {
        let (tree, attrs) = (self.tree_for_build(swaps.build()), self.base_attrs_for(swaps.build()));
        let build = swaps.with(change, Some(tree), (!self.bases.is_empty()).then_some(&self.bases), &self.skills)?;
        let wears_charms = build.active_item_set_ref().is_some_and(|set| set.slots.keys().any(|slot| slot.starts_with("Charm ")));
        if self.game == Game::Poe1 || !wears_charms || matches!(change, ItemChange::Toggle { .. }) {
            return Ok(build);
        }
        let slots = |build: &Build| self.compile(build, tree, attrs).charm_slots();
        Ok(swaps.without_lost_charms(&build, slots(swaps.build()), slots(&build)).unwrap_or(build))
    }

    pub(crate) fn shown(&self, build: &Build, view: &CalcedView) -> Result<Shown> {
        Shown::new(&view.base, &view.out, &view.outputs, &self.parser, gems_hash(build))
            .ok_or_else(|| Error::Backend("the calculation recorded no state".into()))
    }

    pub(crate) fn condition_named(&self, name: &str) -> Option<redux_mods::CondId> {
        self.parser.cond_id(name)
    }

    #[cfg(test)]
    pub(crate) fn is_named_multiplier(&self, name: &str) -> bool {
        self.parser.named_multiplier(name).is_some()
    }

    /// Every number of the open build that has a name for the sidebar only, not ready to be compared.
    pub(crate) fn sidebar_numbers(&self) -> Result<Shown> {
        let view = self.sidebar_view()?;
        Shown::new(&view.base, &view.out, &view.outputs, &self.parser, 0).ok_or_else(|| Error::Backend("the calculation recorded no state".into()))
    }

    /// The open build, ready to be compared with a changed one.
    pub(crate) fn shown_now(&self, full_dps: bool) -> Result<Arc<Shown>> {
        let swaps = self.swap_base()?;
        let mut st = self.state.lock().map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        if let Some(shown) = st.shown.as_ref().filter(|shown| shown.has_full_dps() || !full_dps) {
            return Ok(shown.clone());
        }
        let view = self.ensure_sidebar(&mut st)?;
        let mut shown = self.shown(swaps.build(), &view)?;
        if full_dps {
            shown.add_full_dps(self.full_dps(&st.build).as_ref());
        }
        let shown = Arc::new(shown);
        st.shown = Some(shown.clone());
        Ok(shown)
    }

    /// The open build and the build after each change, with Full DPS where it is asked for.
    pub(crate) fn shown_before_and_after(&self, changes: &[(ItemChange, bool)]) -> Result<(Arc<Shown>, Vec<Result<Shown>>)> {
        let swaps = self.swap_base()?;
        let full_dps = changes.iter().any(|(_, full_dps)| *full_dps);
        let threads = self.calc_threads.get_or_init(build_calc_threads).as_ref();
        let threads = threads.ok_or_else(|| Error::Backend("no calculation threads".into()))?;
        let mut after = Vec::new();
        // The open build stays on this thread: a worker that holds the state lock could pick up work that needs it.
        let now = threads.in_place_scope(|scope| {
            scope.spawn(|_| after = self.shown_after(&swaps, changes));
            self.shown_now(full_dps)
        })?;
        Ok((now, after))
    }

    fn shown_after(&self, swaps: &SwapBase, changes: &[(ItemChange, bool)]) -> Vec<Result<Shown>> {
        let tree = self.tree_for_build(swaps.build());
        let attrs = self.base_attrs_for(swaps.build());
        let bases = (!self.bases.is_empty()).then_some(&self.bases);
        let calculated = |&(change, full_dps): &(ItemChange, bool)| {
            let build = swaps.with(change, Some(tree), bases, &self.skills)?;
            let view = || self.recorded(&build, Arc::new(self.compile(&build, tree, attrs)));
            let full = || full_dps.then(|| self.full_dps(&build)).flatten();
            let (view, full) = rayon::join(view, full);
            let mut shown = self.shown(&build, &view)?;
            if full_dps {
                shown.add_full_dps(full.as_ref());
            }
            Ok(shown)
        };
        changes.par_iter().map(calculated).collect()
    }

    /// Every number the engine can name, for the sidebar.
    pub fn outputs(&self) -> Result<Outputs> {
        let mut outputs = self.sidebar_view()?.outputs.clone();
        outputs.add_full_dps(&self.numbers()?);
        Ok(outputs)
    }

    /// What the sidebar shows, without the total over all skills.
    pub(crate) fn sidebar_view(&self) -> Result<Arc<CalcedView>> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        self.ensure_sidebar(&mut st)
    }

    /// What the Calcs tab shows, which can be another skill.
    pub(crate) fn calcs_view(&self) -> Result<Arc<CalcedView>> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        if let Some(view) = &st.calcs_tab {
            return Ok(view.clone());
        }
        let view = match calcs_tab(&st.build) {
            CalcsTab::SameAsSidebar => self.ensure_sidebar(&mut st)?,
            CalcsTab::Own(build) => {
                self.calculates_mercenary(&build)?;
                let base = self.compile(&build, self.tree_for_build(&build), self.base_attrs_for(&build));
                Arc::new(self.recorded(&build, Arc::new(base)))
            }
            CalcsTab::FewerBuffs => return Err(Error::Backend("the Calcs tab counts fewer buffs than the engine does".into())),
        };
        st.calcs_tab = Some(view.clone());
        Ok(view)
    }

    fn ensure_sidebar(&self, st: &mut EngineState) -> Result<Arc<CalcedView>> {
        if let Some(view) = &st.sidebar {
            return Ok(view.clone());
        }
        self.calculates_mercenary(&st.build)?;
        let base = match &st.base {
            Some(base) => base.clone(),
            None => Arc::new(self.compile(&st.build, self.tree_for_build(&st.build), self.base_attrs_for(&st.build))),
        };
        let view = Arc::new(self.recorded(&st.build, base.clone()));
        st.base = Some(base);
        st.output.get_or_insert_with(|| view.out.clone());
        st.sidebar = Some(view.clone());
        Ok(view)
    }

    /// The calculation of a build that is not the open one.
    pub(crate) fn view_of(&self, build: &Build) -> Result<CalcedView> {
        self.calculates_mercenary(build)?;
        Ok(self.recorded(build, Arc::new(self.base_of(build))))
    }

    fn recorded(&self, build: &Build, base: Arc<CalcedBase>) -> CalcedView {
        let mut recorded = RecordingBreakdown::default();
        let out = calculate(&base, &[], &mut recorded);
        let numbers = saved_numbers(self.game, &out, None);
        let input = |name: &str| build.active_config_set_ref().and_then(|set| set.inputs.get(name));
        let chosen = Chosen {
            chill: matches!(input("conditionEnemyChilled"), Some(redux_core::ConfigValue::Bool(true))),
            only_crits: matches!(input("ailmentMode"), Some(redux_core::ConfigValue::String(mode)) if mode == "CRIT"),
        };
        let outputs = Outputs::new(&base, &out, &numbers, &recorded, &self.parser, engulfs_in_darkness(build), chosen);
        CalcedView { base, out, outputs, chosen, minion: recorded.minion }
    }

    pub(crate) fn minion_of(&self, view: &CalcedView) -> Option<(CalcedBase, ActorOutputs)> {
        view.minion(&self.parser)
    }

    /// Every modifier of a PoB name in the open build, whether or not it applies.
    pub fn modifiers_named(&self, name: &str) -> Result<Vec<String>> {
        let stats = match name {
            "*" => (0..self.interner.len() as u32).map(redux_mods::StatId).collect(),
            _ => self.parser.resolve_pob_stat(name, None).to_vec(),
        };
        self.with_base(|base| {
            stats.iter().flat_map(|&stat| base.mod_db.slice(stat)).map(|m| format!("{} {:?} {} from {} {:?} {:?} {:?}", self.stat_name(m.stat), m.ty, m.value, m.source_id, m.tags, m.flags, m.keyword_flags)).collect()
        })
    }

    pub fn with_base<T>(&self, read: impl FnOnce(&CalcedBase) -> T) -> Result<T> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let (base, _) = self.ensure_calced(&mut st);
        Ok(read(base))
    }

    pub fn set_build(&self, build: Build) -> Result<()> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        st.build = build;
        st.build_changed();
        Ok(())
    }

    /// Takes a build that differs only in what no calculation reads.
    pub(crate) fn note_build(&self, build: Build) -> Result<()> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        st.build = build;
        Ok(())
    }

    pub fn current_output(&self) -> Result<CalcOutput> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let (_, out) = self.ensure_calced(&mut st);
        Ok(out.clone())
    }

    pub fn current_base(&self) -> Result<CalcedBase> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let (base, _) = self.ensure_calced(&mut st);
        Ok(base.clone())
    }

    pub(crate) fn newest_tree(&self) -> &str {
        &self.newest_tree
    }

    pub(crate) fn tree_file(&self, version: &str) -> Option<&Path> {
        self.alt_trees.get(version).map(|tree| tree.path.as_path())
    }

    pub(crate) fn words(&self) -> &Words {
        &self.words
    }

    pub(crate) fn game(&self) -> Game {
        self.game
    }

    pub(crate) fn item_bases(&self) -> &ItemBaseIndex {
        &self.bases
    }

    pub(crate) fn scored_changes(&self) -> &Mutex<ScoredChanges> {
        &self.scored_changes
    }

    /// The open build and a number that changes with it.
    pub(crate) fn build_generation(&self) -> Result<(Build, u64)> {
        let st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        self.calculates_mercenary(&st.build)?;
        Ok((st.build.clone(), st.generation))
    }

    pub fn current_build(&self) -> Result<Build> {
        let st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        Ok(st.build.clone())
    }
}

fn default_build(game: Game, tree: &PassiveTree) -> Build {
    let mut b = Build::empty(game);
    b.level = 1;
    let start_id = tree
        .class_start(0)
        .or_else(|| tree.class_start(1))
        .or_else(|| tree.class_start(2))
        .map(|idx| tree.node(idx).id);
    let mut spec = PassiveSpec::default();
    if let Some(id) = start_id {
        spec.allocated.insert(id);
    }
    b.specs.push(spec);
    b
}

fn pack_nodes_to_tree_json(pack: &GameDataPack) -> String {
    let mut nodes_map = serde_json::Map::with_capacity(pack.tree_nodes.len());
    for n in &pack.tree_nodes {
        let conns: Vec<Value> = n.neighbors.iter().map(|&id| json!({ "id": id })).collect();
        let mut obj = serde_json::Map::new();
        obj.insert("skill".into(), json!(n.id));
        obj.insert("name".into(), json!(n.name));
        obj.insert("stats".into(), json!(n.stats));
        obj.insert("connections".into(), Value::Array(conns));
        if let Some(sid) = &n.string_id {
            obj.insert("stringId".into(), json!(sid));
        }
        if let Some(asc) = &n.ascendancy {
            obj.insert("ascendancyName".into(), json!(asc));
        }
        if let Some(cs) = n.class_start_index {
            obj.insert("classStartIndex".into(), json!(cs));
        }
        match n.kind {
            1 => {
                obj.insert("isNotable".into(), json!(true));
            }
            2 => {
                obj.insert("isKeystone".into(), json!(true));
            }
            3 => {
                obj.insert("isJewelSocket".into(), json!(true));
            }
            4 => {
                obj.insert("isMastery".into(), json!(true));
            }
            6 => {
                obj.insert("isAscendancyStart".into(), json!(true));
            }
            7 => {
                obj.insert("isOnlyImage".into(), json!(true));
            }
            _ => {}
        }
        nodes_map.insert(n.id.to_string(), Value::Object(obj));
    }
    let classes: Vec<Value> = pack
        .classes
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "integerId": c.index,
                "base_str": c.base_str,
                "base_dex": c.base_dex,
                "base_int": c.base_int,
            })
        })
        .collect();
    json!({ "nodes": nodes_map, "classes": classes }).to_string()
}

const NATIVE_METHODS: &[&str] = &[
    "export_build_code",
    "get_breakdown",
    "get_build",
    "get_notes",
    "get_stats",
    "get_tree_state",
    "load_build_code",
    "load_build_xml",
    "ping",
    "sanity_check",
    "save_build_xml",
    "set_notes",
    "tree_alloc",
    "tree_dealloc",
];

impl EngineBackend for ReduxEngine {
    fn game(&self) -> Game {
        self.game
    }

    fn mode(&self) -> BackendMode {
        BackendMode::Native
    }

    fn uptime_ms(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    fn method_names(&self) -> Result<Vec<String>> {
        Ok(NATIVE_METHODS.iter().map(|s| (*s).to_string()).collect())
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value> {
        match method {
            "ping" => Ok(json!({
                "ok": true,
                "backend": "redux-native",
                "game": self.game.id(),
                "bootMs": self.boot_ms,
                "uptimeMs": self.uptime_ms(),
            })),
            "load_build_xml" => {
                let xml = params
                    .get("xml")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidData("missing xml param".into()))?;
                let out = self.load_xml(xml)?;
                Ok(serde_json::to_value(out)?)
            }
            "save_build_xml" => {
                let xml = self.saved_xml()?;
                Ok(json!({ "xml": xml }))
            }
            "load_build_code" => {
                let code = params
                    .get("code")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidData("missing code param".into()))?;
                let xml = share_code::decode(code)?;
                let out = self.load_xml(&xml)?;
                Ok(serde_json::to_value(out)?)
            }
            "export_build_code" => {
                let xml = self.saved_xml()?;
                let code = share_code::encode(&xml)?;
                Ok(json!({ "code": code }))
            }
            "get_build" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                Ok(json!({
                    "game": st.build.game.id(),
                    "level": st.build.level,
                    "className": st.build.class_name,
                    "ascendClassName": st.build.ascend_class_name,
                    "mainSocketGroup": st.build.main_socket_group,
                    "activeSpec": st.build.active_spec,
                }))
            }
            "get_stats" => {
                let out = self.current_output()?;
                Ok(serde_json::to_value(out)?)
            }
            "get_breakdown" => {
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, _) = self.ensure_calced(&mut st);
                let mut sink = RecordingBreakdown::default();
                let out = calculate(base, &[], &mut sink);
                let rows: Vec<Value> = sink
                    .entries
                    .into_iter()
                    .map(|e| {
                        json!({
                            "stat": self.interner.name(e.stat).unwrap_or("?"),
                            "type": format!("{:?}", e.ty),
                            "value": e.effective_value,
                            "sourceId": e.source_id,
                        })
                    })
                    .collect();
                Ok(json!({ "output": out, "entries": rows }))
            }
            "get_tree_state" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let mut nodes: Vec<u32> = st
                    .build
                    .active_spec_ref()
                    .map(|s| s.allocated.iter().copied().collect())
                    .unwrap_or_default();
                nodes.sort_unstable();
                Ok(json!({
                    "activeSpec": st.build.active_spec,
                    "allocated": nodes,
                    "treeNodes": self.tree.len(),
                }))
            }
            "tree_alloc" => {
                let id = params
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error::InvalidData("missing node id".into()))? as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let idx = st.build.active_spec.saturating_sub(1);
                let added = st
                    .build
                    .specs
                    .get_mut(idx)
                    .and_then(|s| s.allocate_path(&self.tree, id))
                    .unwrap_or_default();
                st.build_changed();
                let (_, out) = self.ensure_calced(&mut st);
                Ok(json!({ "added": added, "stats": out }))
            }
            "tree_dealloc" => {
                let id = params
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error::InvalidData("missing node id".into()))? as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let idx = st.build.active_spec.saturating_sub(1);
                let dropped = st
                    .build
                    .specs
                    .get_mut(idx)
                    .map(|s| s.deallocate_with_dependents(&self.tree, id))
                    .unwrap_or_default();
                st.build_changed();
                let (_, out) = self.ensure_calced(&mut st);
                Ok(json!({ "removed": dropped, "stats": out }))
            }
            "sanity_check" => {
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, out) = self.ensure_calced(&mut st);
                let report = run_sanity_check(out, base.skill.is_attack);
                Ok(serde_json::to_value(report)?)
            }
            "get_notes" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                Ok(json!({ "notes": st.build.notes }))
            }
            "set_notes" => {
                let notes = params
                    .get("notes")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                st.build.notes = notes;
                Ok(json!({ "ok": true }))
            }
            other => Err(Error::Backend(format!("unknown native method '{other}'"))),
        }
    }
}

fn gems_hash(build: &Build) -> u64 {
    let mut hash = rustc_hash::FxHasher::default();
    for group in build.active_skill_set_ref().into_iter().flat_map(|set| &set.groups) {
        (group.enabled, &group.slot, group.gems.len()).hash(&mut hash);
        for gem in &group.gems {
            (gem.enabled, &gem.skill_id, gem.level, gem.quality, gem.count).hash(&mut hash);
        }
    }
    hash.finish() >> 12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boots_and_drives_native_backend_end_to_end_for_both_games() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe2_tree = root.join("trees/poe2/1_0/tree.json");
        if poe2_tree.is_file() {
            let eng = ReduxEngine::boot_from_tree_json(Game::Poe2, &poe2_tree).unwrap();
            assert_eq!(eng.mode(), BackendMode::Native);
            assert_eq!(eng.game(), Game::Poe2);
            let ping = eng.call("ping", &Value::Null).unwrap();
            assert_eq!(ping["backend"], "redux-native");
            let code = eng.call("export_build_code", &Value::Null).unwrap();
            let loaded = eng.call("load_build_code", &code).unwrap();
            assert!(loaded["life"].as_f64().unwrap() > 0.0);
            let saved = eng.call("save_build_xml", &Value::Null).unwrap();
            let life = parse_build_xml(saved["xml"].as_str().unwrap()).unwrap().player_stats["Life"];
            assert_eq!(life, loaded["life"].as_f64().unwrap());
            let sanity = eng.call("sanity_check", &Value::Null).unwrap();
            assert!(sanity["findings"].is_array());
        }

        let poe1_tree = root.join("src-tauri/resources/pob1/TreeData/3_30/tree.json");
        if poe1_tree.is_file() {
            let eng = ReduxEngine::boot_from_tree_json(Game::Poe1, &poe1_tree).unwrap();
            assert_eq!(eng.game(), Game::Poe1);
            let stats = eng.call("get_stats", &Value::Null).unwrap();
            assert!(stats["life"].as_f64().unwrap() > 0.0);
            let bd = eng.call("get_breakdown", &Value::Null).unwrap();
            assert!(bd["entries"].is_array());
        }
    }
}
