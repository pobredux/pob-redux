//! Commands that only read the open build, answered without PoB. Each answer has the shape PoB's bridge gives it.
//! Nothing here is in `bridge::AREAS`, so the app keeps PoB's answers until a session without PoB asks these.

mod bosses;
mod breakdowns;
mod build_info;
mod calcs;
mod calcs_tab;
mod loadouts;
mod clusters;
mod codes;
mod companions;
pub(crate) mod compare;
mod comparison;
mod config_options;
mod config_visibility;
mod damage;
mod facets;
mod facts;
mod gem_lists;
mod gem_tooltip;
mod gems;
pub(crate) mod host;
mod items;
mod keystones;
pub(crate) mod jewels;
mod minions;
mod names;
mod node_reads;
mod nodes;
pub(crate) mod overview;
mod party;
mod path;
mod plan;
mod planner;
pub(crate) mod power;
mod power_stats;
mod progress;
mod requirements;
pub(crate) mod rewards;
mod sanity;
pub(crate) mod scaling;
pub(crate) mod gear_goals;
pub(crate) mod jewel_needs;
pub(crate) mod support_swaps;
mod sets;
mod sidebar;
mod skills;
mod summary;
mod tattoos;
mod tree_state;
mod tree_words;
mod warnings;

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use redux_core::{Build, Error, Game, PassiveSpec, Result};
use redux_data::describe::{SkillTexts, StatWords};
use redux_data::line_uses::LineUses;
use redux_data::monster_words::MonsterWords;
use redux_data::sidebar_words::SidebarWords;
use redux_data::trade_words::TradeWords;
use redux_items::data::ItemData;
use redux_data::words::{ChangedPassives, ClusterWords, ConfigWords, MercenaryKind, PassiveMods, UnreadLines};
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::data_files::WordsSource;
use crate::trade_ids::SiteIds;
use crate::ReduxEngine;
use tree_words::TreeWords;
pub(crate) use sidebar::Tally;

/// What the session knows about the open build and the build's file does not hold.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub name: String,
    pub file: Option<String>,
    pub rev: u64,
    pub generation: u64,
    pub checkpoint_scope: Value,
    pub unsaved: bool,
    pub findings_rev: u64,
    /// The item set that the Squire or the Mercenary last wore.
    pub companion_set: Option<u32>,
    pub party: Party,
}

pub(crate) struct Read<'a> {
    engine: &'a ReduxEngine,
    build: &'a Build,
    session: &'a Session,
    method: &'a str,
    params: &'a Value,
}

/// Modifiers these commands count, which calculations do not need.
pub(crate) const STATS: &[&str] = &["AdditionalWeaponSet", "EnableProsperosCoins", "ExtraPoints", "MaxLineageCount", "PassivePointsToWeaponSetPoints", "SkillSlots"];

pub(crate) use companions::{bench_wearing, squire_takes, why_not_worn, worn_key, CALL_MERCENARY, SQUIRE_SLOTS};
pub(crate) use gem_tooltip::without_colours;
pub(crate) use clusters::{cluster_places, ClusterPlace};
pub(crate) use facts::{attribute_gaps, granted_passives, planned_groups, PlannedGroup};
#[cfg(test)]
pub(crate) use facts::PlannedGem;
pub(crate) use loadouts::bare as bare_title;
pub(crate) use gems::ListedGem;
pub(crate) use items::STATS as ITEM_STATS;
pub use party::Party;
pub(crate) use keystones::STATS as KEYSTONE_STATS;
pub use items::{compare_models, ItemState, ModelComparison, ModelDifference};

type Answer = fn(&Read) -> Result<Value>;

const AREAS: &[&[(&str, Answer)]] = &[build_info::METHODS, loadouts::METHODS, sets::METHODS, config_options::METHODS, config_visibility::METHODS, skills::METHODS, gem_lists::METHODS, gem_tooltip::METHODS, tree_state::METHODS, node_reads::METHODS, codes::METHODS, progress::METHODS, minions::METHODS, tattoos::METHODS, bosses::METHODS, path::METHODS, planner::METHODS, overview::METHODS, damage::METHODS, sidebar::METHODS, breakdowns::METHODS, power_stats::METHODS, calcs::METHODS, comparison::METHODS, facets::METHODS, plan::METHODS, items::METHODS, summary::METHODS, sanity::METHODS, names::METHODS, host::METHODS, calcs_tab::METHODS, rewards::METHODS, companions::METHODS, party::METHODS];

pub fn methods() -> impl Iterator<Item = &'static str> {
    AREAS.iter().copied().flatten().map(|&(name, _)| name)
}

/// The answer to a reading command about the open build, or None for a command that is not answered here.
pub fn answer(engine: &ReduxEngine, session: &Session, method: &str, params: &Value) -> Option<Result<Value>> {
    let (_, answer) = AREAS.iter().copied().flatten().find(|(name, _)| *name == method)?;
    Some(engine.current_build().and_then(|build| answer(&Read { engine, build: &build, session, method, params })))
}

/// Display words, read when a command first needs them.
#[derive(Default)]
pub(crate) struct Words {
    source: Option<WordsSource>,
    trees: Mutex<FxHashMap<String, Arc<TreeWords>>>,
    unread_lines: OnceLock<UnreadLines>,
    config: OnceLock<ConfigWords>,
    passive_mods: OnceLock<PassiveMods>,
    clusters: OnceLock<ClusterWords>,
    gems: OnceLock<gems::GemBook>,
    changed_passives: OnceLock<ChangedPassives>,
    line_uses: OnceLock<LineUses>,
    skill_texts: OnceLock<SkillTexts>,
    item_stats: OnceLock<StatWords>,
    trade: OnceLock<TradeWords>,
    site_ids: OnceLock<SiteIds>,
    monsters: OnceLock<MonsterWords>,
    sidebar: OnceLock<SidebarWords>,
    items: OnceLock<ItemData>,
    mercenaries: OnceLock<Vec<MercenaryKind>>,
    read_items: Mutex<FxHashMap<String, Option<Arc<redux_items::item::Item>>>>,
}

const MOST_READ_ITEMS: usize = 4000;

/// The value of a cell, filled when it is empty. A failure is not kept.
fn filled<'a, T>(cell: &'a OnceLock<T>, source: Option<&WordsSource>, read: fn(&WordsSource) -> Result<T>) -> Result<&'a T> {
    if let Some(own) = cell.get() {
        return Ok(own);
    }
    let own = read(source.ok_or_else(|| wrong("this engine was started without words to show"))?)?;
    Ok(cell.get_or_init(|| own))
}

impl Words {
    pub fn new(source: Option<WordsSource>) -> Self {
        Self { source, ..Self::default() }
    }

    pub(crate) fn config(&self) -> Result<&ConfigWords> {
        filled(&self.config, self.source.as_ref(), WordsSource::config)
    }

    pub(crate) fn mercenaries(&self) -> Result<&Vec<MercenaryKind>> {
        filled(&self.mercenaries, self.source.as_ref(), WordsSource::mercenaries)
    }

    fn monsters(&self) -> Result<&MonsterWords> {
        filled(&self.monsters, self.source.as_ref(), WordsSource::monsters)
    }

    pub(crate) fn read_item(&self, data: &ItemData, item: &redux_core::Item) -> Result<Option<Arc<redux_items::item::Item>>> {
        let saved = items::saved(item);
        let key = format!("{saved:?}");
        let mut known = self.read_items.lock().map_err(|_| wrong("the list of read items is broken"))?;
        if let Some(own) = known.get(&key) {
            return Ok(own.clone());
        }
        if known.len() >= MOST_READ_ITEMS {
            known.clear();
        }
        let own = redux_items::item::Item::load(data, &saved).map(Arc::new);
        known.insert(key, own.clone());
        Ok(own)
    }

    pub(crate) fn items(&self, game: Game) -> Result<&ItemData> {
        if let Some(own) = self.items.get() {
            return Ok(own);
        }
        let own = ItemData::shipped(match game {
            Game::Poe1 => redux_items::data::Game::Poe1,
            Game::Poe2 => redux_items::data::Game::Poe2,
        });
        let own = own.map_err(wrong)?;
        Ok(self.items.get_or_init(|| own))
    }

    pub(crate) fn trade(&self) -> Result<&TradeWords> {
        filled(&self.trade, self.source.as_ref(), WordsSource::trade)
    }

    pub(crate) fn site_ids(&self, game: Game) -> Result<&SiteIds> {
        let words = self.trade()?;
        Ok(self.site_ids.get_or_init(|| SiteIds::new(game, words)))
    }

    pub(crate) fn sidebar(&self) -> Result<&SidebarWords> {
        filled(&self.sidebar, self.source.as_ref(), WordsSource::sidebar)
    }

    pub(crate) fn item_stats(&self) -> Result<&StatWords> {
        filled(&self.item_stats, self.source.as_ref(), WordsSource::item_stats)
    }

    fn skill_texts(&self) -> Result<&SkillTexts> {
        filled(&self.skill_texts, self.source.as_ref(), WordsSource::skill_texts)
    }

    fn line_uses(&self) -> Result<&LineUses> {
        filled(&self.line_uses, self.source.as_ref(), WordsSource::line_uses)
    }

    pub(crate) fn changed_passives(&self) -> Result<&ChangedPassives> {
        filled(&self.changed_passives, self.source.as_ref(), WordsSource::changed_passives)
    }

    fn clusters(&self) -> Result<&ClusterWords> {
        filled(&self.clusters, self.source.as_ref(), WordsSource::clusters)
    }

    fn passive_mods(&self) -> Result<&PassiveMods> {
        filled(&self.passive_mods, self.source.as_ref(), WordsSource::passive_mods)
    }

    fn unread_lines(&self) -> Result<&UnreadLines> {
        filled(&self.unread_lines, self.source.as_ref(), WordsSource::unread_lines)
    }

    fn tree(&self, version: &str, path: &Path) -> Result<Arc<TreeWords>> {
        let mut trees = self.trees.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(words) = trees.get(version) {
            return Ok(words.clone());
        }
        let words = Arc::new(TreeWords::read(path)?);
        trees.insert(version.to_string(), words.clone());
        Ok(words)
    }
}

pub(crate) fn wrong(message: impl Into<String>) -> Error {
    Error::InvalidData(message.into())
}

impl Read<'_> {
    fn game(&self) -> Game {
        self.engine.game()
    }

    fn is_poe2(&self) -> bool {
        self.game() == Game::Poe2
    }

    fn spec(&self) -> Result<&PassiveSpec> {
        self.build.active_spec_ref().ok_or_else(|| wrong("the build has no passive tree"))
    }

    fn version_of<'b>(&'b self, spec: &'b PassiveSpec) -> &'b str {
        spec.tree_version.as_deref().unwrap_or_else(|| self.engine.newest_tree())
    }

    fn tree_words(&self, version: &str) -> Result<Arc<TreeWords>> {
        let path = self.engine.tree_file(version).ok_or_else(|| wrong(format!("unknown tree version {version}")))?;
        self.engine.words().tree(version, path)
    }

    fn words_of(&self, spec: &PassiveSpec) -> Result<Arc<TreeWords>> {
        self.tree_words(self.version_of(spec))
    }

    fn unread_attr(&self, element: &str, name: &str) -> Option<&str> {
        let own = &self.build.unread.get(element)?.attrs;
        own.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// What an option of the Config tab is set to, or starts as.
    fn config_value(&self, name: &str) -> Result<Option<Value>> {
        if let Some(own) = self.build.active_config_set_ref().and_then(|set| set.inputs.get(name)) {
            return Ok(Some(sets::json_of(own)));
        }
        Ok(self.engine.words().config()?.default_of(name).cloned())
    }

    fn config_is_on(&self, name: &str) -> Result<bool> {
        Ok(self.config_value(name)? == Some(Value::Bool(true)))
    }

    fn config_text(&self, name: &str) -> Result<Option<String>> {
        Ok(self.config_value(name)?.and_then(|own| own.as_str().map(str::to_string)))
    }

    fn param_number(&self, name: &str) -> Option<f64> {
        match self.params.get(name)? {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse().ok(),
            _ => None,
        }
    }

    fn param_text(&self, name: &str) -> Option<&str> {
        self.params.get(name)?.as_str()
    }

    /// What every modifier of a kind adds up to.
    fn total(&self, name: &str) -> Result<f64> {
        let stats = self.engine.parser().resolve_pob_stat(name, None);
        self.engine.with_base(|base| {
            let own = stats.iter().flat_map(|&stat| base.mod_db.slice(stat));
            own.filter(|m| m.ty == redux_mods::ModType::Base && m.tags.is_empty()).map(|m| m.value).sum()
        })
    }

    fn has_flag(&self, name: &str) -> Result<bool> {
        let stats = self.engine.parser().resolve_pob_stat(name, None);
        self.engine.with_base(|base| stats.iter().flat_map(|&stat| base.mod_db.slice(stat)).any(|m| m.ty == redux_mods::ModType::Flag && m.value != 0.0))
    }
}
