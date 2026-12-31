//! Trees that come from another tree version or from a link.

use std::collections::BTreeMap;

use redux_core::{NodeKind, PassiveSpec, PassiveTree, Result};
use serde_json::Value;

use super::tree::TreeHistory;
use super::{failed, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[("convert_tree", convert_tree), ("import_tree_url", import_tree_url)];

const INTERNAL_IDS: [&str; 2] = ["classInternalId", "ascendancyInternalId"];

pub(super) fn name_ids(spec: &mut PassiveSpec, tree: &PassiveTree) {
    let class = tree.classes.iter().find(|own| own.id == spec.class_id);
    let ascendancy = class.and_then(|class| class.ascendancies.iter().find(|own| own.id == spec.ascend_class_id));
    let ids = [spec.class_id.to_string(), ascendancy.and_then(|own| own.internal_id.clone()).unwrap_or_default()];
    spec.unread.attrs.retain(|(name, _)| !INTERNAL_IDS.contains(&name.as_str()));
    spec.unread.attrs.extend(INTERNAL_IDS.map(str::to_string).into_iter().zip(ids));
}

/// The same choices on the tree of another version. What that tree lacks is gone.
fn converted(old: &PassiveSpec, from: &PassiveTree, to: &PassiveTree, version: &str) -> PassiveSpec {
    let mut spec = old.clone();
    spec.tree_version = Some(version.to_string());
    let class = from.classes.iter().find(|own| own.id == old.class_id);
    if let Some(new) = class.and_then(|class| to.classes.iter().find(|own| own.name == class.name)) {
        let ascendancy = class.and_then(|class| class.ascendancies.iter().find(|own| own.id == old.ascend_class_id));
        let same = ascendancy.and_then(|old| new.ascendancies.iter().find(|own| if old.internal_id.is_some() { own.internal_id == old.internal_id } else { own.name == old.name }));
        (spec.class_id, spec.ascend_class_id) = (new.id, same.map_or(0, |own| own.id));
    }
    if spec.unread.attrs.iter().any(|(name, _)| INTERNAL_IDS.contains(&name.as_str())) {
        name_ids(&mut spec, to);
    }
    spec.variant_overrides.retain(|id, _| to.node_by_id(*id).is_some_and(|node| node.traits.first_variant.is_some()));
    spec.jewel_sockets.retain(|id, _| *id >= 65536 || to.node_by_id(*id).is_some());
    settle_starts(&mut spec, to);
    spec
}

/// A choice that a list of passives does not name follows from the passives that need it.
fn restore_choices(spec: &mut PassiveSpec, tree: &PassiveTree) {
    let needed = spec.allocated.iter().filter_map(|id| tree.node_by_id(*id)?.variant_of).filter_map(|(id, effect)| Some((id, effect?)));
    let mut found: BTreeMap<u32, Option<u32>> = BTreeMap::new();
    for (id, effect) in needed.filter(|(id, _)| spec.allocated.contains(id) && !spec.variant_overrides.contains_key(id)) {
        found.entry(id).and_modify(|own| *own = own.filter(|own| *own == effect)).or_insert(Some(effect));
    }
    spec.variant_overrides.extend(found.into_iter().filter_map(|(id, effect)| Some((id, effect?))));
}

/// Drops passives that the tree lacks and starts that belong to another class, and adds the own ones.
pub(super) fn settle_starts(spec: &mut PassiveSpec, tree: &PassiveTree) {
    let stays = |id: &u32| match tree.node_by_id(*id) {
        Some(node) => !matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart),
        None => *id >= 65536,
    };
    spec.allocated.retain(stays);
    let masteries = &spec.mastery_effects;
    spec.allocated.retain(|id| tree.node_by_id(*id).is_none_or(|node| node.kind != NodeKind::Mastery) || masteries.contains_key(id));
    spec.allocated.extend(tree.class_start(spec.class_id).map(|start| tree.node(start).id));
    let own = tree.classes.iter().find(|class| class.id == spec.class_id).and_then(|class| class.ascendancies.iter().find(|own| own.id == spec.ascend_class_id));
    let second = tree.secondary_ascendancies.iter().find(|own| Some(own.id) == spec.secondary_ascend_class_id);
    let keys = own.map(|own| own.replaces.as_ref().unwrap_or(&own.key)).into_iter().chain(second.map(|own| &own.key));
    spec.allocated.extend(keys.filter_map(|key| super::tree::ascendancy_start(tree, key)));
    restore_choices(spec, tree);
}

fn convert_tree(session: &mut Session, params: &Value) -> Result<Value> {
    let latest = session.engine.latest_tree_version().map(str::to_string);
    let version = params["version"].as_str().map(str::to_string).or(latest).ok_or_else(|| failed("no tree version to convert to"))?;
    if !session.engine.has_tree_version(&version) {
        return Err(failed(format!("unknown tree version {version}")));
    }
    let all = params["all"] == true;
    session.edit(|own| {
        let active = own.active_spec_index();
        let chosen: Vec<usize> = if all { (0..own.build.specs.len()).filter(|&at| own.build.specs[at].tree_version.as_deref() != Some(&version)).collect() } else { vec![active] };
        let ruthless = format!("{version}_ruthless");
        for index in chosen {
            let old = &own.build.specs[index];
            let class = own.engine.tree_for_spec(old).classes.iter().find(|class| class.id == old.class_id).map(|class| class.name.clone()).unwrap_or_default();
            if !own.engine.tree_of_version(Some(&version)).classes.iter().any(|own| own.name == class) {
                return Err(failed(format!("the tree of version {version} has no {class}")));
            }
            let stays_ruthless = old.tree_version.as_deref().is_some_and(|own| own.contains("ruthless")) && !version.contains("ruthless") && own.engine.has_tree_version(&ruthless);
            let version = if stays_ruthless { &ruthless } else { &version };
            let new = converted(old, own.engine.tree_for_spec(old), own.engine.tree_of_version(Some(version)), version);
            let history = TreeHistory::new(&new);
            if all || params["replace"] == true {
                (own.build.specs[index], own.trees[index]) = (new, history);
            } else {
                own.build.specs.insert(index + 1, new);
                own.trees.insert(index + 1, history);
                own.build.active_spec = index + 2;
            }
            let shown = own.build.active_spec;
            let at = if all { index } else { own.active_spec_index() };
            own.build.active_spec = at + 1;
            redux_calc::drop_orphans(&mut own.build, own.engine.tree_of_version(Some(version)), Some(own.engine.bases()));
            let spec = &mut own.build.specs[at];
            let allocated = &spec.allocated;
            spec.weapon_set_nodes.iter_mut().for_each(|set| set.retain(|id| allocated.contains(id)));
            own.follow_path()?;
            own.trees[at] = TreeHistory::new(&own.build.specs[at]);
            own.build.active_spec = shown;
        }
        Ok(())
    })?;
    session.answer("list_specs")
}

fn import_tree_url(session: &mut Session, params: &Value) -> Result<Value> {
    let link = params["url"].as_str().filter(|link| !link.is_empty()).ok_or_else(|| failed("params.url is required"))?;
    let linked = PassiveSpec::decode_poe1_url(link).map_err(|_| failed("Invalid tree link (unrecognised format)"))?;
    if !session.tree().classes.iter().any(|class| class.id == linked.class_id) {
        return Err(failed(format!("Invalid tree link (bad class ID '{}')", linked.class_id)));
    }
    session.edit(|own| {
        let old = own.spec()?;
        // A link names no weapon sets, so a passive stays in the set it had.
        let weapon_set_nodes = old.weapon_set_nodes.clone().map(|set| set.into_iter().filter(|id| linked.allocated.contains(id)).collect());
        let mut spec = PassiveSpec {
            weapon_set_nodes,
            title: old.title.clone(),
            tree_version: old.tree_version.clone(),
            jewel_sockets: old.jewel_sockets.clone(),
            unread: old.unread.clone(),
            path: old.path.clone(),
            attribute_overrides: old.attribute_overrides.clone(),
            node_overrides: old.node_overrides.clone(),
            ..linked
        };
        settle_starts(&mut spec, own.tree());
        *own.spec_mut()? = spec;
        Ok(())
    })?;
    session.add_tree_step();
    session.answer("get_tree_state")
}
