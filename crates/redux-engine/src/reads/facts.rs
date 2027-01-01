//! What edits ask about the build that was just calculated.

use std::collections::BTreeSet;

use redux_core::{Build, NodeId, Result};
use serde_json::Value;

use super::items::Numbers;
use super::requirements::ATTRIBUTES;
use super::{Read, Session};
use crate::ReduxEngine;

/// What an attribute is at, and the most that gear and gems ask of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AttributeGap {
    pub have: f64,
    pub need: f64,
}

fn with_read<T>(engine: &ReduxEngine, build: &Build, answer: impl FnOnce(&Read) -> Result<T>) -> Result<T> {
    let session = Session::default();
    answer(&Read { engine, build, session: &session, method: "", params: &Value::Null })
}

pub(crate) fn attribute_gaps(engine: &ReduxEngine, build: &Build) -> Result<[AttributeGap; 3]> {
    with_read(engine, build, |read| {
        let view = engine.view_of(build)?;
        let numbers = Numbers::new(engine, &view, build);
        let needs = read.attribute_needs(build, &numbers)?;
        Ok(ATTRIBUTES.map(|name| AttributeGap { have: numbers.stat(name), need: needs.iter().find(|own| own.is_of(name)).map_or(0.0, |own| own.need().1) }))
    })
}

/// Passives that gear and jewels allocate.
pub(crate) fn granted_passives(engine: &ReduxEngine, build: &Build) -> Result<BTreeSet<NodeId>> {
    with_read(engine, build, |read| read.granted_passives(engine.tree_for_build(build)))
}

/// A gem that counts in a planner file, by the game's own id.
pub(crate) struct PlannedGem {
    pub id: String,
    pub support: bool,
    pub meta: bool,
}

/// What a socket group holds: the gems that are switched on, and the names of those nobody knows.
#[derive(Default)]
pub(crate) struct PlannedGroup {
    pub gems: Vec<PlannedGem>,
    pub unknown: Vec<String>,
}

pub(crate) fn planned_groups(engine: &ReduxEngine, build: &Build) -> Result<Vec<PlannedGroup>> {
    with_read(engine, build, |read| {
        let mut out = Vec::new();
        for group in build.active_skill_set_ref().map_or(&[][..], |set| &set.groups) {
            let mut own = PlannedGroup::default();
            for (place, gem) in group.gems.iter().filter(|gem| !gem.imbued).enumerate().filter(|(_, gem)| gem.enabled) {
                match read.socketed(group, place, gem)?.listed {
                    Some(listed) => {
                        let row = &listed.row;
                        let id = if row.game_id.is_empty() { &listed.id } else { &row.game_id };
                        own.gems.push(PlannedGem { id: id.clone(), support: listed.is_support, meta: row.tags.iter().any(|tag| tag == "meta") });
                    }
                    None if !gem.name_spec.is_empty() => own.unknown.push(gem.name_spec.clone()),
                    None => {}
                }
            }
            out.push(own);
        }
        Ok(out)
    })
}
