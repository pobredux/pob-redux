use redux_calc::ClusterParts;
use redux_core::{Build, Item, NodeId, Result};
use redux_data::words::{ClusterSkill, ClusterWords};

use super::nodes::{Shown, ShownTree};
use super::tree_words::{NodeType, NodeWords, Orbits};
use super::Read;
use crate::ReduxEngine;

/// The passives that one jewel adds to the PoE1 tree.
pub(super) struct Cluster {
    pub nodes: Vec<Placed>,
    pub centre: (f64, f64),
    pub orbits: Vec<u32>,
}

pub(super) struct Placed {
    pub shown: Shown,
    pub at: (f64, f64),
    pub links: Vec<NodeId>,
    pub is_socket: bool,
}

const TILTED: [f64; 16] = [0.0, 30.0, 45.0, 60.0, 90.0, 120.0, 135.0, 150.0, 180.0, 210.0, 225.0, 240.0, 270.0, 300.0, 315.0, 330.0];
const FROM_12: [u32; 12] = [0, 1, 3, 4, 5, 7, 8, 9, 11, 12, 13, 15];
const FROM_6: [u32; 6] = [0, 3, 5, 8, 11, 13];

/// A place on the ring of a jewel as a place on an orbit of the tree.
fn orbit_place(place: u32, ring: u32, orbit: u32) -> u32 {
    let own = match (ring, orbit) {
        (12, 16) => FROM_12.get(place as usize),
        (6, 16) => FROM_6.get(place as usize),
        _ => None,
    };
    own.copied().unwrap_or(if ring == orbit { place } else { place * orbit / ring.max(1) })
}

pub(super) fn place_on(orbits: &Orbits, orbit: usize, place: u32, (x, y): (f64, f64)) -> (f64, f64) {
    let count = orbits.skills_per_orbit.get(orbit).copied().unwrap_or(1).max(1);
    let degrees = if count == 16 { TILTED.get(place as usize).copied().unwrap_or(0.0) } else { 360.0 * f64::from(place) / f64::from(count) };
    let radius = orbits.orbit_radii.get(orbit).copied().unwrap_or(0.0);
    let angle = degrees.to_radians();
    (x + angle.sin() * radius, y - angle.cos() * radius)
}

const NOTHING_ICON: &str = "Art/2DArt/SkillIcons/passives/MasteryBlank.png";

fn skill_of<'w>(jewel: &Item, size: u32, words: &'w ClusterWords) -> Option<&'w ClusterSkill> {
    let grants: Vec<&str> = jewel.all_mod_lines().filter_map(|line| line.text.trim().strip_prefix("Added Small Passive Skills grant: ")).collect();
    let same = |skill: &&ClusterSkill| skill.size == size && skill.lines.iter().map(String::as_str).eq(grants.iter().copied());
    words.skills.iter().find(same)
}

pub(super) fn clusters(read: &Read, on: &ShownTree) -> Result<Vec<Cluster>> {
    let words = read.engine.words().clusters()?;
    let parts = redux_calc::cluster_parts(read.build, on.tree, Some(read.engine.bases()));
    let mut out: Vec<Cluster> = parts.iter().filter_map(|part| cluster(read, on, part, words)).collect();
    let entries: Vec<(NodeId, NodeId)> = parts.iter().map(|part| (part.parent, first_of(part))).collect();
    for (parent, first) in entries {
        for node in out.iter_mut().flat_map(|own| &mut own.nodes) {
            if node.shown.id == parent {
                node.links.push(first);
            }
        }
    }
    out.extend(read.build.active_jewels().into_iter().filter(|(_, jewel)| jewel.base_name == "Mycelium Core").filter_map(|(socket, jewel)| growth(on, socket, jewel, words)));
    Ok(out)
}

/// A passive of a cluster jewel, and its place on the orbit as the game counts it.
pub(crate) struct ClusterPlace {
    pub proxy: NodeId,
    pub id: NodeId,
    pub orbit_index: u32,
    pub is_keystone: bool,
}

pub(crate) fn cluster_places(engine: &ReduxEngine, build: &Build) -> Result<Vec<ClusterPlace>> {
    let Some(spec) = build.active_spec_ref() else { return Ok(Vec::new()) };
    let version = spec.tree_version.as_deref().unwrap_or_else(|| engine.newest_tree());
    let path = engine.tree_file(version).ok_or_else(|| super::wrong(format!("unknown tree version {version}")))?;
    let (tree, words) = (engine.tree_for_spec(spec), engine.words().tree(version, path)?);
    let orbits = &words.orbits;
    let offsets = &engine.words().clusters()?.offsets;
    let mut out = Vec::new();
    for part in redux_calc::cluster_parts(build, tree, Some(engine.bases())) {
        let Some(proxy) = tree.node_by_id(part.parent).and_then(|own| own.expansion_jewel?.proxy) else { continue };
        if part.keystone.is_some() {
            out.push(ClusterPlace { proxy, id: part.first_id, orbit_index: 1, is_keystone: true });
            continue;
        }
        let ring = if part.size == 0 { 6 } else { 12 };
        let count = orbits.skills_per_orbit.get(part.size as usize + 1).copied().unwrap_or(ring);
        let from = offsets.get(&proxy).map_or(0, |own| own[part.size as usize]);
        let own = part.notables.iter().map(|&(at, _)| at).chain(part.small.iter().copied()).map(|at| (at, part.first_id + at));
        let place = |(at, id)| ClusterPlace { proxy, id, orbit_index: orbit_place((at + from) % ring, ring, count), is_keystone: false };
        out.extend(own.chain(part.sockets.iter().copied()).map(place));
    }
    Ok(out)
}

fn first_of(part: &ClusterParts) -> NodeId {
    let ring = part.notables.iter().map(|&(at, _)| (at, part.first_id + at)).chain(part.small.iter().map(|&at| (at, part.first_id + at)));
    ring.chain(part.sockets.iter().copied()).min().map_or(part.first_id, |(_, id)| id)
}

fn cluster(read: &Read, on: &ShownTree, part: &ClusterParts, words: &ClusterWords) -> Option<Cluster> {
    let spec = on.spec;
    let jewel = read.build.items.get(spec.jewel_sockets.get(&part.parent)?)?;
    let proxy = on.tree.node_by_id(part.parent)?.expansion_jewel?.proxy?;
    let centre = *on.words.groups.get(&on.words.nodes.get(&proxy)?.group?)?;
    let orbits = &on.words.orbits;
    let plain = |id: NodeId, from: NodeId, kind: NodeType| {
        let own = on.words.nodes.get(&from)?;
        Some(Shown { kind, overlay: on.words.overlays.get(kind.name()).cloned(), reminder: None, effect: None, ascendancy: None, ..on.words.plain(id, own, false) })
    };
    let made = |id: NodeId, kind: NodeType, name: &str, icon: Option<&str>, lines: Vec<String>| Shown {
        id,
        kind,
        name: name.to_string(),
        icon: icon.map(str::to_string),
        overlay: on.words.overlays.get(kind.name()).cloned(),
        lines,
        ..Shown::default()
    };
    if let Some(keystone) = part.keystone {
        let shown = plain(part.first_id, keystone, NodeType::Keystone)?;
        let node = Placed { shown, at: place_on(orbits, 0, 1, centre), links: vec![part.parent], is_socket: false };
        return Some(Cluster { nodes: vec![node], centre, orbits: Vec::new() });
    }
    let skill = skill_of(jewel, part.size, words);
    let orbit = part.size as usize + 1;
    let ring = if part.size == 0 { 6 } else { 12 };
    let count = orbits.skills_per_orbit.get(orbit).copied().unwrap_or(ring);
    let from = words.offsets.get(&proxy).map_or(0, |own| own[part.size as usize]);
    let mut nodes: Vec<(u32, Shown)> = Vec::new();
    for &(at, id) in &part.sockets {
        let own = on.words.nodes.get(&id)?;
        let shown = made(id, NodeType::Socket, &own.name, own.icon.as_deref(), Vec::new());
        nodes.push((at, Shown { reminder: Some(Vec::new()), ..shown }));
    }
    for &(at, id) in &part.notables {
        nodes.push((at, plain(part.first_id + at, id, NodeType::Notable)?));
    }
    let added = jewel.all_mod_lines().filter_map(|line| line.text.trim().strip_prefix("Added Small Passive Skills also grant: "));
    let added: Vec<String> = added.map(str::to_string).collect();
    let stronger = |line: &str| line.strip_prefix("Added Small Passive Skills have ")?.strip_suffix("% increased Effect")?.parse().ok();
    let added_effect = jewel.all_mod_lines().find_map(|line| stronger(line.text.trim()));
    for &at in &part.small {
        let lines = skill.map(|own| own.lines.clone()).unwrap_or_default().into_iter().chain(added.iter().cloned()).collect();
        let (name, icon) = skill.map_or(("Nothingness", Some(NOTHING_ICON)), |own| (own.name.as_str(), own.icon.as_deref()));
        nodes.push((at, Shown { added_effect, ..made(part.first_id + at, NodeType::Normal, name, icon, lines) }));
    }
    let mut order: Vec<(u32, NodeId)> = nodes.iter().map(|(at, shown)| (*at, shown.id)).collect();
    order.sort_unstable();
    let mut links: Vec<(NodeId, NodeId)> = order.windows(2).map(|pair| (pair[0].1, pair[1].1)).collect();
    if let (Some(first), Some(last)) = (order.first(), order.last()) {
        if part.size > 0 && first != last {
            links.push((first.1, last.1));
        }
        links.push((first.1, part.parent));
    }
    let joined = |id: NodeId| links.iter().filter_map(|&(a, b)| if a == id { Some(b) } else { (b == id).then_some(a) }).collect();
    let mut placed: Vec<Placed> = nodes
        .into_iter()
        .map(|(at, shown)| Placed {
            at: place_on(orbits, orbit, orbit_place((at + from) % ring, ring, count), centre),
            links: joined(shown.id),
            is_socket: shown.kind == NodeType::Socket,
            shown,
        })
        .collect();
    let mut used = vec![orbit as u32];
    if let Some(icon) = skill.and_then(|own| own.mastery_icon.as_deref()) {
        used.insert(0, 0);
        let shown = made(part.first_id + 12, NodeType::Mastery, "Nothingness", Some(icon), Vec::new());
        placed.push(Placed { shown, at: place_on(orbits, 0, 0, centre), links: Vec::new(), is_socket: false });
    }
    Some(Cluster { nodes: placed, centre, orbits: used })
}

/// The passives that a Putrid Seed grows around its socket.
fn growth(on: &ShownTree, socket: NodeId, jewel: &Item, words: &ClusterWords) -> Option<Cluster> {
    let nodes = on.tree.nodes();
    let around = |node: &redux_core::Node| node.neighbors.iter().map(|&at| on.tree.node(at)).collect::<Vec<_>>();
    let parent = on.tree.node_by_id(socket)?;
    let key = around(parent).into_iter().find_map(|node| node.proxy_key.as_deref().filter(|key| key.starts_with("Blightcore")))?;
    let anointed: Vec<&str> = jewel.all_mod_lines().filter_map(|line| line.text.trim().strip_prefix("1 Added Passive Skill is ")).collect();
    let grown = nodes.iter().filter(|node| node.proxy_key.as_deref() == Some(key)).filter_map(|node| {
        let own: &NodeWords = on.words.nodes.get(&node.id)?;
        let mut shown = on.words.plain(node.id, own, false);
        let becomes = words.growths.get(&node.id).and_then(|index| anointed.get(index.checked_sub(1)?)).and_then(|name| on.tree.notable_by_name(name));
        if let Some(notable) = becomes.and_then(|notable| on.words.nodes.get(&notable.id)) {
            shown.name = notable.name.clone();
            shown.icon = notable.icon.clone();
            shown.lines = vec![format!("Allocates {}", notable.name)];
        }
        let links = around(node).into_iter().filter(|other| other.id == socket || other.proxy_key.as_deref() == Some(key)).map(|other| other.id).collect();
        Some(Placed { shown, at: node.pos?, links, is_socket: false })
    });
    Some(Cluster { nodes: grown.collect(), centre: parent.pos?, orbits: Vec::new() })
}
