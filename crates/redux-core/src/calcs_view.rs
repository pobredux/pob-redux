use quick_xml::events::Event;
use quick_xml::Reader;

use crate::build::{Build, Gem, SocketGroup, Unread};

/// Whether the Calcs tab shows the skill, the options and the buffs that the sidebar shows.
pub fn calcs_match_sidebar(build: &Build) -> bool {
    let inputs = build.unread.get("").map(|root| elements(root, "Input")).unwrap_or_default();
    let input = |name: &str| {
        let found = inputs.iter().find(|attrs| attr(attrs, "name") == Some(name));
        found.and_then(|attrs| attr(attrs, "number").or_else(|| attr(attrs, "string")))
    };
    let shown_group = input("skill_number").and_then(|n| n.parse::<f64>().ok()).unwrap_or(1.0) as u32;
    shown_group == build.main_socket_group
        && input("misc_buffMode").is_none_or(|mode| mode == "EFFECTIVE")
        && build.active_skill_set_ref().is_none_or(|set| set.groups.iter().all(same_choices))
}

/// PoB's Calcs tab can show the minion's numbers in place of the player's.
pub fn calcs_show_minion(build: &Build) -> bool {
    let inputs = build.unread.get("").map(|root| elements(root, "Input")).unwrap_or_default();
    inputs.iter().any(|attrs| attr(attrs, "name") == Some("showMinion") && attr(attrs, "boolean") == Some("true"))
}

fn same_choices(group: &SocketGroup) -> bool {
    let skill = attr(&group.unread.attrs, "mainActiveSkillCalcs").and_then(|n| n.parse().ok()).unwrap_or(1);
    skill == group.main_active_skill && group.gems.iter().all(same_gem_choices)
}

fn same_gem_choices(gem: &Gem) -> bool {
    let number = |name| attr(&gem.unread.attrs, name).and_then(|n| n.parse::<u32>().ok());
    let mut stat_sets: Vec<(String, u32)> = elements(&gem.unread, "StatSetCalcsIndex")
        .iter()
        .filter_map(|attrs| Some((attr(attrs, "grantedEffect")?.to_string(), attr(attrs, "index")?.parse().ok()?)))
        .collect();
    let mut own_sets = gem.stat_sets.clone();
    for sets in [&mut stat_sets, &mut own_sets] {
        sets.retain(|(_, index)| *index != 1);
        sets.sort();
    }
    number("skillPartCalcs").unwrap_or(1) == gem.skill_part.unwrap_or(1)
        && number("skillStageCountCalcs").unwrap_or(1) == gem.skill_stage_count.unwrap_or(1)
        && number("skillMineCountCalcs") == gem.skill_mine_count
        && number("skillMinionItemSetCalcs") == gem.skill_minion_item_set
        && number("skillMinionSkillCalcs").unwrap_or(1) == gem.skill_minion_skill.unwrap_or(1)
        && attr(&gem.unread.attrs, "skillMinionCalcs") == gem.skill_minion.as_deref()
        && stat_sets == own_sets
}

type Attrs = Vec<(String, String)>;

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn elements(unread: &Unread, name: &str) -> Vec<Attrs> {
    let mut found = Vec::new();
    for xml in &unread.xml {
        let mut reader = Reader::from_str(xml);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) if e.name().as_ref() == name => found.push(
                    e.attributes().flatten().map(|a| (a.key.as_ref().to_string(), crate::build::attr_text(&a))).collect(),
                ),
                Ok(Event::Eof) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_build_xml;

    fn build(group: &str, gem: &str, calcs: &str) -> Build {
        parse_build_xml(&format!(
            r#"<PathOfBuilding2><Build level="1" mainSocketGroup="1"/><Skills activeSkillSet="1"><SkillSet id="1"><Skill mainActiveSkill="1" {group}><Gem skillId="ArcPlayer" {gem}/></Skill></SkillSet></Skills><Calcs>{calcs}</Calcs></PathOfBuilding2>"#
        ))
        .unwrap()
    }

    #[test]
    fn tells_when_the_calcs_tab_shows_something_else() {
        let shown = r#"<Input name="skill_number" number="1"/><Input name="misc_buffMode" string="EFFECTIVE"/>"#;
        assert!(calcs_match_sidebar(&build("", "", shown)));
        assert!(calcs_match_sidebar(&build("", r#"skillPart="2" skillPartCalcs="2""#, shown)));
        assert!(!calcs_match_sidebar(&build("", r#"skillPart="2""#, shown)));
        assert!(!calcs_match_sidebar(&build(r#"mainActiveSkillCalcs="2""#, "", shown)));
        assert!(!calcs_match_sidebar(&build("", "", r#"<Input name="skill_number" number="2"/>"#)));
        assert!(!calcs_match_sidebar(&build("", "", r#"<Input name="misc_buffMode" string="UNBUFFED"/>"#)));
    }

    #[test]
    fn the_minion_shows_only_when_asked_for() {
        assert!(calcs_show_minion(&build("", "", r#"<Input name="showMinion" boolean="true"/>"#)));
        assert!(!calcs_show_minion(&build("", "", r#"<Input name="showMinion" boolean="false"/>"#)));
        assert!(!calcs_show_minion(&build("", "", "")));
    }
}
