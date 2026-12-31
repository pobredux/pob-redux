use redux_calc::CalcedBase;
use redux_core::{Build, Error, Result};
use redux_data::{CalcPart, CalcSource};
use redux_mods::store::{SHIELD_FROM_DEFENCES, SKILL_SOURCES};
use redux_mods::{BonusScope, EvalContext, InherentBonus, ModType, NoopBreakdown, StatId};
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

use super::breakdown::{is_passive, Lists};
use super::number_text::{rounded, Separators, SEPARATORS};
use super::Handler;
use crate::derived::FLASK_SOURCES;
use crate::outputs::CalcedView;
use crate::{ActorOutputs, ReduxEngine};

pub const METHODS: &[(&str, Handler)] = &[("calc_sections", Handler::Overlay(calc_sections))];

/// A flask's own charge gain is stored with the character's, and PoB keeps it on the flask.
pub(super) fn counts_for(name: &str, source: u32) -> bool {
    let of_flask = ["FlaskChargesGenerated", "FlaskChargesGained", "FlaskChargesUsed", "TinctureManaBurnRate", "TinctureCooldownRecovery"];
    !(FLASK_SOURCES.contains(&source) && of_flask.iter().any(|own| name.ends_with(own)))
}

/// Modifiers that only this tab shows.
pub(crate) const SHOWN: &[&str] = &[
    "ArmourTotal",
    "BlindChance",
    "CharmChargesGained",
    "CharmChargesGenerated",
    "CharmChargesUsed",
    "CharmDuration",
    "CharmEffect",
    "DazeChance",
    "DazeMagnitude",
    "EvasionTotal",
    "FlaskChanceNotConsumeCharges",
    "FlaskChargesGained",
    "FlaskChargesUsed",
    "HinderChance",
    "LifeFlaskChargesGained",
    "LifeFlaskChargesUsed",
    "LootRarity",
    "MaimChance",
    "ManaFlaskChargesGained",
    "ManaFlaskChargesUsed",
    "TinctureCooldownRecovery",
    "TinctureLimit",
    "TinctureManaBurnRate",
];

fn calc_sections(engine: &ReduxEngine, params: &Value, mut answer: Value) -> Result<Value> {
    let grid = engine.calc_grid().ok_or_else(|| Error::Backend("no Calcs tab layout was loaded".into()))?;
    let view = engine.calcs_view()?;
    let is_minion = params["actor"] == "minion";
    let Some(actor) = (if is_minion { view.outputs.minion.as_ref() } else { Some(&view.outputs.player) }) else { return Ok(answer) };
    let build = engine.current_build()?;
    let lists = (!is_minion).then(|| Lists { engine, build: &build, base: &view.base, actor, of_minion: false });
    let numbers = Numbers { engine, actor, base: (!is_minion).then_some(&view.base), lists };
    let mut cells = Vec::new();
    for section in answer["sections"].as_array_mut().into_iter().flatten() {
        let Some(known) = grid.sections.iter().find(|known| section["id"] == known.id.as_str()) else { continue };
        for part in section["subSections"].as_array_mut().into_iter().flatten() {
            if let Some(known) = at(&part["index"], &known.parts) {
                numbers.find_cells(part, known, &mut cells);
            }
        }
    }
    write_cells(cells);
    Ok(answer)
}

/// Lua counts from 1.
pub(super) fn at<'a, T>(index: &Value, list: &'a [T]) -> Option<&'a T> {
    list.get(usize::try_from(index.as_u64()?).ok()?.checked_sub(1)?)
}

/// The settled state of the character, with or without what the main skill adds to a check.
pub(super) fn reading_context(actor: &ActorOutputs, of_skill: bool) -> Option<&EvalContext> {
    if of_skill { actor.context.as_ref() } else { actor.character_context.as_ref() }
}

fn is_added(name: &str) -> bool {
    name.ends_with("Min") || name.ends_with("Max")
}

struct Cell<'a> {
    shown: &'a mut Value,
    field: &'static str,
    pieces: Vec<Piece>,
}

#[derive(Debug, PartialEq)]
enum Piece {
    Text(String),
    Number(f64, i32),
    /// Keeps the decimal of a whole number.
    Tenths(f64),
}

struct Numbers<'a> {
    engine: &'a ReduxEngine,
    actor: &'a ActorOutputs,
    base: Option<&'a CalcedBase>,
    lists: Option<Lists<'a>>,
}

/// The texts of the Calcs tab for one actor.
pub(crate) struct CellTexts<'a> {
    numbers: Numbers<'a>,
    /// A number that has another source than the calculation.
    other: &'a dyn Fn(&str) -> Option<f64>,
    words: &'a FxHashMap<&'static str, String>,
    /// PoB puts the hits of a shield under the off hand, and the engine under the main hand.
    hits_with_shield: bool,
}

impl<'a> CellTexts<'a> {
    pub(crate) fn new(engine: &'a ReduxEngine, build: &'a Build, view: &'a CalcedView, is_minion: bool, hits_with_shield: bool, other: &'a dyn Fn(&str) -> Option<f64>, words: &'a FxHashMap<&'static str, String>) -> Option<Self> {
        let actor = if is_minion { view.outputs.minion.as_ref()? } else { &view.outputs.player };
        let lists = (!is_minion).then(|| Lists { engine, build, base: &view.base, actor, of_minion: false });
        Some(Self { numbers: Numbers { engine, actor, base: (!is_minion).then_some(&view.base), lists }, other, words, hits_with_shield })
    }

    pub(crate) fn number(&self, name: &str) -> Option<f64> {
        self.numbers.actor.get(name).or_else(|| (self.other)(name))
    }

    pub(crate) fn text(&self, format: &str, sources: &[CalcSource]) -> String {
        let mut out = String::new();
        let mut rest = format;
        while let Some((before, after)) = rest.split_once('{') {
            let Some((reference, after)) = after.split_once('}') else { break };
            let reference = &if self.hits_with_shield { reference.replace("OffHand.", "MainHand.") } else { reference.to_string() };
            out += before;
            let known = self.numbers.pieces(&format!("{{{reference}}}"), sources).and_then(|pieces| written(&pieces, SEPARATORS[0]));
            out += &known.unwrap_or_else(|| self.other_text(reference));
            rest = after;
        }
        out + rest
    }

    fn other_text(&self, reference: &str) -> String {
        let number = |name: &str| (self.other)(name).or_else(|| self.numbers.actor.get(name));
        if let Some(words) = reference.strip_prefix("output:").and_then(|name| self.words.get(name)) {
            return words.clone();
        }
        match reference.split_once(":output:") {
            Some((decimals, name)) => rounded(number(name).unwrap_or(0.0), decimals.parse().unwrap_or(0), SEPARATORS[0]).unwrap_or_default(),
            None => match reference.strip_prefix("output:") {
                Some(name) => number(name).map(|own| own.to_string()).unwrap_or_default(),
                None => "0".into(),
            },
        }
    }
}

impl Numbers<'_> {
    fn find_cells<'v>(&self, part: &'v mut Value, known: &CalcPart, cells: &mut Vec<Cell<'v>>) {
        let Some(part) = part.as_object_mut() else { return };
        for (field, value) in part.iter_mut() {
            if field == "extra" && value.is_string() {
                if let Some(pieces) = known.extra.as_deref().and_then(|format| self.pieces(format, &[])) {
                    cells.push(Cell { shown: value, field: "", pieces });
                }
            } else if field == "rows" {
                for row in value.as_array_mut().into_iter().flatten() {
                    let Some(known) = at(&row["index"], &known.rows) else { continue };
                    for cell in row["cells"].as_array_mut().into_iter().flatten() {
                        let Some(known) = at(&cell["index"], &known.cells) else { continue };
                        if let Some(pieces) = known.format.as_deref().and_then(|format| self.pieces(format, &known.sources)) {
                            cells.push(Cell { shown: cell, field: "text", pieces });
                        }
                    }
                }
            }
        }
    }

    /// `None` when the text has no number, or a number the engine cannot stand behind.
    fn pieces(&self, format: &str, sources: &[CalcSource]) -> Option<Vec<Piece>> {
        let mut pieces = Vec::new();
        let mut rest = format;
        while let Some((before, after)) = rest.split_once('{') {
            let (reference, after) = after.split_once('}')?;
            if reference == "output:DisplayDamage" {
                let (value, unit) = self.display_damage()?;
                pieces.extend([Piece::Text(before.to_string()), Piece::Tenths(value), Piece::Text(unit.to_string())]);
                rest = after;
                continue;
            }
            let (decimals, kind, name) = match reference.split(':').collect::<Vec<_>>()[..] {
                [decimals, kind, name] => (decimals, kind, name.to_string()),
                [decimals, "output", first, second] => (decimals, "output", format!("{first}:{second}")),
                _ => return None,
            };
            let value = match kind {
                "output" => self.actor.get(&name)?,
                "mod" => self.modifiers(&name, sources)?,
                _ => return None,
            };
            pieces.push(Piece::Text(before.to_string()));
            pieces.push(Piece::Number(value, decimals.parse().ok()?));
            rest = after;
        }
        if pieces.is_empty() {
            return None;
        }
        pieces.push(Piece::Text(rest.to_string()));
        Some(pieces)
    }

    fn display_damage(&self) -> Option<(f64, &'static str)> {
        let skill = &self.base?.skill;
        if !skill.show_average {
            return Some((self.actor.get("TotalDPS")?, " DPS"));
        }
        (!skill.ancestors_copy).then_some((self.actor.get("AverageDamage")?, " average damage"))
    }

    fn modifiers(&self, list: &str, sources: &[CalcSource]) -> Option<f64> {
        let base = self.base?;
        let picked = list
            .split(',')
            .map(|number| sources.get(number.parse::<usize>().ok()?.checked_sub(1)?))
            .collect::<Option<Vec<_>>>()?;
        let is_more = picked.first()?.mod_type.as_deref() == Some("MORE");
        let mut total = if is_more { 1.0 } else { 0.0 };
        for source in picked {
            let value = self.recorded_total(source).or_else(|| self.modifier_total(base, source)).or_else(|| self.listed_total(source))?;
            if is_more {
                total *= value;
            } else {
                total += value;
            }
        }
        Some(if is_more { (total - 1.0) * 100.0 } else { total })
    }

    /// The calculation adds its own bonuses to damage over time, and keeps the totals.
    fn recorded_total(&self, source: &CalcSource) -> Option<f64> {
        if source.enemy || source.mod_names.first()? != "Damage" {
            return None;
        }
        let [increased, more] = match source.cfg.as_deref()? {
            "dot" => ["StepDotIncreased", "StepDotMore"],
            "ignite" => ["StepIgniteIncreased", "StepIgniteMore"],
            "bleed" => ["StepBleedIncreased", "StepBleedMore"],
            "poison" => ["StepPoisonIncreased", "StepPoisonMore"],
            "decay" => ["StepDecayIncreased", "StepDecayMore"],
            _ => return None,
        };
        match source.mod_type.as_deref()? {
            "INC" => self.actor.get(increased),
            "MORE" => self.actor.get(more),
            _ => None,
        }
    }

    /// The total of the modifiers that the list under the cell shows.
    fn listed_total(&self, source: &CalcSource) -> Option<f64> {
        let is_unread = |name: &String| !source.enemy && self.engine.stats_named(name).is_empty();
        if source.mod_names.iter().any(is_unread) {
            return None;
        }
        let lists = self.lists.as_ref()?;
        if source.cfg.is_some() && !source.enemy && source.mod_names.iter().any(|name| is_added(name)) {
            return self.added_total(lists.base, source);
        }
        let rows = lists.rows(source)?;
        if source.mod_type.as_deref() != Some("MORE") {
            let own: f64 = rows.iter().map(|row| row.value).sum();
            return Some(own + self.unlisted(lists.base, source)?);
        }
        let bonuses = if source.cfg.as_deref() == Some("weapon2") { &self.actor.off_hand_inherent } else { &self.actor.inherent };
        let mut products: Vec<((&str, bool, bool), f64)> = Vec::new();
        for row in &rows {
            let from_skill = |bonus: &InherentBonus| bonus.scope == BonusScope::Skill && bonus.ty == ModType::More && bonus.value == row.value;
            let during_calc = row.source == 0 && bonuses.iter().any(from_skill);
            let one_list = lists.base.mod_db.single_skill_list;
            let place = (row.name.as_str(), SKILL_SOURCES.contains(&row.source) || during_calc && one_list, during_calc && !one_list);
            let factor = (1.0 + row.value / 100.0).max(0.0);
            let factor = if row.source == 0 { (factor * 1e9).round() / 1e9 } else { factor };
            match products.iter_mut().find(|(seen, _)| *seen == place) {
                Some((_, product)) => *product *= factor,
                None => products.push((place, factor)),
            }
        }
        let total: f64 = products.iter().map(|(_, product)| (product * 100.0 + 0.5).floor() / 100.0).product();
        Some(total)
    }

    fn added_total(&self, base: &CalcedBase, source: &CalcSource) -> Option<f64> {
        let mut context = reading_context(self.actor, true)?.clone();
        // PoB looks these up before it picks a hand.
        for hand in ["MainHandAttack", "OffHandAttack"] {
            if let Some(hand) = self.engine.condition_named(hand) {
                context.set_condition(hand, false);
            }
        }
        let store = base.mod_db.overlay(&[]);
        let kinds = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
        let (as_lightning, as_cold) = (base.stats.added_damage_as_lightning, base.stats.added_damage_as_cold);
        let gathers = |flag: StatId| store.flag(flag, &context);
        let gathered = if gathers(as_lightning) { Some("Lightning") } else { gathers(as_cold).then_some("Cold") };
        let mut names = source.mod_names.clone();
        if let (Some(into), [name]) = (gathered, &source.mod_names[..]) {
            let end = &name[name.len() - 3..];
            if base.skill.skill_id.starts_with("ElementalHit") {
                let stats_of = |name: &str| self.engine.stats_named(name).first().copied();
                let types = kinds.iter().map(|kind| stats_of(&format!("{kind}{end}"))).collect::<Option<Vec<_>>>()?;
                return Some(store.gathered_added(stats_of(name)?, &types, name.starts_with(into), true, &context));
            }
            names = if name.starts_with(into) { kinds.map(|kind| format!("{kind}{end}")).to_vec() } else { Vec::new() };
        }
        let mut total = 0.0;
        for name in &names {
            let [stat] = self.engine.stats_named(name)[..] else { return None };
            total += store.sum(ModType::Base, stat, &context, &mut NoopBreakdown);
            let end = usize::from(name.ends_with("Max"));
            if let Some(kind) = kinds.iter().position(|kind| name.strip_prefix(kind).is_some_and(|rest| rest.len() == 3)) {
                let of_energy_blade = (kind == 1).then_some(["StepBladeMin", "StepBladeMax"][end]).and_then(|name| self.actor.get(name));
                total += of_energy_blade.unwrap_or(base.skill.blade_added[kind][end]);
                if kind == 4 {
                    total += self.actor.get("StepSacrificedLife").unwrap_or(0.0);
                }
                if kind == 0 {
                    total += self.actor.get(["StepWeaponPhysicalMin", "StepWeaponPhysicalMax"][end]).unwrap_or(0.0);
                }
            }
        }
        Some(total)
    }

    /// What a list leaves out or counts too often.
    fn unlisted(&self, base: &CalcedBase, source: &CalcSource) -> Option<f64> {
        let [name, others @ ..] = &source.mod_names[..] else { return Some(0.0) };
        match (source.mod_source.as_deref(), name.as_str()) {
            (Some("Item"), "Spirit") => {
                let (store, s) = (base.mod_db.overlay(&[]), &base.stats);
                let context = reading_context(self.actor, false)?;
                if !store.flag(s.no_gear_spirit, context) {
                    return Some(base.gear_spirit);
                }
                let mut worn = 0.0;
                store.for_each_matching(s.spirit, ModType::Base, context, |value, from| {
                    if (100_000..150_000).contains(&from) {
                        worn += value;
                    }
                });
                Some(-worn)
            }
            _ if source.cfg.as_deref().is_some_and(|cfg| cfg.starts_with("dot")) && !source.enemy => {
                let names = &source.mod_names;
                let own = self.actor.inherent.iter().filter(|bonus| {
                    bonus.stat == base.stats.elemental_damage && names.iter().any(|name| name == "ElementalDamage") && bonus.ty == ModType::Inc
                });
                Some(own.map(|bonus| bonus.value).sum())
            }
            (Some("Tree"), name @ ("Armour" | "Evasion" | "EnergyShield" | "Ward")) => {
                let context = reading_context(self.actor, false)?;
                let (store, s) = (base.mod_db.overlay(&[]), &base.stats);
                let of_passives = |stat: StatId, ty: ModType| {
                    let mut total = 0.0;
                    store.for_each_matching(stat, ty, context, |value, from| {
                        if is_passive(from) {
                            total += value;
                        }
                    });
                    total
                };
                let shared = match name {
                    // The engine keeps "Global Defences" with these too.
                    "Armour" | "Evasion" if others.is_empty() => return Some(-of_passives(s.armour_with_evasion, ModType::Inc)),
                    "EnergyShield" => {
                        let by_defences = [s.es_inc_by_spell_block, s.es_by_chaos, s.es_by_uncapped_cold];
                        let on_tree = by_defences.into_iter().any(|flag| of_passives(flag, ModType::Flag) > 0.0);
                        let own = self.actor.inherent.iter().filter(|bonus| on_tree && bonus.source == SHIELD_FROM_DEFENCES);
                        -own.map(|bonus| bonus.value).sum::<f64>()
                    }
                    _ => 0.0,
                };
                Some(-of_passives(s.global_defences, ModType::Inc) - shared)
            }
            _ => Some(0.0),
        }
    }

    fn modifier_total(&self, base: &CalcedBase, source: &CalcSource) -> Option<f64> {
        if source.enemy || source.actor.is_some() || source.mod_source.is_some() || source.mod_names.iter().any(|name| is_added(name) || name == "TinctureLimit") {
            return None;
        }
        let of_skill = match source.cfg.as_deref() {
            None => false,
            Some("skill" | "weapon1") => true,
            Some(_) => return None,
        };
        let context = reading_context(self.actor, of_skill)?;
        let ty = match source.mod_type.as_deref()? {
            "BASE" => ModType::Base,
            "INC" => ModType::Inc,
            "MORE" => ModType::More,
            _ => return None,
        };
        let store = base.mod_db.overlay(&[]);
        let is_more = ty == ModType::More;
        let mut total = if is_more { 1.0 } else { 0.0 };
        for name in &source.mod_names {
            let stat = self.engine.stat_id(name)?;
            let inherent = self.actor.inherent.iter().filter(|bonus| bonus.stat == stat && bonus.ty == ty);
            let inherent = inherent.filter(|bonus| of_skill || bonus.scope == BonusScope::Character);
            if is_more {
                let [mut on_skill, mut on_character] = [1.0, 1.0];
                for bonus in inherent {
                    let side = if bonus.scope == BonusScope::Skill { &mut on_skill } else { &mut on_character };
                    *side *= 1.0 + bonus.value / 100.0;
                }
                if of_skill {
                    total *= store.more_with(stat, context, on_skill, on_character, &mut NoopBreakdown);
                    continue;
                }
                store.for_each_matching(stat, ty, context, |value, from| {
                    if !SKILL_SOURCES.contains(&from) {
                        on_character *= (1.0 + value / 100.0).max(0.0);
                    }
                });
                total *= (on_character * 100.0 + 0.5).floor() / 100.0;
            } else {
                store.for_each_matching(stat, ty, context, |value, from| {
                    if counts_for(name, from) && (of_skill || !SKILL_SOURCES.contains(&from)) {
                        total += value;
                    }
                });
                total += inherent.map(|bonus| bonus.value).sum::<f64>();
            }
        }
        Some(total)
    }
}

impl Cell<'_> {
    fn text(&self) -> Option<&str> {
        if self.field.is_empty() { self.shown.as_str() } else { self.shown[self.field].as_str() }
    }
}

/// The separators are a PoB setting, so take the ones that give back the most of PoB's own texts.
fn separators_of(cells: &[Cell]) -> Separators {
    let matches = |style: &Separators| {
        cells.iter().filter(|cell| cell.text().is_some_and(|shown| written(&cell.pieces, *style).as_deref() == Some(shown))).count()
    };
    SEPARATORS.iter().rev().copied().max_by_key(matches).unwrap_or((",", "."))
}

fn write_cells(cells: Vec<Cell>) {
    let separators = separators_of(&cells);
    for cell in cells {
        let Some(text) = written(&cell.pieces, separators) else { continue };
        if cell.field.is_empty() {
            *cell.shown = json!(text);
        } else {
            cell.shown[cell.field] = json!(text);
            cell.shown["native"] = json!(true);
        }
    }
}

fn written(pieces: &[Piece], separators: Separators) -> Option<String> {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => Some(text.clone()),
            Piece::Number(value, decimals) => rounded(*value, *decimals, separators),
            Piece::Tenths(value) => {
                let text = rounded(*value, 1, separators)?;
                Some(if text.contains(separators.1) { text } else { format!("{text}{}0", separators.1) })
            }
        })
        .collect()
}
