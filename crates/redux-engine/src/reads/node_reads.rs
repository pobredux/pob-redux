use std::collections::BTreeSet;

use redux_core::{NodeId, Result, Routes};
use serde_json::{json, Value};

use super::nodes::{split, text_in, Shown, ShownTree};
use super::tree_words::NodeType;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[
    ("node_info", node_info),
    ("node_hover", node_hover),
    ("node_path", node_path),
    ("alloc_cost", alloc_cost),
    ("search_tree", search_tree),
    ("socket_nodes", socket_nodes),
];

const REWARD_STAYS: &str = "Campaign reward nodes stay on the main tree";

/// The tree, the routes on it and the weapon set a command is about.
pub(super) struct Walk<'a> {
    pub on: ShownTree<'a>,
    pub routes: Routes<'a>,
    poe2: bool,
}

/// The passives a command would take, or why it cannot.
#[derive(Default)]
struct Way {
    path: Vec<NodeId>,
    refused: Option<String>,
}

impl<'a> Read<'a> {
    pub(super) fn walk(&self) -> Result<Walk<'a>> {
        let routes = self.engine.routes(self.build).ok_or_else(|| wrong("the build has no passive tree"))?;
        Ok(Walk { on: self.shown_tree()?, routes, poe2: self.is_poe2() })
    }

    pub(super) fn node_param(&self, on: &ShownTree) -> Result<Shown> {
        let id = self.param_number("id").ok_or_else(|| wrong("params.id (node id) is required"))?;
        on.node(id as NodeId).ok_or_else(|| wrong(format!("unknown node id {id}")))
    }

    /// The weapon set of a preview. One the build does not have counts as the normal tree.
    fn weapon_set_param(&self) -> Result<u8> {
        let mode = self.param_number("weaponSet").filter(|_| self.is_poe2()).unwrap_or(0.0);
        Ok(match mode {
            1.0 => 1,
            2.0 => 2,
            3.0 if self.weapon_set_count(&self.points_used(self.spec()?)?)? == 3 => 3,
            _ => 0,
        })
    }

    fn checked_weapon_set_param(&self) -> Result<u8> {
        let Some(given) = self.params.get("weaponSet").filter(|own| !own.is_null()) else { return Ok(0) };
        let mode = self.param_number("weaponSet").filter(|own| own.fract() == 0.0 && (0.0..=3.0).contains(own));
        let mode = mode.ok_or_else(|| wrong(format!("params.weaponSet must be 0, 1, 2 or 3, not {given}")))? as u8;
        if mode == 0 {
            return Ok(0);
        }
        if !self.is_poe2() {
            return Err(wrong("weapon set passives are only supported in Path of Exile 2"));
        }
        let count = self.weapon_set_count(&self.points_used(self.spec()?)?)?;
        if u32::from(mode) > count {
            return Err(wrong(format!("weapon set {mode} is not available (this build has {count} weapon sets)")));
        }
        Ok(mode)
    }
}

impl Walk<'_> {
    pub(super) fn is_taken(&self, id: NodeId) -> bool {
        self.on.taken.contains(&id)
    }

    fn mode_of(&self, id: NodeId) -> u32 {
        if self.poe2 { self.on.weapon_set(id) } else { 0 }
    }

    fn is_reward(&self, id: NodeId) -> bool {
        self.on.words.nodes.get(&id).is_some_and(|own| own.is_campaign_reward)
    }

    /// The passives the normal tree takes for this one, itself first.
    fn main_path(&self, id: NodeId) -> Option<Vec<NodeId>> {
        let path = self.routes.path(id);
        if self.is_taken(id) {
            return Some(path.unwrap_or_default());
        }
        self.route_in(id, 0).or(path)
    }

    /// The passives a weapon set takes for this one, itself first. A jewel that lets it stand alone does not shorten them.
    fn route_in(&self, id: NodeId, mode: u8) -> Option<Vec<NodeId>> {
        let (path, own) = (self.routes.path(id)?, self.routes.allocation(id, mode)?);
        Some(if own.len() == 1 && path.len() > 1 { path } else { own })
    }

    fn moved_in(&self, path: &[NodeId]) -> usize {
        path.iter().filter(|&&id| self.is_taken(id) && self.mode_of(id) > 0).count()
    }

    fn touches_weapon_set(&self, id: NodeId) -> bool {
        let in_set = |id: NodeId| self.is_taken(id) && self.mode_of(id) > 0;
        let around = self.on.tree.node_by_id(id).into_iter().flat_map(|node| &node.neighbors).map(|&at| self.on.tree.node(at).id);
        self.routes.path(id).into_iter().flatten().skip(1).any(in_set) || around.into_iter().any(in_set)
    }

    fn holds_socket(&self, node: &Shown) -> bool {
        node.kind == NodeType::Socket || self.on.words.nodes.get(&node.id).is_some_and(|own| own.contain_jewel_socket)
    }

    /// Why a click on a keystone or a jewel socket does nothing.
    fn refusal(&self, node: &Shown, mode: u8) -> Option<String> {
        if !self.poe2 || !(node.kind == NodeType::Keystone || self.holds_socket(node)) {
            return None;
        }
        let kind = if node.kind == NodeType::Keystone { "keystones" } else { "jewel sockets" };
        if self.is_taken(node.id) {
            return (self.mode_of(node.id) == 0 && mode > 0).then(|| format!("Cannot remove main tree {kind} while weapon set {mode} is selected"));
        }
        self.routes.path(node.id)?;
        if mode > 0 {
            Some(format!("Cannot allocate {kind} while weapon set {mode} is selected"))
        } else {
            self.touches_weapon_set(node.id).then(|| format!("Cannot allocate {kind} connected to weapon set passives"))
        }
    }

    fn taken_elsewhere(&self, node: &Shown, mode: u8) -> Option<String> {
        let own = self.mode_of(node.id);
        if !self.poe2 || !self.is_taken(node.id) || own == u32::from(mode) {
            return None;
        }
        let place = |mode: u32| if mode == 0 { "the main tree".to_string() } else { format!("weapon set {mode}") };
        Some(format!("{} is already allocated in {} (deallocate it first to move it to {})", node.name, place(own), place(mode.into())))
    }

    fn blocked(&self, node: &Shown, mode: u8) -> Option<String> {
        let reward = || (mode > 0 && self.is_reward(node.id)).then(|| REWARD_STAYS.to_string());
        self.refusal(node, mode).or_else(reward).or_else(|| self.taken_elsewhere(node, mode))
    }

    fn way_to(&self, node: &Shown, mode: u8) -> Way {
        if mode == 0 {
            return Way { path: self.main_path(node.id).unwrap_or_default(), refused: None };
        }
        if self.is_taken(node.id) {
            return Way::default();
        }
        if self.routes.path(node.id).is_none() {
            return Way { refused: Some(format!("{} has no path from the allocated tree", node.name)), ..Way::default() };
        }
        match self.route_in(node.id, mode) {
            Some(path) => Way { path, refused: None },
            None => Way { refused: Some(format!("No path reaches {} in weapon set {mode}", node.name)), ..Way::default() },
        }
    }

    pub(super) fn summary(&self, node: &Shown) -> Value {
        json!({
            "id": node.id,
            "name": node.name,
            "type": node.kind.name(),
            "stats": node.lines,
            "allocated": self.is_taken(node.id),
            "ascendancyName": node.ascendancy,
            "pathCost": self.main_path(node.id).map(|path| path.len()),
            "reminder": node.reminder,
        })
    }
}

/// A passive that is taken or given back to see what that changes.
pub(super) struct ComparedNode {
    pub id: NodeId,
    pub is_taken: bool,
    pub is_granted: bool,
    pub is_socket: bool,
    /// A jewel lets it be taken without a way to it.
    pub stands_alone: bool,
    pub path: Vec<NodeId>,
}

impl Read<'_> {
    pub(super) fn compared_node(&self) -> Result<ComparedNode> {
        let walk = self.walk()?;
        let node = walk.on.node(self.node_param(&walk.on)?.id).ok_or_else(|| wrong("unknown passive"))?;
        let mode = self.weapon_set_param()?;
        let is_taken = walk.is_taken(node.id);
        let given: Vec<NodeId> = self.params["path"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|id| id as NodeId).filter(|id| walk.on.is_shown(*id)).collect();
        let path = if !given.is_empty() {
            given
        } else if is_taken {
            let mut lost: BTreeSet<NodeId> = redux_calc::lost_without(self.build, walk.on.tree, self.engine.bases(), node.id);
            lost.insert(node.id);
            lost.into_iter().collect()
        } else {
            walk.route_in(node.id, mode).or_else(|| walk.routes.path(node.id)).unwrap_or_default()
        };
        let own = walk.routes.allocation(node.id, mode).unwrap_or_default();
        Ok(ComparedNode {
            id: node.id,
            is_taken,
            is_socket: node.kind == NodeType::Socket,
            is_granted: self.granted_passives(walk.on.tree)?.contains(&node.id),
            stands_alone: own.len() == 1 && path.len() > 1,
            path,
        })
    }
}

fn node_info(read: &Read) -> Result<Value> {
    let walk = read.walk()?;
    let node = read.node_param(&walk.on)?;
    let spec = walk.on.spec;
    let mut out = walk.summary(&node);
    let own = walk.on.words.nodes.get(&node.id);
    let effects = own.filter(|_| node.kind == NodeType::Mastery).into_iter().flat_map(|own| &own.mastery_effects).map(|effect| {
        let taker = spec.mastery_effects.iter().filter(|(id, held)| **held == effect.effect && **id != node.id && walk.is_taken(**id)).map(|(id, _)| *id).min();
        json!({ "effect": effect.effect, "stats": split(effect.stats.iter().map(String::as_str)), "takenBy": taker })
    });
    let options = own.filter(|own| own.is_multiple_choice_variant).and_then(|own| own.options.as_array()).into_iter().flatten();
    let options = options.map(|option| {
        json!({ "effect": option.get("effectId"), "name": text_in(option, "name"), "stats": super::nodes::lines_in(option, "stats").unwrap_or_default() })
    });
    let mods = read.engine.words().passive_mods()?;
    // PoB puts what a jewel adds before what the passive has.
    let said = &node.lines[..node.option_names.first().copied().unwrap_or(node.lines.len())];
    let parts: Vec<&[String]> = said.split(|line| line == " ").collect();
    let own_mods = parts.iter().rev().flat_map(|lines| mods.of_lines(lines));
    let around = walk.on.tree.node_by_id(node.id).into_iter().flat_map(|node| &node.neighbors).map(|&at| walk.on.tree.node(at).id);
    let starts = around.flat_map(|id| walk.on.words.classes_at(id)).filter(|_| node.kind == NodeType::Normal);
    let starts = starts.map(|class| json!({ "name": format!("Condition:ConnectedTo{class}Start"), "type": "FLAG", "value": true }));
    let stronger = node.added_effect.map(|value| json!({ "name": "PassiveSkillEffect", "type": "INC", "value": value }));
    out["mods"] = own_mods.chain(starts).chain(stronger).collect();
    out["icon"] = json!(node.icon);
    out["masteryEffects"] = effects.collect();
    out["masterySelected"] = json!(spec.mastery_effects.get(&node.id).filter(|_| walk.is_taken(node.id)));
    out["options"] = options.collect();
    out["optionSelected"] = json!(spec.variant_overrides.get(&node.id));
    Ok(out)
}

/// The Unseen Path, whose passives show while the pointer is on it.
const UNSEEN_PATH: NodeId = 5571;

fn node_hover(read: &Read) -> Result<Value> {
    let walk = read.walk()?;
    let node = read.node_param(&walk.on)?;
    let mode = read.weapon_set_param()?;
    let blocked = walk.refusal(&node, mode);
    let taken = walk.is_taken(node.id);
    let unlocked = |first: bool| {
        let nodes = walk.on.tree.nodes().iter().filter(|own| walk.on.is_shown(own.id));
        nodes.filter(|own| if first { own.unlocked_by.first() == Some(&node.id) } else { own.unlocked_by.contains(&node.id) }).map(|own| own.id).collect::<Vec<_>>()
    };
    let mut out = json!({ "id": node.id, "allocated": taken, "path": [], "depends": [], "blocked": blocked });
    if node.id == UNSEEN_PATH && !taken {
        out["reveal"] = json!(unlocked(true));
    }
    if taken {
        let mut lost: BTreeSet<NodeId> = redux_calc::lost_without(read.build, walk.on.tree, read.engine.bases(), node.id);
        lost.insert(node.id);
        lost.extend(unlocked(false));
        out["depends"] = json!(lost);
    } else if walk.routes.path(node.id).is_some() {
        match walk.route_in(node.id, mode) {
            Some(path) => {
                out["cost"] = json!(if walk.is_reward(node.id) { 0 } else { path.len() });
                out["path"] = json!(path);
            }
            None => out["blocked"] = json!(blocked.unwrap_or_else(|| format!("No path reaches this node in weapon set {mode}"))),
        }
    }
    Ok(out)
}

fn node_path(read: &Read) -> Result<Value> {
    let walk = read.walk()?;
    let node = read.node_param(&walk.on)?;
    let mode = read.checked_weapon_set_param()?;
    let mut blocked = walk.blocked(&node, mode);
    let mut path = Vec::new();
    if blocked.is_none() || mode == 0 {
        let way = walk.way_to(&node, mode);
        path = way.path;
        blocked = blocked.or(way.refused);
    }
    let mut out = json!({
        "id": node.id,
        "cost": if walk.is_reward(node.id) { 0 } else { path.len() },
        "weaponSetPassivesMoved": if mode == 0 { walk.moved_in(&path) } else { 0 },
        "path": path,
        "allocated": walk.is_taken(node.id),
    });
    if mode > 0 {
        out["weaponSet"] = json!(mode);
    }
    if mode > 0 || blocked.is_some() {
        out["blocked"] = json!(blocked);
    }
    Ok(out)
}

fn alloc_cost(read: &Read) -> Result<Value> {
    let mode = read.checked_weapon_set_param()?;
    let walk = read.walk()?;
    let spec = walk.on.spec;
    let mut ids: Vec<NodeId> = read.params.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(|id| Some(id.as_f64()? as NodeId)).collect();
    let mut blocked = None;
    if read.params.get("id").is_some_and(|id| !id.is_null()) {
        let node = read.node_param(&walk.on)?;
        let (_, ascendancy) = read.class_names(spec)?;
        let taken = walk.is_taken(node.id);
        ids.clear();
        blocked = walk.blocked(&node, mode);
        if blocked.is_none() && !taken && walk.routes.path(node.id).is_some() {
            let way = walk.way_to(&node, mode);
            ids = way.path;
            blocked = way.refused;
        }
        let secondary = spec.secondary_ascend_class_id.unwrap_or(0);
        let secondary = walk.on.words.alternates.iter().find(|own| own.place == secondary).map(|own| own.key.as_str());
        let foreign = node.ascendancy.as_deref().filter(|&own| own != ascendancy && Some(own) != secondary);
        if let (None, false) = (&blocked, taken) {
            if let Some(own) = foreign {
                let now = if ascendancy == "None" { "has no ascendancy yet (select_class sets one)".to_string() } else { format!("is {ascendancy}") };
                blocked = Some(format!("{} belongs to the {own} ascendancy, and the build {now}", node.name));
            } else if walk.routes.path(node.id).is_none() {
                blocked = Some(format!("{} has no path from the allocated tree", node.name));
            }
        }
    } else if mode > 0 {
        blocked = ids.iter().enumerate().find_map(|(at, &id)| {
            let node = walk.on.node(id)?;
            let last = at + 1 == ids.len();
            let own = walk.mode_of(id);
            if last && walk.is_reward(id) {
                return Some(REWARD_STAYS.to_string());
            }
            if let Some(reason) = walk.taken_elsewhere(&node, mode).filter(|_| last) {
                return Some(reason);
            }
            if !last && walk.is_taken(id) && own > 0 && own != u32::from(mode) {
                return Some(format!("Cannot path from weapon set {own} into weapon set {mode}"));
            }
            walk.refusal(&node, mode).filter(|_| last || !walk.is_taken(id))
        });
    } else if let Some(last) = ids.last().and_then(|&id| walk.on.node(id)) {
        blocked = walk.taken_elsewhere(&last, 0);
    }
    let (mut main, mut ascendancy, mut in_set) = (0, 0, 0);
    let mut promoted = [0i64; 3];
    for id in ids.into_iter().collect::<BTreeSet<_>>() {
        let Some(node) = walk.on.node(id).filter(|_| !walk.is_reward(id)) else { continue };
        let own = walk.mode_of(id);
        if !walk.is_taken(id) {
            match node.kind {
                NodeType::ClassStart | NodeType::AscendClassStart => {}
                _ if node.ascendancy.is_some() => ascendancy += 1,
                _ if mode > 0 => in_set += 1,
                _ => main += 1,
            }
        } else if mode == 0 && own > 0 && node.ascendancy.is_none() {
            promoted[own as usize - 1] += 1;
        }
    }
    let mut out = json!({ "main": main, "ascendancy": ascendancy, "weaponSet": in_set, "weaponSetMode": mode, "blocked": blocked });
    let moved: i64 = promoted.iter().sum();
    if mode == 0 && moved > 0 && read.params.get("promote").is_some_and(|own| own != &Value::Bool(false) && !own.is_null()) {
        let before = read.points_used(spec)?;
        let mut after = before;
        after.used += main;
        for (own, moved) in after.weapon_sets.iter_mut().zip(promoted) {
            *own -= moved as u32;
        }
        out["promoteDelta"] = json!(after.spent() - before.spent());
        out["weaponSetPassivesMoved"] = json!(moved);
    }
    Ok(out)
}

fn search_tree(read: &Read) -> Result<Value> {
    let walk = read.walk()?;
    let query = read.params.get("query").and_then(|own| own.as_str().map(str::to_lowercase).or_else(|| own.as_f64().map(|own| own.to_string())));
    let limit = read.param_number("limit").unwrap_or(200.0).max(0.0) as usize;
    let wanted = read.params.get("ascendancyName").filter(|own| !own.is_null());
    let mut ids: Vec<NodeId> = walk.on.ids().collect();
    ids.sort_unstable();
    let found = ids.into_iter().filter_map(|id| walk.on.node(id)).filter(|node| {
        let kind = read.param_text("type").is_none_or(|own| own == node.kind.name());
        let side = wanted.is_none_or(|own| match own.as_str() {
            Some(name) if !name.is_empty() => node.ascendancy.as_deref() == Some(name),
            _ => node.ascendancy.is_none(),
        });
        let says = |text: &str| query.as_deref().is_none_or(|own| text.to_lowercase().contains(own));
        kind && side && (says(&node.name) || node.lines.iter().any(|line| says(line)))
    });
    let found: Vec<Shown> = found.collect();
    let rows: Vec<Value> = found.iter().take(limit).map(|node| walk.summary(node)).collect();
    Ok(json!({ "nodes": rows, "truncated": found.len() > limit }))
}

fn socket_nodes(read: &Read) -> Result<Value> {
    let on = read.shown_tree()?;
    let id = read.param_number("id");
    let socket = id.and_then(|id| on.tree.node_by_id(id as NodeId)).filter(|node| node.kind == redux_core::NodeKind::Socket);
    let Some(socket) = socket else {
        return Err(wrong(format!("unknown socket {}", read.params.get("id").map_or("nil".into(), Value::to_string))));
    };
    let index = read.param_number("radiusIndex");
    let radius = index.and_then(|index| read.radius_at(index as usize));
    let jewel = on.spec.jewel_sockets.get(&socket.id).and_then(|item| read.build.items.get(item));
    let named = jewel.into_iter().flat_map(super::jewels::keystones_named);
    let place = |id: NodeId| {
        let own = on.words.nodes.get(&id)?;
        let centre = *on.words.groups.get(&own.group?)?;
        on.tree.node_by_id(id).and_then(|node| node.pos).or_else(|| Some(super::clusters::place_on(&on.words.orbits, own.orbit, own.orbit_index, centre)))
    };
    let mut centres: Vec<NodeId> = named.filter_map(|name| on.tree.keystone_by_name(&name).map(|node| node.id)).collect();
    if centres.is_empty() && !on.words.nodes.get(&socket.id).is_some_and(|own| own.contain_jewel_socket || own.no_radius || own.name == "Charm Socket") {
        centres.push(socket.id);
    }
    let centres: Vec<(NodeId, (f64, f64))> = centres.into_iter().filter_map(|id| Some((id, place(id)?))).collect();
    let near = radius.map(|(inner, outer)| {
        let counts = |node: &&redux_core::Node| {
            let own = on.words.nodes.get(&node.id);
            node.is_placed && own.is_some_and(|own| !own.is_blighted && !own.is_mastery)
        };
        let reached = |node: &&redux_core::Node| {
            let far = |&(x, y): &(f64, f64)| node.pos.map(|own| (own.0 - x).hypot(own.1 - y));
            centres.iter().any(|(id, at)| *id != node.id && far(at).is_some_and(|far| (inner..=outer).contains(&far)))
        };
        on.tree.nodes().iter().filter(counts).filter(reached).map(|node| node.id).collect::<BTreeSet<_>>()
    });
    Ok(json!({ "id": socket.id, "radiusIndex": index, "nodes": near.unwrap_or_default() }))
}
