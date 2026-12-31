use std::collections::BTreeMap;

use redux_core::{NodeId, Result};
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

use super::build_info::{Act, POE1_ACTS, POE2_ACTS};
use super::nodes::ShownTree;
use super::progress::expected_ascendancy;
use super::tree_words::NodeType;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("get_levelling_path", get_levelling_path)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    id: NodeId,
    set: u32,
    remove: bool,
}

pub(super) fn plain(text: &str) -> String {
    [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")].iter().fold(text.to_string(), |text, (escaped, own)| text.replace(escaped, own))
}

pub(super) fn attribute<'x>(element: &'x str, name: &str) -> Option<&'x str> {
    let open = format!(" {name}=\"");
    let from = element.find(&open)? + open.len();
    element[from..].split('"').next()
}

fn steps_in(text: &str) -> Vec<Step> {
    let step = |own: &str| {
        let remove = own.starts_with('-');
        let (id, set) = own.trim_start_matches('-').split_once(':').unwrap_or((own.trim_start_matches('-'), "0"));
        Some(Step { id: id.parse().ok()?, set: set.parse().unwrap_or(0), remove })
    };
    text.split(',').filter_map(step).collect()
}

fn level_for(acts: &[Act], used: i64, shared: i64) -> i64 {
    let mut level = 1;
    for (place, act) in acts.iter().enumerate() {
        level = (used + 1 - act.quest_points - shared).max(act.level).min(100);
        if acts.get(place + 1).is_none_or(|next| level <= next.level) {
            break;
        }
    }
    level
}

impl ShownTree<'_> {
    /// True for the starts, and for passives that cost no point because something grants them.
    fn is_base(&self, id: NodeId) -> bool {
        let is_bought = self.spec.allocated.contains(&id) || self.spec.weapon_set_nodes.iter().any(|set| set.contains(&id));
        self.taken.contains(&id) && !is_bought || self.words.nodes.get(&id).is_some_and(|node| matches!(node.kind, NodeType::ClassStart | NodeType::AscendClassStart) || node.is_free_allocate)
    }
}

/// A path as the tree has it now: new passives go at the end, and those no longer taken leave it.
fn in_line_with(on: &ShownTree, path: Vec<Step>) -> Vec<Step> {
    let mut kept: FxHashMap<NodeId, usize> = FxHashMap::default();
    for (place, step) in path.iter().enumerate() {
        if step.remove {
            kept.remove(&step.id);
        } else {
            kept.insert(step.id, place);
        }
    }
    let mut added: Vec<NodeId> = on.taken.iter().copied().filter(|id| !kept.contains_key(id) && !on.is_base(*id)).collect();
    added.sort_unstable();
    let is_dropped = |place: usize, step: &Step| kept.get(&step.id) == Some(&place) && !on.taken.contains(&step.id);
    let mut out: Vec<Step> = path.iter().enumerate().filter(|(place, step)| !is_dropped(*place, step)).map(|(_, step)| *step).collect();
    while !added.is_empty() {
        let touches = |id: &NodeId| {
            let around = on.tree.node_by_id(*id).into_iter().flat_map(|node| &node.neighbors).map(|&at| on.tree.node(at).id);
            around.into_iter().any(|other| on.taken.contains(&other) && !added.contains(&other))
        };
        let (mut ready, mut later): (Vec<NodeId>, Vec<NodeId>) = added.iter().copied().partition(touches);
        if ready.is_empty() {
            std::mem::swap(&mut ready, &mut later);
        }
        out.extend(ready.into_iter().map(|id| Step { id, set: on.weapon_set(id), remove: false }));
        added = later;
    }
    out
}

impl Read<'_> {
    /// The steps saved for the tree at a place in the list, or None for a tree without a path.
    fn saved_path(&self, spec: usize) -> Option<Vec<Step>> {
        let sections = self.build.unread.get("")?.xml.iter().filter(|own| own.starts_with("<LevellingPath"));
        let trees = sections.flat_map(|own| own.split("<Tree ").skip(1)).map(|own| format!(" {own}"));
        let wanted = spec.to_string();
        trees.filter(|own| attribute(own, "index") == Some(&wanted)).last().map(|own| steps_in(attribute(&own, "steps").unwrap_or_default()))
    }

    pub(super) fn has_path(&self, spec: usize) -> bool {
        self.saved_path(spec).is_some()
    }

    pub(super) fn has_steps(&self, spec: usize) -> bool {
        self.saved_path(spec).is_some_and(|steps| !steps.is_empty())
    }
}

#[derive(Default)]
struct Points {
    used: i64,
    ascendancy: i64,
    sets: [i64; 3],
}

impl Points {
    /// Counts a step in or out, and returns true for a passive of an ascendancy.
    fn count(&mut self, on: &ShownTree, step: Step, by: i64) -> bool {
        let words = on.words.nodes.get(&step.id);
        if words.is_some_and(|node| node.ascendancy_name.is_some()) {
            self.ascendancy += if words.is_some_and(|node| node.is_multiple_choice_option) { 0 } else { by };
            return true;
        }
        self.used += by;
        if let Some(own) = (step.set as usize).checked_sub(1).and_then(|place| self.sets.get_mut(place)) {
            *own += by;
        }
        false
    }

    fn shared(&self) -> i64 {
        self.sets.iter().sum::<i64>() - self.sets.iter().max().copied().unwrap_or(0)
    }
}

fn get_levelling_path(read: &Read) -> Result<Value> {
    let Some(saved) = read.saved_path(read.build.active_spec) else { return Ok(json!({ "path": null })) };
    let on = read.shown_tree()?;
    let acts: &[Act] = if read.is_poe2() { &POE2_ACTS } else { &POE1_ACTS };
    let mut held: BTreeMap<NodeId, Step> = BTreeMap::new();
    let mut taken_at: FxHashMap<NodeId, i64> = FxHashMap::default();
    let mut points = Points::default();
    let (mut level, mut last) = (1, 1);
    let mut steps = Vec::new();
    for step in in_line_with(&on, saved) {
        let Some(node) = on.node(step.id).filter(|_| !on.is_base(step.id)) else { continue };
        let before = held.remove(&step.id);
        if step.remove && before.is_none() {
            continue;
        }
        if let Some(before) = before {
            points.count(&on, before, -1);
        }
        let least = taken_at.get(&step.id).copied().unwrap_or(1);
        let at = if step.remove {
            level.max(least)
        } else {
            held.insert(step.id, step);
            if points.count(&on, step, 1) {
                let needed = points.ascendancy.min(8);
                (1..100).find(|&own| i64::from(expected_ascendancy(read.is_poe2(), own)) >= needed).unwrap_or(100).max(least)
            } else {
                level = level.max(level_for(acts, points.used, points.shared()));
                level.max(least)
            }
        };
        taken_at.insert(step.id, at);
        last = last.max(at);
        steps.push(json!({ "id": step.id, "level": at, "set": step.set, "remove": step.remove, "ascendancy": node.ascendancy.is_some() }));
    }
    let mut base: Vec<NodeId> = on.taken.iter().copied().filter(|id| on.is_base(*id)).collect();
    base.sort_unstable();
    Ok(json!({ "path": { "steps": steps, "base": base, "lastLevel": last } }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_of_a_saved_path() {
        let own = " index=\"2\" steps=\"12,34:2,-12\"/>";
        assert_eq!(attribute(own, "index"), Some("2"));
        let step = |id, set, remove| Step { id, set, remove };
        assert_eq!(steps_in(attribute(own, "steps").unwrap()), [step(12, 0, false), step(34, 2, false), step(12, 0, true)]);
        assert!(steps_in("").is_empty());
    }

    #[test]
    fn levels_follow_the_points_that_quests_give() {
        assert_eq!(level_for(&POE2_ACTS, 5, 0), 6);
        assert_eq!(level_for(&POE2_ACTS, 5, 3), 3);
        assert_eq!(level_for(&POE1_ACTS, 200, 0), 100);
    }
}
