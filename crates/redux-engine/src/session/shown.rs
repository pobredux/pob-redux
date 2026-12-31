//! What the user chose to look at: the stats of the overview and the skill of the Calcs tab.

use redux_core::Result;
use serde_json::{json, Map, Value};

use super::calcs::CALCS_SKILL;
use super::{calcs_input, failed, place, set_calcs_group, set_calcs_input, Method, Session};
use crate::reads::overview::{column_of, picked_column, COLUMNS};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("set_overview_stats", set_overview_stats),
    ("calc_mode", calc_mode),
    ("calc_skill", calc_skill),
    ("reload_timeless_data", |s, _| {
        s.engine.look_for_data_again();
        s.hand_over()?;
        s.revision += 1;
        Ok(Value::Bool(true))
    }),
];

const OVERVIEW: &str = "<OverviewStats";
const MODES: [&str; 4] = ["UNBUFFED", "BUFFED", "COMBAT", "EFFECTIVE"];

fn set_overview_stats(session: &mut Session, params: &Value) -> Result<Value> {
    let asked = params["columns"].as_object().ok_or_else(|| failed("columns required"))?;
    let game = session.game();
    let columns = COLUMNS.map(|id| match asked.get(id) {
        Some(Value::String(own)) if own == "default" => None,
        Some(Value::Array(names)) => Some(column_of(game, names.iter().filter_map(Value::as_str))),
        _ => picked_column(&session.build, id),
    });
    let picked = || COLUMNS.iter().zip(&columns).filter_map(|(id, own)| Some((id, own.as_ref()?)));
    let each: String = picked().map(|(id, own)| format!("<Column id=\"{id}\" stats=\"{}\"/>", own.join(","))).collect();
    session.note(|build| {
        let sections = &mut build.unread.entry(String::new()).or_default().xml;
        sections.retain(|xml| !xml.starts_with(OVERVIEW));
        if !each.is_empty() {
            sections.push(format!("{OVERVIEW}>{each}</OverviewStats>"));
        }
    })?;
    let shown: Map<String, Value> = COLUMNS.iter().zip(&columns).map(|(id, own)| ((*id).to_string(), json!(own))).collect();
    Ok(json!({ "columns": shown }))
}

fn calc_mode(session: &mut Session, params: &Value) -> Result<Value> {
    if !params["mode"].is_null() {
        let mode = params["mode"].as_str().map(str::to_uppercase).filter(|mode| MODES.contains(&mode.as_str()));
        let mode = mode.ok_or_else(|| failed("mode must be UNBUFFED, BUFFED, COMBAT or EFFECTIVE"))?;
        session.edit(|own| {
            set_calcs_input(&mut own.build, "misc_buffMode", &format!("string=\"{mode}\""));
            Ok(())
        })?;
    }
    session.answer("calc_mode")
}

fn calc_skill(session: &mut Session, params: &Value) -> Result<Value> {
    let count = session.skill_set()?.groups.len();
    let own = calcs_input(&session.build, "skill_number").map_or(1, |own| own as usize);
    let mut group = own;
    if !params["group"].is_null() {
        group = place(&params["group"], count).ok_or_else(|| failed(format!("unknown socket group {}", params["group"])))? + 1;
    }
    let mut skill = None;
    if !params["activeSkill"].is_null() {
        let before = session.answer_with("calc_skill", &json!({ "group": group }))?;
        let known = before["activeSkills"].as_array().map_or(0, Vec::len);
        let wanted = place(&params["activeSkill"], known).ok_or_else(|| failed(format!("unknown active skill {}", params["activeSkill"])))? + 1;
        skill = Some(wanted).filter(|wanted| before["activeSkill"] != *wanted);
    }
    if group != own || skill.is_some() {
        session.edit(|own| {
            set_calcs_group(&mut own.build, group - 1);
            let Some((skill, group)) = skill.zip(own.groups_mut()?.get_mut(group - 1)) else { return Ok(()) };
            group.unread.attrs.retain(|(name, _)| name != CALCS_SKILL);
            group.unread.attrs.push((CALCS_SKILL.into(), skill.to_string()));
            Ok(())
        })?;
    }
    session.answer("calc_skill")
}
