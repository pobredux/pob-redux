use redux_core::Result;
use serde_json::{json, Value};

use super::skills::Groups;
use super::{path, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("calc_mode", calc_mode), ("calc_skill", calc_skill)];

const NORMAL: &str = "^xC8C8C8";

impl Read<'_> {
    fn calcs_input(&self, name: &str) -> Option<&str> {
        let calcs = self.build.unread.get("")?.xml.iter().find(|own| own.starts_with("<Calcs"))?;
        let input = calcs.split("<Input").skip(1).find(|own| path::attribute(own, "name") == Some(name))?;
        path::attribute(input, "number").or_else(|| path::attribute(input, "string"))
    }

    /// The items and passives behind the explosions of a group, when the group is one of those.
    fn explosions(&self, groups: &Groups, place: usize) -> Result<Vec<String>> {
        let shown = &groups.list[place];
        if shown.group.source.as_deref() != Some("Explode") {
            return Ok(Vec::new());
        }
        let from = self.granted_by(groups, shown.group)?;
        let name = |own: &Value| {
            let colour = match own["rarity"].as_str() {
                Some("MAGIC") => "^x8888FF",
                Some("RARE") => "^xFFFF77",
                Some("UNIQUE") => "^xAF6025",
                Some("RELIC") => "^x60C060",
                _ => NORMAL,
            };
            Some(format!("From {colour}{}", own["name"].as_str()?))
        };
        Ok(from["sources"].as_array().into_iter().flatten().filter_map(name).collect())
    }
}

fn calc_mode(read: &Read) -> Result<Value> {
    Ok(json!({ "mode": read.calcs_input("misc_buffMode").unwrap_or("EFFECTIVE"), "modes": ["UNBUFFED", "BUFFED", "COMBAT", "EFFECTIVE"] }))
}

fn calc_skill(read: &Read) -> Result<Value> {
    let mut build = read.settled();
    let count = build.active_skill_set_ref().map_or(0, |set| set.groups.len());
    let saved = read.calcs_input("skill_number").and_then(|own| own.parse::<f64>().ok()).unwrap_or(1.0);
    let wanted = read.param_number("group").unwrap_or(saved) as usize;
    let wanted = if (1..=count).contains(&wanted) { wanted } else { 1 };
    build.main_socket_group = wanted as u32;
    let groups = read.groups(&build)?;
    let label = |(place, own): (usize, &super::skills::ShownGroup)| {
        let label = own.display_label();
        json!({ "index": place + 1, "label": if label.is_empty() { format!("Group {}", place + 1) } else { label } })
    };
    let mut skills = Vec::new();
    let mut active = None;
    if let Some(shown) = groups.list.get(wanted - 1) {
        let explosions = read.explosions(&groups, wanted - 1)?;
        let name = |(place, skill)| explosions.get(place).cloned().unwrap_or_else(|| read.skill_name(skill));
        skills = shown.skills.iter().enumerate().map(|own| json!({ "index": own.0 + 1, "label": name(own) })).collect();
        let saved = shown.group.unread.attrs.iter().find(|(name, _)| name == "mainActiveSkillCalcs");
        let saved = saved.and_then(|(_, own)| own.parse::<usize>().ok());
        active = if skills.is_empty() || saved.is_some_and(|own| (1..=skills.len()).contains(&own)) { saved } else { Some(1) };
    }
    let view = read.engine.calcs_view().or_else(|_| read.engine.sidebar_view())?;
    Ok(json!({
        "group": (count > 0).then_some(wanted),
        "groups": groups.list.iter().enumerate().map(label).collect::<Vec<_>>(),
        "activeSkill": active,
        "activeSkills": skills,
        "hasMinion": view.outputs.minion.is_some(),
    }))
}
