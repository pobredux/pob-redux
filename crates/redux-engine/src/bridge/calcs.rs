use std::borrow::Cow;

use redux_calc::CalcedBase;
use redux_core::{calcs_match_sidebar, Error, Result};
use redux_data::{CalcPart, CalcSource};
use redux_mods::store::SKILL_SOURCES;
use redux_mods::{BonusScope, EvalContext, KeywordFlags, ModFlags, ModType, NoopBreakdown};
use serde_json::{json, Value};

use super::number_text::{rounded, Separators, SEPARATORS};
use super::Handler;
use crate::derived::FLASK_SOURCES;
use crate::{ActorOutputs, ReduxEngine};

pub const METHODS: &[(&str, Handler)] = &[("calc_sections", Handler::Overlay(calc_sections))];

/// A flask's own charge gain is stored with the character's, and PoB keeps it on the flask.
pub(super) fn counts_for(name: &str, source: u32) -> bool {
    !(FLASK_SOURCES.contains(&source) && name.ends_with("FlaskChargesGenerated"))
}

/// Modifiers the engine reads only in part.
const WITHHELD_MODS: &[&str] = &["FlaskChargesGained", "LootRarity", "TinctureLimit"];

fn calc_sections(engine: &ReduxEngine, params: &Value, mut answer: Value) -> Result<Value> {
    let grid = engine.calc_grid().ok_or_else(|| Error::Backend("no Calcs tab layout was loaded".into()))?;
    if !calcs_match_sidebar(&engine.current_build()?) {
        return Err(Error::Backend("the Calcs tab shows another skill or other buffs than the sidebar".into()));
    }
    let outputs = engine.outputs()?;
    let is_minion = params["actor"] == "minion";
    let Some(actor) = (if is_minion { outputs.minion.as_ref() } else { Some(&outputs.player) }) else { return Ok(answer) };
    engine.with_base(|base| {
        let numbers = Numbers { engine, actor, base: (!is_minion).then_some(base) };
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
    })?;
    Ok(answer)
}

/// Lua counts from 1.
pub(super) fn at<'a, T>(index: &Value, list: &'a [T]) -> Option<&'a T> {
    list.get(usize::try_from(index.as_u64()?).ok()?.checked_sub(1)?)
}

/// The settled state of the character, with or without what the main skill adds to a check.
pub(super) fn reading_context(actor: &ActorOutputs, of_skill: bool) -> Option<Cow<'_, EvalContext>> {
    let context = actor.context.as_ref()?;
    Some(if of_skill {
        Cow::Borrowed(context)
    } else {
        Cow::Owned(EvalContext { flags: ModFlags::empty(), keyword_flags: KeywordFlags::empty(), ..context.clone() })
    })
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
            let value = self.modifier_total(base, source)?;
            if is_more {
                total *= value;
            } else {
                total += value;
            }
        }
        Some(if is_more { (total - 1.0) * 100.0 } else { total })
    }

    fn modifier_total(&self, base: &CalcedBase, source: &CalcSource) -> Option<f64> {
        if source.enemy || source.actor.is_some() || source.mod_source.is_some() {
            return None;
        }
        let of_skill = match source.cfg.as_deref() {
            None => false,
            Some("skill" | "weapon1") => true,
            Some(_) => return None,
        };
        let context = &*reading_context(self.actor, of_skill)?;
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
            if WITHHELD_MODS.contains(&name.as_str()) {
                return None;
            }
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
