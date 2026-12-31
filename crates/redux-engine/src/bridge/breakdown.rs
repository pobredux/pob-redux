use redux_calc::{CalcedBase, SkillInput};
use redux_core::{calcs_show_minion, calcs_tab, Build, CalcsTab, Error, Game, Result};
use redux_data::CalcSource;
use redux_mods::store::SKILL_SOURCES;
use redux_mods::{BonusScope, EvalContext, KeywordFlags, ModFlags, ModType, Modifier, StatId, WellKnownConds};
use serde_json::{json, Value};

use super::enemy_rows::{enemy_rows, tells_apart};
use super::calcs::{at, counts_for, reading_context};
use super::steps::steps;
use super::tables;
use super::Handler;
use crate::outputs::CalcedView;
use crate::{ActorOutputs, ReduxEngine};

pub const METHODS: &[(&str, Handler)] = &[
    ("calc_cell_breakdown", Handler::Overlay(calc_cell_breakdown)),
    ("sidebar_breakdown", Handler::Overlay(sidebar_breakdown)),
    ("stat_breakdown", Handler::Overlay(sidebar_breakdown)),
];

/// Whose numbers PoB explains.
pub(crate) enum Shown {
    Player,
    Minion(Box<(CalcedBase, ActorOutputs)>),
}

impl Shown {
    /// `None` when the engine cannot tell or did not calculate the one that is shown.
    pub(crate) fn of(engine: &ReduxEngine, build: &Build, view: &CalcedView, asks_for_minion: bool) -> Option<Self> {
        let chosen = calcs_show_minion(build);
        if !asks_for_minion && !chosen {
            return Some(Self::Player);
        }
        // A mercenary can have a minion of its own, which PoB can show too.
        if view.base.minion.as_ref().is_some_and(|minion| minion.mercenary && !asks_for_minion) {
            return None;
        }
        match engine.minion_of(view) {
            Some(minion) => Some(Self::Minion(Box::new(minion))),
            None if asks_for_minion => None,
            None => Some(Self::Player),
        }
    }

    pub(crate) fn lists<'a>(&'a self, engine: &'a ReduxEngine, build: &'a Build, view: &'a CalcedView) -> Lists<'a> {
        match self {
            Self::Player => Lists { engine, build, base: &view.base, actor: &view.outputs.player, of_minion: false },
            Self::Minion(minion) => Lists { engine, build, base: &minion.0, actor: &minion.1, of_minion: true },
        }
    }
}

fn calc_cell_breakdown(engine: &ReduxEngine, params: &Value, mut answer: Value) -> Result<Value> {
    let build = engine.current_build()?;
    let build = match calcs_tab(&build) {
        CalcsTab::Own(own) => *own,
        _ => build,
    };
    let view = engine.calcs_view()?;
    let Some(shown) = Shown::of(engine, &build, &view, params["actor"] == "minion") else { return Ok(answer) };
    let lists = shown.lists(engine, &build, &view);
    let grid = engine.calc_grid().ok_or_else(|| Error::Backend("no Calcs tab layout was loaded".into()))?;
    // Section numbers count the skill picker, which the layout file does not list.
    let section = params["section"].as_u64().and_then(|index| grid.sections.get(usize::try_from(index).ok()?.checked_sub(2)?));
    let cell = section
        .and_then(|section| at(&params["sub"], &section.parts))
        .and_then(|part| at(&params["row"], &part.rows))
        .and_then(|row| at(&params["col"], &row.cells));
    if let Some(cell) = cell {
        write_parts(&lists, &mut answer);
        mark_tables(&lists, &mut answer, &cell.sources);
    }
    Ok(answer)
}

fn sidebar_breakdown(engine: &ReduxEngine, params: &Value, mut answer: Value) -> Result<Value> {
    let build = engine.current_build()?;
    let view = engine.sidebar_view()?;
    let Some(shown) = Shown::of(engine, &build, &view, params["actor"] == "minion" || answer["actor"] == "minion") else { return Ok(answer) };
    let lists = shown.lists(engine, &build, &view);
    write_parts(&lists, &mut answer);
    let grid = engine.calc_grid().ok_or_else(|| Error::Backend("no Calcs tab layout was loaded".into()))?;
    let cells = grid.sections.iter().flat_map(|section| &section.parts).flat_map(|part| &part.rows).flat_map(|row| &row.cells);
    let sources: Vec<CalcSource> = cells.flat_map(|cell| &cell.sources).cloned().collect();
    mark_tables(&lists, &mut answer, &sources);
    Ok(answer)
}

#[cfg(test)]
pub(crate) fn shown_steps(engine: &ReduxEngine, key: &str) -> Option<Vec<String>> {
    let view = engine.sidebar_view().unwrap();
    steps(&Lists { engine, build: &engine.current_build().unwrap(), base: &view.base, actor: &view.outputs.player, of_minion: false }, key)
}

#[cfg(test)]
pub(crate) fn shown_table(engine: &ReduxEngine, key: &str) -> Option<Vec<Value>> {
    let view = engine.sidebar_view().unwrap();
    tables::rows(&Lists { engine, build: &engine.current_build().unwrap(), base: &view.base, actor: &view.outputs.player, of_minion: false }, key)
}

fn is_modifier_table(section: &Value) -> bool {
    section["type"] == "table" && section["cols"][0]["key"] == "displayValue"
}

/// The parts that explain one number: its lines, its table and its circle.
pub(crate) fn parts(lists: &Lists, key: &str) -> (Option<Vec<String>>, Option<Vec<Value>>, Option<f64>) {
    (steps(lists, key), tables::rows(lists, key), tables::radius(lists, key))
}

/// PoB says for each part which number it explains.
fn write_parts(lists: &Lists, answer: &mut Value) {
    for section in answer["sections"].as_array_mut().into_iter().flatten().filter(|section| !is_modifier_table(section)) {
        let Some(key) = section["breakdown"].as_str() else { continue };
        let (field, value) = match section["type"].as_str() {
            Some("text") => ("lines", steps(lists, key).map(|lines| json!(lines))),
            Some("table") => ("rows", tables::rows(lists, key).map(|rows| json!(rows))),
            Some("radius") => ("radius", tables::radius(lists, key).map(|radius| json!(radius))),
            _ => continue,
        };
        if let Some(value) = value {
            section[field] = value;
            section["native"] = json!(true);
        }
    }
}

/// A list counts as native when the engine finds the same modifiers from the same places, and no others.
fn mark_tables(lists: &Lists, answer: &mut Value, sources: &[CalcSource]) {
    let sources: Vec<&CalcSource> = sources.iter().filter(|source| !source.mod_names.is_empty()).collect();
    let named = |source: &CalcSource| {
        if source.enemy {
            return source.mod_names.len() > 1 && tells_apart(lists, &source.mod_names);
        }
        source.mod_names.len() > 1 && source.mod_names.iter().all(|name| lists.engine.stats_named(name).len() < 2)
    };
    let mut known: Vec<Option<Vec<Row>>> = Vec::new();
    for table in answer["sections"].as_array_mut().into_iter().flatten().filter(|section| is_modifier_table(section)) {
        let typed = table["cols"][0]["right"] == true;
        let Some(shown) = shown_rows(table) else { continue };
        let found = sources.iter().enumerate().any(|(at, source)| {
            if source.mod_type.is_some() != typed {
                return false;
            }
            while known.len() <= at {
                known.push(lists.rows(sources[known.len()]));
            }
            known[at].as_deref().is_some_and(|rows| same_rows(rows, &shown, named(source)))
        });
        if found {
            table["native"] = json!(true);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Tree(u32),
    Item(u32),
    Skill,
    Other,
}

pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) ty: ModType,
    pub(crate) value: f64,
    pub(crate) source: u32,
    pub(crate) own: Option<Box<Modifier>>,
    /// What PoB calls the source of a modifier that no item, passive or skill gives.
    pub(crate) cause: Option<&'static str>,
}

struct ShownRow {
    name: Option<String>,
    text: String,
    origin: Origin,
}

/// `None` when a row names no place the engine can check.
fn shown_rows(table: &Value) -> Option<Vec<ShownRow>> {
    let mut rows = Vec::new();
    for (at, row) in table["rows"].as_array()?.iter().enumerate() {
        let link = table["links"].as_array().into_iter().flatten().find(|link| link["row"] == at && link["col"] == "sourceName");
        let id = |key: &str| link.and_then(|link| link[key].as_u64()).and_then(|id| u32::try_from(id).ok());
        let origin = match row["source"].as_str()? {
            "Tree" => Origin::Tree(id("nodeId")?),
            "Item" => Origin::Item(id("itemId")?),
            "Skill" => Origin::Skill,
            _ => Origin::Other,
        };
        rows.push(ShownRow { name: row["name"].as_str().map(str::to_string), text: row["displayValue"].as_str()?.to_string(), origin });
    }
    Some(rows)
}

/// The engine numbers passives and jewels it reads a second time from these starts, and the ranges overlap.
const PASSIVE_STARTS: [u32; 3] = [200_000, 205_000, 210_000];
pub(crate) const JEWEL_START: u32 = 270_000;

fn leads_to(source: u32, origin: Origin) -> bool {
    match (source, origin) {
        (1..100_000, _) => origin == Origin::Tree(source),
        (100_000..200_000, _) => origin == Origin::Item(source % 50_000),
        (200_000..300_000, Origin::Tree(node)) => PASSIVE_STARTS.iter().any(|start| start + node == source),
        (200_000..300_000, Origin::Item(item)) => JEWEL_START + item == source,
        (200_000..300_000, _) => false,
        (300_000..450_000 | 500_000..550_000, _) => origin == Origin::Skill,
        _ => origin == Origin::Other,
    }
}

pub(crate) fn is_item(source: u32) -> bool {
    (100_000..200_000).contains(&source)
}

pub(crate) fn is_skill(source: u32) -> bool {
    (300_000..450_000).contains(&source)
}

pub(crate) fn is_passive(source: u32) -> bool {
    (1..100_000).contains(&source) || (200_000..300_000).contains(&source)
}

pub(crate) struct Lists<'a> {
    pub(crate) engine: &'a ReduxEngine,
    pub(crate) build: &'a Build,
    pub(crate) base: &'a CalcedBase,
    pub(crate) actor: &'a ActorOutputs,
    pub(crate) of_minion: bool,
}

/// How PoB looks up modifiers for damage over time.
fn over_time(hit: &EvalContext, cfg: &str, skill: &SkillInput) -> Option<EvalContext> {
    let weapons = ModFlags::from_bits_truncate(0x000F_7FFF_0000) | ModFlags::WEAPON;
    let mut own = hit.clone();
    own.keyword_flags.remove(KeywordFlags::HIT);
    let ailment = match cfg.trim_start_matches("OH") {
        "bleed" => Some(KeywordFlags::BLEED | KeywordFlags::PHYSICAL_DOT),
        "poison" => Some(KeywordFlags::POISON | KeywordFlags::CHAOS_DOT),
        "ignite" => Some(KeywordFlags::IGNITE | KeywordFlags::FIRE_DOT),
        _ => None,
    };
    if let Some(kind) = ailment {
        let in_melee = if hit.flags.contains(ModFlags::MELEE) { ModFlags::MELEE_HIT } else { ModFlags::empty() };
        own.flags = (hit.flags & weapons) | in_melee | ModFlags::DOT | ModFlags::AILMENT;
        own.keyword_flags |= kind | KeywordFlags::AILMENT;
        own.set_condition(WellKnownConds::new().crit_cond, true);
        return Some(own);
    }
    own.keyword_flags |= match cfg {
        "dot" => KeywordFlags::empty(),
        "dotPhysical" => KeywordFlags::PHYSICAL_DOT,
        "dotLightning" => KeywordFlags::LIGHTNING_DOT,
        "dotCold" => KeywordFlags::COLD_DOT,
        "dotFire" => KeywordFlags::FIRE_DOT,
        "dotChaos" | "decay" => KeywordFlags::CHAOS_DOT,
        _ => return None,
    };
    own.flags = if cfg == "decay" { ModFlags::DOT } else { hit.flags | ModFlags::DOT };
    let applies = [
        (ModFlags::AREA, skill.dot_is_area),
        (ModFlags::PROJECTILE, skill.dot_is_projectile),
        (ModFlags::SPELL, skill.spell_damage_applies_to_dot),
        (ModFlags::ATTACK, false),
        (ModFlags::HIT, false),
    ];
    for (flag, _) in applies.into_iter().filter(|(_, applies)| !applies) {
        own.flags.remove(flag);
    }
    Some(own)
}

impl Lists<'_> {
    pub(crate) fn increased(&self, stat: StatId) -> f64 {
        let Some(context) = reading_context(self.actor, false) else { return 0.0 };
        let mut total = 0.0;
        self.base.mod_db.overlay(&[]).each_modifier(stat, ModType::Inc, context, |_, value| total += value);
        total
    }

    /// `None` when the engine does not read one of the modifiers.
    pub(crate) fn rows(&self, source: &CalcSource) -> Option<Vec<Row>> {
        if source.actor.as_deref().is_some_and(|actor| actor != "player" || self.of_minion) {
            return None;
        }
        let of_skill = source.cfg.is_some();
        let types: &[ModType] = match source.mod_type.as_deref() {
            Some("BASE") => &[ModType::Base],
            Some("INC") => &[ModType::Inc],
            Some("MORE") => &[ModType::More],
            None => &[ModType::Base, ModType::Inc, ModType::More, ModType::Flag, ModType::Override],
            Some(_) => return None,
        };
        let cfg = source.cfg.as_deref().unwrap_or_default();
        let (context, bonuses) = if cfg == "weapon2" || cfg.starts_with("OH") {
            (self.actor.off_hand_context.as_ref()?, &self.actor.off_hand_inherent)
        } else {
            (reading_context(self.actor, of_skill)?, &self.actor.inherent)
        };
        let over_time = if matches!(cfg, "" | "skill" | "weapon1" | "weapon2") { None } else { Some(over_time(context, cfg, &self.base.skill)?) };
        let context = over_time.as_ref().unwrap_or(context);
        if source.enemy {
            return Some(enemy_rows(self, &source.mod_names, types, context));
        }
        // A name the engine does not read adds no row, so a list that needs it does not match.
        let stats: Vec<Vec<StatId>> = source.mod_names.iter().map(|name| self.engine.stats_named(name)).collect();
        // "ElementalResist" is stored under each element, where "FireResist" finds it too.
        let own = |stat: &StatId| stats.iter().any(|named| named[..] == [*stat]);
        let mut read: Vec<(&String, StatId)> = Vec::new();
        for (name, stats) in source.mod_names.iter().zip(&stats) {
            let [stat, ref others @ ..] = stats[..] else { continue };
            if (others.is_empty() || !stats.iter().any(own)) && !read.iter().any(|&(_, seen)| seen == stat) {
                read.push((name, stat));
            }
        }
        let store = self.base.mod_db.overlay(&[]);
        let mut rows = self.gem_rows(source, types);
        for (name, stat) in read {
            for &ty in types {
                store.each_modifier(stat, ty, context, |own, value| {
                    let from = own.source_id;
                    if value != 0.0 && counts_for(name, from) && (of_skill || !SKILL_SOURCES.contains(&from)) {
                        rows.push(Row { name: name.clone(), ty, value, source: from, own: Some(Box::new(own.clone())), cause: None });
                    }
                });
                let mut add = |value: f64, cause: &'static str| rows.push(Row { name: name.clone(), ty, value, source: 0, own: None, cause: Some(cause) });
                let mut has_inherent = false;
                // A bonus of hits is not told apart from one of damage over time.
                for bonus in bonuses.iter().filter(|_| over_time.is_none()) {
                    if bonus.stat == stat && bonus.ty == ty && (of_skill || bonus.scope == BonusScope::Character) {
                        has_inherent = true;
                        add(bonus.value, bonus.source);
                    }
                }
                if ty == ModType::Base {
                    let start = if has_inherent { None } else { self.starting_value(name) };
                    let causes = ["Base", if name == "Accuracy" { "Dexterity" } else { "Base" }];
                    let level = self.added_by_level(name).into_iter().flatten().zip(causes);
                    start.map(|value| (value, "Base")).into_iter().chain(level).filter(|(value, _)| *value != 0.0).for_each(|(value, cause)| add(value, cause));
                }
            }
        }
        match source.mod_source.as_deref() {
            None => {}
            Some("Tree") => rows.retain(|row| is_passive(row.source)),
            Some("Item") => rows.retain(|row| is_item(row.source)),
            Some(_) => return None,
        }
        Some(rows)
    }

    /// What the gem itself gives to its level and its quality.
    fn gem_rows(&self, source: &CalcSource, types: &[ModType]) -> Vec<Row> {
        let skill = &self.base.skill;
        let quality = if self.base.game == Game::Poe1 { "Max Quality" } else { "Gem Quality" };
        let own = [
            ("GemLevel", skill.gem_level_parts.own, "Max Level"),
            ("GemQuality", skill.gem_quality_parts.own, quality),
            ("GemCorruptionLevel", skill.gem_level_parts.corruption, "Corruption"),
        ];
        let asked = |name: &str| types.contains(&ModType::Base) && source.mod_names.iter().any(|own| own == name);
        own.into_iter().filter(|(name, value, _)| *value != 0.0 && asked(name)).map(|(name, value, cause)| {
            Row { name: name.into(), ty: ModType::Base, value, source: 0, own: None, cause: Some(cause) }
        }).collect()
    }

    fn of_character(&self, name: &str, ty: ModType) -> Option<Vec<Row>> {
        if self.engine.stats_named(name).len() != 1 {
            return None;
        }
        let source = CalcSource { mod_names: vec![name.to_string()], ..CalcSource::default() };
        let mut rows = self.rows(&source)?;
        rows.retain(|row| row.ty == ty);
        Some(rows)
    }

    pub(super) fn sum(&self, name: &str, ty: ModType) -> Option<f64> {
        Some(self.of_character(name, ty)?.iter().map(|row| row.value).sum())
    }

    pub(super) fn more(&self, name: &str) -> Option<f64> {
        let product: f64 = self.of_character(name, ModType::More)?.iter().map(|row| 1.0 + row.value / 100.0).product();
        Some((product * 100.0 + 0.5).floor() / 100.0)
    }

    pub(super) fn flag(&self, name: &str) -> bool {
        self.of_character(name, ModType::Flag).is_some_and(|rows| !rows.is_empty())
    }

    /// The base amounts from passives, items and skills.
    pub(super) fn base_by_source(&self, name: &str) -> Option<[f64; 3]> {
        let rows = self.of_character(name, ModType::Base)?;
        let from = |wanted: fn(u32) -> bool| rows.iter().filter(|row| wanted(row.source)).map(|row| row.value).sum();
        Some([from(is_passive), from(is_item), from(is_skill)])
    }

    pub(super) fn configured_choice(&self, input: &str) -> Option<String> {
        match self.chosen(input)? {
            redux_core::ConfigValue::String(choice) => Some(choice),
            _ => None,
        }
    }

    pub(super) fn is_checked(&self, input: &str) -> bool {
        self.chosen(input).is_some_and(|value| matches!(value, redux_core::ConfigValue::Bool(true)))
    }

    pub(super) fn configured_number(&self, input: &str) -> f64 {
        match self.chosen(input) {
            Some(redux_core::ConfigValue::Number(value)) => value,
            _ => 0.0,
        }
    }

    fn chosen(&self, input: &str) -> Option<redux_core::ConfigValue> {
        let build = self.engine.current_build().ok()?;
        let config = build.active_config_set_ref()?;
        config.inputs.get(input).or_else(|| config.placeholders.get(input)).cloned()
    }

    pub(super) fn is_configured(&self, input: &str) -> bool {
        self.engine.current_build().is_ok_and(|build| build.active_config_set_ref().is_some_and(|set| set.inputs.contains_key(input)))
    }

    /// What the campaign takes away, and what levels and dexterity give.
    fn added_by_level(&self, name: &str) -> Option<[f64; 2]> {
        if self.of_minion {
            return None;
        }
        let base = self.base;
        let accuracy = if base.game == Game::Poe2 { 6.0 } else { 2.0 };
        match name {
            "FireResist" | "ColdResist" | "LightningResist" => Some([base.resist_penalty, 0.0]),
            "ChaosResist" => Some([base.chaos_resist_penalty, 0.0]),
            "Accuracy" => Some([accuracy * (f64::from(base.level) - 1.0), accuracy * self.actor.get("Dex")?]),
            _ => None,
        }
    }

    /// What every character has before any item or passive.
    fn starting_value(&self, name: &str) -> Option<f64> {
        let poe2 = self.base.game == Game::Poe2;
        let of_game = |poe1: f64, in_poe2: f64| Some(if poe2 { in_poe2 } else { poe1 });
        match name {
            "Str" => Some(self.base.base_str),
            "Dex" => Some(self.base.base_dex),
            "Int" => Some(self.base.base_int),
            "ManaRegen" => Some(self.actor.get("Mana")? * if poe2 { 0.04 } else { 0.0175 }),
            "FireResistMax" | "ColdResistMax" | "LightningResistMax" | "ChaosResistMax" | "SpellDodgeChanceMax" => Some(75.0),
            "TotemFireResistMax" | "TotemColdResistMax" | "TotemLightningResistMax" | "TotemChaosResistMax" => Some(75.0),
            "TotemFireResist" | "TotemColdResist" | "TotemLightningResist" => Some(40.0),
            "TotemChaosResist" => Some(20.0),
            "PowerChargesMax" | "FrenzyChargesMax" | "EnduranceChargesMax" | "ActiveBrandLimit" => Some(3.0),
            "CritMultiplier" => of_game(50.0, 100.0),
            "ChargeDuration" => of_game(10.0, 15.0),
            "MaximumRage" => of_game(30.0, 30.0),
            "EnemyCurseLimit" | "ProjectileCount" | "MineThrowCount" | "TrapThrowCount" | "BleedStacksMax" => Some(1.0),
            "EnemyMarkLimit" | "IgniteStacksMax" | "PoisonStacksMax" if poe2 => Some(1.0),
            "WardRegenPercent" if poe2 => Some(5.0),
            "AilmentThreshold" if poe2 => Some(self.actor.get("Life")? * 0.5),
            "TinctureLimit" if !poe2 => Some(1.0),
            "WeaponSwapSpeed" if poe2 => Some(250.0),
            "PresenceRadius" if poe2 => Some(40.0),
            "SurroundedRadius" if poe2 => Some(30.0),
            "MaximumDarkness" if poe2 => Some(30.0),
            "BlockChanceMax" | "SpellBlockChanceMax" if !poe2 => Some(75.0),
            _ => None,
        }
    }
}

fn same_rows(rows: &[Row], shown: &[ShownRow], named: bool) -> bool {
    if rows.len() != shown.len() {
        return false;
    }
    let mut left: Vec<&Row> = rows.iter().collect();
    shown.iter().all(|shown| {
        let same = |row: &&Row| {
            leads_to(row.source, shown.origin)
                && reads_as(row, &shown.text)
                && (!named || shown.name.as_deref().is_none_or(|name| same_letters(name, &row.name)))
        };
        left.iter().position(same).map(|at| left.swap_remove(at)).is_some()
    })
}

/// PoB puts spaces in a modifier's name.
fn same_letters(spaced: &str, name: &str) -> bool {
    spaced.chars().filter(|c| *c != ' ').eq(name.chars())
}

fn reads_as(row: &Row, text: &str) -> bool {
    let (number, sign) = match row.ty {
        ModType::Flag => return text == "True",
        ModType::Base => (text.trim_end_matches(" base"), 1.0),
        ModType::Override => (text.trim_start_matches("Override: "), 1.0),
        _ => match text.split_once("% ") {
            Some((number, "reduced" | "less")) => (number, -1.0),
            Some((number, _)) => (number, 1.0),
            None => (text, 1.0),
        },
    };
    let hundredths = |value: f64| (value * 100.0 + 0.5).floor();
    number.trim_start_matches('+').parse::<f64>().is_ok_and(|shown| hundredths(shown * sign) == hundredths(row.value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ty: ModType, value: f64, source: u32) -> Row {
        Row { name: "CritChance".into(), ty, value, source, own: None, cause: None }
    }

    #[test]
    fn reads_every_way_pob_writes_a_value() {
        let own = 0;
        assert!(reads_as(&row(ModType::Inc, 12.346, own), "12.35"));
        assert!(reads_as(&row(ModType::Inc, -20.0, own), "20% reduced"));
        assert!(reads_as(&row(ModType::More, 15.0, own), "15% more"));
        assert!(reads_as(&row(ModType::Base, 5.0, own), "+5 base"));
        assert!(reads_as(&row(ModType::Flag, 1.0, own), "True"));
        assert!(!reads_as(&row(ModType::Inc, 20.0, own), "20% reduced"));
    }

    #[test]
    fn a_list_needs_the_same_modifiers_from_the_same_places() {
        let shown = |origin| ShownRow { name: Some("Crit Chance".into()), text: "10".into(), origin };
        let rows = [row(ModType::Inc, 10.0, 7), row(ModType::Inc, 10.0, 100_003)];
        assert!(same_rows(&rows, &[shown(Origin::Item(3)), shown(Origin::Tree(7))], true));
        assert!(!same_rows(&rows, &[shown(Origin::Item(3)), shown(Origin::Item(3))], true));
        assert!(!same_rows(&rows, &[shown(Origin::Item(3))], true));
    }

    #[test]
    fn source_numbers_lead_back_to_the_item_or_passive() {
        assert!(leads_to(55_743, Origin::Tree(55_743)));
        assert!(leads_to(265_743, Origin::Tree(55_743)));
        assert!(leads_to(270_012, Origin::Item(12)));
        assert!(leads_to(100_026, Origin::Item(26)));
        assert!(leads_to(150_004, Origin::Item(4)));
        assert!(leads_to(410_001, Origin::Skill));
        assert!(leads_to(0, Origin::Other));
        assert!(!leads_to(55_743, Origin::Item(26)));
        assert!(!leads_to(270_012, Origin::Tree(12)));
    }
}
