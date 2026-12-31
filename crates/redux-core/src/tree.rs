use std::collections::VecDeque;
use std::path::Path;

use rustc_hash::{FxHashMap, FxHashSet};
use serde::Deserialize;

use crate::{Allocation, Error, Result, Routes};

pub type NodeId = u32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct NodeIdx(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeKind {
    Normal,
    Notable,
    Keystone,
    Socket,
    Mastery,
    ClassStart,
    AscendancyStart,
    OnlyImage,
}

#[derive(Clone, Copy, Debug)]
pub struct ExpansionJewelMeta {
    pub size: u8,
    pub index: u8,
    pub parent: Option<NodeId>,
    pub proxy: Option<NodeId>,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub string_id: Option<String>,
    pub name: String,
    pub kind: NodeKind,
    pub ascendancy: Option<String>,
    pub class_start_index: Option<u32>,
    pub expansion_jewel: Option<ExpansionJewelMeta>,
    pub pos: Option<(f64, f64)>,
    pub stats: Vec<String>,
    pub effect_options: FxHashMap<u32, Vec<String>>,
    /// The options of a passive that shows one of several texts, in the order of the tree.
    pub variant_names: Vec<(u32, String)>,
    pub class_options: FxHashMap<String, Vec<String>>,
    pub is_free_allocate: bool,
    pub apply_to_armour: bool,
    /// Part of the tree itself, unlike a stand-in for the passives a jewel adds.
    pub is_placed: bool,
    pub contains_jewel_socket: bool,
    /// The passives that must be allocated first.
    pub unlocked_by: Vec<NodeId>,
    /// The choice passive this one belongs to, and the option that shows it.
    pub variant_of: Option<(NodeId, Option<u32>)>,
    pub proxy_key: Option<String>,
    pub traits: NodeTraits,
    pub neighbors: Vec<NodeIdx>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeTraits {
    pub attribute: bool,
    pub campaign_reward: bool,
    pub choice: bool,
    pub choice_option: bool,
    /// The option of a passive that shows one of several texts, when it has any.
    pub first_variant: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct TreeAscendancy {
    pub id: u32,
    pub key: String,
    pub name: String,
    pub internal_id: Option<String>,
    /// The ascendancy whose passives this one uses.
    pub replaces: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TreeClass {
    pub id: u32,
    pub name: String,
    pub attributes: [Option<u32>; 3],
    pub ascendancies: Vec<TreeAscendancy>,
}

const POE2_CLASS_IDS: [(&str, u32); 7] = [("Witch", 1), ("Ranger", 2), ("Warrior", 6), ("Sorceress", 7), ("Huntress", 8), ("Mercenary", 9), ("Monk", 10)];

/// The id of a PoE2 class, for the oldest trees, which give none.
pub fn poe2_class_id(name: &str) -> Option<u32> {
    POE2_CLASS_IDS.iter().find(|(own, _)| *own == name).map(|(_, id)| *id)
}

#[derive(Clone, Debug)]
pub struct PassiveTree {
    /// The jewel sockets in the order the game numbers them.
    pub jewel_slots: Vec<NodeId>,
    pub classes: Vec<TreeClass>,
    pub secondary_ascendancies: Vec<TreeAscendancy>,
    nodes: Vec<Node>,
    by_id: FxHashMap<NodeId, NodeIdx>,
    by_string_id: FxHashMap<String, NodeIdx>,
    by_notable_name: FxHashMap<String, NodeIdx>,
    by_keystone_name: FxHashMap<String, NodeIdx>,
    by_ascendancy_notable_name: FxHashMap<String, NodeIdx>,
    class_starts: FxHashMap<u32, NodeIdx>,
    class_starts_by_name: FxHashMap<String, NodeIdx>,
}

fn orbit_angle(nodes_in_orbit: u32, index: usize) -> f64 {
    const SIXTEEN: [f64; 16] =
        [0.0, 30.0, 45.0, 60.0, 90.0, 120.0, 135.0, 150.0, 180.0, 210.0, 225.0, 240.0, 270.0, 300.0, 315.0, 330.0];
    let degrees = match nodes_in_orbit {
        16 => SIXTEEN[index % 16],
        40 => {
            let (quarter, step) = (index % 40 / 10, index % 10);
            let within = match step {
                0..=4 => step as f64 * 10.0,
                5 => 45.0,
                _ => (step - 1) as f64 * 10.0,
            };
            quarter as f64 * 90.0 + within
        }
        count => 360.0 * index as f64 / f64::from(count.max(1)),
    };
    degrees.to_radians()
}

#[derive(Deserialize)]
struct RawTree {
    nodes: FxHashMap<String, RawNode>,
    #[serde(default, rename = "jewelSlots")]
    jewel_slots: Vec<NodeId>,
    #[serde(default)]
    classes: Vec<RawClassMeta>,
    #[serde(default)]
    alternate_ascendancies: Vec<RawAscendancy>,
    #[serde(default)]
    groups: Option<serde_json::Value>,
    #[serde(default)]
    constants: Option<RawConstants>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawConstants {
    #[serde(default)]
    orbit_radii: Vec<f64>,
    #[serde(default)]
    skills_per_orbit: Vec<u32>,
}

#[derive(Deserialize)]
struct RawClassMeta {
    #[serde(default)]
    name: String,
    #[serde(rename = "integerId")]
    integer_id: Option<u32>,
    base_str: Option<u32>,
    base_dex: Option<u32>,
    base_int: Option<u32>,
    #[serde(default)]
    ascendancies: Vec<RawAscendancy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAscendancy {
    id: Option<String>,
    #[serde(default)]
    name: String,
    internal_id: Option<String>,
    replace: Option<String>,
}

fn ascendancies(raw: &[RawAscendancy]) -> Vec<TreeAscendancy> {
    let read = |(own, id): (&RawAscendancy, u32)| TreeAscendancy {
        id,
        key: own.id.clone().unwrap_or_else(|| own.name.clone()),
        name: own.name.clone(),
        internal_id: own.internal_id.clone(),
        replaces: own.replace.clone(),
    };
    raw.iter().zip(1..).map(read).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNode {
    skill: Option<u32>,
    string_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    stats: Vec<String>,
    ascendancy_name: Option<String>,
    class_start_index: Option<u32>,
    #[serde(default)]
    classes_start: Vec<String>,
    #[serde(default)]
    is_notable: bool,
    #[serde(default)]
    is_keystone: bool,
    #[serde(default)]
    is_jewel_socket: bool,
    #[serde(default)]
    is_mastery: bool,
    #[serde(default)]
    is_ascendancy_start: bool,
    #[serde(default)]
    is_free_allocate: bool,
    #[serde(default)]
    apply_to_armour: bool,
    #[serde(default)]
    is_attribute: bool,
    #[serde(default)]
    is_campaign_reward: bool,
    #[serde(default)]
    is_multiple_choice: bool,
    #[serde(default)]
    is_multiple_choice_variant: bool,
    #[serde(default)]
    is_multiple_choice_option: bool,
    #[serde(default)]
    is_only_image: bool,
    #[serde(default)]
    is_proxy: bool,
    #[serde(default)]
    proxy_key: Option<String>,
    #[serde(default)]
    contain_jewel_socket: bool,
    #[serde(default)]
    unlock_constraint: Option<RawUnlock>,
    #[serde(default)]
    variant_requirement: Option<RawVariant>,
    #[serde(default)]
    is_blighted: bool,
    #[serde(default)]
    options: Option<serde_json::Value>,
    #[serde(default)]
    mastery_effects: Vec<RawMasteryEffect>,
    #[serde(default)]
    connections: Vec<RawConnection>,
    #[serde(default, rename = "out")]
    out_edges: Vec<String>,
    #[serde(default, rename = "in")]
    in_edges: Vec<String>,
    #[serde(default)]
    expansion_jewel: Option<RawExpansionJewel>,
    #[serde(default)]
    group: Option<u32>,
    #[serde(default)]
    orbit: Option<usize>,
    #[serde(default)]
    orbit_index: Option<u32>,
}

#[derive(Deserialize)]
struct RawUnlock {
    #[serde(default)]
    nodes: Vec<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVariant {
    node_id: u32,
    effect_id: Option<u32>,
}

#[derive(Deserialize)]
struct RawExpansionJewel {
    size: u8,
    index: u8,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    proxy: Option<String>,
}

#[derive(Deserialize)]
struct RawMasteryEffect {
    effect: u32,
    #[serde(default)]
    stats: Vec<String>,
}

#[derive(Deserialize)]
struct RawConnection {
    id: u32,
}

impl PassiveTree {
    pub fn from_json_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_json_str(&text)
    }

    pub fn from_json_str(json: &str) -> Result<Self> {
        let mut raw: RawTree = serde_json::from_str(json)?;
        let mut group_pos: FxHashMap<u32, (f64, f64)> = FxHashMap::default();
        let is_proxy = |group: &serde_json::Value| group.get("isProxy").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let proxy_groups: FxHashSet<u32> = match &raw.groups {
            Some(serde_json::Value::Object(map)) => map.iter().filter(|(_, v)| is_proxy(v)).filter_map(|(k, _)| k.parse().ok()).collect(),
            Some(serde_json::Value::Array(list)) => list.iter().zip(1..).filter(|(v, _)| is_proxy(v)).map(|(_, id)| id).collect(),
            _ => FxHashSet::default(),
        };
        if let Some(gval) = &raw.groups {
            match gval {
                serde_json::Value::Object(map) => {
                    for (k, v) in map {
                        if let (Ok(gid), Some(x), Some(y)) = (
                            k.parse::<u32>(),
                            v.get("x").and_then(serde_json::Value::as_f64),
                            v.get("y").and_then(serde_json::Value::as_f64),
                        ) {
                            group_pos.insert(gid, (x, y));
                        }
                    }
                }
                serde_json::Value::Array(arr) => {
                    for (idx, v) in arr.iter().enumerate() {
                        if let (Some(x), Some(y)) = (
                            v.get("x").and_then(serde_json::Value::as_f64),
                            v.get("y").and_then(serde_json::Value::as_f64),
                        ) {
                            group_pos.insert(idx as u32 + 1, (x, y));
                        }
                    }
                }
                _ => {}
            }
        }
        let orbit_radii = raw
            .constants
            .as_ref()
            .filter(|c| !c.orbit_radii.is_empty())
            .map(|c| c.orbit_radii.clone())
            .unwrap_or_else(|| vec![0.0, 82.0, 162.0, 335.0, 493.0, 662.0, 846.0]);
        let skills_per_orbit = raw
            .constants
            .as_ref()
            .filter(|c| !c.skills_per_orbit.is_empty())
            .map(|c| c.skills_per_orbit.clone())
            .unwrap_or_else(|| vec![1, 6, 16, 16, 40, 72, 72]);

        let mut entries: Vec<(NodeId, RawNode)> = Vec::with_capacity(raw.nodes.len());
        for (k, node) in raw.nodes {
            if k == "root" {
                continue;
            }
            let id = node
                .skill
                .or_else(|| k.parse::<u32>().ok())
                .ok_or_else(|| Error::InvalidData(format!("invalid node key '{k}'")))?;
            entries.push((id, node));
        }
        entries.sort_unstable_by_key(|(id, _)| *id);

        if raw.classes.iter().any(|class| class.name == "Monk") {
            for class in raw.classes.iter_mut().filter(|class| class.integer_id.is_none()) {
                class.integer_id = poe2_class_id(&class.name);
            }
        }

        let mut class_name_to_id: FxHashMap<String, u32> = FxHashMap::default();
        for (i, cls) in raw.classes.iter().enumerate() {
            let cid = cls.integer_id.unwrap_or(i as u32);
            if !cls.name.is_empty() {
                class_name_to_id.insert(cls.name.clone(), cid);
            }
        }

        let mut nodes = Vec::with_capacity(entries.len());
        let mut by_id = FxHashMap::with_capacity_and_hasher(entries.len(), Default::default());
        let mut by_string_id = FxHashMap::default();
        let mut by_notable_name = FxHashMap::default();
        let mut by_keystone_name = FxHashMap::default();
        let mut by_ascendancy_notable_name = FxHashMap::default();
        let mut class_starts = FxHashMap::default();
        let mut class_starts_by_name = FxHashMap::default();

        for (i, (id, raw_node)) in entries.iter().enumerate() {
            let idx = NodeIdx(i as u32);
            by_id.insert(*id, idx);
            if let Some(sid) = &raw_node.string_id {
                by_string_id.insert(sid.clone(), idx);
            }
            if let Some(cls) = raw_node.class_start_index {
                class_starts.insert(cls, idx);
            }
            for cname in &raw_node.classes_start {
                class_starts_by_name.insert(cname.clone(), idx);
                if let Some(&cid) = class_name_to_id.get(cname) {
                    class_starts.insert(cid, idx);
                }
            }
            let is_class_start =
                raw_node.class_start_index.is_some() || !raw_node.classes_start.is_empty();
            let kind = if is_class_start {
                NodeKind::ClassStart
            } else if raw_node.is_ascendancy_start {
                NodeKind::AscendancyStart
            } else if raw_node.is_only_image {
                NodeKind::OnlyImage
            } else if raw_node.is_keystone {
                NodeKind::Keystone
            } else if raw_node.is_mastery {
                NodeKind::Mastery
            } else if raw_node.is_jewel_socket {
                NodeKind::Socket
            } else if raw_node.is_notable {
                NodeKind::Notable
            } else {
                NodeKind::Normal
            };
            let variants = raw_node.options.as_ref().filter(|_| raw_node.is_multiple_choice_variant).and_then(serde_json::Value::as_array);
            let variant = |option: &serde_json::Value| {
                let id = u32::try_from(option.get("effectId")?.as_u64()?).ok()?;
                Some((id, option.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_string()))
            };
            let variant_names: Vec<(u32, String)> = variants.into_iter().flatten().filter_map(variant).collect();
            let first_variant = variant_names.first().map(|(id, _)| *id);
            let mut effect_options = FxHashMap::default();
            let mut class_options = FxHashMap::default();
            if let Some(opts) = &raw_node.options {
                match opts {
                    serde_json::Value::Array(arr) => {
                        for item in arr {
                            let id_val = item
                                .get("effectId")
                                .or_else(|| item.get("id"))
                                .and_then(serde_json::Value::as_u64);
                            let stats_vec: Vec<String> = item
                                .get("stats")
                                .and_then(serde_json::Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(serde_json::Value::as_str)
                                        .map(|s| s.trim()).filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default();
                            if let Some(eid) = id_val {
                                if !stats_vec.is_empty() {
                                    effect_options.insert(eid as u32, stats_vec);
                                }
                            }
                        }
                    }
                    serde_json::Value::Object(map) => {
                        for (k, v) in map {
                            let stats_vec: Vec<String> = v
                                .get("stats")
                                .and_then(serde_json::Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(serde_json::Value::as_str)
                                        .map(|s| s.trim()).filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default();
                            if !stats_vec.is_empty() {
                                class_options.insert(k.to_ascii_lowercase(), stats_vec.clone());
                                if let Some(eid) = v.get("id").and_then(serde_json::Value::as_u64) {
                                    effect_options.insert(eid as u32, stats_vec);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            for eff in &raw_node.mastery_effects {
                let split: Vec<String> = eff
                    .stats
                    .iter()
                    .map(|s| s.trim()).filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                effect_options.insert(eff.effect, split);
            }
            if kind == NodeKind::Notable && !raw_node.name.is_empty() && raw_node.ascendancy_name.is_none() {
                // PoB keeps the later node when two notables share a name.
                by_notable_name.insert(raw_node.name.to_ascii_lowercase(), idx);
            } else if (kind == NodeKind::Notable
                || raw_node.is_multiple_choice_option
                || (raw_node.ascendancy_name.as_deref() == Some("Ascendant") && kind == NodeKind::Normal))
                && !raw_node.name.is_empty()
            {
                by_ascendancy_notable_name
                    .entry(raw_node.name.to_ascii_lowercase())
                    .or_insert(idx);
            } else if kind == NodeKind::Keystone && !raw_node.name.is_empty() {
                by_keystone_name
                    .entry(raw_node.name.to_ascii_lowercase())
                    .or_insert(idx);
            }
            let expansion_jewel = raw_node.expansion_jewel.as_ref().map(|ej| ExpansionJewelMeta {
                size: ej.size,
                index: ej.index,
                parent: ej.parent.as_deref().and_then(|s| s.parse::<u32>().ok()),
                proxy: ej.proxy.as_deref().and_then(|s| s.parse::<u32>().ok()),
            });
            // A jewel's radius reaches neither stand-ins for cluster jewel passives nor blighted passives.
            let on_map = raw_node.group.filter(|_| !raw_node.is_proxy && !raw_node.is_blighted);
            let pos = on_map.and_then(|gid| {
                let &(gx, gy) = group_pos.get(&gid)?;
                let orb = raw_node.orbit.unwrap_or(0);
                let oidx = raw_node.orbit_index.unwrap_or(0);
                let rad = orbit_radii.get(orb).copied().unwrap_or(0.0);
                let angle = orbit_angle(skills_per_orbit.get(orb).copied().unwrap_or(1), oidx as usize);
                Some((gx + rad * angle.sin(), gy - rad * angle.cos()))
            });
            nodes.push(Node {
                id: *id,
                string_id: raw_node.string_id.clone(),
                name: raw_node.name.clone(),
                kind,
                ascendancy: raw_node.ascendancy_name.clone(),
                class_start_index: raw_node.class_start_index,
                expansion_jewel,
                pos,
                stats: raw_node
                    .stats
                    .iter()
                    .map(|s| s.trim()).filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                effect_options,
                variant_names,
                class_options,
                is_free_allocate: raw_node.is_free_allocate,
                apply_to_armour: raw_node.apply_to_armour,
                is_placed: raw_node.group.map_or(raw.groups.is_none(), |group| !proxy_groups.contains(&group)) && !raw_node.is_proxy,
                contains_jewel_socket: raw_node.contain_jewel_socket,
                unlocked_by: raw_node.unlock_constraint.as_ref().map(|own| own.nodes.clone()).unwrap_or_default(),
                variant_of: raw_node.variant_requirement.as_ref().map(|own| (own.node_id, own.effect_id)),
                proxy_key: raw_node.proxy_key.clone(),
                traits: NodeTraits {
                    attribute: raw_node.is_attribute,
                    campaign_reward: raw_node.is_campaign_reward,
                    choice: raw_node.is_multiple_choice,
                    choice_option: raw_node.is_multiple_choice_option,
                    first_variant,
                },
                neighbors: Vec::new(),
            });
        }

        // PoE2 stores directed `connections`, PoE1 stores `in`/`out`; normalize to undirected edges.
        for (i, (_, raw_node)) in entries.iter().enumerate() {
            let from = NodeIdx(i as u32);
            let mut add_edge = |target_id: NodeId| {
                let Some(&to) = by_id.get(&target_id) else {
                    return;
                };
                if from == to {
                    return;
                }
                if !nodes[from.0 as usize].neighbors.contains(&to) {
                    nodes[from.0 as usize].neighbors.push(to);
                }
                if !nodes[to.0 as usize].neighbors.contains(&from) {
                    nodes[to.0 as usize].neighbors.push(from);
                }
            };
            for c in &raw_node.connections {
                add_edge(c.id);
            }
            for s in raw_node.out_edges.iter().chain(raw_node.in_edges.iter()) {
                if let Ok(target_id) = s.parse::<u32>() {
                    add_edge(target_id);
                }
            }
        }

        for node in &mut nodes {
            node.neighbors.sort_unstable();
        }

        let own_attributes = |class: &RawClassMeta| [class.base_str, class.base_dex, class.base_int];
        let classes = raw.classes.iter().zip(0..).map(|(class, index)| TreeClass {
            id: class.integer_id.unwrap_or(index),
            name: class.name.clone(),
            attributes: own_attributes(class),
            ascendancies: ascendancies(&class.ascendancies),
        });
        let mut classes: Vec<TreeClass> = classes.collect();
        classes.sort_by_key(|class| class.id);
        let mut secondary_ascendancies = ascendancies(&raw.alternate_ascendancies);
        // No player can get these any more, so PoB hides them.
        secondary_ascendancies.retain(|own| !matches!(own.key.as_str(), "Warden" | "Warlock" | "Primalist"));
        Ok(Self {
            jewel_slots: raw.jewel_slots,
            classes,
            secondary_ascendancies,
            nodes,
            by_id,
            by_string_id,
            by_notable_name,
            by_keystone_name,
            by_ascendancy_notable_name,
            class_starts,
            class_starts_by_name,
        })
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node_distance(&self, a: NodeId, b: NodeId) -> Option<f64> {
        // Sockets that belong to a cluster jewel sit away from the main tree and reach nothing on it.
        let on_tree = |id| self.node_by_id(id).filter(|n| n.expansion_jewel.is_none_or(|e| e.size == 2));
        let pa = on_tree(a)?.pos?;
        let pb = on_tree(b)?.pos?;
        Some(((pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2)).sqrt())
    }

    pub fn idx(&self, id: NodeId) -> Option<NodeIdx> {
        self.by_id.get(&id).copied()
    }

    pub fn idx_by_string_id(&self, string_id: &str) -> Option<NodeIdx> {
        self.by_string_id.get(string_id).copied()
    }

    pub fn node(&self, idx: NodeIdx) -> &Node {
        &self.nodes[idx.0 as usize]
    }

    pub fn node_by_id(&self, id: NodeId) -> Option<&Node> {
        self.idx(id).map(|i| self.node(i))
    }

    pub fn notable_by_name(&self, name: &str) -> Option<&Node> {
        self.by_notable_name
            .get(&name.trim().to_ascii_lowercase())
            .map(|&idx| self.node(idx))
    }

    pub fn ascendancy_notable_by_name(&self, name: &str) -> Option<&Node> {
        self.by_ascendancy_notable_name
            .get(&name.trim().to_ascii_lowercase())
            .map(|&idx| self.node(idx))
    }

    pub fn keystone_by_name(&self, name: &str) -> Option<&Node> {
        self.by_keystone_name
            .get(&name.trim().to_ascii_lowercase())
            .map(|&idx| self.node(idx))
    }

    pub fn class_start(&self, class_id: u32) -> Option<NodeIdx> {
        self.class_starts.get(&class_id).copied()
    }

    pub fn class_start_by_name(&self, name: &str) -> Option<NodeIdx> {
        self.class_starts_by_name.get(name).copied()
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The shortest route from the allocated passives, the first new passive first.
    pub fn shortest_path(&self, allocated: &FxHashSet<NodeIdx>, target: NodeIdx) -> Option<Vec<NodeIdx>> {
        let taken = allocated.iter().map(|&idx| (self.node(idx).id, 0)).collect();
        let mut path = Routes::new(self, &Allocation { taken, ..Default::default() }).path(self.node(target).id)?;
        path.reverse();
        Some(path.into_iter().filter_map(|id| self.idx(id)).collect())
    }

    pub fn dependents_if_removed(
        &self,
        root: NodeIdx,
        allocated: &FxHashSet<NodeIdx>,
        remove: NodeIdx,
    ) -> Vec<NodeIdx> {
        if remove == root || !allocated.contains(&remove) {
            return Vec::new();
        }
        let mut reachable = FxHashSet::default();
        let mut queue = VecDeque::new();
        if allocated.contains(&root) {
            reachable.insert(root);
            queue.push_back(root);
        }
        while let Some(curr) = queue.pop_front() {
            for &next in &self.nodes[curr.0 as usize].neighbors {
                if next == remove || !allocated.contains(&next) || !reachable.insert(next) {
                    continue;
                }
                queue.push_back(next);
            }
        }
        let mut dropped: Vec<NodeIdx> = allocated
            .iter()
            .copied()
            .filter(|n| !reachable.contains(n))
            .collect();
        dropped.sort_unstable();
        dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JSON: &str = r#"{
        "nodes": {
            "1": { "skill": 1, "name": "Start", "classStartIndex": 0, "connections": [{"id": 2}] },
            "2": { "skill": 2, "name": "Node A", "connections": [{"id": 3}] },
            "3": { "skill": 3, "name": "Node B", "isNotable": true, "connections": [{"id": 4}] },
            "4": { "skill": 4, "name": "Node C", "connections": [] }
        }
    }"#;

    #[test]
    fn computes_shortest_path_and_dependents() {
        let tree = PassiveTree::from_json_str(SAMPLE_JSON).unwrap();
        let n1 = tree.idx(1).unwrap();
        let n2 = tree.idx(2).unwrap();
        let n3 = tree.idx(3).unwrap();
        let n4 = tree.idx(4).unwrap();

        let mut alloc = FxHashSet::default();
        alloc.insert(n1);
        assert_eq!(tree.shortest_path(&alloc, n4).unwrap(), vec![n2, n3, n4]);

        alloc.extend([n2, n3, n4]);
        assert_eq!(tree.dependents_if_removed(n1, &alloc, n3), vec![n3, n4]);
    }

    #[test]
    fn stand_ins_and_blighted_passives_are_out_of_reach() {
        let node = |id: u32, more: &str| format!(r#""{id}": {{ "skill": {id}, "name": "Node", "group": 1, "orbit": 0 {more} }}"#);
        let nodes = [node(1, ""), node(2, ""), node(3, r#", "isProxy": true"#), node(4, r#", "isBlighted": true"#)].join(",");
        let tree = PassiveTree::from_json_str(&format!(r#"{{ "groups": {{ "1": {{ "x": 5, "y": 5 }} }}, "nodes": {{ {nodes} }} }}"#)).unwrap();
        assert_eq!([2, 3, 4].map(|id| tree.node_distance(1, id)), [Some(0.0), None, None]);
    }

    #[test]
    fn loads_real_poe2_and_poe1_trees_when_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe2 = root.join("trees/poe2/1_0/tree.json");
        if poe2.is_file() {
            let t = PassiveTree::from_json_file(&poe2).unwrap();
            assert!(t.len() > 5000);
        }
        let poe1 = root.join("src-tauri/resources/pob1/TreeData/3_30/tree.json");
        if poe1.is_file() {
            let t = PassiveTree::from_json_file(&poe1).unwrap();
            assert!(t.len() > 3000);
            assert!(t.class_start(0).is_some());
        }
    }
}
