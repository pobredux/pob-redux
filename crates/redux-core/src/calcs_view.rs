use quick_xml::events::Event;
use quick_xml::Reader;

use crate::build::{Build, Gem, SocketGroup, Unread};

/// What the Calcs tab calculates, which has a skill, options and buffs of its own.
#[derive(Clone, Debug)]
pub enum CalcsTab {
    SameAsSidebar,
    Own(Box<Build>),
    /// Fewer buffs than the sidebar counts.
    FewerBuffs,
}

pub fn calcs_tab(build: &Build) -> CalcsTab {
    let inputs = build.unread.get("").map(|root| elements(root, "Input")).unwrap_or_default();
    let input = |name: &str| {
        let found = inputs.iter().find(|attrs| attr(attrs, "name") == Some(name));
        found.and_then(|attrs| attr(attrs, "number").or_else(|| attr(attrs, "string")))
    };
    if input("misc_buffMode").is_some_and(|mode| mode != "EFFECTIVE") {
        return CalcsTab::FewerBuffs;
    }
    let shown_group = input("skill_number").and_then(|n| n.parse::<f64>().ok()).unwrap_or(1.0) as u32;
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    if shown_group == build.main_socket_group && groups.iter().all(same_choices) {
        return CalcsTab::SameAsSidebar;
    }
    let mut own = build.clone();
    own.main_socket_group = shown_group.clamp(1, groups.len().max(1) as u32);
    let set = build.active_skill_set_ref().map(|set| set.id);
    if let Some(set) = own.skill_sets.iter_mut().find(|own| Some(own.id) == set) {
        set.groups.iter_mut().for_each(take_calcs_choices);
    }
    CalcsTab::Own(Box::new(own))
}

/// PoB's Calcs tab can show the minion's numbers in place of the player's.
pub fn calcs_show_minion(build: &Build) -> bool {
    let inputs = build.unread.get("").map(|root| elements(root, "Input")).unwrap_or_default();
    inputs.iter().any(|attrs| attr(attrs, "name") == Some("showMinion") && attr(attrs, "boolean") == Some("true"))
}

fn calcs_skill(group: &SocketGroup) -> u32 {
    attr(&group.unread.attrs, "mainActiveSkillCalcs").and_then(|n| n.parse().ok()).unwrap_or(1)
}

fn calcs_stat_sets(gem: &Gem) -> Vec<(String, u32)> {
    elements(&gem.unread, "StatSetCalcsIndex")
        .iter()
        .filter_map(|attrs| Some((attr(attrs, "grantedEffect")?.to_string(), attr(attrs, "index")?.parse().ok()?)))
        .collect()
}

fn take_calcs_choices(group: &mut SocketGroup) {
    group.main_active_skill = calcs_skill(group);
    for gem in &mut group.gems {
        let number = |name| attr(&gem.unread.attrs, name).and_then(|n| n.parse::<u32>().ok());
        let [part, stages, mines] = ["skillPartCalcs", "skillStageCountCalcs", "skillMineCountCalcs"].map(number);
        let [item_set, minion_skill] = ["skillMinionItemSetCalcs", "skillMinionSkillCalcs"].map(number);
        let minion = attr(&gem.unread.attrs, "skillMinionCalcs").map(str::to_string);
        gem.stat_sets = calcs_stat_sets(gem);
        gem.skill_part = part;
        gem.skill_stage_count = stages;
        gem.skill_mine_count = mines;
        gem.skill_minion_item_set = item_set;
        gem.skill_minion_skill = minion_skill;
        gem.skill_minion = minion;
    }
}

fn same_choices(group: &SocketGroup) -> bool {
    calcs_skill(group) == group.main_active_skill && group.gems.iter().all(same_gem_choices)
}

fn same_gem_choices(gem: &Gem) -> bool {
    let number = |name| attr(&gem.unread.attrs, name).and_then(|n| n.parse::<u32>().ok());
    let mut stat_sets = calcs_stat_sets(gem);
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
        let same = |group, gem, calcs| matches!(calcs_tab(&build(group, gem, calcs)), CalcsTab::SameAsSidebar);
        assert!(same("", "", shown));
        assert!(same("", r#"skillPart="2" skillPartCalcs="2""#, shown));
        assert!(!same("", r#"skillPart="2""#, shown));
        assert!(!same(r#"mainActiveSkillCalcs="2""#, "", shown));
        assert!(matches!(calcs_tab(&build("", "", r#"<Input name="misc_buffMode" string="UNBUFFED"/>"#)), CalcsTab::FewerBuffs));
    }

    #[test]
    fn the_calcs_tab_keeps_a_skill_and_a_part_of_its_own() {
        let two_groups = r#"<PathOfBuilding2><Build level="1" mainSocketGroup="1"/><Skills activeSkillSet="1"><SkillSet id="1"><Skill mainActiveSkill="1"/><Skill mainActiveSkill="1" mainActiveSkillCalcs="2"><Gem skillId="ArcPlayer" skillPart="1" skillPartCalcs="3"/></Skill></SkillSet></Skills><Calcs><Input name="skill_number" number="2"/></Calcs></PathOfBuilding2>"#;
        let CalcsTab::Own(own) = calcs_tab(&parse_build_xml(two_groups).unwrap()) else { panic!("the sidebar shows another group") };
        assert_eq!(own.main_socket_group, 2);
        let group = &own.active_skill_set_ref().unwrap().groups[1];
        assert_eq!((group.main_active_skill, group.gems[0].skill_part), (2, Some(3)));
    }

    #[test]
    fn the_minion_shows_only_when_asked_for() {
        assert!(calcs_show_minion(&build("", "", r#"<Input name="showMinion" boolean="true"/>"#)));
        assert!(!calcs_show_minion(&build("", "", r#"<Input name="showMinion" boolean="false"/>"#)));
        assert!(!calcs_show_minion(&build("", "", "")));
    }
}
