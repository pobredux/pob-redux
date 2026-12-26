use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{Error, Game, NodeId, Result};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpecSummary {
    pub title: Option<String>,
    pub tree_version: Option<String>,
    pub class_id: u32,
    pub ascend_class_id: u32,
    pub secondary_ascend_class_id: Option<u32>,
    pub nodes: Vec<NodeId>,
    pub mastery_effects: Vec<(NodeId, u32)>,
    pub sockets: Vec<(NodeId, u32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildSummary {
    pub game: Game,
    pub level: u32,
    pub class_name: String,
    pub ascend_class_name: String,
    pub main_socket_group: u32,
    pub bandit: Option<String>,
    pub pantheon_major: Option<String>,
    pub pantheon_minor: Option<String>,
    pub active_spec: usize,
    pub specs: Vec<SpecSummary>,
    pub player_stats: FxHashMap<String, f64>,
}

pub fn parse_build_summary(xml: &str) -> Result<BuildSummary> {
    let game = Game::of_build_xml(xml)
        .ok_or_else(|| Error::InvalidData("missing PathOfBuilding root element".into()))?;
    let mut reader = Reader::from_str(xml);
    let mut level = 1u32;
    let mut class_name = String::new();
    let mut ascend_class_name = String::new();
    let mut main_socket_group = 1u32;
    let mut bandit = None;
    let mut pantheon_major = None;
    let mut pantheon_minor = None;
    let mut active_spec = 1usize;
    let mut specs = Vec::new();
    let mut player_stats = FxHashMap::default();
    let mut in_spec = false;

    loop {
        match reader.read_event()? {
            ev @ (Event::Start(_) | Event::Empty(_)) => {
                let is_empty = matches!(ev, Event::Empty(_));
                let e = match &ev {
                    Event::Start(e) | Event::Empty(e) => e,
                    _ => unreachable!(),
                };
                match e.name().as_ref() {
                    "Build" => {
                        for attr in e.attributes().flatten() {
                            let val = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "level" => level = val.parse().unwrap_or(1),
                                "className" => class_name = val,
                                "ascendClassName" => ascend_class_name = val,
                                "mainSocketGroup" => main_socket_group = val.parse().unwrap_or(1),
                                "bandit" => bandit = Some(val),
                                "pantheonMajorGod" => pantheon_major = Some(val),
                                "pantheonMinorGod" => pantheon_minor = Some(val),
                                _ => {}
                            }
                        }
                    }
                    "PlayerStat" => {
                        let mut stat = None;
                        let mut value = None;
                        for attr in e.attributes().flatten() {
                            let val = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "stat" => stat = Some(val),
                                "value" => value = val.parse::<f64>().ok(),
                                _ => {}
                            }
                        }
                        if let (Some(k), Some(v)) = (stat, value) {
                            player_stats.insert(k, v);
                        }
                    }
                    "Tree" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "activeSpec" {
                                active_spec = attr.normalized_value(XmlVersion::Explicit1_0)?.parse().unwrap_or(1);
                            }
                        }
                    }
                    "Spec" => {
                        let mut spec = SpecSummary::default();
                        for attr in e.attributes().flatten() {
                            let val = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "title" => spec.title = Some(val),
                                "treeVersion" => spec.tree_version = Some(val),
                                "classId" => spec.class_id = val.parse().unwrap_or(0),
                                "ascendClassId" => spec.ascend_class_id = val.parse().unwrap_or(0),
                                "secondaryAscendClassId" => {
                                    spec.secondary_ascend_class_id = val.parse().ok();
                                }
                                "nodes" => {
                                    spec.nodes = val
                                        .split(',')
                                        .filter_map(|s| s.trim().parse::<u32>().ok())
                                        .collect();
                                }
                                "masteryEffects" => {
                                    spec.mastery_effects = parse_mastery_effects(&val);
                                }
                                _ => {}
                            }
                        }
                        specs.push(spec);
                        if !is_empty {
                            in_spec = true;
                        }
                    }
                    "Socket" if in_spec => {
                        if let Some(spec) = specs.last_mut() {
                            let mut node_id = None;
                            let mut item_id = None;
                            for attr in e.attributes().flatten() {
                                let val = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "nodeId" => node_id = val.parse::<u32>().ok(),
                                    "itemId" => item_id = val.parse::<u32>().ok(),
                                    _ => {}
                                }
                            }
                            if let (Some(n), Some(i)) = (node_id, item_id) {
                                spec.sockets.push((n, i));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::End(ref e) if e.name().as_ref() == "Spec" => {
                in_spec = false;
            }
            Event::Eof => break,
            _ => {}
        }
    }

    Ok(BuildSummary {
        game,
        level,
        class_name,
        ascend_class_name,
        main_socket_group,
        bandit,
        pantheon_major,
        pantheon_minor,
        active_spec,
        specs,
        player_stats,
    })
}

fn parse_mastery_effects(raw: &str) -> Vec<(NodeId, u32)> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else {
            break;
        };
        let pair = &rest[..close];
        if let Some((a, b)) = pair.split_once(',') {
            if let (Ok(node), Ok(eff)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                out.push((node, eff));
            }
        }
        rest = &rest[close + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_poe1_and_poe2_build_summaries() {
        let poe1 = r#"<?xml version="1.0"?>
        <PathOfBuilding>
            <Build level="100" className="Marauder" ascendClassName="Juggernaut" mainSocketGroup="2" bandit="Eramir">
                <PlayerStat stat="Life" value="5420"/>
                <PlayerStat stat="CombinedDPS" value="1234567.5"/>
            </Build>
            <Tree activeSpec="1">
                <Spec treeVersion="3_29" classId="1" ascendClassId="1" nodes="10,20,30" masteryEffects="{4492,5356},{19050,7389}">
                    <Sockets><Socket nodeId="61834" itemId="8"/></Sockets>
                </Spec>
            </Tree>
        </PathOfBuilding>"#;
        let b = parse_build_summary(poe1).unwrap();
        assert_eq!(b.game, Game::Poe1);
        assert_eq!(b.level, 100);
        assert_eq!(b.class_name, "Marauder");
        assert_eq!(b.specs[0].nodes, vec![10, 20, 30]);
        assert_eq!(b.specs[0].mastery_effects, vec![(4492, 5356), (19050, 7389)]);
        assert_eq!(b.specs[0].sockets, vec![(61834, 8)]);
        assert_eq!(b.player_stats.get("Life"), Some(&5420.0));

        let poe2 = r#"<?xml version="1.0"?>
        <PathOfBuilding2>
            <Build level="98" className="Huntress" ascendClassName="Spirit Walker" mainSocketGroup="12"/>
            <Tree activeSpec="1"><Spec treeVersion="1_0" classId="2" ascendClassId="1" nodes="4,16"/></Tree>
        </PathOfBuilding2>"#;
        let b2 = parse_build_summary(poe2).unwrap();
        assert_eq!(b2.game, Game::Poe2);
        assert_eq!(b2.specs[0].nodes, vec![4, 16]);
    }
}
