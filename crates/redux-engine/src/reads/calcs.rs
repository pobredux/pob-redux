//! The Calcs tab.

use redux_core::{calcs_tab, Build, CalcsTab, Result};
use redux_data::display_stats::Answered;
use redux_data::CalcGate;
use redux_mods::{KeywordFlags, ModFlags};
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

use super::sidebar::Panel;
use super::{wrong, Answer, Read};
use crate::bridge::calcs::CellTexts;
use crate::derived::CalcsTabNumbers;
use crate::outputs::CalcedView;

pub(super) const METHODS: &[(&str, Answer)] = &[("calc_sections", calc_sections)];

const SERVER_TICK_RATE: f64 = 1.0 / 0.033;

pub(super) struct Tab<'a> {
    panel: Panel<'a>,
    build: Build,
}

impl<'a> Tab<'a> {
    fn open(read: &Read<'a>) -> Result<Self> {
        let build = match calcs_tab(read.build) {
            CalcsTab::Own(own) => *own,
            _ => read.build.clone(),
        };
        Self::of(read, build)
    }

    pub(super) fn of(read: &Read<'a>, build: Build) -> Result<Self> {
        Ok(Self { panel: Panel::new(read, &build)?, build })
    }

    pub(super) fn panel(&self) -> &Panel<'a> {
        &self.panel
    }

    pub(super) fn view(&self) -> &CalcedView {
        self.panel.view()
    }

    /// The supports of the main skill, in the order the engine numbers them.
    pub(super) fn supports(&self, read: &Read) -> Vec<String> {
        let place = self.build.main_group_index();
        let Some(group) = self.build.active_skill_set_ref().and_then(|set| set.groups.get(place)) else { return Vec::new() };
        let own = read.shown_skills(&self.build, place, group);
        own.get(group.main_active_skill.max(1) as usize - 1).map(|own| own.supports.iter().map(ToString::to_string).collect()).unwrap_or_default()
    }

    pub(super) fn number(&self, name: &str) -> Option<f64> {
        if let Answered::Number(own) = self.panel.number(false, name) { Some(own) } else { None }
    }

    pub(super) fn flags(&self) -> FxHashSet<String> {
        let view = self.panel.view();
        let skill = &view.base.skill;
        let mut flags = self.panel.flags().clone();
        let number = |name: &str| if let Answered::Number(own) = self.panel.number(false, name) { own } else { view.outputs.player.get(name).unwrap_or(0.0) };
        let is_kind = |flag: ModFlags, keyword: KeywordFlags| skill.flags.contains(flag) || skill.keyword_flags.contains(keyword);
        let from_shield = flags.contains("shieldAttack");
        let has_off_hand = skill.off_hand.is_some() || from_shield;
        let inflicts = |name: &str| number(&format!("{name}DPS")) > 0.0;
        let applies = |name: &str| number(&format!("{name}EffectMod")) > 0.0;
        let leech = |pool: &str| ["Rate", "RateTotal", "AmountPerHit"].iter().any(|kind| number(&format!("{pool}Leech{kind}")) > 0.0);
        for (flag, is_on) in [
            ("effective", true),
            ("buffs", true),
            ("combat", true),
            ("spell", skill.is_spell),
            ("weapon1Attack", skill.is_attack && !from_shield),
            ("weapon2Attack", skill.is_attack && has_off_hand),
            ("bothWeaponAttack", skill.is_attack && has_off_hand && !from_shield),
            ("triggered", skill.trigger_rate.is_some()),
            ("totem", skill.flags.contains(ModFlags::TOTEM)),
            ("trap", is_kind(ModFlags::TRAP, KeywordFlags::TRAP)),
            ("mine", is_kind(ModFlags::MINE, KeywordFlags::MINE)),
            ("brand", skill.is_brand),
            ("dot", ["StepDotPhysical", "StepDotLightning", "StepDotCold", "StepDotFire", "StepDotChaos"].iter().any(|kind| number(kind) > 0.0)),
            ("bleed", inflicts("Bleed")),
            ("poison", inflicts("Poison")),
            ("ignite", inflicts("Ignite")),
            ("shock", applies("Shock")),
            ("chill", applies("Chill")),
            ("freeze", number("FreezeChance") > 0.0 && number("ColdMax").max(number("MainHand.ColdMax")).max(number("OffHand.ColdMax")) > 0.0),
            ("scorch", applies("Scorch")),
            ("sap", applies("Sap")),
            ("brittle", applies("Brittle")),
            ("leechLife", leech("Life")),
            ("leechMana", leech("Mana")),
            ("leechES", leech("EnergyShield")),
            ("impale", number("ImpaleChance") > 0.0),
            ("decay", number("DecayDPS") > 0.0),
        ] {
            if is_on {
                flags.insert(flag.into());
            }
        }
        flags
    }
}

impl Tab<'_> {
    pub(super) fn own_numbers(&self, read: &Read, is_minion: bool, number: &dyn Fn(&str) -> Option<f64>) -> Result<CalcsTabNumbers> {
        let view = self.panel.view();
        let names = read.engine.parser();
        let minion = if is_minion { read.engine.minion_of(view) } else { None };
        let mut own = match &minion {
            Some((base, known)) => CalcsTabNumbers::new(base, known, names, number),
            None => CalcsTabNumbers::new(&view.base, &view.outputs.player, names, number),
        };
        if !is_minion {
            let numbers = super::items::Numbers::new(read.engine, view, &self.build);
            let needs = read.attribute_needs(&self.build, &numbers)?;
            own.add_needs(needs.iter().map(|need| need.need()).map(|(attribute, need)| (attribute, need, number(attribute).unwrap_or(0.0))));
        }
        if let Some((reserved, spirit)) = number("SpiritReserved").zip(number("Spirit")).filter(|(_, spirit)| *spirit > 0.0) {
            own.numbers.insert("SpiritReservedPercent".into(), (reserved / spirit * 100.0).min(100.0));
        }
        if let Some(scale) = own.numbers.get("DurationScale").copied().or_else(|| number("DurationMod")).filter(|_| view.base.skill.base_duration > 0.0) {
            own.numbers.insert("Duration".into(), (view.base.skill.base_duration * scale * SERVER_TICK_RATE - 1e-9).ceil() / SERVER_TICK_RATE);
        }
        Ok(own)
    }
}

pub(super) fn shows(gate: &CalcGate, flags: &FxHashSet<String>, number: &dyn Fn(&str) -> Option<f64>) -> bool {
    gate.flags.iter().chain(&gate.player_flag).all(|flag| flags.contains(flag))
        && !gate.not_flags.iter().any(|flag| flags.contains(flag))
        && gate.skill_data.is_none()
        && gate.output.as_ref().is_none_or(|name| number(name).is_some_and(|own| own != 0.0))
}

fn calc_sections(read: &Read) -> Result<Value> {
    let grid = read.engine.calc_grid().ok_or_else(|| wrong("no Calcs tab layout was loaded"))?;
    let tab = Tab::open(read)?;
    let is_minion = read.param_text("actor") == Some("minion") && tab.panel.has_minion();
    let from_panel = |name: &str| match tab.panel.number(is_minion, name) {
        Answered::Number(own) => Some(own),
        Answered::Is(true) => Some(1.0),
        _ => None,
    };
    let own = tab.own_numbers(read, is_minion, &from_panel)?;
    let other = |name: &str| from_panel(name).or_else(|| own.numbers.get(name).copied());
    let texts = CellTexts::new(read.engine, &tab.build, tab.panel.view(), is_minion, tab.panel.flags().contains("shieldAttack"), &other, &own.words).ok_or_else(|| wrong("the calculation has no numbers for that actor"))?;
    let number = |name: &str| texts.number(name);
    let flags = tab.flags();
    let mut sections = Vec::new();
    for (at, section) in grid.sections.iter().enumerate() {
        let first = section.parts.first();
        let gate = first.map(|part| CalcGate { flags: part.gate.flags.iter().take(1).cloned().collect(), not_flags: part.gate.not_flags.clone(), ..Default::default() });
        let is_open = gate.is_none_or(|gate| shows(&gate, &flags, &number));
        let parts: Vec<Value> = section.parts.iter().enumerate().filter(|_| is_open).map(|(at, part)| {
            let rows = part.rows.iter().enumerate().filter(|(_, row)| shows(&row.gate, &flags, &number)).map(|(at, row)| {
                let label = row.label.as_deref().map(|own| if own.starts_with("Socket Group") { "Socket Group" } else { own });
                let cells: Vec<Value> = row.cells.iter().enumerate().map(|(at, cell)| {
                    let text = cell.format.as_deref().map(|format| texts.text(format, &cell.sources)).unwrap_or_default();
                    json!({ "index": at + 1, "text": text, "hasBreakdown": !cell.sources.is_empty() })
                }).collect();
                json!({ "index": at + 1, "label": label, "textSize": row.text_size, "cells": cells })
            });
            let extra = part.extra.as_deref().map(|format| texts.text(format, &[]));
            json!({ "index": at + 1, "label": part.label, "colWidth": part.col_width, "extra": extra, "rows": rows.collect::<Vec<_>>() })
        }).collect();
        let colour = section.colour.as_deref().and_then(|own| own.strip_prefix("^x")).filter(|own| own.len() == 6).map(|own| format!("#{own}"));
        sections.push(json!({
            // The skill picker is the first section.
            "index": at + 2, "id": section.id, "label": first.map(|part| part.label.as_str()), "group": section.group,
            "colour": colour, "enabled": is_open, "subSections": parts,
        }));
    }
    Ok(json!({ "sections": sections, "rev": read.session.rev }))
}
