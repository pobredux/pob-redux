use std::collections::HashMap;

use redux_core::{NodeId, Result};
use serde_json::{json, Value};

use super::node_reads::Walk;
use super::nodes::Shown;
use super::tree_words::NodeType;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("path_plan", path_plan)];

const MOST_EXTRA_POINTS: usize = 12;

/// What a line of a passive is worth to an objective: words that follow each other in it, and the points they give.
type Rules = &'static [(&'static [&'static str], i64)];

const DEFENCE: Rules = &[
    (&["maximum life"], 10),
    (&["maximum energy shield"], 10),
    (&["% increased life"], 8),
    (&["resistance"], 8),
    (&["armour"], 6),
    (&["evasion"], 6),
    (&["block"], 6),
    (&["suppress"], 6),
    (&["life regeneration"], 4),
    (&["recoup"], 3),
    (&["reduced damage taken"], 10),
    (&["stun threshold"], 2),
    (&["ailment"], 2),
];
const DAMAGE: Rules = &[
    (&["increased damage"], 10),
    (&["critical"], 8),
    (&["penetration"], 8),
    (&["attack speed"], 7),
    (&["cast speed"], 7),
    (&["damage over time"], 7),
    (&["accuracy"], 4),
    (&["% increased", "damage"], 8),
    (&["added", "damage"], 6),
];
const SPEED: Rules = &[(&["movement speed"], 10), (&["attack speed"], 6), (&["cast speed"], 6)];
const ATTRIBUTES: Rules = &[(&["strength"], 8), (&["dexterity"], 8), (&["intelligence"], 8), (&["all attributes"], 12)];

enum Objective<'a> {
    Short,
    Known(Rules),
    Words(&'a str),
}

impl<'a> Objective<'a> {
    fn named(name: &'a str) -> Self {
        match name {
            "short" => Self::Short,
            "defence" => Self::Known(DEFENCE),
            "damage" => Self::Known(DAMAGE),
            "speed" => Self::Known(SPEED),
            "attributes" => Self::Known(ATTRIBUTES),
            words => Self::Words(words),
        }
    }

    fn worth_of_line(&self, line: &str) -> i64 {
        let line = line.to_ascii_lowercase();
        let follow = |words: &[&str]| words.iter().try_fold(line.as_str(), |rest, word| Some(&rest[rest.find(word)? + word.len()..])).is_some();
        match self {
            Self::Short => 0,
            Self::Known(rules) => rules.iter().filter(|(words, _)| follow(words)).map(|(_, worth)| worth).sum(),
            Self::Words(words) => if line.contains(&words.to_ascii_lowercase()) { 10 } else { 0 },
        }
    }

    fn worth(&self, node: &Shown) -> i64 {
        let sum: i64 = node.lines.iter().map(|line| self.worth_of_line(line)).sum();
        if node.kind == NodeType::Notable { sum * 2 } else { sum }
    }
}

#[derive(Clone, Copy)]
struct Reached {
    worth: i64,
    from: NodeId,
}

/// The best route to a passive for each number of points, from the passives that are taken.
fn best_route(walk: &Walk, objective: &Objective, target: NodeId, most: usize) -> Option<(Vec<NodeId>, i64)> {
    let mut worths: HashMap<NodeId, i64> = HashMap::new();
    let mut steps: Vec<HashMap<NodeId, Reached>> = Vec::with_capacity(most);
    let mut edge: Vec<(NodeId, i64)> = walk.on.taken.iter().map(|&id| (id, 0)).collect();
    for _ in 0..most {
        edge.sort_unstable();
        let mut next: HashMap<NodeId, Reached> = HashMap::new();
        for &(from, so_far) in &edge {
            for near in walk.routes.passable_from(from).filter(|&near| !walk.is_taken(near)) {
                let own = *worths.entry(near).or_insert_with(|| walk.on.node(near).map_or(0, |node| objective.worth(&node)));
                let worth = so_far + own;
                if next.get(&near).is_none_or(|best| worth > best.worth) {
                    next.insert(near, Reached { worth, from });
                }
            }
        }
        edge = next.iter().map(|(&id, own)| (id, own.worth)).collect();
        steps.push(next);
    }
    let mut picked: Option<(usize, i64)> = None;
    for (at, step) in steps.iter().enumerate() {
        if let Some(own) = step.get(&target).filter(|own| picked.is_none_or(|(_, worth)| own.worth > worth)) {
            picked = Some((at, own.worth));
        }
    }
    let (last, worth) = picked?;
    let (mut route, mut id) = (Vec::new(), target);
    for step in steps[..=last].iter().rev() {
        route.push(id);
        id = step.get(&id)?.from;
    }
    route.reverse();
    Some((route, worth))
}

/// The cheapest route to a passive, over passives that serve an objective.
fn path_plan(read: &Read) -> Result<Value> {
    let walk = read.walk()?;
    let node = read.node_param(&walk.on)?;
    let name = read.params.get("objective").and_then(Value::as_str).unwrap_or("short");
    let nothing_to_do = |why: &str| json!({ "id": node.id, "name": node.name, why: true, "path": [], "points": 0, "shortest": 0, "extra": 0, "score": 0, "attribute_nodes": 0 });
    if walk.is_taken(node.id) {
        return Ok(nothing_to_do("already_allocated"));
    }
    if read.granted_passives(walk.on.tree)?.contains(&node.id) {
        let mut out = nothing_to_do("already_granted");
        out["granted_by"] = json!("an anointment or other item that allocates it");
        return Ok(out);
    }
    let shortest = walk.routes.path(node.id).ok_or_else(|| wrong(format!("node {} cannot be reached from the current tree", node.id)))?.len();
    let extra = read.param_number("max_extra").map_or(0, |own| own.max(0.0) as usize).min(MOST_EXTRA_POINTS);
    let most = shortest + extra;
    let objective = Objective::named(name);
    let (route, score) = best_route(&walk, &objective, node.id, most).ok_or_else(|| wrong(format!("node {} is unreachable within {most} points", node.id)))?;
    let is_attribute = |id: NodeId| walk.on.words.nodes.get(&id).is_some_and(|own| own.is_attribute);
    let steps = route.iter().filter_map(|&id| walk.on.node(id)).map(|own| {
        let mut out = walk.summary(&own);
        out["value"] = json!(objective.worth(&own));
        out["is_attribute"] = json!(is_attribute(own.id));
        out
    });
    Ok(json!({
        "id": node.id,
        "name": node.name,
        "objective": name,
        "path": steps.collect::<Vec<_>>(),
        "points": route.len(),
        "shortest": shortest,
        "extra": route.len() as i64 - shortest as i64,
        "score": score,
        "attribute_nodes": route.iter().filter(|&&id| is_attribute(id)).count(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_objective_adds_up_every_rule_that_a_line_meets() {
        let worth = |name, line| Objective::named(name).worth_of_line(line);
        assert_eq!(worth("damage", "12% increased Fire Damage"), 8);
        assert_eq!(worth("damage", "10% increased Damage"), 18);
        assert_eq!(worth("damage", "Damage is not increased"), 0);
        assert_eq!(worth("Fire", "12% increased Fire Damage"), 10);
        assert_eq!(worth("short", "10% increased Damage"), 0);
    }
}
