//! A build the native engine owns: opened, edited, undone and saved without PoB. One file per area.

mod calcs;
mod companion;
mod compare;
mod config;
mod file;
mod gear;
mod gear_opt;
mod cluster_opt;
mod jewel_opt;
mod gem_sheet;
mod export_planner;
mod import_character;
mod import_items;
mod import_planner;
mod import_skills;
pub(crate) use gem_sheet::named_gem;
mod items;
mod mercenary;
mod merge;
mod options;
mod party;
mod path;
mod power;
pub(crate) mod progress;
mod restore;
mod rewards;
mod sets;
mod shared;
mod shown;
mod skill_opt;
mod timeless;
mod skills;
mod trace;
mod trade;
mod tree;
mod tree_version;

use std::path::PathBuf;

use redux_calc::Refit;
use redux_core::{Build, Error, Game, Result, SkillSet, SocketGroup};
use serde_json::Value;

use crate::ReduxEngine;
use tree::TreeHistory;

const UNDO_STEPS: usize = 50;

type Method = fn(&mut Session, &Value) -> Result<Value>;

const AREAS: &[&[(&str, Method)]] =
    &[file::METHODS, progress::METHODS, tree::METHODS, gear::METHODS, skills::METHODS, gem_sheet::METHODS, items::METHODS, config::METHODS, sets::METHODS, path::METHODS, tree_version::METHODS, party::METHODS, merge::METHODS, companion::METHODS, restore::METHODS, options::METHODS, rewards::METHODS, shown::METHODS, trace::METHODS, mercenary::METHODS, shared::METHODS, compare::METHODS, import_character::METHODS, import_planner::METHODS, export_planner::METHODS, trade::METHODS, trade::search::METHODS, trade::similar::METHODS, trade::results::METHODS, trade::online::METHODS, power::METHODS, gear_opt::METHODS, skill_opt::METHODS, jewel_opt::METHODS, cluster_opt::METHODS, timeless::METHODS];

pub struct Session {
    engine: ReduxEngine,
    build: Build,
    trees: Vec<TreeHistory>,
    name: String,
    file: Option<PathBuf>,
    /// When the file was last changed, as far as this session knows.
    file_stamp: Option<u64>,
    revision: u64,
    generation: u64,
    /// The build the user picked, which the ones opened by a tool belong to.
    root: u64,
    findings_rev: u64,
    unsaved: bool,
    saves: u64,
    checkpoints: Vec<restore::Checkpoint>,
    attribute: redux_core::spec::AttributeChoice,
    refit: Refit,
    keeps_refunds: bool,
    party_is_off: bool,
    exports_buffs: bool,
    companion: companion::Companion,
    /// The charm slots each item set last had.
    charm_limits: rustc_hash::FxHashMap<u32, u32>,
    options: options::AppOptions,
    shared: Vec<redux_items::item::Item>,
    compares: compare::Compares,
    trader: trade::Trader,
    power: Option<power::PowerRun>,
    gear_run: Option<gear_opt::GearRun>,
    skill_run: Option<skill_opt::SkillRun>,
    jewel_run: Option<jewel_opt::JewelRun>,
    cluster_run: Option<cluster_opt::ClusterRun>,
    timeless_search: Option<timeless::Search>,
    timeless_measure: Option<timeless::MeasureRun>,
    undo: Vec<Build>,
    redo: Vec<Build>,
}

fn not_native(method: &str) -> Error {
    Error::NotNative(method.into())
}

fn failed(text: impl Into<String>) -> Error {
    Error::Refused(text.into())
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

fn whole(value: &Value) -> Option<u32> {
    number(value).filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= f64::from(u32::MAX)).map(|n| n as u32)
}

fn place(value: &Value, count: usize) -> Option<usize> {
    whole(value).map(|n| n as usize).filter(|n| (1..=count).contains(n)).map(|n| n - 1)
}

impl Session {
    pub fn new(engine: ReduxEngine) -> Result<Self> {
        let mut session = Self::blank(engine);
        session.start_empty()?;
        Ok(session)
    }

    /// Holds no build until one is opened.
    fn blank(engine: ReduxEngine) -> Self {
        Self {
            build: Build::empty(engine.game()),
            engine,
            trees: Vec::new(),
            name: "Unnamed build".into(),
            file: None,
            file_stamp: None,
            revision: 0,
            generation: 0,
            root: 0,
            findings_rev: 0,
            unsaved: false,
            saves: 0,
            checkpoints: Vec::new(),
            attribute: redux_core::spec::AttributeChoice::Str,
            refit: Refit::InUse,
            keeps_refunds: false,
            party_is_off: false,
            exports_buffs: false,
            charm_limits: Default::default(),
            companion: Default::default(),
            options: Default::default(),
            shared: Vec::new(),
            compares: Default::default(),
            trader: Default::default(),
            power: None,
            gear_run: None,
            skill_run: None,
            jewel_run: None,
            cluster_run: None,
            timeless_search: None,
            timeless_measure: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn methods() -> impl Iterator<Item = &'static str> {
        let native = |name: &&str| matches!(crate::bridge::handler(name), Some(crate::bridge::Handler::Native(_)));
        let from_bridge = crate::bridge::methods().filter(native);
        AREAS.iter().copied().flatten().map(|&(name, _)| name).chain(items::COMMANDS).chain(crate::reads::methods()).chain(from_bridge)
    }

    /// Answers a bridge method. A failed edit leaves the build as it was.
    pub fn call(&mut self, method: &str, params: &Value) -> Result<Value> {
        let known = AREAS.iter().copied().flatten().find(|(name, _)| *name == method);
        if let Some((_, run)) = known {
            return run(self, params);
        }
        if items::COMMANDS.contains(&method) {
            return self.item_command(method, params);
        }
        if let Some(answer) = crate::reads::answer(&self.engine, &self.known(), method, params) {
            return answer;
        }
        if let Some(crate::bridge::Handler::Native(run)) = crate::bridge::handler(method) {
            return run(&self.engine, params);
        }
        Err(not_native(method))
    }

    fn answer(&self, method: &str) -> Result<Value> {
        self.answer_with(method, &Value::Null)
    }

    fn answer_with(&self, method: &str, params: &Value) -> Result<Value> {
        crate::reads::answer(&self.engine, &self.known(), method, params).unwrap_or_else(|| Err(not_native(method)))
    }

    fn known(&self) -> crate::reads::Session {
        crate::reads::Session {
            name: self.name.clone(),
            file: self.file.as_ref().map(|path| path.to_string_lossy().into_owned()),
            rev: self.revision,
            generation: self.generation,
            checkpoint_scope: self.root.into(),
            unsaved: self.unsaved,
            findings_rev: self.findings_rev,
            companion_set: self.companion.set,
            party: self.party_texts(),
        }
    }

    pub fn engine(&self) -> &ReduxEngine {
        &self.engine
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn game(&self) -> Game {
        self.build.game
    }

    fn edit<T>(&mut self, change: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let before = self.build.clone();
        let trees = self.trees.clone();
        let result = change(self).and_then(|value| self.settle(&before).map(|()| value));
        self.refit = Refit::InUse;
        match result {
            Ok(value) => {
                self.record(before);
                Ok(value)
            }
            Err(e) => {
                self.build = before;
                self.trees = trees;
                self.hand_over()?;
                Err(e)
            }
        }
    }

    /// An edit that no calculation depends on.
    fn note(&mut self, change: impl FnOnce(&mut Build)) -> Result<()> {
        let before = self.build.clone();
        change(&mut self.build);
        self.record(before);
        self.engine.note_build(self.counted())
    }

    /// The build as the calculations take it.
    fn counted(&self) -> Build {
        let mut build = self.build.clone();
        if self.party_is_off {
            party::empty(&mut build);
        }
        path::put_paths(&mut build);
        file::put_mains(&mut build);
        build
    }

    fn hand_over(&self) -> Result<()> {
        self.engine.set_build(self.counted())
    }

    fn record(&mut self, before: Build) {
        self.undo.push(before);
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.unsaved = true;
        self.revision += 1;
    }

    fn settle(&mut self, before: &Build) -> Result<()> {
        let level = self.build.level;
        let shown = |build: &Build| (build.active_spec, build.active_item_set, build.active_spec_ref().and_then(|spec| spec.tree_version.clone()));
        if self.refit != Refit::Opened && shown(before) != shown(&self.build) {
            self.drop_misfits();
        }
        self.follow_from(before);
        if self.level_is_auto() {
            self.build.level = self.needed_level();
        }
        if self.build.level != level {
            self.follow_from(before);
        }
        self.follow_path()?;
        config::leave_boss(before, &mut self.build, self.engine.bases());
        config::follow_enemy(&mut self.build, self.engine.bases(), self.engine.words().config()?);
        self.hand_over()?;
        self.drop_charms()?;
        self.settle_reactions()?;
        path::put_paths(&mut self.build);
        Ok(())
    }

    fn follow_from(&mut self, before: &Build) {
        self.regroup(self.refit);
        self.dress_companion();
        let build = &mut self.build;
        let tree = self.engine.tree_for_build(build);
        calcs::settle_gems(build, self.engine.skills());
        calcs::settle_main_choice(build, self.engine.skills());
        calcs::follow_main_view(build);
        calcs::show_gods(build);
        tree::drop_lost_choices(build, before);
        tree::name_class(build, tree);
    }

    /// Fits passives and socket groups to the build, as one calculation of PoB does.
    fn regroup(&mut self, refit: redux_calc::Refit) {
        let build = &mut self.build;
        let tree = self.engine.tree_for_build(build);
        let bases = Some(self.engine.bases());
        let mut calcs_group = calcs_input(build, "skill_number").map_or(0, |n| (n as usize).saturating_sub(1));
        redux_calc::after_edit(build, &mut calcs_group, refit, tree, bases, self.engine.skills());
        set_calcs_group(build, calcs_group);
    }

    fn step(&mut self, back: bool) -> Result<Value> {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(next) = from.pop() {
            to.push(std::mem::replace(&mut self.build, next));
            self.trees = self.build.specs.iter().map(TreeHistory::new).collect();
            self.unsaved = true;
            self.revision += 1;
            self.hand_over()?;
        }
        self.answer("get_build")
    }

    fn skill_set(&self) -> Result<&SkillSet> {
        self.build.active_skill_set_ref().ok_or_else(|| failed("this build has no skill set"))
    }

    fn groups_mut(&mut self) -> Result<&mut Vec<SocketGroup>> {
        let own = self.skill_set()?.id;
        let set = self.build.skill_sets.iter_mut().find(|set| set.id == own);
        set.map(|set| &mut set.groups).ok_or_else(|| failed("this build has no skill set"))
    }
}

/// A number the Calcs tab keeps.
fn calcs_input(build: &Build, name: &str) -> Option<f64> {
    let calcs = build.unread.get("")?.xml.iter().find(|section| section.starts_with("<Calcs"))?;
    let own = calcs.split_once(&format!("name=\"{name}\""))?.1.split('>').next()?;
    own.split_once("number=\"")?.1.split('"').next()?.parse().ok()
}

fn set_calcs_group(build: &mut Build, group: usize) {
    set_calcs_input(build, "skill_number", &format!("number=\"{}\"", group + 1));
}

fn set_calcs_input(build: &mut Build, name: &str, value: &str) {
    let sections = &mut build.unread.entry(String::new()).or_default().xml;
    let input = format!("<Input name=\"{name}\" {value}/>");
    let Some(calcs) = sections.iter_mut().find(|section| section.starts_with("<Calcs")) else {
        return sections.push(format!("<Calcs>{input}</Calcs>"));
    };
    if let Some(at) = calcs.find(&format!("name=\"{name}\"")) {
        let start = calcs[..at].rfind('<').unwrap_or(at);
        let end = calcs[at..].find('>').map_or(calcs.len(), |end| at + end + 1);
        calcs.replace_range(start..end, &input);
    } else if let Some(end) = calcs.find("</Calcs>") {
        calcs.insert_str(end, &input);
    } else {
        *calcs = format!("<Calcs>{input}</Calcs>");
    }
}
