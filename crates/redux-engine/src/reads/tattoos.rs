use redux_core::{NodeId, Result};
use redux_data::words::{PassiveWords, TattooTarget};
use serde_json::{json, Value};

use super::tree_words::NodeType;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("node_tattoos", node_tattoos)];

const LIMIT: u32 = 50;

/// The passive that a tattoo would replace.
struct Place<'a> {
    name: &'a str,
    first_line: &'a str,
    is_keystone: bool,
    linked: u32,
}

impl Place<'_> {
    fn takes(&self, target: &TattooTarget) -> bool {
        let kind = target.kind.as_str();
        let is_attribute = matches!(self.name, "Intelligence" | "Strength" | "Dexterity");
        let fits = self.name.contains(kind.strip_prefix("Small ").unwrap_or(kind))
            || !target.value.is_empty() && self.first_line.contains(&target.value)
            || kind == "Small Attribute" && is_attribute
            || kind == "Keystone" && self.is_keystone;
        fits && target.least_linked <= self.linked
    }
}

fn node_tattoos(read: &Read) -> Result<Value> {
    let spec = read.spec()?;
    let tattoos = &read.engine.words().changed_passives()?.tattoos;
    let applied_to = |id: NodeId| spec.node_overrides.get(&id).and_then(|own| tattoos.get(&own.name));
    let count = spec.node_overrides.keys().filter(|&&id| applied_to(id).is_some()).count();
    let Some(id) = read.param_number("node").filter(|_| !read.is_poe2()) else {
        return Ok(json!({ "available": false, "options": [], "applied": null, "count": count, "limit": LIMIT }));
    };
    let (id, words) = (id as NodeId, read.words_of(spec)?);
    let on = read.shown_tree()?;
    let node = words.nodes.get(&id).filter(|_| on.node(id).is_some()).ok_or_else(|| wrong("unknown node id"))?;
    let place = Place {
        name: &node.name,
        first_line: node.stats.first().map_or("", String::as_str),
        is_keystone: node.kind == NodeType::Keystone,
        linked: on.tree.node_by_id(id).map_or(0, |own| own.neighbors.len() as u32),
    };
    let wants_legacy = read.params.get("legacy").and_then(Value::as_bool) == Some(true);
    let fits = |own: &PassiveWords| own.replaces.as_ref().is_some_and(|target| (!target.legacy || wants_legacy) && place.takes(target));
    let options: Vec<Value> = tattoos
        .values()
        .filter(|own| fits(own))
        .map(|own| json!({ "id": own.name, "name": own.name, "stats": own.lines, "legacy": own.replaces.as_ref().is_some_and(|target| target.legacy) }))
        .collect();
    Ok(json!({
        "available": !options.is_empty(),
        "options": options,
        "applied": applied_to(id).map(|own| json!({ "id": null, "name": own.name, "stats": own.lines })),
        "nodeName": node.name,
        "count": count,
        "limit": LIMIT,
    }))
}
