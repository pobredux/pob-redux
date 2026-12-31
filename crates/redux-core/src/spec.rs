use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

use crate::{Error, NodeId, NodeIdx, PassiveTree, Result};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum AttributeChoice {
    Str,
    Dex,
    Int,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NodeOverride {
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub unread: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PassiveSpec {
    pub title: Option<String>,
    pub tree_version: Option<String>,
    pub class_id: u32,
    pub ascend_class_id: u32,
    pub secondary_ascend_class_id: Option<u32>,
    pub allocated: FxHashSet<NodeId>,
    pub weapon_set_nodes: [FxHashSet<NodeId>; 3],
    pub mastery_effects: FxHashMap<NodeId, u32>,
    pub variant_overrides: FxHashMap<NodeId, u32>,
    pub attribute_overrides: FxHashMap<NodeId, AttributeChoice>,
    #[serde(default)]
    pub node_overrides: FxHashMap<NodeId, NodeOverride>,
    pub jewel_sockets: FxHashMap<NodeId, u32>,
    #[serde(default)]
    pub unread: crate::Unread,
    /// The order in which the passives are taken, for a tree that has one.
    #[serde(default)]
    pub path: Option<Vec<PathStep>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathStep {
    pub id: NodeId,
    pub set: u32,
    pub remove: bool,
}

impl PassiveSpec {
    pub fn distance_to_class_start(
        &self,
        tree: &PassiveTree,
        socket: NodeId,
        cluster_links: &FxHashMap<NodeId, Vec<NodeId>>,
    ) -> u32 {
        (self.path_to_class_start(tree, socket, cluster_links).len() as u32).saturating_sub(1)
    }

    pub fn path_to_class_start(
        &self,
        tree: &PassiveTree,
        socket: NodeId,
        cluster_links: &FxHashMap<NodeId, Vec<NodeId>>,
    ) -> Vec<NodeId> {
        let Some(target) = tree.class_start(self.class_id).map(|start| tree.node(start).id) else {
            return Vec::new();
        };
        let mut reached_from: FxHashMap<NodeId, NodeId> = FxHashMap::from_iter([(socket, socket)]);
        let mut queue = std::collections::VecDeque::from([socket]);
        while let Some(id) = queue.pop_front() {
            let node = tree.node_by_id(id);
            let on_tree = node.iter().flat_map(|n| &n.neighbors).map(|&next| tree.node(next).id);
            for next in on_tree.chain(cluster_links.get(&id).into_iter().flatten().copied()) {
                if next == target {
                    let previous = |&at: &NodeId| (at != socket).then(|| reached_from[&at]);
                    return std::iter::successors(Some(id), previous).collect();
                }
                let is_start = tree.node_by_id(next).is_some_and(|n| n.class_start_index.is_some());
                if node.is_none_or(|n| n.kind != crate::NodeKind::Mastery)
                    && !is_start
                    && self.allocated.contains(&next)
                    && !reached_from.contains_key(&next)
                {
                    reached_from.insert(next, id);
                    queue.push_back(next);
                }
            }
        }
        Vec::new()
    }

    pub fn from_node_ids(
        class_id: u32,
        ascend_class_id: u32,
        nodes: impl IntoIterator<Item = NodeId>,
    ) -> Self {
        Self {
            class_id,
            ascend_class_id,
            allocated: nodes.into_iter().collect(),
            ..Default::default()
        }
    }

    pub fn allocated_indices(&self, tree: &PassiveTree) -> FxHashSet<NodeIdx> {
        let mut set: FxHashSet<NodeIdx> = self
            .allocated
            .iter()
            .filter_map(|&id| tree.idx(id))
            .collect();
        if let Some(start) = tree.class_start(self.class_id) {
            set.insert(start);
        }
        set
    }

    pub fn allocate_path(&mut self, tree: &PassiveTree, target: NodeId) -> Option<Vec<NodeId>> {
        let target_idx = tree.idx(target)?;
        let alloc = self.allocated_indices(tree);
        let path = tree.shortest_path(&alloc, target_idx)?;
        let added: Vec<NodeId> = path.iter().map(|&idx| tree.node(idx).id).collect();
        for &id in &added {
            self.allocated.insert(id);
        }
        Some(added)
    }

    pub fn deallocate_with_dependents(
        &mut self,
        tree: &PassiveTree,
        target: NodeId,
    ) -> Vec<NodeId> {
        let Some(root) = tree.class_start(self.class_id) else {
            return Vec::new();
        };
        let Some(target_idx) = tree.idx(target) else {
            return Vec::new();
        };
        let alloc = self.allocated_indices(tree);
        let dropped_idx = tree.dependents_if_removed(root, &alloc, target_idx);
        let dropped: Vec<NodeId> = dropped_idx.iter().map(|&idx| tree.node(idx).id).collect();
        for &id in &dropped {
            self.allocated.remove(&id);
            for nodes in &mut self.weapon_set_nodes {
                nodes.remove(&id);
            }
        }
        dropped
    }

    pub fn stat_lines<'a>(&self, tree: &'a PassiveTree) -> Vec<(NodeId, &'a str)> {
        let mut out = Vec::new();
        for &id in &self.allocated {
            if let Some(node) = tree.node_by_id(id) {
                for s in &node.stats {
                    out.push((id, s.as_str()));
                }
            }
        }
        out
    }

    fn per_journey_tattoo(&self, line: &str) -> Option<String> {
        let (grant, _) = line.split_once(" per Allocated Journey Tattoo of the ")?;
        let (value, stat) = grant.strip_prefix('+')?.split_once(' ')?;
        let allocated = self
            .node_overrides
            .iter()
            .filter(|(id, over)| self.allocated.contains(id) && over.text.lines().any(|other| other.trim() == line))
            .count();
        Some(format!("+{} {stat}", value.parse::<usize>().ok()? * allocated))
    }

    pub fn resolved_stat_lines(
        &self,
        tree: &PassiveTree,
        active_weapon_set: u32,
        class_name: &str,
        ascend_class_name: &str,
    ) -> Vec<(NodeId, String)> {
        let active_set = active_weapon_set.clamp(1, 3) as usize - 1;
        let class_key = class_name.to_ascii_lowercase();
        let asc_key = ascend_class_name.to_ascii_lowercase();
        let mut out = Vec::new();
        for &id in &self.allocated {
            if self.weapon_set_nodes.iter().any(|nodes| nodes.contains(&id))
                && !self.weapon_set_nodes[active_set].contains(&id)
            {
                continue;
            }
            if let Some(over) = self.node_overrides.get(&id) {
                let lines = over.text.lines().map(str::trim).filter(|l| !l.is_empty());
                out.extend(lines.map(|l| (id, self.per_journey_tattoo(l).unwrap_or_else(|| l.to_string()))));
                continue;
            }
            let Some(node) = tree.node_by_id(id) else {
                continue;
            };
            if let Some(&eff_id) = self
                .variant_overrides
                .get(&id)
                .or_else(|| self.mastery_effects.get(&id))
            {
                if let Some(lines) = node.effect_options.get(&eff_id) {
                    for s in lines {
                        out.push((id, s.clone()));
                    }
                    continue;
                }
            }
            if !node.class_options.is_empty() {
                let class_lines = (!asc_key.is_empty())
                    .then(|| node.class_options.get(&asc_key))
                    .flatten()
                    .or_else(|| node.class_options.get(&class_key));
                if let Some(lines) = class_lines {
                    for s in lines {
                        out.push((id, s.clone()));
                    }
                    continue;
                }
            }
            if let Some(choice) = self.attribute_overrides.get(&id) {
                let repl = match choice {
                    AttributeChoice::Str => "to Strength",
                    AttributeChoice::Dex => "to Dexterity",
                    AttributeChoice::Int => "to Intelligence",
                };
                if node.stats.is_empty() {
                    out.push((id, format!("+5 {repl}")));
                    continue;
                }
                for s in &node.stats {
                    let lower = s.to_ascii_lowercase();
                    if lower.contains("to any attribute") {
                        out.push((id, replace_any_attribute(s, repl)));
                    } else {
                        out.push((id, s.clone()));
                    }
                }
                continue;
            }
            for s in &node.stats {
                out.push((id, s.clone()));
            }
        }
        out
    }

    pub fn encode_poe1_url_payload(&self) -> String {
        let mut nodes: Vec<u16> = self
            .allocated
            .iter()
            .filter_map(|&id| u16::try_from(id).ok())
            .collect();
        nodes.sort_unstable();

        let mut bytes = Vec::with_capacity(9 + nodes.len() * 2 + self.mastery_effects.len() * 4);
        bytes.extend_from_slice(&6u32.to_be_bytes());
        bytes.push(self.class_id as u8);
        bytes.push((self.secondary_ascend_class_id.unwrap_or(0) << 2) as u8 | self.ascend_class_id as u8);
        bytes.push(nodes.len().min(u8::MAX as usize) as u8);
        for id in nodes.iter().take(u8::MAX as usize) {
            bytes.extend_from_slice(&id.to_be_bytes());
        }
        let mut in_clusters: Vec<u16> = self.allocated.iter().filter_map(|id| u16::try_from(id.checked_sub(1 << 16)?).ok()).collect();
        in_clusters.sort_unstable();
        bytes.push(in_clusters.len().min(u8::MAX as usize) as u8);
        for id in in_clusters.iter().take(u8::MAX as usize) {
            bytes.extend_from_slice(&id.to_be_bytes());
        }
        let mut masteries: Vec<(u16, u16)> = self
            .mastery_effects
            .iter()
            .filter_map(|(&n, &e)| Some((u16::try_from(n).ok()?, u16::try_from(e).ok()?)))
            .collect();
        masteries.sort_unstable();
        bytes.push(masteries.len().min(u8::MAX as usize) as u8);
        for (node_id, effect_id) in masteries.iter().take(u8::MAX as usize) {
            bytes.extend_from_slice(&effect_id.to_be_bytes());
            bytes.extend_from_slice(&node_id.to_be_bytes());
        }
        URL_SAFE.encode(bytes)
    }

    pub fn decode_poe1_url(url_or_payload: &str) -> Result<Self> {
        let payload = url_or_payload
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("")
            .trim();
        let bytes = URL_SAFE
            .decode(payload)
            .or_else(|_| URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')))?;
        if bytes.len() < 7 {
            return Err(Error::InvalidData("tree URL payload too short".into()));
        }
        let version = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let class_id = bytes[4] as u32;
        let ascend_class_id = u32::from(bytes[5] & 3);
        let second = u32::from(bytes[5] >> 2);
        let mut spec = Self {
            class_id,
            ascend_class_id,
            secondary_ascend_class_id: (second > 0).then_some(second),
            ..Default::default()
        };
        if version >= 5 {
            let mut pos = 6;
            let node_count = *bytes.get(pos).unwrap_or(&0) as usize;
            pos += 1;
            for _ in 0..node_count {
                if pos + 2 > bytes.len() {
                    break;
                }
                let id = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as u32;
                spec.allocated.insert(id);
                pos += 2;
            }
            if pos < bytes.len() {
                let cluster_count = bytes[pos] as usize;
                let clusters = bytes[pos + 1..].as_chunks::<2>().0.iter().take(cluster_count);
                spec.allocated.extend(clusters.map(|id| (1 << 16) + u32::from(u16::from_be_bytes([id[0], id[1]]))));
                pos += 1 + cluster_count * 2;
            }
            if pos < bytes.len() {
                let mastery_count = bytes[pos] as usize;
                pos += 1;
                for _ in 0..mastery_count {
                    if pos + 4 > bytes.len() {
                        break;
                    }
                    let effect_id = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as u32;
                    let node_id = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as u32;
                    spec.mastery_effects.insert(node_id, effect_id);
                    pos += 4;
                }
            }
        } else {
            let mut pos = 7;
            while pos + 2 <= bytes.len() {
                let id = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as u32;
                spec.allocated.insert(id);
                pos += 2;
            }
        }
        Ok(spec)
    }
}

fn replace_any_attribute(line: &str, replacement: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if let Some(pos) = lower.find("to any attribute") {
        let mut out = String::with_capacity(line.len() + 4);
        out.push_str(&line[..pos]);
        out.push_str(replacement);
        out.push_str(&line[pos + "to any attribute".len()..]);
        out
    } else {
        line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_poe1_v6_tree_url() {
        let mut spec = PassiveSpec::from_node_ids(1, 2, [100, 200, 300]);
        spec.mastery_effects.insert(4492, 5356);
        let payload = spec.encode_poe1_url_payload();
        let url = format!("https://www.pathofexile.com/passive-skill-tree/{payload}");
        let decoded = PassiveSpec::decode_poe1_url(&url).unwrap();
        assert_eq!(decoded.class_id, 1);
        assert_eq!(decoded.ascend_class_id, 2);
        assert_eq!(decoded.allocated, spec.allocated);
        assert_eq!(decoded.mastery_effects, spec.mastery_effects);
    }

    #[test]
    fn allocates_and_prunes_dependents_on_tree() {
        let json = r#"{
            "nodes": {
                "1": { "skill": 1, "name": "Start", "classStartIndex": 0, "connections": [{"id": 2}] },
                "2": { "skill": 2, "name": "A", "connections": [{"id": 3}] },
                "3": { "skill": 3, "name": "B", "connections": [{"id": 4}] },
                "4": { "skill": 4, "name": "C", "connections": [] }
            }
        }"#;
        let tree = PassiveTree::from_json_str(json).unwrap();
        let mut spec = PassiveSpec::from_node_ids(0, 0, [1]);
        let added = spec.allocate_path(&tree, 4).unwrap();
        assert_eq!(added, vec![2, 3, 4]);
        let dropped = spec.deallocate_with_dependents(&tree, 3);
        assert_eq!(dropped, vec![3, 4]);
        assert!(spec.allocated.contains(&2));
        assert!(!spec.allocated.contains(&3));
    }
}
