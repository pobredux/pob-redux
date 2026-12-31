//! Takes the passives along a path that the user drew.

use redux_core::{NodeId, Result};
use serde_json::Value;

use super::tree::{attribute, ATTRIBUTE_ERROR};
use super::{failed, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[("alloc_trace", alloc_trace)];

fn alloc_trace(session: &mut Session, params: &Value) -> Result<Value> {
    let ids = params["ids"].as_array().filter(|ids| !ids.is_empty()).ok_or_else(|| failed("params.ids is required"))?;
    let ids = ids.iter().map(|id| session.known_node(id).map_err(|_| failed(format!("unknown node id {id}")))).collect::<Result<Vec<NodeId>>>()?;
    let mode = session.checked_weapon_set(params)?;
    session.check_trace(&ids, mode)?;
    let choice = attribute(&params["attribute"]);
    if !params["attribute"].is_null() && choice.is_none() {
        return Err(failed(ATTRIBUTE_ERROR));
    }
    let target = ids[ids.len() - 1];
    session.tree_edit(|own| {
        own.attribute = choice.unwrap_or(own.attribute);
        own.allocate_along(target, mode, Some(ids))
    })
}

impl Session {
    fn check_trace(&self, ids: &[NodeId], mode: u8) -> Result<()> {
        let routes = self.routes().ok_or_else(|| failed("this build has no passive tree"))?;
        let (first, target) = (ids[0], ids[ids.len() - 1]);
        let crosses = |id: NodeId| mode > 0 && self.has(id) && ![0, mode].contains(&self.mode_of(id));
        let refuse_crossing = |id: NodeId| Err(failed(format!("Cannot path from weapon set {} into weapon set {mode}", self.mode_of(id))));
        if !self.has(first) {
            let supports = |id: NodeId| self.has(id) && (mode == 0 || !crosses(id));
            if !routes.next_to(first).any(supports) {
                return Err(failed(match mode {
                    0 => format!("node {first} does not touch the allocated tree, so this path has no root"),
                    _ => format!("node {first} does not touch the main tree or weapon set {mode}"),
                }));
            }
        } else if crosses(first) {
            return refuse_crossing(first);
        }
        if let Some(apart) = ids.windows(2).find(|pair| !routes.next_to(pair[0]).any(|id| id == pair[1])) {
            return Err(failed(format!("nodes {} and {} are not connected", apart[0], apart[1])));
        }
        let is_reward = |id| self.tree().node_by_id(id).is_some_and(|node| node.traits.campaign_reward);
        let blocked = self.weapon_set_block(target, mode);
        let blocked = blocked.or_else(|| (mode > 0 && is_reward(target)).then(|| "Campaign reward nodes stay on the main tree".into()));
        if let Some(blocked) = blocked.or_else(|| self.other_weapon_set(target, mode)) {
            return Err(failed(blocked));
        }
        if routes.path(target).is_none() {
            return Err(failed("target node cannot be reached"));
        }
        for &id in ids[..ids.len() - 1].iter().filter(|_| mode > 0) {
            if crosses(id) {
                return refuse_crossing(id);
            }
            if let Some(blocked) = self.weapon_set_block(id, mode).filter(|_| !self.has(id)) {
                return Err(failed(blocked));
            }
        }
        Ok(())
    }
}
