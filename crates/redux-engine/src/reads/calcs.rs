//! The Calcs tab.

use redux_calc::SkillInput;
use redux_core::{calcs_tab, Build, CalcsTab, Result};
use redux_data::display_stats::Answered;
use redux_data::CalcGate;
use redux_mods::{KeywordFlags, ModFlags};
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

use super::sidebar::Panel;
use super::{wrong, Answer, Read};
use crate::bridge::calcs::CellTexts;

pub(super) const METHODS: &[(&str, Answer)] = &[("calc_sections", calc_sections)];

struct Tab<'a> {
    panel: Panel<'a>,
    build: Build,
}

impl<'a> Tab<'a> {
    fn open(read: &Read<'a>) -> Result<Self> {
        let build = match calcs_tab(read.build) {
            CalcsTab::Own(own) => *own,
            _ => read.build.clone(),
        };
        Ok(Self { panel: Panel::new(read, &build)?, build })
    }

    fn flags(&self) -> FxHashSet<String> {
        let view = self.panel.view();
        let skill = &view.base.skill;
        let mut flags = self.panel.flags().clone();
        let number = |name: &str| if let Answered::Number(own) = self.panel.number(false, name) { own } else { view.outputs.player.get(name).unwrap_or(0.0) };
        let is_kind = |flag: ModFlags, keyword: KeywordFlags| skill.flags.contains(flag) || skill.keyword_flags.contains(keyword);
        let from_shield = flags.contains("shieldAttack");
        let has_off_hand = skill.off_hand.is_some() || from_shield;
        let ailment = |name: &str| number(&format!("{name}ChanceOnHit")) + number(&format!("{name}ChanceOnCrit")) > 0.0;
        for (flag, is_on) in [
            ("effective", true),
            ("buffs", true),
            ("combat", true),
            ("spell", skill.is_spell),
            ("weapon1Attack", skill.is_attack && !from_shield),
            ("weapon2Attack", skill.is_attack && has_off_hand),
            ("bothWeaponAttack", skill.is_attack && has_off_hand && !from_shield),
            ("triggered", is_triggered(skill)),
            ("totem", skill.flags.contains(ModFlags::TOTEM)),
            ("trap", is_kind(ModFlags::TRAP, KeywordFlags::TRAP)),
            ("mine", is_kind(ModFlags::MINE, KeywordFlags::MINE)),
            ("brand", skill.is_brand),
            ("dot", number("TotalDotInstance") > 0.0 || number("TotalDot") > 0.0),
            ("bleed", ailment("Bleed")),
            ("poison", ailment("Poison")),
            ("ignite", ailment("Ignite")),
            ("shock", ailment("Shock")),
            ("chill", number("CurrentChill") > 0.0 || ailment("Chill")),
            ("freeze", ailment("Freeze")),
            ("scorch", ailment("Scorch")),
            ("sap", ailment("Sap")),
            ("brittle", ailment("Brittle")),
            ("leechLife", number("LifeLeechRate") > 0.0),
            ("leechMana", number("ManaLeechRate") > 0.0),
            ("leechES", number("EnergyShieldLeechRate") > 0.0),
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

fn is_triggered(skill: &SkillInput) -> bool {
    skill.is_triggered
}

fn shows(gate: &CalcGate, flags: &FxHashSet<String>, number: &dyn Fn(&str) -> Option<f64>) -> bool {
    gate.flags.iter().chain(&gate.player_flag).all(|flag| flags.contains(flag))
        && !gate.not_flags.iter().any(|flag| flags.contains(flag))
        && gate.skill_data.is_none()
        && gate.output.as_ref().is_none_or(|name| number(name).is_some_and(|own| own != 0.0))
}

fn calc_sections(read: &Read) -> Result<Value> {
    let grid = read.engine.calc_grid().ok_or_else(|| wrong("no Calcs tab layout was loaded"))?;
    let tab = Tab::open(read)?;
    let is_minion = read.param_text("actor") == Some("minion") && tab.panel.has_minion();
    let other = |name: &str| match tab.panel.number(is_minion, name) {
        Answered::Number(own) => Some(own),
        Answered::Is(true) => Some(1.0),
        _ => None,
    };
    let texts = CellTexts::new(read.engine, &tab.build, tab.panel.view(), is_minion, &other).ok_or_else(|| wrong("the calculation has no numbers for that actor"))?;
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
